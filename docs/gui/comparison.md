# GUI comparison against the 0.3.29K reference recordings

Generated from `gui-compare /home/sorokya/Projects/EO/eostudio/target/gui-reference --gfx /home/sorokya/Projects/EO/eostudio/target/testdata/client-0.3.29k/gfx` on 29 December 2026. The recordings are game artwork and are never committed; the command writes side-by-side images and `report.txt`/`report.json` into `target/gui-compare/`.

## How to read the numbers

- **Items** = the model drawing operations plus reference-only/model-only operations in the capture. **Same** = matched operations plus content-text matches. **Different** = reference-only plus model-only operations. Items = Same + Different.

- A **blit** comparison includes file/library, resource number, source rectangle, destination rectangle, transparency/key, and blend level. A composed surface (menu background, hair sheet, figures, previews, document picture, captcha) is resolved to the actual source bitmap before comparing, so the same rectangle from the wrong graphic is a difference. `gui-check` and the compare source matcher share the same EGF reader.

- **Content** texts (item names, prices, song names, player names, hover-status sentences and other words computed from a value) are compared by place, face, size, colour, underline and alignment, not by the words. Fixed UI strings include the words. The `content` column counts the matching content texts; they are a subset of Same, not Different.

- **Dynamic records** are reference calls that are not compared as operations: map-view (`map_scene`) records, records outside the model screen bounds, the full-screen black clear and zero-size progress fills, repeated identical calls from dirty-flag redraws, and runtime surfaces without an EGF resource (for example the shared generic tooltip `surface-309` and composed runtime surfaces). Text drawn on such a runtime surface is also part of that surface. The report lists `dynamic model/reference` counts per capture. Dynamic records are *not* a blanket mask: their painted pixels remain in the pixel share unless they fall under the map or text masks below.

- **Pixel share** compares the model painting with the recorded PNG after excluding only: (1) the map view - all `map_scene` reference rectangles, except rectangles cleared by opaque model windows/fills (non-fullscreen, alpha 255), because those windows hide the map and their pixels must match; and (2) text rectangles - every model and reference text box (at least 12 px tall), because the stand-in text faces in `eostudio-render` are being replaced by `r9-fonts` and glyph antialiasing is not part of the screen data. No dynamic tooltip or other UI rectangle is masked. `Compared`/`Equal` in the tables are the counts after those masks.

- The comparison runs source matching and pixel painting from the same evaluated screen state; recordings are authoritative for client behaviour, with the recorder faults listed below documented rather than copied into the screen data.

## Totals by screen

| Screen | Captures | Matched | Content | Reference-only | Model-only | Equal pixels | Compared pixels | Pixel share | Residual reason |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---|
| `account-name-grid` | 2 | 19 | 1 | 0 | 0 | 608280 | 608280 | 100.00% | exact |
| `amount-box` | 4 | 180 | 26 | 0 | 0 | 511828 | 511828 | 100.00% | exact |
| `bank` | 2 | 103 | 16 | 0 | 0 | 274152 | 274152 | 100.00% | exact |
| `barber` | 4 | 183 | 23 | 3 | 0 | 671433 | 676378 | 99.27% | row-highlight residue (recorded only) |
| `book` | 5 | 347 | 103 | 0 | 0 | 830730 | 830730 | 100.00% | exact |
| `captcha` | 2 | 90 | 12 | 0 | 0 | 240902 | 240902 | 100.00% | exact |
| `change-password` | 3 | 90 | 24 | 0 | 0 | 828465 | 828465 | 100.00% | exact |
| `character-select` | 13 | 197 | 56 | 0 | 0 | 3917355 | 3917355 | 100.00% | exact |
| `chest` | 3 | 154 | 35 | 2 | 0 | 430420 | 441776 | 97.43% | row-highlight residue (recorded only) |
| `crafter` | 7 | 430 | 65 | 0 | 0 | 1016332 | 1016750 | 99.96% | runtime generic tooltip surface-309 |
| `create-account` | 5 | 169 | 44 | 0 | 0 | 1319723 | 1319723 | 100.00% | exact |
| `create-character` | 6 | 270 | 30 | 0 | 0 | 1795650 | 1795650 | 100.00% | exact |
| `credits` | 1 | 24 | 19 | 0 | 0 | 291744 | 291744 | 100.00% | exact |
| `dialog` | 8 | 411 | 87 | 0 | 0 | 996528 | 996528 | 100.00% | exact |
| `drag` | 4 | 126 | 6 | 0 | 0 | 442368 | 442368 | 100.00% | exact |
| `guild` | 22 | 1172 | 240 | 0 | 0 | 3264754 | 3264754 | 100.00% | exact |
| `hotkeys` | 4 | 235 | 20 | 0 | 0 | 662090 | 663472 | 99.79% | runtime generic tooltip surface-309 |
| `inn` | 12 | 624 | 119 | 0 | 0 | 1821514 | 1821514 | 100.00% | exact |
| `input-box` | 16 | 658 | 108 | 0 | 0 | 1975732 | 1975732 | 100.00% | exact |
| `input-form` | 11 | 545 | 142 | 0 | 0 | 1469072 | 1469072 | 100.00% | exact |
| `intro` | 1 | 1 | 0 | 0 | 0 | 307200 | 307200 | 100.00% | exact |
| `inventory-tooltip` | 23 | 780 | 84 | 0 | 0 | 2236443 | 2236673 | 99.99% | tooltip/button draw order |
| `jukebox` | 3 | 145 | 22 | 0 | 0 | 391188 | 391188 | 100.00% | exact |
| `large-message-box` | 5 | 222 | 48 | 0 | 0 | 628080 | 628080 | 100.00% | exact |
| `law` | 13 | 668 | 125 | 0 | 0 | 1991456 | 1991456 | 100.00% | exact |
| `learn` | 10 | 532 | 104 | 8 | 0 | 1485826 | 1505710 | 98.68% | row-highlight residue (recorded only) |
| `locker` | 6 | 424 | 107 | 0 | 0 | 996630 | 996630 | 100.00% | exact |
| `login` | 5 | 68 | 8 | 0 | 0 | 1509400 | 1509400 | 100.00% | exact |
| `main` | 68 | 4059 | 814 | 0 | 2 | 6648965 | 6694915 | 99.31% | recorder missed status line; runtime generic tooltip surface-309 |
| `main-menu` | 5 | 30 | 5 | 0 | 0 | 1489600 | 1489600 | 100.00% | exact |
| `memo` | 9 | 526 | 177 | 1 | 0 | 1288862 | 1292574 | 99.71% | row-highlight residue (recorded only) |
| `menu-loading` | 8 | 160 | 56 | 0 | 0 | 2271880 | 2271880 | 100.00% | exact |
| `menu-message-box` | 11 | 123 | 36 | 0 | 0 | 3186720 | 3186720 | 100.00% | exact |
| `menu-text-window` | 7 | 111 | 41 | 0 | 0 | 1933120 | 1933120 | 100.00% | exact |
| `message-board` | 12 | 641 | 170 | 0 | 0 | 2125884 | 2125884 | 100.00% | exact |
| `message-box` | 4 | 166 | 26 | 0 | 0 | 477188 | 477188 | 100.00% | exact |
| `musician` | 3 | 120 | 14 | 0 | 0 | 373846 | 373846 | 100.00% | exact |
| `panel-chat` | 10 | 534 | 72 | 0 | 0 | 814720 | 814720 | 100.00% | exact |
| `panel-group` | 5 | 466 | 54 | 0 | 0 | 493238 | 493238 | 100.00% | exact |
| `panel-help` | 5 | 195 | 29 | 0 | 0 | 421400 | 421400 | 100.00% | exact |
| `panel-inventory` | 5 | 162 | 13 | 0 | 0 | 533564 | 533564 | 100.00% | exact |
| `panel-news` | 5 | 181 | 19 | 0 | 0 | 477300 | 477300 | 100.00% | exact |
| `panel-playerlist` | 8 | 438 | 160 | 0 | 0 | 691088 | 691088 | 100.00% | exact |
| `panel-settings` | 12 | 568 | 132 | 0 | 0 | 1208544 | 1208544 | 100.00% | exact |
| `panel-skills` | 7 | 327 | 16 | 0 | 0 | 769945 | 769945 | 100.00% | exact |
| `panel-spells` | 6 | 284 | 17 | 0 | 0 | 645131 | 645131 | 100.00% | exact |
| `panel-status` | 2 | 106 | 46 | 0 | 0 | 178544 | 178544 | 100.00% | exact |
| `paperdoll` | 4 | 193 | 45 | 0 | 0 | 790566 | 792762 | 99.72% | runtime generic tooltip surface-309 |
| `password-grid` | 3 | 34 | 6 | 0 | 0 | 909000 | 909000 | 100.00% | exact |
| `password-reset` | 6 | 105 | 14 | 0 | 0 | 1694544 | 1694544 | 100.00% | exact |
| `player-menu` | 9 | 346 | 37 | 0 | 0 | 843488 | 843488 | 100.00% | exact |
| `quest` | 9 | 705 | 191 | 4 | 0 | 1731488 | 1745248 | 99.21% | row-highlight residue (recorded only) |
| `report` | 6 | 321 | 90 | 2 | 0 | 846004 | 853428 | 99.13% | row-highlight residue (recorded only) |
| `shop` | 11 | 628 | 149 | 0 | 0 | 1657462 | 1657462 | 100.00% | exact |
| `signup-code` | 5 | 66 | 14 | 0 | 0 | 1444140 | 1444140 | 100.00% | exact |
| `social` | 8 | 403 | 91 | 0 | 0 | 1211986 | 1211986 | 100.00% | exact |
| `spell-tooltip` | 3 | 111 | 15 | 0 | 0 | 285990 | 285990 | 100.00% | exact |
| `stat` | 2 | 138 | 42 | 0 | 0 | 267344 | 267344 | 100.00% | exact |
| `trade` | 9 | 651 | 209 | 8 | 0 | 1859218 | 1888948 | 98.43% | row-highlight residue (recorded only) |
| `visual-doc` | 2 | 82 | 10 | 0 | 0 | 412404 | 412404 | 100.00% | exact |
| **Total** | **469** | **21847** | **4484** | **28** | **2** | **72898468** | **73039455** | **99.81%** | **28 reference-only + 2 model-only ops explained** |

## Per recording

Recording names are the reference JSON/image file stems; every entry in `target/gui-reference/index.json` has a row (469 rows; 0 missing previews).

| Recording | Items | Same | Different | Pixels | Reason |
|---|---:|---:|---:|---:|---|
| `intro-logo` | 1 | 1 | 0 | 100.00% | exact |
| `main-menu-normal` | 7 | 7 | 0 | 100.00% | exact |
| `main-menu-create-account-hover` | 7 | 7 | 0 | 100.00% | exact |
| `main-menu-play-hover` | 7 | 7 | 0 | 100.00% | exact |
| `main-menu-credits-hover` | 7 | 7 | 0 | 100.00% | exact |
| `main-menu-exit-hover` | 7 | 7 | 0 | 100.00% | exact |
| `credits-scrolling` | 43 | 43 | 0 | 100.00% | exact |
| `create-account-empty` | 33 | 33 | 0 | 100.00% | exact |
| `create-account-filled` | 45 | 45 | 0 | 100.00% | exact |
| `create-account-create-hover` | 45 | 45 | 0 | 100.00% | exact |
| `create-account-cancel-hover` | 45 | 45 | 0 | 100.00% | exact |
| `create-account-close-hover` | 45 | 45 | 0 | 100.00% | exact |
| `login-plain-empty` | 12 | 12 | 0 | 100.00% | exact |
| `login-plain-filled` | 16 | 16 | 0 | 100.00% | exact |
| `login-plain-confirm-hover` | 16 | 16 | 0 | 100.00% | exact |
| `login-plain-login-hover` | 16 | 16 | 0 | 100.00% | exact |
| `login-plain-cancel-hover` | 16 | 16 | 0 | 100.00% | exact |
| `login-account-grid-empty` | 9 | 9 | 0 | 100.00% | exact |
| `login-account-grid-filled` | 11 | 11 | 0 | 100.00% | exact |
| `login-password-grid` | 12 | 12 | 0 | 100.00% | exact |
| `login-password-grid-keys` | 17 | 17 | 0 | 100.00% | exact |
| `login-password-grid-login-hover` | 11 | 11 | 0 | 100.00% | exact |
| `password-reset-account` | 12 | 12 | 0 | 100.00% | exact |
| `password-reset-code` | 15 | 15 | 0 | 100.00% | exact |
| `password-reset-new-password` | 23 | 23 | 0 | 100.00% | exact |
| `signup-code-wait` | 12 | 12 | 0 | 100.00% | exact |
| `signup-code-entry` | 17 | 17 | 0 | 100.00% | exact |
| `character-select-0` | 10 | 10 | 0 | 100.00% | exact |
| `character-select-1` | 14 | 14 | 0 | 100.00% | exact |
| `character-select-2` | 19 | 19 | 0 | 100.00% | exact |
| `character-select-3` | 23 | 23 | 0 | 100.00% | exact |
| `character-select-new-character-hover` | 19 | 19 | 0 | 100.00% | exact |
| `character-select-change-password-hover` | 19 | 19 | 0 | 100.00% | exact |
| `character-select-slot-login-hover` | 19 | 19 | 0 | 100.00% | exact |
| `character-select-slot-delete-hover` | 19 | 19 | 0 | 100.00% | exact |
| `create-character` | 50 | 50 | 0 | 100.00% | exact |
| `create-character-ok-hover` | 50 | 50 | 0 | 100.00% | exact |
| `create-character-cancel-hover` | 50 | 50 | 0 | 100.00% | exact |
| `change-password` | 38 | 38 | 0 | 100.00% | exact |
| `change-password-ok-hover` | 38 | 38 | 0 | 100.00% | exact |
| `menu-message-plain` | 13 | 13 | 0 | 100.00% | exact |
| `menu-message-plain-hover` | 13 | 13 | 0 | 100.00% | exact |
| `menu-message-confirm` | 14 | 14 | 0 | 100.00% | exact |
| `menu-message-confirm-hover` | 14 | 14 | 0 | 100.00% | exact |
| `menu-message-progress` | 15 | 15 | 0 | 100.00% | exact |
| `menu-message-image` | 16 | 16 | 0 | 100.00% | exact |
| `menu-message-recover-notice` | 15 | 15 | 0 | 100.00% | exact |
| `menu-message-recover-accepted` | 15 | 15 | 0 | 100.00% | exact |
| `menu-message-progress-filled` | 15 | 15 | 0 | 100.00% | exact |
| `menu-text-window-empty` | 12 | 12 | 0 | 100.00% | exact |
| `menu-text-window-short` | 20 | 20 | 0 | 100.00% | exact |
| `menu-text-window-long-top` | 24 | 24 | 0 | 100.00% | exact |
| `menu-text-window-long-middle` | 24 | 24 | 0 | 100.00% | exact |
| `menu-text-window-scroll-up-hover` | 24 | 24 | 0 | 100.00% | exact |
| `menu-text-window-scroll-down-hover` | 24 | 24 | 0 | 100.00% | exact |
| `menu-text-window-ok-hover` | 24 | 24 | 0 | 100.00% | exact |
| `loading-wait` | 27 | 27 | 0 | 100.00% | exact |
| `loading-updating-map` | 27 | 27 | 0 | 100.00% | exact |
| `loading-updating-items` | 27 | 27 | 0 | 100.00% | exact |
| `loading-updating-npcs` | 27 | 27 | 0 | 100.00% | exact |
| `loading-updating-skills` | 27 | 27 | 0 | 100.00% | exact |
| `loading-updating-classes` | 27 | 27 | 0 | 100.00% | exact |
| `loading-updating-guilds` | 27 | 27 | 0 | 100.00% | exact |
| `loading-loading-game` | 27 | 27 | 0 | 100.00% | exact |
| `main-screen-base` | 69 | 69 | 0 | 100.00% | exact |
| `main-screen-status-line` | 71 | 69 | 2 | 98.17% | recorder missed the timed status line; the model draws the state's status message |
| `main-screen-chat-line` | 71 | 71 | 0 | 100.00% | exact |
| `main-screen-bar-texts` | 81 | 81 | 0 | 100.00% | exact |
| `main-screen-clock` | 69 | 69 | 0 | 100.00% | exact |
| `main-screen-corner-hover` | 69 | 69 | 0 | 100.00% | exact |
| `main-screen-tab-hover-inventory` | 69 | 69 | 0 | 100.00% | exact |
| `main-screen-tab-hover-minimap` | 69 | 69 | 0 | 100.00% | exact |
| `main-screen-tab-hover-spells` | 69 | 69 | 0 | 100.00% | exact |
| `main-screen-tab-hover-skills` | 69 | 69 | 0 | 100.00% | exact |
| `main-screen-tab-hover-chat` | 69 | 69 | 0 | 100.00% | exact |
| `main-screen-tab-hover-status` | 69 | 69 | 0 | 100.00% | exact |
| `main-screen-tab-hover-players` | 69 | 69 | 0 | 100.00% | exact |
| `main-screen-tab-hover-group` | 69 | 69 | 0 | 100.00% | exact |
| `main-screen-tab-hover-settings` | 69 | 69 | 0 | 100.00% | exact |
| `main-screen-tab-hover-help` | 69 | 69 | 0 | 100.00% | exact |
| `main-screen-friends-hover` | 69 | 69 | 0 | 100.00% | exact |
| `main-screen-ignore-hover` | 69 | 69 | 0 | 100.00% | exact |
| `main-screen-minimap-small` | 69 | 69 | 0 | 100.00% | exact |
| `main-screen-minimap-full` | 69 | 69 | 0 | 100.00% | exact |
| `main-screen-minimap-full-grid` | 69 | 69 | 0 | 100.00% | exact |
| `main-screen-boss-bars` | 73 | 73 | 0 | 100.00% | exact |
| `main-screen-notification-item` | 72 | 72 | 0 | 100.00% | exact |
| `main-screen-notification-spell` | 70 | 70 | 0 | 100.00% | exact |
| `main-screen-name-label` | 70 | 70 | 0 | 100.00% | exact |
| `main-screen-speech-balloon` | 69 | 69 | 0 | 100.00% | exact |
| `main-screen-weakness-popup` | 73 | 73 | 0 | 100.00% | exact |
| `main-screen-timed-text` | 12 | 12 | 0 | 100.00% | exact |
| `main-screen-loading-map` | 14 | 14 | 0 | 100.00% | exact |
| `panel-chat-private-1` | 57 | 57 | 0 | 100.00% | exact |
| `panel-chat-private-2` | 60 | 60 | 0 | 100.00% | exact |
| `panel-chat-local` | 66 | 66 | 0 | 100.00% | exact |
| `panel-chat-global` | 54 | 54 | 0 | 100.00% | exact |
| `panel-chat-group` | 57 | 57 | 0 | 100.00% | exact |
| `panel-chat-system` | 66 | 66 | 0 | 100.00% | exact |
| `panel-chat-empty` | 42 | 42 | 0 | 100.00% | exact |
| `panel-chat-scrolled-middle` | 66 | 66 | 0 | 100.00% | exact |
| `panel-chat-scroll-up-hover` | 69 | 69 | 0 | 100.00% | exact |
| `panel-chat-scroll-down-hover` | 69 | 69 | 0 | 100.00% | exact |
| `panel-inventory-empty` | 31 | 31 | 0 | 100.00% | exact |
| `panel-inventory-full` | 33 | 33 | 0 | 100.00% | exact |
| `panel-inventory-hover` | 45 | 45 | 0 | 100.00% | exact |
| `panel-inventory-buttons-hover` | 33 | 33 | 0 | 100.00% | exact |
| `panel-inventory-right-hover` | 33 | 33 | 0 | 100.00% | exact |
| `panel-spells-empty` | 35 | 35 | 0 | 100.00% | exact |
| `panel-spells-full` | 51 | 51 | 0 | 100.00% | exact |
| `panel-spells-hover` | 64 | 64 | 0 | 100.00% | exact |
| `panel-spells-scrolled-middle` | 51 | 51 | 0 | 100.00% | exact |
| `panel-spells-scroll-hover` | 51 | 51 | 0 | 100.00% | exact |
| `panel-skills-empty` | 35 | 35 | 0 | 100.00% | exact |
| `panel-skills-full` | 51 | 51 | 0 | 100.00% | exact |
| `panel-skills-selected` | 56 | 56 | 0 | 100.00% | exact |
| `panel-skills-hover` | 52 | 52 | 0 | 100.00% | exact |
| `panel-skills-scrolled-middle` | 51 | 51 | 0 | 100.00% | exact |
| `panel-status` | 79 | 79 | 0 | 100.00% | exact |
| `panel-status-no-points` | 73 | 73 | 0 | 100.00% | exact |
| `panel-players-empty` | 35 | 35 | 0 | 100.00% | exact |
| `panel-players-full` | 98 | 98 | 0 | 100.00% | exact |
| `panel-players-scrolled-middle` | 98 | 98 | 0 | 100.00% | exact |
| `panel-players-scroll-hover` | 98 | 98 | 0 | 100.00% | exact |
| `panel-players-filter-marked` | 98 | 98 | 0 | 100.00% | exact |
| `panel-group-empty` | 34 | 34 | 0 | 100.00% | exact |
| `panel-group-full` | 114 | 114 | 0 | 100.00% | exact |
| `panel-group-scrolled-middle` | 146 | 146 | 0 | 100.00% | exact |
| `panel-group-hover` | 82 | 82 | 0 | 100.00% | exact |
| `panel-settings` | 60 | 60 | 0 | 100.00% | exact |
| `panel-settings-hover` | 60 | 60 | 0 | 100.00% | exact |
| `panel-help` | 44 | 44 | 0 | 100.00% | exact |
| `panel-help-empty` | 32 | 32 | 0 | 100.00% | exact |
| `panel-help-scrolled` | 53 | 53 | 0 | 100.00% | exact |
| `panel-help-scroll-hover` | 44 | 44 | 0 | 100.00% | exact |
| `panel-news-empty` | 32 | 32 | 0 | 100.00% | exact |
| `panel-news-full` | 44 | 44 | 0 | 100.00% | exact |
| `panel-news-scrolled-middle` | 41 | 41 | 0 | 100.00% | exact |
| `panel-news-scroll-hover` | 44 | 44 | 0 | 100.00% | exact |
| `window-quest-list` | 79 | 79 | 0 | 100.00% | exact |
| `window-quest-selected` | 81 | 81 | 0 | 100.00% | exact |
| `window-quest-empty` | 55 | 53 | 2 | 96.82% | reference-only row highlight (gfx002#127 level 12) left by the recorder |
| `window-quest-history` | 79 | 79 | 0 | 100.00% | exact |
| `window-quest-long-scrolled` | 162 | 162 | 0 | 100.00% | exact |
| `window-quest-close-hover` | 63 | 61 | 2 | 96.82% | reference-only row highlight (gfx002#127 level 12) left by the recorder |
| `window-learn-menu` | 62 | 62 | 0 | 100.00% | exact |
| `window-learn-skill-list` | 68 | 68 | 0 | 100.00% | exact |
| `window-learn-skill-list-scrolled` | 68 | 67 | 1 | 97.82% | reference-only row highlight (gfx002#127 level 12) left by the recorder |
| `window-learn-skill-info` | 63 | 62 | 1 | 99.58% | reference-only row highlight (gfx002#127 level 12) left by the recorder |
| `window-learn-reset` | 73 | 72 | 1 | 99.54% | reference-only row highlight (gfx002#127 level 12) left by the recorder |
| `window-stat` | 90 | 90 | 0 | 100.00% | exact |
| `window-stat-close-hover` | 90 | 90 | 0 | 100.00% | exact |
| `window-barber` | 53 | 53 | 0 | 100.00% | exact |
| `window-barber-accept-hover` | 53 | 52 | 1 | 99.61% | reference-only row highlight (gfx002#127 level 12) left by the recorder |
| `window-barber-prev-next-hover` | 55 | 54 | 1 | 99.61% | reference-only row highlight (gfx002#127 level 12) left by the recorder |
| `window-chest` | 72 | 72 | 0 | 100.00% | exact |
| `window-chest-empty` | 47 | 46 | 1 | 94.85% | reference-only row highlight (gfx002#127 level 12) left by the recorder |
| `window-chest-close-hover` | 72 | 71 | 1 | 97.85% | reference-only row highlight (gfx002#127 level 12) left by the recorder |
| `window-memo` | 79 | 79 | 0 | 100.00% | exact |
| `window-memo-hover` | 100 | 100 | 0 | 100.00% | exact |
| `window-memo-long-scrolled` | 100 | 100 | 0 | 100.00% | exact |
| `window-memo-item` | 60 | 60 | 0 | 100.00% | exact |
| `window-memo-npc` | 68 | 68 | 0 | 100.00% | exact |
| `window-memo-empty` | 52 | 51 | 1 | 97.78% | reference-only row highlight (gfx002#127 level 12) left by the recorder |
| `window-dialog-page-1` | 58 | 58 | 0 | 100.00% | exact |
| `window-dialog-page-2` | 64 | 64 | 0 | 100.00% | exact |
| `window-dialog-quest-list` | 58 | 58 | 0 | 100.00% | exact |
| `window-dialog-long-scrolled` | 70 | 70 | 0 | 100.00% | exact |
| `window-report` | 71 | 71 | 0 | 100.00% | exact |
| `window-report-long-scrolled` | 82 | 82 | 0 | 100.00% | exact |
| `window-report-empty` | 52 | 51 | 1 | 97.78% | reference-only row highlight (gfx002#127 level 12) left by the recorder |
| `window-report-close-hover` | 54 | 53 | 1 | 97.73% | reference-only row highlight (gfx002#127 level 12) left by the recorder |
| `window-guild-main` | 64 | 64 | 0 | 100.00% | exact |
| `window-guild-membership` | 61 | 61 | 0 | 100.00% | exact |
| `window-guild-manage` | 67 | 67 | 0 | 100.00% | exact |
| `window-guild-lookup` | 58 | 58 | 0 | 100.00% | exact |
| `window-guild-join-page` | 63 | 63 | 0 | 100.00% | exact |
| `window-guild-long-scrolled` | 77 | 77 | 0 | 100.00% | exact |
| `window-guild-back-hover` | 62 | 62 | 0 | 100.00% | exact |
| `window-inn-menu` | 58 | 58 | 0 | 100.00% | exact |
| `window-inn-citizen-menu` | 59 | 59 | 0 | 100.00% | exact |
| `window-inn-question` | 63 | 63 | 0 | 100.00% | exact |
| `window-inn-long-scrolled` | 77 | 77 | 0 | 100.00% | exact |
| `window-inn-back-hover` | 59 | 59 | 0 | 100.00% | exact |
| `window-law-menu` | 55 | 55 | 0 | 100.00% | exact |
| `window-law-marriage-menu` | 59 | 59 | 0 | 100.00% | exact |
| `window-law-text` | 61 | 61 | 0 | 100.00% | exact |
| `window-law-long-scrolled` | 77 | 77 | 0 | 100.00% | exact |
| `window-law-back-hover` | 59 | 59 | 0 | 100.00% | exact |
| `window-locker-full` | 106 | 106 | 0 | 100.00% | exact |
| `window-locker-empty` | 51 | 51 | 0 | 100.00% | exact |
| `window-locker-scrolled` | 105 | 105 | 0 | 100.00% | exact |
| `window-locker-hover` | 105 | 105 | 0 | 100.00% | exact |
| `window-locker-close-hover` | 64 | 64 | 0 | 100.00% | exact |
| `window-shop-menu` | 64 | 64 | 0 | 100.00% | exact |
| `window-shop-buy` | 78 | 78 | 0 | 100.00% | exact |
| `window-shop-sell` | 78 | 78 | 0 | 100.00% | exact |
| `window-shop-craft` | 57 | 57 | 0 | 100.00% | exact |
| `window-shop-buy-scrolled` | 77 | 77 | 0 | 100.00% | exact |
| `window-shop-back-hover` | 77 | 77 | 0 | 100.00% | exact |
| `window-crafter-1-ingredient` | 62 | 62 | 0 | 100.00% | exact |
| `window-crafter-2-ingredient` | 68 | 68 | 0 | 100.00% | exact |
| `window-crafter-3-ingredient` | 75 | 75 | 0 | 100.00% | exact |
| `window-crafter-4-ingredient` | 79 | 79 | 0 | 100.00% | exact |
| `window-crafter-blocked` | 73 | 73 | 0 | 100.00% | exact |
| `window-crafter-hover` | 75 | 75 | 0 | 99.73% | runtime generic tooltip (surface-309) recorded on hover; it has no screen data/model op (frame pixels are counted in the pixel share) |
| `window-jukebox-playing` | 57 | 57 | 0 | 100.00% | exact |
| `window-jukebox-ready` | 55 | 55 | 0 | 100.00% | exact |
| `window-jukebox-close-hover` | 55 | 55 | 0 | 100.00% | exact |
| `window-musician` | 46 | 46 | 0 | 100.00% | exact |
| `window-musician-hover` | 47 | 47 | 0 | 100.00% | exact |
| `window-bank` | 60 | 60 | 0 | 100.00% | exact |
| `window-bank-close-hover` | 59 | 59 | 0 | 100.00% | exact |
| `window-book` | 74 | 74 | 0 | 100.00% | exact |
| `window-book-long-scrolled` | 107 | 107 | 0 | 100.00% | exact |
| `window-book-close-hover` | 65 | 65 | 0 | 100.00% | exact |
| `window-paperdoll` | 61 | 61 | 0 | 100.00% | exact |
| `window-paperdoll-other` | 55 | 55 | 0 | 100.00% | exact |
| `window-paperdoll-hover` | 61 | 61 | 0 | 98.88% | runtime generic tooltip (surface-309) recorded on hover; it has no screen data/model op (frame pixels are counted in the pixel share) |
| `window-paperdoll-close-hover` | 61 | 61 | 0 | 100.00% | exact |
| `window-captcha` | 51 | 51 | 0 | 100.00% | exact |
| `window-captcha-ok-hover` | 51 | 51 | 0 | 100.00% | exact |
| `window-visualdoc` | 46 | 46 | 0 | 100.00% | exact |
| `window-visualdoc-close-hover` | 46 | 46 | 0 | 100.00% | exact |
| `window-hotkeys-empty` | 62 | 62 | 0 | 100.00% | exact |
| `window-hotkeys` | 64 | 64 | 0 | 100.00% | exact |
| `window-hotkeys-hover` | 65 | 65 | 0 | 99.16% | runtime generic tooltip (surface-309) recorded on hover; it has no screen data/model op (frame pixels are counted in the pixel share) |
| `window-hotkeys-close-hover` | 64 | 64 | 0 | 100.00% | exact |
| `window-trade` | 102 | 102 | 0 | 100.00% | exact |
| `window-trade-empty` | 62 | 61 | 1 | 96.52% | reference-only row highlight (gfx002#127 level 12) left by the recorder |
| `window-trade-scrolled` | 112 | 111 | 1 | 98.45% | reference-only row highlight (gfx002#127 level 12) left by the recorder |
| `window-trade-agree-hover` | 82 | 81 | 1 | 98.59% | reference-only row highlight (gfx002#127 level 12) left by the recorder |
| `window-trade-cancel-hover` | 82 | 81 | 1 | 98.59% | reference-only row highlight (gfx002#127 level 12) left by the recorder |
| `window-msgboard-list` | 69 | 69 | 0 | 100.00% | exact |
| `window-msgboard-read` | 55 | 55 | 0 | 100.00% | exact |
| `window-msgboard-compose` | 56 | 56 | 0 | 100.00% | exact |
| `window-msgboard-long-scrolled` | 99 | 99 | 0 | 100.00% | exact |
| `window-msgboard-empty` | 51 | 51 | 0 | 100.00% | exact |
| `window-msgboard-close-hover` | 67 | 67 | 0 | 100.00% | exact |
| `window-social-friends` | 65 | 65 | 0 | 100.00% | exact |
| `window-social-ignore` | 62 | 62 | 0 | 100.00% | exact |
| `window-social-long-scrolled` | 76 | 76 | 0 | 100.00% | exact |
| `window-social-empty` | 52 | 52 | 0 | 100.00% | exact |
| `window-social-buttons-hover` | 58 | 58 | 0 | 100.00% | exact |
| `box-message-small` | 50 | 50 | 0 | 100.00% | exact |
| `box-message-small-cancel-hover` | 51 | 51 | 0 | 100.00% | exact |
| `box-message-large` | 60 | 60 | 0 | 100.00% | exact |
| `box-message-large-cancel-hover` | 55 | 55 | 0 | 100.00% | exact |
| `box-input` | 51 | 51 | 0 | 100.00% | exact |
| `box-input-ok-hover` | 51 | 51 | 0 | 100.00% | exact |
| `box-input-form` | 64 | 64 | 0 | 100.00% | exact |
| `box-input-form-long` | 75 | 75 | 0 | 100.00% | exact |
| `box-amount` | 54 | 54 | 0 | 100.00% | exact |
| `box-amount-junk` | 54 | 54 | 0 | 100.00% | exact |
| `box-player-menu` | 47 | 47 | 0 | 100.00% | exact |
| `main-screen-tab-hover-third-right` | 69 | 69 | 0 | 100.00% | exact |
| `create-character-hair-prev-hover` | 50 | 50 | 0 | 100.00% | exact |
| `create-character-hair-next-hover` | 50 | 50 | 0 | 100.00% | exact |
| `create-character-preview-hover` | 50 | 50 | 0 | 100.00% | exact |
| `character-select-corner-hover` | 19 | 19 | 0 | 100.00% | exact |
| `character-select-slot-2-login-hover` | 23 | 23 | 0 | 100.00% | exact |
| `character-select-slot-3-login-hover` | 23 | 23 | 0 | 100.00% | exact |
| `character-select-slot-2-delete-hover` | 23 | 23 | 0 | 100.00% | exact |
| `character-select-slot-3-delete-hover` | 23 | 23 | 0 | 100.00% | exact |
| `change-password-cancel-hover` | 38 | 38 | 0 | 100.00% | exact |
| `password-reset-confirm-hover` | 23 | 23 | 0 | 100.00% | exact |
| `password-reset-cancel-hover` | 23 | 23 | 0 | 100.00% | exact |
| `password-reset-close-hover` | 23 | 23 | 0 | 100.00% | exact |
| `signup-code-confirm-hover` | 17 | 17 | 0 | 100.00% | exact |
| `signup-code-cancel-hover` | 17 | 17 | 0 | 100.00% | exact |
| `signup-code-close-hover` | 17 | 17 | 0 | 100.00% | exact |
| `menu-message-confirm-other-hover` | 14 | 14 | 0 | 100.00% | exact |
| `menu-message-progress-cancel-hover` | 15 | 15 | 0 | 100.00% | exact |
| `panel-spells-scroll-down-hover` | 49 | 49 | 0 | 100.00% | exact |
| `panel-skills-scroll-up-hover` | 49 | 49 | 0 | 100.00% | exact |
| `panel-skills-scroll-down-hover` | 49 | 49 | 0 | 100.00% | exact |
| `panel-players-scroll-up-hover` | 69 | 69 | 0 | 100.00% | exact |
| `panel-players-filter-friends` | 33 | 33 | 0 | 100.00% | exact |
| `panel-players-filter-guild` | 69 | 69 | 0 | 100.00% | exact |
| `panel-group-scroll-down-hover` | 144 | 144 | 0 | 100.00% | exact |
| `panel-settings-hover-sound` | 58 | 58 | 0 | 100.00% | exact |
| `panel-settings-hover-music` | 58 | 58 | 0 | 100.00% | exact |
| `panel-settings-hover-keyboard` | 58 | 58 | 0 | 100.00% | exact |
| `panel-settings-hover-language` | 58 | 58 | 0 | 100.00% | exact |
| `panel-settings-hover-private-messages` | 58 | 58 | 0 | 100.00% | exact |
| `panel-settings-hover-balloons` | 58 | 58 | 0 | 100.00% | exact |
| `panel-settings-hover-filter` | 58 | 58 | 0 | 100.00% | exact |
| `panel-settings-hover-log-chat` | 58 | 58 | 0 | 100.00% | exact |
| `panel-settings-hover-requests` | 58 | 58 | 0 | 100.00% | exact |
| `panel-settings-hover-game-help` | 58 | 58 | 0 | 100.00% | exact |
| `panel-help-scroll-down-hover` | 51 | 51 | 0 | 100.00% | exact |
| `panel-news-scroll-up-hover` | 39 | 39 | 0 | 100.00% | exact |
| `window-quest-history-button-hover` | 67 | 67 | 0 | 100.00% | exact |
| `window-quest-scroll-up-hover` | 157 | 157 | 0 | 100.00% | exact |
| `window-quest-scroll-down-hover` | 157 | 157 | 0 | 100.00% | exact |
| `window-learn-close-hover` | 63 | 62 | 1 | 97.90% | reference-only row highlight (gfx002#127 level 12) left by the recorder |
| `window-learn-menu-close-hover` | 58 | 57 | 1 | 98.36% | reference-only row highlight (gfx002#127 level 12) left by the recorder |
| `window-learn-back-hover` | 63 | 62 | 1 | 97.90% | reference-only row highlight (gfx002#127 level 12) left by the recorder |
| `window-learn-scroll-up-hover` | 63 | 62 | 1 | 97.90% | reference-only row highlight (gfx002#127 level 12) left by the recorder |
| `window-learn-scroll-down-hover` | 63 | 62 | 1 | 97.90% | reference-only row highlight (gfx002#127 level 12) left by the recorder |
| `window-barber-close-hover` | 48 | 47 | 1 | 97.91% | reference-only row highlight (gfx002#127 level 12) left by the recorder; plus the recording used hair colour 2 while the other barber states and the preset use colour 1 |
| `window-memo-close-hover` | 55 | 55 | 0 | 100.00% | exact |
| `window-memo-scroll-up-hover` | 95 | 95 | 0 | 100.00% | exact |
| `window-memo-scroll-down-hover` | 95 | 95 | 0 | 100.00% | exact |
| `window-dialog-prev-hover` | 59 | 59 | 0 | 100.00% | exact |
| `window-dialog-next-hover` | 59 | 59 | 0 | 100.00% | exact |
| `window-dialog-scroll-up-hover` | 65 | 65 | 0 | 100.00% | exact |
| `window-dialog-scroll-down-hover` | 65 | 65 | 0 | 100.00% | exact |
| `window-report-scroll-up-hover` | 77 | 77 | 0 | 100.00% | exact |
| `window-report-scroll-down-hover` | 77 | 77 | 0 | 100.00% | exact |
| `window-guild-join` | 70 | 70 | 0 | 100.00% | exact |
| `window-guild-leave` | 64 | 64 | 0 | 100.00% | exact |
| `window-guild-create` | 70 | 70 | 0 | 100.00% | exact |
| `window-guild-info` | 69 | 69 | 0 | 100.00% | exact |
| `window-guild-description` | 54 | 54 | 0 | 100.00% | exact |
| `window-guild-remove-member` | 64 | 64 | 0 | 100.00% | exact |
| `window-guild-disband` | 62 | 62 | 0 | 100.00% | exact |
| `window-guild-bank` | 62 | 62 | 0 | 100.00% | exact |
| `window-guild-rank` | 64 | 64 | 0 | 100.00% | exact |
| `window-guild-member-list` | 64 | 64 | 0 | 100.00% | exact |
| `window-guild-main-close-hover` | 59 | 59 | 0 | 100.00% | exact |
| `window-guild-back-only-hover` | 57 | 57 | 0 | 100.00% | exact |
| `window-guild-close-only-hover` | 57 | 57 | 0 | 100.00% | exact |
| `window-guild-scroll-up-hover` | 72 | 72 | 0 | 100.00% | exact |
| `window-guild-scroll-down-hover` | 72 | 72 | 0 | 100.00% | exact |
| `window-inn-sign-up` | 64 | 64 | 0 | 100.00% | exact |
| `window-inn-unsubscribe` | 58 | 58 | 0 | 100.00% | exact |
| `window-inn-main-close-hover` | 53 | 53 | 0 | 100.00% | exact |
| `window-inn-back-only-hover` | 54 | 54 | 0 | 100.00% | exact |
| `window-inn-close-only-hover` | 54 | 54 | 0 | 100.00% | exact |
| `window-inn-scroll-up-hover` | 72 | 72 | 0 | 100.00% | exact |
| `window-inn-scroll-down-hover` | 72 | 72 | 0 | 100.00% | exact |
| `window-law-services` | 54 | 54 | 0 | 100.00% | exact |
| `window-law-marriage` | 64 | 64 | 0 | 100.00% | exact |
| `window-law-divorce` | 62 | 62 | 0 | 100.00% | exact |
| `window-law-main-close-hover` | 50 | 50 | 0 | 100.00% | exact |
| `window-law-back-only-hover` | 54 | 54 | 0 | 100.00% | exact |
| `window-law-close-only-hover` | 54 | 54 | 0 | 100.00% | exact |
| `window-law-scroll-up-hover` | 72 | 72 | 0 | 100.00% | exact |
| `window-law-scroll-down-hover` | 72 | 72 | 0 | 100.00% | exact |
| `window-locker-scroll-down-hover` | 100 | 100 | 0 | 100.00% | exact |
| `window-shop-menu-close-hover` | 58 | 58 | 0 | 100.00% | exact |
| `window-shop-close-only-hover` | 72 | 72 | 0 | 100.00% | exact |
| `window-shop-back-only-hover` | 72 | 72 | 0 | 100.00% | exact |
| `window-shop-scroll-up-hover` | 72 | 72 | 0 | 100.00% | exact |
| `window-shop-scroll-down-hover` | 72 | 72 | 0 | 100.00% | exact |
| `window-crafter-close-hover` | 63 | 63 | 0 | 100.00% | exact |
| `window-musician-close-hover` | 41 | 41 | 0 | 100.00% | exact |
| `window-book-scroll-up-hover` | 102 | 102 | 0 | 100.00% | exact |
| `window-book-scroll-down-hover` | 102 | 102 | 0 | 100.00% | exact |
| `window-trade-partner-scroll-up-hover` | 107 | 106 | 1 | 98.49% | reference-only row highlight (gfx002#127 level 12) left by the recorder |
| `window-trade-partner-scroll-down-hover` | 107 | 106 | 1 | 98.49% | reference-only row highlight (gfx002#127 level 12) left by the recorder |
| `window-trade-own-scroll-up-hover` | 107 | 106 | 1 | 98.49% | reference-only row highlight (gfx002#127 level 12) left by the recorder |
| `window-trade-own-scroll-down-hover` | 107 | 106 | 1 | 98.49% | reference-only row highlight (gfx002#127 level 12) left by the recorder |
| `window-msgboard-action-new-hover` | 62 | 62 | 0 | 100.00% | exact |
| `window-msgboard-close-only-hover` | 62 | 62 | 0 | 100.00% | exact |
| `window-msgboard-compose-submit-hover` | 51 | 51 | 0 | 100.00% | exact |
| `window-msgboard-read-delete-hover` | 51 | 51 | 0 | 100.00% | exact |
| `window-msgboard-scroll-up-hover` | 94 | 94 | 0 | 100.00% | exact |
| `window-msgboard-scroll-down-hover` | 94 | 94 | 0 | 100.00% | exact |
| `window-social-add-hover` | 55 | 55 | 0 | 100.00% | exact |
| `window-social-close-hover` | 55 | 55 | 0 | 100.00% | exact |
| `window-social-scroll-down-hover` | 71 | 71 | 0 | 100.00% | exact |
| `box-message-small-ok-hover` | 45 | 45 | 0 | 100.00% | exact |
| `box-message-small-ok-cancel-cancel-hover` | 46 | 46 | 0 | 100.00% | exact |
| `box-message-large-ok-hover` | 55 | 55 | 0 | 100.00% | exact |
| `box-message-large-ok-cancel-ok-hover` | 50 | 50 | 0 | 100.00% | exact |
| `box-message-large-ok-cancel-cancel-hover` | 50 | 50 | 0 | 100.00% | exact |
| `box-input-add-friend` | 48 | 48 | 0 | 100.00% | exact |
| `box-input-add-ignore` | 46 | 46 | 0 | 100.00% | exact |
| `box-input-guild-info` | 48 | 48 | 0 | 100.00% | exact |
| `box-input-guild-description` | 46 | 46 | 0 | 100.00% | exact |
| `box-input-remove-guild-member` | 46 | 46 | 0 | 100.00% | exact |
| `box-input-guild-member-list` | 48 | 48 | 0 | 100.00% | exact |
| `box-input-wedding-partner` | 48 | 48 | 0 | 100.00% | exact |
| `box-input-law-option-1` | 48 | 48 | 0 | 100.00% | exact |
| `box-input-law-option-2` | 48 | 48 | 0 | 100.00% | exact |
| `box-input-find-skill` | 48 | 48 | 0 | 100.00% | exact |
| `box-input-help-question` | 48 | 48 | 0 | 100.00% | exact |
| `box-input-inn-answer` | 46 | 46 | 0 | 100.00% | exact |
| `box-input-choose-title` | 48 | 48 | 0 | 100.00% | exact |
| `box-input-cancel-hover` | 48 | 48 | 0 | 100.00% | exact |
| `box-input-form-guild-create` | 59 | 59 | 0 | 100.00% | exact |
| `box-input-form-guild-join` | 55 | 55 | 0 | 100.00% | exact |
| `box-input-form-guild-rank-names` | 70 | 70 | 0 | 100.00% | exact |
| `box-input-form-guild-member-rank` | 55 | 55 | 0 | 100.00% | exact |
| `box-input-form-report-player` | 55 | 55 | 0 | 100.00% | exact |
| `box-input-form-ok-hover` | 59 | 59 | 0 | 100.00% | exact |
| `box-input-form-cancel-hover` | 55 | 55 | 0 | 100.00% | exact |
| `box-input-form-scroll-up-hover` | 70 | 70 | 0 | 100.00% | exact |
| `box-input-form-scroll-down-hover` | 70 | 70 | 0 | 100.00% | exact |
| `box-amount-cancel-hover` | 49 | 49 | 0 | 100.00% | exact |
| `box-amount-slider-hover` | 49 | 49 | 0 | 100.00% | exact |
| `box-player-menu-option-0` | 42 | 42 | 0 | 100.00% | exact |
| `box-player-menu-option-1` | 42 | 42 | 0 | 100.00% | exact |
| `box-player-menu-option-2` | 42 | 42 | 0 | 100.00% | exact |
| `box-player-menu-option-3` | 42 | 42 | 0 | 100.00% | exact |
| `box-player-menu-option-4` | 42 | 42 | 0 | 100.00% | exact |
| `box-player-menu-option-5` | 42 | 42 | 0 | 100.00% | exact |
| `box-player-menu-option-6` | 42 | 42 | 0 | 100.00% | exact |
| `box-player-menu-option-7` | 42 | 42 | 0 | 100.00% | exact |
| `tip-item-type-02-currency` | 36 | 36 | 0 | 100.00% | exact |
| `tip-item-type-03-heal` | 36 | 36 | 0 | 100.00% | exact |
| `tip-item-type-04-teleport` | 36 | 36 | 0 | 100.00% | exact |
| `tip-item-type-09-key` | 36 | 36 | 0 | 100.00% | exact |
| `tip-item-type-10-weapon` | 38 | 38 | 0 | 100.00% | exact |
| `tip-item-type-11-shield` | 38 | 38 | 0 | 100.00% | exact |
| `tip-item-type-12-armor` | 42 | 42 | 0 | 100.00% | exact |
| `tip-item-type-13-hat` | 38 | 38 | 0 | 100.00% | exact |
| `tip-item-type-14-boots` | 38 | 38 | 0 | 100.00% | exact |
| `tip-item-type-15-gloves` | 40 | 40 | 0 | 100.00% | exact |
| `tip-item-type-16-accessory` | 36 | 36 | 0 | 100.00% | exact |
| `tip-item-type-17-belt` | 44 | 44 | 0 | 100.00% | exact |
| `tip-item-type-18-necklace` | 40 | 40 | 0 | 100.00% | exact |
| `tip-item-type-19-ring` | 38 | 38 | 0 | 100.00% | exact |
| `tip-item-type-20-armlet` | 40 | 40 | 0 | 100.00% | exact |
| `tip-item-type-21-bracer` | 38 | 38 | 0 | 100.00% | exact |
| `tip-item-type-22-alcohol` | 36 | 36 | 0 | 100.00% | exact |
| `tip-item-type-23-effect-potion` | 36 | 36 | 0 | 100.00% | exact |
| `tip-item-type-24-hair-dye` | 36 | 36 | 0 | 100.00% | exact |
| `tip-item-type-25-cure-curse` | 36 | 36 | 0 | 100.00% | exact |
| `tip-item-extended-off` | 34 | 34 | 0 | 100.00% | exact |
| `tip-item-flip-edge` | 38 | 38 | 0 | 99.78% | tooltip/button draw order: the reference paints the two inventory arrow buttons after the tooltip; the model layer order paints the tooltip after the panel buttons (all ops match) |
| `tip-item-bottom-limit` | 34 | 34 | 0 | 100.00% | exact |
| `tip-spell` | 44 | 44 | 0 | 100.00% | exact |
| `tip-spell-heal` | 42 | 42 | 0 | 100.00% | exact |
| `tip-spell-bard` | 40 | 40 | 0 | 100.00% | exact |
| `drag-item` | 33 | 33 | 0 | 100.00% | exact |
| `drag-item-wide` | 31 | 31 | 0 | 100.00% | exact |
| `drag-spell` | 34 | 34 | 0 | 100.00% | exact |
| `drag-skill` | 34 | 34 | 0 | 100.00% | exact |
| `status-minimap` | 70 | 70 | 0 | 100.00% | exact |
| `status-inventory` | 70 | 70 | 0 | 100.00% | exact |
| `status-spells` | 70 | 70 | 0 | 100.00% | exact |
| `status-skills` | 70 | 70 | 0 | 100.00% | exact |
| `status-chat` | 70 | 70 | 0 | 100.00% | exact |
| `status-status` | 70 | 70 | 0 | 100.00% | exact |
| `status-paperdoll` | 70 | 70 | 0 | 100.00% | exact |
| `status-hotkeys` | 70 | 70 | 0 | 100.00% | exact |
| `status-playerlist` | 70 | 70 | 0 | 100.00% | exact |
| `status-group` | 70 | 70 | 0 | 100.00% | exact |
| `status-settings` | 70 | 70 | 0 | 100.00% | exact |
| `status-friends` | 70 | 70 | 0 | 100.00% | exact |
| `status-ignore` | 70 | 70 | 0 | 100.00% | exact |
| `status-corner` | 70 | 70 | 0 | 100.00% | exact |
| `status-inventory-drop-button` | 34 | 34 | 0 | 100.00% | exact |
| `status-inventory-junk-button` | 34 | 34 | 0 | 100.00% | exact |
| `status-item` | 46 | 46 | 0 | 100.00% | exact |
| `status-spell` | 60 | 60 | 0 | 100.00% | exact |
| `status-skill` | 38 | 38 | 0 | 100.00% | exact |
| `status-shop-item` | 104 | 104 | 0 | 100.00% | exact |
| `status-locker-item` | 132 | 132 | 0 | 99.03% | runtime generic tooltip (surface-309) recorded on hover; it has no screen data/model op (frame pixels are counted in the pixel share) |
| `status-learn-skill` | 94 | 94 | 0 | 100.00% | exact |
| `status-settings-help` | 61 | 61 | 0 | 100.00% | exact |
| `status-paperdoll-head` | 87 | 87 | 0 | 98.80% | runtime generic tooltip (surface-309) recorded on hover; it has no screen data/model op (frame pixels are counted in the pixel share) |
| `status-paperdoll-necklace` | 87 | 87 | 0 | 97.55% | runtime generic tooltip (surface-309) recorded on hover; it has no screen data/model op (frame pixels are counted in the pixel share) |
| `status-paperdoll-weapon` | 87 | 87 | 0 | 97.44% | runtime generic tooltip (surface-309) recorded on hover; it has no screen data/model op (frame pixels are counted in the pixel share) |
| `status-paperdoll-armor` | 87 | 87 | 0 | 98.67% | runtime generic tooltip (surface-309) recorded on hover; it has no screen data/model op (frame pixels are counted in the pixel share) |
| `status-paperdoll-shield` | 87 | 87 | 0 | 98.84% | runtime generic tooltip (surface-309) recorded on hover; it has no screen data/model op (frame pixels are counted in the pixel share) |
| `status-paperdoll-gloves` | 87 | 87 | 0 | 98.37% | runtime generic tooltip (surface-309) recorded on hover; it has no screen data/model op (frame pixels are counted in the pixel share) |
| `status-paperdoll-belt` | 87 | 87 | 0 | 97.01% | runtime generic tooltip (surface-309) recorded on hover; it has no screen data/model op (frame pixels are counted in the pixel share) |
| `status-paperdoll-ring1` | 87 | 87 | 0 | 98.64% | runtime generic tooltip (surface-309) recorded on hover; it has no screen data/model op (frame pixels are counted in the pixel share) |
| `status-paperdoll-ring2` | 87 | 87 | 0 | 98.64% | runtime generic tooltip (surface-309) recorded on hover; it has no screen data/model op (frame pixels are counted in the pixel share) |
| `status-paperdoll-boots` | 87 | 87 | 0 | 98.86% | runtime generic tooltip (surface-309) recorded on hover; it has no screen data/model op (frame pixels are counted in the pixel share) |
| `status-paperdoll-armlet1` | 87 | 87 | 0 | 97.71% | runtime generic tooltip (surface-309) recorded on hover; it has no screen data/model op (frame pixels are counted in the pixel share) |
| `status-paperdoll-armlet2` | 87 | 87 | 0 | 97.71% | runtime generic tooltip (surface-309) recorded on hover; it has no screen data/model op (frame pixels are counted in the pixel share) |
| `status-paperdoll-bracer1` | 87 | 87 | 0 | 98.38% | runtime generic tooltip (surface-309) recorded on hover; it has no screen data/model op (frame pixels are counted in the pixel share) |
| `status-paperdoll-bracer2` | 87 | 87 | 0 | 98.38% | runtime generic tooltip (surface-309) recorded on hover; it has no screen data/model op (frame pixels are counted in the pixel share) |
| `status-paperdoll-accessory` | 87 | 87 | 0 | 98.62% | runtime generic tooltip (surface-309) recorded on hover; it has no screen data/model op (frame pixels are counted in the pixel share) |

## Residual categories and recorder faults

- **Reference-only row highlight residue (26 captures, 28 records).** `quest empty/close-hover` (2 each), `learn skill-list-scrolled/skill-info/reset/close-hover/menu-close-hover/back-hover/scroll-up-hover/scroll-down-hover` (1 each), `barber accept-hover/arrows-hover/close-hover` (1 each), `chest empty/close-hover` (1 each), `memo empty` (1), `report empty/close-hover` (1 each), and `trade empty/scrolled-middle/agree-hover/cancel-hover/partner-scroll-up/down-hover/own-scroll-up/down-hover` (1 each). Each extra record is `alpha gfx002#127 dst=... level=12`, the client row highlight at row 0. The controller constructor sets its hover row to -1, but the recorder reuses controller objects across captures and does not reset the remembered hover row on open/close, so a later capture can retain a highlight from an earlier hover; the screen preset semantic state has no hovered row (and some have an empty list), so the model correctly draws none. The corresponding pixels are the residual pixel-share loss (232x36 or 232x16/215x16 highlight rectangles).

- **Barber close-hover recorder state (also within the row-highlight capture).** The reference screenshot also renders the hair-style sheet and preview with hair colour 2 (reddish) while `window-barber`/`accept-hover`/`arrows-hover` and the preset use hair colour 1 (greenish). The recorder appends the close-hover state in a later block; this is a recording-state difference, not a screen-data difference.

- **Main status-line recorder timing.** `main-screen-status-line` (model-only 2 ops) has the status-line state in the recorder metadata and contents `[ Information ] Welcome to Endless Online.`, but the capture was taken after the 10-tick client timer had erased the line: the JSON has no graphic 126 background or text and the PNG lacks them. The model draws the stated state; the pixel difference is the status-line rectangle (1076 compared pixels).

- **Runtime generic tooltips (19 captures; all operations match).** `main` `locker-item` and 15 `paperdoll-*` states, `paperdoll slot-hover`, `crafter craft-hover`, `hotkeys item-hover` record the shared `Ctrl_tooltip.cpp` runtime surface `surface-309` (alpha, no EGF resource) and its text on hover. No tooltip screen exists in the data for these windows (the shared tooltip format gap in `docs/gui/client/windows-a.md` §4); the comparator classifies the runtime surface as dynamic for operation matching, but its frame pixels are still counted in the pixel share. Its text rectangles are excluded by the normal text mask; the remaining frame pixels produce the 0.0-3.0% residual. This is a known model/data gap, not hidden by a mask.

- **Inventory tooltip button order (1 capture, all ops match).** In `tip-item-flip-edge` the reference paints the two inventory arrow buttons (`gfx002#123`, 558x y391 and y418) after the shared tooltip surface, so the tooltip is underneath those buttons. The model has the tooltip as layer 205 above `panel-inventory` layer 200, so its buttons are under the tooltip. The residual is 230 pixels (two 23x26 button overlaps). `panel-inventory` has no element-level layer in the format; documented as an ordering gap.

- **Historical recorder faults fixed by `r9-fonts` and now exact.** Earlier recordings composed the menu background before the softpad state (`login-plain-*`, `password-reset-*`, `signup-*`, `credits`, `change-password`, `menu-loading`), leaked the paperdoll close-hover text (`window-paperdoll-close-hover`) and recorded a zero-width account-progress fill (`menu-message-progress*`). The recaptured files at 06:15-06:16 match exactly; the `menu-message-box` progress fill value is modelled as width 142 from the new recording, not as a zero-size reference call.

- **Not residual: panel-group health-bar corners.** The reference `Polyline` outline has four diagonal corner pixels per member row; the model now contains the four 1x1 corner fills, so `panel-group` is exact. Change-password background character now uses the recorded character attributes, so its three captures are exact.

- **Text/font note.** Pixel text rectangles are excluded as described above; operation comparison still checks the text box origin, face name (`Arial`/`MS Sans Serif`), size, colour, underline and alignment, and for content text checks only those properties. `r9-fonts` replaces the Arial stand-in; no screen data is bent to font metrics.

