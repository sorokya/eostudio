# GUI coverage (0.3.29K)

This is the owner-facing coverage ledger for the 0.3.29K client GUI data in `crates/eostudio-core/presets/gui/`. The five area surveys in `docs/gui/client/` contain the line-by-line client tables; this document joins their counts, the built-in screens, every message and special, and every known gap. `crates/eostudio-core/tests/gui_coverage.rs` fails when a screen, message, special, element key or element `source` is missing or wrong.

## Counts per survey area

| Area | Survey screens | Elements in survey | Elements in current built-in | Direct draw calls / entry points | Click / hover tests | Text boxes (`AddEdit`) | `ShowStatusMessage` calls | Survey |
|---|---:|---:|---:|---|---:|---:|---:|---|
| Menu | 15 | 331 | 256 | 184 direct calls (31 draw functions); 184/184 covered | 103 blocks (102 covered, 1 dead flag) | 29 | 0 (menu screens have no status message calls) | `client/menu.md` |
| Panels | 23 | 1061 | 255 | 71 entry points (`Draw*`/`Render*`/constructors); 356 direct call lines covered | 162 controller comparison lines (+ external click/drag/wheel blocks mapped) | 1 (`bottom-hud` chat input) | 207 total listed in messages (panel controllers and shared callbacks map into the catalogue) | `client/panels.md` |
| Windows A | 19 | not separately totalled (survey table) | 339 | 48 area draw functions of 109 `Gfx_game.cpp`; 287/287 area draw calls + 16/16 `TMainForm` calls | 243/243 controller lines + 108 `Sys_mouse` lines + 67 `Sys_keyboard` DIK tests | 8 | includes shop/crafter/learn/bank/chest/locker/trade/paperdoll/hotkeys/boxes callbacks in the 207 catalogue | `client/windows-a.md` |
| Windows B | 12 | 245 (66 previews) | 246 | 242/242 `Gfx_game.cpp` draw lines + 9 controller lines + 0 `TMainForm` draw lines = 251/251 | 169/169 controller lines + 84/84 `Sys_mouse` click lines | 3 (message-board) | server/controller callbacks in the 207 catalogue | `client/windows-b.md` |
| Messages / strings | 0 screens | — | 155 messages, 667 texts, 74 sounds (71 constants + 2 aliases + 1 extra alias) | — | — | — | **207 call sites in 21 files -> 155 message keys**, 225 key references, all mapped | `client/messages.md` |

Survey totals are the counts the surveys recorded over the read-only client sources; built-in element counts are the current files after later corrections and recording fixes (some survey schedules were merged into conditional cases or converted to real elements). The surveys’ own coverage checks report 184/184 menu draw calls, 356 direct panel lines and 71 entry points, 287+16 windows-a draw calls and 243+108+67 click/key tests, 251 windows-b draw calls and 169+84 click tests, and 207/207 `ShowStatusMessage` calls.

## How completeness was checked

1. Each area survey read the 0.3.29K client sources with grep line lists, mapped every draw call, click/hover/drag/wheel/key test, `AddEdit` call and status call to an element, field or documented gap, and re-read the numbers in a second pass (`menu.md` §7, `panels.md` §5, `windows-a.md` §5, `windows-b.md` §5, `messages.md` §12).
2. `gui-check` on the built-in data checks schema, values, styles, sprites, actions, messages, texts, sounds, list fit, unreachable pages, parent bounds, overlapping click areas and bitmap cut-outs against the 0.3.29K client gfx. It ends with `no findings`: 69 screens, 1410 sprites, 504 values, 382 actions, 667 texts, 74 sounds. Original-client quirks are kept with `accept = [...]` on the element or sprite (`overlapping-click-areas`, `outside-parent`, `cut-out-outside-bitmap`) instead of being suppressed globally.
3. All 469 client recordings are compared by `gui-compare`; see `docs/gui/comparison.md` for the per-recording table, source comparison (including composed surfaces), content/dynamic rules, pixel-share masks and every residual reason. Every screen preview named by a recording exists (missing previews: 0).
4. The tests in `crates/eostudio-core/tests/gui_coverage.rs` parse the machine-readable tables below and fail on a missing/extra screen, wrong element count, missing/unknown element key, missing/wrong element `source`, missing/unknown message, or missing/unknown special. `crates/eostudio-cli/tests/gui_tools.rs` runs `gui-compare` when the recordings are present and fails if any operation count or per-screen pixel floor gets worse than the small baseline table.
5. `cargo test --workspace` and clippy cover the parser/writer round trips, preset data, renderer tests and command tests; the wasm-clean crates still build without threads/filesystem.

## Screens, elements and recordings

Recordings are the 0.3.29K reference states (469 total) linked by the screen/state mapping in `gui_tools.rs`. Ordinary screens show their capture count; overlays that appear inside another screen's capture name those recordings; a screen that is in no capture is marked `none` and its code check is listed below the table. `fps` is the only 0.3.29K screen with no recording.

<!-- coverage:screens -->
| Screen | Name | Kind | Elements | Recordings |
|---|---|---|---:|---|
| `account-name-grid` | Account Name Grid | screen | 11 | 2 |
| `actor-overlays` | Actor Overlays | overlay | 11 | `main-screen-name-label`, `main-screen-speech-balloon` |
| `amount-box` | Amount | box | 9 | 4 |
| `bank` | Bank | window | 18 | 2 |
| `barber` | Barber | window | 27 | 4 |
| `book` | Book | window | 15 | 5 |
| `boss-bars` | Boss Bars | overlay | 7 | `main-screen-boss-bars` |
| `bottom-hud` | Bottom HUD | overlay | 20 | `main-screen-base`, `main-screen-chat-line`, `main-screen-tab-hover-inventory` |
| `captcha` | Captcha Reward | window | 9 | 2 |
| `change-password` | Change Password | window | 11 | 3 |
| `character-select` | Character Select | screen | 29 | 13 |
| `chest` | Chest | window | 9 | 3 |
| `crafter` | Crafting | window | 28 | 7 |
| `create-account` | Create Account | screen | 18 | 5 |
| `create-character` | Create Character | window | 70 | 6 |
| `credits` | Credits | screen | 7 | 1 |
| `dialog` | Quest Dialog | window | 19 | 8 |
| `drag` | Drag Pictures | overlay | 3 | 4 |
| `fps` | Frame Rate Overlay | overlay | 1 | none |
| `guild` | Guild Master | window | 76 | 22 |
| `hotkeys` | Hotkeys | window | 30 | 4 |
| `hud` | Top Bars And Corner Button | overlay | 17 | `main-screen-base`, `main-screen-bar-texts`, `main-screen-corner-hover` |
| `inn` | Inn | window | 27 | 12 |
| `input-box` | Input | box | 7 | 16 |
| `input-form` | Input Form | box | 20 | 11 |
| `intro` | Intro | screen | 2 | 1 |
| `inventory-tooltip` | Item Tooltip | popup | 8 | 23 |
| `jukebox` | Jukebox | window | 13 | 3 |
| `large-message-box` | Large Message | box | 10 | 5 |
| `law` | Law | window | 23 | 13 |
| `learn` | Skill Master | window | 32 | 10 |
| `locker` | Locker | window | 10 | 6 |
| `login` | Login | screen | 12 | 5 |
| `main` | Game Screen | screen | 9 | 68 |
| `main-menu` | Main Menu | screen | 7 | 5 |
| `memo` | Memo | window | 11 | 9 |
| `menu-loading` | Loading World | overlay | 3 | 8 |
| `menu-message-box` | Message Box | popup | 8 | 11 |
| `menu-text-window` | Text Window | window | 5 | 7 |
| `message-board` | Message Board | window | 18 | 12 |
| `message-box` | Message | box | 6 | 4 |
| `minimap` | Minimap | overlay | 2 | `main-screen-minimap-small`, `main-screen-minimap-full`, `main-screen-minimap-full-grid` |
| `musician` | Musician | window | 4 | 3 |
| `notification` | Hotkey Notification | overlay | 12 | `main-screen-notification-item`, `main-screen-notification-spell` |
| `panel-chat` | Chat Panel | panel | 29 | 10 |
| `panel-group` | Group Panel | panel | 19 | 5 |
| `panel-help` | Help Panel | panel | 5 | 5 |
| `panel-inventory` | Inventory Panel | panel | 7 | 5 |
| `panel-news` | News Panel | panel | 6 | 5 |
| `panel-playerlist` | Player List Panel | panel | 10 | 8 |
| `panel-settings` | Settings Panel | panel | 22 | 12 |
| `panel-skills` | Skills Panel | panel | 13 | 7 |
| `panel-spells` | Spells Panel | panel | 13 | 6 |
| `panel-status` | Status Panel | panel | 29 | 2 |
| `paperdoll` | Paperdoll | window | 40 | 4 |
| `password-grid` | Password Grid | screen | 28 | 3 |
| `password-reset` | Password Reset | screen | 24 | 6 |
| `player-menu` | Player Menu | popup | 18 | 9 |
| `quest` | Quest Book | window | 23 | 9 |
| `report` | Help Report | window | 11 | 6 |
| `shop` | Shop | window | 28 | 11 |
| `signup-code` | Signup Code | screen | 21 | 5 |
| `social` | Friends and Ignore | window | 12 | 8 |
| `spell-tooltip` | Spell Tooltip | popup | 5 | 3 |
| `stat` | Experience | window | 8 | 2 |
| `status-icons` | Status Icons | overlay | 2 | `main-screen-base`, `main-screen-bar-texts`, `main-screen-corner-hover` |
| `tooltip` | Tooltip | popup | 5 | 19 |
| `trade` | Trade | window | 22 | 9 |
| `visual-doc` | Picture Document | window | 3 | 2 |
| `weakness-popup` | Weakness Popup | popup | 5 | `main-screen-weakness-popup` |
<!-- coverage:screens-end -->

Screens with no recording:

- `fps`: checked against the code: `client/game-0.3.29k/TMainForm.cpp:126` initialises `show_frame_rate = false`, `client/game-0.3.29k/TMainForm.cpp:3827-3840` draws the overlay only when it is true, and no client or driver state turns it on.

### All element keys

Every built-in element id is listed under its screen. The test verifies that each key exists in that screen and that no element is omitted.

<!-- coverage:elements -->
- `account-name-grid`: `background`, `artwork`, `lower-panel`, `create-account`, `play`, `credits`, `exit`, `account-name`, `continue`, `cancel`, `recover`
- `actor-overlays`: `name-labels`, `name-label-text`, `name-label-element`, `health-bars`, `health-shadow`, `health-frame`, `health-fill`, `damage-numbers`, `speech-balloons`, `emotes`, `emote-face`
- `amount-box`: `background`, `title`, `amount-title`, `prompt`, `amount-edit`, `amount-text-over`, `slider`, `ok`, `cancel`
- `bank`: `background`, `balance-label`, `deposit-highlight`, `withdraw-highlight`, `upgrade-highlight`, `icon-deposit`, `icon-withdraw`, `icon-upgrade`, `deposit-title`, `deposit-detail`, `withdraw-title`, `withdraw-detail`, `upgrade-title`, `upgrade-detail`, `deposit-row`, `withdraw-row`, `upgrade-row`, `close`
- `barber`: `background`, `reset-arrow`, `previous-glow`, `previous-arrow`, `next-glow`, `next-arrow`, `styles`, `style-highlight`, `style-preview`, `preview-figure`, `preview-click`, `price`, `color-0`, `color-1`, `color-2`, `color-3`, `color-4`, `color-5`, `color-6`, `color-7`, `color-8`, `color-9`, `previous-page`, `next-page`, `reset-style`, `accept`, `close`
- `book`: `background`, `player-name`, `class-name`, `title`, `partner-name`, `home-name`, `guild-name`, `guild-rank-name`, `status-icon`, `lines`, `line-bullet`, `line-text`, `scrollbar-track`, `scrollbar`, `close`
- `boss-bars`: `bars`, `bar-back`, `bar-rank-1`, `bar-rank-2`, `bar-name`, `bar-health-unknown`, `bar-health`
- `bottom-hud`: `tab-minimap`, `tab-inventory`, `tab-spells`, `tab-skills`, `tab-chat`, `tab-status`, `tab-paperdoll`, `tab-hotkeys`, `tab-playerlist`, `tab-group`, `tab-settings`, `friends-button`, `ignore-button`, `status-line-background`, `status-line-text`, `clock-background`, `clock-text`, `chat-input-background`, `chat-mode-icon`, `chat-input`
- `captcha`: `background`, `title`, `prompt`, `reward`, `answer-label`, `picture`, `warning`, `answer-edit`, `ok`
- `change-password`: `background`, `label-account-name`, `label-current-password`, `label-new-password`, `label-retype-password`, `ok`, `cancel`, `account-name`, `old-password`, `new-password`, `confirm-password`
- `character-select`: `background`, `slot-frame-1`, `slot-frame-2`, `slot-frame-3`, `artwork`, `corner-close`, `change-password`, `new-character`, `login-1`, `login-2`, `login-3`, `delete-1`, `delete-2`, `delete-3`, `badge-1`, `badge-2`, `badge-3`, `figure-1`, `figure-2`, `figure-3`, `name-1`, `number-1`, `name-2`, `number-2`, `name-3`, `number-3`, `rotate-1`, `rotate-2`, `rotate-3`
- `chest`: `background`, `items`, `row-highlight`, `slot`, `item-picture`, `item-name`, `item-amount`, `drop-area`, `close`
- `crafter`: `background`, `background-lower`, `title`, `state`, `ingredients`, `slot-glow`, `slot-frame`, `slot-parts`, `slot-picture`, `blocked-mark`, `ingredient-label`, `result-label`, `result-label-max`, `result-click`, `link-center`, `link-left-2`, `link-right-2`, `glow-left-3`, `glow-right-3`, `glow-lower-3`, `link-left-3`, `link-right-3`, `glow-four-4`, `link-left-4-top`, `link-left-4-bottom`, `link-right-4`, `close`, `craft`
- `create-account`: `background`, `label-account-name`, `label-password`, `label-confirm-password`, `label-detail-a`, `label-detail-b`, `label-email`, `artwork`, `at-sign`, `account-name`, `password`, `confirm-password`, `detail-a`, `detail-b`, `email`, `corner-close`, `create`, `cancel`
- `create-character`: `background`, `preview-toggle`, `gender`, `skin-head-0`, `skin-head-1`, `skin-head-2`, `skin-head-3`, `skin-head-4`, `skin-head-5`, `skin-head-6`, `skin-head-7`, `skin-head-8`, `skin-head-9`, `skin-head-10`, `skin-head-11`, `skin-lock-0`, `skin-lock-1`, `skin-lock-2`, `skin-lock-3`, `skin-lock-4`, `skin-lock-5`, `skin-lock-6`, `skin-lock-7`, `skin-lock-8`, `skin-lock-9`, `skin-lock-10`, `skin-lock-11`, `skin-marker`, `skin-selected-lock`, `hair-prev`, `hair-next`, `hair-styles`, `hair-style-marker`, `hair-color-marker`, `ok`, `cancel`, `preview`, `name`, `gender-hit`, `skin-slot-0`, `skin-slot-1`, `skin-slot-2`, `skin-slot-3`, `skin-slot-4`, `skin-slot-5`, `skin-slot-6`, `skin-slot-7`, `skin-slot-8`, `skin-slot-9`, `skin-slot-10`, `skin-slot-11`, `hair-slot-0`, `hair-slot-1`, `hair-slot-2`, `hair-slot-3`, `hair-slot-4`, `hair-slot-5`, `hair-slot-6`, `hair-slot-7`, `hair-color-slot-0`, `hair-color-slot-1`, `hair-color-slot-2`, `hair-color-slot-3`, `hair-color-slot-4`, `hair-color-slot-5`, `hair-color-slot-6`, `hair-color-slot-7`, `hair-color-slot-8`, `hair-color-slot-9`, `preview-rotate`
- `credits`: `background`, `artwork`, `create-account`, `play`, `credits`, `exit`, `credit-lines`
- `dialog`: `background`, `title`, `quest-list-title`, `lines`, `row-highlight`, `line-text`, `line-right`, `link-area`, `quest-names`, `quest-highlight`, `quest-name`, `quest-area`, `quest-list-mark`, `quest-list-mark-hit`, `scrollbar-talk`, `scrollbar-quests`, `previous`, `previous-hidden`, `next`
- `drag`: `drag-item`, `drag-spell`, `drag-skill`
- `fps`: `frame-rate`
- `guild`: `background`, `title`, `menu-highlight`, `main-icon-info`, `main-icon-membership`, `main-icon-manage`, `main-icon-bank`, `main-info-title`, `main-info-detail`, `main-membership-title`, `main-membership-detail`, `main-manage-title`, `main-manage-detail`, `main-bank-title`, `main-bank-detail`, `main-row-info`, `main-row-membership`, `main-row-manage`, `main-row-bank`, `membership-icon-join`, `membership-icon-leave`, `membership-icon-create`, `membership-join-title`, `membership-join-detail`, `membership-leave-title`, `membership-leave-detail`, `membership-create-title`, `membership-create-detail`, `membership-row-join`, `membership-row-leave`, `membership-row-create`, `manage-icon-modify`, `manage-icon-ranks`, `manage-icon-assign`, `manage-icon-remove`, `manage-icon-disband`, `manage-modify-title`, `manage-modify-detail`, `manage-ranks-title`, `manage-ranks-detail`, `manage-assign-title`, `manage-assign-detail`, `manage-remove-title`, `manage-remove-detail`, `manage-disband-title`, `manage-disband-detail`, `manage-row-modify`, `manage-row-ranks`, `manage-row-assign`, `manage-row-remove`, `manage-row-disband`, `lookup-icon-info`, `lookup-icon-members`, `lookup-info-title`, `lookup-info-detail`, `lookup-members-title`, `lookup-members-detail`, `lookup-row-info`, `lookup-row-members`, `lines`, `row-highlight`, `line-text`, `line-rank`, `link-join`, `link-leave`, `link-create`, `link-description`, `link-remove-member`, `link-disband`, `link-bank`, `link-rank`, `link-info-noop`, `link-members-noop`, `scrollbar`, `close`, `back`
- `hotkeys`: `background`, `left-slots`, `left-highlight`, `left-slot-frame`, `left-item-picture`, `left-sub-item`, `left-spell-picture`, `right-slots`, `right-highlight`, `right-slot-frame`, `right-item-picture`, `right-sub-item`, `right-spell-picture`, `label-0`, `label-1`, `label-2`, `label-3`, `label-4`, `label-5`, `label-6`, `label-7`, `label-8`, `label-9`, `label-10`, `label-11`, `label-12`, `label-13`, `label-14`, `label-15`, `close`
- `hud`: `stats-button`, `quest-button`, `bars-frame`, `health-bar`, `mana-bar`, `stamina-bar`, `experience-bar`, `top-bar-edge`, `health-text-box`, `mana-text-box`, `stamina-text-box`, `experience-text-box`, `health-text`, `mana-text`, `stamina-text`, `experience-text`, `corner-button`
- `inn`: `background`, `title`, `menu-highlight`, `menu-icon-citizenship`, `menu-icon-sleep`, `menu-citizenship-title`, `menu-citizenship-detail`, `menu-sleep-title`, `menu-sleep-detail`, `menu-row-citizenship`, `menu-row-sleep`, `citizenship-icon-sign-up`, `citizenship-icon-unsubscribe`, `citizenship-sign-up-title`, `citizenship-sign-up-detail`, `citizenship-unsubscribe-title`, `citizenship-unsubscribe-detail`, `citizenship-row-sign-up`, `citizenship-row-unsubscribe`, `lines`, `row-highlight`, `line-text`, `link-sign-up`, `link-unsubscribe`, `scrollbar`, `close`, `back`
- `input-box`: `background`, `prompt-line-1`, `prompt-line-2`, `edit`, `input-text-over`, `ok`, `cancel`
- `input-form`: `body`, `scrollbar-background`, `footer`, `scrollbar`, `title`, `caption`, `rows`, `row-label`, `edit-1`, `edit-2`, `edit-3`, `edit-4`, `edit-5`, `edit-text-1`, `edit-text-2`, `edit-text-3`, `edit-text-4`, `edit-text-5`, `ok`, `cancel`
- `intro`: `clear-screen`, `logo`
- `inventory-tooltip`: `frame`, `lines`, `line-text`, `transform-current-head`, `transform-arrow`, `transform-new-head`, `scroll-up`, `scroll-down`
- `jukebox`: `background`, `row-0-highlight`, `row-1-highlight`, `browse-icon`, `play-icon`, `row-song`, `row-play`, `status`, `browse-text`, `current-text`, `play-text`, `price-text`, `close`
- `large-message-box`: `background`, `title`, `line-1`, `line-2`, `line-3`, `line-4`, `line-5`, `line-6`, `right`, `left`
- `law`: `background`, `title`, `menu-highlight`, `menu-icon-services`, `menu-services-title`, `menu-services-detail`, `menu-row-services`, `services-icon-marriage`, `services-icon-divorce`, `services-marriage-title`, `services-marriage-detail`, `services-divorce-title`, `services-divorce-detail`, `services-row-marriage`, `services-row-divorce`, `lines`, `row-highlight`, `line-text`, `link-marriage`, `link-divorce`, `scrollbar`, `close`, `back`
- `learn`: `background`, `title`, `menu-learn-icon`, `menu-forget-icon`, `menu-reset-icon`, `menu-learn-title`, `menu-learn-count`, `menu-forget-title`, `menu-forget-count`, `menu-reset-title`, `menu-reset-detail`, `menu-row-0-highlight`, `menu-row-1-highlight`, `menu-row-2-highlight`, `menu-row-learn`, `menu-row-forget`, `menu-row-reset`, `skills`, `skill-highlight`, `skill-picture`, `skill-name`, `skill-requirements`, `skill-link-click`, `text`, `text-highlight`, `text-line`, `text-right`, `reset-link`, `scrollbar`, `close-menu`, `close`, `back`
- `locker`: `background`, `title`, `items`, `slot-highlight`, `slot`, `item-picture`, `amount`, `drop-area`, `scrollbar`, `close`
- `login`: `background`, `artwork`, `lower-panel`, `create-account`, `play`, `credits`, `exit`, `account-name`, `password`, `log-in`, `cancel`, `recover`
- `main`: `background`, `map-view`, `path-marker`, `tile-cursor`, `loading-fill`, `loading-box`, `loading-text`, `loading-wait-text`, `timed-text`
- `main-menu`: `background`, `artwork`, `create-account`, `play`, `credits`, `exit`, `version`
- `memo`: `background`, `title`, `preview-background`, `preview`, `npc-preview`, `lines`, `row-highlight`, `line-name`, `line-value`, `scrollbar`, `close`
- `menu-loading`: `spinner`, `status`, `tip`
- `menu-message-box`: `background`, `title`, `line-1`, `progress-track`, `progress-fill`, `picture`, `close`, `confirm`
- `menu-text-window`: `background`, `lines`, `line-text`, `scrollbar`, `ok`
- `message-board`: `background`, `list-title`, `post-author`, `posts`, `row-highlight-left`, `row-highlight-right`, `post-row-author`, `post-row-subject`, `post-area`, `header-hit`, `subject-edit`, `body-edit`, `action-new-post`, `action-delete-post`, `action-submit-post`, `close`, `scrollbar-list`, `scrollbar-post`
- `message-box`: `background`, `title`, `line-1`, `line-2`, `right`, `left`
- `minimap`: `small-radar`, `full-map`
- `musician`: `background`, `notes`, `note-hover`, `close`
- `notification`: `frame-single`, `frame-top`, `frame-bottom`, `frame-divider`, `item-icon`, `spell-icon`, `item-mark-back`, `item-mark`, `spell-mark-back`, `spell-mark`, `amount`, `second-amount`
- `panel-chat`: `background`, `lines`, `line-icon`, `line-text`, `tab-strip`, `private1-tab`, `private2-tab`, `local-tab`, `global-tab`, `group-tab`, `system-tab`, `auto-scroll`, `private1-label`, `private2-label`, `local-label`, `global-label`, `group-label`, `system-label`, `private1-click`, `private1-close`, `private2-click`, `private2-close`, `local-click`, `global-click`, `group-click`, `system-click`, `auto-scroll-click`, `message-sender-link`, `scroll`
- `panel-group`: `background`, `count`, `list`, `leader-icon`, `member-name`, `member-level`, `member-hp-label`, `remove-icon`, `remove-action`, `member-health`, `health-outline-top`, `health-outline-bottom`, `health-outline-left`, `health-outline-right`, `health-outline-corner-tl`, `health-outline-corner-tr`, `health-outline-corner-bl`, `health-outline-corner-br`, `scroll`
- `panel-help`: `background`, `list`, `line-icon`, `line-text`, `scroll`
- `panel-inventory`: `background`, `highlights`, `slot-highlight`, `grid`, `item-picture`, `drop-button`, `junk-button`
- `panel-news`: `background`, `list`, `line-icon`, `line-text`, `scroll`, `scroll-hint`
- `panel-playerlist`: `background`, `count`, `filter`, `list`, `row-icon`, `row-name`, `row-second`, `row-guild`, `row-class`, `scroll`
- `panel-settings`: `background`, `sound-switch`, `music-switch`, `keyboard-switch`, `language-switch`, `private-switch`, `balloons-switch`, `shadows-switch`, `filter-switch`, `log-switch`, `requests-switch`, `help-button`, `sound-text`, `music-text`, `keyboard-text`, `language-text`, `private-text`, `balloons-text`, `shadows-text`, `filter-text`, `log-text`, `requests-text`
- `panel-skills`: `background`, `grid`, `slot-frame`, `slot-icon`, `slot-level`, `selected-icon`, `selected-name`, `selected-level`, `level-zero`, `skill-points`, `raise-button-one`, `raise-button-two`, `scroll`
- `panel-spells`: `background`, `grid`, `slot-frame`, `slot-icon`, `slot-level`, `selected-icon`, `selected-name`, `selected-level`, `level-zero`, `skill-points`, `raise-button-one`, `raise-button-two`, `scroll`
- `panel-status`: `background`, `strength`, `intelligence`, `wisdom`, `agility`, `constitution`, `charisma`, `health`, `mana`, `damage`, `hitrate`, `armor`, `dodge`, `character-name`, `guild-name`, `weight`, `stat-points`, `skill-points`, `gold`, `experience`, `experience-next`, `karma`, `level`, `raise-str`, `raise-int`, `raise-wis`, `raise-agi`, `raise-con`, `raise-cha`
- `paperdoll`: `background`, `small-icon`, `weapon-picture`, `armor-picture`, `shield-picture`, `head-picture`, `necklace-picture`, `gloves-picture`, `boots-picture`, `belt-picture`, `ring1-picture`, `ring2-picture`, `armlet1-picture`, `armlet2-picture`, `bracer1-picture`, `bracer2-picture`, `accessory-picture`, `close`, `player-name`, `class-name`, `title`, `partner-name`, `home-name`, `guild-name`, `guild-rank-name`, `head-slot`, `necklace-slot`, `weapon-slot`, `armor-slot`, `shield-slot`, `gloves-slot`, `belt-slot`, `ring1-slot`, `ring2-slot`, `boots-slot`, `armlet1-slot`, `armlet2-slot`, `bracer1-slot`, `bracer2-slot`, `accessory-slot`
- `password-grid`: `background`, `artwork`, `upper-panel`, `create-account`, `play`, `credits`, `exit`, `account-name`, `password-shown`, `cursor-key`, `key-up-lit`, `key-left-lit`, `key-down-lit`, `key-right-lit`, `key-select-lit`, `key-space-lit`, `key-delete-lit`, `keypad-info`, `key-up`, `key-left`, `key-down`, `key-right`, `key-space`, `key-select`, `key-delete`, `log-in`, `cancel`, `recover`
- `password-reset`: `background`, `label-account-name`, `label-code`, `label-password`, `label-confirm-password`, `form-field-top`, `form-line-1`, `form-line-2`, `form-fill`, `artwork`, `instructions-title`, `step-1`, `step-2`, `step-3`, `step-4`, `cursor`, `corner-close`, `confirm`, `cancel`, `old-at-sign`, `account-name`, `code`, `new-password`, `confirm-password`
- `player-menu`: `shadow`, `background`, `highlight-0`, `highlight-1`, `highlight-2`, `highlight-3`, `highlight-4`, `highlight-5`, `highlight-6`, `highlight-7`, `option-0`, `option-1`, `option-2`, `option-3`, `option-4`, `option-5`, `option-6`, `option-7`
- `quest`: `background`, `title`, `lines`, `row-highlight-left`, `row-highlight-right`, `quest-bullet`, `quest-name`, `step-icon`, `quest-detail`, `quest-end-icon`, `quest-progress`, `empty-progress`, `history-lines`, `history-highlight-left`, `history-highlight-right`, `history-bullet`, `history-name`, `history-end-icon`, `history-state`, `scrollbar-progress`, `scrollbar-history`, `history-button`, `close`
- `report`: `background`, `title`, `lines`, `row-highlight`, `line-text`, `line-value`, `link-web`, `link-report-player`, `link-question`, `scrollbar`, `close`
- `shop`: `background`, `title`, `menu-row-0-highlight`, `menu-row-1-highlight`, `menu-row-2-highlight`, `menu-buy-icon`, `menu-sell-icon`, `menu-craft-icon`, `menu-buy-title`, `menu-buy-count`, `menu-sell-title`, `menu-sell-count`, `menu-craft-title`, `menu-craft-count`, `menu-buy-row`, `menu-sell-row`, `menu-craft-row`, `items`, `row-highlight`, `slot`, `item-picture`, `icon-tooltip`, `item-name`, `item-price`, `scrollbar`, `close-menu`, `close`, `back`
- `signup-code`: `background`, `label-code`, `label-header`, `form-line-1`, `form-line-2`, `form-line-3`, `form-line-4`, `form-fill-top`, `form-fill-bottom`, `artwork`, `notice`, `account`, `email-label`, `email`, `step-1`, `step-2`, `cursor`, `corner-close`, `confirm`, `cancel`, `code`
- `social`: `background`, `title`, `friends`, `friends-highlight`, `friend-name`, `ignored`, `ignored-highlight`, `ignored-name`, `scrollbar-friends`, `scrollbar-ignored`, `add`, `close`
- `spell-tooltip`: `frame`, `lines`, `line-text`, `scroll-up`, `scroll-down`
- `stat`: `background`, `title`, `metrics`, `bullet`, `bullet-second`, `row-label`, `row-value`, `close`
- `status-icons`: `icons`, `status-icon`
- `tooltip`: `frame`, `lines`, `line-text`, `scroll-up`, `scroll-down`
- `trade`: `background`, `partner-name`, `partner-status`, `own-name`, `own-status`, `partner-items`, `partner-slot`, `partner-picture`, `partner-icon-tooltip`, `partner-item-name`, `partner-amount`, `own-items`, `own-highlight`, `own-slot`, `own-picture`, `own-item-name`, `own-amount`, `own-drop`, `partner-scrollbar`, `own-scrollbar`, `agree`, `cancel`
- `visual-doc`: `background`, `picture`, `close`
- `weakness-popup`: `frame`, `title-discovered`, `title-none`, `wording`, `weakness-icon`
<!-- coverage:elements-end -->

### Element sources

Every element `source` (the value key a list reads) is listed with the element that names it; the test checks the value is the same field in the built-in data and that no source is omitted.

<!-- coverage:sources -->
| Element | Source |
|---|---|
| `actor-overlays.name-labels` | `actor.name_labels` |
| `actor-overlays.health-bars` | `actor.health_bars` |
| `actor-overlays.emotes` | `actor.emotes` |
| `barber.styles` | `barber.styles` |
| `book.lines` | `book.lines` |
| `boss-bars.bars` | `boss.bars` |
| `chest.items` | `chest.items` |
| `crafter.ingredients` | `crafter.ingredients` |
| `dialog.lines` | `dialog.lines` |
| `dialog.quest-names` | `dialog.quest_names` |
| `guild.lines` | `guild.lines` |
| `hotkeys.left-slots` | `hotkeys.left_slots` |
| `hotkeys.right-slots` | `hotkeys.right_slots` |
| `inn.lines` | `inn.lines` |
| `input-form.rows` | `form.rows` |
| `inventory-tooltip.lines` | `item_tooltip.lines` |
| `law.lines` | `law.lines` |
| `learn.skills` | `learn.skill_list` |
| `learn.text` | `learn.text_lines` |
| `locker.items` | `locker.items` |
| `memo.lines` | `memo.lines` |
| `menu-text-window.lines` | `menu.text_lines` |
| `message-board.posts` | `message-board.posts` |
| `musician.notes` | `musician.notes` |
| `panel-chat.lines` | `chat.lines` |
| `panel-group.list` | `group.members` |
| `panel-help.list` | `help.lines` |
| `panel-inventory.highlights` | `inventory.highlights` |
| `panel-inventory.grid` | `inventory.items` |
| `panel-news.list` | `news.lines` |
| `panel-playerlist.list` | `playerlist.shown` |
| `panel-skills.grid` | `skills.slots` |
| `panel-spells.grid` | `spells.slots` |
| `quest.lines` | `quest.lines` |
| `quest.history-lines` | `quest.history_lines` |
| `report.lines` | `report.lines` |
| `shop.items` | `shop.items` |
| `social.friends` | `social.friends` |
| `social.ignored` | `social.ignored` |
| `spell-tooltip.lines` | `spell_tooltip.lines` |
| `stat.metrics` | `stat.metrics` |
| `status-icons.icons` | `status.icons` |
| `tooltip.lines` | `tooltip.lines` |
| `trade.partner-items` | `trade.partner_items` |
| `trade.own-items` | `trade.own_items` |
<!-- coverage:sources-end -->

### Specials

Only the eight documented specials are allowed by the format; the test checks every special used in the data appears here and every element token exists.

<!-- coverage:specials -->
| Special | Elements using it | Purpose |
|---|---|---|
| `captcha-picture` | `captcha.picture` | render decrypted dat013 captcha letters/noise/decoy (0.3.29K) |
| `credits-scroll` | `credits.credit-lines` | scroll credits text lines with colours |
| `damage-number` | `actor-overlays.damage-numbers` | draw damage/miss number frame by style and value |
| `document-picture` | `visual-doc.picture` | crop/scroll/alpha a visual-document picture |
| `hair-styles` | `barber.style-preview`, `create-character.hair-styles` | render 8/16/one hair-style head samples from gfx009/gfx010 |
| `map-view` | `main.map-view` | reserve the map view clip; client map scene is not modelled |
| `minimap` | `minimap.full-map`, `minimap.small-radar` | draw the small/full minimap from the map surface |
| `speech-balloon` | `actor-overlays.speech-balloons` | draw a speech balloon with its text surface/outline |
<!-- coverage:specials-end -->

### Messages (155 keys)

`ShowStatusMessage` call sites in `client/messages.md` §4 collapse to these 155 `messages.toml` keys (10 category labels in `messages.toml` categories). The test requires every built-in message key here and rejects unknown keys.

<!-- coverage:messages -->
| Message key | Category | Trigger |
|---|---|---|
| `arena.spot-warning` | warning | map |
| `attack.no-arrows` | warning | map |
| `bank.cannot-deposit` | warning | click |
| `bank.cannot-withdraw` | warning | click |
| `captcha.empty` | warning | click |
| `captcha.reward` | warning | server |
| `captcha.wrong` | warning | click |
| `chat.bad-private` | warning | key |
| `chat.empty-message` | warning | key |
| `chat.global-rate-limit` | warning | key |
| `chat.muted` | action | server |
| `chat.rate-limit` | warning | key |
| `chat.restricted-global` | warning | key |
| `chest.broken` | warning | server |
| `chest.full` | warning | server |
| `chest.locked` | warning | map |
| `chest.locked-server` | warning | server |
| `chest.opened` | action | server |
| `combat.unable-to-attack` | warning | server |
| `container.cannot-pick` | information | click |
| `container.too-heavy` | warning | click |
| `door.locked` | warning | map |
| `door.locked-server` | warning | server |
| `equipment.armor-wrong-gender` | information | click |
| `equipment.slot-occupied` | information | click |
| `experience.gained` | information | server |
| `hotkeys.drag-hint` | button | click |
| `hotkeys.drop-invalid` | warning | click |
| `hotkeys.item-missing` | hotkey | key |
| `hotkeys.spell-missing` | hotkey | key |
| `hud.chat-hover` | button | hover |
| `hud.exit-hover` | button | hover |
| `hud.friends-hover` | button | hover |
| `hud.group-hover` | button | hover |
| `hud.hotkeys-hover` | button | hover |
| `hud.ignore-hover` | button | hover |
| `hud.inventory-hover` | button | hover |
| `hud.minimap-hover` | button | hover |
| `hud.paperdoll-hover` | button | hover |
| `hud.playerlist-hover` | button | hover |
| `hud.settings-hover` | button | hover |
| `hud.skills-hover` | button | hover |
| `hud.spells-hover` | button | hover |
| `hud.status-hover` | button | hover |
| `inventory.already-learned` | information | click |
| `inventory.cannot-remove` | warning | click |
| `inventory.class-required` | information | click |
| `inventory.drop-button-hover` | button | hover |
| `inventory.hotswap-unsupported-shield` | warning | click |
| `inventory.hotswap-unsupported-weapon` | warning | click |
| `inventory.item-hover` | item | hover |
| `inventory.junk-button-hover` | button | hover |
| `inventory.level-required` | information | click |
| `inventory.no-gold` | information | click |
| `inventory.no-need-action` | action | click |
| `inventory.no-need-hotkey` | hotkey | key |
| `inventory.no-space` | warning | click |
| `inventory.stats-required` | information | click |
| `inventory.teleport-refused-action` | action | click |
| `inventory.teleport-refused-hotkey` | hotkey | key |
| `inventory.transformation-aborted` | information | click |
| `item.dropped` | information | server |
| `item.drunk` | warning | server |
| `item.junked` | information | server |
| `item.picked-up` | information | server |
| `item.pickup-no-room` | information | map |
| `item.pickup-protected` | information | map |
| `item.pickup-protected-by` | information | map |
| `item.pickup-too-heavy` | warning | map |
| `item.protected-server` | information | server |
| `item.title-obtained` | information | server |
| `jukebox.viewed` | information | server |
| `learn.row-hover` | information | hover |
| `locker.capacity-upgraded` | information | server |
| `locker.full` | warning | server |
| `locker.item-hover` | locker | hover |
| `locker.opened` | action | server |
| `map.drop-out-of-range` | warning | map |
| `message-board.opened` | action | server |
| `minimap.no-map` | warning | click |
| `npc.name-click` | npc | map |
| `panel.chat-opened` | action | click |
| `panel.help-opened` | action | click |
| `panel.playerlist-opened` | action | server |
| `panel.status-opened` | action | click |
| `paperdoll.cannot-equip` | information | click |
| `paperdoll.drop-class-required` | information | click |
| `paperdoll.open-inventory-first` | warning | click |
| `paperdoll.slot-armlet` | information | hover |
| `paperdoll.slot-armor` | information | hover |
| `paperdoll.slot-belt` | information | hover |
| `paperdoll.slot-boots` | information | hover |
| `paperdoll.slot-bracer` | information | hover |
| `paperdoll.slot-gloves` | information | hover |
| `paperdoll.slot-hat` | information | hover |
| `paperdoll.slot-miscellaneous` | information | hover |
| `paperdoll.slot-necklace` | information | hover |
| `paperdoll.slot-ring` | information | hover |
| `paperdoll.slot-shield` | information | hover |
| `paperdoll.slot-weapon` | information | hover |
| `party.already-in-yours` | warning | click |
| `party.full` | warning | server |
| `party.invite-cooldown` | action | click |
| `party.invited` | action | click |
| `party.join-cooldown` | warning | click |
| `party.join-requested` | action | click |
| `party.joined` | information | server |
| `party.member-joined` | information | server |
| `party.member-left` | information | server |
| `party.reply-already-in-another` | warning | server |
| `party.reply-already-in-yours` | warning | server |
| `player.book-opened` | action | click |
| `player.menu-opened` | action | click |
| `player.paperdoll-opened` | action | click |
| `server.action-rate-limit` | warning | server |
| `server.notice` | warning | server |
| `server.reboot` | warning | server |
| `server.welcome-notice` | warning | server |
| `settings.help-hover` | button | hover |
| `shop.bought` | information | server |
| `shop.row-hover` | information | hover |
| `shop.sold` | information | server |
| `skills.row-hover-skill` | skill | hover |
| `skills.row-hover-spell` | spell | hover |
| `social.friend-added` | action | click |
| `social.friend-list-opened` | action | click |
| `social.friend-toggle` | action | click |
| `social.ignore-added` | action | click |
| `social.ignore-list-opened` | action | click |
| `social.ignore-toggle` | action | click |
| `spell.cannot-target-npc` | warning | map |
| `spells.group-required` | information | click |
| `spells.hotkey-empty` | warning | key |
| `spells.no-mana` | warning | click |
| `spells.not-held` | warning | key |
| `spells.row-hover-skill` | skill | hover |
| `spells.row-hover-spell` | spell | hover |
| `spells.selected-skill` | skill | click |
| `spells.selected-spell` | spell | click |
| `time.idle-move` | button | time |
| `time.idle-warning` | button | time |
| `trade.aborted-click` | action | click |
| `trade.aborted-server` | action | server |
| `trade.accepted` | action | click |
| `trade.both-need-items` | warning | click |
| `trade.canceled` | action | click |
| `trade.offer-changed` | warning | server |
| `trade.opened` | action | server |
| `trade.partner-accepted` | action | server |
| `trade.partner-canceled` | action | server |
| `trade.request-cooldown` | action | click |
| `trade.requested` | action | click |
| `trade.too-heavy` | warning | click |
| `walk.blocked-player` | action | map |
| `warp.level-too-low` | warning | map |
<!-- coverage:messages-end -->

## Known gaps and reasons

- **Map scene:** tiles, objects, walls, players, NPCs, items, effects and path markers are the client map renderer (owned by the map/rendering docs). The `map-view` special records the clip and place only; map pixels are excluded from the GUI pixel share (opaque GUI windows still compared).
- **Runtime generic tooltips:** the shared `Ctrl_tooltip.cpp` floating frame for shop/crafter/learn/locker/trade/paperdoll/hotkeys is represented by `tooltip` fields on elements and shared anchors/notes, not by screen elements. Its runtime `surface-309` is dynamic in operation matching; 19 recordings show it on hover and its frame pixels remain in the pixel share. See `windows-a.md` §4 gap 11 and `comparison.md`.
- **Tooltip/button draw order:** fixed by `in_front` on the two inventory buttons in round 4; all operations and pixels of `tip-item-flip-edge` match.
- **Original quirks accepted:** zero/negative-size generated bar cut-outs (`iface.health-bar-fill-*`, `iface.percent-bar-*`, `iface.status-bar-fill-*`, `iface.spell-progress-1/2`, `iface.small-icon--1`) are kept with `accept = ["cut-out-outside-bitmap"]` so `gui-check` stays empty; `outside-parent` on barber style-preview and the documented overlapping click rows retain `accept`. These match the surveys’ client bugs.
- **Element-level order/geometry gaps:** the format has screen layers but no per-element layer; dynamic rectangles are represented by values/shift/specials where the survey notes gaps (`windows-a.md` §4, `windows-b.md` §4, `panels.md` §4, `menu.md` §6). These are format proposals, not missing screen data; all draw calls/click tests are mapped in the surveys.
- **Text faces:** rendered with the real metric strikes (`r9-fonts`); fixed text pixels are compared, while content text (words computed from values) is matched by place/style and masked in the pixel share. The only remaining pixel difference is 26 stand-in Arial glyph pixels in `main-screen-loading-map` (same text and width, different rasterisation).
- **Recorder faults:** fixed in the round 4 recorder state fixes (stale hover rows, barber close-hover hair colour, timed status line and 0.0.28 box positions); see `reference.md` and `comparison.md`. No recording is bent into the screen presets.
- **Preset variants:** the 0.0.28 preset is covered in the 0.0.28 chapter below; this section covers the built-in 0.3.29K set.

# 0.0.28 coverage chapter

The 0.0.28 preset is the 0.3.29K built-in set plus the overlay files in `crates/eostudio-core/presets/gui-0.0.28/` (a path with the same name replaces the K file) minus the keys listed in `removed.toml` (10 screens: `boss-bars`, `captcha`, `crafter`, `hotkeys`, `notification`, `password-reset`, `signup-code`, `spell-tooltip`, `visual-doc`, `weakness-popup`, plus removed sprites/values/actions/messages). Every retained client screen, element, list source, special, message, text and sound is in the merged data; `gui-check --preset 0.0.28 --client target/testdata/client` reports no findings with **59 screens, 854 sprites, 400 values, 342 actions, 677 texts, 81 sounds**.

The survey in `docs/gui/client/0.0.28.md` documents the 0.0.28 client differences and its own overlay draft count (it mentions 451 values; the committed merged preset has 400 values after removals and the added thumb/chat value definitions). The 0.0.28 chapter counts below are generated from the live merged data and checked by `crates/eostudio-core/tests/gui_coverage.rs`: every screen, element key, element source, special and message must match.

## 0.0.28 completeness method and recordings

1. The 0.0.28 overlay was compared screen by screen against the 0.3.29K files and the 0.0.28 client code; 55 retained screens have preset files and 4 retained screens (`intro`, `main-menu`, `drag`, `fps`) keep the unchanged base data. `removed.toml` removes the 10 screens and their keys absent from 0.0.28.
2. Every preview referenced by the 405 0.0.28 recordings exists (missing previews: 0). `gui-check --preset 0.0.28` checks schema, values, styles, sprites, actions, effects, messages, texts, sounds, list fit, pages, parent bounds, overlapping click areas and bitmap cut-outs and ends with `no findings`.
3. `gui-compare --preset 0.0.28` compares all 405 recordings with the same composed-surface, content and dynamic rules and the two pixel masks as 0.3.29K; see the 0.0.28 chapter in `docs/gui/comparison.md` for per-screen totals and the 405-row per-recording table: 404 exact captures and one explained 26-pixel Arial stand-in difference on `main-screen-loading-map`.
4. The coverage tests parse the machine-readable 0.0.28 tables below and fail on a missing/extra screen, wrong element count, missing/unknown element key, missing/wrong element source, missing/unknown message or missing/unknown special. Tests also run the 0.0.28 effects through `GuiRun::from_builtin_for_preset` and round-trip the 0.0.28 effect overlay canonically.

## 0.0.28 screens, elements and recordings

Recordings are the 405 0.0.28 reference states linked by the same recording map; ordinary screens show their capture count, overlays seen inside another screen's capture name that recording, and a screen in no capture is marked `none` with its code check below the table.

<!-- coverage:028-screens -->
| Screen | Name | Kind | Elements | Recordings |
|---|---|---|---:|---|
| `account-name-grid` | Account Name Grid | screen | 10 | 2 |
| `actor-overlays` | Actor Overlays | overlay | 10 | `main-screen-name-label`, `main-screen-speech-balloon` |
| `amount-box` | Amount | box | 9 | 4 |
| `bank` | Bank | window | 19 | 2 |
| `barber` | Barber | window | 19 | 2 |
| `book` | Book | window | 15 | 5 |
| `bottom-hud` | Bottom HUD | overlay | 20 | `main-screen-base`, `main-screen-chat-line`, `main-screen-tab-hover-inventory` |
| `change-password` | Change Password | window | 7 | 3 |
| `character-select` | Character Select | screen | 26 | 13 |
| `chest` | Chest | window | 9 | 3 |
| `create-account` | Create Account | screen | 18 | 5 |
| `create-character` | Create Character | window | 14 | 7 |
| `credits` | Credits | screen | 7 | 1 |
| `dialog` | Quest Dialog | window | 19 | 8 |
| `drag` | Drag Pictures | overlay | 3 | 4 |
| `fps` | Frame Rate Overlay | overlay | 1 | none |
| `guild` | Guild Master | window | 76 | 22 |
| `hud` | Top Bars And Corner Button | overlay | 16 | `main-screen-base`, `main-screen-bar-texts`, `main-screen-corner-hover` |
| `inn` | Inn | window | 27 | 12 |
| `input-box` | Input | box | 7 | 16 |
| `input-form` | Input Form | box | 20 | 11 |
| `intro` | Intro | screen | 2 | 1 |
| `inventory-tooltip` | Item Tooltip | popup | 2 | `panel-inventory-hover` |
| `jukebox` | Jukebox | window | 13 | 3 |
| `large-message-box` | Large Message | box | 10 | 5 |
| `law` | Law | window | 23 | 13 |
| `learn` | Skill Master | window | 32 | 10 |
| `locker` | Locker | window | 11 | 6 |
| `login` | Login | screen | 11 | 4 |
| `main` | Game Screen | screen | 12 | 61 |
| `main-menu` | Main Menu | screen | 7 | 5 |
| `memo` | Memo | window | 8 | 7 |
| `menu-loading` | Loading World | overlay | 3 | 8 |
| `menu-message-box` | Message Box | popup | 8 | 11 |
| `menu-text-window` | Text Window | window | 5 | 7 |
| `message-board` | Message Board | window | 18 | 12 |
| `message-box` | Message | box | 6 | 4 |
| `minimap` | Minimap | overlay | 1 | `main-screen-minimap` |
| `musician` | Musician | window | 4 | 3 |
| `panel-chat` | Chat Panel | panel | 29 | 10 |
| `panel-group` | Group Panel | panel | 19 | 5 |
| `panel-help` | Help Panel | panel | 5 | 5 |
| `panel-inventory` | Inventory Panel | panel | 9 | 5 |
| `panel-news` | News Panel | panel | 6 | 5 |
| `panel-playerlist` | Player List Panel | panel | 10 | 8 |
| `panel-settings` | Settings Panel | panel | 21 | 11 |
| `panel-skills` | Skills Panel | panel | 13 | 7 |
| `panel-spells` | Spells Panel | panel | 37 | 6 |
| `panel-status` | Status Panel | panel | 29 | 2 |
| `paperdoll` | Paperdoll | window | 40 | 4 |
| `password-grid` | Password Grid | screen | 27 | 3 |
| `player-menu` | Player Menu | popup | 18 | 9 |
| `quest` | Quest Book | window | 23 | 9 |
| `report` | Help Report | window | 11 | 6 |
| `shop` | Shop | window | 27 | 11 |
| `social` | Friends and Ignore | window | 12 | 8 |
| `stat` | Experience | window | 8 | 2 |
| `status-icons` | Status Icons | overlay | 2 | `main-screen-base`, `main-screen-bar-texts`, `main-screen-corner-hover` |
| `trade` | Trade | window | 21 | 9 |
<!-- coverage:028-screens-end -->

Screens with no recording:

- `fps` (0.0.28): checked against the code: `client/game/TMainForm.cpp:85` initialises `show_frame_rate = false`, `client/game/TMainForm.cpp:3281-3303` draws the overlay only when it is true, and no client or driver state turns it on.

### 0.0.28 all element keys

Every merged 0.0.28 element id is listed under its screen; the test verifies no key is missing or unknown.

<!-- coverage:028-elements -->
- `account-name-grid`: `background`, `artwork`, `lower-panel`, `create-account`, `play`, `credits`, `exit`, `account-name`, `continue`, `cancel`
- `actor-overlays`: `name-labels`, `name-label-text`, `health-bars`, `health-shadow`, `health-frame`, `health-fill`, `damage-numbers`, `speech-balloons`, `emotes`, `emote-face`
- `amount-box`: `background`, `title`, `amount-title`, `prompt`, `amount-edit`, `amount-text-over`, `slider`, `ok`, `cancel`
- `bank`: `background`, `balance-label`, `deposit-highlight`, `withdraw-highlight`, `upgrade-highlight`, `icon-deposit`, `icon-withdraw`, `icon-upgrade`, `deposit-title`, `deposit-detail`, `withdraw-title`, `withdraw-detail`, `upgrade-title`, `upgrade-detail`, `deposit-row`, `withdraw-row`, `upgrade-row`, `gold-drop-tail`, `close`
- `barber`: `background`, `row-0-highlight`, `row-1-highlight`, `row-2-highlight`, `icon-style`, `icon-color`, `icon-buy`, `change-style-title`, `current-style`, `change-color-title`, `current-color`, `buy-title`, `price`, `row-style`, `row-color`, `row-buy`, `preview-figure`, `preview-click`, `close`
- `book`: `background`, `player-name`, `home-name`, `class-name`, `partner-name`, `title`, `guild-name`, `guild-rank-name`, `status-icon`, `scrollbar-track`, `scrollbar`, `lines`, `line-bullet`, `line-text`, `close`
- `bottom-hud`: `tab-inventory`, `tab-minimap`, `tab-spells`, `tab-skills`, `tab-chat`, `tab-status`, `tab-playerlist`, `tab-group`, `tab-unused`, `tab-settings`, `tab-help`, `friends-button`, `ignore-button`, `status-line-background`, `status-line-text`, `clock-background`, `clock-text`, `chat-input-background`, `chat-mode-icon`, `chat-input`
- `change-password`: `background`, `ok`, `cancel`, `account-name`, `old-password`, `new-password`, `confirm-password`
- `character-select`: `background`, `slot-frame-1`, `slot-frame-2`, `slot-frame-3`, `artwork`, `corner-close`, `change-password`, `new-character`, `login-1`, `login-2`, `login-3`, `delete-1`, `delete-2`, `delete-3`, `badge-1`, `badge-2`, `badge-3`, `figure-1`, `figure-2`, `figure-3`, `name-1`, `number-1`, `name-2`, `number-2`, `name-3`, `number-3`
- `chest`: `background`, `items`, `row-highlight`, `slot`, `item-picture`, `item-name`, `item-amount`, `drop-area`, `close`
- `create-account`: `background`, `label-account-name`, `label-password`, `label-confirm-password`, `label-detail-a`, `label-detail-b`, `label-email`, `artwork`, `at-sign`, `account-name`, `password`, `confirm-password`, `detail-a`, `detail-b`, `email`, `corner-close`, `create`, `cancel`
- `create-character`: `background`, `gender`, `gender-arrow`, `hair-style`, `hair-style-arrow`, `hair-color`, `hair-color-arrow`, `skin`, `skin-arrow`, `preview`, `name`, `ok`, `cancel`, `preview-rotate`
- `credits`: `background`, `artwork`, `create-account`, `play`, `credits`, `exit`, `credit-lines`
- `dialog`: `background`, `title`, `quest-list-title`, `lines`, `row-highlight`, `line-text`, `line-right`, `link-area`, `quest-names`, `quest-highlight`, `quest-name`, `quest-area`, `quest-list-mark`, `quest-list-mark-hit`, `scrollbar-talk`, `scrollbar-quests`, `previous`, `previous-hidden`, `next`
- `drag`: `drag-item`, `drag-spell`, `drag-skill`
- `fps`: `frame-rate`
- `guild`: `background`, `title`, `menu-highlight`, `main-icon-info`, `main-icon-membership`, `main-icon-manage`, `main-icon-bank`, `main-info-title`, `main-info-detail`, `main-membership-title`, `main-membership-detail`, `main-manage-title`, `main-manage-detail`, `main-bank-title`, `main-bank-detail`, `main-row-info`, `main-row-membership`, `main-row-manage`, `main-row-bank`, `membership-icon-join`, `membership-icon-leave`, `membership-icon-create`, `membership-join-title`, `membership-join-detail`, `membership-leave-title`, `membership-leave-detail`, `membership-create-title`, `membership-create-detail`, `membership-row-join`, `membership-row-leave`, `membership-row-create`, `manage-icon-modify`, `manage-icon-ranks`, `manage-icon-assign`, `manage-icon-remove`, `manage-icon-disband`, `manage-modify-title`, `manage-modify-detail`, `manage-ranks-title`, `manage-ranks-detail`, `manage-assign-title`, `manage-assign-detail`, `manage-remove-title`, `manage-remove-detail`, `manage-disband-title`, `manage-disband-detail`, `manage-row-modify`, `manage-row-ranks`, `manage-row-assign`, `manage-row-remove`, `manage-row-disband`, `lookup-icon-info`, `lookup-icon-members`, `lookup-info-title`, `lookup-info-detail`, `lookup-members-title`, `lookup-members-detail`, `lookup-row-info`, `lookup-row-members`, `lines`, `row-highlight`, `line-text`, `line-rank`, `link-join`, `link-leave`, `link-create`, `link-description`, `link-remove-member`, `link-disband`, `link-bank`, `link-rank`, `link-info-noop`, `link-members-noop`, `scrollbar`, `close`, `back`
- `hud`: `stats-button`, `quest-button`, `bars-frame`, `health-bar`, `mana-bar`, `stamina-bar`, `experience-bar`, `health-text-box`, `mana-text-box`, `stamina-text-box`, `experience-text-box`, `health-text`, `mana-text`, `stamina-text`, `experience-text`, `corner-button`
- `inn`: `background`, `title`, `menu-highlight`, `menu-icon-citizenship`, `menu-icon-sleep`, `menu-citizenship-title`, `menu-citizenship-detail`, `menu-sleep-title`, `menu-sleep-detail`, `menu-row-citizenship`, `menu-row-sleep`, `citizenship-icon-sign-up`, `citizenship-icon-unsubscribe`, `citizenship-sign-up-title`, `citizenship-sign-up-detail`, `citizenship-unsubscribe-title`, `citizenship-unsubscribe-detail`, `citizenship-row-sign-up`, `citizenship-row-unsubscribe`, `lines`, `row-highlight`, `line-text`, `link-sign-up`, `link-unsubscribe`, `scrollbar`, `close`, `back`
- `input-box`: `background`, `prompt-line-1`, `prompt-line-2`, `edit`, `input-text-over`, `ok`, `cancel`
- `input-form`: `body`, `scrollbar-background`, `footer`, `scrollbar`, `title`, `caption`, `rows`, `row-label`, `edit-1`, `edit-2`, `edit-3`, `edit-4`, `edit-5`, `edit-text-1`, `edit-text-2`, `edit-text-3`, `edit-text-4`, `edit-text-5`, `ok`, `cancel`
- `intro`: `clear-screen`, `logo`
- `inventory-tooltip`: `background`, `text`
- `jukebox`: `background`, `row-0-highlight`, `row-1-highlight`, `browse-icon`, `play-icon`, `row-song`, `row-play`, `status`, `browse-text`, `current-text`, `play-text`, `price-text`, `close`
- `large-message-box`: `background`, `title`, `line-1`, `line-2`, `line-3`, `line-4`, `line-5`, `line-6`, `right`, `left`
- `law`: `background`, `title`, `menu-highlight`, `menu-icon-services`, `menu-services-title`, `menu-services-detail`, `menu-row-services`, `services-icon-marriage`, `services-icon-divorce`, `services-marriage-title`, `services-marriage-detail`, `services-divorce-title`, `services-divorce-detail`, `services-row-marriage`, `services-row-divorce`, `lines`, `row-highlight`, `line-text`, `link-marriage`, `link-divorce`, `scrollbar`, `close`, `back`
- `learn`: `background`, `title`, `menu-row-0-highlight`, `menu-row-1-highlight`, `menu-row-2-highlight`, `menu-learn-icon`, `menu-forget-icon`, `menu-reset-icon`, `menu-learn-title`, `menu-learn-count`, `menu-forget-title`, `menu-forget-count`, `menu-reset-title`, `menu-reset-detail`, `menu-row-learn`, `menu-row-forget`, `menu-row-reset`, `skills`, `skill-highlight`, `skill-picture`, `skill-name`, `skill-requirements`, `skill-link-click`, `text`, `text-highlight`, `text-line`, `text-right`, `reset-link`, `scrollbar`, `close-menu`, `close`, `back`
- `locker`: `background`, `title`, `items`, `row-highlight`, `slot`, `item-picture`, `item-name`, `item-amount`, `drop-area`, `scrollbar`, `close`
- `login`: `background`, `artwork`, `lower-panel`, `create-account`, `play`, `credits`, `exit`, `account-name`, `password`, `log-in`, `cancel`
- `main`: `background`, `map-view`, `path-marker`, `tile-cursor`, `loading-fill`, `loading-box`, `loading-text`, `loading-wait-text`, `timed-text`, `view-frame-corner`, `view-frame-left`, `view-frame-top`
- `main-menu`: `background`, `artwork`, `create-account`, `play`, `credits`, `exit`, `version`
- `memo`: `background`, `title`, `lines`, `row-highlight`, `line-name`, `line-value`, `scrollbar`, `close`
- `menu-loading`: `spinner`, `status`, `tip`
- `menu-message-box`: `background`, `title`, `line-1`, `progress-track`, `progress-fill`, `picture`, `close`, `confirm`
- `menu-text-window`: `background`, `lines`, `line-text`, `scrollbar`, `ok`
- `message-board`: `background`, `list-title`, `post-author`, `posts`, `row-highlight-left`, `row-highlight-right`, `post-row-author`, `post-row-subject`, `post-area`, `header-hit`, `subject-edit`, `body-edit`, `action-new-post`, `action-delete-post`, `action-submit-post`, `close`, `scrollbar-list`, `scrollbar-post`
- `message-box`: `background`, `title`, `line-1`, `line-2`, `right`, `left`
- `minimap`: `full-map`
- `musician`: `background`, `notes`, `note-hover`, `close`
- `panel-chat`: `background`, `lines`, `line-icon`, `line-text`, `tab-strip`, `private1-tab`, `private2-tab`, `local-tab`, `global-tab`, `group-tab`, `system-tab`, `auto-scroll`, `private1-label`, `private2-label`, `local-label`, `global-label`, `group-label`, `system-label`, `private1-click`, `private1-close`, `private2-click`, `private2-close`, `local-click`, `global-click`, `group-click`, `system-click`, `auto-scroll-click`, `message-sender-link`, `scroll`
- `panel-group`: `background`, `count`, `list`, `leader-icon`, `member-name`, `member-level`, `member-hp-label`, `remove-icon`, `remove-action`, `member-health`, `health-outline-top`, `health-outline-bottom`, `health-outline-left`, `health-outline-right`, `health-outline-corner-top-left`, `health-outline-corner-top-right`, `health-outline-corner-bottom-left`, `health-outline-corner-bottom-right`, `scroll`
- `panel-help`: `background`, `list`, `line-icon`, `line-text`, `scroll`
- `panel-inventory`: `background`, `highlights`, `slot-highlight`, `grid`, `item-picture`, `weight`, `paperdoll-button`, `drop-button`, `junk-button`
- `panel-news`: `background`, `list`, `line-icon`, `line-text`, `scroll`, `scroll-hint`
- `panel-playerlist`: `background`, `count`, `filter`, `list`, `row-icon`, `row-name`, `row-second`, `row-guild`, `row-class`, `scroll`
- `panel-settings`: `background`, `sound-switch`, `music-switch`, `keyboard-switch`, `language-switch`, `private-switch`, `balloons-switch`, `shadows-switch`, `filter-switch`, `log-switch`, `requests-switch`, `sound-text`, `music-text`, `keyboard-text`, `language-text`, `private-text`, `balloons-text`, `shadows-text`, `filter-text`, `log-text`, `requests-text`
- `panel-skills`: `background`, `grid`, `slot-frame`, `slot-icon`, `slot-level`, `selected-icon`, `selected-name`, `selected-level`, `level-zero`, `skill-points`, `raise-button-one`, `raise-button-two`, `scroll`
- `panel-spells`: `background`, `grid`, `slot-frame`, `slot-icon`, `slot-level`, `selected-icon`, `selected-name`, `selected-level`, `level-zero`, `skill-points`, `raise-button-one`, `raise-button-two`, `slot-label-0`, `slot-label-1`, `slot-label-2`, `slot-label-3`, `slot-label-4`, `slot-label-5`, `slot-label-6`, `slot-label-7`, `slot-label-8`, `slot-label-9`, `slot-label-10`, `slot-label-11`, `slot-label-12`, `slot-label-13`, `slot-label-14`, `slot-label-15`, `slot-label-8-top`, `slot-label-9-top`, `slot-label-10-top`, `slot-label-11-top`, `slot-label-12-top`, `slot-label-13-top`, `slot-label-14-top`, `slot-label-15-top`, `scroll`
- `panel-status`: `background`, `strength`, `intelligence`, `wisdom`, `agility`, `constitution`, `charisma`, `health`, `mana`, `damage`, `hitrate`, `armor`, `dodge`, `character-name`, `guild-name`, `weight`, `stat-points`, `skill-points`, `gold`, `experience`, `experience-next`, `karma`, `level`, `raise-str`, `raise-int`, `raise-wis`, `raise-agi`, `raise-con`, `raise-cha`
- `paperdoll`: `background`, `small-icon`, `weapon-picture`, `armor-picture`, `shield-picture`, `head-picture`, `necklace-picture`, `gloves-picture`, `boots-picture`, `belt-picture`, `ring1-picture`, `ring2-picture`, `armlet1-picture`, `armlet2-picture`, `bracer1-picture`, `bracer2-picture`, `accessory-picture`, `close`, `player-name`, `home-name`, `class-name`, `partner-name`, `title`, `guild-name`, `guild-rank-name`, `head-slot`, `necklace-slot`, `weapon-slot`, `armor-slot`, `shield-slot`, `gloves-slot`, `belt-slot`, `ring1-slot`, `ring2-slot`, `boots-slot`, `armlet1-slot`, `armlet2-slot`, `bracer1-slot`, `bracer2-slot`, `accessory-slot`
- `password-grid`: `background`, `artwork`, `upper-panel`, `create-account`, `play`, `credits`, `exit`, `account-name`, `password-shown`, `cursor-key`, `key-up-lit`, `key-left-lit`, `key-down-lit`, `key-right-lit`, `key-select-lit`, `key-space-lit`, `key-delete-lit`, `keypad-info`, `key-up`, `key-left`, `key-down`, `key-right`, `key-space`, `key-select`, `key-delete`, `log-in`, `cancel`
- `player-menu`: `shadow`, `background`, `highlight-0`, `highlight-1`, `highlight-2`, `highlight-3`, `highlight-4`, `highlight-5`, `highlight-6`, `highlight-7`, `option-0`, `option-1`, `option-2`, `option-3`, `option-4`, `option-5`, `option-6`, `option-7`
- `quest`: `background`, `title`, `lines`, `row-highlight-left`, `row-highlight-right`, `quest-bullet`, `quest-name`, `step-icon`, `quest-detail`, `quest-end-icon`, `quest-progress`, `empty-progress`, `history-lines`, `history-highlight-left`, `history-highlight-right`, `history-bullet`, `history-name`, `history-end-icon`, `history-state`, `scrollbar-progress`, `scrollbar-history`, `history-button`, `close`
- `report`: `background`, `title`, `lines`, `row-highlight`, `line-text`, `line-value`, `link-web`, `link-report-player`, `link-question`, `scrollbar`, `close`
- `shop`: `background`, `title`, `menu-row-0-highlight`, `menu-row-1-highlight`, `menu-row-2-highlight`, `menu-buy-icon`, `menu-sell-icon`, `menu-craft-icon`, `menu-buy-title`, `menu-buy-count`, `menu-sell-title`, `menu-sell-count`, `menu-craft-title`, `menu-craft-count`, `menu-buy-row`, `menu-sell-row`, `menu-craft-row`, `items`, `row-highlight`, `slot`, `item-picture`, `item-name`, `item-price`, `scrollbar`, `close-menu`, `close`, `back`
- `social`: `background`, `title`, `friends`, `friends-highlight`, `friend-name`, `ignored`, `ignored-highlight`, `ignored-name`, `scrollbar-friends`, `scrollbar-ignored`, `add`, `close`
- `stat`: `background`, `title`, `metrics`, `bullet`, `bullet-second`, `row-label`, `row-value`, `close`
- `status-icons`: `icons`, `status-icon`
- `trade`: `background`, `partner-name`, `partner-status`, `own-name`, `own-status`, `partner-items`, `partner-slot`, `partner-picture`, `partner-item-name`, `partner-amount`, `own-items`, `own-highlight`, `own-slot`, `own-picture`, `own-item-name`, `own-amount`, `own-drop`, `partner-scrollbar`, `own-scrollbar`, `agree`, `cancel`
<!-- coverage:028-elements-end -->

### 0.0.28 element sources

Every 0.0.28 element `source` is listed with its exact value key.

<!-- coverage:028-sources -->
| Element | Source |
|---|---|
| `actor-overlays.emotes` | `actor.emotes` |
| `actor-overlays.health-bars` | `actor.health_bars` |
| `actor-overlays.name-labels` | `actor.name_labels` |
| `book.lines` | `book.lines` |
| `chest.items` | `chest.items` |
| `dialog.lines` | `dialog.lines` |
| `dialog.quest-names` | `dialog.quest_names` |
| `guild.lines` | `guild.lines` |
| `inn.lines` | `inn.lines` |
| `input-form.rows` | `form.rows` |
| `law.lines` | `law.lines` |
| `learn.skills` | `learn.skill_list` |
| `learn.text` | `learn.text_lines` |
| `locker.items` | `locker.items` |
| `memo.lines` | `memo.lines` |
| `menu-text-window.lines` | `menu.text_lines` |
| `message-board.posts` | `message-board.posts` |
| `musician.notes` | `musician.notes` |
| `panel-chat.lines` | `chat.lines` |
| `panel-group.list` | `group.members` |
| `panel-help.list` | `help.lines` |
| `panel-inventory.grid` | `inventory.items` |
| `panel-inventory.highlights` | `inventory.highlights` |
| `panel-news.list` | `news.lines` |
| `panel-playerlist.list` | `playerlist.shown` |
| `panel-skills.grid` | `skills.slots` |
| `panel-spells.grid` | `spells.slots` |
| `quest.history-lines` | `quest.history_lines` |
| `quest.lines` | `quest.lines` |
| `report.lines` | `report.lines` |
| `shop.items` | `shop.items` |
| `social.friends` | `social.friends` |
| `social.ignored` | `social.ignored` |
| `stat.metrics` | `stat.metrics` |
| `status-icons.icons` | `status.icons` |
| `trade.own-items` | `trade.own_items` |
| `trade.partner-items` | `trade.partner_items` |
<!-- coverage:028-sources-end -->

### 0.0.28 specials

Every special used by the merged 0.0.28 data is listed with its elements.

<!-- coverage:028-specials -->
| Special | Elements using it | Purpose |
|---|---|---|
| `credits-scroll` | `credits.credit-lines` | scroll credits text lines with colours |
| `damage-number` | `actor-overlays.damage-numbers` | draw damage/miss number frame by style and value |
| `map-view` | `main.map-view` | reserve the map view clip; client map scene is not modelled |
| `minimap` | `minimap.full-map` | draw the small/full minimap from the map surface |
| `speech-balloon` | `actor-overlays.speech-balloons` | draw a speech balloon with its text surface/outline |
<!-- coverage:028-specials-end -->

### 0.0.28 messages (150 keys)

The merged 0.0.28 message catalogue (8 categories) after applying `removed.toml`. The test requires every merged key here and rejects unknown keys.

<!-- coverage:028-messages -->
| Message key | Category | Trigger |
|---|---|---|
| `arena.spot-warning` | warning | map |
| `attack.no-arrows` | warning | map |
| `bank.cannot-deposit` | warning | click |
| `bank.cannot-withdraw` | warning | click |
| `chat.bad-private` | warning | key |
| `chat.empty-message` | warning | key |
| `chat.global-rate-limit` | warning | key |
| `chat.muted` | action | server |
| `chat.rate-limit` | warning | key |
| `chat.restricted-global` | warning | key |
| `chest.broken` | warning | server |
| `chest.full` | warning | server |
| `chest.locked` | warning | map |
| `chest.locked-server` | warning | server |
| `chest.opened` | action | server |
| `combat.unable-to-attack` | warning | server |
| `container.cannot-pick` | information | click |
| `container.too-heavy` | warning | click |
| `door.locked` | warning | map |
| `door.locked-server` | warning | server |
| `equipment.armor-wrong-gender` | information | click |
| `equipment.slot-occupied` | information | click |
| `experience.gained` | information | server |
| `hud.chat-hover` | button | hover |
| `hud.exit-hover` | button | hover |
| `hud.friends-hover` | button | hover |
| `hud.group-hover` | button | hover |
| `hud.help-hover` | button | hover |
| `hud.hotkeys-hover` | button | hover |
| `hud.ignore-hover` | button | hover |
| `hud.inventory-hover` | button | hover |
| `hud.minimap-hover` | button | hover |
| `hud.playerlist-hover` | button | hover |
| `hud.settings-hover` | button | hover |
| `hud.skills-hover` | button | hover |
| `hud.spells-hover` | button | hover |
| `hud.status-hover` | button | hover |
| `inventory.cannot-remove` | warning | click |
| `inventory.class-required` | information | click |
| `inventory.drop-button-hover` | button | hover |
| `inventory.item-hover` | item | hover |
| `inventory.junk-button-hover` | button | hover |
| `inventory.level-required` | information | click |
| `inventory.no-gold` | information | click |
| `inventory.no-space` | warning | click |
| `inventory.paperdoll-hover` | button | hover |
| `inventory.stats-required` | information | click |
| `inventory.teleport-refused-action` | action | click |
| `item.dropped` | information | server |
| `item.drunk` | warning | server |
| `item.junked` | information | server |
| `item.picked-up` | information | server |
| `item.pickup-no-room` | information | map |
| `item.pickup-protected` | information | map |
| `item.pickup-protected-by` | information | map |
| `item.pickup-too-heavy` | warning | map |
| `item.protected-server` | information | server |
| `jukebox.viewed` | information | server |
| `learn.row-hover` | information | hover |
| `locker.capacity-upgraded` | information | server |
| `locker.full` | warning | server |
| `locker.opened` | action | server |
| `map.drop-out-of-range` | warning | map |
| `message-board.opened` | action | server |
| `minimap.no-map` | warning | click |
| `npc.name-click` | npc | map |
| `panel.chat-opened` | action | click |
| `panel.help-opened` | action | click |
| `panel.playerlist-opened` | action | server |
| `panel.status-opened` | action | click |
| `paperdoll.cannot-equip` | information | click |
| `paperdoll.drop-class-required` | information | click |
| `paperdoll.open-inventory-first` | warning | click |
| `paperdoll.slot-armlet` | information | hover |
| `paperdoll.slot-armor` | information | hover |
| `paperdoll.slot-belt` | information | hover |
| `paperdoll.slot-boots` | information | hover |
| `paperdoll.slot-bracer` | information | hover |
| `paperdoll.slot-gloves` | information | hover |
| `paperdoll.slot-hat` | information | hover |
| `paperdoll.slot-miscellaneous` | information | hover |
| `paperdoll.slot-necklace` | information | hover |
| `paperdoll.slot-ring` | information | hover |
| `paperdoll.slot-shield` | information | hover |
| `paperdoll.slot-weapon` | information | hover |
| `party.already-in-yours` | warning | click |
| `party.full` | warning | server |
| `party.invite-cooldown` | action | click |
| `party.invited` | action | click |
| `party.join-cooldown` | warning | click |
| `party.join-requested` | action | click |
| `party.joined` | information | server |
| `party.member-joined` | information | server |
| `party.member-left` | information | server |
| `party.reply-already-in-another` | warning | server |
| `party.reply-already-in-yours` | warning | server |
| `player.book-opened` | action | click |
| `player.menu-opened` | action | click |
| `player.paperdoll-opened` | action | click |
| `server.action-rate-limit` | warning | server |
| `server.notice` | warning | server |
| `server.reboot` | warning | server |
| `server.welcome-notice` | warning | server |
| `settings.balloons-hover` | button | hover |
| `settings.filter-hover` | button | hover |
| `settings.keyboard-hover` | button | hover |
| `settings.language-hover` | button | hover |
| `settings.log-chat-hover` | button | hover |
| `settings.music-hover` | button | hover |
| `settings.private-messages-hover` | button | hover |
| `settings.requests-hover` | button | hover |
| `settings.shadows-hover` | button | hover |
| `settings.sound-hover` | button | hover |
| `shop.bought` | information | server |
| `shop.row-hover` | information | hover |
| `shop.sold` | information | server |
| `skills.row-hover-skill` | skill | hover |
| `skills.row-hover-spell` | spell | hover |
| `social.friend-added` | action | click |
| `social.friend-list-opened` | action | click |
| `social.friend-toggle` | action | click |
| `social.ignore-added` | action | click |
| `social.ignore-list-opened` | action | click |
| `social.ignore-toggle` | action | click |
| `spell.cannot-target-npc` | warning | map |
| `spells.group-required` | information | click |
| `spells.hotkey-empty` | warning | key |
| `spells.no-mana` | warning | click |
| `spells.no-stamina` | warning | click |
| `spells.row-hover-skill` | skill | hover |
| `spells.row-hover-spell` | spell | hover |
| `spells.selected-skill` | skill | click |
| `spells.selected-spell` | spell | click |
| `status.overweight` | warning | time |
| `time.idle-move` | button | time |
| `time.idle-warning` | button | time |
| `trade.aborted-click` | action | click |
| `trade.aborted-server` | action | server |
| `trade.accepted` | action | click |
| `trade.both-need-items` | warning | click |
| `trade.canceled` | action | click |
| `trade.offer-changed` | warning | server |
| `trade.opened` | action | server |
| `trade.partner-accepted` | action | server |
| `trade.partner-canceled` | action | server |
| `trade.request-cooldown` | action | click |
| `trade.requested` | action | click |
| `trade.too-heavy` | warning | click |
| `walk.blocked-player` | action | map |
| `warp.level-too-low` | warning | map |
<!-- coverage:028-messages-end -->

## 0.0.28 known gaps and reasons

- **Map scene and runtime generic tooltips:** the same as 0.3.29K; the map view is the `map-view` special and its pixels are masked in the pixel share, and the shared runtime tooltip surface is dynamic in operation matching but its frame pixels remain in the pixel share where recorded.
- **VCL edit RoundRect look:** solved by `[edit_look.rounded]` (the client draws `RoundRect`; the model reproduces the GDI scanline fill exactly); all 11 rounded-edit captures match.
- **Recorder coordinate and hover faults:** fixed in the round 4 recorder state fixes (0.0.28 message/large-message offsets and input-form `(155,32)` reset, plus quest/learn remembered rows); see `reference.md`.
- **0.0.28 survey doc count:** `docs/gui/client/0.0.28.md` draft mentions 451 values / 78 preset files; the committed overlay has 400 values after value additions and removals; the built data and gui-check are authoritative.
