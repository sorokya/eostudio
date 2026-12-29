# Panels survey — main screen, panels and tips (0.3.29K client)

Source tree: `/home/sorokya/Projects/EO/eo-verity/client/game-0.3.29k/` (`K/` below; the
two client fixes used by the game are in `../adapt/Fixes03.cpp`). All coordinates are
screen pixels on the 640×480 client unless stated otherwise. `TColor` values are
0xBBGGRR and have been converted to `#rrggbb` in the data and below. Alpha levels from
`AlphaBlt`/`BlitClippedAlpha` are 0–255 linear opacity; the percentage is
`round(level × 100 / 255)`. `HalfBlendBlt` is the client's 50% average blend
(`(dst & 0x7BDE) >> 1 + (src & 0x7BDE) >> 1`).

Data written:

- `crates/eostudio-core/presets/gui/sprites.panels.toml`
- `crates/eostudio-core/presets/gui/theme.panels.toml`
- `crates/eostudio-core/presets/gui/values.panels.toml`
- `crates/eostudio-core/presets/gui/actions.panels.toml`
- `crates/eostudio-core/presets/gui/screens/` (23 screen files: `main`, `minimap`,
  `actor-overlays`, `status-icons`, `weakness-popup`, `boss-bars`, `notification`,
  `hud`, `bottom-hud`, `fps`, `drag`, `panel-chat`, `panel-inventory`,
  `panel-spells`, `panel-skills`, `panel-status`, `panel-playerlist`,
  `panel-group`, `panel-settings`, `panel-help`, `panel-news`, `inventory-tooltip`,
  `spell-tooltip` — 1061 elements after conversion to the expanded format).

Shared keys used without defining them here (the `menu` task describes the shared
`Get…Rect` cut-outs and shared `theme.toml` styles): sprites
`iface.chat-mode-icon-0`…`-8`, `iface.small-tab-button-0`/`-1`,
`iface.tab-button-0`…`-10`, `iface.corner-button`, `iface.chat-tab-0`…`-6`,
`iface.inventory-button-2`/`-3`, `iface.list-mode-icon-0`…`-3`; styles `chat-edit`,
`panel`, `panel-list`, `top-bar`. All other values/actions are in the files above.

---

## 1. Screens in words

### Main Game Screen (`screens/main.toml`)

- **Opens/closes:** created at game start; entered on the server's welcome reply with
  `WelcomeReply_EnterGame` (`Packetproces.cpp:265-292`), which adds the chat edit box,
  loads the map and sets `ScreenMode_Game`. `InterfaceController::Logout`
  (`Ctrl_interface.cpp:105-269`) returns to the menu, closes the connection, clears
  lists/edits and resets panels to the chat panel.
- **States:** `play` (normal map view and bottom panel) and `loading`
  (`map->warp_pending || map->loading_map || timed_text_visible`,
  `TMainForm.cpp:1478-1485`). While loading, `RenderGame_MapLoadScreen`
  (`TMainForm.cpp:3413-3481`) draws the `#080808` view fill, the top bar strip and
  corner button, the timed text, and when `map->loading_map` the 40×40 loading box at
  (230, 138) with `"Loading world data [N Kb]"` at (280, 146) and `"Please wait"` at
  (310, 164), all in Arial 7/10 white.
- **Background/frame:** `hud_background` (graphic 101, 640×480) copied on full redraw
  (`TMainForm.cpp:1469-1476`).
- **Map view place:** clip rectangle `[9, 8, 620, 300]` (`Gfx_game.cpp:132-133` kernel
  RECT left 9, top 8, right 629, bottom 308); `BlitClipped` adds (9, 8) and cuts to
  `view_rect [0, 0, 620, 300]`. Ground tiles are placed at
  `(32*col - 32*row + scroll_x + 278, 16*col + 16*row + scroll_y + 134)`
  (`TMainForm.cpp:1589-1594`). The map scene itself (tiles, objects, walls, players,
  npcs, effects) is in the map/actors rendering documentation, not repeated here.
- **Tile cursor:** a 64×32 frame of `tile_cursor` (graphic 124) on the cursor tile;
  frame 0 empty, 1 tile spec/visible player/npc, 2 map item, 3/4 path marker while
  `path_marker_timer > 4` / `<= 4` with alpha level `24*timer + 12` (timer 7→1 gives
  180/156/132/108/84/60/36, 71/61/52/42/33/24/14%); hidden when `ShowGridCursor` is
  off, the tile is blocked or spec 18, or a player menu hover covers it
  (`TMainForm.cpp:1627-1650`, `Mapprotection.cpp:1468-1488`, `Gfx_interface.cpp:637-644`).
- **Screen shake:** quake strength sets duration `3*strength + 10` effect ticks and
  amplitude `4*strength + 10`; every effect pass takes
  `random(amplitude)` with a random sign, applies it as a horizontal `shake_offset`
  to the map view, figures, effects, labels and balloons, and clears it when the
  duration ends (`Ctrl_interface.cpp:693-706, 719-724`, `TMainForm.cpp:1541-1542`).
  The interface and panels do not shake. Described only, no drawing of its own.
- **Timed text:** `ShowTimedText(text, duration)` shows Arial 10 white text centred at
  x = 320, y = 156 while the loading view is drawn; duration decrements once per
  effect pass (`Ctrl_interface.cpp:682-716`, `TMainForm.cpp:3446-3458`). The sleep
  packet uses `"zzzz .."` for 40 ticks (`Packetproces.cpp:2818`).
- **Top status bars and corner button:** see `hud.toml` below.
- **Minimap, actor overlays, status icons, weakness popup, boss bars, notification:**
  separate layers 20–70 in the client's order (`TMainForm.cpp:2385-2448`).
- **Bottom panel:** `RenderGame_BottomPanel` (`TMainForm.cpp:3016-3411`) draws the
  active panel background and contents, then tab buttons, corner hover, status line,
  clock widget, chat input background, chat mode icon and chat edit boxes. Rebuilt
  only when dirty flags are set.
- **Keys on the main screen** (`Sys_keyboard.cpp:452-950`, `Packetproces.cpp:286-290`):
  - `Esc`: clears the focused text box if it has text, else closes the topmost open
    window/box/player menu (`Animationprotector.cpp:409-575`). It does not close a
    panel.
  - `Scroll Lock` or `Print Screen`: `SaveScreenshot` writes `screen/ENDLnnn.BMP` for
    the first free 001–999, plays `SfxSound_ScreenCapture`, then waits 2 ticks
    (`Gfx_interface.cpp:819-855`, `TMainForm.cpp:465, 1299-1305`).
  - `Alt+E` show all bar texts; `Alt+P` request own paperdoll; `Alt+H` hotkeys;
    `Alt+Q` quest progress; `Alt+I` inventory; `Alt+W` player list; `Alt+S` spells;
    `Alt+A` skills; `Alt+C` chat local; `Alt+V` chat global; `Alt+B` chat group;
    `Alt+N` chat system; `Alt+1`…`0`, `-` emotes; `Alt+F` status; `Alt+G` group;
    `Alt+O` settings.
  - `F1`…`F8`: hotkey column 0–7 (row 1 with Shift/Alt; an empty hotkey falls back to
    the spell in that column with verity A033); `F11` sit/stand; `F12` refresh view
    (14-tick delay).
  - `Tab`: with one text box toggles the minimap (unless Alt held); with two or more
    focuses the next box and plays `SfxSound_Select`.
  - `Enter`: sends the chat line or runs a `#`/`@` command; submits other focused
    boxes; `Ctrl+V` pastes into an empty chat line (cut to 128 characters).
  - `Ctrl`/`Space`: attack forward when chat is empty; arrows (and WASD when the
    setting is on) walk.
- **Chat input line:** edit rectangle (120, 309) 470×20, no border/background, max
  128, text colour theme `color_chat_edit` (#000000 default), text drawn at
  (125, 312), single-line overflow shows only the tail, caret at
  `text_width + 127, 314`; clicking a text box focuses it and plays
  `SfxSound_Select` (`Packetproces.cpp:286-290`, `Gfx_edits.cpp:172-380`,
  `TMainForm.cpp:1134-1164`). The client draws the background (98, 309) 491×18
  graphic 130 when the chat edit is dirty.
- **Chat mode icon:** 83×21 from graphic 131 at (16, 309), mode from the first typed
  character: empty 0; `!` 2; `"` or `'` 4; `$` 8 when admin >1; `@` 3 when admin >1;
  `+` 5 when admin >0; `&` 7 when in a guild; `~` 3 when global is allowed (clears
  input on the restricted map with warning, or clears input when global refused);
  otherwise 1; locked chat shows icon 6 (`Gfx_interface.cpp:1068-1143`). It is
  redrawn only when the mode changes.
- **Bottom status line:** background graphic 126 (443×18) at (99, 452), Arial 7 in
  theme `color_bottom_bar` (#000000) at (99, 455), shown for 10 ticks (held 2 ticks
  by `HoldStatusMessages`). `ShowStatusMessage` prefixes `[ Button ]`, `[ Action ]`,
  `[ Warning ]`, `[ Information ]`, `[ Item ]`, `[ Spell ]`, `[ Skill ]` from the
  string table, and literal `[ Hotkey ]`, `[ Locker ]`, `[ Npc ]`
  (`Ctrl_interface.cpp:576-640`, `TMainForm.cpp:3305-3340`). No clipping to the 443
  px background is applied.
- **Clock/status widget:** graphic 120 (86×18) at (543, 452), Arial 7 centred at
  (543, 455), text changes only when the text changes. Mode 0 current time; 1
  elapsed since start (`hh h mm m ss s`, zero padded); 2 `weight / max w`; 3
  `extra // x,y` (`TMainForm.cpp:3334-3395`).
- **Frame-rate overlay:** `RenderFpsOverlay` draws Arial 7 white `frame_rate` at
  (2, 2) after the game screen and before the drag picture; `show_frame_rate` is
  false in the constructor and never turned on (`TMainForm.cpp:124, 3822-3843`).

### Minimap (`screens/minimap.toml`)

- Toggled by the left button at (62, 330), `Tab` with one edit, or the system menu's
  Minimap submenu. `MinimapMode`: 0 toggled (first press small radar, next whole
  overlay, next off), 1 overlay (mode 1), 2 radar (mode 2). On a map with
  `minimap_disabled` it stays off and shows the `ThereIsNoMap` warning; plays the
  button click (`Sys_mouse.cpp:5185-5210`). No clicks inside either minimap.
- **Small radar** (mode 2): 23×23 tiles around the player (radius 11), tiles at
  4 px across/2 px down per step with `VerityRadarSlide`; origin depends on
  `RadarPosition` 0 bottom-left (104, 192), 1 bottom-right (508, 192), 2 top-left
  (104, 10), 3 top-right (508, 10) except top-left while a boss bar shows. Tile
  pieces are 6×4 from graphic 145, half-blended; off-map tiles at alpha 60 (24%),
  npc marks at 160 (63%), player marker at 150 (59%), tile-spec marks at 220 (86%),
  corner mark at 210 (82%). With `MinimapIcons` on, a second pass draws marks;
  `RadarCoords` on writes `x,y` Arial 6 `#c8c8c8` at `(origin_x+42, origin_y+86)`
  (`Gfx_interface.cpp:2705-3047`).
- **Whole map** (mode 1): every tile is a 28×14 diamond with origin
  `-14*cx+14*cy-24`, `-7*cx-7*cy-8` and tile place
  `(14*col-14*row+origin_x+320, 7*col+7*row+origin_y+148)`; grid setting switches the
  edge pictures; own player, other players and npcs by type use inner/mark rects,
  half blended; marks layer uses alpha 220/150 (`Gfx_interface.cpp:3049-3354`).

### Actor overlays (`screens/actor-overlays.toml`)

Short specials pointing to `docs/rendering/actors.md` §3.2–§3.5 for the complete
state variants: name/hover/text labels (MS Sans Serif 8, colours by
`LabelColor_Gray/Silver/LightBlue/Violet/Gold/Cream` and white, 7×9 element icon at
name width + 4, nodes `Gfx_playername.cpp:14-85`, `Gfx_global_sprites.cpp:1344-1428`,
`Sys_player.cpp:338-365`, `Sys_npc.cpp:194-213`); overhead health bars and
damage/miss numbers from the HUD sheet (`Gfx_interface.cpp:325-362`,
`Gfx_global_sprites.cpp:1534-1578`, `Gfx_global_npcs.cpp:216-275`); emote sheet
bubbles (50×50 frames, alpha 170/150/130, `Sys_player.cpp:275-292`); speech balloons
(`Gfx_balloon.cpp` — max width 150, 6 lines, MS Sans Serif 8, bubble size
`text_width+16 × text_height+13`, white fill at alpha 160 (63%), text surface opaque
with black key, outline `#101010`, sender name colours style 0 `#614521`, 1
`#961010`, 2 `#109610`, 3 `#101096`, 4 `#780faa`, 5 `#1e7e78`, 6 `#fff046`, body
`#101010`, duration `text.Length()/3 + 24` ticks; player anchor
`(32x-32y+scroll_x+302-w/2, 16x+16y+scroll_y+76-h-2*gender)`, npc anchor
`(…+302-w/2, …+112-h-head_height)`).

### Status icons (`screens/status-icons.toml`)

16×16 icons from graphic 146 at y = 282, starting x = 18, each `AlphaBlt` at level
140 (55%): boss (`HasBoss`) icon 4, PvP map type icon 3, map attribute 1/2 icon 5,
each advances 18 and counts; after two or more map icons the next x becomes 145 when
the radar is visible at bottom-left (`MinimapPosition 0`) then +10, else if own
shield and weapon +10. Shield icon 1 advances 17, weapon icon 0 advances 18;
spell-target icon 2 at (602, 282) when `IsTargetIconShown` (awaiting target, or
verity A034 cast at npc/player) (`TMainForm.cpp:2390-2441`).

### Weakness popup (`screens/weakness-popup.toml`)

`PopupElement` (`Ctrl_popupelement.cpp:12-130`, shown by
`adapt/Fixes03.cpp:14-20`) appears at (230, 244), 184×38, when a discover (type 3)
spell is aimed at an npc: frame `[0,0,184,38]` from element icon graphic 170, title
`"weakness discovered !"` when weakness > 0 else `"no weakness found"` centred at
x = 100 (not 92), y = 6, white Arial 8; npc name centred at x = 100, y = 17,
`#c4c4bb` Arial 8; weakness icon `[15*w, 39, 14, 17]` (w capped 6) at (x+16, y+12).
Hidden 1500 ms after rendering by wall clock. No clicks/sounds/keys.

### Boss bars (`screens/boss-bars.toml`)

`BossBars(410, 30)`: up to three bars 25 px apart (`Ctrl_bossbars.cpp:1-185`,
`Ctrl_bossbar.cpp:1-191`). Each bar: background `popup_icons` `[0,0,206,5]` half
blended at `(x-9, top+7)`; name on a 190×14 surface (white MS Sans Serif 8, text
width + 20 = `name_width`, drawn at `x + 10*rank + (190-name_width)`, `top-8`, alpha
`200 - 10*blink_frame` = 78%/75%), rank icons 9×9 at `(10*i + x + name_left + 3,
top+3)`; health bar `[0, 3*row+7, 2*percent, 2]` at
`(x+4+2*(100-percent), top+17)` (row 0 green >35%, row 1 yellow 14–35%, row 2 red
<14%; before any health is known a full `GetPercentBarRect(100,3)` at (x+4, top+17)).
An npc with `boss >= 1` gets a bar; a hit starts a zero-percent blink (blink frame 1
at counter 0, back to 0 at 4, counter wraps after 8); bar hides 5000 ms after shown.
No clicks/sounds/keys.

### Notification (`screens/notification.toml`)

`Notification(20, 20)` (`Ctrl_notification.cpp:1-289`) shows the hotkey item or
spell notice for 6 ticks; a new notice while one shows hides it and waits 2 ticks;
`HotkeyNotifications` off shows nothing. Frame from graphic 155: single 50×50 at
alpha 70 (27%), or top 50×45 + bottom 50×16 at alpha 70 with divider 16×1 when two
amounts; item picture (gfx023 `2*graphic+100`) or spell icon (gfx025, frame 1 when
status 0 else 0) at the offsets in the TOML (item picture lands at x+21/y+21 plus
size/amount adjustments; spell at x+17/y+17); status marks 1 not held, 2 no effect,
3 no mana with backing at alpha 150 (59%). Amounts MS Sans Serif 8: x centre
x+32 = 52, first y = 61 (`#dcdcdc`, kind 1 `#d2e0d4`, kind 2 `#bec8e0`), second y =
73 `#bec8e0`; format `+N` or `+NK` from 10000. No clicks/sounds/keys.

### Top bars and corner button (`screens/hud.toml`)

- Top strip drawn after open boxes/windows: stats icon graphic 158 `[331,29,22,14]`
  at (55, 0), click x 55–74 y 0–13 opens character stats and plays `HudBarClick`;
  quest icon `[353,29,22,14]` at (77, 0), click x 75–94 y 0–13 requests quest
  progress at most every 20 ticks and plays `HudBarClick`; frame `[0,0,439,14]` at
  (101, 0); four 20-segment bars (`percent/5`, 20 above 98%) at (125/234/345/454, 4)
  with width `4*segments` from `[24/133/244/353, 18, 80, 5]`; clicking health
  x99–213 y0–10, mana x214–322, stamina x325–433, experience x434–542 toggles its
  numbers for 40 ticks with `HudBarClick`. Text boxes 109×20 at
  (101/210/321/430, 10), text at (104/213/324/433, 14) in MS Sans Serif 8 theme
  `color_top_bar` (`Ctrl_gamebars.cpp:1-333`, `TMainForm.cpp:3275-3395`).
- Corner button graphic 139 39×22 at (590, 328), hover/click x 594–623 y 333–349;
  hover shows `[ Button ] ExitGameAndGo`; click during a warp/download logs out at
  once, otherwise opens the exit message box (`Ctrl_interface.cpp:279-305`,
  `Sys_mouse.cpp:2412-2424`).

### Bottom HUD / tabs / chat input (`screens/bottom-hud.toml`)

- Panel tab buttons from graphic 125, 35×18 at left x = 62 rows y = 330/350/370/390/
  410/430 and right x = 590 rows 350/370/390/410/430; hit areas 37×19 left, 44×19
  right. Left actions: minimap, inventory, spells, skills, chat, status; right:
  paperdoll, hotkeys, player list, group, settings. Hover lights the row and writes
  `[ Button ] <status text>` (`Gfx_interface.cpp:1223-1321`,
  `Ctrl_interface.cpp:311-510`, `Sys_mouse.cpp:3401-3487`). Sounds: button click.
- Friends/ignore buttons from `control_sheet` graphic 127 `[0/17, 259, 17, 16]` at
  (592, 311)/(609, 311); hit areas 18×20 at (598..615)/(616..633, 311..330); open
  the social window on the friend/ignore list with the status hint "use right mouse
  click" (`Sys_mouse.cpp:3489-3519`).
- Status line, clock, chat input, mode icon, edit as described above. Panel/tab
  clicks are blocked while the 5-tick player-list cooldown runs or while an item,
  spell or skill drag is active (`Sys_mouse.cpp:3335-3340`, `Ctrl_interface.cpp:649-660`).

### Drag pictures (`screens/drag.toml`)

- `DrawDraggedItem` (graphic 023 item picture, screen under a 50×102 rect at
  `drag_x-25, drag_y-46` saved and restored): the item picture is half blended at
  `drag_x - half_width, drag_y - half_height` with half width 12 (24 when size > 3)
  and half height `12*size + 12` (`12*size - 36` when size > 3), clipped to screen
  (`Gfx_interface.cpp:2517-2575`). `RenderDrag` draws it after the FPS overlay when
  `dragging` and the inventory panel is active; `RenderDragUndo` restores the saved
  background after the flip. Spell and skill drags are 50×50 saves centred on the
  mouse with 34×32 icon frame 1 half blended at `drag_x-16, drag_y-16`
  (`Gfx_interface.cpp:2577-2709`). Drop targets are recorded in the TOML settings
  (map view and open windows in `Sys_mouse.cpp:2448-2730, 4805-5075`; grid cells and
  buttons in the panel controllers).

### Panel: Chat (`screens/panel-chat.toml`)

- **Opens/closes:** default panel on entering game (or after the news panel if
  welcome news had lines). Open with left tab y410, `Alt+C/V/B/N`, or by clicking
  the tab strip; opening another panel takes its place; no close button for the
  panel. `OpenChatPanel` plays `ButtonClick`, syncs global chat subscription, loads
  graphic 128, shows the `ChatPanelIsNow` status message, invalidates panel and chat
  (`Sys_mouse.cpp:5117-5131`).
- **Tabs:** six tabs (two private talks, local, global, group, system) with a
  441×15 base strip at (122, 433); tab pictures at 125/258 (132×15 wide), 391/435/
  479/523 (43×15) and auto-scroll at 568 (18×15). Click strip y 435–451: private tab
  body (x 125..256; close corner x 125..138) and second (x 258..389; close 258..271),
  local 391..433, global 435..476, group 479..521, system 523..565, auto-scroll
  573..587. Clicking selects/clears unread; private close corner closes and clears
  that tab and switches to the other private tab or local; opening global subscribes
  and other tabs unsubscribe (`Ctrl_chat.cpp:838-930`). Tab labels (MS Sans Serif 8)
  are at x 141/273/406/450/494/538, y 434, text = capitalised private name,
  `scr`, `glb`, `grp`, `sys`; colour theme `color_chat_tab` (#000000),
  active `#ffffff`, unread `#dcc8aa`.
- **Lines:** seven rows at y = 332 + 14*row, text x = 124 + indent, icon at (108,
  y) from graphic 132 13×13 (`GetSmallIconRect`: 0 speech, 1 server, 2 error, 3 map
  notice, 4 announce, 5 experience, 6 warning, 7 lookup, 10 party joined, 11 party,
  12 admin, 16/17 item dropped/picked, 18 out of range, 19 guild, 20/21 arena,
  22 help, 23 system notice; continuation lines use -1). Colour code: 1 private
  `#cdc8a5`, 2 system `#e3e3bb`, 3 warning `#f05a50`, 4 global `#c4c3bb`, 5 admin
  `#e2d7bb`, otherwise default black (`Gfx_interface.cpp:271-284, 1587-1721`).
  Indent for wrapped lines is the sender width; private first line gets speech icon
  1. **Limits:** 7 rows visible, scrollbar offset 0..line_count-7; private/local/
  group/global wrap at 420 px into at most 6 lines with hyphen past width; private
  tabs keep 100 lines (checked before adding up to 6 wrapped lines), local/global/
  group keep 300 (checked `>300` before adding one, so 301 can remain), system keeps
  100 (`>100` before adding, 101; verity A042 wraps it when on). New messages follow
  auto-scroll or when the thumb is at bottom; unread tabs light when not silent.
- **Right-click sender link:** on local/global/group rows x 127–560, y 333–430,
  computes `row = scroll_offset + (y-333)/14`; if a sender exists puts `!sender `
  into the chat input (`Ctrl_chat.cpp:883-917`). There are no URL/hyperlink
  clickables in chat; this is the only line link.
- **Scroll bar:** thumb at 569, `348 + scroll_offset` (16×15, hit y +348..+363),
  up arrow (569, 332) 16×15 hit y 332–347, down arrow (569, 414) hit y 414–429;
  x 569–585; travel 50; held arrow repeats after 4 ticks; wheel scrolls; thumb drag
  maps 0..50 to `(line_count-7)*ratio` (`Ctrl_chat.cpp:130-294, 919-1030`).
- **Keys:** `Ctrl+V` paste in empty chat; `Enter` sends; chat commands `#` (help/
  lookup/find), `@` admin, `+` admin chat, `~` global, `&` guild, `'` party, `!`
  private via `Sys_keyboard.cpp:963-1400`. `Alt+C/V/B/N` open tabs. Sounds: focus
  box plays Select; sending has no dedicated sound; no sounds on tabs/wheel/scroll.

### Panel: Inventory (`screens/panel-inventory.toml`)

- **Opens/closes:** left tab y350 or `Alt+I`; plays `ButtonClick`, loads graphic 144,
  marks items/hover dirty (`Sys_mouse.cpp:5169-5183`). No internal close.
- **Grid:** 17 columns × 4 rows, 26×26 cells at (114, 339). Effective hover/click
  test is `x > 109 && y > 333` with `col=(x-114)/26 0..16`, `row=(y-339)/26 0..3`
  (so x 110–113 and y 334–338 map to cell 0,0); drawn item at
  `(26*grid_x+114, 26*grid_y+339)` (graphic 023 `2*graphic+100`). Hover highlight
  (23×23 from graphic 127 `GetSlotHighlightRect(1/2)`) is drawn for every covered
  cell at `(26*col+col_x+115, 26*row+row_y+339)`; state 2 when the dragged item
  overlaps two or more visible items. Hover sets the item tooltip and status line
  `"name, N weight, [total, ]weight / max carried."`
- **Clicks:** left click on the grid picks up the item and starts a drag immediately
  (plays `ItemPickup`); while dragging, left click drops on the clicked cell (clamped
  so the item fits), swaps with a single overlapping item (plays `ItemPickup`,
  remains dragging), or refuses on 2+; a second click on the same cell within
  `click_ticks < 3` uses the item. Right click cancels drag; with the locker open it
  adds the clicked item to the locker (1 at a time while under 200, else message box);
  otherwise uses the clicked item. `ItemAt` matches item footprint inclusive of
  `size` rows (size ≤3: `rows=size`, so `rows+1` cells high; size >3: `extra_cols=1`,
  `extra_rows=size-4`, so `size-3` rows high). Double click/right click runs
  `UseItem` with class/level/stat/slot/type/map checks and plays item type sound
  (static, coins, potion, hairdye, key, send, book, belt, weapon, armor, accessory,
  jewelry, armlet, pickup, place; refusals 54/55/67 or Denied).
- **Buttons:** Drop at (558, 391) 23×26 from graphic 123 `[46,54,23,26]` (button 2:
  left=23*2? wait GetInventoryButtonRect(button=2,state0): left0,right23,top54;
  hover state1 left23..46; so source `[0,54,23,26]`/`[23,54,23,26]`), hit
  561–584 × 395–418; Junk at (558, 418) button 3 top81, hit 561–584 × 423–446;
  hover writes DragItemToThis / DragItemToThisButton. Drop on a stack asks an amount
  box; single item sends drop; bound item/restricted map shows a message box. Junk
  confirms destroy or asks an amount box; empty button shows the drag hint box.
- **Drag/drop:** item drag picture as above. Dropping on the map view within reach
  drops one or asks an amount box at tile; bound/restricted/protected rules apply;
  out of reach shows `OutOfDropRange` warning + system chat line. Dropping from the
  paperdoll on a free cell sends unequip (cursed message box; no room cancels; right
  click restores the paperdoll slot picture). Trade/bank/locker/chest/hotkeys/
  paperdoll drops are in `Sys_mouse.cpp:2458-2730, 4820-5075`. Saved layout writes 68
  cells (`17x4`) to `LayoutKey_Inventory`.
- **Tooltip:** while hovering without dragging, item tooltip is shown (see below).
  No wheel on the grid itself; wheel over the tooltip scrolls its lines.

### Panel: Spells (`screens/panel-spells.toml`)

- **Opens/closes:** left tab y370 or `Alt+S`; plays `ButtonClick`, loads graphic 162
  (shared with skills), marks dirty/selection (`Sys_mouse.cpp:5235-5249`).
- **Grid/layout:** 8 columns × 2 visible rows (45×52 cells at 203, 339; 4 rows total,
  `top_row` 0..2). Spell icons are 34×32 from gfx025 `icon+100`, frames 0/1 (hover
  frame 1) at `(45*col+207, 52*row+341)`; level progress bar at
  `(45*col+206, 52*row+379)` from control sheet `GetSpellProgressRect(level)` =
  `[0,405,level*0.36,6]` half blended 50% (only level 1..100). Hover frame at
  `(45*col+203, 52*row+339)` from `GetSpellSlotFrameRect(1)` (42×36; state 2 via
  dead `hover_alt_frame`). Selected icon 34×32 at (134, 344). Name cut to 68 px +
  `".."` and centred at x=150, y=378; level at (134, 408) if 0..100, else literal
  `"0"` when nothing selected; skill points at (134, 426).
- **Clicks:** left click grid (x 201–560, y 339–440) selects; clicking the selected
  spell again picks it up (`ItemPickup`, hides the slot); while dragging left click
  places/swaps (saves 32-cell layout), right click cancels; leaving the grid
  (x<190/x>585 or y<339/y>440 except scroll bar x569–585 y332–447) cancels. Right
  click on a slot or a quick third/while-dragging click uses/casts the spell
  (`UseSpell`: held, cooldown 2, mana, casting, action blocked, target type; sounds
  Denied/Exhausted/Select; notification for not held/no mana; status messages and
  chants; bard type 2 opens musician with weapon 49/50, discover type 3 takes target
  under verity A032, party target 3 needs >1 member).
- **Training:** two buttons at (173, 407) and (173, 425) 19×15 from graphic 127
  `GetRaiseButtonRect`, hit x 174–189, y 408–423 / 426–441; both send `TrainSkill`
  for the selected spell; first click opens `"Skill training" / "Do you want to
  train?"`, repeat inside 195 ticks sends directly, cooldown 200 ticks; blink phase
  0..10 while skill points and selection; each button is only shown when
  `skill_points > 0 && selected_spell_id >= 0`.
- **Hover:** x > 201, y > 333, col/row 0..7/0..1 (effective x 202–560, y 334–442);
  status line uses `category + 7` and name; tooltip shown unless dragging.
- **Scroll bar:** positions as spells: thumb at 569, `348+offset` (offset 0..68),
  up (569, 332) hit 332–347, down (569, 432) hit 432–447, travel 68 over top_row
  0..2; wheel one row; held repeats after 4 ticks; thumb drag maps 0..68 to
  `(4-2)*offset/68` (`Ctrl_spells.cpp:95-180, 440-487, 879-900`).
- **Spell tooltip:** `Tooltip(252, 350, 2)`, flip edge (566, 55), bottom limit
  (446, 10), raise -1; see tooltip section.

### Panel: Skills (`screens/panel-skills.toml`)

- **Opens/closes:** left tab y390 or `Alt+A`; plays `ButtonClick`, loads graphic 162
  (`Sys_mouse.cpp:5251-5265`).
- **Layout:** same 8×2 grid/scroll bar/selected icon/name/level/skill points and
  raise buttons as spells, using skill records and `GetSkillSlotFrameRect` (same
  rectangle as spell); no tooltip in this panel (hover only shows the status line
  and frame), and no spell-style casting.
- **Clicks/drag:** left click on a skill selects **and starts dragging at once**
  (`ItemPickup`, hides slot); left click while dragging drops/swaps and saves the
  32-cell layout; a quick second click selects the skill under the cursor; right
  click cancels; leaving the grid cancels if x > 585 or y < 339 or y > 440 except
  scroll bar x569–585 y332–447 (note: x < 201 inside the y band does not cancel in
  the original, unlike spells which also cancel at x < 190). Both training buttons
  send `TrainSkill` for the selected skill with the same confirm/cooldown logic.
- **Hover:** same grid test as spells (x > 201, y > 333); status line category +7
  and name; hover frame drawn.
- **Scroll bar:** same positions/travel 68 as spells.

### Panel: Status (`screens/panel-status.toml`)

- **Opens/closes:** left tab y430 or `Alt+F`; plays `ButtonClick`, loads graphic 134,
  shows `StatusPanelIsNow` status message (`Sys_mouse.cpp:5152-5167`).
- **Values:** 22 labels in MS Sans Serif 8 theme `color_panel` (#c8c8c8): stats at
  x153 y 338/356/374/392/410/428; health/max, mana/max, damage min-max, hitrate,
  armor, dodge at x261 same rows; character name, guild name, weight/max, stat
  points, skill points at x382; gold, experience, experience-to-next-level, karma
  word at x482 (y 374/392/410/428); level at x554 y338. Karma bands: ≤-900 Demonic,
  -899..-500 Doomed, -499..-250 Cursed, -249..-100 Evil, -99..99 Neutral,
  100..249 Good, 250..499 Blessed, 500..899 Saint, ≥900 Pure.
- **Train buttons:** six 19×15 from graphic 127 `GetRaiseButtonRect` at (208,
  337/355/373/391/409/427), hit x 209–226, y 338–353, 356–371, 374–389, 392–407,
  410–425, 428–443; shown when `stat_points > 0`; blinking at phase > 5. Click
  ignores which mouse button (`StatusController::MouseDown` has no button test):
  first click opens `"Character training" / "Do you want to train?"`, a click while
  `train_confirm_ticks` 1..194 sends `TrainStat` immediately and resets 200; 195..199
  ignored. No sounds except the message box/confirm flow.

### Panel: Player List (`screens/panel-playerlist.toml`)

- **Opens/closes:** right tab y390 or `Alt+W`; plays `ButtonClick`, clears list,
  sends online-player request, starts the 5-tick panel click cooldown, loads graphic
  136; no status message (`Sys_mouse.cpp:5134-5149, 3469-3474`).
- **List:** count right-aligned at (580, 332); seven rows at y = 350 + 14*row:
  icon 13×13 at x108 (small icons 12/13/14/15/10/9 for icon types 4/9/5/10/6/other),
  name x124, second text x261, guild tag x405, class x460; text MS Sans Serif 8
  theme `color_panel` / `color_panel_list`. Filter icon 12×12 at (106, 332) from
  graphic 127 `GetListModeIconRect` (mode 0..3), click x 100–115 y 332–347 cycles
  All → Friends → Marked → Guild (only in a guild) → All, plays
  `DialogButtonClick`, sorts/filter and scrolls to top; empty columns show `-`.
- **Right click row:** x 127–560 y 347–444, `row = top_line + (y-347)/14`; puts
  `!name ` into chat. Scroll bar up 350–365, down 432–447, thumb
  `366+offset..+381`, travel 50, wheel and held repeat after 4 ticks. No double click.

### Panel: Group (`screens/panel-group.toml`)

- **Opens/closes:** right tab y410 or `Alt+G`; plays `ButtonClick`, loads graphic
  142, sends `OP_GROUP` list request at most every 50 ticks (`Sys_mouse.cpp:5213-5233`).
- **List:** count right aligned at 580, 332; seven rows at y 350+14*row: leader
  icon 13×13 at x108 (small icon 5 leader, else 9), name x124, level x266, literal
  `"HP"` x325, member state icon 56×10 from graphic 143 `GetGroupIconRect` at (460,
  14*row+351) (0 normal removable, 1 not removable, 2 hovered removable); hover
  x460–520 y350–428 sets hover icon. Health bars via GDI fill x 351..351+percent,
  y 14*row+352..360, colour >40 `#00823c`, 21..40 `#00a4ca`, ≤20 `#ff6432`, with
  black 8-point outline x350..451, y row 351..360; percent not clamped.
- **Click:** x460–520 y350–428 on a removable member plays `DialogButtonClick` and
  sends `OP_GROUP` delete with the member id; no confirmation. Scroll bar as player
  list (up350/down432/thumb366, travel50). `Invite`/`list` cooldowns are counted in
  `Tick`; no other clicks.

### Panel: Settings (`screens/panel-settings.toml`)

- **Opens/closes:** right tab y430 or `Alt+O`; plays `ButtonClick`, loads graphic 147
  (`Sys_mouse.cpp:5267-5281`).
- **Switches:** ten 19×15 markers from graphic 127 `GetSettingMarkerRect(0/1)` in two
  columns x=317/557, rows y=355/373/391/409/427, hit 20 px wide × 16 px high (last
  row 17). Left: Sound, Music, Keyboard Layout, Language, Private Messages. Right:
  Speech Balloons, Shadows, Word Filter, Chat Log, Player Requests. Help button
  31×16 from graphic 122 `GetSmallButtonRect` at (556, 330), hit x558–588 y331–348,
  opens Help panel with `ButtonClick` and hover shows `[ Button ] GameHelp`.
- **Actions:** Sound and Music cycle volume 100→0→50→100 and play
  `DialogButtonClick`; if unavailable (available flag 0) open Confirm boxes
  EnableSound/EnableMusic. Keyboard layout cycles 0..3 (default, Dutch, Swedish,
  French). Language cycles 0..3 and reloads strings. Private Messages sends the
  server packet and toggles. Balloons/Shadows/Requests toggle and redraw. Filter
  cycles Disabled → Normal → Exclusive. Chat Log opens/closes `chatlog.txt`. Labels
  at x222/462, rows y 356/374/392/410/428: Enabled/Disabled or `N% vol.`; keyboard
  name is string table id `layout+254`; language label is always `English`; filter
  label Disabled/Normal/Exclusive. No tooltips on switches beyond the status-less
  hover marker; all text MS Sans Serif 8 theme `color_panel`.

### Panel: Help (`screens/panel-help.toml`)

- **Opens/closes:** only from the settings Help button (or `OpenHelpPanel` called by
  report help lines); plays `ButtonClick`, loads graphic 163 and `help/index.ehf`;
  when already on help reloads the index; status line `GameHelp`
  (`Sys_mouse.cpp:5283-5310`). No tab button of its own.
- **Page format:** `Ctrl_help.cpp:107-205` reads `./help/<page>.ehf`; only lines with
  `<tag>`/`<tag value>` survive; tags `bold`, `link target`, `newline`, `title`
  (title replaces the line with the clicked link's text), `noicon` value hides the
  icon; other lines skipped. Text wraps at 420 px in MS Sans Serif 8 into up to 13
  pieces with a hyphen when past width; first piece of a plain line gets small icon
  1 (13×13 at x108); titles and links are underlined; lines at x124, y 350+14*row;
  colour theme `color_panel_list` (#000000).
- **Clicks:** line x 124–568, y 350–447: `line=(y-350)/14`; if line<7 add
  `top_line`; if its link target nonempty, plays `SfxSound_Select`, records clicked
  text as next title and loads page. No check that line index < line count.
- **Scroll:** up 350–365, down 432–447, thumb `366+offset..+381`, travel 50, wheel,
  held repeat after 4 ticks; hover lights arrows; thumb drag. No double click.

### Panel: News (`screens/panel-news.toml`)

- **Opens/closes:** automatically on the welcome reply when up to 8 news items
  produce lines: loads graphic 148 and shows news; otherwise chat shows instead
  (`Packetproces.cpp:270-295`). No tab button/ftp/shortcut; opening another panel
  replaces it. No clicks on lines.
- **List:** lines wrapped at 420 px into up to 13 pieces; blank line between items;
  first wrapped line of each item gets bullet small icon 1 at x108; text x124,
  y350+14*row, MS Sans Serif 8 theme `color_panel_list`. Scroll as help (up350/
  down432/thumb366, travel50); down arrow also lit while the blinking scroll hint is
  on (`scroll_hint_frame` cycles 0,1,2,3,-1; visible when >1); any scroll click/
  hover clears hint. No sounds.

### Tooltips (`screens/inventory-tooltip.toml`, `screens/spell-tooltip.toml`)

- **Place and flip:** `Tooltip(left, top, fixed=2)`; item `(145, 342)`, flip edge
  x=549 gap=36, bottom limit 446 margin 10; spell `(252, 350)`, flip edge x=566
  gap=55, bottom limit 446 margin 10, raise -1. Frame is `chat_panel_surface` dark
  `#0c0c0c` (graphic 126 `tooltip_background` is only the status-line background)
  at alpha 175 (69%), size `2*pad_x+width × height`, pad 10/4, line height 15, max 6
  shown lines; height 8+15×min(lines,6) with extended tips else 8+15. Position
  `left+anchor_x, top+anchor_y`; item anchor `(26*hover_col_end, 26*hover_row_end)`
  where `hover_col_end = grid_x + (1 if size>3 else 0)` and `hover_row_end = grid_y`;
  spell anchor `(45*last_hover_col, 52*last_hover_row)`. Item `SetVerticalAlign`
  below/above is set from hover_row_end but ignored because `bottom_limit > 0`; the
  bottom rule raises the box when `top+anchor_y+height > 446` by
  `bottom-446+10` (extended tips only). Flip rule: when
  `flip_edge_x > 0 && flip_edge_x < x+anchor_x+width+20`, `left -= 20+width+gap+
  flip_extra`; item flip_extra is 26 for size>3 else 0, spell extra 0.
- **Lines and colours:** colours indexed 0..9: `#e1e1e1`, `#91b7e6`, `#d99cd9`,
  `#fac85a`, `#faaa46`, `#c0bcb0`, `#bebebe`, `#bec8aa`, `#f59191`, `#f5bef0`;
  unset lines start at index 6; default text colour index 0. Item: first line is
  name (`count name` for General/Currency, else `name x count`; `NoName-<id>` if
  empty) colour `special` 0..5 (else 0; paperdoll's `show_cursed` makes special 5
  index 8); with ExtendedTooltip: type word appended to first line, then lines for
  type stats (colour 5 for the type line; stat/damage/resist/requirement lines are
  index 6 unless set): heal +hp/+tp, exp +spec, worn noun, damage/aoe range, element
  damage, add+ hp/tp, plus+/def+/r.dam+ accuracy/evade/armor/return, stat+ up to 4
  (cha uncapped), res+ up to 4, req: class/level or six stats; transformation adds
  two blank lines, skill book adds `'skill name'`. Element icon 7×9 at
  `pad_x+title_width, pad_y+2` capped 6 when `ElementalIcons` on (item always when
  set; spell sets it only after the ExtendedTooltip check, so off leaves the previous
  value). Spell: title colour 0; type line prefix `"type : "` with `aoe` and sizes,
  colour 7 heal / 6 attack / 9 bard/discover; optional damage, element damage,
  amp+/aid+/r.dam+ line, use: tp/sp line; remaining colours index 6. Lines past 6
  scroll by wheel only for the inventory tooltip; spell tooltip has no wheel path.
- **Scrolling/arrows:** `ScrollDown/Up` move `scroll_offset` over `line_count-6`;
  fixed first two lines stay, then `scroll_offset+2..+5` are drawn; down arrow
  `[177,52,6,4]` and up `[177,47,6,4]` from graphic 170 at
  `pad_x+width-2, pad_y+81/21` when >6 lines. `ScrollDown` returns true even at the
  end. Transformation item preview draws current head, arrow `[136,91,8,9]` from HUD
  sheet, transformed head at pad offsets 4/25/36, y+38/41.
- **Hover trigger/limits:** inventory hover shows item tooltip unless dragging;
  tooltip state updates count/hides on zero; spell hover same unless dragging.
  `lines[9]`/`line_colors[12]` have no bounds check in the client.

---

## 2. Coverage

Counts come from grep on the listed files. Command pattern for direct drawing calls:
`grep -nE '(\.|->)(BlitFast|Blt|AlphaBlt|DrawString|TextOut|FillRect|Polyline|RoundRect|LineTo|HalfBlendBlt)\('`
(the prompt's four direct methods are included; GDI draws are counted separately in
the same totals). `BlitClipped*` helpers in `DrawMinimap`/`DrawFullMinimap` and the
map scene are described by the special settings and are not counted as direct
`BlitFast`/`Blt` calls.

**Totals:** 71 drawing entry points (`Draw*`/`Render*` methods, plus Gfx_edits and
Gfx_playername constructors and actor-overlay draw methods) found; all are accounted
for below (the map-scene draw functions themselves belong to `docs/rendering/`).
Direct drawing call lines found: 262 in `Gfx_interface.cpp`, 5 in `Ctrl_bossbar.cpp`,
0 in `Ctrl_bossbars.cpp` (calls its bar's Draw), 6 in `Ctrl_notification.cpp`, 6 in
`Ctrl_popupelement.cpp`, 9 in `Ctrl_tooltip.cpp`, 11 in `Gfx_balloon.cpp`, 3 in
`Gfx_playername.cpp`, 10 in `Gfx_edits.cpp`, and 44 relevant direct calls in
`TMainForm.cpp` (background 1, view fill 1, status icons 6, BottomPanel 23,
MapLoadScreen 12, FpsOverlay 1) = **356 lines, all covered** (0 unexplained gaps; the
only shared/not-executed note is Gfx_edits border/strength branches for other edit
boxes). `AddEdit` grep in the area: `Packetproces.cpp:286` (chat edit) covered by
`bottom-hud: chat-input`; `Sys_edits.cpp:498` is the helper definition; other AddEdit
calls in `Ctrl_game.cpp`, `Ctrl_captcha.cpp`, `Packetproces.cpp` belong to the
windows tasks.

### 2.1 Draw functions

| Element / method | Lines | Covered by |
|---|---|---|
| Gfx_interface.cpp 38 Draw methods (below) | 1069–3470 | screen elements listed per row |
| Ctrl_interface.cpp (no draw functions; status text/none) | — | bottom-hud status-line-text and values |
| Ctrl_chat/inventory/spells/skills/status/playerlist/group/settings/help/news/gamebars .cpp | 0 draw functions | panel elements, list fields and actions |
| Ctrl_bossbar.cpp `BossBar::RenderName`, `BossBar::Draw` | 85–191 | boss-bars: bars, bar-back, bar-rank-1, bar-rank-2, bar-name, bar-health-unknown, bar-health |
| Ctrl_bossbars.cpp `BossBars::RenderNames`, `BossBars::Draw` | 34, 173 | boss-bars: bars, bar-back, bar-rank-1, bar-rank-2, bar-name, bar-health-unknown, bar-health |
| Ctrl_notification.cpp `Notification::Draw`, `DrawAmounts` | 155–289 | notification: frame-single/frame-top/frame-bottom/frame-divider, item-icon/spell-icon, item-mark/spell-mark, amount/second-amount |
| Ctrl_popupelement.cpp `PopupElement::Render`, `Draw` | 69–130 | weakness-popup: frame, weakness-icon, title-discovered/title-none, wording |
| Ctrl_tooltip.cpp `Tooltip::DrawFrame`, `DrawString` | 616–847 | inventory-tooltip / spell-tooltip: frame, lines line-text, scroll-up/scroll-down; inventory-tooltip transform-current-head/transform-arrow/transform-new-head |
| Gfx_balloon.cpp `Balloon::Render`, `Draw` | 122–225 | actor-overlays: speech-balloons |
| Gfx_edits.cpp `DrawEditBoxes`, `DrawCaret`, `DrawBoxes`, `DrawTexts` | 107–380 | bottom-hud: chat-input |
| TMainForm.cpp `RenderMainLoop_Game`, `RenderGame_ViewPort_Frame`, `RenderGame_BottomPanel`, `RenderGame_MapLoadScreen`, `RenderFpsOverlay`, `RenderDrag`, `RenderDragUndo` | 1467–3960 | main, hud, status-icons, panels, bottom-hud, fps, drag (map scene excluded) |
| Gfx_playername.cpp constructor (draws label) | 14–85 | actor-overlays: name-labels / name-label-text / name-label-element |
| Gfx_global_sprites.cpp `DrawNameLabel`, `DrawHealthBar` (overlay; `DrawPlayer*` map actor functions are in actors.md) | 1344–1578 | actor-overlays: name-labels / name-label-text / name-label-element, health-bars, damage-numbers |
| Gfx_global_npcs.cpp `DrawHealthBar`, `DrawDamageNumber` (overlay; `DrawNpc` map actor) | 216–275 | actor-overlays: health-bars, damage-numbers |
| Sys_player.cpp `DrawEmote`, `DrawBalloon`, `DrawHoverLabel`, `DrawTextLabel`; Sys_npc.cpp `DrawBalloon` | 275–365 / 194–213 | actor-overlays elements (name-labels, health-bars, speech-balloons, emotes; damage-numbers special) |

### 2.2 Direct drawing calls (grep list)

| File | Function / calls | Lines | Count | Call lines | Element ids | Status |
|---|---|---:|---:|---|---|---|
| Gfx_interface.cpp | DrawChatModeIcon | 1069-1143 | 2 | 1130, 1137 | bottom-hud: chat-mode-icon; chat.mode and chat.locked values | covered |
| Gfx_interface.cpp | DrawCornerButton | 1144-1154 | 2 | 1147, 1150 | hud: corner-button | covered |
| Gfx_interface.cpp | DrawPlayerListScrollButtons | 1155-1171 | 4 | 1158, 1161, 1164, 1167 | panel-playerlist: scroll | covered |
| Gfx_interface.cpp | DrawSpellScrollButtons | 1172-1188 | 4 | 1175, 1178, 1181, 1184 | panel-spells: scroll | covered |
| Gfx_interface.cpp | DrawSkillScrollButtons | 1189-1205 | 4 | 1192, 1195, 1198, 1201 | panel-skills: scroll | covered |
| Gfx_interface.cpp | DrawChatScrollButtons | 1206-1222 | 4 | 1209, 1212, 1215, 1218 | panel-chat: scroll | covered |
| Gfx_interface.cpp | DrawTabButtons | 1223-1321 | 26 | 1226, 1230, 1234, 1237, 1241, 1244, 1247, 1250, 1253, 1256, 1259, 1262, 1265, 1268, 1272, 1276, 1280, 1284, 1288, 1292, 1296, 1300, 1304, 1308, 1312, 1316 | bottom-hud: tab-* / friends-button / ignore-button | covered |
| Gfx_interface.cpp | DrawPlayerList | 1322-1403 | 13 | 1325, 1329, 1339, 1345, 1351, 1357, 1363, 1368, 1383, 1391, 1393, 1395, 1397 | panel-playerlist: scroll, filter, list row-icon, count, row-name, row-second, row-guild, row-class | covered |
| Gfx_interface.cpp | DrawChatPanel | 1404-1586 | 46 | 1407, 1411, 1421, 1426, 1429, 1431, 1433, 1435, 1437, 1449, 1454, 1457, 1459, 1461, 1463, 1465, 1475, 1481, 1484, 1486, 1488, 1490, 1492, 1502, 1508, 1511, 1513, 1515, 1517, 1519, 1529, 1535, 1538, 1540, 1542, 1544, 1546, 1556, 1562, 1565, 1567, 1569, 1571, 1573, 1578, 1581 | panel-chat: scroll, tab-strip, private1-tab/private2-tab/local-tab/global-tab/group-tab/system-tab, auto-scroll, lines/line-icon/line-text | covered |
| Gfx_interface.cpp | DrawChatText | 1587-1728 | 11 | 1603, 1611, 1619, 1626, 1633, 1640, 1654, 1670, 1687, 1704, 1721 | panel-chat: private1-label, private2-label, local-label, global-label, group-label, system-label, lines | covered |
| Gfx_interface.cpp | DrawStatusValues | 1729-1791 | 22 | 1734, 1735, 1736, 1737, 1738, 1739, 1740, 1743, 1746, 1749, 1750, 1751, 1752, 1754, 1759, 1760, 1761, 1762, 1763, 1764, 1787, 1788 | panel-status: 22 value labels | covered |
| Gfx_interface.cpp | DrawGroupScrollButtons | 1792-1808 | 4 | 1795, 1798, 1801, 1804 | panel-group: scroll | covered |
| Gfx_interface.cpp | DrawNewsScrollButtons | 1809-1826 | 4 | 1812, 1815, 1819, 1822 | panel-news: scroll (hint state noted) | covered |
| Gfx_interface.cpp | DrawHelpScrollButtons | 1827-1843 | 4 | 1830, 1833, 1836, 1839 | panel-help: scroll | covered |
| Gfx_interface.cpp | DrawGroupList | 1844-1877 | 6 | 1847, 1857, 1860, 1865, 1868, 1872 | panel-group: scroll, list leader-icon, remove-icon, remove-action | covered |
| Gfx_interface.cpp | DrawGroupHealthBars | 1878-1943 | 2 | 1907, 1937 | panel-group: list member-health, health-outline-top, health-outline-bottom, health-outline-left, health-outline-right | covered |
| Gfx_interface.cpp | DrawGroupText | 1944-1969 | 4 | 1952, 1960, 1962, 1964 | panel-group: count, member-name, member-level, member-hp-label | covered |
| Gfx_interface.cpp | DrawSettingMarkers | 1970-2019 | 22 | 1973, 1975, 1977, 1979, 1981, 1983, 1985, 1987, 1989, 1991, 1993, 1995, 1997, 1999, 2001, 2003, 2005, 2007, 2009, 2011, 2013, 2015 | panel-settings: *-switch, help-button | covered |
| Gfx_interface.cpp | DrawSettingsText | 2020-2077 | 14 | 2026, 2028, 2030, 2032, 2034, 2036, 2037, 2039, 2044, 2049, 2054, 2064, 2069, 2074 | panel-settings: *-text | covered |
| Gfx_interface.cpp | DrawHelpList | 2078-2098 | 2 | 2082, 2092 | panel-help: scroll, list line-icon | covered |
| Gfx_interface.cpp | DrawHelpText | 2099-2122 | 1 | 2115 | panel-help: list line-text | covered |
| Gfx_interface.cpp | DrawNewsList | 2123-2143 | 2 | 2127, 2137 | panel-news: scroll, list line-icon | covered |
| Gfx_interface.cpp | DrawNewsText | 2144-2161 | 1 | 2155 | panel-news: list line-text | covered |
| Gfx_interface.cpp | DrawInventoryButtons | 2162-2183 | 4 | 2165, 2169, 2173, 2177 | panel-inventory: drop-button, junk-button | covered |
| Gfx_interface.cpp | DrawSpellInfoText | 2184-2216 | 5 | 2202, 2205, 2209, 2212, 2213 | panel-spells: selected-*, skill-points; spell-tooltip: lines | covered |
| Gfx_interface.cpp | DrawSkillInfoText | 2217-2247 | 4 | 2235, 2238, 2242, 2243 | panel-skills: selected-*, skill-points | covered |
| Gfx_interface.cpp | DrawSpellPanel | 2248-2340 | 8 | 2257, 2270, 2280, 2288, 2290, 2311, 2319, 2324 | panel-spells: scroll, grid slot-frame, selected-icon, raise-button-one, raise-button-two, grid | covered |
| Gfx_interface.cpp | DrawSkillPanel | 2341-2430 | 8 | 2350, 2363, 2373, 2381, 2383, 2404, 2412, 2417 | panel-skills: scroll, grid slot-frame, selected-icon, raise-button-one, raise-button-two, grid | covered |
| Gfx_interface.cpp | DrawInventoryGrid | 2431-2506 | 3 | 2464, 2481, 2503 | panel-inventory: highlights list slot-highlight, grid, item-picture; inventory-tooltip: frame, lines line-text | covered |
| Gfx_interface.cpp | DrawDraggedItem | 2507-2576 | 2 | 2548, 2569 | drag: drag-item | covered |
| Gfx_interface.cpp | DrawDraggedSpell | 2577-2640 | 2 | 2612, 2633 | drag: drag-spell | covered |
| Gfx_interface.cpp | DrawDraggedSkill | 2641-2704 | 2 | 2675, 2696 | drag: drag-skill | covered |
| Gfx_interface.cpp | DrawMinimap | 2705-3048 | 1 | 3037 | minimap: small-radar (special minimap) (BlitClipped helpers noted in settings) | covered |
| Gfx_interface.cpp | DrawStatusBars | 3363-3407 | 11 | 3365, 3367, 3369, 3371, 3375, 3379, 3383, 3393, 3396, 3399, 3402 | hud: bars-frame, health-bar, mana-bar, stamina-bar, experience-bar, health-text-box, mana-text-box, stamina-text-box, experience-text-box | covered |
| Gfx_interface.cpp | DrawStatusBarText | 3408-3439 | 4 | 3419, 3423, 3427, 3431 | hud: health-text, mana-text, stamina-text, experience-text | covered |
| Gfx_interface.cpp | RestoreItem/Spell/SkillDragBackground | 3440-3470 | 3 | 3444, 3455, 3466 | drag: drag-item / drag-spell / drag-skill | covered |
| Gfx_interface.cpp | ClearChatPanel (helper) | 990-1020 | 1 | 1017 | inventory-tooltip: frame; spell-tooltip: frame | covered |

| File | Function / calls | Lines | Count | Call lines | Element ids | Status |
|---|---|---:|---:|---|---|---|
| Ctrl_bossbar.cpp | BossBar::RenderName / Draw | 1-191 | 5 | 90, 104, 169, 176, 187 | boss-bars: bars, bar-back, bar-rank-1, bar-rank-2, bar-name, bar-health-unknown, bar-health | covered |
| Ctrl_bossbars.cpp | BossBars::RenderNames / Draw | 1-185 | 0 |  | boss-bars: bars, bar-back, bar-rank-1, bar-rank-2, bar-name, bar-health-unknown, bar-health | covered |
| Ctrl_notification.cpp | Notification::Draw / DrawAmounts | 147-289 | 6 | 200, 213, 233, 242, 273, 281 | notification: frame-single/frame-top/frame-bottom/frame-divider, item-icon/spell-icon, item-mark/spell-mark, amount/second-amount | covered |
| Ctrl_popupelement.cpp | PopupElement ctor / Render / Draw | 12-130 | 6 | 36, 75, 92, 95, 126, 127 | weakness-popup: frame, weakness-icon, title-discovered/title-none, wording | covered |
| Ctrl_tooltip.cpp | Tooltip::DrawFrame / DrawString | 572-847 | 9 | 661, 668, 675, 679, 692, 694, 696, 762, 769 | inventory-tooltip and spell-tooltip: frame, lines line-text, scroll-up/scroll-down; inventory-tooltip transform-current-head/transform-arrow/transform-new-head | covered |
| Gfx_balloon.cpp | Balloon::CreateSurfaces/Render/Draw | 92-225 | 11 | 116, 117, 137, 139, 141, 143, 162, 169, 181, 199, 207 | actor-overlays: speech-balloons | covered |
| Gfx_playername.cpp | PlayerNameGraphics ctor | 14-85 | 3 | 37, 59, 68 | actor-overlays: name-labels / name-label-text / name-label-element | covered |
| Gfx_edits.cpp | EditCanvas::DrawEditBoxes/Caret/Boxes/Texts | 107-380 | 10 | 129, 146, 148, 156, 159, 161, 307, 334, 346, 357 | bottom-hud: chat-input (129,334 execute for chat; setting fields suppress border/background/strength) | covered |
| Gfx_global_sprites.cpp | DrawNameLabel / DrawHealthBar (overlay; player draw functions in actors.md) | 1344-1578 | 0 |  | actor-overlays: name-labels / name-label-text / name-label-element, health-bars, damage-numbers | covered |
| Gfx_global_npcs.cpp | DrawHealthBar / DrawDamageNumber (overlay; DrawNpc in actors.md) | 216-275 | 0 |  | actor-overlays: health-bars, damage-numbers | covered |
| Sys_player.cpp | DrawEmote / DrawBalloon / DrawHoverLabel / DrawTextLabel | 275-365 | 0 |  | actor-overlays: emotes / emote-face, speech-balloons, name-labels | covered |
| Sys_npc.cpp | DrawBalloon | 194-213 | 0 |  | actor-overlays: speech-balloons | covered |

| File | Function / calls | Lines | Count | Call lines | Element ids | Status |
|---|---|---:|---:|---|---|---|
| TMainForm.cpp | RenderMainLoop_Game background | 1470-1478 | 1 | 1473 | main: background | covered |
| TMainForm.cpp | RenderGame_ViewPort_Frame view fill | 1538-1546 | 1 | 1543 | main: map-view | covered |
| TMainForm.cpp | RenderGame_ViewPort_Frame status icons | 2390-2442 | 6 | 2397, 2404, 2411, 2426, 2433, 2439 | status-icons: icons / status-icon | covered |
| TMainForm.cpp | RenderGame_BottomPanel panel/tab/hud | 3016-3411 | 23 | 3024, 3033, 3053, 3055, 3057, 3059, 3061, 3063, 3071, 3096, 3121, 3147, 3173, 3199, 3234, 3253, 3278, 3312, 3321, 3330, 3380, 3390, 3404 | panel backgrounds, panel-status raise, bottom-hud status-line/clock/chat-input | covered |
| TMainForm.cpp | RenderGame_MapLoadScreen | 3413-3481 | 12 | 3415, 3416, 3418, 3420, 3422, 3426, 3429, 3433, 3447, 3457, 3466, 3467 | hud: bars-frame/health-bar/mana-bar/stamina-bar/experience-bar; main: loading-fill/loading-box/loading-text/loading-wait-text/timed-text | covered |
| TMainForm.cpp | RenderFpsOverlay | 3822-3845 | 1 | 3835 | fps: frame-rate | covered |
| TMainForm.cpp | RenderDrag / RenderDragUndo | 3907-3960 | 0 |  | drag: drag-item, drag-spell, drag-skill (calls Gfx_interface helpers, no direct calls found) | covered |

Notes:
- `Gfx_balloon.cpp` GDI lines 137, 139, 141, 143, 162, 169, 181 are inside
  `Balloon::Render` and covered by `actor-overlays: speech-balloons` (`rounded_rect`,
  `tail`, `text_surface` settings).
- `Gfx_edits.cpp` lines 146, 148, 156, 159, 161 (border/background/password strength),
  307 (multiline), 346, 357 (strength) are the shared edit canvas; the chat input has
  `border=false, background=false, single line, no strength`, so for this area's chat
  edit only 129 (caret) and 334 (single-line text) execute; the edit element's fields
  record why the others do not run here. They are covered structurally but shared
  with other windows' edit boxes.
- `Ctrl_bossbars.cpp` has no direct `BltFast`/`Blt`/`AlphaBlt`/`DrawString`; it calls
  `BossBar::Draw`.
- `TMainForm.cpp` relevant 44 direct calls are listed in the last table; lines
  1546–2345 are the map scene's `BlitClipped*` helper calls (not direct
  `BltFast`/`Blt`/`AlphaBlt`/`DrawString`, and documented in
  `docs/rendering/map.md`/`actors.md`); lines 3487–3800 are menu/credits, not this
  area. `RenderDrag`/`RenderDragUndo` call the Gfx_interface drag helpers and restore
  methods (no direct blits).

### 2.3 Click and hover tests

Grep pattern `mouse_x|mouse_y|click_x|click_y|x >=|x <=|y >=|y <=|x >|x <|y >|y <`
found **162 comparison lines** in the controller files (sum below), all mapped to
element hits/scrollbars or the panel behaviour settings:

| File | Grep lines | Element ids |
|---|---:|---|
| Ctrl_interface.cpp | 22 (274–499) | bottom-hud tab-*/friends/ignore + hud corner-button |
| Ctrl_chat.cpp | 32 (267–1011) | panel-chat tabs/private-close/auto-scroll/message-sender-link/scroll + actions |
| Ctrl_inventory.cpp | 14 (719–1517) | panel-inventory grid/drop-button/junk-button/highlights + actions |
| Ctrl_spells.cpp | 13 (168–491) | panel-spells grid/slot-frame/scroll/raise-button-one/raise-button-two + actions |
| Ctrl_skills.cpp | 13 (114–409) | panel-skills grid/slot-frame/scroll/raise-button-one/raise-button-two + actions |
| Ctrl_status.cpp | 6 (165–175) | panel-status raise-str/int/wis/agi/con/cha |
| Ctrl_playerlist.cpp | 6 (267–302) | panel-playerlist list/filter/scroll |
| Ctrl_group.cpp | 10 (281–365) | panel-group list remove-icon/remove-action/scroll + actions |
| Ctrl_settings.cpp | 26 (40–251) | panel-settings 10 switches + help-button |
| Ctrl_help.cpp | 6 (69–101) | panel-help list/scroll |
| Ctrl_news.cpp | 8 (63–286) | panel-news scroll/scroll-hint + actions |
| Ctrl_gamebars.cpp | 6 (169–179) | hud stats-button/quest-button/health-bar/mana-bar/stamina-bar/experience-bar |

Additional click/hover tests outside controllers:

- `TMainForm.cpp:1134-1164` FormMouseDown focuses the clicked edit box (inclusive box
  bounds) and plays Select → `bottom-hud: chat-input` (hit `[120,309,471,21]`).
- `Sys_mouse.cpp:2412` corner click → `hud: corner-button`; `Sys_mouse.cpp:2427-2439`
  top-strip gate and `GameBars::MouseDown` → `hud` bars/buttons + `top-bar-edge`.
- `Sys_mouse.cpp:3384-3398` panel dispatch and `3401-3505` panel/tab/friend/ignore
  clicks (13 button tests) → `bottom-hud` tabs/friends/ignore and the panel
  controllers.
- `Sys_mouse.cpp:4644-4649, 4716-4721` wheel over the inventory tooltip →
  `inventory-tooltip: scroll-up/scroll-down, inventory.tooltip_visible and item_tooltip values`; `Sys_mouse.cpp:4761-4789` wheel over panels (14
  state branches) → each panel's `scroll` element and actions.
- `Sys_mouse.cpp:2448-2730` and `4805-5075` drag/drop branches (spell onto hotkeys,
  item onto map/trade/hotkeys/paperdoll/bank/locker/chest, map drop range and tile)
  → `drag: drag-item / drag-spell / drag-skill` (`settings.drop_targets`), plus
  `panel-inventory` (`inventory.paperdoll-drop`) and the receiving window tasks;
  these are not separate panel hit rectangles. No unexplained gap: the drag pictures
  and inventory/paperdoll-side tests are in `drag.toml`/`panel-inventory.toml`.
- `Sys_keyboard.cpp:464-950` keys (screenshot, Escape, Alt shortcuts, F1–F8, F11/F12,
  Tab, Enter, Ctrl+V, Space) are documented in §1 and `bottom-hud: ui.tab keyboard actions`;
  they are not mouse hit tests.
- `Sys_edits.cpp` lock chat (150 ticks) hides the chat edit and shows locked mode 6
  (`Sys_edits.cpp:1159-1173`, `Gfx_interface.cpp:1128-1131`).

---

## 3. Differences: picture/click mismatches, dead code and bugs

Coordinates and numbers are kept as the client has them.

1. **HUD tab row labels versus actions.** `Gfx_interface.cpp:1226-1316` draws
   `HudButton_Inventory` (0) at (62, 330) and `HudButton_Minimap` (1) at (62, 350),
   but `Sys_mouse.cpp:3401-3414` makes row 0 toggle the minimap and row 1 open the
   inventory. The right rows draw `HudButton_Players` (6) at 350, `Group` (7) at 370,
   `Unused` (8) at 390, `Settings` (9) at 410, `Help` (10) at 430, while
   `Sys_mouse.cpp:3433-3487` make rows 350/370/390/410/430 open paperdoll/hotkeys/
   player list/group/settings. The hover variables in `Ctrl_interface.cpp:311-510`
   follow the row numbers (`players_button_hover` row 350 etc.) while the status
   texts match the actual actions. Data names elements by the action and records the
   drawn row as the sprite key (`iface.tab-button-0`…`-10`).
2. **HUD tab and button picture versus hit areas.** Corner picture 39×22 at (590, 328)
   vs hit 30×17 at (594, 333). Left tabs picture 35×18 at x62 vs hit 37×19; right
   tabs picture 35×18 at x590 vs hit 44×19. Friend/ignore picture 17×16 at 592/609,
   311 vs hit 18×20 at (598..615)/(616..633, 311..330). Settings markers 19×15 vs
   hit 20×16 (last row 17); help button 31×16 at (556,330) vs hit 31×18 at
   (558,331). Inventory buttons picture 23×26 at (558,391/418) vs hit 24×24 at
   (561,395)/(561,423). Raise buttons picture 19×15 at (208,337…) vs hit 18×16 at
   (209,338…). Scroll thumb/arrows are 16×15 but click tests include y+15 (16 rows)
   and x width 17. Chat tabs are drawn 15 px high at y433 but clicked y435–451;
   auto-scroll picture x568–585 vs hit 573–587. Top bar stats icon 22 wide at 55 but
   hit 55–74 (20 px), quest icon at 77 but hit 75–94; bars pictures start at
   125/234/345/454 while hit tests start 99/214/325/434; dead top-edge hit
   546–563 y0–13 consumes clicks. Inventory grid tests include x110–113/y334–338
   as cell 0 due C++ integer truncation toward zero; highlight is drawn offset +1
   x and 23×23. Player/group/help/news row click x starts (127 / 460 / 124 / none)
   differ from text/icon x (124 / 460 / 124). Group remove icon is 56 wide at 460
   but hit extends to 520.
3. **Chat bugs/dead state.** `ChatController` arrays `private_lines[1]`,
   `private_tab_lines[1]`, `last_private_tab_lines[1]`, `private_colors[1]`,
   `last_private_colors[1]` are size 1 (`Ctrl_chat.h:59-63`) but code indexes private
   tab 1/2 (`Ctrl_chat.cpp:218,246,279,351-358,418-419` and
   `Gfx_interface.cpp:1654`), relying on adjacent memory in the original layout.
   `GetScrollbarPosition()` returns `scroll_offsets[active_tab + 5]` instead of
   `scrollbar_positions[active_tab - 1]`, reading past the 6-entry array (same
   adjacent-memory accident). Line limits are checked before appending
   (`Ctrl_chat.cpp:310-322, 466-478, 591-603, 711-723, 351-363`): system can hold 101
   lines, local/global/group 301, private up to 106 after a wrapped add, although
   comments say 100/300. DrawChatPanel passes `-1` continuation icons to
   `GetSmallIconRect(-1)` (`Gfx_interface.cpp:1475,1502,1529,1556`) giving a
   negative-top source rect for local/global/group/system continuation lines.
   `DrawChatModeIcon` leaves `mode` uninitialized when a `$`/`@`/`+`/`&` prefix lacks
   the privilege (`Gfx_interface.cpp:1085-1106`), then uses it as an icon index. The
   private tab 2 code in `DrawChatText` uses `private_lines[active_tab]` and
   `last_private_tab_lines[active_tab]` with index 2; `DrawChatPanel` uses
   `last_private_tab_lines[0]` for the second private tab. Chat has no URL links;
   only right-click sender addressing.
4. **Weakness popup.** Centres at x=100 on a 184-wide surface (true centre 92), so
   titles and names sit 8 px right; icon at x+16 overlaps the name. `Tick` sets
   `redraw_needed = false` when hiding (`Ctrl_popupelement.cpp:113-117`), which can
   leave the popup on screen until another redraw. `clock()` is wall-clock ms.
5. **Boss bars.** `BossBars::ScanNpcs` has `if (false) continue;` and returns 0;
   `BossBar::Show` requires both a different index and a different id (`&&`), so
   some reuses keep an old bar; `FindFreeBar` overwrites slot 2 when all three are
   occupied; health fill moves from the right (`x+4+2*(100-percent)`), i.e. depletes
   from the left; unknown-health bar uses row 3. `health_bar_width * 2.8F` truncates
   to int; no negative/overflow guard beyond ShowHealth clamp.
6. **Notification.** Item status-mark placement adds `mark_y` to the already
   absolute `icon_pos` (`Ctrl_notification.cpp:205-215`), producing the observed
   x+26/y+27-like positions; picture blit adds +8/+9 to `icon_x/icon_pos` again;
   `GetInventoryWideButtonRect` is named for the inventory but is the HUD status
   mark sheet; `NotifyWithStatus` item type uses `item->item_id` rather than the
   passed id in some paths; frame alpha is 70 (27%).
7. **Tooltips.** `lines[9]` and `line_colors[12]` are unbounded in
   `ShowItemCount`/`ShowSpell`; transformations/skill books can write past. Inventory
   `SetVerticalAlign` is dead because `bottom_limit` is non-zero; `hover_row_end` is
   the top row (`grid_y`), not the bottom row, and `hover_col_end` uses the
   extra-column flag; `flip_extra` is 26 for wide items. Spell tooltip has no wheel
   handler, so its scroll arrows/offsets are unreachable for >6 lines. Item and
   spell tooltip frames use `chat_panel_surface` dark fill, not graphic 126
   `tooltip_background`; `tooltip_background` is only the status line. `Measure`
   uses `BeginOffscreenIf(241)`. Element icon for spells is set only after the
   ExtendedTooltip early return, so an off setting can leave the previous element
   value. `ScrollDown/Up` return true at the ends when >6 lines. Tooltip code uses
   `fixed_lines=2` then scrolls `scroll_offset+2..+5`.
8. **Inventory.** Item size loops use `<=`/`+1` rows for sizes ≤3 (`size+1` cells)
   and `size-3` rows for sizes >3; highlight/occupancy math is inclusive. Hover/click
   grid starts 4 px left (x110) and 5 px up (y334) of the drawn cell origin (114,339).
   `cancel_drag` on right click outside grid runs after the locker branch, so a right
   click with locker open adds the cell item even while dragging; `input_enabled`
   gates some clicks; `UseItem` has a duplicated VisualDocument check and repeated
   equip checks; `RestoreLayoutBackup` unused. Drop/junk hit offsets above. Item
   layout save writes 17×4=68 slots; grid cells drawn 26 px.
9. **Spells and skills.** `hover_alt_frame` is never set true (frame state 2 dead).
   `DEFINE_SKILL_SCROLL_DOWN/UP/DRAG` hard-code `row_count = 4` and clamp thumb
   68, even for empty lists; drag picture source clipping for skills resets
   `source_rect.left = 0 - draw_x` instead of adding to the frame 1 left (34),
   unlike spells (`+=`). Skill left click starts dragging at once and stays dragged
   after release without movement (spell needs a second click to pick up); skill
   cancel misses x<201. Spell `ShowSpell` writes type text on the next line with
   `+=`, target_type 2 (party) leaves only `"type : "`, and `type_line` color is set
   only on the title/type lines. Both raise buttons send the same selected spell/
   skill; no lower button exists although two pictures are drawn. Apply progress
   width is truncated `int(progress * 0.36)`, half blended 50% (bar kind cannot
   express opacity; format gap).
10. **Status/settings/help/news/player list/group.** Status raise clicks ignore the
    mouse button; hit rectangles are shifted against pictures and are 16 rows high
    matching y>337/<354 not the 15 px picture. Settings language label is always
    `GameText_English` despite cycling 4 languages; keyboard text uses unnamed
    string ids 254–257; sound/music cycle through 0/50/100 though comments call them
    switches; filter label says Disabled/Normal/Exclusive (no Enabled); markers only
    light on hover, no status hint except Help. Help link click does not check the
    line index against `lines->Count`; title lines keep the bullet icon. News down
    arrow's blinking hint is a separate lit state (2 of every 5 ticks) not in the
    scrollbar sprite; news has no tab button. Playerlist requests online players and
    sets a global 5-tick cooldown that blocks all panel clicks, with no status
    message on open; CycleFilter stops before Guild when not in a guild; guild tag
    comparison lowercases and trims a space. Group health percent is not clamped in
    `SetMemberHealth`, so >100 draws past the 451 outline edge; remove hit extends
    past the 56 px icon; clicks on the name/level do nothing.
11. **Minimap.** Radar tile walk accesses `map->spec_grid[x][y]` after only setting
    `off_map` flags for negative/out-of-range coordinates (negative `x/y` can index
    out of bounds); the width/height guards use `x > width` and `height < y`, both
    inclusive at the far edge. Full-map loops use `>=` against width/height
    (inclusive). Radar tile origin uses `VerityRadarSlide` (0 outside Modern);
    `radar_position` 3 flips to top-left while boss bars are visible. Small radar
    marker uses `GetMarkerRect(2, direction)`; coords text is drawn directly on the
    surface without view clipping. `GetStatusIconLowRect` and `GetMinimapMarkRect`
    overlap rect definitions (status icon low uses row+49..53 height4, minimap mark
    row+48..53 height5 in same strip).
12. **Main/HUD.** `show_frame_rate` is never enabled (dead overlay). `DrawChatModeIcon`
    has the uninitialized `mode` bug above; `DrawChatModeIcon` caches `last_chat_mode`
    and skips redraw on unchanged mode; locked chat icon 6 sets cache 10. Loading
    screen draws the top bars but not bar text boxes/numbers; it also draws corner
    button. Clock text uses integer centring; status line has no clipping and fixed
    443 background. Screen shake moves map/actors/effects/labels/balloons but not
    panels. `ClearChatPanel` fills `chat_panel_surface` with `#0c0c0c` (not the
    tooltip background graphic). `SaveScreenshot` uses relative path with backslashes
    and prints BMPs 001–999; Print Screen polled every 12 ticks.
13. **Weak/ambiguous data.** `InterfaceController` has unused hover booleans
    `unused_flag`, `second_unused_flag`; `chat_locked` lock countdown; `status_icon`
    layout uses `icon_count` only for map icons; `PopupElement.unused` and
    `ChatController.spare_line_list`/`drunk_ticks` (emote every 5 ticks while drunk)
    are side state not drawn; `ChatController.IsDrunk` only exposes the timer.
    `GroupController.requester_id` used by party join/invite message boxes (windows
    task).

---

## 4. Format gaps

The original survey listed these gaps; the expanded format resolved most of them. What
remains after the conversion and recording checks is listed in section 6.

1. **Screen open/visibility and initial screen.** `format.md` has `pages` and
   `closes` on a screen and `opens` on an action, but no screen-level `when` or
   `initial` flag; `pages` current value is implicit. We used a root `group` with
   `when = [{ value = "main.page", is = "play" }]` on overlays/panels, defined
   `main.page` in `values.panels.toml`, and `closes` on every panel to show mutual
   exclusion; pages on `main` and `minimap` select play/loading and small/full.
   Proposal: add screen `when`, `initial_open`, and `default_page`.
2. **Element-level layer/order across screens.** All elements of a screen share one
   `layer`; the client interleaves viewport draws (map → minimap → labels → status
   icons → popup → boss bars → notification → windows → boxes → top bars → corner)
   and bottom panel draws. We split them into 10 overlay screens with layers 10–240
   and one panel screen per panel at 200; proposal: optional per-element `layer` or
   an explicit draw-list order reference in `RenderMainLoop`.
3. **Special drawing rules.** Minimap radar/full overlay, tile cursor, screen fill,
   timed text, screen shake, actor overlays (name label/health bars/damage numbers/
   balloon/emote), status icon row, boss bars, notification frame/icon/amounts,
   weakness icon frame, tooltip frame/lines/position, drag pictures, group health
   bars, chat lines/tab labels, inventory slot hover, panel behaviour. These are
   `special` with all numbers in `[element.settings]` (readable keys and `Get…Rect`
   names in strings); the editor/export needs the named special rules documented in
   its guide. Proposal: formalize the special names and settings schemas (several
   are listed in this survey), and add a reusable `anchor`/`flip`/`offset` model for
   tooltips/popups/balloons rather than opaque strings.
4. **Dynamic positions.** `rect` is static; tile cursor, minimap, boss bars (stacked
   y), notifications, tooltips (anchor/flip/scroll), drag pictures (mouse), popups,
   balloons and actor overlays move by values. `anchor` exists only for client
   resolution; no value-driven `x`/`y`. Proposal: `offset = { value = …, scale = … }`
   or rect expressions over values, plus `flip`.
5. **Scrollbars.** `scrollbar` has fixed `thumb`/`up`/`down` rects and no `hit`,
   `state`, hover/hint state, held-repeat timing, wheel flag or target line count;
   thumb travel differs (50 vs 68) and the news down arrow has a third blinking
   hint state. We used the nearest `rect/sprite` values and recorded travel/hit/repeat
   in each panel's `behavior.settings`; proposal: scrollbar `thumb` position list or
   offset value, `hit` per part, `hint_state`.
6. **Per-item list content and conditional styling.** `list` supports a fixed
   `cell` and one child entry; inventory items span multiple cells/sizes, help lines
   underline titles/links conditionally, chat lines have per-line colours/icons/
   indents, and item/playlist columns have different widths. We used `list` where
   fixed cells fit (player list, group, help/news text, inventory/spell/skill icons
   with `picture`/`bar` children) and `special` for colors/indents/multi-cell
   footprint/markers. Proposal: list item fields usable in child `when`/`color`/
   `style`, variable cell size/flow footprint, and rich inline text spans.
7. **Bar opacity/half blend and per-segment colors.** `bar` has no `opacity`,
   `blend` or per-band colour; spell/skill level bars are `HalfBlendBlt` (50%) and
   group bars are GDI colours by percent. We model spell/skill bars as `bar` with
   full-width sprite (documenting 50% in settings) and group bars as `special`.
   Proposal: `opacity`, `blend = "half"` and conditional colour bands on `bar`.
8. **Text with multiple runs/theme-dependent colours.** Chat lines and tooltip lines
   change colour per code/line and use style tables from theme; labels support one
   style and optional colour override, but not per-run/per-line colours or computed
   values. We used `special` for chat/tab/tooltip lines and theme styles + fixed
   colour styles for labels; proposal: a `spans`/`runs` text field or list `color`
   value binding.
9. **Dynamic shared cut-outs in special settings.** `settings` is free-form; the
   checker does not resolve sprite/value references inside it, so shared getter keys
   in minimap/tooltip/notification settings are documentation strings rather than
   validated references. Proposal: allow `settings` to reference sprites/values with
   a typed schema (or `{ sprite = "…" }` objects) so checks cover them.
10. **Theme colors in values.** `values.toml` has no colour style binding; status
    line/clock use custom styles referencing a theme colour name (`bottom-bar`),
    which assumes the shared `theme.toml` defines it; keyboard layout names are
    unnamed string ids 254–257, represented by a text value (`settings.keyboard-text`)
    because `{text:game.*}` has no numeric-id form. Proposal: document all shared
    colour/style names and add numeric string-table keys (`{text:game.254}` or named
    aliases).
11. **No opacity on special/image composite.** Notification/balloon/tooltip alpha
    levels (70/160/175) are recorded as opacity percent in settings because composited
    specials cannot hold `opacity` per sub-draw; images support `opacity`, but a frame
    with multiple alphas (notification top/bottom at 70, mark at 150) cannot be a
    single sprite. Proposal: allow nested image/group elements inside `special`, or
    `opacity` on image sub-elements with absolute offsets.

---

## 5. Second pass

Every number in the TOML and above was checked a second time against the sources
(Gfx_interface.cpp, Ctrl_*.cpp, Gfx_balloon.cpp, Gfx_playername.cpp, Ctrl_tooltip.cpp,
TMainForm.cpp, Sys_mouse.cpp). Corrections made in that pass (10):

1. `sprites.panels.toml`: stamina/experience bar fill reproduction — experience
   source left corrected from 355 to 353 (`GetStatusBarFillRect(3,20)` left =
   109×3 + 2 + 24 = 353).
2. `screens/main.toml`: tile-cursor path marker alpha list corrected to timers
   7→1 (levels 36,60,84,108,132,156,180; 14–71%) removing the non-drawn timer 0
   entry.
3. `screens/hud.toml`: dead top-bar edge width corrected 20→18 (outer click test
   is x 55–563, so 546–563 only).
4. `screens/bottom-hud.toml`: added inclusive chat edit hit `[120,309,471,21]`
   (x/y ≤ box.x+width / box.y+height).
5. `screens/panel-chat.toml`: private tab body hit areas corrected to exclude the
   14 px close corner (139–256 and 272–389 instead of 125–256/258–389).
6. `screens/minimap.toml`: whole-map origin/mark placement strings corrected to
   separate `origin_x = -14*cx+14*cy-24`, `origin_y = -7*cx-7*cy-8` plus 320/148
   and exact mark +328/+142; removed the vague `?` note.
7. `screens/notification.toml`: fixed the single-frame sprite reference string and
   corrected item/spell status-mark coordinates (the client adds mark_x/mark_y to
   already absolute icon_x/icon_pos, giving about x+26/y+27).
8. `screens/inventory-tooltip.toml`: recorded that `SetVerticalAlign` is ignored
   while `bottom_limit > 0` (removed the incorrect Above/Centered claim), fixed the
   transformation preview condition (no line-count dependency), and fixed the
   return-damage line wording (`Nrd`, not a typo).
9. `screens/boss-bars.toml`: screen rect expanded to `[401,22,230,88]` to contain
   the name drawn 8 px above the bar and rank/name width (410..620).
10. `docs/gui/client/panels.md`/TOMLs: documented chat array-size and
    `GetScrollbarPosition` off-by-one aliases, line-limit off-by-ones (101/301/106),
    status-line prefix literal/Npc, status raise button ignoring mouse button,
    spell target_type 2 type-line quirk, and news hint 2-of-5 timing after reading
    the code again. Also corrected the HUD bar width/segments source positions in
    the documentation to match the sprites above.

---

## 6. Conversion to the expanded format and recording checks (29 December 2026)

All 23 screens, `values.panels.toml`, `actions.panels.toml`, `sprites.panels.toml`
and `theme.panels.toml` were converted to the expanded `docs/gui/format.md`: value
keys are `snake_case`; roots with `main.page` conditions became screen `when`;
`behavior` settings blobs were removed (interaction geometry is in `hit`/`hover_hit`,
`drag`/`drop`, scrollbar `hit`/`step`/`repeat`, and the remaining rules are in value
and action descriptions); and only `map-view`, `minimap`, `speech-balloon` and
`damage-number` remain special. Tips, boss bars, notifications, weakness popup, chat
lines/tabs, inventory grid/highlights, group health bars, drag pictures, tile cursor,
name labels, timed text, status icons, clock, FPS and markers are real elements or
lists. The old screen-absolute top-level rectangles were corrected to be relative to
the screen origin, as the format and evaluator require.

Corrections proved by `target/gui-reference/*.json`:

- Group health fills are `#3c8200` above 40, `#caa400` from 21 to 40 and `#ff6432`
  at 20 or less (the old survey values `#00823c` and `#00a4ca` were wrong).
- Spell and skill level bars are drawn with alpha level 128 (`HalfBlendBlt`), not
  opaque; widths are `floor(36 * level / 100)` (3, 9, 15, 21, 28, 5, 11, 17 for
  the first recorded row).
- The spell tooltip leaks its title colour into the skill-points label while it is
  shown: `panel-spells-hover` records `3` in `#e1e1e1` instead of `#c8c8c8`;
  `panel-skills` keeps `#c8c8c8`. This is a case on the label.
- Scrollbar part pictures are 16x15 (arrows and thumb), while hit tests are 17x16
  for arrows; old parts used 17x16 for the picture rectangles.
- Settings texts are lowercase: `enabled`, `disabled`, `english`, `normal`.
- `panel-inventory-hover` records the item tooltip at 145,342 (104x68) and six text
  rows at 155,346 + 15n, including the two empty rows in `#bebebe`; the spell tooltip
  records 252,351 (103x53), lines at 262,355 + 15n and title `#e1e1e1`, type
  `#bec8aa`, use `#bebebe`.
- Hovered spell and skill icons use frame 1 (`[34,0,68,32]` in gfx025); the frame
  beside the cell is `iface.spell-slot-frame-1` / `iface.skill-slot-frame-1` at
  42x36, recorded before the icons.
- The inventory hover highlight is drawn at cell x + 1, 23x23, with one highlight
  for each covered row of the size-2 item (rows 0, 1 and 2 at y 339, 365, 391).
- Notification frames sit at 29,28 (BlitClipped view offset 9,8 added to the
  Notification(20,20) place); the item icon is 24x23 at 41,34 and the spell icon
  34x32 at 37,37 (frame 1); the amount is centred at x 52, y 61 in `#d2e0d4`.
- The boss bar back sits at 410,45 (view clip offsets added to 401,37), the name is
  at 565,30 with alpha level 200, and the 64 percent health fill is 128x2 at 486,47
  (it depletes from the left, right edge fixed at 614). The recording has no rank
  icon, so its rank count is 0.
- The weakness popup recording calls Show(260, 130); the data keeps the real caller
  default 230,244 in `popup.x`/`popup.y` and the preview sets 260,130. The icon at
  +16,+12 is `[30,39,44,56]` for weakness 2.
- The speech balloon is 86x41 at 276,56 with fill alpha level 160; the name label
  is a 71x14 surface at 284,78. Both use the view clip offsets.
- `main-screen-loading-map` records `"Loading world data [3 Kb]"` with
  `map-size-kb = 3` (3000 / 1024 + 1); the index prose saying 4 Kb is not what the
  client drew.
- Dynamic positions are recorded in values: status icon positions (boss at 18,
  shield 46, weapon 63 in `main-screen-boss-bars`), notification icon/mark offsets,
  tooltip frame/line anchors, path marker coordinates, and preview values/list samples
  equal the recorded contents (including the exact chat, player, group, help, news,
  spell/skill and inventory rows).

Remaining format gaps found during the conversion:

1. `picture` has no `frame`/`state`: hovered spell/skill icons (frame 1) and the
   notification spell icon (frame 1 while status 0, frame 0 while status > 0) cannot
   be expressed as one data-driven element.
2. Scrollbar thumb pixel position is derived from `<screen>.scroll` and the list
   count, but the client keeps independent pixel positions (e.g. chat 25/21/50,
   spells 25, player list 30, empty chat at 50) and the recordings record those
   pixels; there is no scrollbar thumb offset value or pixel mode.
3. Labels have no `alpha`/blend level in the element field set, so the boss bar
   name alpha `200 - 10 * blink_frame` (and its blink) is documented in the value
   description but not drawable from the label element.
4. Tooltip frames need value-driven width and height (`2*pad_x + width`,
   `2*pad_y + 15*min(lines,6)`); `grow` covers a growing list but a plain `fill`
   rectangle cannot take value-driven sizes while remaining valid under the checker
   (rect must be four whole numbers).
5. `follow` offsets are fixed numbers; the dragged item offset depends on the item
   size (`-12`/`-24` x and `-(12*size+12)` / `-(12*size-36)` y). The data uses
   `follow = pointer` plus `shift` over `drag.item_offset_x/y` values, which requires
   a renderer to apply shift after follow.
6. The preview hover syntax for scrollbar sub-parts (`scroll#up`/`scroll#down`) is
   understood by the evaluator but is not described in `format.md`; the preview
   example only shows an element id (and `rows#2`).
