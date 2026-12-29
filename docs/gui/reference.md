# Client GUI reference

This document describes how the reference captures of the original 0.3.29K client are made, the format of the
captures, and the screens and states covered. The captures themselves contain game data and are written only to
`target/gui-reference/` (git-ignored); the changes to a copy of eo-verity that produce them are in
[reference.patch](reference.patch).

The reference run produced **469 pictures and 469 drawing-call records** (`index.json` lists them all). Two runs of
the same binary produce byte-identical PNG, JSON and index files (checked with `diff -rq` and SHA-256 hashes).
The first 255 captures are unchanged from the earlier run: every one of those PNG and JSON files is byte-identical
to the baseline copy, and the first 255 entries of `index.json` are unchanged; the new 214 captures are appended.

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
  registry/source tagging, JSON writer.
- `platform/src/legacy/TDxDraw.cpp`: `BltFast`, `Blt` (blit and colour fill) onto the target; surface registration.
- `platform/src/legacy/Graphics.cpp`: `TCanvas::TextOut`, `FillRect`, `Rectangle`, `RoundRect`, `LineTo`,
  `Polyline`, `TBitmap::DrawOn`, and the last-loaded bitmap source for `TBitmap::LoadFromResourceID`.
- `platform/src/legacy/Win32.cpp`, `Runtime.h`: remember the file a library was opened from.
- `client/game-0.3.29k/Gfx_alpha.cpp`: `ExtBlts::AlphaBlt` and `HalfBlendBlt`.
- `client/game-0.3.29k/Gfxtransfers.cpp`: tag the surface a loaded bitmap is drawn onto.
- `client/game-0.3.29k/TMainForm.cpp`: `SetMapScene` around the map view, call the driver installer.
- `client/adapt/GuiReference.cpp`, `.h`: the driver (state set-up, rendering, BMP/PNG writing, index).
- `platform/src/legacy-0.3/Legacy03.cpp`, `compat/core/src/DateTime.cpp`: frozen clock/time for the reference run
  when `VERITY_GUI_REFERENCE` is set.
- `platform/CMakeLists.txt`, `client/cmake/SDL3.cmake`: build wiring and system SDL3 fallback.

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
