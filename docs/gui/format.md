# GUI format (draft 1, 29 December 2026)

The GUI Editor describes every screen of the 0.3.29K client as data: what is drawn, where a click counts, what it
means. The original client has all of this in code; any other client can read the export. This file is the design the
survey, the built-in data, the editor and the export share. Change it here first when something does not fit.

Principles

- **Complete:** everything the client draws or reacts to outside the map scene has an entry. Nothing is dropped
  because it is odd: record it, and note it in the survey.
- **Meaning, not code:** an element names a *value* ("shop.items") or an *action* ("shop.buy"), never a function.
- **Language agnostic:** plain numbers, strings and lists. No expressions to parse except the text template.
- **The picture and the click area are separate**, because the client's often differ.
- Positions are pixels on a 640x480 screen, x right, y down, whole numbers, relative to the parent. Rectangles are
  `[x, y, width, height]`; the client's inclusive tests (`x >= a && x <= b`) become width `b - a + 1`, exclusive ones
  (`x > a && x < b`) become `[a + 1, .., b - a - 1, ..]`.

- Sprite, element, screen, action and message keys are `kebab-case` with dots between groups; value keys are `snake_case` with dots.
- Windows source rectangles (`right`/`bottom` exclusive) become width = right - left, height = bottom - top.

## Files

| File (in a project) | Content |
|---|---|
| `gui/theme.toml` | the named colors and text styles |
| `gui/sprites.toml` | named cut-outs of the interface graphics |
| `gui/screens/<key>.toml` | one screen, panel, window, box or popup |
| `gui/values.toml`, `gui/actions.toml` | values and actions the project adds itself |
| `gui/messages.toml` | every status bar message: what triggers it, its category and its game string |
| `gui/parts.toml` | reusable project parts saved from a selection (name, group, size and `[[part.element]]` entries) |
| `gui/texts.toml` | which string table and line each `{text:...}` name stands for |
| `gui/sounds.toml` | named client sounds (`[[sound]] key`, `name`, `number` = the client's sound file number) |

The client's own data is built into EO Studio (`crates/eostudio-core/presets/gui/`, same files). They
describe the 0.3.29K client. The 0.0.28 client has other sizes in 11 interface graphics, lacks 8 of them and some screens: `presets/gui-0.0.28/` holds the files that differ (same path =
replaces, `removed.toml` has `removed = ["screens/<key>.toml", ..]` for what does not exist), and a project gets the set of its preset. A project without a
file uses the built-in one; the first change writes that file in full; Reset to Client Default removes it.

## theme.toml

```toml
[colors]                     # "#rrggbb"; the client's TColor numbers are 0xBBGGRR, convert them
dialog = "#c8c8c8"
[styles.dialog]              # text styles: font face, point size, color, underline, bold
face = "MS Sans Serif"       # Fonts.cpp: 0 Arial, 1 MS Sans Serif, 2 Forte
size = 8
color = "dialog"             # a color name, or "#rrggbb" where the client has a fixed one
```

## sprites.toml

```toml
[[sprite]]
key = "button.close"         # dots group the names; a readable `name` is shown to people
name = "Close button"
file = 2                     # gfx002
graphic = 127                # resource id in the EGF
rect = [0, 28, 90, 28]
transparent = "black"        # black | none
[sprite.states]              # optional: other cut-outs of the same size
hover = [90, 28, 90, 28]     # normal is `rect`; hover, pressed, disabled, on, off, or any named state
[sprite.frames]              # optional animation or numbered series
count = 4
step = [0, 14]
ticks = 5
slices = [8, 8, 8, 8]        # optional nine-part slices: left, top, right, bottom in pixels
```

`slices = [left, top, right, bottom]` makes a **Resize to Any Size** frame. When an `image` element is drawn at a size
larger or smaller than the sprite's cut-out, the four corners stay at their native size, the top and bottom sides repeat
across, the left and right sides repeat down, and the centre repeats to fill the rest. Each number is measured in pixels
from that side of the cut-out; all zero or a sum wider/taller than the cut-out simply leaves no repeating middle. The picture
picker's `Resize to Any Size` option writes this line for new sprites cut from a graphic.

## screens/<key>.toml

```toml
key = "shop"
name = "Shop"
kind = "window"              # screen | panel | window | box | popup | overlay
rect = [49, 13, 284, 290]    # its place when it opens
draggable = [10, 8, 346, 19] # smallest x, y and largest x, y of the window; absent = fixed
layer = 180                  # drawing order among everything on screen (client's order in RenderMainLoop)
closes = ["locker", "guild"] # screens that opening this one closes
pages = ["menu", "buy", "sell", "craft"]   # states of its own; the current one is the value "<key>.page"

[[element]]                  # in drawing order
id = "close"
name = "Close"
kind = "button"
parent = "footer"            # optional: another element's id
rect = [144, 252, 90, 28]
hit = [144, 253, 91, 27]     # optional: the click area when it differs from rect (screen coordinates of the parent)
sprite = "button.close"
action = "shop.close"
sound = "click"
when = [{ value = "shop.page", not = "menu" }]    # all must hold; { any = [ .. ] } for alternatives
```

Condition tests: `is`, `not` (text, number, true/false, or `{ value = "other.key" }` to compare two values), `more_than`,
`less_than` (number or value), `empty = true/false` (text or list). Instead of a value a condition may name an element of the
screen: `{ hovered = "buy-row" }`, `{ pressed = "ok" }`, `{ focused = "name" }`. That keeps private hover flags of the original client out of the data.
Arithmetic is not possible on purpose: where the client computes something, that is a value with a description of the rule.

A screen is shown while it is open; actions open and close screens (`opens`, `closes`). A screen file may have its own `when` for overlays
that follow a value (the loading picture). `<screen>.page`, `<screen>.scroll` and, inside a list, `item.index`, `item.hovered` and `item.selected` always exist.

Element kinds and their own fields

| kind | fields |
|---|---|
| `image` | `sprite`, `state` (a name, or `{ value = .. }`), `frame` (number or `{ value = .. }` for sprites with `frames`), `alpha` (0-255, 255 = solid, the client's own blend levels), `tile` |
| `fill` | `color`, `alpha`: a filled rectangle |
| `button` | `sprite` with states, `action`, `caption` (text drawn by the client on it) |
| `area` | click area only: `action`, `hint` |
| `label` | `text`, `style`, `color` (overrides), `align` (left, center, right: x is then the left, middle or right point), `wrap` width, `line_height`, `max_lines` |
| `edit` | `value`, `style`, `max_length`, `filter`, `letter_case`, `password`, `multiline`, `editable`, `lines`, `border`, `background`, `strength` |
| `list` | `source` (a list value), `rows`, `columns`, `cell = [w, h]`, `flow` (down, right, inventory); its children are one entry, placed relative to the cell; inside, values start with `item.` (`item.index`, `item.row`, `item.column` and `item.hovered` are added for each entry) |
| `scrollbar` | `target` (list, label or edit id), `up`, `down`, `thumb` (each `{ rect, hit, sprite, action }`), `travel`, `step`, `repeat` (ticks between steps while held), `offset` (value key for the thumb offset in pixels; without it the offset comes from the list scroll) |
| `slider` | `value`, `min`, `max`, `knob = { rect, hit, sprite }`, `travel`: the amount box |
| `bar` | `value`, `max`, `sprite` or `color`, `direction`, `length`, `segments` |
| `picture` | a graphic that depends on a value: `value` (item icon, spell icon, npc, face, background; the value is a graphic or the key of a sprite, see `choices`), `align` (top-left, or center = rect is the box it is centered in), `alpha` |
| `toggle` | `value`, `sprite` with states `on`/`off`, `action` |
| `figure` | a character or npc drawn live: `value`, `direction`, `pose` |
| `group` | only a parent, for a shared `when` or place |
| `special` | something with its own drawing rule (map view, minimap, chat text, speech balloon): `special` = its name, `[element.settings]` = its numbers; the rule is described in words in the export's guide |

Variants of one element: when only some fields change with a state, write them once more under `[[element.case]]` with a `when`; the first case that holds
replaces those fields (any of `name`, `hidden`, `rect`, `hit`, `sprite`, `state`, `text`, `style`, `color`, `action`, `value`, `filter`, `max_length`, ..). So a message box has one OK button, not 26.
Screens whose size changes have `[[layout]]` with `when`, `rect` and `draggable`; the first that holds wins. A `list` may have `places`, the entry positions by number of entries:
`places = { 1 = [[30, 183]], 2 = [[18, 183], [106, 183]] }`.
`tooltip = { screen = "item-tip", at = [76, 50], flip = [630, 63] }`: tips are screens of kind popup, drawn from the same elements, placed at the hovered part.
Style names may be combined with `underline = true`, `bold = true` and `size` on a label.

Values may supply looks: `color`, `style`, `sprite`, `state`, `alpha` and `rect` sizes take `{ value = "item.color" }` (chat lines, tip lines, colored names). A value of type color is a
theme color name or "#rrggbb"; choices list the ones the client uses.
`span = { columns = "item.columns", rows = "item.rows" }` on a list with `flow = "inventory"`: an entry covers several cells and `item.column` / `item.row` say where it lies.
`flow = "down"` with `cell_height = { value = "item.height" }` or `grow = true` on the parent's background covers lists that make their window taller (tips): a sprite with nine-part `slices = [left, top, right, bottom]` repeats its sides and centre to fill that size.
`bar`: `background` sprite, `alpha`, `colors = [{ below = 25, color = "#.." }, ..]` (percent bands, first match).
`follow = { what = "pointer", offset = [x, y], inside = [x, y, w, h], flip = [x, y] }` on a screen or element: it is placed at the pointer, the hovered part (`"part"`), an entry (`"entry"`), a map object
(`"player"`, `"npc"`, `"tile"`) instead of its fixed place, and kept inside a rectangle. Drag pictures, tips, balloons, name labels and the tile cursor use it.
`width` and `height` take a value where the client computes a size (tip frames). `follow` is applied first, then `shift`. `picture` has `state` and `frame` like `image`; `label` and `edit` have `alpha`.
A scroll bar may name `position = { value = ".." }`, the thumb's own place in pixels, where the client keeps it apart from the first row. In previews `hover = "scroll#up"`, `#down`, `#thumb` name its parts.
A scroll arrow with a third look (new lines below) is an `image` on top with `when` and `frame`.

More fields: `clip = [x, y, w, h]` (parent coordinates) cuts off what an element and its children draw. `shift = [{ value = "menu.preview.skin", from = 0, x = 22, y = 0 }]` moves an element by (value - from) times x and y (markers, cursors; whole
numbers, cut off towards zero). `edit`: `filter` = any, letters, digits, letters-digits, name, password, email, amount; `letter_case` = as-typed, upper, lower, first-upper (named so because `case` is the list of variants);
`spaces` = any, single, none; `min`, `max` for amounts. `hover_hit`: the hover area where it differs from the click area. `hit_shape = [[x, y], ..]`: a click area
that is no rectangle. `bar`: drawn length = whole part of `length * value / max`; `segments` rounds it to steps. `drag`: window, item, spell, skill, scroll,
or `none`; `drop`: list of what is accepted, with the action (`{ item = "bank.deposit-item" }`).
`sound`: a key of `sounds.toml` (`key`, `name`, `number` = the client's sound file number). A sprite with `[sprite.frames]`: `frame` is the frame number; a frame outside `count` draws nothing.

Specials are the last resort. Each has a chapter in the export's guide with its rule and settings, and only these names are allowed: `credits-scroll`, `hair-styles`,
`map-view`, `minimap`, `speech-balloon`, `damage-number`, `captcha-picture`
(more only together with their chapter). Backgrounds and artwork chosen at random are `picture` with a value that has `choices`.

Common to all: `id`, `name`, `kind`, `parent`, `rect`, `hit`, `when`, `action`, `right_action`, `double_action`,
`hint` (key of the status bar message shown while the mouse is over it), `tooltip` (id of a tooltip screen), `sound`, `drag` (what can be dragged from it), `drop`
(what can be dropped on it), `anchor` (which screen edges it keeps to when a client uses a larger screen; the
original does not have this, so the built-in data leaves it out). `accept = ["overlapping-click-areas"]` records
that a check finding of that kind is an original quirk (for example two click areas that overlap in the client);
the check reports it only for changed data. Sprite entries accept the same field for bitmap quirks, e.g.
`accept = ["cut-out-outside-bitmap"]` on the client's zero-size generated bar cut-outs and `small-icon--1`.

Previews: a screen file ends with the states worth looking at. They are for people designing the screen, and for the
comparison with the real client; a client ignores them.

```toml
[[preview]]
name = "Buy, long list"
hover = "close"              # optional: the element the mouse is over ("rows#2" is the third entry of a list)
pressed = "scroll.up"        # optional
open = ["main-menu"]        # optional: screens beneath an overlay preview
[preview.values]             # differences from the samples in values.toml
"shop.page" = "buy"
"shop.scroll" = 3
```

Text template: plain text with `{value}` for a value and `{text:Name}` for a line of the client's string tables
(`GameText_BuyItemS` is `{text:game.BuyItemS}`, `DialogText_X` title and body are `{text:dialog.X.title}` and
`{text:dialog.X.body}`). Change of case: `{value|capitalize}`, `|lower`, `|upper`. `{{` is a brace.

## values.toml and actions.toml

```toml
[[value]]
key = "shop.items"
name = "Items shown"
type = "list"                # text | number | flag | choice | color | graphic | figure | list
description = "The rows of the open page: items to buy, to sell or to craft."
sample = [{ "item.name" = "Apple", "item.price" = 5 }]   # invented contents for previews; EO Studio prefers records of the project
fields = [{ key = "item.name", name = "Item name", type = "text" }, { key = "item.icon", name = "Item picture", type = "graphic", description = "..." }]
[[value]]
key = "menu.background"
name = "Menu background"
type = "graphic"
choices = ["menu.background-130", "menu.background-131"]     # sprite keys; the client picks one at random
sample = "menu.background-130"
[[action]]
key = "shop.pick"
name = "Pick a shop row"
description = "Buy or sell: ask for confirmation or an amount. Craft: open the crafting window."
opens = ["amount-box", "message-box", "crafter"]
```

## messages.toml and texts.toml

The status bar at the bottom shows a message when the mouse is over a part, and also after clicks, on the map and on
news from the server (`ShowStatusMessage`, `Ctrl_interface.cpp:591`; drawn at (99, 455), `TMainForm.cpp:3308`). All of
them are data, and their words come from the project's strings.

```toml
[categories.button]          # the client puts "[ Button ] " before the text
label = "{text:game.Button}" # or a literal where the client has one ("Hotkey", "Locker", "Npc")

[[message]]
key = "tab.inventory"
name = "Inventory button"
trigger = "hover"            # hover | click | key | map | server | time
category = "button"
text = "{text:game.SeeInventory}"

[[message]]
key = "door.locked"
name = "Locked door"
trigger = "map"
on = "door"                  # map: door, chest, npc, item, player, warp, board, chair, tile
when = [{ value = "door.key", not = "" }]
category = "warning"
text = "{text:game.DoorIsLocked2} - {door.key_name}"
hold = true                  # optional: keeps later messages away for a moment (HoldStatusMessages)
```

An element's `hint` and an action's `messages = [..]` name messages by key. A message whose words are fixed in the
client's code has them as a literal and `fixed = true`; the editor offers to make it a string, for clients that read the
export. Map objects without a hover message in the original can get one (`trigger = "hover"` with `on`).

```toml
[[text]]
key = "game.SeeInventory"
table = 6                    # string table (datNNN) and line, as the client's Stringunit numbers them
line = 4
```

Texts the client addresses by number only (keyboard layouts, loading tips) get a readable key here as well.

Text drawing uses the strikes in `../bevel/assets/fonts`: `wine-ms-sans-serif.bvf` stands in for MS Sans Serif (8, 10 and 12 pt). Arial uses the closest available strike, `bevel-ui-sans.bvf` (Selawik 9 pt), for its 7 and 10 pt labels and credits.

The editor shows the real words, never the name: pick a string from a list, edit it in place, or open it in its table;
the string tables show where a string is used. The export carries the names, the numbers and the words themselves.

## Proof

`docs/gui/coverage.md` lists every drawing call, click area, text box and screen state of the client with its place in
the data, or the reason why it has none (map scene). A draw recording of the rebuilt client (`target/gui-reference/`,
never committed) is compared with what EO Studio draws from the built-in data: same sprites, same cut-outs, same
places, same texts.
