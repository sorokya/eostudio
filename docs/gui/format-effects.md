# Effects: what an action does

The format so far says what a screen is and which action a click names, but not
what the action changes. An action stays data: its visible result is a short,
closed list of **effects**. An action without effects only produces an event
(the action key, screen, element and list entry) for the application or a
server connection to handle.

## Where effects live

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

## The closed list

| `effect` | fields | result |
|---|---|---|
| `open` | `screen`, optional `page` | opens a screen without duplicates, closes every screen in its `closes` list, gives a new screen its first page and zero scroll, and sets `page` when given |
| `close` | optional `screen` | closes that screen; without `screen`, the screen that triggered the action |
| `page` | `screen`, `page` | sets `<screen>.page` (the screen's `when` and `case` forms then follow it) |
| `set` | `value`, `literal` | writes a literal text, number, flag, list or table to a value key |
| `toggle` | `value` | flips a flag (or 0/1); a missing value becomes true |
| `step` | `value`, optional `by` (default 1), `min`, `max`, `wrap` (default false) | adds `by` to a number, then clamps to `min`/`max`, or wraps inside `min..=max` when `wrap = true` |
| `focus` | optional `element` | focuses that edit element; omitted clears focus |
| `message` | `message` | shows the named status bar message with its category |
| `sound` | `sound` | plays the named client sound (key from `sounds.toml`) |
| `select` | `list` (list element id or source value key) | marks the clicked list entry selected and clears the other rows' `item.selected` |

All conditions of one action are checked against the state **before** its
effects run, so two `when` branches of the same switch cannot fire after each
other. Effects then run in file order. `set`, `page`, `step`, `toggle` and
`select` emit a `changed` event; opening and closing emit `opened`/`closed`;
`focus`, `message` and `sound` emit their own events.

The text of `message` and the names of `sound` come from `messages.toml` and
`sounds.toml`. Effects never hold code, expressions, random numbers or
network logic: those stay in the application or the server.

## Rules the engine carries itself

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
  list under the pointer, except on menu screens and in trade where the client
  ignores the wheel. A screen's `<screen>.scroll` is clamped to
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
- **Password grid**: the six-by-six keypad is a client input widget rather than
  an edit element; its arrows step `menu.password_grid.grid_column`/`grid_row`,
  select/space append the cell's character to the masked password (16
  characters maximum), delete removes the last one, and typing one of the
  client's info keys opens the information picture box.

## Events for a log

`GuiRun` appends these events as inputs run: `action` (action key, screen,
element and clicked list entry), `message` (key, text, category, hold),
`sound` (key and client sound number), `focus`, `opened`, `closed` and
`changed` (value key). The draw list always comes from `evaluate`, which is the
same screen evaluation the editor previews use.
