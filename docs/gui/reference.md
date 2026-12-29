# Client GUI reference

This document describes how the reference captures of the original 0.3.29K and 0.0.28 clients are made, the format
of the captures, and the screens and states covered. The captures themselves contain game data and are written only
to `target/gui-reference/` (0.3.29K) and `target/gui-reference-0.0.28/` (0.0.28), both git-ignored; the changes to a
copy of eo-verity that produce them are in [reference.patch](reference.patch).

The 0.3.29K reference run produced **469 pictures and 469 drawing-call records** (`index.json` lists them all). Two
runs of the same binary produce byte-identical PNG, JSON and index files (checked with `diff -rq` and SHA-256
hashes). The captures were regenerated after the recorder state fixes listed below; the earlier r9-fonts fixes
changed 43 PNG/JSON files (`credits-scrolling` PNG, `loading-updating-skills`, `login-plain-*`,
`menu-message-progress*`, `password-reset-*`, `signup-code-*` and `window-paperdoll-close-hover`), and the
r9-core round 4 fixes changed another **54 PNG/JSON pairs** (listed under [Recorder state fixes
(r9-core round 4)](#recorder-state-fixes-r9-core-round-4)); `index.json` is unchanged and no other capture file was
rewritten.

The 0.0.28 reference run produced **405 pictures and 405 drawing-call records** in `target/gui-reference-0.0.28/`
(two runs are byte-identical, checked with `diff -rq`). It uses the same driver states and names where the 0.0.28
client has the corresponding screen or control; see [0.0.28 client reference](#0028-client-reference) for what
differs. The earlier r9-fonts fixes changed `credits-scrolling` PNG, `loading-updating-skills`, `login-plain-*`
PNGs and `menu-message-progress` (9 files); the r9-core round 4 fixes changed another **33 PNG/JSON pairs** (7
quest, 6 learn, 11 input-form and 9 message/large-message captures); `index.json` is unchanged.

## How the reference is made

1. **Copy of the client.** `eo-verity` (read only) is copied to
   `~/.cache/eostudio-build/gui-reference/eo-verity`. Only that copy is built and changed; the changes are in
   `reference.patch`.
2. **Data.** The 0.3.29K client's data files are placed in `assets/` beside the built program. The client's
   `config/setup.ini` points at `127.0.0.1:1` (a closed loopback port) with fullscreen off and the intro and softpad
   enabled. `Endless.exe` is an empty placeholder, as the platform entry creates it: only its name is checked. The
   fonts are the pre-generated `.eofont` files (Arial and MS Sans Serif, sizes 7-20, regular and bold) in
   `assets/verity/fonts`.
3. **Build.** The 0.3.29K client is built natively with CMake and g++ (the machine has no clang):

   ```sh
   cmake -S . -B build/bootstrap -G Ninja -DCMAKE_BUILD_TYPE=Release -DVERITY_TOOLS_BOOTSTRAP=ON \
     -DVERITY_BUILD_SERVER=OFF -DVERITY_BUILD_TESTS=OFF
   nice -n 19 ionice -c 3 cmake --build build/bootstrap --parallel 4
   cmake -S client -B build/client-native-debug -G Ninja -DCMAKE_BUILD_TYPE=Debug \
     -DCMAKE_C_COMPILER=gcc -DCMAKE_CXX_COMPILER=g++ -DVERITY_UNINIT_PROBE= \
     -DVERITY_GUARD_ALLOW_LAN=OFF -DVERITY_OPERATOR_BUILD=OFF -DVERITY_DESKTOP_CLIENT=OFF \
     -DVERITY_TEST_HOOKS=ON -DVERITY_CLIENT_GAME=OFF -DVERITY_CLIENT_GAME_0329K=ON \
     -DVERITY_SDL3=ON -DVERITY_CLIENT_TOOL=$PWD/build/bootstrap/bin/verity-clientdev \
     -DVERITY_CLIENT_PROBE=OFF -DVERITY_CLIENT_TESTS=OFF
   nice -n 19 ionice -c 3 cmake --build build/client-native-debug --target verity_client_0329k --parallel 4
   ```

   `verity-clientdev` turns `TMainForm.dfm` into code. `client/cmake/SDL3.cmake` uses the system SDL3 when one is
   installed (3.4.22 here) and falls back to the project's pinned release otherwise.
4. **Run.** The driver runs inside the built program under SDL's offscreen video driver and dummy audio driver:

   ```sh
   SDL_VIDEODRIVER=offscreen SDL_AUDIODRIVER=dummy VERITY_RANDOM_SEED=1 VERITY_GUI_REFERENCE=1 \
     VERITY_EXIT_AFTER_MS=240000 nice -n 19 ionice -c 3 \
     build/client-native-debug/verity_client-0.3.29k assets
   ```

   It writes into `/home/sorokya/Projects/EO/eostudio/target/gui-reference/` (override with
   `VERITY_GUI_REFERENCE_OUT`). `VERITY_GUI_REFERENCE` also freezes the program clock (`clock()` returns 1000),
   `Now()`/`Time()` (29 December 2025, 12:00:00) and libc `time()`; `VERITY_RANDOM_SEED=1` fixes every random
   choice. The driver sets the client's controllers directly (no server connection or packets): each state is set,
   the lazily loaded graphics are primed off the record, then one clean frame is drawn and recorded.
5. **Pictures.** The offscreen 640 x 480 surface is saved as a BMP and converted to PNG with
   `magick … -strip -define png:exclude-chunks=date,time` (so the PNG bytes carry no timestamps).

## Record format

Each `<screen>-<state>.json` is a JSON array of drawing calls in the order they were made onto the offscreen
surface. Every record has `id` (1-based in the file), `kind` and `map_scene` (true for calls of the map view:
tiles, shadows, map objects, items, npcs, players, effects and the map's own view fill; UI overlays, minimaps,
windows, boxes and panels are false).

| Kind | Fields |
|---|---|
| `blit` | `x`, `y`, `w`, `h`, `src` `[left, top, right, bottom]` in the source, `transparent` (a colour key was in use), `key` (`[low, high]`), `stretch` (`Blt` with a different destination size), `mirror_lr`, `mirror_ud`, `source` |
| `alpha` | `x`, `y`, `w`, `h`, `src`, `level` (0-255), `source` |
| `fill` | `x`, `y`, `w`, `h`, `color` (`#rrggbb`, from the DirectDraw colour fill or `TCanvas::FillRect`) |
| `text` | `x`, `y`, `w`, `h`, `text`, `face`, `size`, `color` (`#rrggbb`), `underline`, optional `background` (when `TCanvas::TextOut` filled behind the glyphs) |
| `shape` | `shape` (`rect`, `roundrect`, `line`), geometry and colours (`fill`, `pen`, `corner`, `points`) as drawn by `TCanvas` |

`source` is `{ "file": "gfxNNN.egf", "library": N, "resource": id, "surface": "..." }` for a surface loaded from an
EGF resource, or `{ "surface": "...", "composed": true, "parts": [...] }` for a surface composed at run time. The
source is noted when a bitmap resource is loaded onto a surface (`TBitmap::LoadFromResourceID` and
`GfxTransfers`); the driver names the shared interfaces, the menu surfaces and the common window surfaces. Pointer
addresses are never written.

`index.json` is an array with one entry per capture: `file` (the JSON name), `image` (the PNG name), `screen`,
`state`, `contents` (the invented contents shown) and `hovered` (what was hovered, or empty).

## Recorder changes (in `reference.patch`)

- `platform/include/verity/gfx/GuiRecorder.h`, `platform/src/gfx/GuiRecorder.cpp`: the record store, surface
  registry/source tagging (including `TagBufferFromLastBitmap` for surfaces drawn onto through a GDI buffer), JSON
  writer.
- `platform/src/legacy/TDxDraw.cpp`: `BltFast`, `Blt` (blit and colour fill) onto the target; surface registration.
- `platform/src/legacy/Graphics.cpp`: `TCanvas::TextOut`, `FillRect`, `Rectangle`, `RoundRect`, `LineTo`,
  `Polyline`, `TBitmap::DrawOn` (tagging a non-target destination surface from the last loaded bitmap for 0.0.28),
  and the last-loaded bitmap source for `TBitmap::LoadFromResourceID`.
- `platform/src/legacy/Win32.cpp`, `Runtime.h`: remember the file a library was opened from.
- `client/game-0.3.29k/Gfx_alpha.cpp`: `ExtBlts::AlphaBlt` and `HalfBlendBlt`.
- `client/game-0.3.29k/Gfxtransfers.cpp`: tag the surface a loaded bitmap is drawn onto.
- `client/game-0.3.29k/TMainForm.cpp`: `SetMapScene` around the map view, call the driver installer.
- `client/game/Gfx_alpha.cpp`: the same alpha hooks for the 0.0.28 `ExtBlts::AlphaBlt` and `HalfBlendBlt`.
- `client/game/TMainForm.cpp`: call the driver installer in `FormCreate` and `SetMapScene` around the 0.0.28 map
  view in `OnIdle`.
- `client/adapt/GuiReference.cpp`, `.h`: the 0.3.29K driver (state set-up, rendering, BMP/PNG writing, index).
- `client/adapt/GuiReference028.cpp`: the 0.0.28 driver (compiled only when `VERITY_GAME_0329K` is not defined),
  with its own menu/game state set-up and `OnIdle` rendering.
- `platform/src/legacy-0.3/Legacy03.cpp`, `compat/core/src/DateTime.cpp`: frozen clock/time for the reference run
  when `VERITY_GUI_REFERENCE` is set (`Now()`/`Time()` also used by 0.0.28).
- `platform/CMakeLists.txt`, `client/cmake/SDL3.cmake`: build wiring and system SDL3 fallback.

### Recorder state fixes (r9-fonts)

The drivers in `client/adapt/GuiReference.cpp` and `GuiReference028.cpp` now follow the client state order and
reset the stale state that caused these capture faults:

- Menu graphics are loaded for the current `skip_softpad` setting before composing a screen, and the login layout
  setting is set before `MenuGraphicsFor("login")`; `login-plain-*` now show the single lower panel and checkbox
  sheet instead of the soft keypad panel with a black strip. The loaded form sheet also completes the
  `password-reset-*` and `signup-code-*` backgrounds.
- `credits-scrolling` sets the Credits substate and calls `LoadMenuBackground`, which erases the artwork as the
  Credits button does.
- `loading-updating-skills` wraps `loading_frame` at 8 (the client wraps it in `UpdateIntroAndDelays`), so it draws
  spinner frame 0 instead of an out-of-range frame.
- `window-paperdoll-close-hover` clears `paperdoll->hovered_slot` between states, so the paperdoll text is not
  darkened by the previous slot-hover state.
- `menu-message-progress*` sets `reply_progress` (the field `GetAccountProgress()` returns in 0.3.29K) and the
  0.0.28 `progress` state sets `account_progress`, so the progress fill has width 142 (0.3.29K) or 71 (0.0.28)
  instead of a zero-size fill.
- Status `blink_phase`, the player-menu hovered option and the menu screen state/hover resets are initialised like
  the 0.0.28 driver; these keep the recordings deterministic (no pixel change in the current captures).
- Password-reset and sign-up set their substate/step before loading the screen background; character select sets
  its substate before composing its backdrop.

### Recorder state fixes (r9-core round 4)

The two drivers now clear remembered hover state between captures and reset the 0.0.28 box positions:

- Remembered rows are cleared before each capture: quest `hovered_line` and scroll arrows, learn `hovered_row` and
  scroll arrows, barber hover column/row, chest `hovered_row`, memo `hovered_line` and scroll arrows, report
  `hovered_line` and scroll arrows and trade `hovered_row` and scroll arrows in both drivers. The 0.3.29K driver
  also resets dialog `hovered_row`, guild/inn/law `hovered_row` and scroll arrows, locker column/row and the six
  game-form hover flags to match 0.0.28. Per-state explicit hovers stay (for example dialog page rows set by
  `ClearText`, learn reset text row, guild/inn/law text link rows, the long-scrolled input form's down arrow and
  `window-learn-skill-info`'s explicit link row). The preset preview `hover` entries that had copied the stale
  row highlights were removed or reduced to the explicit hover for that state (including the 0.0.28
  `learn`/`quest` previews and `input-form/guild-rank-names`); `window-learn-skill-info` now has the same
  `text#4` hover in 0.3.29K as in 0.0.28.
- `window-barber-close-hover` hair color: the additive menu captures after the first game batch call
  `CharacterSelect`, which clears the game players. The barber state now restores the intended preview hair style
  and colour (2/1) and re-renders the hair style sheet when the own player is gone, instead of recording missing
  player colour 0.
- `main-screen-status-line` sets its status message in `before_snap`, after the priming frames have ticked the
  timer, so the ten-tick message is still showing in the recorded frame.
- In 0.0.28, `message_x,message_y`, `large_box_x,large_box_y` and `form_x,form_y` reset to the client
  constructor's positions `(190,100)`, `(190,68)` and `(155,32)`; the previous values 170/170/150, 120 shifted
  the 9 message/large-message captures and all 11 input-form captures.
- Changed 0.3.29K captures (54 PNG/JSON pairs, no others): `main-screen-status-line`,
  `box-input-form-guild-rank-names`, barber `accept-hover`/`prev-next-hover`/`close-hover`, chest
  `empty`/`close-hover`, learn `skill-list-scrolled`/`close-hover`/`menu-close-hover`/`back-hover` and the two
  scroll hovers, memo `long-scrolled-middle`/`empty`/`close-hover` and the two scroll hovers, quest
  `empty`/`history`/`long-scrolled`/`close-hover`/`history-button-hover` and the two scroll hovers, report
  `empty`/`close-hover` and the two scroll hovers, trade `empty`/`scrolled-middle`/`agree-hover`/`cancel-hover`
  and the four scroll hovers, guild `long-scrolled-middle`/`back-hover`/`main-close-hover`/`back-only-hover`/
  `close-only-hover`, inn `citizen-menu`/`long-scrolled-middle`/`back-hover`/`main-close-hover`/`back-only-hover`/
  `close-only-hover`, and law `marriage-menu`/`long-scrolled-middle`/`back-hover`/`main-close-hover`/
  `back-only-hover`/`close-only-hover`.
- Changed 0.0.28 captures (33 PNG/JSON pairs, no others): the same 7 quest captures (empty, history,
  long-scrolled, close-hover, history-button-hover, scroll-up/down), 6 learn captures (`skill-list-scrolled`,
  `close-hover`, `menu-close-hover`, `back-hover`, scroll-up/down), all 11 `box-input-form-*` captures and all 9
  `box-message-small-*`/`box-message-large-*` captures.

## Screens and states captured

`index.json` is authoritative; the names are `<screen>-<state>` in the output folder. The 469 captures cover:

- **Intro and menu:** intro logo; main menu with each of its four buttons hovered; credits scrolling; create
  account empty/filled and each button hovered; login plain (empty, filled, confirm/login/cancel hover), account
  name grid, password grid (default, lit keys, login hover); password reset steps 1-3 (account, code, new
  password); sign-up code waiting and code entry; character select with 0, 1, 2 and 3 characters, new character /
  change password / slot login / slot delete hover, delete confirmation; create character default and OK/Cancel
  hover; change password default and OK hover; menu message boxes (plain, confirm, progress, progress filled, image,
  recover notice/accepted, button hovers); menu text window (empty, short, long top, long middle, scroll arrow
  hovers, OK hover); loading/updating messages (wait, updating map/items/npcs/skills/classes/guilds, loading game).
- **Main game screen:** base scene with map 1 (24 x 34), own character Aria, other player Bram, chat panel, status
  bars and clock; status line; chat input line; bar texts showing all four numbers; clock widget; corner button
  hover; all ten HUD tabs hovered (inventory, minimap, spells, skills, chat, status, players, group, settings,
  help) and friends/ignore tabs; small radar minimap and full map overlay (with and without grid); one boss bar (Cora)
  and boss status icon; item and spell hotkey notifications; text label; speech balloon; weakness popup; timed
  text; map load screen; all four sprite status bars.
- **Panels:** chat private tab 1, private tab 2, local, global, group, system, empty, scrolled middle, scroll arrow
  hovers; inventory empty, full, item hover/tip, left and right button hover; spells empty, full with progress bars,
  hover/tip/selected, scrolled middle, scroll hover; skills empty, full, selected, hover, scrolled middle; status
  with and without stat points; players empty, full, scrolled middle, scroll hover, marked filter; group empty, full
  with health-bar colours, scrolled middle, member hover; settings default and shadows hover; help index, empty,
  scrolled, scroll hover; news empty, full, scrolled middle, scroll hover.
- **Windows:** quest book list, selected row, empty, history, long scrolled, close hover; skill master menu, skill
  list, skill list scrolled, skill info, reset page; stat window performance and close hover; barber default, accept
  hover, arrows hover; chest full, empty, close hover; memo stats, row hover, long scrolled, item preview, NPC
  preview, empty; dialog page 1, page 2 with links, quest list, long scrolled; report help, long scrolled, empty,
  close hover; guild main/membership/manage/lookup, join text page, long scrolled, back/close hover; inn menu,
  citizen menu, question page, long scrolled, back/close hover; law menu, marriage menu, text page, long scrolled,
  back/close hover; locker full, empty, scrolled middle, scroll hover, close hover; shop menu, buy, sell, craft, buy
  scrolled middle, back/close hover; crafter with 1, 2, 3 and 4 ingredients, blocked missing ingredients, craft
  hover/tip; jukebox playing, ready, close hover; musician default and note hover/close hover; bank balance, close
  hover; book info, long scrolled, close hover; paperdoll own character, other character, slot hover/tip, close
  hover; captcha default and OK hover; visual document (resource 101) and close hover; hotkeys empty, filled,
  item hover/tip, close hover; trade full, empty, scrolled middle, agree hover, cancel hover; message board list
  with hover, read post, compose, long scrolled, empty, close/action hover; social friends with hover, ignore, long
  scrolled, empty, add/close/scroll hover.
- **Boxes and popups:** small message box (OK and OK/Cancel hover), large message box (OK and Cancel hover), input
  box (filled and OK hover), input form (3 rows and 12 rows scrolled middle), item amount box (shop buy and junk
  hover), player popup menu with a hovered row; item and spell tips are the `panel-inventory-hover` and
  `panel-spells-hover` captures (owned tooltips shown over their panel).

- **Extended 0.3.29K button, page and tip coverage (214 captures appended):**
  - **Menu:** create-character hair previous/next arrow and preview-toggle hovers; character-select corner
    close, second/third slot login and delete hovers; change-password cancel hover; password-reset confirm, cancel
    and corner-close hovers; sign-up code confirm, cancel and close hovers; confirm box other-button hover and
    progress box cancel hover.
  - **Main screen and panels:** third right HUD button hover; `status-<what>` captures for every hover that puts
    a message on the status line (`status-minimap`, `inventory`, `spells`, `skills`, `chat`, `status`, `paperdoll`,
    `hotkeys`, `playerlist`, `group`, `settings`, `friends`, `ignore`, `corner`, the two inventory drop/junk
    buttons, item, spell, skill, shop item row, locker item slot, skill-master offered skill, settings help, and
    all fifteen paperdoll equipment slots); each has the text drawn at (99, 455). The hover names follow the
    bottom-HUD buttons (the old `main-screen-tab-hover-*` names are kept unchanged). Extra scroll-down/scroll-up
    arrow hovers for chat-adjacent panels, players, group, settings, help, news, spells and skills; players
    friends/guild filters; hover highlight for every one of the settings switches.
  - **Windows:** hover states for the remaining close/back/scroll arrows and action buttons of quest, learn,
    barber, memo, dialog, report, guild, inn, law, locker, shop, crafter, musician, bank, book, paperdoll, captcha,
    visual document, hotkeys, trade, message board and social; guild pages join, leave, create, info,
    description, remove-member, disband, bank, rank and member-list; inn sign-up and unsubscribe pages; law
    services, marriage and divorce pages; the shop/msgboard/social/back/close/action buttons individually.
  - **Boxes, inputs and forms:** small and large message boxes in both OK-only and OK/Cancel button sets with each
    button hovered; all 13 `InputBoxKind` values with their prompts, plus input-box cancel hover; all 5
    `FormKind` values with their rows, plus form OK/Cancel/scroll-arrow hovers; amount-box Cancel and slider
    hovers; all eight player popup-menu row hovers.
  - **Tips and drags:** `tip-item-*` captures for every item type present in the 0.3.29K item data (types 2, 3, 4,
    9 and 10-25), plus extended-tooltip-off, flip-edge and bottom-limit variants; `tip-spell` (attack) and
    `tip-spell-heal`/`-bard`; `drag-item`, `drag-item-wide`, `drag-spell` and `drag-skill` overlays.

## 0.0.28 client reference

The 0.0.28 tree is `client/game` (the `client/game-0.3.29k` tree is not built for it). Its captures are in
`target/gui-reference-0.0.28/` and are made by the same method as 0.3.29K, with these 0.0.28-specific details:

1. **Data.** `/home/sorokya/Projects/EO/eostudio/target/testdata/client` (the 0.0.28 client data) was copied to
   `assets-0.0.28/` beside the built program. Its `config/setup.ini` was set to `Host=127.0.0.1`, `Port=1`,
   `Fullscreen=off`, `Sizeable=off`, with `Skipintro=off` and `Skipsoftpad=off`. The 0.0.28 data has no fonts; the
   pre-generated `assets/verity/fonts` `.eofont` files were copied into `assets-0.0.28/verity/fonts` (the same GDI
   fonts the platform renders all client text with).
2. **Build.** The 0.0.28 tree is built natively alongside the 0.3.29K build (separate directory, same bootstrap
   tool):

   ```sh
   cmake -S client -B build/client-native-028 -G Ninja -DCMAKE_BUILD_TYPE=Debug \
     -DCMAKE_C_COMPILER=gcc -DCMAKE_CXX_COMPILER=g++ -DVERITY_UNINIT_PROBE= \
     -DVERITY_GUARD_ALLOW_LAN=OFF -DVERITY_OPERATOR_BUILD=OFF -DVERITY_DESKTOP_CLIENT=OFF \
     -DVERITY_TEST_HOOKS=ON -DVERITY_CLIENT_GAME=ON -DVERITY_CLIENT_GAME_0329K=OFF \
     -DVERITY_SDL3=ON -DVERITY_CLIENT_TOOL=$PWD/build/bootstrap/bin/verity-clientdev \
     -DVERITY_CLIENT_PROBE=OFF -DVERITY_CLIENT_TESTS=OFF
   nice -n 19 ionice -c 3 cmake --build build/client-native-028 --target verity_client --parallel 4
   ```
3. **Run.** Under the same offscreen SDL/dummy audio setup and fixed seed:

   ```sh
   SDL_VIDEODRIVER=offscreen SDL_AUDIODRIVER=dummy VERITY_RANDOM_SEED=1 VERITY_GUI_REFERENCE=1 \
     VERITY_EXIT_AFTER_MS=900000 nice -n 19 ionice -c 3 \
     build/client-native-028/verity_client assets-0.0.28
   ```

   It writes into `/home/sorokya/Projects/EO/eostudio/target/gui-reference-0.0.28/` (override with
   `VERITY_GUI_REFERENCE_OUT`). `Now()`/`Time()` and libc `time()` are frozen as for 0.3.29K and
   `VERITY_RANDOM_SEED=1` fixes random choices. The 0.0.28 driver sets controllers directly and calls the
   client's own `TMainForm::OnIdle` to render one frame per state after priming lazily loaded graphics; the
   0.0.28 client has no server connection (the map and controller state are set directly, as for 0.3.29K).

The 405 captures cover the screens and states the 0.0.28 client has:

- **Menu (70):** intro logo; main menu and its four button hovers; credits; create account empty/filled and
  create/cancel/corner-close hovers; login plain empty/filled and left-button/cancel-button hovers; account-name
  grid empty/filled; password grid default, lit keys and login hover; character select with 0-3 characters,
  new-character/change-password/first-slot login and delete hovers, corner close and second/third slot login and
  delete hovers; create character default, OK/Cancel and the four gender/hair-style/hair-colour/skin arrow hovers;
  change password default, OK and Cancel hovers; menu message boxes plain/confirm/progress/progress-filled/image/
  recover-notice/recover-accepted and the confirm other-button/progress cancel hovers; menu text window empty,
  short, long top/middle, scroll arrow and OK hovers; loading wait/updating map/items/npcs/skills/classes/guilds/
  loading game.
- **Main screen (24):** base scene (map 1, Aria and Bram, chat, status bars and clock), status line, chat input
  line, all four bar texts, clock, corner and all ten HUD tab hovers, friends/ignore hovers, the single minimap
  overlay, name label, speech balloon, timed text and map-loading screen.
- **Panels (64):** chat private 1/2, local, global, group, system, empty, scrolled and scroll hovers; inventory
  empty, full, item hover (single-line name tooltip), left/right button hovers; spells empty, full, hover/selected,
  scrolled and up/down scroll hovers; skills empty, full, selected, hover, scrolled and up/down scroll hovers;
  status with/without points; players empty, full, scrolled, up/down scroll hovers, marked/friends/guild filters;
  group empty, full, scrolled, member hover and down scroll; settings default and every switch hover; help index,
  empty, scrolled and up/down scroll hovers; news empty, full, scrolled and up/down scroll hovers.
- **Windows (157):** quest book (list, selected, empty, history, history-button/scroll hovers, long, close);
  skill master (menu, list, scrolled, info, reset, close/menu-close/back/scroll hovers); stat; barber default and
  close hover; chest full/empty/close; memo stats, row hover, long, empty, close and scroll hovers; quest dialog
  pages/links/quest-list/long, prev/next/scroll hovers; report help, long, empty, close/scroll hovers; guild all
  pages (main, membership, manage, lookup, join, leave, create, info, description, remove-member, disband, bank,
  rank, member-list), long scrolled, back/close and scroll hovers; inn menu, citizen menu, sign-up, unsubscribe,
  question, long, back/close/scroll hovers; law menu, services, marriage, divorce, long, back/close/scroll hovers;
  locker full/empty/scrolled and scroll/close hovers; shop menu, buy, sell, craft, buy-scrolled, back/close/scroll
  hovers; jukebox playing/ready/close; musician default, note/close hover; bank balance/close; book info, long,
  close/scroll hovers; paperdoll own/other/hover/close; trade full/empty/scrolled, agree/cancel and four scroll
  hovers; message board list/read/compose/long/empty, action/close/submit/delete/scroll hovers; social friends,
  ignore, long, empty, buttons, add/close/scroll hovers.
- **Boxes, inputs and popups (49):** small and large message boxes in both OK-only and OK/Cancel button sets with
  every button hover; all 13 `InputBoxKind` values and cancel hover; all 5 `FormKind` values with OK/Cancel/scroll
  hovers; amount box buy/junk, cancel and slider hovers; all eight player popup-menu row hovers.
- **Drags (4):** item, wide item, spell and skill drag pictures.
- **Status bar (37):** every 0.0.28 hover that writes the status line at (99,455): inventory, minimap, spells,
  skills, chat, status, playerlist, group, hotkeys (third right HUD button), settings, help, friends, ignore,
  corner, inventory paperdoll button, inventory drop/junk buttons, inventory item, spell slot, skill slot, shop
  item row, skill-master offered skill, and all fifteen paperdoll equipment slots.

### What is absent in 0.0.28 (and why)

The following 0.3.29K captures have no 0.0.28 counterpart:

- **Menu screens not present:** password reset steps and their hovers (0.0.28 has no reset UI), sign-up code
  wait/entry and hovers (no sign-up UI), and `login-plain-cancel-hover` (0.0.28 plain login has two buttons, no
  checkbox). `create-character-hair-prev/next-hover` and `create-character-preview-hover` are absent because 0.0.28
  has one cycling arrow per attribute and no hair page/preview toggle; instead the four arrow hovers
  (`create-character-gender-arrow-hover`, `-hair-style-arrow-hover`, `-hair-color-arrow-hover`,
  `-skin-arrow-hover`) are recorded.
- **Main-screen features not present:** boss bars, hotkey item/spell notifications, weakness popup, and the
  separate small/full/grid minimap modes. 0.0.28 has one minimap on/off overlay, recorded as
  `main-screen-minimap`.
- **Windows not present:** crafter, captcha, visual document, hotkeys; barber accept and style-page arrow hovers
  (0.0.28 barber has only the three cycling rows and a close button), and memo item/NPC previews (0.0.28 memo only
  has text lines). There is no `panel-settings-hover-game-help` or `status-settings-help` because the 0.0.28
  settings panel has no game-help row; the HUD help button is recorded as `status-help`. `status-locker-item` is
  absent because the 0.0.28 locker shows no status-line item hover.
- **Tooltips:** 0.0.28 has no separate tooltip controller or extended item tooltip, so there are no `tip-item-*` or
  `tip-spell*` captures. Its inventory shows the single-line item-name tooltip (recorded as
  `panel-inventory-hover`), and the spell/skill panels show the selected/name info line (`panel-spells-hover`,
  `panel-skills-hover`).

### Differences noticed between 0.0.28 and 0.3.29K

- The 0.0.28 client is the older UI: two login buttons (no third checkbox), 0.0.28 menu text coordinates (login
  edits at `x=402`, account details form as in 0.0.28), 0.000.028 version string, one cycling create-character
  arrow per attribute, no password-reset/sign-up screens, no modern HUD widgets/notifications/boss bars, no
  crafter/captcha/visual-document/hotkeys/tooltip windows, simpler barber/memo/shop/settings panels, single
  toggle minimap, and no extended item tooltips. Its settings panel shows enabled/disabled booleans rather than
  0.3.29K's sound/music volume sliders.
- Available controls mostly use the same window names and layouts (same map, panels and most NPC windows), but
  text and hover states differ where the older client lacks the newer fields. HUD hover status texts are assigned
  per 0.0.28's own fields (e.g. the right column is player list, group, hotkeys, settings and help; 0.0.28's
  inventory/minimap texts are not swapped as in the 0.3.29K build).
- `window-paperdoll-hover` in 0.0.28 shows the hovered slot's status-bar text (there is no separate tooltip
  window); paperdoll slot hovers are otherwise visually unchanged.

## Known limits and deviations

- **Data source.** `target/testdata/client` is a 0.0.28 client data folder: it has no `data/dat013.edf`, no
  `gfx/gfx026.egf`, no `verity/fonts`, 0.0.28 `gfx001/002/008/025` and missing `sfx/client`, `sfx/ctrl`,
  `sfx/effect`, `sfx/instr`. The 0.3.29K client refuses to start with it (File Protection Error on `dat013.edf`). The
  reference therefore used the complete 0.3.29K data folder already present on this machine at
  `~/Downloads/EO-Verity-Switch-beta-20261211b/switch/eoverity/data-0.3.29k` (data files and pre-generated
  `.eofont` fonts) in `assets/`. Nothing from it was copied into the worktree.
- No server or network was used; `setup.ini` points to a closed loopback port and the driver sets controller state
  directly, so network-arrival side effects (server announcements, account/character server replies, map updates)
  are represented by fixed invented values.
- **Hover coverage:** the original captures plus the appended extension cover every visible button/hover flag of
  the menu windows, game panels, window buttons and scroll arrows, both message-box button sets, amount box
  buttons and player popup rows. Menu controls whose hover booleans are not drawn by the client (gender/skin/hair
  colour arrow fields and the at-sign label) have no separate picture. Drop/junk toolbar slots can only be
  hovered while an item is dragged in normal play; their hover pictures and status messages are recorded directly.
- **Pages:** all game shop pages, skill-master pages, quest list/history, dialog pages/quest list and message-board
  list/read/compose modes were captured; the guild (14 enum pages), inn (menu, citizenship, sign-up, unsubscribe)
  and law (menu, services, marriage, divorce) windows now cover every page the code can set. Server-driven text
  length/content beyond the representative pages remains invented. Visual documents cover resource 101;
  paperdoll/book show frame 0; jukebox rows show a fixed song choice. `window-visualdoc-close-hover` is present
  even if a document failed to load.
- **Item tooltips:** the 0.3.29K test item file has no items of types 1, 5-8 or 26-29, so no `tip-item-*` capture
  exists for those types, and no captured item generates more than six tooltip lines, so the scrolled tooltip
  variant is not produced. The skill hover status capture shows the client's `[ Spell ] Heal Self` prefix because
  the skill's category value is 0.
- Some text drawn onto an intermediate surface (captcha letters, speech-balloon text, weakness-popup text, window
  name tags) is not a `text` record on the offscreen surface; it appears in the picture and its blitted surface is
  recorded by source/name. The same applies to text rendered into menu/window background surfaces before they are
  blitted (for example the menu form labels). The record logs drawing calls onto the offscreen surface, not the
  pixels of source sheets.
- Composed surfaces are marked `composed: true` with the parts loaded through `GfxTransfers`; layers drawn onto a
  composed surface by a direct blit (such as menu artwork on the backdrop) are named (`menu.background`) but not
  listed as parts of that surface.
- `map_scene` marks the map view drawing section of `RenderGame_ViewPort_Frame` (from the view fill through the
  screen tints). The loading screen's dark fill and HUD/panel overlay records are not map scene.
- The reference program was built with g++ (no clang) and system SDL3 3.4.22; the patch keeps the pinned SDL3
  download as the fallback.
