# GUI comparison against the 0.3.29K reference recordings

Generated from `gui-compare /home/sorokya/Projects/EO/eostudio/target/gui-reference --gfx /home/sorokya/Projects/EO/eostudio/target/testdata/client-0.3.29k/gfx` on 29 December 2026. The recordings are game artwork and are never committed; the command writes side-by-side images and `report.txt`/`report.json` into `target/gui-compare/`.

## How to read the numbers

- **Items** = the model drawing operations plus reference-only/model-only operations in the capture. **Same** = matched operations plus content-text matches. **Different** = reference-only plus model-only operations. Items = Same + Different.

- A **blit** comparison includes file/library, resource number, source rectangle, destination rectangle, transparency/key, and blend level. A composed surface (menu background, hair sheet, figures, previews, document picture, captcha) is resolved to the actual source bitmap before comparing, so the same rectangle from the wrong graphic is a difference. `gui-check` and the compare source matcher share the same EGF reader.

- **Content** texts (item names, prices, song names, player names, hover-status sentences and other words computed from a value) are compared by place, face, size, colour, underline and alignment, not by the words. Fixed UI strings include the words. The `content` column counts the matching content texts; they are a subset of Same, not Different.

- **Dynamic records** are reference calls that are not compared as operations: map-view (`map_scene`) records, records outside the model screen bounds, the full-screen black clear and zero-size progress fills, repeated identical calls from dirty-flag redraws, and runtime surfaces without an EGF resource. Text drawn on such a runtime surface is also part of that surface. The report lists `dynamic model/reference` counts per capture. Dynamic records are *not* a blanket mask: their painted pixels remain in the pixel share unless they fall under the map or content-text masks below.

- **Pixel share** compares the model painting with the recorded PNG after excluding only: (1) the map view - all `map_scene` reference rectangles, except rectangles cleared by opaque model windows/fills (non-fullscreen, alpha 255), because those windows hide the map and their pixels must match; and (2) content-text rectangles (words computed from values whose style and place match). Fixed UI text pixels are compared. No dynamic tooltip or other UI rectangle is masked. `Compared`/`Equal` in the tables are the counts after those masks.

- The comparison runs source matching and pixel painting from the same evaluated screen state; recordings are authoritative for client behaviour. Recorder state faults were corrected and the affected files recaptured (see `reference.md`); no recorder fault remains. The only operation or pixel difference is 26 Arial stand-in glyph pixels on `main-screen-loading-map` (the metric-only Liberation Sans strike matches text width and baseline but not the Windows glyph raster).

## Totals by screen

| Screen | Captures | Matched | Content | Reference-only | Model-only | Equal pixels | Compared pixels | Pixel share | Residual reason |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---|
| `account-name-grid` | 2 | 19 | 1 | 0 | 0 | 608280 | 608280 | 100.00% | exact |
| `amount-box` | 4 | 180 | 26 | 0 | 0 | 527484 | 527484 | 100.00% | exact |
| `bank` | 2 | 103 | 16 | 0 | 0 | 293940 | 293940 | 100.00% | exact |
| `barber` | 4 | 183 | 23 | 0 | 0 | 677314 | 677314 | 100.00% | exact |
| `book` | 5 | 347 | 103 | 0 | 0 | 831900 | 831900 | 100.00% | exact |
| `captcha` | 2 | 90 | 12 | 0 | 0 | 253564 | 253564 | 100.00% | exact |
| `change-password` | 3 | 90 | 24 | 0 | 0 | 853737 | 853737 | 100.00% | exact |
| `character-select` | 13 | 197 | 56 | 0 | 0 | 3917355 | 3917355 | 100.00% | exact |
| `chest` | 3 | 154 | 35 | 0 | 0 | 442478 | 442478 | 100.00% | exact |
| `crafter` | 7 | 433 | 67 | 0 | 0 | 1040860 | 1040860 | 100.00% | exact |
| `create-account` | 5 | 169 | 44 | 0 | 0 | 1319845 | 1319845 | 100.00% | exact |
| `create-character` | 6 | 270 | 30 | 0 | 0 | 1795650 | 1795650 | 100.00% | exact |
| `credits` | 1 | 24 | 19 | 0 | 0 | 291744 | 291744 | 100.00% | exact |
| `dialog` | 8 | 411 | 87 | 0 | 0 | 1002240 | 1002240 | 100.00% | exact |
| `drag` | 4 | 126 | 6 | 0 | 0 | 444344 | 444344 | 100.00% | exact |
| `guild` | 22 | 1167 | 240 | 0 | 0 | 3405982 | 3405982 | 100.00% | exact |
| `hotkeys` | 4 | 238 | 22 | 0 | 0 | 655724 | 655724 | 100.00% | exact |
| `inn` | 12 | 618 | 119 | 0 | 0 | 1884802 | 1884802 | 100.00% | exact |
| `input-box` | 16 | 658 | 108 | 0 | 0 | 1979476 | 1979476 | 100.00% | exact |
| `input-form` | 11 | 545 | 142 | 0 | 0 | 1471646 | 1471646 | 100.00% | exact |
| `intro` | 1 | 1 | 0 | 0 | 0 | 307200 | 307200 | 100.00% | exact |
| `inventory-tooltip` | 23 | 780 | 84 | 0 | 0 | 2242055 | 2242055 | 100.00% | exact |
| `jukebox` | 3 | 145 | 22 | 0 | 0 | 413450 | 413450 | 100.00% | exact |
| `large-message-box` | 5 | 222 | 48 | 0 | 0 | 629250 | 629250 | 100.00% | exact |
| `law` | 13 | 662 | 125 | 0 | 0 | 2054978 | 2054978 | 100.00% | exact |
| `learn` | 10 | 534 | 104 | 0 | 0 | 1577490 | 1577490 | 100.00% | exact |
| `locker` | 6 | 424 | 107 | 0 | 0 | 998034 | 998034 | 100.00% | exact |
| `login` | 5 | 68 | 8 | 0 | 0 | 1509400 | 1509400 | 100.00% | exact |
| `main` | 68 | 4127 | 865 | 0 | 0 | 6757261 | 6757287 | 99.9996% | 26 Arial stand-in glyph pixels on `main-screen-loading-map` (font metric-only strike; same words and width) |
| `main-menu` | 5 | 30 | 5 | 0 | 0 | 1495400 | 1495400 | 100.00% | exact |
| `memo` | 9 | 522 | 177 | 0 | 0 | 1294680 | 1294680 | 100.00% | exact |
| `menu-loading` | 8 | 160 | 56 | 0 | 0 | 2300040 | 2300040 | 100.00% | exact |
| `menu-message-box` | 11 | 123 | 36 | 0 | 0 | 3199480 | 3199480 | 100.00% | exact |
| `menu-text-window` | 7 | 111 | 41 | 0 | 0 | 1941240 | 1941240 | 100.00% | exact |
| `message-board` | 12 | 641 | 170 | 0 | 0 | 2156852 | 2156852 | 100.00% | exact |
| `message-box` | 4 | 166 | 26 | 0 | 0 | 478124 | 478124 | 100.00% | exact |
| `musician` | 3 | 120 | 14 | 0 | 0 | 374548 | 374548 | 100.00% | exact |
| `panel-chat` | 10 | 534 | 72 | 0 | 0 | 832660 | 832660 | 100.00% | exact |
| `panel-group` | 5 | 466 | 54 | 0 | 0 | 501844 | 501844 | 100.00% | exact |
| `panel-help` | 5 | 195 | 29 | 0 | 0 | 422570 | 422570 | 100.00% | exact |
| `panel-inventory` | 5 | 162 | 13 | 0 | 0 | 534734 | 534734 | 100.00% | exact |
| `panel-news` | 5 | 181 | 19 | 0 | 0 | 478470 | 478470 | 100.00% | exact |
| `panel-playerlist` | 8 | 438 | 160 | 0 | 0 | 692960 | 692960 | 100.00% | exact |
| `panel-settings` | 12 | 568 | 132 | 0 | 0 | 1211352 | 1211352 | 100.00% | exact |
| `panel-skills` | 7 | 327 | 16 | 0 | 0 | 774703 | 774703 | 100.00% | exact |
| `panel-spells` | 6 | 284 | 17 | 0 | 0 | 649135 | 649135 | 100.00% | exact |
| `panel-status` | 2 | 106 | 46 | 0 | 0 | 179012 | 179012 | 100.00% | exact |
| `paperdoll` | 4 | 197 | 48 | 0 | 0 | 785020 | 785020 | 100.00% | exact |
| `password-grid` | 3 | 34 | 6 | 0 | 0 | 909000 | 909000 | 100.00% | exact |
| `password-reset` | 6 | 105 | 14 | 0 | 0 | 1782140 | 1782140 | 100.00% | exact |
| `player-menu` | 9 | 346 | 37 | 0 | 0 | 845594 | 845594 | 100.00% | exact |
| `quest` | 9 | 695 | 191 | 0 | 0 | 1762334 | 1762334 | 100.00% | exact |
| `report` | 6 | 319 | 90 | 0 | 0 | 854832 | 854832 | 100.00% | exact |
| `shop` | 11 | 628 | 149 | 0 | 0 | 1674316 | 1674316 | 100.00% | exact |
| `signup-code` | 5 | 66 | 14 | 0 | 0 | 1499440 | 1499440 | 100.00% | exact |
| `social` | 8 | 403 | 91 | 0 | 0 | 1213858 | 1213858 | 100.00% | exact |
| `spell-tooltip` | 3 | 111 | 15 | 0 | 0 | 288252 | 288252 | 100.00% | exact |
| `stat` | 2 | 138 | 42 | 0 | 0 | 275172 | 275172 | 100.00% | exact |
| `trade` | 9 | 651 | 209 | 0 | 0 | 1891054 | 1891054 | 100.00% | exact |
| `visual-doc` | 2 | 82 | 10 | 0 | 0 | 412872 | 412872 | 100.00% | exact |
| **Total** | **469** | **21894** | **4542** | **0** | **0** | **73899171** | **73899197** | **99.999965%** | **0 reference-only + 0 model-only operations; 26 Arial stand-in glyph pixels** |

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
| `main-screen-status-line` | 72 | 72 | 0 | 100.00% | exact |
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
| `main-screen-loading-map` | 14 | 14 | 0 | 99.9914% | 26 Arial stand-in glyph pixels (metric-only Arial strike; same words and width) |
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
| `window-quest-empty` | 53 | 53 | 0 | 100.00% | exact |
| `window-quest-history` | 77 | 77 | 0 | 100.00% | exact |
| `window-quest-long-scrolled` | 160 | 160 | 0 | 100.00% | exact |
| `window-quest-close-hover` | 61 | 61 | 0 | 100.00% | exact |
| `window-learn-menu` | 62 | 62 | 0 | 100.00% | exact |
| `window-learn-skill-list` | 68 | 68 | 0 | 100.00% | exact |
| `window-learn-skill-list-scrolled` | 67 | 67 | 0 | 100.00% | exact |
| `window-learn-skill-info` | 63 | 63 | 0 | 100.00% | exact |
| `window-learn-reset` | 73 | 73 | 0 | 100.00% | exact |
| `window-stat` | 90 | 90 | 0 | 100.00% | exact |
| `window-stat-close-hover` | 90 | 90 | 0 | 100.00% | exact |
| `window-barber` | 53 | 53 | 0 | 100.00% | exact |
| `window-barber-accept-hover` | 52 | 52 | 0 | 100.00% | exact |
| `window-barber-prev-next-hover` | 54 | 54 | 0 | 100.00% | exact |
| `window-chest` | 72 | 72 | 0 | 100.00% | exact |
| `window-chest-empty` | 46 | 46 | 0 | 100.00% | exact |
| `window-chest-close-hover` | 71 | 71 | 0 | 100.00% | exact |
| `window-memo` | 79 | 79 | 0 | 100.00% | exact |
| `window-memo-hover` | 100 | 100 | 0 | 100.00% | exact |
| `window-memo-long-scrolled` | 99 | 99 | 0 | 100.00% | exact |
| `window-memo-item` | 60 | 60 | 0 | 100.00% | exact |
| `window-memo-npc` | 68 | 68 | 0 | 100.00% | exact |
| `window-memo-empty` | 51 | 51 | 0 | 100.00% | exact |
| `window-dialog-page-1` | 58 | 58 | 0 | 100.00% | exact |
| `window-dialog-page-2` | 64 | 64 | 0 | 100.00% | exact |
| `window-dialog-quest-list` | 58 | 58 | 0 | 100.00% | exact |
| `window-dialog-long-scrolled` | 70 | 70 | 0 | 100.00% | exact |
| `window-report` | 71 | 71 | 0 | 100.00% | exact |
| `window-report-long-scrolled` | 82 | 82 | 0 | 100.00% | exact |
| `window-report-empty` | 51 | 51 | 0 | 100.00% | exact |
| `window-report-close-hover` | 53 | 53 | 0 | 100.00% | exact |
| `window-guild-main` | 64 | 64 | 0 | 100.00% | exact |
| `window-guild-membership` | 61 | 61 | 0 | 100.00% | exact |
| `window-guild-manage` | 67 | 67 | 0 | 100.00% | exact |
| `window-guild-lookup` | 58 | 58 | 0 | 100.00% | exact |
| `window-guild-join-page` | 63 | 63 | 0 | 100.00% | exact |
| `window-guild-long-scrolled` | 76 | 76 | 0 | 100.00% | exact |
| `window-guild-back-hover` | 61 | 61 | 0 | 100.00% | exact |
| `window-inn-menu` | 58 | 58 | 0 | 100.00% | exact |
| `window-inn-citizen-menu` | 58 | 58 | 0 | 100.00% | exact |
| `window-inn-question` | 63 | 63 | 0 | 100.00% | exact |
| `window-inn-long-scrolled` | 76 | 76 | 0 | 100.00% | exact |
| `window-inn-back-hover` | 58 | 58 | 0 | 100.00% | exact |
| `window-law-menu` | 55 | 55 | 0 | 100.00% | exact |
| `window-law-marriage-menu` | 58 | 58 | 0 | 100.00% | exact |
| `window-law-text` | 61 | 61 | 0 | 100.00% | exact |
| `window-law-long-scrolled` | 76 | 76 | 0 | 100.00% | exact |
| `window-law-back-hover` | 58 | 58 | 0 | 100.00% | exact |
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
| `window-crafter-hover` | 80 | 80 | 0 | 100.00% | exact |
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
| `window-paperdoll-hover` | 68 | 68 | 0 | 100.00% | exact |
| `window-paperdoll-close-hover` | 61 | 61 | 0 | 100.00% | exact |
| `window-captcha` | 51 | 51 | 0 | 100.00% | exact |
| `window-captcha-ok-hover` | 51 | 51 | 0 | 100.00% | exact |
| `window-visualdoc` | 46 | 46 | 0 | 100.00% | exact |
| `window-visualdoc-close-hover` | 46 | 46 | 0 | 100.00% | exact |
| `window-hotkeys-empty` | 62 | 62 | 0 | 100.00% | exact |
| `window-hotkeys` | 64 | 64 | 0 | 100.00% | exact |
| `window-hotkeys-hover` | 70 | 70 | 0 | 100.00% | exact |
| `window-hotkeys-close-hover` | 64 | 64 | 0 | 100.00% | exact |
| `window-trade` | 102 | 102 | 0 | 100.00% | exact |
| `window-trade-empty` | 61 | 61 | 0 | 100.00% | exact |
| `window-trade-scrolled` | 111 | 111 | 0 | 100.00% | exact |
| `window-trade-agree-hover` | 81 | 81 | 0 | 100.00% | exact |
| `window-trade-cancel-hover` | 81 | 81 | 0 | 100.00% | exact |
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
| `window-quest-history-button-hover` | 65 | 65 | 0 | 100.00% | exact |
| `window-quest-scroll-up-hover` | 155 | 155 | 0 | 100.00% | exact |
| `window-quest-scroll-down-hover` | 155 | 155 | 0 | 100.00% | exact |
| `window-learn-close-hover` | 62 | 62 | 0 | 100.00% | exact |
| `window-learn-menu-close-hover` | 57 | 57 | 0 | 100.00% | exact |
| `window-learn-back-hover` | 62 | 62 | 0 | 100.00% | exact |
| `window-learn-scroll-up-hover` | 62 | 62 | 0 | 100.00% | exact |
| `window-learn-scroll-down-hover` | 62 | 62 | 0 | 100.00% | exact |
| `window-barber-close-hover` | 47 | 47 | 0 | 100.00% | exact |
| `window-memo-close-hover` | 54 | 54 | 0 | 100.00% | exact |
| `window-memo-scroll-up-hover` | 94 | 94 | 0 | 100.00% | exact |
| `window-memo-scroll-down-hover` | 94 | 94 | 0 | 100.00% | exact |
| `window-dialog-prev-hover` | 59 | 59 | 0 | 100.00% | exact |
| `window-dialog-next-hover` | 59 | 59 | 0 | 100.00% | exact |
| `window-dialog-scroll-up-hover` | 65 | 65 | 0 | 100.00% | exact |
| `window-dialog-scroll-down-hover` | 65 | 65 | 0 | 100.00% | exact |
| `window-report-scroll-up-hover` | 76 | 76 | 0 | 100.00% | exact |
| `window-report-scroll-down-hover` | 76 | 76 | 0 | 100.00% | exact |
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
| `window-guild-main-close-hover` | 58 | 58 | 0 | 100.00% | exact |
| `window-guild-back-only-hover` | 56 | 56 | 0 | 100.00% | exact |
| `window-guild-close-only-hover` | 56 | 56 | 0 | 100.00% | exact |
| `window-guild-scroll-up-hover` | 72 | 72 | 0 | 100.00% | exact |
| `window-guild-scroll-down-hover` | 72 | 72 | 0 | 100.00% | exact |
| `window-inn-sign-up` | 64 | 64 | 0 | 100.00% | exact |
| `window-inn-unsubscribe` | 58 | 58 | 0 | 100.00% | exact |
| `window-inn-main-close-hover` | 52 | 52 | 0 | 100.00% | exact |
| `window-inn-back-only-hover` | 53 | 53 | 0 | 100.00% | exact |
| `window-inn-close-only-hover` | 53 | 53 | 0 | 100.00% | exact |
| `window-inn-scroll-up-hover` | 72 | 72 | 0 | 100.00% | exact |
| `window-inn-scroll-down-hover` | 72 | 72 | 0 | 100.00% | exact |
| `window-law-services` | 54 | 54 | 0 | 100.00% | exact |
| `window-law-marriage` | 64 | 64 | 0 | 100.00% | exact |
| `window-law-divorce` | 62 | 62 | 0 | 100.00% | exact |
| `window-law-main-close-hover` | 49 | 49 | 0 | 100.00% | exact |
| `window-law-back-only-hover` | 53 | 53 | 0 | 100.00% | exact |
| `window-law-close-only-hover` | 53 | 53 | 0 | 100.00% | exact |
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
| `window-trade-partner-scroll-up-hover` | 106 | 106 | 0 | 100.00% | exact |
| `window-trade-partner-scroll-down-hover` | 106 | 106 | 0 | 100.00% | exact |
| `window-trade-own-scroll-up-hover` | 106 | 106 | 0 | 100.00% | exact |
| `window-trade-own-scroll-down-hover` | 106 | 106 | 0 | 100.00% | exact |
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
| `tip-item-flip-edge` | 38 | 38 | 0 | 100.00% | exact |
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
| `status-locker-item` | 137 | 137 | 0 | 100.00% | exact |
| `status-learn-skill` | 94 | 94 | 0 | 100.00% | exact |
| `status-settings-help` | 61 | 61 | 0 | 100.00% | exact |
| `status-paperdoll-head` | 92 | 92 | 0 | 100.00% | exact |
| `status-paperdoll-necklace` | 96 | 96 | 0 | 100.00% | exact |
| `status-paperdoll-weapon` | 96 | 96 | 0 | 100.00% | exact |
| `status-paperdoll-armor` | 94 | 94 | 0 | 100.00% | exact |
| `status-paperdoll-shield` | 92 | 92 | 0 | 100.00% | exact |
| `status-paperdoll-gloves` | 94 | 94 | 0 | 100.00% | exact |
| `status-paperdoll-belt` | 100 | 100 | 0 | 100.00% | exact |
| `status-paperdoll-ring1` | 94 | 94 | 0 | 100.00% | exact |
| `status-paperdoll-ring2` | 94 | 94 | 0 | 100.00% | exact |
| `status-paperdoll-boots` | 92 | 92 | 0 | 100.00% | exact |
| `status-paperdoll-armlet1` | 96 | 96 | 0 | 100.00% | exact |
| `status-paperdoll-armlet2` | 96 | 96 | 0 | 100.00% | exact |
| `status-paperdoll-bracer1` | 94 | 94 | 0 | 100.00% | exact |
| `status-paperdoll-bracer2` | 94 | 94 | 0 | 100.00% | exact |
| `status-paperdoll-accessory` | 92 | 92 | 0 | 100.00% | exact |

## Residual categories and outcomes

- **Operations:** 0 reference-only and 0 model-only operations across all 469 captures. Tooltip operations (including the shared frame over locker, paperdoll, crafter, hotkeys and trade), the inventory tooltip button order (`in_front`), fixed text properties and every window/panel/box operation match.

- **Pixels:** 468 captures match 100.00%. `main-screen-loading-map` matches 303574 of 303600 compared pixels; the remaining 26 pixels are fixed Arial text drawn by the metric-only Liberation Sans stand-in, not missing screen data (`r9-fonts` faces).

- **Fixed gaps recorded in earlier rounds:** the shared tooltip now has a `tooltip` screen and matches all its captures; `panel-inventory`'s drop/junk buttons draw in front of the tooltip; text widths come from the caller's real strikes (no duplicate table); edit looks (including 0.0.28 rounded `RoundRect`) and picture kinds are data; and the recorder resets remembered hover rows, barber preview hair colour and status-line timing.

# GUI comparison against the 0.0.28 reference recordings

Generated from `gui-compare --preset 0.0.28 --gfx /home/sorokya/Projects/EO/eostudio/target/testdata/client/gfx /home/sorokya/Projects/EO/eostudio/target/gui-reference-0.0.28` on 29 December 2026. The 405 recordings are game artwork and are never committed; the command writes side-by-side images and `report.txt`/`report.json` into `target/gui-compare-028/`.

## How to read the numbers

- The columns and comparison rules are the same as the 0.3.29K chapter: **Items** = model drawing operations plus reference-only/model-only operations; **Same** = matched operations plus content-text matches; **Different** = reference-only plus model-only operations.

- **Blits** compare file/library, resource, source rectangle, destination rectangle, transparency/key and blend level, with composed surfaces resolved to the bitmap actually painted. **Content texts** compare place, face, size, colour, underline and alignment, not words; fixed UI strings compare words.

- **Dynamic records** are the same exclusions as the 0.3.29K chapter: `map_scene` records, records outside the model screen bounds, the full-screen black clear, zero-size progress fills, repeated identical dirty-flag calls, and runtime surfaces without an EGF resource. Text drawn on such a runtime surface belongs to that surface. The report lists `dynamic model/reference` counts for every capture. Dynamic records are not a blanket pixel mask.

- **Pixel share** uses the same masks as 0.3.29K: (1) `map_scene` reference rectangles, except rectangles cleared by opaque model windows/fills (non-fullscreen, alpha 255), because those windows hide the map and must match; and (2) content-text rectangles (words computed from values whose style and place match). Fixed UI text pixels are compared. No tooltip, window or other UI rectangle is masked. `Compared` and `Equal` are counts after those masks.

- Every recorded state has a preview: missing previews = 0. Recordings are authoritative for client behaviour; the recorder state fixes are documented in `reference.md`, and no recorder fault or format gap remains.

## Totals by screen

| Screen | Captures | Matched | Content | Reference-only | Model-only | Equal pixels | Compared pixels | Pixel share | Residual reason |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---|
| `account-name-grid` | 2 | 135 | 1 | 0 | 0 | 608280 | 608280 | 100.00% | exact |
| `amount-box` | 4 | 192 | 26 | 0 | 0 | 527028 | 527028 | 100.00% | exact |
| `bank` | 2 | 109 | 16 | 0 | 0 | 293712 | 293712 | 100.00% | exact |
| `barber` | 2 | 105 | 14 | 0 | 0 | 291820 | 291820 | 100.00% | exact |
| `book` | 5 | 362 | 103 | 0 | 0 | 776760 | 776760 | 100.00% | exact |
| `change-password` | 3 | 66 | 24 | 0 | 0 | 877305 | 877305 | 100.00% | exact |
| `character-select` | 13 | 197 | 56 | 0 | 0 | 3921555 | 3921555 | 100.00% | exact |
| `chest` | 3 | 163 | 35 | 0 | 0 | 442136 | 442136 | 100.00% | exact |
| `create-account` | 5 | 1889 | 44 | 0 | 0 | 1319845 | 1319845 | 100.00% | exact |
| `create-character` | 7 | 189 | 35 | 0 | 0 | 2097025 | 2097025 | 100.00% | exact |
| `credits` | 1 | 31 | 21 | 0 | 0 | 268856 | 268856 | 100.00% | exact |
| `dialog` | 8 | 435 | 87 | 0 | 0 | 1001328 | 1001328 | 100.00% | exact |
| `drag` | 4 | 158 | 8 | 0 | 0 | 442796 | 442796 | 100.00% | exact |
| `guild` | 22 | 1210 | 217 | 0 | 0 | 3474314 | 3474314 | 100.00% | exact |
| `inn` | 12 | 650 | 115 | 0 | 0 | 1895754 | 1895754 | 100.00% | exact |
| `input-box` | 16 | 704 | 106 | 0 | 0 | 1985012 | 1985012 | 100.00% | exact |
| `input-form` | 11 | 578 | 142 | 0 | 0 | 1470392 | 1470392 | 100.00% | exact |
| `intro` | 1 | 1 | 0 | 0 | 0 | 307200 | 307200 | 100.00% | exact |
| `jukebox` | 3 | 154 | 22 | 0 | 0 | 413108 | 413108 | 100.00% | exact |
| `large-message-box` | 5 | 237 | 48 | 0 | 0 | 628680 | 628680 | 100.00% | exact |
| `law` | 13 | 694 | 118 | 0 | 0 | 2075056 | 2075056 | 100.00% | exact |
| `learn` | 10 | 564 | 104 | 0 | 0 | 1576350 | 1576350 | 100.00% | exact |
| `locker` | 6 | 360 | 85 | 0 | 0 | 898902 | 898902 | 100.00% | exact |
| `login` | 4 | 514 | 6 | 0 | 0 | 1207520 | 1207520 | 100.00% | exact |
| `main` | 61 | 3871 | 734 | 0 | 0 | 6037589 | 6037615 | 99.9996% | 26 Arial stand-in glyph pixels on `main-screen-loading-map` (font metric-only strike; same words and width) |
| `main-menu` | 5 | 30 | 5 | 0 | 0 | 1495400 | 1495400 | 100.00% | exact |
| `memo` | 7 | 439 | 153 | 0 | 0 | 980558 | 980558 | 100.00% | exact |
| `menu-loading` | 8 | 176 | 72 | 0 | 0 | 2272280 | 2272280 | 100.00% | exact |
| `menu-message-box` | 11 | 123 | 36 | 0 | 0 | 3199480 | 3199480 | 100.00% | exact |
| `menu-text-window` | 7 | 111 | 41 | 0 | 0 | 1941240 | 1941240 | 100.00% | exact |
| `message-board` | 12 | 677 | 170 | 0 | 0 | 2155484 | 2155484 | 100.00% | exact |
| `message-box` | 4 | 178 | 26 | 0 | 0 | 477668 | 477668 | 100.00% | exact |
| `musician` | 3 | 129 | 14 | 0 | 0 | 374206 | 374206 | 100.00% | exact |
| `panel-chat` | 10 | 562 | 71 | 0 | 0 | 837370 | 837370 | 100.00% | exact |
| `panel-group` | 5 | 481 | 54 | 0 | 0 | 506994 | 506994 | 100.00% | exact |
| `panel-help` | 5 | 210 | 29 | 0 | 0 | 422000 | 422000 | 100.00% | exact |
| `panel-inventory` | 5 | 184 | 15 | 0 | 0 | 547931 | 547931 | 100.00% | exact |
| `panel-news` | 5 | 196 | 19 | 0 | 0 | 477900 | 477900 | 100.00% | exact |
| `panel-playerlist` | 8 | 462 | 160 | 0 | 0 | 686900 | 686900 | 100.00% | exact |
| `panel-settings` | 11 | 543 | 121 | 0 | 0 | 1109152 | 1109152 | 100.00% | exact |
| `panel-skills` | 7 | 348 | 16 | 0 | 0 | 773905 | 773905 | 100.00% | exact |
| `panel-spells` | 6 | 386 | 14 | 0 | 0 | 663193 | 663193 | 100.00% | exact |
| `panel-status` | 2 | 112 | 46 | 0 | 0 | 178784 | 178784 | 100.00% | exact |
| `paperdoll` | 4 | 207 | 46 | 0 | 0 | 730486 | 730486 | 100.00% | exact |
| `password-grid` | 3 | 34 | 6 | 0 | 0 | 909000 | 909000 | 100.00% | exact |
| `player-menu` | 9 | 373 | 37 | 0 | 0 | 844568 | 844568 | 100.00% | exact |
| `quest` | 9 | 722 | 191 | 0 | 0 | 1761308 | 1761308 | 100.00% | exact |
| `report` | 6 | 337 | 90 | 0 | 0 | 855996 | 855996 | 100.00% | exact |
| `shop` | 11 | 661 | 149 | 0 | 0 | 1673062 | 1673062 | 100.00% | exact |
| `social` | 8 | 427 | 91 | 0 | 0 | 1212946 | 1212946 | 100.00% | exact |
| `stat` | 2 | 144 | 42 | 0 | 0 | 274944 | 274944 | 100.00% | exact |
| `trade` | 9 | 678 | 209 | 0 | 0 | 1890028 | 1890028 | 100.00% | exact |
| **Total** | **405** | **22498** | **4090** | **0** | **0** | **64091106** | **64091132** | **99.999959%** | **0 reference-only + 0 model-only operations; 26 Arial stand-in glyph pixels** |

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
| `create-account-empty` | 377 | 377 | 0 | 100.00% | exact |
| `create-account-filled` | 389 | 389 | 0 | 100.00% | exact |
| `create-account-create-hover` | 389 | 389 | 0 | 100.00% | exact |
| `create-account-cancel-hover` | 389 | 389 | 0 | 100.00% | exact |
| `create-account-close-hover` | 389 | 389 | 0 | 100.00% | exact |
| `login-plain-empty` | 127 | 127 | 0 | 100.00% | exact |
| `login-plain-filled` | 131 | 131 | 0 | 100.00% | exact |
| `login-plain-confirm-hover` | 131 | 131 | 0 | 100.00% | exact |
| `login-plain-login-hover` | 131 | 131 | 0 | 100.00% | exact |
| `login-account-grid-empty` | 67 | 67 | 0 | 100.00% | exact |
| `login-account-grid-filled` | 69 | 69 | 0 | 100.00% | exact |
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
| `main-screen-loading-map` | 75 | 75 | 0 | 99.9896% | 26 Arial stand-in glyph pixels (metric-only Arial strike; same words and width) |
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
| `window-quest-empty` | 56 | 56 | 0 | 100.00% | exact |
| `window-quest-history` | 80 | 80 | 0 | 100.00% | exact |
| `window-quest-long-scrolled` | 163 | 163 | 0 | 100.00% | exact |
| `window-quest-close-hover` | 64 | 64 | 0 | 100.00% | exact |
| `window-learn-menu` | 65 | 65 | 0 | 100.00% | exact |
| `window-learn-skill-list` | 71 | 71 | 0 | 100.00% | exact |
| `window-learn-skill-list-scrolled` | 70 | 70 | 0 | 100.00% | exact |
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
| `box-message-small` | 53 | 53 | 0 | 100.00% | exact |
| `box-message-small-cancel-hover` | 54 | 54 | 0 | 100.00% | exact |
| `box-message-large` | 63 | 63 | 0 | 100.00% | exact |
| `box-message-large-cancel-hover` | 58 | 58 | 0 | 100.00% | exact |
| `box-input` | 54 | 54 | 0 | 100.00% | exact |
| `box-input-ok-hover` | 54 | 54 | 0 | 100.00% | exact |
| `box-input-form` | 67 | 67 | 0 | 100.00% | exact |
| `box-input-form-long` | 78 | 78 | 0 | 100.00% | exact |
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
| `window-quest-history-button-hover` | 68 | 68 | 0 | 100.00% | exact |
| `window-quest-scroll-up-hover` | 158 | 158 | 0 | 100.00% | exact |
| `window-quest-scroll-down-hover` | 158 | 158 | 0 | 100.00% | exact |
| `window-learn-close-hover` | 65 | 65 | 0 | 100.00% | exact |
| `window-learn-menu-close-hover` | 60 | 60 | 0 | 100.00% | exact |
| `window-learn-back-hover` | 65 | 65 | 0 | 100.00% | exact |
| `window-learn-scroll-up-hover` | 65 | 65 | 0 | 100.00% | exact |
| `window-learn-scroll-down-hover` | 65 | 65 | 0 | 100.00% | exact |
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
| `box-message-small-ok-hover` | 48 | 48 | 0 | 100.00% | exact |
| `box-message-small-ok-cancel-cancel-hover` | 49 | 49 | 0 | 100.00% | exact |
| `box-message-large-ok-hover` | 58 | 58 | 0 | 100.00% | exact |
| `box-message-large-ok-cancel-ok-hover` | 53 | 53 | 0 | 100.00% | exact |
| `box-message-large-ok-cancel-cancel-hover` | 53 | 53 | 0 | 100.00% | exact |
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
| `box-input-form-guild-create` | 62 | 62 | 0 | 100.00% | exact |
| `box-input-form-guild-join` | 58 | 58 | 0 | 100.00% | exact |
| `box-input-form-guild-rank-names` | 73 | 73 | 0 | 100.00% | exact |
| `box-input-form-guild-member-rank` | 58 | 58 | 0 | 100.00% | exact |
| `box-input-form-report-player` | 58 | 58 | 0 | 100.00% | exact |
| `box-input-form-ok-hover` | 62 | 62 | 0 | 100.00% | exact |
| `box-input-form-cancel-hover` | 58 | 58 | 0 | 100.00% | exact |
| `box-input-form-scroll-up-hover` | 73 | 73 | 0 | 100.00% | exact |
| `box-input-form-scroll-down-hover` | 73 | 73 | 0 | 100.00% | exact |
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

## Residual categories and outcomes

- **Operations:** 0 reference-only and 0 model-only operations across all 405 captures. The 11 rounded edit boxes are drawn by `[edit_look.rounded]` with the exact GDI `RoundRect` fill; input-form and message/large-message captures use the client constructor positions after the recorder reset fix; quest and learn remembered rows and stale preview hovers were cleared.

- **Pixels:** 404 captures match 100.00%. `main-screen-loading-map` matches 250056 of 250082 compared pixels; the remaining 26 pixels are fixed Arial text drawn by the metric-only Liberation Sans stand-in, not missing screen data.

- **No remaining format or recorder gaps:** the VCL `RoundRect` edit look, box-position resets and stale row highlights recorded in earlier reports are resolved; no recording is bent into the 0.0.28 preset.
