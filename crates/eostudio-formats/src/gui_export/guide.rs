//! GUIDE.md generator: plain-language instructions for reading the export,
//! with all value, action, message, sound and text tables generated from the
//! resolved data.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use super::model::{ExportElement, ExportValue, GuiExport};

pub const LICENSE_NOTE: &str = "The pictures in sprites/ and pictures/ are cut or composed from the user's own Endless Online game files. \
EO Studio does not include or redistribute game graphics; the exported pictures carry \
whatever rights the original game artwork has. The data tables describe the interface \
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

/// Generates the full GUIDE.md text for one resolved export.
pub fn guide(model: &GuiExport) -> String {
    let mut out = String::new();
    out.push_str("# EO Studio GUI export guide\n\n");
    out.push_str(
        "This folder describes every screen of the Endless Online interface as plain data. \
A client reads `gui.json` (one file) or the files under `gui/` (XML: `shared.xml` and one file \
per screen) and draws the screens from it. You do not need EO Studio or its source code to \
read it: every default is written out, every style and color has its definition, every \
message, value and action is in the same file, and the actual words of the project's \
string tables are included.\n\n",
    );
    out.push_str("## License\n\n");
    out.push_str(LICENSE_NOTE);
    out.push_str("\n\n");

    out.push_str("## Files in this folder\n\n");
    out.push_str(
        "- `gui.json` — the complete resolved model as JSON (when the JSON format is chosen).\n\
- `gui/shared.xml` and `gui/<screen>.xml` — the same model as XML, one file per screen and one \
shared file for the theme, sprites, values, actions, messages, texts and sounds (when the XML \
format is chosen).\n\
- `sprites/*.png` — sprite pictures cut from the game's interface graphics, with real \
transparency (the black color key is alpha 0). In the sheet mode there is one PNG per source \
graphic and the data holds the rectangles into it.\n\
- `pictures/*.png` — exported sample pictures used by the example values and previews, with \
real transparency; `gui.json` lists each one under `pictures` with its picture kind, graphics \
library and frame rectangle. Item, spell and NPC pictures are optional; figures are always \
rendered from the character graphics.\n\
- `gui.schema.json` — a JSON Schema (draft 2020-12) that describes `gui.json`.\n\
- `gui.xsd` — an XML Schema that describes the files under `gui/`.\n\
- `GUIDE.md` — this guide.\n\
- `read_export.py` — the small standard-library Python reader from the appendix.\n\
- `example/index.html`, `example/viewer.js`, `example/gui.js` — a small dependency-free \
viewer that reads only the export and can be opened straight from disk.\n\n",
    );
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

    out.push_str("## Coordinates and rectangles\n\n");
    out.push_str(
        "The screen is 640x480 pixels by default (`screen.width` and `screen.height` give the \
size). X grows to the right, Y grows down, and every coordinate is a whole number. A rectangle \
is `[x, y, width, height]`; `x` and `y` are its top-left corner. Rectangles on an element are \
relative to its parent element's top-left corner (or to the screen when it has no parent). A \
click area uses the same parent origin. `hit` is the click area when it differs from `rect`; \
`hover_hit` is the hover area where that differs from the click area; `hit_shape` is a polygon \
listed as `[[x, y], ...]` and a point on an edge counts as inside. The picture and the click \
area are separate on purpose: the original client often paints a smaller or larger area than \
it tests.\n\n",
    );

    out.push_str("## Drawing order\n\n");
    out.push_str(
        "1. A screen is drawn only while it is open and its `when` conditions hold. A screen's \
`layouts` are tested in order and the first matching entry replaces its `rect` and \
`draggable`.\n\
2. Open screens are sorted by `layer` ascending (lower layers are drawn first, higher layers \
cover them).\n\
3. Inside a screen, `elements` are drawn in array order. A child element (one whose `parent` \
names another element) is drawn in its place in the array, relative to its parent. Children of \
a `list` are not drawn once for the list: they are drawn once per visible entry, relative to \
that entry's cell.\n\
4. An element's `when` conditions decide whether it is drawn; `hidden: true` also hides it. \
The first matching `case` replaces the fields it names. Then `follow` places it, then `shift` \
moves it by `(value - from) * (x, y)` (whole numbers, truncated toward zero). `clip` cuts off \
the element and its children to the rectangle given in parent coordinates.\n\
5. `alpha` is the blend level: 0 is invisible, 255 is solid. A color-keyed sprite is \
transparent where the source pixel is pure black. A translucent item blends as \
`destination + ((source - destination) * alpha >> 8)` per color channel; 255 copies the \
source directly.\n\n",
    );

    out.push_str("## Conditions and cases\n\n");
    out.push_str(
        "A condition list (for example `when`) holds when **all** its entries hold. The entries are:\n\n\
- `{ \"all\": [ ... ] }` — every condition in the list holds.\n\
- `{ \"any\": [ ... ] }` — at least one condition in the list holds.\n\
- `{ \"value\": \"shop.page\", \"is\": \"buy\" }` — a value equals a literal or another value. \
`is`, `not`, `more_than`, `less_than` and `empty` are the tests. Literals are text, whole \
numbers or `true`/`false`; `{ \"value\": \"other.key\" }` as an operand compares two values. A \
missing value equals empty text.\n\
- `{ \"hovered\": \"buy-row\" }`, `{ \"pressed\": \"ok\" }`, `{ \"focused\": \"name\" }` — the \
pointer is over, pressing or typing in that element. A list entry is named `list#index` (the \
first entry is `list#0`); a scroll bar part is named `bar#up`, `bar#down` or `bar#thumb`. \
`is: false` or `not: true` tests the opposite.\n\n\
`empty` checks empty text or an empty list. `more_than` and `less_than` compare whole numbers. \
There is no arithmetic: where the original client computes a value, the value is named and its \
rule is written in its description.\n\n\
An element may have `cases` (one or more `[[element.case]]`). Each case has a `when` and only \
the fields it changes. The first case that holds replaces those fields; fields not listed stay \
as they are. A case can clear an optional field by writing `null` (for example `hit: null`). \
`hidden: true` in a case hides the element. A screen layout uses the same condition lists.\n\n",
    );

    out.push_str(
        "Condition details: `is` and `not` compare numbers with numbers, flags with flags, and \
text with text; a number and a text compare after trimming the text and parsing a whole number. \
A missing value equals empty text, so `is` with `\"\"` is true for a missing value. Flags never \
equal numbers or text. `more_than` and `less_than` read either side as a whole number (trimmed \
text, a flag as 0 or 1); when either side is not a number the test is false. `empty: true` is true \
for a missing value, empty text, an empty list and an empty map, and false for any number or flag; \
`empty: false` is the opposite. For `hovered`, `pressed` and `focused`, a value list without an \
operator is the same as `is: true`; `is: false` or `not: true` tests that it is not hovered, pressed \
or focused. `hovered` also matches a part or entry below the named element (`bar#0` matches \
`bar`, and `list#up` matches `list`), while `pressed` and `focused` need the exact id. \
A `when` list is all-of; an empty `when` list is true. Cases are tested in array order; the \
first match wins and its listed fields overwrite the base element (a field written `null` clears \
that optional field). `hidden: true` after the case hides the whole element and its children.\n\n\
After the case and `hidden` check, look fields resolve in this order: `sprite_value` replaces \
`sprite` (empty text clears it), `color_value` replaces `color`, `style_value` replaces `style`, \
`alpha_value` replaces `alpha` clamped to 0..255, then `width` and `height` replace the `rect` \
width and height when their look resolves to a number.\n\n",
    );

    out.push_str("## Values, templates and looks\n\n");
    out.push_str(
        "`values` maps each value key to its name, type, description, optional preview sample, \
fields and choices. Types are `text`, `number`, `flag`, `choice`, `color`, `graphic`, `figure` \
or `list`. A color is a theme color name or `#rrggbb`. A list value's entries are objects; \
inside a list element each entry also gets `item.index`, `item.hovered`, `item.selected`, \
`item.row` and `item.column`. Every screen has `<screen>.page` (defaults to the first of \
`pages`) and `<screen>.scroll` (defaults to 0).\n\n\
Text fields are templates. `{value}` inserts a value, `{text:Name}` inserts the actual words \
from `texts` (each text entry carries its `table`, `line` and `text`), `{{` is one literal \
brace, and the filters `{value|capitalize}`, `{value|lower}` and `{value|upper}` change case. \
Missing values become empty text. Numbers and flags are written as text.\n\n\
Some fields accept a look from a value instead of a fixed value: `color`, `style`, `sprite`, \
`state`, `alpha`, `width`, `height`, `frame`, `min`, `max`, `direction`, `cell_height` and \
`position` may be a literal or `{ \"value\": \"item.color\" }`. The standard defaults for \
previews are empty text, 0, false, the first choice for a graphic (or 0), an empty map for a \
figure and an empty list for a list.\n\n\
Detailed text and value rules:\n\n\
- Template placeholders are `{value}`, `{text:Name}` and `{{` for one literal brace. A single \
`}` is also one literal `}`. Whitespace around a value name is trimmed. A template with an \
unclosed `{`, an empty placeholder, an empty text name or an unknown filter is used as its own \
literal text. An unknown `{text:Name}` becomes empty. `{value}` inserts empty text for a missing \
value, a list or a map; numbers and flags use their usual text (`true`/`false`). Filters are \
`capitalize` (first character folded to upper case, the rest unchanged), `lower` and `upper`; \
`{value|capitalize}` turns `warrior` into `Warrior`.\n\
- Inside a list entry, lookup tries the full `item.*` key first, then the same key without the \
`item.` prefix; `item.hovered` and `item.selected` default to false when absent. A figure or \
record map value resolves fields by trying each dotted prefix of the key and matching the full \
key, the field after the dot, or `item.` plus that field (`menu.character_1.occupied` finds the \
field inside the `menu.character_1` map). A missing key then falls back to the value \
definition's sample, or the type default.\n\
- A numeric lookup accepts a number, a flag as 0 or 1, or trimmed text that parses as a whole \
number; anything else counts as missing. A text lookup turns a number or flag into text and \
returns empty for a list, map or missing value.\n\
- Number references used as widths, heights, min, max, frame, cell height or position use the \
same numeric lookup; a missing reference leaves the field at its default (0 for min, 100 for max \
and bar max, rect width for bar length, 16 for list cell height fallback).\n\
- Colors are `#rrggbb` or a theme color name resolved through `theme.colors`; an unknown or \
malformed color draws black `#000000`.\n\n",
    );

    out.push_str("## Theme, styles and fonts\n\n");
    out.push_str(
        "`theme.colors` defines every named color as `#rrggbb`. `theme.styles` defines every \
named text style: `face`, point `size`, `color` (a color name or fixed `#rrggbb`), `underline` \
and `bold`; `color_hex` is the resolved color. A label or edit may override `color`, `size`, \
`underline` and `bold` on top of its style; `theme.default_style` carries the fallback used \
when neither style nor override sets a field (MS Sans Serif, 8 point, black, not underlined, \
not bold). Style names are used by name and their definitions are always in the export.\n\n\
Text drawing uses the strikes shipped in bevel's fonts: `wine-ms-sans-serif.bvf` stands in for \
MS Sans Serif (8, 10 and 12 point) and Arial uses the closest available strike, \
`bevel-ui-sans.bvf` (Selawik 9 point), for its 7 and 10 point labels and credits. A client \
without those fonts can use its closest match. The evaluator's label fallback is MS Sans Serif \
face, size 8, color #000000, not underlined when neither style nor override sets a field; a \
theme style's color resolves through `theme.colors`.\n\n",
    );

    out.push_str("## Sprites and pictures\n\n");
    out.push_str(
        "Every sprite in `sprites` has its source `file` (the gfx library number), `graphic` \
(resource id), `transparent` (`black` means the black color key is transparent, `none` means \
every pixel is opaque), `states` (named alternative rectangles such as `hover`, `pressed`, \
`on`, `off`) and optional `frames` (`count`, `step`, `ticks`: an animation strip with the \
source step between frames) and `slices` (`[left, top, right, bottom]` nine-part slices: the corners stay, the sides and centre repeat).\n\n\
`cuts` holds one cut-out entry for `normal` and for every state. Each cut has `image` (path \
relative to this folder), `rect` (the rectangle of its first frame inside that image), \
`source_rect` (the rectangle in the original game graphic), `frame_step` (offset to the next \
frame inside `image`) and `source_frame_step` (offset in the original graphic). In the \
one-file-per-part mode each state is its own PNG whose first frame starts at `[0, 0, w, h]`; a \
sprite with frames is one horizontal strip of frames and `frame_step` is `[w, 0]`. In the \
one-sheet-per-graphic mode the PNG is the whole source graphic and `rect`/`frame_step` keep the \
source coordinates. A frame number outside `0..count` draws nothing. Only sprites used by a \
screen are exported unless all sprites were asked for.\n\n\
### Pictures from the game libraries\n\n\
A `picture` value is either a sprite key (one of `sprites`) or a number naming a game \
graphic. A numeric picture is resolved through the element's `picture_kind`, a rule in \
`theme.picture_kind` (the default key when an element has none is `item-icon`). Each rule gives \
`graphic` (the game library `gfxNNN`), the resource formula `resource = value * multiply + add`, \
`frames` and optional `frame_width`, optional source `crop = [x, y, width, height]`, and optional \
`anchor`, `view`, `fit`, `trim_step`, `trim_every` and `trim_steps` for anchored previews. \
To draw a numeric picture value not among the exported samples: find its rule, load `gfxNNN` \
resource `value * multiply + add` from the game's graphics files, take frame `frame` (the \
element's `frame`, default 0; a frame outside `0..frames` draws nothing) from the rule's crop at \
x `crop.x + frame * frame_width` (default frame width is the crop width or bitmap width), and \
apply pure black as transparent. Then place it by `align` (top-left, or center inside `rect`) or, \
when the rule has `anchor`, by the anchor point relative to the element rect's top-left: center \
the frame at `anchor`; with `fit = [max_width, max_height]`, clamp the top at 0, crop a taller \
frame to `max_height` starting `trim_step` lower for each full `trim_every` pixels of excess up \
to `trim_steps`, and crop a wider frame equally on both sides to `max_width`. Finally, when the \
rule has `view = [width, height]`, clip the anchored frame to that view area from the element \
rect's top-left.\n\n",
    );

    if !model.theme.picture_kind.is_empty() {
        out.push_str("Rules in this export:\n\n");
        let pair = |value: Option<[i32; 2]>| {
            value.map_or_else(String::new, |[a, b]| format!("[{a}, {b}]"))
        };
        let rect = |value: Option<[i32; 4]>| {
            value.map_or_else(String::new, |[a, b, c, d]| format!("[{a}, {b}, {c}, {d}]"))
        };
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
                    rect(rule.crop),
                    pair(rule.anchor),
                    pair(rule.view),
                    pair(rule.fit),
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
        out.push('\n');
    }
    out.push_str(
        "Figures are not a `picture_kind` rule: a figure picture value is rendered from the \
character graphics (the client's doll and head sprites) as one 68x84 transparent frame at the \
element's rect. A sample figure entry has `value` naming the figure value and `figure` giving \
the sample appearance: `gender` 0 male or 1 female, `skin`, `hair_style`, `hair_color` and \
`direction` 0 down, 1 left, 2 up, 3 right.\n\n\
Sample pictures used by the example data may be included in `pictures` (`gui.json` key \
`pictures`, XML `pictures` entries) and `pictures/*.png`. Each entry has `key`, `kind` (the \
`picture_kind` rule key, or `figure`), `number`, `name`, `value` (the figure value key or null), \
`file`, `resource`, `image`, `rect` (first frame in `image`), `frame_step` (offset to the next \
frame in `image`), `frame_count`, `transparent` and `figure`. `image` is null when the source \
graphic was unavailable at export time. These sample files are only a convenience for the \
example data; use the rule to resolve any other picture number the same way.\n\n",
    );

    if !model.pictures.is_empty() {
        out.push_str("Exported sample pictures in this folder:\n\n");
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

    out.push_str("## Exact drawing, layout and input rules\n\n");
    out.push_str(
        "These rules resolve the details that are easy to get wrong by one pixel. All divisions \
below are integer division truncating toward zero unless f64 is named, and all final offsets are \
whole pixels.\n\n\
### Position, shift, follow and clipping\n\n\
- An element starts at its parent origin plus `rect.xy` plus its shift offset. A root element \
uses the screen origin: first matching layout rect, or the screen rect, or the screen `follow` \
position when present. Shift adds `(value - from) * x` and `(value - from) * y` for every shift \
rule, using the numeric lookup of `value` and `from` when the value is missing; the sum is applied \
as a whole i32 offset. For example a rule `{ value = \"drag.item_offset_x\", from = 0, x = 1, y = 0 }` \
with value -12 moves the element 12 pixels left.\n\
- Follow replaces the base position for `pointer`, `tile`, `part`, `entry`, `player` or `npc`. \
`pointer`, `tile`, `player` and `npc` read the state pointer/tile when supplied, otherwise the \
first present value pair `pointer.x`/`pointer.y`, `drag.x`/`drag.y`, `mouse.x`/`mouse.y`, \
`tile.screen_x`/`tile.screen_y`, `main.tile_cursor_x`/`main.tile_cursor_y`, `tile.x`/`tile.y`, \
`player.x`/`player.y` or `npc.x`/`npc.y`. `part` and `entry` use the origin of the hovered \
element, part or list entry (or `entry.x`/`entry.y`, `part.x`/`part.y`). Add `offset` (default 0,0). \
If `flip = [fx, fy]` is present and `x + width > fx`, set `x = fx - width`; likewise for y. If \
`inside = [ix, iy, iw, ih]` is present, clamp `x` to `ix..max(ix, ix + iw - width)` and `y` to \
`iy..max(iy, iy + ih - height)`. For example a 34x32 tooltip with `flip = [630, 83]` at x 620 \
moves to x 596 (630 - 34); a 50x102 picture inside `[0, 0, 640, 480]` at x 620 clamps to x 590. Shift \
is still added after follow placement.\n\
- An element's own `clip = [x, y, w, h]` is relative to its parent origin. Children inherit their \
parent's clip. A clip intersection has `x = max(x1, x2)`, `y = max(y1, y2)`, `width = max(0, \
min(x1 + w1, x2 + w2) - x)`, and height likewise; a zero width or height clips everything away. \
List children use the list clip and their entry origin; a hidden parent hides its children.\n\
- If a look sets `width` or `height`, the resolved rect width or height changes before drawing \
and before follow/clip placement. `grow: true` uses the rect height for a sliced image or tooltip \
background, and draws a `slices: [left, top, right, bottom]` sprite as nine parts: corners stay, top/bottom sides repeat across, left/right sides repeat down, and the centre fills the rest. A frame number outside `0..frame_count` draws nothing.\n\n\
### Lists, places, spans and cell heights\n\n\
- A list reads its rows from `source` (a list value). `rows` defaults to the row count and \
`columns` to 1; `cell = [width, height]` (default `[0, 0]` for placement; when omitted entries \
pile at the list origin). `places` is checked only when it has an entry for the exact row count \
(string key such as `\"3\"`): entries are placed at those `[x, y]` positions up to \
`max(places.length, rows * columns)` entries, ignoring scroll. Otherwise the visible window is \
`visible_count = rows * columns` entries starting at `scroll * columns`, with \
`scroll = max(0, <screen>.scroll)`.\n\
- `flow: down` (the default) fills column by column when `cell_height` is present: entry `slot` \
goes to column `slot / visible_rows` (or `slot % columns` when visible rows is 0) at x \
`column * cell_width`, and each column has its own running y starting at 0, advancing by that \
entry's cell height. The entry height comes from `cell_height`: a fixed number, or a value \
reference looked up first as a field of the row (`item.height` or `height`) and then as a global \
value; missing falls back to `cell[1]`. Without `cell_height`, entries fill column by column with \
y = `(slot % visible_rows) * cell_height`.\n\
- `flow: right` fills rows left to right: `column = slot % columns`, `row = slot / columns`, \
position `(column * cell_width, row * cell_height)`. `flow: down` without `cell_height` fills \
columns top to bottom: `column = slot / visible_rows`, `row = slot % visible_rows`.\n\
- `flow: inventory` places entries by `item.column` and `item.row` when both are numbers \
(otherwise by slot index from the top row); rows outside `scroll .. scroll + visible_rows` are \
skipped, and position is `(column * cell_width, (row - scroll) * cell_height)`. With `span = \
{ columns = \"item.columns\", rows = \"item.rows\" }` the click area of the entry is multiplied by \
those row values (fields read from the row, default 1, at least 1); the row data also supplies \
`item.column` and `item.row` when absent, and each row gets `item.index`, `item.hovered` (the \
hovered id is `list#index`) and `item.selected` (default false). For example 16 inventory items \
in a 16-column, 4-row grid with cell 26x26 at scroll 0 place item 5 at (4*26, 0) = (104, 0); \
with scroll 1 an item at `item.row = 2` appears at y `(2 - 1) * 26 = 26`.\n\
- A list with `item.link = true` and label text starting with `*` draws the text without the \
leading `*`. An empty label draws nothing; empty text after a newline is skipped when there is no \
wrap except that the first nonempty line is drawn, while lines produced by wrapping keep their \
line step. `line_height` defaults to 16 and line `i` is drawn at `y + i * line_height`. `max_lines` \
truncates after that many lines (0 draws no lines).\n\
- Label alignment uses the measured line width: `left` starts at x, `center` draws at x - width/2, \
`right` at x - width. Wrapping uses the MS Sans Serif 10-point advance table for ASCII 32..126 \
(each other character counted as 7 units): measured width = `(sum_units * size + 5) / 10` with \
integer division. For example `ABC` at size 8 has 27 units and width `(27*8 + 5) / 10 = 22` \
pixels. With `wrap > 0`, each newline paragraph is split when wider than the wrap width: characters \
are added until the width reaches the wrap width, then the line breaks after the last space in \
that range (keeping the trailing space), and leading spaces on the next line are skipped; a \
paragraph that fits stays one line, and an empty paragraph is one empty line. With `wrap = 0` \
only newlines split lines.\n\n\
### Scrollbars, sliders, bars and edits\n\n\
- Scrollbar thumb offset when no `position` look is given is `whole(travel * top / (count - \
visible))`, computed as `f64` and truncated toward zero, with `top` clamped to `0..max(0, count - \
visible)` first; it is 0 when `count <= visible`, `visible = 0` or `travel <= 0`. Example: travel 50, \
20 entries, 5 visible, scroll 3 -> `whole(50 * 3 / 15) = 10`. The offset is also returned as 0 when \
the target does not exist. A `position` look (a number or `{ \"value\": \"...\" }`) overrides the \
formula. Dragging the thumb sets the offset to `clamp(pointer_y - grab_offset - parent_y - \
thumb.rect[1], 0, travel)` and sets `<screen>.scroll = whole(offset * max_top / travel)` (0 when \
travel or max_top is 0), writing the same offset back to the `position` value when it is a value \
reference. The up and down parts draw with state `hover` when the part id `bar#up`/`bar#down` is \
hovered; the thumb id is `bar#thumb`. Scrollbar parts draw in order up, down, thumb; each \
part's `hit` rectangle defaults to its `rect`; the thumb hit area follows the thumb offset. \
An arrow press starts a held arrow with delay `repeat`: each tick lowers the delay while it is \
above 0, then fires the arrow's action on every following tick until release (for example \
`repeat = 4` fires after 4 delay ticks, then each tick).\n\
- Slider knob offset = `whole((value - min) / (max - min) * travel)`, computed as `f64` then \
truncated toward zero, or 0 when `max <= min`. Example: min 0, max 107, value 30, travel 107 -> \
30; min 1, max 100, value 26, travel 107 -> `whole(25 / 99 * 107) = 27`. The knob hit area follows \
the offset; dragging clamps `pointer_x - grab_offset - parent_x - knob.rect[0]` to `0..travel` and \
sets value `min + whole(offset * (max - min) / travel)` (min when max <= min or travel <= 0). The \
amount slider also sets `game.amount_text` to `whole(offset * (max_amount - 1) / travel) + 1` \
(string text), clamped to at least 1; typing an amount syncs `game.amount_slider_offset` to \
`clamp((amount - 1) * 107 / (max - 1), 0, 107)` (the 107-pixel track is fixed in the client).\n\
- A bar background sprite draws first at the element rect with the element alpha (and no bands). \
`max` defaults to 100 and `length` to the rect width. Drawn length is `whole(length * value / max)` \
clamped to `0..length` (0 when max <= 0). With `segments > 0`, `step = max(length / segments \
(as f64), 1.0)` and drawn length becomes `floor(drawn / step) * step` as a whole number. Example: \
length 107, value 50, max 100 -> 53; with 20 segments `step = 5.35`, `floor(53 / 5.35) = 9`, so 45 \
pixels draw. `bar_colors` bands use `percent = whole(value * 100 / max)` (0 when max <= 0) and the \
first band with `percent < below` wins; example percent 20 with bands `below: 21` and `below: 51` \
uses the first band. Direction geometry: right draws from x with width drawn; left from `x + \
length - drawn`; up from `y + length - drawn` with height drawn; down from y; sprite bars clip the \
source rect to the drawn width/height in the same direction.\n\
- Edit border uses `gfx002` resource 173 (`Gfx_edits.cpp`): left/body rect `[0, 0, \
min(width, 298) - 3, 20]` at `(x, y)` and end cap `[297, 0, 3, 20]` at `(x + width - 3, y)` (the \
body part is omitted when the width is 3 or less). Password strength adds a meter at \
`(x + width - 51, y + 1)` from `[313, 0, 49, 19]` at alpha 25, a background line at \
`(x + width - 46, y + height - 3)` from `[321, 1, 40, 1]` with the element alpha, and a fill at the \
same point from `[370, 2 * min(whole(level / 2), 5), 4 * level, 1]` with width `4 * level` and \
height 1. Edit text is drawn at `(x + 5, y + 3)`; the strength word is centered at \
`(x + width - 27, y + 2)`. These gfx2#173 rectangles and positions are hard-coded in the current \
evaluator and should become data fields.\n\
- Password strength score: start with `max(0, length - 6)`; add 1 for an upper-case character, 1 \
for any character with code at or after `a` (the client tests only `>= 'a'`, so punctuation at or \
after `a` counts too), 1 for a digit (at least one), and 1 for a symbol in `! _ + - * ^ @ &` (at \
least one). `kinds` counts each present kind: digit, upper, lower, symbol. Then: if `kinds <= 1` \
and score > 5, cap at 5; if `kinds <= 2`, cap at 6, or 7 when length >= 16; if `kinds >= 4`, add \
1; finally cap at 10. The word is `weak` for 0..=4, `okay` for 5..=6, `good` for 7..=9 and \
`strong` for 10. Examples: `abcdefgh` (length 8) = 2 + 1 lower = 3 (weak); `Abcdefg1!` (length 9) \
= 3 + 1 upper + 1 lower + 1 digit + 1 symbol = 7, kinds 4 adds 1 -> 8 (good); \
`aaaaaaaaaaaaaaaa` (length 16) = 10 + 1 lower = 11, kinds 1 caps at 5 (weak).\n\
- Edit typing: `max_length` defaults to 64; `multiline` allows newlines; `spaces` is `any`, \
`single` (no leading/double spaces) or `none`; filters are `any` (any non-control character), \
`letters` and `name` (ASCII letters), `digits` (digits), `letters-digits` (ASCII alphanumeric), \
`password` (ASCII alphanumeric plus `# $ % & ! _ + - * ^ @`), `email` (that set plus `.`) and \
`amount` (digits). Amount and digit edits clamp the parsed whole number to `max` after each \
typed character. `letter_case` applies to the whole text after typing (`first-upper` folds only \
the first character). `password: true` draws one `*` per character (Unicode count). Tab/Shift+Tab \
cycles visible edits in screen/layer order; Backspace removes the last character; Enter adds a \
newline in a multiline edit. Escape clears a focused nonempty edit first (amount edits reset to \
min, or 1 when min is absent), otherwise closes the topmost window.\n\n\
### Hover, clicks, wheel, drag and status messages\n\n\
- Hit testing walks open screens in reverse draw order (highest layer first, later open screen \
first on ties) and each screen's click areas in reverse array order; the first area containing \
the point wins. A polygon `hit_shape` includes its edges. Hover uses `hover_hit` when present \
(except for list entries and scrollbar/slider parts); clicks use `hit`, otherwise `rect`; shift is \
included in the hit rectangle. Hover ids are `element` for a normal part, `list#index` for a list \
entry, `bar#up`/`bar#down`/`bar#thumb` for scrollbar parts and `slider#knob` for a slider knob. \
Element sprite state uses exact hover (`hover` state when the sprite has one) and `pressed` state \
when `pressed` equals the element id; scrollbar parts use their part hover.\n\
- Moving the pointer clears pressed, updates hover and only on a hover change updates the status \
message and the active tooltip (if `tooltip.screen` exists); moving off everything clears the \
tooltip. A status message is shown as `[ Category ] Text` when its category label is nonempty, \
otherwise just `Text`; it lasts 10 ticks, sets `main.status_line` and \
`main.status_message_visible = true`, and clears both when the 10 ticks expire. `hold: true` sets a \
2-tick guard during which later status messages are ignored. A hint with a message whose `when` is \
false shows an empty message. Tooltips are temporary screens drawn in layer order and removed \
when hover leaves; `at` and `flip` are client anchors recorded for data, while the screen's own \
`follow`/`shift` values place it.\n\
- A left click sets pressed to the hit's hover id, then: on an edit focuses it; on a scrollbar \
thumb starts thumb dragging and fires the part action when present; on a slider knob starts knob \
dragging; on a scrollbar arrow fires its action immediately and starts held repeat; otherwise \
fires the sound, starts a window drag when `drag = \"window\"`, starts an item/spell/skill drag \
when `drag` is one of those, and fires `action` (passing the clicked list entry for `select`). \
Right click on an edit is ignored; elsewhere it runs `right_action` or else `action` (or starts an \
item/spell/skill drag) with the sound. Double click runs `double_action` or else `action`. On a \
drag release, an item drag matches drop rules `item` or `gold`, a spell drag `spell`, and a skill \
drag `skill`; the first matching rule's action fires.\n\
- Window drag clamps the new top-left to the first matching layout's `draggable`, or the screen's \
`draggable`, a rectangle `[min_x, min_y, max_x, max_y]`; when `max_x < min_x` it clamps to `min_x` \
(or `min_y`). Example: `draggable = [10, 8, 346, 19]` keeps x in 10..=346 and y in 8..=19. Layout \
rects move with the window by the same offset.\n\
- The mouse wheel uses `delta` sign, one row per event: the active tooltip is tried first, then \
open screens from highest layer to lowest; screens `intro`, `main-menu`, `credits`, \
`create-account`, `login`, `account-name-grid`, `password-grid`, `password-reset`, `signup-code`, \
`character-select`, `create-character`, `change-password`, `menu-loading`, `menu-message-box`, \
`menu-text-window` and `trade` ignore the wheel unless they are the active tooltip. A candidate \
must be visible, contain the pointer in its layout/screen rect, and have a scrollbar target (or \
first list); scrolling clamps `<screen>.scroll` to `0..max(0, rows - visible)` and updates \
scrollbar offsets.\n\
- Effects on an action all test their `when` against the state before any effect of that action \
runs, then run in file order. `open` closes every screen in the opened screen's `closes` list, \
adds the screen if not already open, sets its first page and scroll 0 when newly opened, and sets \
the given `page` even when already open. `close` removes the named screen (or the triggering \
screen when null) and clears focus when the focused element is no longer visible. `step` clamps \
to min/max, or with `wrap: true` and both bounds computes `min + ((next - min) mod (max - min + 1))` \
with a non-negative remainder; for example min 0, max 2, value 2, by 1, wrap -> 0. `toggle` flips \
a flag or 0/1 and makes a missing value true. `select` finds a list by element id or source value \
key and sets `item.selected = true` on the clicked index and false on the others.\n\n",
    );

    out.push_str("## Element kinds\n\n");
    out.push_str(
        "Fields common to all elements: `id` (unique in the screen), `name` (plain description), \
`kind`, `parent`, `hidden`, `rect`, `hit`, `hover_hit`, `hit_shape`, `when`, `shift`, `action`, \
`right_action`, `double_action`, `sound`, `drag`, `drop`, `accept`, `anchor`, `clip`, \
`follow`, `width`, `height`, `alpha`, `tile`, `cases`. `hint` names a status bar message; \
`tooltip` names a popup screen (`{ screen, at, flip }`). `drop` lists accepted drags as \
`{ kind, action }`. `anchor` says which screen edges the element keeps to on a larger screen. \
The editor-only `accept` quirk list is not exported. `sound` names an entry of `sounds`. \
`follow` (`what`, `offset`, `inside`, `flip`) places an element at the pointer, a hovered part \
`part`, a list entry `entry`, or a map object `player`, `npc` or `tile` and keeps it inside \
`inside`.\n\n",
    );
    let kinds = [
        (
            "image",
            "Draws `sprite` in `state` (a state name or a value) and `frame` (a number or a value); \
`alpha` is the blend level; `tile` repeats the sprite; `grow: true` lets a background grow \
with a list that changes the window size. When `state` is absent, a hovered element uses the \
sprite's `hover` state and a pressed one uses `pressed` when those states exist.",
        ),
        (
            "fill",
            "Fills `rect` with `color` and `alpha`. `grow: true` lets a tooltip frame grow with \
its list.",
        ),
        (
            "button",
            "A clickable image: `sprite` with states, `action`, and `caption` text drawn on it. \
It responds to hover and pressed states like an image.",
        ),
        (
            "area",
            "A click area only: `action` and `hint`; it draws nothing.",
        ),
        (
            "label",
            "Draws `text` in `style` (overrides `color`, `size`, `underline`), with `alpha`. \
`align` is `left`, `center` or `right`; for those x is the left point, middle or right point. \
Lines split on a newline. `wrap` wraps at that pixel width (breaking at a space when one is \
available, keeping the trailing space; a width of 0 only splits on newlines). `line_height` \
defaults to 16. `max_lines` limits the number of lines. Within a list, a line starting with \
`*` is a link and the marker is hidden.",
        ),
        (
            "edit",
            "A text box: `value`, `style`, `max_length`, `filter` (any, letters, digits, \
letters-digits, name, password, email, amount), `letter_case` (as-typed, upper, lower, \
first-upper), `password` (draws `*` per character), `multiline`, `editable`, `lines`, \
`border`, `background`, `strength` (draws the password strength meter and word), `spaces` \
(any, single, none) and `min`/`max` for amounts. The strength score is the client's own rule: \
each character past 6 adds one, upper case adds one, any character at or after `a` adds one, a \
digit adds one and one of `! _ + - * ^ @ &` adds one; few character kinds cap the score and four \
or more kinds add one; the word is weak (0-4), okay (5-6), good (7-9) or strong (10).",
        ),
        (
            "list",
            "Repeats its child elements for each entry of the `source` list. `rows` and `columns` \
give the visible cells, `cell` is `[width, height]`, and `flow` is `down` (fill a column then \
next column), `right` (fill rows left to right) or `inventory`. `places` maps an entry count to \
exact entry positions `{ \"1\": [[x, y]], ... }`. `scroll` on the screen is the first visible \
row, clamped to the entry count minus `rows`. With `flow: down`, `cell_height` (often a value) \
gives each row its own height; `grow: true` on the owning background makes the window grow. \
With `flow: inventory` and `span` (`columns`, `rows` values) an entry covers several cells; \
`item.column` and `item.row` give its place. Inside the list values start with `item.`.",
        ),
        (
            "scrollbar",
            "Draws and tests `up`, `down` and `thumb` parts (`rect`, optional `hit`, `sprite`, \
optional `action`) and keeps them inside `travel` pixels. It scrolls the element named \
`target` (a list, label or edit). `step` is one scroll step and `repeat` is the ticks between \
steps while held. A scrollbar has one thumb-place field, `position`: a number or a value reference giving the thumb offset in pixels. When `position` is absent the thumb offset is `whole part of travel * top / (count - visible)` clamped to `0..travel`, where `top` is `<screen>.scroll`, `count` is the list's entry count and `visible` is its `rows`. For example with `travel = 50`, 20 entries, 5 visible rows and `scroll = 3`, `count - visible = 15`, so the thumb offset is `whole(50 * 3 / 15) = 10` pixels. A hovered part is named `bar#up`, `bar#down` or `bar#thumb`.",
        ),
        (
            "slider",
            "Draws a `knob` (`rect`, optional `hit`, `sprite`) that travels `travel` pixels along \
`travel` between `min` and `max` for `value`: offset = `whole part of (value - min) / (max - \
min) * travel`, or 0 when max is not above min. The amount box uses it.",
        ),
        (
            "bar",
            "A value bar: `value`, `max` (default 100), `length` (default the rect width), \
`direction` (`right`, left, up or down), optional `sprite` (clipped to the drawn length) or \
`color`, optional `bar_background` sprite, `alpha` and `bar_colors` bands. Drawn length = whole part of `length * value / max` (integer division truncating toward zero), clamped to 0..length; `segments` rounds it down to `whole(step)` segments where `step = max(length / segments, 1)`. `bar_colors` is a list of `{ below, color }` percent bands; `percent = value * 100 / max` is whole-number division, and the first band whose `below` is greater than `percent` wins (so `below: 21` is the first fifth).",
        ),
        (
            "picture",
            "A graphic chosen by `value`: a sprite key, or a game graphic from the client's own \
data. `state` and `frame` work for sprites; `align` is `top-left` or `center` (rect is then \
the box the picture is centered in); `alpha` is the blend level.",
        ),
        (
            "toggle",
            "A two-state sprite: `value` selects the `on` or `off` state of `sprite`; `action` \
runs on click.",
        ),
        (
            "figure",
            "A live character or NPC drawing: `value` (a figure value), `direction` (number or \
value) and `pose` (standing, walking, attacking and so on). The reader composites the game's \
character graphics.",
        ),
        (
            "group",
            "A parent only, for a shared `when` or place; it draws nothing itself.",
        ),
        (
            "special",
            "Something with its own drawing rule. `special` names the rule and `settings` holds \
its numbers and keys; each special has its chapter below.",
        ),
    ];
    out.push_str("| kind | fields and rule |\n|---|---|\n");
    for (kind, rule) in kinds {
        let _ = writeln!(out, "| `{kind}` | {} |", escape_cell(rule));
    }
    out.push('\n');

    out.push_str("## Specials\n\n");
    out.push_str(
        "Specials are the last resort for drawing the original client does in code. Their \
`settings` map is plain data; the settings names and values in the export describe the rule \
for that element. A reader that does not draw a special can draw a placeholder rectangle.\n\n",
    );
    let specials = [
        (
            "credits-scroll",
            "Scrolls the credits. `settings.source` names a list value whose entries have \
`item.text`, `item.style` and `item.y`; `settings.styles` maps each style letter (`h`, `n`, \
`n_dark`, `s`, `t`) to a theme style; `settings.name_indent` indents name lines; the remaining \
settings (`start_y`, `top_y`, `step`, `line_height`, delays) time and place the scroll. Each \
row is drawn as a text line at the element x (plus the indent) and its y.",
        ),
        (
            "hair-styles",
            "Draws the hair style chooser grid of character heads. `settings` describes the \
columns and pitch, the face/head sheet (`file`, `graphic`), the male and female hair libraries \
and the hair style/color ranges; the reader composites each head from the game's graphics.",
        ),
        (
            "map-view",
            "Leaves a hole for the live map scene behind the interface. `settings.clip`/`view` \
give the view rectangle, `settings.fill` the near-black clear color, and the other settings \
describe the tile cursor, path marker and their formulas. The map scene is drawn in this \
rectangle, clipped to it, before the interface elements that follow.",
        ),
        (
            "minimap",
            "Draws the small radar or the full map overlay. `settings.style` picks the mode, \
`settings.values` names the visibility/grid/icon values, `settings.radius` gives the radar \
radius in tiles, `settings.origins` the corner positions, `settings.tile_sprite_sheet` the \
sheet and `settings.grid_mode` the grid drawing rule. Icons are the named low-status sprites.",
        ),
        (
            "speech-balloon",
            "A rounded balloon with a small tail and up to six wrapped lines over a player or \
npc. `settings.values` names the visible/text/sender/style/position values, `settings.wrap` \
the wrapping rule, `settings.styles` the sender name colors, `settings.sender_name` and \
`settings.body_text_color` the text placement and color.",
        ),
        (
            "damage-number",
            "Damage digits and misses rising over players and NPCs for the damage timer. \
`settings.sheet` names the HUD sheet, `settings.digit` and `settings.miss` the source \
rectangles and `settings.player`/`settings.npc` the positions.",
        ),
        (
            "captcha-picture",
            "Draws the captcha letters over noise. `settings` names the frame/answer/letter \
offset values, the noise square and rows, the sway and decoy rules, the transparent key and \
the sizes and pitches of the letters.",
        ),
        (
            "document-picture",
            "Draws a visual document (a picture in library 26) inside a rect with scroll arrows. \
`settings` names the graphic and image size, the scroll position values, the arrow rectangles \
and blink timings, the frame offsets and the transparent key.",
        ),
    ];
    out.push_str("| special | rule |\n|---|---|\n");
    for (name, rule) in specials {
        let _ = writeln!(out, "| `{name}` | {} |", escape_cell(rule));
    }
    out.push('\n');

    out.push_str(
        "Special detail rules and rounding:\n\n\
- `credits-scroll`: rows come from the list value named by `settings.source`, each row reading \
`item.text` (or `text`), `item.style` (or `style`, default `n`) and `item.y` (or `y`). The style \
letter is mapped through `settings.styles` to a theme style (default `dialog`); rows with `n` or \
`s` are indented by `settings.name_indent`, others by 0. Text draws at x = element `rect[0]` + \
indent and y = row y, using the theme style face, size, color and underline, with the element \
alpha.\n\
- `hair-styles`: each cell `column`/`row` uses pitch 31 x 32 starting at `(6, 2 * gender)` \
within the surface; the hair libraries are gfx010 female and gfx009 male; back resource = \
`40 * style + 4 * hair_color + 101` and front resource = `40 * style + 4 * hair_color + 102`; \
the back bitmap draws at `(31 * column + 6, 2 * gender + row_y)`, then the head+neck crop from \
gfx008 stand sheet at `(column * 22 + 12 + column * 9, (2 * gender + 7) + row_y)` with bottom \
+6 for gender 0 and +4 for gender 1, then the front resource at the hair position. Cells draw \
while `style < style_count` and `shown < page_size`; `column = shown % columns`, `row_y = 32 * \
(shown / columns)` (columns 8, pitch 31). All numbers are in the element `settings`.\n\
- `map-view`: fills the view rectangle with `settings.fill` (near-black clear color) and leaves \
a hole clipped to the view for the live map scene; the tile cursor and path marker use the frame \
rects and values named in `settings`, with positions computed from tile coordinates as whole \
pixels.\n\
- `minimap`: radar tile positions are `screen_x = 4 * col - 4 * row + origin_x`, `screen_y = 2 * \
col + 2 * row + origin_y`, with dot frames at `screen + 1`; full-map positions use `14 * col - 14 \
* row + origin_x + 320` and `7 * col + 7 * row + origin_y + 148` with 28x14 tile diamonds; alpha \
levels are 60, 100, 150, 160, 210, 220 as named in `settings`, and the low/status icon frames \
use the `iface` sprites in `settings`.\n\
- `speech-balloon`: rectangle width is `text_width + 15`, height is `text_height + 9`, tail \
lines near `(text_width + 15) / 2`, fill alpha 160 (63%); wrap max width 150, space break at \
`max_width - 50`, hyphen past 150, up to 6 lines with 13-pixel line step; sender line is at y 5 \
when shown and adds its width when counting; style colors are the `settings.styles` table.\n\
- `damage-number`: digits come from the HUD sheet `settings.sheet` rects `settings.digit` and \
`settings.miss`; player damage uses `screen_y - 52 - 2 * gender` (miss) and digit x = `screen_x - \
5 - 8 * digits / 2 + 8 * i`; floor/chair variants add 19/14; NPC miss is `(-13, -81)` for \
0.3.29K, digits `(-4, -82)`. All arithmetic is whole pixels.\n\
- `captcha-picture`: noise is `noise_rows` rows in a `noise_width` x `noise_height` square at \
`(noise_x, noise_y)`; each letter is 33x37 at x = `16 + 34 * index + letter_offset_px + \
(sway - sway_min)` with `letter_offset_px` from the per-letter list and `y = 72 - \
letter_y_sub`, black transparent; `hidden_count` decoys use alpha 180 and random offsets; frame \
is chosen from `captcha.frame` (0..40).\n\
- `document-picture`: picture from library 26 with `image_width`/`image_height`, drawn in the \
view rect with source top moved by `16 * scroll` and clipped; arrow rectangles and blink \
timings come from `settings`, using `whole` pixel positions and step 16.\n\n",
    );
    out.push_str(
        "The `settings` map of every special in this export lists its exact keys and formulas; a \
reader should follow those numbers instead of guessing.\n\n",
    );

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

    out.push_str("## Messages, texts and sounds\n\n");
    out.push_str(
        "A status bar message is shown at the bottom of the screen (drawn at `(99, 455)` with the \
`bottom-bar` style when present). An element's `hint` names a message, and actions list the \
messages they show. A message has a `trigger` (hover, click, key, map, server or time), an \
optional `on` map object, optional `when` conditions, a `category` and a `text` template. When \
a category exists the text is shown as `[ Category Label ] Text`; the category's `label` and \
`label_resolved` are in `messages.categories`. `text` is the template and `text_resolved` has \
the `{text:...}` names already replaced by the project's words (value placeholders remain for \
the reading client to fill). `hold` keeps later messages away for a moment; `fixed` marks \
words fixed in the client's code. The bottom bar style is `bottom-bar` when the theme defines \
it.\n\n",
    );
    out.push_str("## Actions and effects\n\n");
    out.push_str(
        "Each action in `actions` carries its `effects` list in file order. An effect has an `effect` name, its fields, and an optional `when` condition list evaluated against the state **before any** effect of the action runs, so two branches of the same switch cannot fire after each other. Effects then run in order; an action without effects only emits an event for the application.\n\n| effect | fields | result |\n|---|---|---|\n| `open` | `screen`, `page` (null or a page) | opens a screen without duplicates, closes every screen in its `closes` list, gives a newly opened screen its first page and scroll 0, and sets `page` when given. |\n| `close` | `screen` (null or a screen) | closes that screen; with `screen` null, closes the screen that triggered the action. |\n| `page` | `screen`, `page` | sets `<screen>.page`. |\n| `set` | `value`, `literal` | writes a literal text, number, flag, list or table. |\n| `toggle` | `value` | flips a flag or 0/1; a missing value becomes true. |\n| `step` | `value`, `by` (default 1), `min`, `max`, `wrap` (default false) | adds `by`, then clamps to `min`/`max`, or wraps inside `min..=max` when `wrap` is true. |\n| `focus` | `element` (null or an element id) | focuses that edit; null clears focus. |\n| `message` | `message` | shows the named status message with its category prefix. |\n| `sound` | `sound` | plays the named client sound. |\n| `select` | `list` (list element id or source value key) | marks the clicked entry `item.selected = true` and clears `item.selected` on the other entries. |\n\n",
    );
    out.push_str("### Values\n\n");
    let mut rows = Vec::new();
    for value in model.values.values() {
        let sample = value.sample.as_ref().map(value_text).unwrap_or_default();
        let mut detail = value.description.clone();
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

    out.push_str("### Actions\n\n");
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

    out.push_str("### Messages\n\n");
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

    out.push_str("## Theme tables\n\n");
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
        ]);
    }
    table(
        &mut out,
        &["style", "face", "size", "color", "color hex", "underline"],
        &rows,
    );

    out.push_str("## Screens in this export\n\n");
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

    out.push_str("## Screen sample and previews\n\n");
    out.push_str(
        "Every screen has a `sample` with `preview` (the name of its `main` preview, or the first \
preview when none is marked main; null when the screen has no previews), `open` (the screens \
drawn beneath it when it opens on its own: the main preview's `open` list, or the screen's \
`behind` surroundings when that list is empty) and `values` (the values and lists of that main \
preview). The sample is always exported, even when `previews` is left out. To open a screen on \
its own, start from the shared value samples (`values[*].sample`, or the type default), overlay \
`screen.sample.values`, and open `screen.sample.open` plus the screen itself, sorted by layer. \
For a window, box, panel, tip or overlay the `open` list is the game screen or menu screen it \
belongs to; for a menu screen with empty `behind` it is empty. The `values` override the shared \
samples, so lists and fields from the preview replace the shared sample contents; hover, \
pressed and focused states are not part of the sample.\n\n\
A screen's `previews` are example states for people designing the screen and for \
comparison with the real client; a client ignores them when it has its own state. Each preview \
has `values` (differences from the samples), optional `hover`/`hovers` (element ids, `list#index` \
entries or `scroll#up`/`#down`/`#thumb` parts), `pressed`, `focused` and `open` (the screens \
beneath it, drawn in layer order with the previewed screen). Previews are left out unless the \
export was asked to include them.\n\n",
    );

    out.push_str("## A small pseudo-code reader\n\n");
    out.push_str(
        "```\n\
read export (gui.json, or gui/shared.xml plus each gui/*.xml)\n\
state = sample values from values, then preview values (or screen.sample.values)\n\
open = preview open screens (or screen.sample.open + the screen)\n\
draw = []\n\
for screen in open sorted by layer:\n\
  if not holds(screen.when, state): continue\n\
  rect = first layout whose when holds, else screen.rect\n\
  for element in screen.elements:\n\
    if element has no parent and not in a list:\n\
      draw_element(element, rect.xy, state)\n\
for item in draw: paint(item)\n\
\n\
draw_element(element, origin, state):\n\
  if not holds(element.when, state) or element.hidden: return\n\
  resolved = element; first case whose when holds overwrites its fields\n\
  pos = origin + resolved.rect.xy\n\
  if resolved.follow: place at pointer/part/entry/object, keep inside inside\n\
  apply shift rules to pos\n\
  draw the kind (sprite, fill, text, edit, list, scrollbar, slider, bar, ...)\n\
  if kind == list: for each visible entry (top = screen.scroll, flow/cell/places):\n\
      with item.* values: for each child element: draw_element(child, entry_xy, state)\n\
  clip drawing to resolved.clip when present\n\
  record hit areas: rect/hit/shape with action, hint, tooltip, sound, drag, drop\n\
```\n\n",
    );

    out.push_str("## Element fields reference\n\n");
    out.push_str(
        "All common fields are written on every element. Optional kind fields are present when \
they apply; defaults (alpha 255, left/top-left alignment, line height 16, down flow, bar max \
100 and length = rect width, direction right) are written into the export. The JSON field \
`bar_background` is the bar's background sprite; `background` on an edit is its background \
flag; `bar_colors` is the bar's color bands. A scrollbar's thumb place is named `position` (a \
number or a value reference). `x`, `y`, `width`, `height` sizes and look fields that hold \
`{\"value\": \"...\"}` are read from the named value at draw time.\n\n",
    );

    element_reference(&mut out, model);

    out.push_str("## Appendix: a small Python reader\n\n");
    out.push_str(
        "Save this 65-line script as `read_export.py` (it only uses the Python standard library) \
and run `python3 read_export.py gui.json` to list the screens, or `python3 read_export.py \
gui.json main-menu` to print every part and click area of one screen with absolute rectangles and \
actions. It also ships beside this guide as `read_export.py`.\n\n```python\n",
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
