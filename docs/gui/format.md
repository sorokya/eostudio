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

[edit_look.standard]         # text-box look named by elements with `look`; default "standard"
body = "edit.box"            # sprite key for the body, cut to the box width (max 295)
end = "edit.end"             # sprite key for the right end piece
text_offset = [5, 3]         # text origin from the box's top-left
strength = { sprite = "edit.meter", back = "edit.meter-back", fill = "edit.meter-fill", place = [-51, 1], back_place = [-46, -3], fill_place = [-46, -3], alpha = 25, fill_step = 4, words_place = [-27, 2], words = ["weak", "okay", "good", "strong"], colors = ["edits", "edits", "edits", "edits"] }

[edit_look.plain]            # a look without a frame for boxes that draw none
text_offset = [5, 3]

[edit_look.rounded]          # 0.0.28 frames drawn by code instead of sprites
text_offset = [5, 3]
rounded = { radius = [4, 4], fill = "#a58269", line = "#000000", inner_line = "#7d5521" }

[picture_kind.item-icon]     # numeric picture values: graphic file and resource formula
graphic = 23                 # gfx023
multiply = 2
add = 100                    # resource = value * multiply + add

[picture_kind.spell-icon]
graphic = 25
multiply = 1
add = 100
frames = 2                   # frames in the sheet; an element's `frame` selects one
frame_width = 34             # frame step in pixels
crop = [0, 0, 34, 32]        # source crop of frame 0

[picture_kind.memo-item]     # a document preview centered in its element rect
graphic = 23
multiply = 2
add = 100
anchor = [108, 50]           # center point relative to the element's top-left
view = [220, 99]             # clip area for an anchored preview

[picture_kind.memo-npc]
graphic = 21
multiply = 40
add = 61
anchor = [108, 55]
view = [220, 99]
fit = [200, 88]              # keep the frame inside this size, trimming from the center
```

`picture_kind` entries describe every numeric picture value: the graphic file, the resource number as
`value * multiply + add`, the frame count and `frame_width` (the element's `frame` picks a frame), an optional source
`crop`, and an optional `anchor`/`view` for centered document previews (`fit` trims taller/wider frames from the
center). Elements of kind `picture` name their rule with `picture_kind`; sprite-key graphic choices are drawn from
`sprites.toml` first and fall back to their kind.

`edit_look` entries name their sprites by key (`edit.box`, `edit.end`, `edit.meter`, `edit.meter-back`, `edit.meter-fill` are
cuts of gfx002 graphic 173; `edit_look` fields are in `sprites.toml`). The strength meter places its backdrop, back and fill
by offsets from the right edge and the box's top/bottom; `words` and `colors` give the four strength labels by score
(<=4, <=6, <=9, <=10) and their theme colors. `rounded` draws a GDI RoundRect with the measured corners and, when
`inner_line` is set, the two inner highlight lines of the 0.0.28 edit box. Elements of kind `edit` use `look = "plain"` or
another key; without `look` they use `standard`.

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
wheel = false                # optional: the wheel ignores this screen (menu screens, trade)
behind = ["main", "hud", "bottom-hud", "panel-chat"]  # surroundings: screens beneath this one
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
| `edit` | `value`, `style`, `max_length`, `filter`, `letter_case`, `password`, `multiline`, `editable`, `lines`, `look` (theme `edit_look` key, default `standard`), `strength` |
| `list` | `source` (a list value), `rows`, `columns`, `cell = [w, h]`, `flow` (down, right, inventory), `sprite` with `tile = true` draws a picture centered in every grid cell (for slot backgrounds); its children are one entry, placed relative to the cell; inside, values start with `item.` (`item.index`, `item.row`, `item.column` and `item.hovered` are added for each entry) |
| `scrollbar` | `target` (list, label or edit id), `up`, `down`, `thumb` (each `{ rect, hit, sprite, action }`), `travel`, `step`, `repeat` (ticks between steps while held), `offset` (value key for the thumb offset in pixels; without it the offset comes from the list scroll) |
| `slider` | `value`, `min`, `max`, `knob = { rect, hit, sprite }`, `travel`: the amount box |
| `bar` | `value`, `max`, `sprite` or `color`, `direction`, `length`, `segments` |
| `picture` | a graphic that depends on a value: `value` (the value is a graphic number or the key of a sprite, see `choices`), `picture_kind` (theme `picture_kind` key), `align` (top-left, or center = rect is the box it is centered in), `state`, `frame`, `alpha` |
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
`follow = { what = "pointer", keys = [["pointer.x", "pointer.y"], ..], offset = [x, y], inside = [x, y, w, h], flip = [x, y] }` on a screen or element: it is placed at the pointer, the hovered part (`"part"`), an entry (`"entry"`), a map object
(`"player"`, `"npc"`, `"tile"`) instead of its fixed place, and kept inside a rectangle. `keys` are the value pairs tried in order for a preview when the runtime has no pointer/tile/part origin. Drag pictures, tips, balloons, name labels and the tile cursor use it.
`width` and `height` take a value where the client computes a size (tip frames). `follow` is applied first, then `shift`. `picture` has `state` and `frame` like `image`; `label` and `edit` have `alpha`.
A scroll bar may name `position = { value = ".." }`, the thumb's own place in pixels, where the client keeps it apart from the first row. In previews `hover = "scroll#up"`, `#down`, `#thumb` name its parts.
A scroll arrow with a third look (new lines below) is an `image` on top with `when` and `frame`.

More fields: `clip = [x, y, w, h]` (parent coordinates) cuts off what an element and its children draw. `shift = [{ value = "menu.preview.skin", from = 0, x = 22, y = 0 }]` moves an element by (value - from) times x and y (markers, cursors; whole
numbers, cut off towards zero). `edit`: `filter` = any, letters, digits, letters-digits, name, password, email, amount; `letter_case` = as-typed, upper, lower, first-upper, name (named so because `case` is the list of variants; `name` uppercases the first letter and keeps at most two capitals in a row and after a space like `EditCaseMode_Name`);
`spaces` = any, single, none; `min`, `max` for amounts. `hover_hit`: the hover area where it differs from the click area. `hit_shape = [[x, y], ..]`: a click area
that is no rectangle. `bar`: drawn length = whole part of `length * value / max`; `segments` rounds it to steps. `drag`: window, item, spell, skill, scroll,
or `none`; `drop`: list of what is accepted, with the action (`{ item = "bank.deposit-item" }`).
`sound`: a key of `sounds.toml` (`key`, `name`, `number` = the client's sound file number). A sprite with `[sprite.frames]`: `frame` is the frame number; a frame outside `count` draws nothing.

Specials are the last resort. Each has a chapter in the export's guide with its rule and settings, and only these names are allowed: `credits-scroll`, `hair-styles`,
`map-view`, `minimap`, `speech-balloon`, `damage-number`, `captcha-picture`
(more only together with their chapter). Backgrounds and artwork chosen at random are `picture` with a value that has `choices`.

Common to all: `id`, `name`, `kind`, `parent`, `hidden`, `in_front` (draw above every normal element, even later
screens, as the client's inventory buttons do over the item tooltip), `rect`, `hit`, `when`, `action`, `right_action`, `double_action`,
`hint` (key of the status bar message shown while the mouse is over it), `tooltip` (id of a tooltip screen), `sound`, `drag` (what can be dragged from it), `drop`
(what can be dropped on it), `anchor` (which screen edges it keeps to when a client uses a larger screen; the
original does not have this, so the built-in data leaves it out). `accept = ["overlapping-click-areas"]` records
that a check finding of that kind is an original quirk (for example two click areas that overlap in the client);
the check reports it only for changed data. Sprite entries accept the same field for bitmap quirks, e.g.
`accept = ["cut-out-outside-bitmap"]` on the client's zero-size generated bar cut-outs and `small-icon--1`.

`behind` names the surroundings of a screen: windows, boxes, panels and tips list the game screen and its HUD/panel,
menu boxes the menu screen, tooltips their owner screen. Previews without `open`, the editor's Show Game Screen
backdrop, Try It (`Contents::open_with_behind`, `GuiState::open_with_behind`) and the example page use it.
This is the layout the screen sits in; it does not change which screens an action opens or closes.

Previews: a screen file ends with the states worth looking at. They are for people designing the screen, and for the
comparison with the real client; a client ignores them. A preview's `open` replaces `behind` when the state records a
different set of surrounding screens.

```toml
[[preview]]
name = "Buy, long list"
main = true                  # optional: the preview that best shows the screen (tree/example/editor first look)
hover = "close"              # optional: the element the mouse is over ("rows#2" is the third entry of a list)
pressed = "scroll.up"        # optional
open = ["main-menu"]        # optional: screens beneath an overlay preview; absent uses the screen's `behind`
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
name = "Shop Items"
type = "list"                # text | number | flag | choice | color | graphic | figure | list
description = "The rows of the open page: items to buy, to sell or to craft."
details = "Up to five rows; page contents and price rules from Ctrl_shop.cpp:10-20."   # optional: exact rule, formula, limits and source reference
sample = [{ "item.name" = "Apple", "item.price" = 5 }]   # invented contents for previews; EO Studio prefers records of the project
fields = [{ key = "item.name", name = "Item name", type = "text" }, { key = "item.icon", name = "Item picture", type = "graphic", description = "..." }]
[[value]]
key = "menu.background"
name = "Menu Background"
type = "graphic"
choices = ["menu.background-130", "menu.background-131"]     # sprite keys; the client picks one at random
sample = "menu.background-130"
[[action]]
key = "shop.pick"
name = "Pick a Shop Row"
description = "Buy or sell: ask for confirmation or an amount. Craft: open the crafting window."
details = "Buy checks weight, room and gold; craft opens the crafter window (Ctrl_shop.cpp:120-160)."
opens = ["amount-box", "message-box", "crafter"]
```

`name` is Title Case and unique among the values and actions. `description` is one plain sentence
for a game designer (what the item is, when it shows), no longer than about 100 characters, with
no code names, file names, formulas or raw keys. `details` is optional and keeps the exact rule,
formula, limits and source reference (`file:line`) for people who write a client.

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

Text drawing uses the strikes in `../bevel/assets/fonts`: `wine-ms-sans-serif.bvf` is the exact MS Sans Serif (7, 8, 10 and 12 pt); `bevel-arial-metric.bvf` (bevel Metric Sans, Liberation Sans) is metric-compatible with Windows Arial at its 6 to 20 pt sizes and has the same advances on every recorded text line. The Arial line top is shifted to the Windows cell's ascent. Wrapping measures with the caller's `TextMetrics` (the renderer's strikes), not a table of its own.

The editor shows the real words, never the name: pick a string from a list, edit it in place, or open it in its table;
the string tables show where a string is used. The export carries the names, the numbers and the words themselves.

## Effects: what an action does

The format so far says what a screen is and which action a click names, but not
what the action changes. An action stays data: its visible result is a short,
closed list of **effects**. An action without effects only produces an event
(the action key, screen, element and list entry) for the application or a
server connection to handle.

### Where effects live

Logically an action has an `effects` list. In the built-in data the lists are
kept in one file per survey area so that the action files stay readable and
disjoint:

```
gui/effects.<area>.toml        # effects.menu.toml, effects.windows-a.toml, ...
```

```toml
[[effect]]
action = "shop.show-buy"
effect = "page"
screen = "shop"
page = "buy"

[[effect]]
action = "shop.show-buy"
effect = "set"
value = "shop.scroll"
literal = 0

[[effect]]
action = "settings.cycle-filter"
when = [{ value = "settings.filter_text", is = "disabled" }]
effect = "set"
value = "settings.filter_text"
literal = "normal"
```

Every entry names the `action` it belongs to, the `effect`, its fields and an
optional `when` condition list in the same syntax as screen conditions
(`{ value = "..", is = ".." }`, `{ any = [..] }`, `hovered`, `pressed`,
`focused`, `more_than`, `less_than`, `empty`). The action itself and the
clicked list entry are available to conditions and to the `select` effect.

### The closed list

| `effect` | fields | result |
|---|---|---|
| `open` | `screen`, optional `page` | opens a screen without duplicates, closes every screen in its `closes` list, gives a new screen its first page and zero scroll, and sets `page` when given |
| `close` | optional `screen` | closes that screen; without `screen`, the screen that triggered the action |
| `page` | `screen`, `page` | sets `<screen>.page` (the screen's `when` and `case` forms then follow it) |
| `set` | `value`, `literal` or `value_from` | writes a literal or the value named by `value_from` (`item.index`, `element.index`/`element.suffix`, or a value key) to a value key; numeric sources take optional `multiply`, `add`, `base`, `base_multiply` (adds `base * base_multiply`) and `max_from` (skips when the result is above that value) |
| `toggle` | `value` | flips a flag (or 0/1); a missing value becomes true |
| `step` | `value`, optional `by` (default 1), `min`, `max`, `wrap` (default false) | adds `by` to a number, then clamps to `min`/`max`, or wraps inside `min..=max` when `wrap = true` |
| `focus` | optional `element` | focuses that edit element; omitted clears focus |
| `message` | `message` | shows the named status bar message with its category |
| `sound` | `sound` | plays the named client sound (key from `sounds.toml`) |
| `select` | `list` (list element id or source value key) | marks the clicked list entry selected and clears the other rows' `item.selected` |
| `keypad` | `operation` (`select`, `space`, `delete`), `value`, optional `column`, `row`, `max_length` | applies a password-grid keypad choice to the masked password value |
| `type` | `element`, `text` | appends `text` to the named edit element using its filter, spaces and length rules |

All conditions of one action are checked against the state **before** its
effects run, so two `when` branches of the same switch cannot fire after each
other. Effects then run in file order. `set`, `page`, `step`, `toggle` and
`select` emit a `changed` event; opening and closing emit `opened`/`closed`;
`focus`, `message` and `sound` emit their own events.

The text of `message` and the names of `sound` come from `messages.toml` and
`sounds.toml`. Effects never hold code, expressions, random numbers or
network logic: those stay in the application or the server.

### Rules the engine carries itself

Some client behaviour is not an action effect because it is a property of an
element kind or of the input system, shared by every screen:

- **Edits**: typing applies the element's `filter`, `spaces`, `letter_case`,
  `max_length`, `password` masking and amount `min`/`max` (typing caps at max;
  Escape resets an amount box to its minimum, otherwise clears it).
  Backspace removes the last character; Tab moves focus between the visible
  edits (Shift+Tab backwards); Enter inserts a line break in a multiline edit
  and closes a message box otherwise; Escape clears first and then closes the
  topmost window, box or popup. Clicks on an edit focus it.
- **Scroll bars**: an arrow click runs its action and, while held, repeats after
  `repeat` ticks and then every tick (`tick` is the only clock). The thumb drags
  over 0..`travel`; the first row is
  `floor((rows - visible) * offset / travel)` and the scrollbar's `offset`
  value (or `position` value) follows the thumb. Wheel scrolls the topmost
  list under the pointer, skipping screens with `wheel = false` (the menu
  screens and trade). A screen's `<screen>.scroll` is clamped to
  `rows - visible` after every change.
- **Sliders**: dragging the knob maps the pointer over the track to the
  slider's value using `min`, `max` and `travel`. The amount box also keeps
  `game.amount_text` and `game.amount_slider_offset` in step with the client's
  `(max-1) * offset / 107 + 1` formula.
- **Windows**: dragging an element with `drag = "window"` moves its screen,
  clamped to the active `[[layout]]`'s or the screen's `draggable` rectangle
  `[min_x, min_y, max_x, max_y]`; the position is kept while the screen is
  open.
- **Drag and drop**: `drag = "item"`, `"spell"` and `"skill"` start a drag on
  press; releasing over an element whose `drop` has a matching kind runs that
  rule's action with the target entry (`entry` in the action event). Dropping
  outside cancels without an action.
- **Hover surfaces**: pointer movement uses the topmost open screen and the
  element's `hover_hit` for hover while clicks use `hit`. `hovered`, `pressed`
  and the list entry forms (`items#3`, `scroll#up`) drive the previews,
  pressed pictures, hints and `when` conditions. Hovering a new `hint` shows
  that message (category prefix included) for ten ticks; a message with
  `hold = true` keeps later messages away for two more ticks.
- **Tooltips**: hovering an element with `tooltip = { screen = ".." }` makes
  the popup screen draw above the other screens while hovered; `follow` places
  drag pictures, tooltips and tile cursors from the pointer, hovered part or
  entry. The `at`/`flip` values describe the client's base place and flip edge
  for the data and the editor; a tooltip screen draws from its value-driven
  `shift` and `follow` rules.
- **Password grid**: the six-by-six keypad layout is the client's input widget;
  the screen's actions use the `keypad` effect (select/space/delete, configured
  with the column/row value keys and maximum length), while its arrows step
  `menu.password_grid.grid_column`/`grid_row` and typing one of the client's
  info keys opens the information picture box.

### Events for a log

`GuiRun` appends these events as inputs run: `action` (action key, screen,
element and clicked list entry), `message` (key, text, category, hold),
`sound` (key and client sound number), `focus`, `opened`, `closed` and
`changed` (value key). The draw list always comes from `evaluate`, which is the
same screen evaluation the editor previews use.

## Proof

`docs/gui/coverage.md` lists every drawing call, click area, text box and screen state of the client with its place in
the data, or the reason why it has none (map scene). A draw recording of the rebuilt client (`target/gui-reference/`,
never committed) is compared with what EO Studio draws from the built-in data: same sprites, same cut-outs, same
places, same texts.
