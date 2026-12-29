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
| `main` | 68 | 4059 | 814 | 0 | 2 | 6648899 | 6694849 | 99.31% | recorder missed status line; runtime generic tooltip surface-309 |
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
| **Total** | **469** | **21847** | **4484** | **28** | **2** | **72898402** | **73039389** | **99.81%** | **28 reference-only + 2 model-only ops explained** |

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



# GUI comparison against the 0.0.28 reference recordings

Generated from `gui-compare --preset 0.0.28 --gfx /home/sorokya/Projects/EO/eostudio/target/testdata/client/gfx /home/sorokya/Projects/EO/eostudio/target/gui-reference-0.0.28` on 29 December 2026. The 405 recordings are game artwork and are never committed; the command writes side-by-side images and `report.txt`/`report.json` into `target/gui-compare-028/`.

## How to read the numbers

- The columns and comparison rules are the same as the 0.3.29K chapter: **Items** = model drawing operations plus reference-only/model-only operations; **Same** = matched operations plus content-text matches; **Different** = reference-only plus model-only operations.

- **Blits** compare file/library, resource, source rectangle, destination rectangle, transparency/key and blend level, with composed surfaces resolved to the bitmap actually painted. **Content texts** compare place, face, size, colour, underline and alignment, not words; fixed UI strings compare words.

- **Dynamic records** are the same exclusions as the 0.3.29K chapter: `map_scene` records, records outside the model screen bounds, the full-screen black clear, zero-size progress fills, repeated identical dirty-flag calls, and runtime surfaces without an EGF resource. Text drawn on such a runtime surface belongs to that surface. The report lists `dynamic model/reference` counts for every capture. Dynamic records are not a blanket pixel mask.

- **Pixel share** uses exactly two masks: (1) `map_scene` reference rectangles, except rectangles cleared by opaque model windows/fills (non-fullscreen, alpha 255), because those windows hide the map and must match; and (2) every model and reference text box, extended to at least 12 px tall, because the stand-in text faces are outside the screen data until `r9-fonts`. No tooltip, window or other UI rectangle is masked. `Compared` and `Equal` are counts after those masks.

- Every recorded state has a preview: missing previews = 0. Recordings are authoritative for client behaviour; the recorder faults and format gap below are documented, not copied into the preset data.

## Totals by screen

| Screen | Captures | Matched | Content | Reference-only | Model-only | Equal pixels | Compared pixels | Pixel share | Residual reason |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---|
| `account-name-grid` | 2 | 15 | 1 | 0 | 4 | 607048 | 608280 | 99.80% | edit shape format gap |
| `amount-box` | 4 | 192 | 26 | 0 | 0 | 511188 | 511188 | 100.00% | exact |
| `bank` | 2 | 109 | 16 | 0 | 0 | 273832 | 273832 | 100.00% | exact |
| `barber` | 2 | 105 | 14 | 0 | 0 | 267740 | 267740 | 100.00% | exact |
| `book` | 5 | 362 | 103 | 0 | 0 | 775360 | 775360 | 100.00% | exact |
| `change-password` | 3 | 66 | 24 | 0 | 0 | 877305 | 877305 | 100.00% | exact |
| `character-select` | 13 | 197 | 56 | 0 | 0 | 3921555 | 3921555 | 100.00% | exact |
| `chest` | 3 | 163 | 35 | 0 | 0 | 441296 | 441296 | 100.00% | exact |
| `create-account` | 5 | 89 | 44 | 0 | 60 | 1304590 | 1319845 | 98.84% | edit shape format gap |
| `create-character` | 7 | 189 | 35 | 0 | 0 | 2097025 | 2097025 | 100.00% | exact |
| `credits` | 1 | 31 | 21 | 0 | 0 | 268856 | 268856 | 100.00% | exact |
| `dialog` | 8 | 435 | 87 | 0 | 0 | 995248 | 995248 | 100.00% | exact |
| `drag` | 4 | 158 | 8 | 0 | 0 | 440636 | 440636 | 100.00% | exact |
| `guild` | 22 | 1210 | 217 | 0 | 0 | 3332074 | 3332074 | 100.00% | exact |
| `inn` | 12 | 650 | 115 | 0 | 0 | 1831914 | 1831914 | 100.00% | exact |
| `input-box` | 16 | 704 | 106 | 0 | 0 | 1980532 | 1980532 | 100.00% | exact |
| `input-form` | 11 | 426 | 46 | 152 | 152 | 1028631 | 1410957 | 72.90% | input-form recorder position fault |
| `intro` | 1 | 1 | 0 | 0 | 0 | 307200 | 307200 | 100.00% | exact |
| `jukebox` | 3 | 154 | 22 | 0 | 0 | 390708 | 390708 | 100.00% | exact |
| `large-message-box` | 5 | 198 | 22 | 39 | 39 | 478663 | 618960 | 77.33% | message-box recorder baseline fault (x-20) |
| `law` | 13 | 694 | 118 | 0 | 0 | 2010936 | 2010936 | 100.00% | exact |
| `learn` | 10 | 570 | 104 | 0 | 0 | 1504110 | 1504110 | 100.00% | exact |
| `locker` | 6 | 360 | 85 | 0 | 0 | 897222 | 897222 | 100.00% | exact |
| `login` | 4 | 34 | 6 | 0 | 16 | 1203072 | 1207520 | 99.63% | edit shape format gap |
| `main` | 61 | 3871 | 734 | 0 | 0 | 5888490 | 5888490 | 100.00% | exact |
| `main-menu` | 5 | 30 | 5 | 0 | 0 | 1489600 | 1489600 | 100.00% | exact |
| `memo` | 7 | 439 | 153 | 0 | 0 | 978598 | 978598 | 100.00% | exact |
| `menu-loading` | 8 | 176 | 72 | 0 | 0 | 2244120 | 2244120 | 100.00% | exact |
| `menu-message-box` | 11 | 123 | 36 | 0 | 0 | 3186720 | 3186720 | 100.00% | exact |
| `menu-text-window` | 7 | 111 | 41 | 0 | 0 | 1933120 | 1933120 | 100.00% | exact |
| `message-board` | 12 | 677 | 170 | 0 | 0 | 2123964 | 2123964 | 100.00% | exact |
| `message-box` | 4 | 160 | 18 | 18 | 18 | 383952 | 473988 | 81.00% | message-box recorder baseline fault (x-20) |
| `musician` | 3 | 129 | 14 | 0 | 0 | 373366 | 373366 | 100.00% | exact |
| `panel-chat` | 10 | 562 | 71 | 0 | 0 | 818970 | 818970 | 100.00% | exact |
| `panel-group` | 5 | 481 | 54 | 0 | 0 | 498158 | 498158 | 100.00% | exact |
| `panel-help` | 5 | 210 | 29 | 0 | 0 | 420600 | 420600 | 100.00% | exact |
| `panel-inventory` | 5 | 184 | 15 | 0 | 0 | 546531 | 546531 | 100.00% | exact |
| `panel-news` | 5 | 196 | 19 | 0 | 0 | 476500 | 476500 | 100.00% | exact |
| `panel-playerlist` | 8 | 462 | 160 | 0 | 0 | 684660 | 684660 | 100.00% | exact |
| `panel-settings` | 11 | 543 | 121 | 0 | 0 | 1106072 | 1106072 | 100.00% | exact |
| `panel-skills` | 7 | 348 | 16 | 0 | 0 | 768825 | 768825 | 100.00% | exact |
| `panel-spells` | 6 | 386 | 14 | 0 | 0 | 658913 | 658913 | 100.00% | exact |
| `panel-status` | 2 | 112 | 46 | 0 | 0 | 178224 | 178224 | 100.00% | exact |
| `paperdoll` | 4 | 207 | 46 | 0 | 0 | 728480 | 728480 | 100.00% | exact |
| `password-grid` | 3 | 34 | 6 | 0 | 0 | 909000 | 909000 | 100.00% | exact |
| `player-menu` | 9 | 373 | 37 | 0 | 0 | 842048 | 842048 | 100.00% | exact |
| `quest` | 9 | 732 | 191 | 4 | 0 | 1730048 | 1743808 | 99.21% | stale quest row highlight (recorder) |
| `report` | 6 | 337 | 90 | 0 | 0 | 854316 | 854316 | 100.00% | exact |
| `shop` | 11 | 661 | 149 | 0 | 0 | 1655702 | 1655702 | 100.00% | exact |
| `social` | 8 | 427 | 91 | 0 | 0 | 1210706 | 1210706 | 100.00% | exact |
| `stat` | 2 | 144 | 42 | 0 | 0 | 267024 | 267024 | 100.00% | exact |
| `trade` | 9 | 678 | 209 | 0 | 0 | 1887508 | 1887508 | 100.00% | exact |
| **Total** | **405** | **19905** | **3960** | **213** | **289** | **62590956** | **63238310** | **98.98%** | **213 reference-only + 289 model-only ops explained** |

## Per recording

Recording names are the reference JSON/image file stems; every entry in `target/gui-reference-0.0.28/index.json` has a row (405 rows; 0 missing previews).

| Recording | Items | Same | Different | Pixels | Reason |
|---|---:|---:|---:|---:|---|
| `intro-logo` | 1 | 1 | 0 | 100.00% | exact |
| `main-menu-normal` | 7 | 7 | 0 | 100.00% | exact |
| `main-menu-create-account-hover` | 7 | 7 | 0 | 100.00% | exact |
| `main-menu-play-hover` | 7 | 7 | 0 | 100.00% | exact |
| `main-menu-credits-hover` | 7 | 7 | 0 | 100.00% | exact |
| `main-menu-exit-hover` | 7 | 7 | 0 | 100.00% | exact |
| `credits-scrolling` | 52 | 52 | 0 | 100.00% | exact |
| `create-account-empty` | 29 | 17 | 12 | 98.84% | VCL edit RoundRect shape format gap: reference records shape roundrect (dynamic), model draws gfx002#173 edit backgrounds |
| `create-account-filled` | 41 | 29 | 12 | 98.84% | VCL edit RoundRect shape format gap: reference records shape roundrect (dynamic), model draws gfx002#173 edit backgrounds |
| `create-account-create-hover` | 41 | 29 | 12 | 98.84% | VCL edit RoundRect shape format gap: reference records shape roundrect (dynamic), model draws gfx002#173 edit backgrounds |
| `create-account-cancel-hover` | 41 | 29 | 12 | 98.84% | VCL edit RoundRect shape format gap: reference records shape roundrect (dynamic), model draws gfx002#173 edit backgrounds |
| `create-account-close-hover` | 41 | 29 | 12 | 98.84% | VCL edit RoundRect shape format gap: reference records shape roundrect (dynamic), model draws gfx002#173 edit backgrounds |
| `login-plain-empty` | 11 | 7 | 4 | 99.63% | VCL edit RoundRect shape format gap: reference records shape roundrect (dynamic), model draws gfx002#173 edit backgrounds |
| `login-plain-filled` | 15 | 11 | 4 | 99.63% | VCL edit RoundRect shape format gap: reference records shape roundrect (dynamic), model draws gfx002#173 edit backgrounds |
| `login-plain-confirm-hover` | 15 | 11 | 4 | 99.63% | VCL edit RoundRect shape format gap: reference records shape roundrect (dynamic), model draws gfx002#173 edit backgrounds |
| `login-plain-login-hover` | 15 | 11 | 4 | 99.63% | VCL edit RoundRect shape format gap: reference records shape roundrect (dynamic), model draws gfx002#173 edit backgrounds |
| `login-account-grid-empty` | 9 | 7 | 2 | 99.80% | VCL edit RoundRect shape format gap: reference records shape roundrect (dynamic), model draws gfx002#173 edit backgrounds |
| `login-account-grid-filled` | 11 | 9 | 2 | 99.80% | VCL edit RoundRect shape format gap: reference records shape roundrect (dynamic), model draws gfx002#173 edit backgrounds |
| `login-password-grid` | 12 | 12 | 0 | 100.00% | exact |
| `login-password-grid-keys` | 17 | 17 | 0 | 100.00% | exact |
| `login-password-grid-login-hover` | 11 | 11 | 0 | 100.00% | exact |
| `character-select-0` | 10 | 10 | 0 | 100.00% | exact |
| `character-select-1` | 14 | 14 | 0 | 100.00% | exact |
| `character-select-2` | 19 | 19 | 0 | 100.00% | exact |
| `character-select-3` | 23 | 23 | 0 | 100.00% | exact |
| `character-select-new-character-hover` | 19 | 19 | 0 | 100.00% | exact |
| `character-select-change-password-hover` | 19 | 19 | 0 | 100.00% | exact |
| `character-select-slot-login-hover` | 19 | 19 | 0 | 100.00% | exact |
| `character-select-slot-delete-hover` | 19 | 19 | 0 | 100.00% | exact |
| `create-character` | 32 | 32 | 0 | 100.00% | exact |
| `create-character-ok-hover` | 32 | 32 | 0 | 100.00% | exact |
| `create-character-cancel-hover` | 32 | 32 | 0 | 100.00% | exact |
| `change-password` | 30 | 30 | 0 | 100.00% | exact |
| `change-password-ok-hover` | 30 | 30 | 0 | 100.00% | exact |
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
| `loading-wait` | 31 | 31 | 0 | 100.00% | exact |
| `loading-updating-map` | 31 | 31 | 0 | 100.00% | exact |
| `loading-updating-items` | 31 | 31 | 0 | 100.00% | exact |
| `loading-updating-npcs` | 31 | 31 | 0 | 100.00% | exact |
| `loading-updating-skills` | 31 | 31 | 0 | 100.00% | exact |
| `loading-updating-classes` | 31 | 31 | 0 | 100.00% | exact |
| `loading-updating-guilds` | 31 | 31 | 0 | 100.00% | exact |
| `loading-loading-game` | 31 | 31 | 0 | 100.00% | exact |
| `main-screen-base` | 72 | 72 | 0 | 100.00% | exact |
| `main-screen-status-line` | 75 | 75 | 0 | 100.00% | exact |
| `main-screen-chat-line` | 74 | 74 | 0 | 100.00% | exact |
| `main-screen-bar-texts` | 84 | 84 | 0 | 100.00% | exact |
| `main-screen-clock` | 72 | 72 | 0 | 100.00% | exact |
| `main-screen-corner-hover` | 72 | 72 | 0 | 100.00% | exact |
| `main-screen-tab-hover-inventory` | 72 | 72 | 0 | 100.00% | exact |
| `main-screen-tab-hover-minimap` | 72 | 72 | 0 | 100.00% | exact |
| `main-screen-tab-hover-spells` | 72 | 72 | 0 | 100.00% | exact |
| `main-screen-tab-hover-skills` | 72 | 72 | 0 | 100.00% | exact |
| `main-screen-tab-hover-chat` | 72 | 72 | 0 | 100.00% | exact |
| `main-screen-tab-hover-status` | 72 | 72 | 0 | 100.00% | exact |
| `main-screen-tab-hover-players` | 72 | 72 | 0 | 100.00% | exact |
| `main-screen-tab-hover-group` | 72 | 72 | 0 | 100.00% | exact |
| `main-screen-tab-hover-settings` | 72 | 72 | 0 | 100.00% | exact |
| `main-screen-tab-hover-help` | 72 | 72 | 0 | 100.00% | exact |
| `main-screen-friends-hover` | 72 | 72 | 0 | 100.00% | exact |
| `main-screen-ignore-hover` | 72 | 72 | 0 | 100.00% | exact |
| `main-screen-minimap` | 72 | 72 | 0 | 100.00% | exact |
| `main-screen-name-label` | 73 | 73 | 0 | 100.00% | exact |
| `main-screen-speech-balloon` | 72 | 72 | 0 | 100.00% | exact |
| `main-screen-timed-text` | 73 | 73 | 0 | 100.00% | exact |
| `main-screen-loading-map` | 75 | 75 | 0 | 100.00% | exact |
| `panel-chat-private-1` | 60 | 60 | 0 | 100.00% | exact |
| `panel-chat-private-2` | 60 | 60 | 0 | 100.00% | exact |
| `panel-chat-local` | 69 | 69 | 0 | 100.00% | exact |
| `panel-chat-global` | 57 | 57 | 0 | 100.00% | exact |
| `panel-chat-group` | 60 | 60 | 0 | 100.00% | exact |
| `panel-chat-system` | 69 | 69 | 0 | 100.00% | exact |
| `panel-chat-empty` | 45 | 45 | 0 | 100.00% | exact |
| `panel-chat-scrolled-middle` | 69 | 69 | 0 | 100.00% | exact |
| `panel-chat-scroll-up-hover` | 72 | 72 | 0 | 100.00% | exact |
| `panel-chat-scroll-down-hover` | 72 | 72 | 0 | 100.00% | exact |
| `panel-inventory-empty` | 37 | 37 | 0 | 100.00% | exact |
| `panel-inventory-full` | 39 | 39 | 0 | 100.00% | exact |
| `panel-inventory-hover` | 45 | 45 | 0 | 100.00% | exact |
| `panel-inventory-buttons-hover` | 39 | 39 | 0 | 100.00% | exact |
| `panel-inventory-right-hover` | 39 | 39 | 0 | 100.00% | exact |
| `panel-spells-empty` | 54 | 54 | 0 | 100.00% | exact |
| `panel-spells-full` | 70 | 70 | 0 | 100.00% | exact |
| `panel-spells-hover` | 76 | 76 | 0 | 100.00% | exact |
| `panel-spells-scrolled-middle` | 62 | 62 | 0 | 100.00% | exact |
| `panel-spells-scroll-hover` | 70 | 70 | 0 | 100.00% | exact |
| `panel-skills-empty` | 38 | 38 | 0 | 100.00% | exact |
| `panel-skills-full` | 54 | 54 | 0 | 100.00% | exact |
| `panel-skills-selected` | 59 | 59 | 0 | 100.00% | exact |
| `panel-skills-hover` | 55 | 55 | 0 | 100.00% | exact |
| `panel-skills-scrolled-middle` | 54 | 54 | 0 | 100.00% | exact |
| `panel-status` | 82 | 82 | 0 | 100.00% | exact |
| `panel-status-no-points` | 76 | 76 | 0 | 100.00% | exact |
| `panel-players-empty` | 38 | 38 | 0 | 100.00% | exact |
| `panel-players-full` | 101 | 101 | 0 | 100.00% | exact |
| `panel-players-scrolled-middle` | 101 | 101 | 0 | 100.00% | exact |
| `panel-players-scroll-hover` | 101 | 101 | 0 | 100.00% | exact |
| `panel-players-filter-marked` | 101 | 101 | 0 | 100.00% | exact |
| `panel-group-empty` | 37 | 37 | 0 | 100.00% | exact |
| `panel-group-full` | 117 | 117 | 0 | 100.00% | exact |
| `panel-group-scrolled-middle` | 149 | 149 | 0 | 100.00% | exact |
| `panel-group-hover` | 85 | 85 | 0 | 100.00% | exact |
| `panel-settings` | 62 | 62 | 0 | 100.00% | exact |
| `panel-settings-hover` | 62 | 62 | 0 | 100.00% | exact |
| `panel-help` | 47 | 47 | 0 | 100.00% | exact |
| `panel-help-empty` | 35 | 35 | 0 | 100.00% | exact |
| `panel-help-scrolled` | 56 | 56 | 0 | 100.00% | exact |
| `panel-help-scroll-hover` | 47 | 47 | 0 | 100.00% | exact |
| `panel-news-empty` | 35 | 35 | 0 | 100.00% | exact |
| `panel-news-full` | 47 | 47 | 0 | 100.00% | exact |
| `panel-news-scrolled-middle` | 44 | 44 | 0 | 100.00% | exact |
| `panel-news-scroll-hover` | 47 | 47 | 0 | 100.00% | exact |
| `window-quest-list` | 82 | 82 | 0 | 100.00% | exact |
| `window-quest-selected` | 84 | 84 | 0 | 100.00% | exact |
| `window-quest-empty` | 58 | 56 | 2 | 96.81% | reference-only stale row highlight (two gfx002#127 level 12 rows at y=79) left by the recorder (hovered_line=1) |
| `window-quest-history` | 82 | 82 | 0 | 100.00% | exact |
| `window-quest-long-scrolled` | 165 | 165 | 0 | 100.00% | exact |
| `window-quest-close-hover` | 66 | 64 | 2 | 96.82% | reference-only stale row highlight (two gfx002#127 level 12 rows at y=79) left by the recorder (hovered_line=1) |
| `window-learn-menu` | 65 | 65 | 0 | 100.00% | exact |
| `window-learn-skill-list` | 71 | 71 | 0 | 100.00% | exact |
| `window-learn-skill-list-scrolled` | 71 | 71 | 0 | 100.00% | exact |
| `window-learn-skill-info` | 66 | 66 | 0 | 100.00% | exact |
| `window-learn-reset` | 76 | 76 | 0 | 100.00% | exact |
| `window-stat` | 93 | 93 | 0 | 100.00% | exact |
| `window-stat-close-hover` | 93 | 93 | 0 | 100.00% | exact |
| `window-barber` | 61 | 61 | 0 | 100.00% | exact |
| `window-barber-close-hover` | 58 | 58 | 0 | 100.00% | exact |
| `window-chest` | 75 | 75 | 0 | 100.00% | exact |
| `window-chest-empty` | 49 | 49 | 0 | 100.00% | exact |
| `window-chest-close-hover` | 74 | 74 | 0 | 100.00% | exact |
| `window-memo` | 82 | 82 | 0 | 100.00% | exact |
| `window-memo-hover` | 103 | 103 | 0 | 100.00% | exact |
| `window-memo-long-scrolled` | 102 | 102 | 0 | 100.00% | exact |
| `window-memo-empty` | 54 | 54 | 0 | 100.00% | exact |
| `window-dialog-page-1` | 61 | 61 | 0 | 100.00% | exact |
| `window-dialog-page-2` | 67 | 67 | 0 | 100.00% | exact |
| `window-dialog-quest-list` | 61 | 61 | 0 | 100.00% | exact |
| `window-dialog-long-scrolled` | 73 | 73 | 0 | 100.00% | exact |
| `window-report` | 74 | 74 | 0 | 100.00% | exact |
| `window-report-long-scrolled` | 85 | 85 | 0 | 100.00% | exact |
| `window-report-empty` | 54 | 54 | 0 | 100.00% | exact |
| `window-report-close-hover` | 56 | 56 | 0 | 100.00% | exact |
| `window-guild-main` | 67 | 67 | 0 | 100.00% | exact |
| `window-guild-membership` | 64 | 64 | 0 | 100.00% | exact |
| `window-guild-manage` | 70 | 70 | 0 | 100.00% | exact |
| `window-guild-lookup` | 61 | 61 | 0 | 100.00% | exact |
| `window-guild-join-page` | 66 | 66 | 0 | 100.00% | exact |
| `window-guild-long-scrolled` | 79 | 79 | 0 | 100.00% | exact |
| `window-guild-back-hover` | 64 | 64 | 0 | 100.00% | exact |
| `window-inn-menu` | 61 | 61 | 0 | 100.00% | exact |
| `window-inn-citizen-menu` | 61 | 61 | 0 | 100.00% | exact |
| `window-inn-question` | 66 | 66 | 0 | 100.00% | exact |
| `window-inn-long-scrolled` | 79 | 79 | 0 | 100.00% | exact |
| `window-inn-back-hover` | 61 | 61 | 0 | 100.00% | exact |
| `window-law-menu` | 58 | 58 | 0 | 100.00% | exact |
| `window-law-marriage-menu` | 61 | 61 | 0 | 100.00% | exact |
| `window-law-text` | 64 | 64 | 0 | 100.00% | exact |
| `window-law-long-scrolled` | 79 | 79 | 0 | 100.00% | exact |
| `window-law-back-hover` | 61 | 61 | 0 | 100.00% | exact |
| `window-locker-full` | 80 | 80 | 0 | 100.00% | exact |
| `window-locker-empty` | 54 | 54 | 0 | 100.00% | exact |
| `window-locker-scrolled` | 79 | 79 | 0 | 100.00% | exact |
| `window-locker-hover` | 79 | 79 | 0 | 100.00% | exact |
| `window-locker-close-hover` | 79 | 79 | 0 | 100.00% | exact |
| `window-shop-menu` | 67 | 67 | 0 | 100.00% | exact |
| `window-shop-buy` | 81 | 81 | 0 | 100.00% | exact |
| `window-shop-sell` | 81 | 81 | 0 | 100.00% | exact |
| `window-shop-craft` | 60 | 60 | 0 | 100.00% | exact |
| `window-shop-buy-scrolled` | 80 | 80 | 0 | 100.00% | exact |
| `window-shop-back-hover` | 80 | 80 | 0 | 100.00% | exact |
| `window-jukebox-playing` | 60 | 60 | 0 | 100.00% | exact |
| `window-jukebox-ready` | 58 | 58 | 0 | 100.00% | exact |
| `window-jukebox-close-hover` | 58 | 58 | 0 | 100.00% | exact |
| `window-musician` | 49 | 49 | 0 | 100.00% | exact |
| `window-musician-hover` | 50 | 50 | 0 | 100.00% | exact |
| `window-bank` | 63 | 63 | 0 | 100.00% | exact |
| `window-bank-close-hover` | 62 | 62 | 0 | 100.00% | exact |
| `window-book` | 77 | 77 | 0 | 100.00% | exact |
| `window-book-long-scrolled` | 110 | 110 | 0 | 100.00% | exact |
| `window-book-close-hover` | 68 | 68 | 0 | 100.00% | exact |
| `window-paperdoll` | 64 | 64 | 0 | 100.00% | exact |
| `window-paperdoll-other` | 58 | 58 | 0 | 100.00% | exact |
| `window-paperdoll-hover` | 67 | 67 | 0 | 100.00% | exact |
| `window-paperdoll-close-hover` | 64 | 64 | 0 | 100.00% | exact |
| `window-trade` | 105 | 105 | 0 | 100.00% | exact |
| `window-trade-empty` | 64 | 64 | 0 | 100.00% | exact |
| `window-trade-scrolled` | 114 | 114 | 0 | 100.00% | exact |
| `window-trade-agree-hover` | 84 | 84 | 0 | 100.00% | exact |
| `window-trade-cancel-hover` | 84 | 84 | 0 | 100.00% | exact |
| `window-msgboard-list` | 72 | 72 | 0 | 100.00% | exact |
| `window-msgboard-read` | 58 | 58 | 0 | 100.00% | exact |
| `window-msgboard-compose` | 59 | 59 | 0 | 100.00% | exact |
| `window-msgboard-long-scrolled` | 102 | 102 | 0 | 100.00% | exact |
| `window-msgboard-empty` | 54 | 54 | 0 | 100.00% | exact |
| `window-msgboard-close-hover` | 70 | 70 | 0 | 100.00% | exact |
| `window-social-friends` | 68 | 68 | 0 | 100.00% | exact |
| `window-social-ignore` | 65 | 65 | 0 | 100.00% | exact |
| `window-social-long-scrolled` | 79 | 79 | 0 | 100.00% | exact |
| `window-social-empty` | 55 | 55 | 0 | 100.00% | exact |
| `window-social-buttons-hover` | 61 | 61 | 0 | 100.00% | exact |
| `box-message-small` | 55 | 47 | 8 | 80.68% | recorder message-box baseline fault: recording x=170 vs source default x=190 (box/text/button ops shifted 20 px left) |
| `box-message-small-cancel-hover` | 57 | 47 | 10 | 80.43% | recorder message-box baseline fault: recording x=170 vs source default x=190 (box/text/button ops shifted 20 px left) |
| `box-message-large` | 65 | 47 | 18 | 81.13% | recorder message-box baseline fault: recording x=170 vs source default x=190 (box/text/button ops shifted 20 px left) |
| `box-message-large-cancel-hover` | 61 | 47 | 14 | 74.07% | recorder message-box baseline fault: recording x=170 vs source default x=190 (box/text/button ops shifted 20 px left) |
| `box-input` | 54 | 54 | 0 | 100.00% | exact |
| `box-input-ok-hover` | 54 | 54 | 0 | 100.00% | exact |
| `box-input-form` | 71 | 47 | 24 | 72.20% | recorder form position fault: recording at x=150 with reset y (115 for 3 rows, 120 for 2, 69 for 5+); source default is 155,32 so body/text/button ops are shifted pairs |
| `box-input-form-long` | 85 | 47 | 38 | 69.53% | recorder form position fault: recording at x=150 with reset y (115 for 3 rows, 120 for 2, 69 for 5+); source default is 155,32 so body/text/button ops are shifted pairs |
| `box-amount` | 57 | 57 | 0 | 100.00% | exact |
| `box-amount-junk` | 57 | 57 | 0 | 100.00% | exact |
| `box-player-menu` | 50 | 50 | 0 | 100.00% | exact |
| `main-screen-tab-hover-third-right` | 72 | 72 | 0 | 100.00% | exact |
| `create-character-gender-arrow-hover` | 32 | 32 | 0 | 100.00% | exact |
| `create-character-hair-style-arrow-hover` | 32 | 32 | 0 | 100.00% | exact |
| `create-character-hair-color-arrow-hover` | 32 | 32 | 0 | 100.00% | exact |
| `create-character-skin-arrow-hover` | 32 | 32 | 0 | 100.00% | exact |
| `character-select-corner-hover` | 19 | 19 | 0 | 100.00% | exact |
| `character-select-slot-2-login-hover` | 23 | 23 | 0 | 100.00% | exact |
| `character-select-slot-3-login-hover` | 23 | 23 | 0 | 100.00% | exact |
| `character-select-slot-2-delete-hover` | 23 | 23 | 0 | 100.00% | exact |
| `character-select-slot-3-delete-hover` | 23 | 23 | 0 | 100.00% | exact |
| `change-password-cancel-hover` | 30 | 30 | 0 | 100.00% | exact |
| `menu-message-confirm-other-hover` | 14 | 14 | 0 | 100.00% | exact |
| `menu-message-progress-cancel-hover` | 15 | 15 | 0 | 100.00% | exact |
| `panel-spells-scroll-down-hover` | 68 | 68 | 0 | 100.00% | exact |
| `panel-skills-scroll-up-hover` | 52 | 52 | 0 | 100.00% | exact |
| `panel-skills-scroll-down-hover` | 52 | 52 | 0 | 100.00% | exact |
| `panel-players-scroll-up-hover` | 72 | 72 | 0 | 100.00% | exact |
| `panel-players-filter-friends` | 36 | 36 | 0 | 100.00% | exact |
| `panel-players-filter-guild` | 72 | 72 | 0 | 100.00% | exact |
| `panel-group-scroll-down-hover` | 147 | 147 | 0 | 100.00% | exact |
| `panel-settings-hover-sound` | 60 | 60 | 0 | 100.00% | exact |
| `panel-settings-hover-music` | 60 | 60 | 0 | 100.00% | exact |
| `panel-settings-hover-keyboard` | 60 | 60 | 0 | 100.00% | exact |
| `panel-settings-hover-language` | 60 | 60 | 0 | 100.00% | exact |
| `panel-settings-hover-private-messages` | 60 | 60 | 0 | 100.00% | exact |
| `panel-settings-hover-balloons` | 60 | 60 | 0 | 100.00% | exact |
| `panel-settings-hover-filter` | 60 | 60 | 0 | 100.00% | exact |
| `panel-settings-hover-log-chat` | 60 | 60 | 0 | 100.00% | exact |
| `panel-settings-hover-requests` | 60 | 60 | 0 | 100.00% | exact |
| `panel-help-scroll-down-hover` | 54 | 54 | 0 | 100.00% | exact |
| `panel-news-scroll-up-hover` | 42 | 42 | 0 | 100.00% | exact |
| `window-quest-history-button-hover` | 70 | 70 | 0 | 100.00% | exact |
| `window-quest-scroll-up-hover` | 160 | 160 | 0 | 100.00% | exact |
| `window-quest-scroll-down-hover` | 160 | 160 | 0 | 100.00% | exact |
| `window-learn-close-hover` | 66 | 66 | 0 | 100.00% | exact |
| `window-learn-menu-close-hover` | 61 | 61 | 0 | 100.00% | exact |
| `window-learn-back-hover` | 66 | 66 | 0 | 100.00% | exact |
| `window-learn-scroll-up-hover` | 66 | 66 | 0 | 100.00% | exact |
| `window-learn-scroll-down-hover` | 66 | 66 | 0 | 100.00% | exact |
| `window-memo-close-hover` | 57 | 57 | 0 | 100.00% | exact |
| `window-memo-scroll-up-hover` | 97 | 97 | 0 | 100.00% | exact |
| `window-memo-scroll-down-hover` | 97 | 97 | 0 | 100.00% | exact |
| `window-dialog-prev-hover` | 62 | 62 | 0 | 100.00% | exact |
| `window-dialog-next-hover` | 62 | 62 | 0 | 100.00% | exact |
| `window-dialog-scroll-up-hover` | 68 | 68 | 0 | 100.00% | exact |
| `window-dialog-scroll-down-hover` | 68 | 68 | 0 | 100.00% | exact |
| `window-report-scroll-up-hover` | 79 | 79 | 0 | 100.00% | exact |
| `window-report-scroll-down-hover` | 79 | 79 | 0 | 100.00% | exact |
| `window-guild-join` | 63 | 63 | 0 | 100.00% | exact |
| `window-guild-leave` | 61 | 61 | 0 | 100.00% | exact |
| `window-guild-create` | 63 | 63 | 0 | 100.00% | exact |
| `window-guild-info` | 72 | 72 | 0 | 100.00% | exact |
| `window-guild-description` | 57 | 57 | 0 | 100.00% | exact |
| `window-guild-remove-member` | 61 | 61 | 0 | 100.00% | exact |
| `window-guild-disband` | 61 | 61 | 0 | 100.00% | exact |
| `window-guild-bank` | 63 | 63 | 0 | 100.00% | exact |
| `window-guild-rank` | 59 | 59 | 0 | 100.00% | exact |
| `window-guild-member-list` | 67 | 67 | 0 | 100.00% | exact |
| `window-guild-main-close-hover` | 61 | 61 | 0 | 100.00% | exact |
| `window-guild-back-only-hover` | 59 | 59 | 0 | 100.00% | exact |
| `window-guild-close-only-hover` | 59 | 59 | 0 | 100.00% | exact |
| `window-guild-scroll-up-hover` | 75 | 75 | 0 | 100.00% | exact |
| `window-guild-scroll-down-hover` | 75 | 75 | 0 | 100.00% | exact |
| `window-inn-sign-up` | 63 | 63 | 0 | 100.00% | exact |
| `window-inn-unsubscribe` | 57 | 57 | 0 | 100.00% | exact |
| `window-inn-main-close-hover` | 55 | 55 | 0 | 100.00% | exact |
| `window-inn-back-only-hover` | 56 | 56 | 0 | 100.00% | exact |
| `window-inn-close-only-hover` | 56 | 56 | 0 | 100.00% | exact |
| `window-inn-scroll-up-hover` | 75 | 75 | 0 | 100.00% | exact |
| `window-inn-scroll-down-hover` | 75 | 75 | 0 | 100.00% | exact |
| `window-law-services` | 57 | 57 | 0 | 100.00% | exact |
| `window-law-marriage` | 59 | 59 | 0 | 100.00% | exact |
| `window-law-divorce` | 59 | 59 | 0 | 100.00% | exact |
| `window-law-main-close-hover` | 52 | 52 | 0 | 100.00% | exact |
| `window-law-back-only-hover` | 56 | 56 | 0 | 100.00% | exact |
| `window-law-close-only-hover` | 56 | 56 | 0 | 100.00% | exact |
| `window-law-scroll-up-hover` | 75 | 75 | 0 | 100.00% | exact |
| `window-law-scroll-down-hover` | 75 | 75 | 0 | 100.00% | exact |
| `window-locker-scroll-down-hover` | 74 | 74 | 0 | 100.00% | exact |
| `window-shop-menu-close-hover` | 61 | 61 | 0 | 100.00% | exact |
| `window-shop-close-only-hover` | 75 | 75 | 0 | 100.00% | exact |
| `window-shop-back-only-hover` | 75 | 75 | 0 | 100.00% | exact |
| `window-shop-scroll-up-hover` | 75 | 75 | 0 | 100.00% | exact |
| `window-shop-scroll-down-hover` | 75 | 75 | 0 | 100.00% | exact |
| `window-musician-close-hover` | 44 | 44 | 0 | 100.00% | exact |
| `window-book-scroll-up-hover` | 105 | 105 | 0 | 100.00% | exact |
| `window-book-scroll-down-hover` | 105 | 105 | 0 | 100.00% | exact |
| `window-trade-partner-scroll-up-hover` | 109 | 109 | 0 | 100.00% | exact |
| `window-trade-partner-scroll-down-hover` | 109 | 109 | 0 | 100.00% | exact |
| `window-trade-own-scroll-up-hover` | 109 | 109 | 0 | 100.00% | exact |
| `window-trade-own-scroll-down-hover` | 109 | 109 | 0 | 100.00% | exact |
| `window-msgboard-action-new-hover` | 65 | 65 | 0 | 100.00% | exact |
| `window-msgboard-close-only-hover` | 65 | 65 | 0 | 100.00% | exact |
| `window-msgboard-compose-submit-hover` | 54 | 54 | 0 | 100.00% | exact |
| `window-msgboard-read-delete-hover` | 54 | 54 | 0 | 100.00% | exact |
| `window-msgboard-scroll-up-hover` | 97 | 97 | 0 | 100.00% | exact |
| `window-msgboard-scroll-down-hover` | 97 | 97 | 0 | 100.00% | exact |
| `window-social-add-hover` | 58 | 58 | 0 | 100.00% | exact |
| `window-social-close-hover` | 58 | 58 | 0 | 100.00% | exact |
| `window-social-scroll-down-hover` | 74 | 74 | 0 | 100.00% | exact |
| `box-message-small-ok-hover` | 50 | 42 | 8 | 81.53% | recorder message-box baseline fault: recording x=170 vs source default x=190 (box/text/button ops shifted 20 px left) |
| `box-message-small-ok-cancel-cancel-hover` | 52 | 42 | 10 | 81.34% | recorder message-box baseline fault: recording x=170 vs source default x=190 (box/text/button ops shifted 20 px left) |
| `box-message-large-ok-hover` | 60 | 42 | 18 | 81.98% | recorder message-box baseline fault: recording x=170 vs source default x=190 (box/text/button ops shifted 20 px left) |
| `box-message-large-ok-cancel-ok-hover` | 56 | 42 | 14 | 75.17% | recorder message-box baseline fault: recording x=170 vs source default x=190 (box/text/button ops shifted 20 px left) |
| `box-message-large-ok-cancel-cancel-hover` | 56 | 42 | 14 | 75.18% | recorder message-box baseline fault: recording x=170 vs source default x=190 (box/text/button ops shifted 20 px left) |
| `box-input-add-friend` | 51 | 51 | 0 | 100.00% | exact |
| `box-input-add-ignore` | 51 | 51 | 0 | 100.00% | exact |
| `box-input-guild-info` | 49 | 49 | 0 | 100.00% | exact |
| `box-input-guild-description` | 49 | 49 | 0 | 100.00% | exact |
| `box-input-remove-guild-member` | 51 | 51 | 0 | 100.00% | exact |
| `box-input-guild-member-list` | 51 | 51 | 0 | 100.00% | exact |
| `box-input-wedding-partner` | 49 | 49 | 0 | 100.00% | exact |
| `box-input-law-option-1` | 49 | 49 | 0 | 100.00% | exact |
| `box-input-law-option-2` | 51 | 51 | 0 | 100.00% | exact |
| `box-input-find-skill` | 49 | 49 | 0 | 100.00% | exact |
| `box-input-help-question` | 51 | 51 | 0 | 100.00% | exact |
| `box-input-inn-answer` | 49 | 49 | 0 | 100.00% | exact |
| `box-input-choose-title` | 51 | 51 | 0 | 100.00% | exact |
| `box-input-cancel-hover` | 51 | 51 | 0 | 100.00% | exact |
| `box-input-form-guild-create` | 66 | 42 | 24 | 73.35% | recorder form position fault: recording at x=150 with reset y (115 for 3 rows, 120 for 2, 69 for 5+); source default is 155,32 so body/text/button ops are shifted pairs |
| `box-input-form-guild-join` | 62 | 42 | 20 | 75.93% | recorder form position fault: recording at x=150 with reset y (115 for 3 rows, 120 for 2, 69 for 5+); source default is 155,32 so body/text/button ops are shifted pairs |
| `box-input-form-guild-rank-names` | 80 | 42 | 38 | 70.10% | recorder form position fault: recording at x=150 with reset y (115 for 3 rows, 120 for 2, 69 for 5+); source default is 155,32 so body/text/button ops are shifted pairs |
| `box-input-form-guild-member-rank` | 62 | 42 | 20 | 74.90% | recorder form position fault: recording at x=150 with reset y (115 for 3 rows, 120 for 2, 69 for 5+); source default is 155,32 so body/text/button ops are shifted pairs |
| `box-input-form-report-player` | 62 | 42 | 20 | 75.59% | recorder form position fault: recording at x=150 with reset y (115 for 3 rows, 120 for 2, 69 for 5+); source default is 155,32 so body/text/button ops are shifted pairs |
| `box-input-form-ok-hover` | 66 | 42 | 24 | 73.35% | recorder form position fault: recording at x=150 with reset y (115 for 3 rows, 120 for 2, 69 for 5+); source default is 155,32 so body/text/button ops are shifted pairs |
| `box-input-form-cancel-hover` | 62 | 42 | 20 | 75.93% | recorder form position fault: recording at x=150 with reset y (115 for 3 rows, 120 for 2, 69 for 5+); source default is 155,32 so body/text/button ops are shifted pairs |
| `box-input-form-scroll-up-hover` | 80 | 42 | 38 | 70.80% | recorder form position fault: recording at x=150 with reset y (115 for 3 rows, 120 for 2, 69 for 5+); source default is 155,32 so body/text/button ops are shifted pairs |
| `box-input-form-scroll-down-hover` | 80 | 42 | 38 | 70.80% | recorder form position fault: recording at x=150 with reset y (115 for 3 rows, 120 for 2, 69 for 5+); source default is 155,32 so body/text/button ops are shifted pairs |
| `box-amount-cancel-hover` | 52 | 52 | 0 | 100.00% | exact |
| `box-amount-slider-hover` | 52 | 52 | 0 | 100.00% | exact |
| `box-player-menu-option-0` | 45 | 45 | 0 | 100.00% | exact |
| `box-player-menu-option-1` | 45 | 45 | 0 | 100.00% | exact |
| `box-player-menu-option-2` | 45 | 45 | 0 | 100.00% | exact |
| `box-player-menu-option-3` | 45 | 45 | 0 | 100.00% | exact |
| `box-player-menu-option-4` | 45 | 45 | 0 | 100.00% | exact |
| `box-player-menu-option-5` | 45 | 45 | 0 | 100.00% | exact |
| `box-player-menu-option-6` | 45 | 45 | 0 | 100.00% | exact |
| `box-player-menu-option-7` | 45 | 45 | 0 | 100.00% | exact |
| `drag-item` | 39 | 39 | 0 | 100.00% | exact |
| `drag-item-wide` | 37 | 37 | 0 | 100.00% | exact |
| `drag-spell` | 53 | 53 | 0 | 100.00% | exact |
| `drag-skill` | 37 | 37 | 0 | 100.00% | exact |
| `status-inventory` | 73 | 73 | 0 | 100.00% | exact |
| `status-minimap` | 73 | 73 | 0 | 100.00% | exact |
| `status-spells` | 73 | 73 | 0 | 100.00% | exact |
| `status-skills` | 73 | 73 | 0 | 100.00% | exact |
| `status-chat` | 73 | 73 | 0 | 100.00% | exact |
| `status-status` | 73 | 73 | 0 | 100.00% | exact |
| `status-playerlist` | 73 | 73 | 0 | 100.00% | exact |
| `status-group` | 73 | 73 | 0 | 100.00% | exact |
| `status-hotkeys` | 73 | 73 | 0 | 100.00% | exact |
| `status-settings` | 73 | 73 | 0 | 100.00% | exact |
| `status-help` | 73 | 73 | 0 | 100.00% | exact |
| `status-friends` | 73 | 73 | 0 | 100.00% | exact |
| `status-ignore` | 73 | 73 | 0 | 100.00% | exact |
| `status-corner` | 73 | 73 | 0 | 100.00% | exact |
| `status-paperdoll` | 40 | 40 | 0 | 100.00% | exact |
| `status-inventory-drop-button` | 40 | 40 | 0 | 100.00% | exact |
| `status-inventory-junk-button` | 40 | 40 | 0 | 100.00% | exact |
| `status-item` | 46 | 46 | 0 | 100.00% | exact |
| `status-spell` | 72 | 72 | 0 | 100.00% | exact |
| `status-skill` | 41 | 41 | 0 | 100.00% | exact |
| `status-shop-item` | 107 | 107 | 0 | 100.00% | exact |
| `status-learn-skill` | 97 | 97 | 0 | 100.00% | exact |
| `status-paperdoll-head` | 90 | 90 | 0 | 100.00% | exact |
| `status-paperdoll-necklace` | 90 | 90 | 0 | 100.00% | exact |
| `status-paperdoll-weapon` | 90 | 90 | 0 | 100.00% | exact |
| `status-paperdoll-armor` | 90 | 90 | 0 | 100.00% | exact |
| `status-paperdoll-shield` | 90 | 90 | 0 | 100.00% | exact |
| `status-paperdoll-gloves` | 90 | 90 | 0 | 100.00% | exact |
| `status-paperdoll-belt` | 90 | 90 | 0 | 100.00% | exact |
| `status-paperdoll-ring1` | 90 | 90 | 0 | 100.00% | exact |
| `status-paperdoll-ring2` | 90 | 90 | 0 | 100.00% | exact |
| `status-paperdoll-boots` | 90 | 90 | 0 | 100.00% | exact |
| `status-paperdoll-armlet1` | 90 | 90 | 0 | 100.00% | exact |
| `status-paperdoll-armlet2` | 90 | 90 | 0 | 100.00% | exact |
| `status-paperdoll-bracer1` | 90 | 90 | 0 | 100.00% | exact |
| `status-paperdoll-bracer2` | 90 | 90 | 0 | 100.00% | exact |
| `status-paperdoll-accessory` | 90 | 90 | 0 | 100.00% | exact |

## Residual categories, recorder faults and format gap

- **VCL edit RoundRect shape format gap (11 captures, 80 model-only operations).** `create-account` (5 captures, 12 ops each: account name, password and confirm-password edit backgrounds), `login` (4 captures, 4 ops each: account-name and password), and `account-name-grid` (2 captures, 2 ops each: account name). The 0.0.28 client draws edit boxes with VCL `RoundRect` shape records; the format has no `shape` element kind, so the model uses the recorded `gfx002#173` edit background sprites. The reference `shape` records are classified as dynamic (roundrect shapes are not comparable operations), so the model blits are listed as model-only and the pixel shares differ where the sprite background does not match the drawn RoundRect (`create-account` 98.84%, `login` 99.63%, `account-name-grid` 99.80%). This is a format/model gap, not hidden by a mask.

- **Input-form recorder position fault (11 captures, 152 reference-only + 152 model-only operations).** The recorder driver resets the form to `form_x=150` and records `form_y=115` for three rows, `120` for two rows, `69` for five or more rows (e.g. `box-input-form-guild-create` at 150,115), whereas the 0.0.28 source default and preset layout are `[155,32]` with the per-row layout rects. Every body/footer/scrollbar/text/button call is the same operation shifted left 5 px and down by the driver reset y, so both sides report the moved operations; pixel shares are 0.6953-0.7593. The preset keeps the source positions.

- **Message-box recorder baseline fault (9 captures, 57 reference-only + 57 model-only operations).** `message-box` (4 captures, 18 ops total) and `large-message-box` (5 captures, 39 ops total) are recorded at `x=170` instead of the source default `x=190` (the driver reset `large_box_x`/`message_x` to 170). Box, text and button calls are shifted 20 px left; pixel shares are 0.7407-0.8198. The preset keeps the source default x=190.

- **Quest stale row-highlight recorder fault (2 captures, 4 reference-only operations).** `window-quest-empty` and `window-quest-close-hover` each record two `alpha gfx002#127 dst=(93,79,215,16)` / `(308,79,215,16)` level-12 row highlights at y=79, left over because the recorder did not reset `quests.hovered_line=1`. The preset has no hovered row, so the model draws none; the remaining pixel difference is the two 215x16 highlight rectangles (pixel share 96.81%/96.82%).

- **Format-gap and recorder-fault status.** All other 372 of 405 captures are exact in operations and pixels (100.00%); the 33 non-exact captures are the 11 edit-shape captures, 11 input-form captures, 9 message-box captures, and 2 quest captures above. No recording is bent into the 0.0.28 preset.

