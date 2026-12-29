# Talk, service and reading windows survey (windows-b)

Area: the quest book, quest dialog, memo, help report, guild master, inn, law, book, message board, social
(friend/ignore), captcha and visual document windows. Source root:
`/home/sorokya/Projects/EO/eo-verity/client/game-0.3.29k/` ("K" below). Everything here was read from K;
no Rust, build or game data is part of this task.

Delivered data in `crates/eostudio-core/presets/gui/`:

- `screens/quest.toml`, `dialog.toml`, `memo.toml`, `report.toml`, `guild.toml`, `inn.toml`, `law.toml`,
  `book.toml`, `message-board.toml`, `social.toml`, `captcha.toml`, `visual-doc.toml` — 12 screen files,
  245 elements (with 66 previews).
- `sprites.windows-b.toml` — the shared window scroll/arrow/thumb aliases, the narrow row highlight, the
  dialog/report/msgboard/book/visual-doc/captcha surfaces and the book scrollbar cut-outs.
- `values.windows-b.toml` — 72 value definitions with 42 list-field definitions; `actions.windows-b.toml` —
  87 actions.
- `theme.windows-b.toml` — the three styles used here that are not shared (`popup-caption-small`,
  `popup-small`, `captcha-warning`).
- Every screen has `[[preview]]` states: each page, an empty state and a long-list state where the screen
  has a list. The previews were checked by `gui-check.py` and by TOML loading; no screen was built.

Conventions:

- Rectangles are `[x, y, width, height]` on the 640x480 screen, relative to the screen/window origin.
  Inclusive client comparisons `x >= a && x <= b` became width `b - a + 1`; exclusive ones became
  `a + 1 .. b - 1`.
- `alpha` is the client's exact blend level passed to `ExtBlts::AlphaBlt` (`Gfx_alpha.cpp:2639-2656`,
  `dest + (source - dest) * alpha / 256`), not a percentage. Every row highlight in this area uses level 12;
  the captcha decoy uses level 180; the visual document arrows use levels 30, 60, 90, 120, 150.
- Hover pairs built from two different scroll-icon getters are sprite states in `sprites.windows-b.toml`
  (`window.scroll-up`, `window.scroll-down`, `book.scroll-up`, `book.scroll-down`). Single cut-outs reuse the
  menu task's shared keys (`game.button-*`, `game.icon-*`, `iface.list-icon-*`, `iface.small-icon-*`,
  `control.row-highlight`, `control.tall-row-highlight`, `menu.scroll-icon-*`).
- `sound` uses the menu names `click` (SfxSound_ButtonClick 2), `dialog-button-click`
  (SfxSound_DialogButtonClick 3) and `select` (SfxSound_Select 4). Other sounds are named in the text
  and in action descriptions with their SfxSound numbers from `Stringunit.h:509-580`.
- Screen layers follow the drawing order of `TMainForm.cpp:2386-3013`: quest 105, memo 135, dialog 140,
  report 145, guild 150, inn 155, law 160, book 240, captcha 255, visual-doc 260, message-board 295,
  social 300 (windows-a already owns stat 110, barber 120, chest 130, locker 170, shop 180, crafter 190,
  learn 200, jukebox 210, musician 220, bank 230, paperdoll 250, hotkeys 270, trade 280, amount 290,
  input-form 320, input-box 330, large-message-box 340, message-box 350).
- The click routines in nearly every window have no button filter for their scroll bars, drag tests and
  window buttons; right click therefore acts like left click except where noted (social rows). Double
  click is simply two clicks. No window in this area accepts dropped items.

## 0. RenderMainLoop's game-part `Draw*Window` functions

`grep -n 'Draw[A-Za-z]*Window()' TMainForm.cpp` in the game part (`2386-3013`) finds 24 `Draw*Window`
calls. Every one belongs either to this area or to the named areas; none is unowned:

| Call (TMainForm.cpp) | Window | Owner |
|---|---|---|
| 2462 `DrawQuestWindow` | quest book | **windows-b** (`quest`) |
| 2478 `DrawStatWindow` | experience window | windows-a (`stat`) |
| 2494 `DrawBarberWindow` | barber | windows-a (`barber`) |
| 2510 `DrawChestWindow` | chest | windows-a (`chest`) |
| 2526 `DrawMemoWindow` | memo | **windows-b** (`memo`) |
| 2542 `DrawDialogWindow` | quest dialog | **windows-b** (`dialog`) |
| 2558 `DrawReportWindow` | help report | **windows-b** (`report`) |
| 2574 `DrawGuildWindow` | guild master | **windows-b** (`guild`) |
| 2590 `DrawInnWindow` | inn | **windows-b** (`inn`) |
| 2606 `DrawLawWindow` | law | **windows-b** (`law`) |
| 2622 `DrawLockerWindow` | locker | windows-a (`locker`) |
| 2640 `DrawShopWindow` | shop | windows-a (`shop`) |
| 2658 `DrawCrafterWindow` | crafter | windows-a (`crafter`) |
| 2686 `DrawLearnWindow` | skill master | windows-a (`learn`) |
| 2704 `DrawJukeboxWindow` | jukebox | windows-a (`jukebox`) |
| 2720 `DrawMusicianWindow` | musician | windows-a (`musician`) |
| 2725 `DrawBankWindow` | bank | windows-a (`bank`) |
| 2741 `DrawBookWindow` | book | **windows-b** (`book`) |
| 2757 `DrawPaperdollWindow` | paperdoll | windows-a (`paperdoll`) |
| 2775 `DrawCaptchaWindow` | captcha | **windows-b** (`captcha`) |
| 2793 `DrawVisualDocWindow` | picture document | **windows-b** (`visual-doc`) |
| 2816 `DrawTradeWindow` | trade | windows-a (`trade`) |
| 2905 `DrawMsgBoardWindow` | message board | **windows-b** (`message-board`) |
| 2911 `DrawSocialWindow` | friends/ignore | **windows-b** (`social`) |

Other direct draws in `2386-3013`: `DrawFullMinimap`/`DrawMinimap`/`DrawNameLabel` (map/interface),
`popup`/`boss_bars`/`notification` draws (interface/map), the amount box direct blits (windows-a), the
`DrawListBox`/`DrawInputBox`/`DrawTextBox`/`DrawMessageBox` family (windows-a boxes), status bars/corner
button (interface). `DrawHotkeys` is windows-a; the right-click player menu is drawn directly by
`TMainForm.cpp:2449-2458` and already described by windows-a (`player-menu`). No unowned window exists.

## 1. Screens in words

### 1.1 Quest book (`quest`)
- Opens from the server's quest list reply `OP_QUEST AC_LIST` kind 1 (`Packetproces.cpp:4767-4776`), which calls
  `QuestController::Open` (`Ctrl_quests.cpp:219-240`): hides the message board (`is_visible=false`, line 221),
  creates/loads the message-board sheet (the quest window draws frame 0 of graphic 159,
  `Gfx_game.cpp:1430-1431`), sets the title to `Capitalize(player name) + "'s " + Quest Progress` (history:
  `Quest History`), clears lines, scroll and history flag, and loads the list with `LoadQuestList`
  (`Ctrl_quests.cpp:68-147`). The list is wrapped to 200 px (`Ctrl_quests.cpp:150-216`), sorted by the
  packed name/detail/numbers string, with icon kind folded: 3→1, 8/9→2, 10/11→3, other >3→0; progress text is
  `count / target` when either is non-zero, otherwise `n/a`. Kind 2 (`Packetproces.cpp:4777-4782`) loads the
  finished quest names into the history list while the window is open.
- Close: the Close button at `x+380,y+252` (picture `GetButtonRect(4,state)` 90x28; hover/click
  `x+380..470, y+253..279`) plays DialogButtonClick and calls `Close` (`Sys_mouse.cpp:2397-2405`), freeing the
  message-board graphics (`Ctrl_quests.cpp:243-248`). Escape closes it (`Animationprotector.cpp:562-566`), no
  sound. The window opens at `(77,16)`, size 484x290, and drags inside `x 10..146, y 8..19`
  (`Ctrl_quests.cpp:300-307`).
- Pages `progress` and `history`. The history button at `x+288,y+252` (picture `GetButtonRect(8/9,state)`, hover
  and click `x+288..378, y+253..279`) plays DialogButtonClick, requests the history once, switches page,
  changes the title and resets the scroll (`Sys_mouse.cpp:2364-2396`, `Ctrl_quests.cpp:466-471`). It is drawn
  as button row 8 on progress and row 9 on history (`Gfx_game.cpp:2434-2444`).
- Lists: 12 rows at 16 px; progress has a bullet (`GetListIconRect(0,0)` at x+22), text at x+42, step icon at
  x+167 (`GetListIconRect(0,icon_type+1)`), detail text at x+187, end icon at x+352
  (`GetListIconRect(1,0)`) and progress text at x+372 (`Gfx_game.cpp:1443-1468,3321-3347`). Empty progress
  shows `YouDidNotStart` at x+24,y+48. History rows have bullet `GetListIconRect(0,5)` at x+22, text at x+42,
  end icon at x+290 and `QuestCompleted` at x+310 (`Gfx_game.cpp:1470-1492,3357-3377`). Hover row highlight is two
  215x16 `narrow_row_highlight_rect` copies at x+16 and x+231, level 12 (`Gfx_game.cpp:1432-1442`); hover rows
  use `x+10..449,y+43..243`, 16-px rows (`Ctrl_quests.cpp:310-327`).
- Scroll bar at `x+449`: up picture y+44, down y+228 (16x15, hover+1 icon), thumb y+offset+60; clicks/hover
  are 16x16 at `x+449..464, y+44..59` and `y+228..243`; thumb click `y+offset+58..73`; track travel 152
  (`Ctrl_quests.cpp:261-290,357-453`). It scrolls one line; the controller has no `Tick` method and is not in
  the wheel handler (`TMainForm.cpp:1369-1405`, `Sys_mouse.cpp:4613-4759`), so held arrows and the wheel do
  nothing. Max top line = lines − 12.
- Limits: 12 visible rows, 200 px wrap; no maximum list length. Sounds: DialogButtonClick buttons; no sound
  on scroll. No right-click distinction; no double click; no drops.

### 1.2 Quest dialog (`dialog`)
- Opens on `OP_QUEST AC_TALK` (`Packetproces.cpp:4711-4766`): the header gives choice count, echo values,
  quest and session ids; choices fill `quest_names`/`quest_ids`; `has_quest_list = choice_count >= 2`;
  pages and links fill the dialog lists; `Open(first_quest_name)` sets `(49,115)`, 284x190, loads interface
  graphic 167 (`Ctrl_dialog.cpp:205-223`, `Gfxprotection.cpp:427-434`), and `ShowPage` builds page 0: previous
  button kind 1 (Cancel) on the first page, else row 5; next button kind 7 or row 4 (OK) on the last page;
  on the last page a blank line and one `*` link line per link text are added (`Ctrl_dialog.cpp:117-188`).
- Close: Escape (`Animationprotector.cpp:537-540`) or Close/Cancel (`Ctrl_dialog.cpp:226-231`, frees dialog
  graphics). The left button is row 1 on the first page (`dialog.close`, dialog sound) and row 5 otherwise
  (`dialog.previous`, select sound); the right button is row 7 while pages remain (`dialog.next`, select),
  row 4 on the last page (`dialog.finish`, sends quest dialog OK and closes, dialog sound), and row 1 Cancel on
  the quest list (`dialog.close`, dialog sound) (`Gfx_game.cpp:2573-2597`, `Sys_mouse.cpp:2182-2229`).
  Pictures are 90x28 at x+89/x+183,y+152; hover and click are `x+89..169`/`x+183..273, y+153..179`
  (`Ctrl_dialog.cpp:383-408`).
- Pages `talk` and `quest-list`. The top-right mark at `x+251,y+16` (picture 16x15 from control sheet rect
  `303,242..319,257`, `Gfx_game.cpp:1227-1236`) is drawn only when `has_quest_list`; clicking
  `x+252..269, y+14..28` plays ButtonClick, toggles the list, and resets hover and scroll (`Ctrl_dialog.cpp:273-284`).
  The click stays active even when the mark is not drawn (`has_quest_list` false), and on the quest list the
  hidden previous button's click area remains active (`Sys_mouse.cpp:2186-2203`, see §3).
- Dialog lines: 6 rows of 16 px at x+22,y+48; right values end at x+242; link lines strip a leading `*`, are
  underlined and coloured `dialog-link` (never hover-coloured in the dialog text, `Gfx_game.cpp:3677-3747`).
  Link click (`Ctrl_dialog.cpp:285-301`) uses `line = top_line + (y-window-47)/16` inside
  `x+17..252, y+43..143`, plays ButtonClick, sends the matching link id and closes. Quest list rows are the
  same 6 rows; click plays ButtonClick and requests that quest's dialog unless it is the current quest (then it
  returns to its dialog without sound), with a 16-tick request cooldown (`Ctrl_dialog.cpp:302-320`).
- Scroll bar at `x+252`: up y+44, down y+128, thumb y+offset+60 (travel 52, `Ctrl_dialog.h:10`), same 16x16
  click/hover boxes as the other windows; arrows repeat after 4 timer ticks and the wheel scrolls
  (`TMainForm.cpp:1387`, `Ctrl_dialog.cpp:234-247`, `Sys_mouse.cpp:4629/4701`). Top line max = lines − 6.
- Drag: any click in `x 0..284, y 0..190` not on a grabbed thumb starts dragging (`Ctrl_dialog.cpp:334-339`),
  clamped to `x 10..346, y 8..119` (lines 351-358).
- Limits: 6 visible lines, 200 px wrap, at most 10 links (`DIALOG_MAX_LINKS`, `Ctrl_dialog.h:8`), pages
  unbounded. Sounds: Select on page changes, ButtonClick on links/list/mark, DialogButtonClick on close/finish.
  Right click acts like left; no double click; no drops.

### 1.3 Memo (`memo`)
- Opens from three sources: admin memo `OP_ADMIN AC_NEW`/`AC_ADD` and `AC_PRIVATE` (character stats) and
  `AC_LIST` (inventory/items/bank) (`Packetproces.cpp:4534-4605`), admin item/npc extra lines
  (`4383-4513`), system notice `OP_SYSTEM AC_CONFIRM` (`4622-4640`), and chat commands `#item <name>` /
  `#npc <name>` (`Sys_keyboard.cpp:1044-1064`) through `ShowItem`/`ShowNpc` (`Ctrl_memo.cpp:249-369`).
  `Show` closes crafter, shop, locker, law, skill master, memo and inn (`Ctrl_memo.cpp:229-246`), loads the shop
  background (graphic 152, 284x290), resets scroll and shows at `(49,15)`, 284x290.
- Pages `text` (heading plus key/value lines), `item` and `npc` (same lines plus a 223x104 preview surface,
  with seven initial blank lines). Item page title `Item : <name>` (needs a name length ≥3); preview
  copies 220x99 of `chat_panel_surface` (never loaded, see §3) then centres the item picture at
  `(108-w/2, 50-h/2)` (`Ctrl_memo.cpp:249-289`). Npc page title `Npc : <name> - lvl <level>`, behaviour word
  from `BehaviourName`, preview cropped to at most 200x88 with height excess trimmed in 20-px steps for
  excess >50/100/150 (`Ctrl_memo.cpp:293-385`). Previews are blitted at x+23,y+52 with source top
  `16*top_line` and height `104-16*top_line`, only while top_line < 6 (`Gfx_game.cpp:1273-1285`).
- Lines: 12 rows at 16 px; text at x+22,y+48, value right-aligned to x+242 (`Gfx_game.cpp:3750-3783`);
  empty strings still take a row. Hover row is 232x16 at x+16,y+47+16*row, level 12
  (`Gfx_game.cpp:1287-1290`), but for item/npc pages it is hidden when `hovered_line <= 6 - top_line`
  (`Gfx_game.cpp:1272-1279`).
- Scroll bar identical geometry to the guild/report/inn/law windows (x+252; up +44, down +228, thumb
  +60+offset, hit boxes 16x16, thumb y+58..73; travel 152). Held arrows repeat after 4 timer ticks
  (`Ctrl_memo.cpp:403`, `TMainForm.cpp:1389`); the wheel scrolls (`Sys_mouse.cpp:4634/4706`).
- Close: Close button 90x28 at x+96,y+252, hover/click `x+92..182, y+253..279`, DialogButtonClick
  (`Sys_mouse.cpp:2231-2241`); Escape (`Animationprotector.cpp:542-545`); `Close` frees the shop graphics
  (`Ctrl_memo.cpp:395-400`). Window drag area `x 0..284,y 0..290`, clamped `x 10..346,y 8..19`
  (`Ctrl_memo.cpp:439-444`, `Tmainform.h:109-135`).
- Limits: 12 visible lines, 200 px wrap; no sound on open/close except DialogButtonClick on Close; no right
  click distinction; no double click; no drops.

### 1.4 Help report (`report`)
- Opened by `OpenHelpPanel` from the help panel/button (`Sys_mouse.cpp:5283-5308`): `Open(EndlessHelp)` clears
  the list, closes crafter/shop/locker/law/skill master/inn (`Ctrl_report.cpp:135-156`), loads interface
  graphic 164 (284x290) into the shop graphics surface (`Gfxprotection.cpp:437-450`), and adds five wrapped
  lines (ListWithHelpfullTopics, YouCanAlwaysAsk, IForgotMyPassword, IWantToReport, IWantToSpeak). Links are
  the lines that were added with a leading `*` (at most three, `REPORT_MAX_LINKS=3`, `Ctrl_report.h:9`).
- Close: Close 90x28 at x+96,y+252, hover/click `x+92..182, y+253..279`, DialogButtonClick; `Close` frees
  shop graphics (`Ctrl_report.cpp:159-164`, `Sys_mouse.cpp:2243-2255`); Escape
  (`Animationprotector.cpp:532-535`). Window at `(269,16)`, 284x290; drag clamped `x 10..346,y 8..19`.
- Lines: 12 rows at 16 px; text at x+22,y+48, right value right-aligned to x+242 (`Gfx_game.cpp:3630-3673`).
  Hover highlight 232x16 at x+16,y+47+16*row level 12 (`Gfx_game.cpp:1193-1197`). Link lines are underlined
  and coloured `dialog-link`/`dialog-link-over`; **bug**: the colour check reads `guild->hovered_row` instead
  of `report->hovered_line` (`Gfx_game.cpp:3652`), so report links never brighten; the data uses
  `item.hovered` for the intended state and §3 records the bug.
- Link clicks use `line = (y-window-47)/16 + top_line` inside `x+17..252, y+43..243` (`Ctrl_report.cpp:192-223`):
  first link plays Select and launches `http://www.endless-online.com/pwrecovery.html` (the literal is
  shifted down two per character at lines 198-203); second plays Select and opens the two-row Report Player
  input form (Name email 16, Reason printable 48, `Ctrl_report.cpp:208-216`); third plays Select and opens
  the help question input box (printable 48, lines 217-222).
- Scroll bar: x+252, up y+44, down y+228, thumb y+60+offset, travel 152, same 16x16 boxes/thumb offset; held
  arrows repeat after 4 ticks (`Ctrl_report.cpp:167`, `TMainForm.cpp:1391`); wheel scrolls
  (`Sys_mouse.cpp:4639/4711`). Max top line = lines − 12.
- Sounds: Select on link clicks, DialogButtonClick on Close. Right click acts as left; no double click;
  no drops.

### 1.5 Guild master (`guild`)
- Opens on `OP_GUILD AC_OPEN` (`Packetproces.cpp:3402-3406`) with title `GuildMaster` and session id;
  `Open` closes crafter/shop/locker/law/skill master/memo/inn, loads graphic 152 (284x290), resets to page
  `main` at `(49,15)` (`Ctrl_guild.cpp:51-72`). Close frees shop graphics (`Ctrl_guild.cpp:75-81`).
- Pages (`GuildPage`, `Ctrl_guild.h:10-26`): `main`, `membership`, `manage`, `lookup`, then text pages
  `join`, `leave`, `create`, `info`, `description`, `remove-member`, `disband`, `bank`, `rank`, `member-list`.
  Numeric 13/14 are not in the enum; pages 0..3 are menus (5/3/5/2 rows, 37-px pitch), pages >=4 are 12-row
  16-px text lists. Page 15 (`member-list`) has a rank-title column at x+142 (`Gfx_game.cpp:3620-3623`).
- Main menu (`Ctrl_guild.cpp:325-351`): row 0 Information/LearnMoreAboutGuilds → lookup; row 1
  Administration/JoinLeaveRegister → membership; row 2 Management/ModifyRankingDisband → manage; row 3
  BankAccount/DespositToGuildAccount → requests guild bank when in a guild, else NotInGuild box. Icons are
  control-sheet `GetIconRect(9..12)` at x+22,y+50/87/124/161. No sound on menu row switches.
- Membership (`Ctrl_guild.cpp:281-324`): row 0 JoinGuild/JoinExistingGuild → join page; row 1
  LeaveGuild/LeaveYourCurrentGuild → leave page; row 2 RegisterGuild/CreateYourOwnGuild → create page when
  not in a guild, otherwise AlreadyInGuild box. Icons 13/14/15.
- Manage (`Ctrl_guild.cpp:227-280`): requires in-guild and rank ≤1, else NotInGuild/RefusedRanking box;
  row 0 ModifyGuild/ChangeYourGuildDetails → request description; row 1 Ranking/ManageMemberRankings →
  request rank names (server opens the 9-row rank names form); row 2 Ranking/AssignRankToMember → rank
  page; row 3 RemoveMember/RemoveMemberFromGuild → remove-member page; row 4 Disband/DisbandYourGuild →
  disband page. Icons 16/17/17/18/19.
- Lookup (`Ctrl_guild.cpp:206-226`): row 0 GuildLookup/ViewGuildDetails → guild info input box (3 letters,
  upper case, no spaces); row 1 Memberlist/ViewGuildMembers → member list input box. Icons 15/15.
- Text pages: `ResetScroll`/`ClearText` give `link_line_index=0`; wrapped lines use 200 px, 12 visible,
  lines starting `*` are shown underlined; hover row is 232x16 at x+16,y+47+16*row, level 12; link colour
  brightens when `hovered_row == row` (`Gfx_game.cpp:3593-3626`). Clicking the line whose absolute index
  equals `link_line_index` inside `x+17..252,y+43..243` plays Select then acts (`Ctrl_guild.cpp:109-205`):
  `join` opens the join form (not in guild) or AlreadyInGuild; `leave` shows LeaveGuild OkCancel or NotInGuild;
  `create` opens the create form or AlreadyInGuild; `description` opens the description input box
  (letters/name case/no spaces/14); `remove-member` opens the name input box (alphanumeric 14); `disband` shows
  the DisbandGuild OkCancel box; `bank` checks carried gold ≥1000 and opens the guild deposit amount box
  (`AmountBoxKind_GuildDeposit`, item gold) or shows DepositMinimum; `rank` opens the member rank form
  (two rows: Name letters 14, Rank alphanumeric 1 numeric 1..9). `info` and `member-list` have no action but
  still play Select when line 0 is clicked (`link_line_index` stays 0, `Ctrl_guild.cpp:114-204`).
- Back button (`Sys_mouse.cpp:2155-2179`) plays DialogButtonClick, clears text and maps: menu pages→main,
  join/leave/create→membership, info/member-list→lookup, bank→main, description/remove-member/disband/rank→manage.
  Close is at x+96,y+252 on main and x+144,y+252 otherwise (picture 90x28 at y+252, hit 91x27 at y+253..279);
  Back is 90x28 at x+48,y+252 (hit 91x27). DialogButtonClick on both.
- Hover highlight: tall 232x36 at x+16,y+49+37*row on pages ≤3; text 232x16 at x+16,y+47+16*row on pages
  ≥4; level 12 (`Gfx_game.cpp:1099-1111`). Hover boxes are `x+17..252,y+43..243`; menu row height 37 with
  base y50 (row 0 also covers y44..49 because of C++ truncation toward zero), text rows 16 with base y47.
- Scroll bar at x+252 (up y+44, down y+228, thumb y+60+offset, 16x16 boxes, travel 152) is drawn on every
  page; it only changes rows on pages ≥4 (`Ctrl_guild.cpp:500-564`), though the thumb still moves on menu
  pages; held arrows repeat after 4 timer ticks (`TMainForm.cpp:1385`), wheel works on text pages
  (`Sys_mouse.cpp:4624/4696`). Drag clamped `x 10..346,y 8..19`.
- Server fills `description` (`Packetproces.cpp:3098-3104`), `bank` (`3069-3079`), `info`
  (`3137-3193`, up to 20 staff entries), `member-list` (`3116-3133`, up to 100 members) and result boxes
  (`3194-3330`). Limits: 5 menu rows on manage, 12 text lines, 200 px wrap, menu click y44..234, text scroll
  lines−12. No sounds on menu rows; DialogButtonClick on back/close; Select on link clicks. Right click same
  as left; no double click; no drops.

### 1.6 Inn (`inn`)
- Opens on `OP_INN AC_OPEN` (`Packetproces.cpp:2847-2859`) with request id, citizen flag, session id and
  three questions; `Open` closes crafter/shop/locker/skill master/guild/memo/law, loads graphic 152, resets
  page 0 at `(49,15)` (`Ctrl_inn.cpp:50-74`). Pages `menu` (0), `citizenship` (1), `sign-up` (6),
  `unsubscribe` (7); controller numbers 2..5 are never set (dead).
- Menu (`Ctrl_inn.cpp:173-187`): row 0 RegistrationService2/CitizenRegistrationService (icon 9) → citizenship;
  row 1 Sleep/FullHpRecovery (icon 22) → when `sleep_request_cooldown <= 0`, sets it to 20 and sends
  `RequestInnSleep`. Sleep price reply `OP_INN AC_REQUEST` (`Packetproces.cpp:2796-2802`) shows an OkCancel
  confirmation with title Sleep and body `GoodNightrestWillCost` + price + gold name; confirm reply
  (`2803-2819`) updates gold, plays DoorClose, closes the inn and shows timed text `"zzzz .."` for 40 ticks.
- Citizenship menu (`Ctrl_inn.cpp:151-172`): row 0 SignUp/BecomeCitizen (icon 23) → sign-up text page;
  row 1 Unsubscribe/GiveUpCitizenship (icon 24) → unsubscribe text page.
- Text pages: 12 rows at 16 px, text x+22,y+48; leading `*` lines underlined with hover colour; links are
  handled when absolute row equals `link_line_index` inside `x+17..252,y+43..243` (`Ctrl_inn.cpp:122-150`).
  Sign-up link plays Select; if `is_citizen` shows the RegistrationService2 / YouAreAlreadyCitizen box;
  otherwise opens the InnAnswer input box with prompt `"1. " + questions[0]`, email filter, 12 characters.
  The input box OK handling (`Sys_mouse.cpp:1366-1390`) stores a non-empty answer, asks questions 2 and 3
  (reopening the box with dialog click), sends the three answers after the third; an empty answer closes the
  box silently. Server replies `OP_INN AC_RESULT` (`Packetproces.cpp:2832-2846`) show
  RegistrationService2 / CongratulationsYouHaveBecome (+ Learn sound) or `N OfYourAnwersWere`; `AC_DELETE`
  (`2820-2831`) shows YouAreNotCitizen / YouAreNoLonger. Unsubscribe link plays Select, sends
  GiveUpCitizenship and sets page 0 immediately.
- Hover/highlight: menu pages tall 232x36 at x+16,y+49+37*row, text pages 232x16 at x+16,y+47+16*row,
  level 12; hover box x+17..252,y+43..243; base row 50 for menu (37 pitch) and 47 for text (16 pitch).
- Back/Close: Close at x+96,y+252 on menu, x+144,y+252 on other pages; Back at x+48,y+252; all 90x28
  pictures with 91x27 hits at y+253..279; DialogButtonClick. Back clears text and maps citizenship→menu,
  sign-up/unsubscribe→citizenship (`Sys_mouse.cpp:2318-2328`), close frees shop graphics. Window at
  `(49,15)`, 284x290, drag clamped `x 10..346,y 8..19`.
- Scroll bar at x+252 (up +44, down +228, thumb +60+offset, travel 152, 16x16 boxes) is drawn on every page
  but `DEFINE_DRAG_SCROLL_THUMB`/`SCROLL_UP`/`DOWN` only act when `page >= 4` (`Ctrl_trade.h:163-225`), so
  text pages scroll and menu/citizenship pages do not. Wheel scrolls text pages (`Sys_mouse.cpp:4668/4740`);
  held arrows repeat after 4 ticks (`Ctrl_inn.cpp:86-99`, `TMainForm.cpp:1395`). Sleep cooldown decrements in
  the same Tick. No sounds on menu row clicks; Select on links; DialogButtonClick back/close; DoorClose on
  sleep confirm; Learn on successful result. Limits: 12 text lines, 200 px wrap. Right click same as left;
  no double click; no drops.

### 1.7 Law (`law`)
- Opens on `OP_LAW AC_OPEN` (`Packetproces.cpp:2973-2977`) with request id; `Open` closes crafter/shop/
  locker/skill master/guild/memo, loads graphic 152, page 0 at `(49,15)` (`Ctrl_law.cpp:47-66`). Pages
  `menu` (0), `services` (1), `marriage` (6), `divorce` (7); 2..5 dead.
- Menu (`Ctrl_law.cpp:137-141`): only row 0 is clickable: RegistrationService/RequestMarriageOrDivorce
  (icon 9) → services. Services (`115-136`): row 0 Marriage/RequestWeddingApproval (icon 23) → marriage text
  page; row 1 Divorce/BreakUpWithPartner (icon 24) → divorce text page. The divorce branch does not call
  `ClearText()` (`Ctrl_law.cpp:127-135`) — if the list had content it is appended; see §3.
- Text pages: 12 rows, 16 px, x+22,y+48, wrapped 200 px, `*` links underlined and hover-coloured; link click
  when absolute row equals `link_line_index` inside `x+17..252,y+43..243` plays Select and opens
  `LawOption1` (prompt EnterNameOfPerson, alphanumeric 14) on marriage, `LawOption2` (prompt
  EnterNameOfPersonYou, alphanumeric 14) on divorce (`Ctrl_law.cpp:101-114`). The input box sends the request
  when the name is longer than 3 characters. Server `OP_LAW AC_RESULT` (`Packetproces.cpp:2914-2972`) shows
  AlreadyMarried/NotMarried/RegistrationComplete/NotEnoughGold/PartnerNotMatch/RegistrationBusy/Divorce boxes.
- Highlight: tall 232x36 x+16,y+49+37*row on pages ≤3, row highlight 232x16 x+16,y+47+16*row on text pages,
  level 12. Hover box x+17..252,y+43..243. Back/close same positions and sounds as inn; Back maps services→
  menu, marriage/divorce→services (`Sys_mouse.cpp:2281-2291`). Window 284x290 at `(49,15)`, drag clamped
  `x 10..346,y 8..19`.
- Scroll bar at x+252 (up +44, down +228, thumb +60+offset, travel 152) only acts on `page >= 4`; wheel
  scrolls text pages (`Sys_mouse.cpp:4668/4740`); held arrows repeat after 4 timer ticks
  (`Ctrl_law.cpp:78`, `TMainForm.cpp:1393`). Limits: 12 lines, 200 px wrap, 14-char names. No menu sound;
  Select links; DialogButtonClick back/close. Right click same as left; no double click; no drops.

### 1.8 Book (`book`)
- Opens on `OP_BOOK AC_RESULT` when not visible (`Packetproces.cpp:690-691`); `ParseBook`
  (`4901-4930`) reads six profile strings, a details token (player id, class id, frame row, admin level,
  icon kind) and every non-empty entry until an empty token, then calls `Open` (`Ctrl_book.cpp:33-52`) at
  `(120,16)`, 405x290. `partner_name` becomes empty when shorter than 4 characters (lines 49-51).
- Drawing: entire 405x290 surface (`book_surface` loaded once in `LoadGameGraphics` with graphic 169,
  `Gfxprotection.cpp:663`, `Gfx_game.cpp:2013-2075`). Seven profile lines are right-aligned to x+379 at
  y+37/83/105/127/172/194/216 (`DrawInfoLine`, `Gfx_game.cpp:4232-4238,4281-4286`). Status icon at
  x+241,y+262 is small icon 9; icon kind 4→12, 9→13, 5→14, 10→15, 6→10 (`Gfx_game.cpp:2023-2035`).
  List rows: up to 14 non-empty lines, bullet 15x15 `GetListIconRect(0,0)` at x+26,y+41+16*row, text at
  x+49, same y; blank lines are skipped without taking a row (`Gfx_game.cpp:2036-2050,4239-4254`).
- Scroll bar: track 19x238 from control sheet rect `303..322, 0..238` at x+188,y+33; up at x+190,y+35
  (icons 20 normal, 21 hover, 16x15), down at x+190,y+255 (icons 18 normal, 19 hover), thumb 16x15 at
  x+190,y+51+offset (icon 17) (`Gfx_game.cpp:2052-2074`); clicks: thumb x+190..204,y+offset+51..66,
  up x+190..205,y+35..50, down x+190..205,y+255..270; hover up/down same as click; thumb hover/drag calls
  DragScrollThumb when y in window+51..270. Travel 188 (`BOOK_THUMB_TRAVEL`, `Ctrl_book.h:6`); top line moves
  only when more than 14 lines; clamp test allows offset 188 (`Ctrl_book.cpp:156-208`). **No Tick and no
  wheel entry**, so held arrows never repeat and the wheel does nothing (`TMainForm.cpp:1369-1405`,
  `Sys_mouse.cpp:4613-4759`).
- Close: Close 90x28 `GetButtonRect(4,state)` at x+276,y+253; hover/click `x+277..367,y+254..281`; plays
  DialogButtonClick and sets `is_visible=false` directly (`Sys_mouse.cpp:1969-1979`); Escape calls
  `Close()` (`Animationprotector.cpp:477-481`), no sound. Drag: click `x 0..360,y 0..280` not on thumb starts
  dragging, clamped `x 10..223,y 8..19` (`Ctrl_book.cpp:61-113`). No hover row, no click on profile/list, no
  right-click distinction in controller, no double click, no drops, no sounds except close.
- Limits: 14 visible non-empty lines; info lines unbounded? single line each; no wrapping in the book lines;
  partner name <4 hidden. Background resource 169 in the supplied 0.0.28 data is 380x290 while the code
  blits 405x290 (`book_rect`, `Gfx_game.cpp:212-215,2020`); see §3.

### 1.9 Message board (`message-board`)
- Opens on `OP_MSGBOARD AC_OPEN` (`Packetproces.cpp:3410-3417`): resets scroll, clears and parses posts
  (`LoadPosts`, `Ctrl_msgboard.cpp:166-186`), calls `Open(-1)` (keeps the last board id when no new id):
  hides the quest window (`quests->is_visible=false`), creates/loads graphic 159 (484x580 sheet, two 484x290
  frames; `GetFrameRect`, `Gfx_msgboard.cpp:33-45`), page list, top 0, hides the amount edit, sets visible
  and shows status TownBoardIsNow. `AC_SET` fills a post body (`Packetproces.cpp:3419-3421`,
  `Ctrl_msgboard.cpp:135-163`). Window at `(77,16)`, 484x290, drag clamped `x 10..146,y 8..19`
  (`Ctrl_msgboard.cpp:365-372`).
- Pages `list` (view_mode 0), `read` (1), `write` (2). Background frame 0 on the list, frame 1 on read/write
  (`Gfx_game.cpp:1519-1521`).
- List page: title `TownBoard` at x+18,y+15; 12 rows at 16 px, author capitalized at x+22,y+48, subject at
  x+138 (`Gfx_game.cpp:3383-3415`). Hover box `x+17..467,y+43..243`, row 16 px; highlight is two 215x16
  narrow rects at x+16 and x+231, level 12 (`Gfx_game.cpp:1522-1532`, `Ctrl_msgboard.cpp:377-399`). Click
  test is the odd one: `x 0..282` and any y in the window, `row = top_line + (y-47)/16`; rows ≥ post count
  or negative do nothing; any other click inside that box opens `ReadPost(row)`, sets handled, resets
  top_line/thumb to 0 (`Ctrl_msgboard.cpp:265-287`). Because of truncation toward zero, y offsets 32..46 also
  open row 0 (our `header-hit` area). List scroll bar at x+449: up y+44, down y+228, thumb y+60+offset, travel
  152; exact boxes below.
- Read page: `ReadPost` (`Ctrl_msgboard.cpp:239-261`) calls `CreatePostEdits` (subject edit at
  x+144,y+43, 302x20, Email filter, max 32, no border/background, colour popup-edits; message edit at
  x+14,y+74, 431x170, max 1200, multiline, no border/background, colour popup-edits; focus subject; message
  starts with `LoadingMessage`, `Ctrl_msgboard.cpp:39-60`), makes both read-only, records current post
  fields, sets subject text, body text or requests the body from the server, sets pending scroll, page 1.
  Author is drawn capitalized at x+149,y+15 for read and write pages (`Gfx_game.cpp:3395-3398`). Writing:
  the list action button (x+284,y+252, picture button 6, hover/click `x+284..374,y+253..279`) checks that the
  player has fewer than 2 posts on the board; otherwise TooManyMessages box; on success plays ButtonClick,
  clears both edits, sets author to `PostingNewMessage`, empties subject/body, focuses subject, page write
  (`Sys_mouse.cpp:1600-1633`, `Ctrl_msgboard.cpp:201-224`). Submitting (button 4): if subject empty shows
  NoSubject box, if message empty shows NoMessage box (both boxes run if both empty); if both filled plays
  ButtonClick, makes edits read-only and `SubmitPost` (`Ctrl_msgboard.cpp:189-205`) inserts a local post at
  the top (next id from 50000), sends it, hides edits, resets scroll, page list (with the truncation bug in
  §3). Reading an admin's post draws delete button 3 at x+284,y+252; click plays ButtonClick, makes edits
  read-only and `DeletePost` (`Ctrl_msgboard.cpp:220-236`) removes it, sends delete, hides edits, page list.
  Close/back button 1 at x+380,y+252 (hover/click `x+380..470,y+253..279`) plays DialogButtonClick; on
  read/write it returns to list and removes edits, on list it frees graphics and closes; only on the list
  does it show the hidden amount edit again (`Sys_mouse.cpp:1676-1685`, `Ctrl_msgboard.cpp:88-102`).
- Scroll bars: list at x+449 with up y+44, down y+228, thumb y+60+offset, travel 152; read/write at x+449
  with up y+74, down y+228, thumb y+90+offset, travel 122. All hits: arrows 16x16 at x+449..464, thumb
  click 16x16 at y+offset+58..73 (list) or +88..103 (read/write) (`Ctrl_msgboard.cpp:292-343`); hover up on
  read/write is 1 px taller (y+73..89 vs click 74..89, lines 472 vs 302). Read/write scroll scrolls the body
  edit by lines and sets thumb 122*top/(lines-visible); list scrolls rows 152*top/(count-12); held arrows
  repeat after 4 timer ticks (`Ctrl_msgboard.cpp:105`, `TMainForm.cpp:1403`); wheel scrolls the list or body
  (`Sys_mouse.cpp:4683/4755`).
- Limits: 12 posts visible; subject 32; body 1200; at most 2 posts by one author when posting; body edit
  431x170. Sounds: ButtonClick on successful new/submit/admin delete, DialogButtonClick on close, no sound
  on failed validation. Right click opens posts (MouseDown accepts buttons 0 and 1); no double click; no
  drops. Drag starts on any click not handled anywhere on screen (`Ctrl_msgboard.cpp:346-354`, see §3).

### 1.10 Friends and ignore (`social`)
- Opens from the two bottom-panel buttons: friend list `click x598..615, y311..330`, ignore list
  `x616..633, y311..330` (`Sys_mouse.cpp:3488-3519`) when the window is closed; each plays ButtonClick,
  shows status FriendList/IgnoreList + UseRightMouseClick, clears online names, calls `OpenWindow`
  (`Ctrl_social.cpp:43-55`), sets title `Capitalize(player name) + "'s " + FriendList/IgnoreList`, list
  kind 0/1; the friend button requests online names (`RequestOnlineNames`). Friend/ignore lists are loaded
  from `config/ignore.ini`/`friends.ini` at login (`Packetproces.cpp:250-251`) by `LoadIgnoreList`/
  `LoadFriendList` (`Ctrl_social.cpp:71-118`, keeping names length 4..12), and saved in the destructor.
  Online names come from the server's online-name reply (`Packetproces.cpp:5213-5225`). Right-clicking a
  player in the map's player menu also toggles friend/ignore and shows a status line
  (`Sys_mouse.cpp:2891-2907`). Window at `(333,13)`, 284x290, uses graphic 152 (`Gfx_social.cpp`,
  `Gfxprotection.cpp:473-480`), drag clamped `x 10..346,y 8..19`.
- Pages `friends`, `ignored`. Title at x+22,y+17 is `<title> [count]` (`Gfx_game.cpp:3419-3432`). Twelve
  rows at 16 px, names capitalized at x+22,y+48+16*row (`Gfx_game.cpp:3433-3464`); friend rows are
  `dialog-link` or `dialog-link-over` when online, ignored rows stay `dialog`. Hover box
  `x+17..252,y+43..243`; row highlight 232x16 at x+16,y+47+16*row level 12 (`Ctrl_social.cpp:487-507`,
  `Gfx_game.cpp:1066-1069`).
- Mouse: `OnMouseClick` (`Ctrl_social.cpp:386-466`) accepts buttons 0/1 in rows: friends left click fills
  the chat edit with `"!" + name + " "` and marks it dirty (handled, no sound); friends right click
  `ToggleFriend` removes from ignore and toggles friend (sorted), resets scroll to top, no sound; ignored
  right click `ToggleIgnore` similarly; ignored left click is not handled and falls through to window drag.
  Scroll bar at x+252: up y+44, down y+228, thumb y+60+position; click/hover boxes 16x16; thumb click
  y+position+58..73; travel 152; drag sets scroll offset `(names-12)*ratio`; arrows scroll one name and
  update thumb; held arrows repeat after 4 timer ticks via `OnTimer` (`Ctrl_social.cpp:361-372`,
  `TMainForm.cpp:1377`). There is no wheel handler entry for social (`Sys_mouse.cpp:4613-4759`).
- Buttons: Add at x+48,y+252 (row 6 picture), hit `x+48..138,y+253..279`, plays DialogButtonClick and opens
  the AddFriend input box (`WhoDoYouWantTo`, alphanumeric 14, forced to letters/no spaces by the
  `max_length == 14` rule) on the friends page or AddIgnore (`WhoDoYouWant`) on ignored (`Sys_mouse.cpp:1570-1584`).
  Close at x+144,y+252 (row 1 picture), hit `x+144..234,y+253..279`, plays DialogButtonClick, shows the
  amount edit, calls `CloseWindow` (`Ctrl_social.cpp:58-68`): clears open flag, makes message-board post
  edits editable again if no message box is open, frees social graphics. Escape closes
  (`Animationprotector.cpp:443-447`; note social is closed before the message board in the Escape order).
- Limits: 12 visible names; 4..12 char names loaded; scroll travel 152. Sounds: ButtonClick on the two
  open panel buttons, DialogButtonClick on add/close; none on row clicks. Right click has its row action;
  double click is two clicks; no drops.

### 1.11 Captcha (`captcha`)
- Opens on `OP_CAPTCHA AC_OPEN` (`Packetproces.cpp:663-673`) with id, reward (4 digits) and a 5-letter
  server text (empty when shorter than 5), or from the chat command `#badcaptcha`
  (`Sys_keyboard.cpp:1040-1042`, `captcha->Show(1,0)`). `Open` (`Ctrl_captcha.cpp:99-134`) picks a random
  place `x=random(20)+200` (200..219), `y=random(16)+60` (60..75), frame `10*random(4)`, shift 0..19,
  two hidden letters 1..5 (may coincide), seven letter offsets 0..4, a random answer `A..X` when no five
  letters were sent, difficulty `101-random(100)` (2..101) for the random answer or `random(100)+100`
  (100..199) for a server text, zero misses, loads `dat13` (`Gfx_captcha.cpp:75-140`; sets
  `music_paused=true` and still shows the window when loading fails), adds the answer edit
  `EditId_Captcha` at `x+118,y+116, 100x20` (`Ctrl_captcha.cpp:117-125`): background/border off, text colour
  popup-edits, max 5, upper case, no spaces, letters filter, focused. If the music could not load the header
  line still draws and a dark warning line says `security breach : corrupt dat13 file`
  (`Gfx_game.cpp:3054-3060`; decoded from the obfuscated literal).
- Drawing (`TMainForm.cpp:2773-2790`): background 225x185, then `CaptchaController::Draw`
  (`Ctrl_captcha.cpp:52-82`): noise strip 191x37 at x+16,y+72 from `GetNoiseRect(random(160))` (that getter
  adds random 0..29 horizontal, `Gfx_captcha.cpp:64-72`); five 33x37 letters from
  `GetLetterRect(letter)=[34*index,0,33,37]` at `x+16+sway+34*i-34, y+71+offset[i]` skipping the two hidden
  indices; `sway = frame/10`, if >6 then `12-sway`, plus 8 (range 7..14); a decoy letter `A..X` is drawn with
  AlphaBlt level 180 at `x+33+34*slot, y+73..74` when `decoy_counter` passes `random(4)+12`, and
  `decoy_counter` resets above 16. Then OK button (row 4 picture, 90x28 at x+116,y+144; hover and click
  `x+116..206,y+144..175`) and `DrawCaptchaText` (`Gfx_game.cpp:3035-3061`): `"Captcha Reward"` at x+20,y+9
  (MS Sans 8, popup-caption), centred `"Solve the next captcha to earn a reward!"` at x+112,y+34,
  `"Reward: N exp"` centred at y+48, `"Answer:"` at x+22,y+119, all MS Sans 8 popup colour; warning at
  x+32,y+84 darkened popup (`#6e6e64`). The answer edit is drawn after the text
  (`TMainForm.cpp:2788`, group InputForm).
- Update (`Ctrl_captcha.cpp:27-48`) runs on every 20th fast timer tick (`TMainForm.cpp:1359`): `frame++`
  wraps above 139 to 0; at `frame % 40 == 0` new offsets 0..4; `hide_counter++`, above 10 reset and pick new
  hidden letters 1..5. `Tick`/timer also runs while dragging.
- Input: OK click (`Ctrl_captcha.cpp:220-230`) calls `Submit`; Enter in the focused captcha edit also calls
  `Submit` (`Sys_keyboard.cpp:950-961`). Submit (`Ctrl_captcha.cpp:168-217`): fewer than 5 letters plays
  Blocked (52) and warning status `"Please enter the 5 characters of the captcha."`; compare shifted answer
  and typed (the same shift is applied to both, so it cancels: typed must equal the displayed answer);
  correct: if difficulty <102, sends answer only when reward >0, plays Accept (17) and closes; difficulty
  >=102 sends the answer and stays open (server `AC_CLOSE` then updates experience, plays Accept, shows
  status `"You earned N exp for solving the captcha challenge."` and closes, `Packetproces.cpp:680-689`);
  wrong: clears the edit; first four misses increment `misses` and play Blocked; the fifth miss plays Failed
  (53), resets misses and either replaces the answer (bug: `answer` changes but `shifted_answer` is
  shifted again without copying the new answer, lines 205-210) or requests a new captcha, then warning
  status `"Wrong captcha answer, please try again."`. Server `AC_UPDATE` replaces answer/id
  (`Packetproces.cpp:674-679`).
- Drag: any non-OK click in the 225x185 window drags (`Ctrl_captcha.cpp:224-229`), clamped `x 10..404,
  y 8..123`; the edit follows at x+118,y+116 (`Ctrl_captcha.cpp:235-248`). OK hover only updates when not
  dragging.
- Close: `Close` removes the edit, focuses chat, frees captcha graphics (`Ctrl_captcha.cpp:157-164`).
  **Captcha is missing from `AnimationController::CloseTopWindow`** (`Animationprotector.cpp:416-569`), so
  Escape only clears the focused edit text and never closes the captcha; §3 records this.
- Limits: answer edit 100x20 max 5; graph 225x185; random initial place; sounds Blocked/Failed/Accept as
  above; no right-click distinction; no drops.

### 1.12 Picture document (`visual-doc`)
- Opened by using an inventory item of type `EifItemType_VisualDocument` (8): `InventoryController::UseItem`
  calls `visual_doc->Open(item->spec_value)` and FinishUse plays SfxSound_ItemBelt (49)
  (`Ctrl_inventory.cpp:191-196,616-664`; `Ctrl_inventory.cpp:650-664`). `Open` (`Ctrl_visualdoc.cpp:74-115`)
  creates the graphics, clears the four arrow blink counters, loads resource `spec_value` from library 26
  (`Gfxprotection.cpp:528-541`, black transparent) and, if a positive width loaded: sizes the image;
  horizontal scroll 0 and `scrolls_x` false if width ≤352 (centring `scroll_x=(352-width)/2`), else
  `scrolls_x=true` and both left/right arrows blink 18 ticks (the centring expression adds
  `(352-352)/2 = 0`); vertical scroll 0 if height ≤216 (centring `(216-height)/2`), else
  `scroll_y=(height-216)/2` (centred vertically) and up/down arrows blink 18 ticks. Failure returns false and
  leaves the window closed. Window at `(120,16)`, 405x290.
- Drawing (`TMainForm.cpp:2791-2796`): background (`DrawVisualDocWindow`, 405x290 opaque from interface
  graphic 176), then `VisualDocController::Draw` (`Ctrl_visualdoc.cpp:217-297`): picture blit (`Blt` with
  black source colour key) into the 352x216 view at (26,26); if a dimension fits, the picture is centred by
  its scroll offset and drawn whole, otherwise the view shows the part from `(scroll_x,scroll_y)` to +352/+216;
  then up to four fading arrows from the same visual-document surface (`GetArrowRect`, lines 31-54):
  up arrow rect [407,2,11,7] at window+(197,17), down [407,14,11,7] at (197,244), left [406,26,6,12] at
  (17,134), right [413,26,6,12] at (381,134); dimmed variants add 40 to y (`[.., y+40, ..]`). An arrow with
  blink >0 shows when `blink % 6 != 0` at `AlphaBlt` level `30*(blink%6)` (30..150). Arrow dim conditions are
  inverted in the original: the top arrow dims when `height-216 <= scroll_y` (at the bottom), bottom dims
  when `scroll_y <= 0` (at top), left dims when `width-352 <= scroll_x` (at right), right dims when
  `scroll_x <= 0` (at left) (`Ctrl_visualdoc.cpp:265-292`). Then Close button row 4 picture 90x28 at
  x+159,y+255 (`Gfx_game.cpp:2997-3013`).
- `Tick` (`Ctrl_visualdoc.cpp:57-70`, `TMainForm.cpp:1361`) decrements non-zero blink counters every 20th fast
  tick and redraws; `0` hides the arrow.
- Mouse: a press inside the view (`x+26..378, y+26..242`, inclusive) when the picture scrolls in either
  direction starts dragging the picture (return; no window drag) and records the grab; otherwise a press in
  `x 0..405, y 0..280` starts dragging the window (`Ctrl_visualdoc.cpp:125-146`). Picture drag computes
  `dx = start_x - x`, sets right/left arrow blink to 4 for moving left/right (and down/up for y), and
  updates `scroll_x = drag_scroll_x - x + dx` where `drag_scroll_x = scroll_x0 + start_x` — which doubles
  the mouse delta (same for y; lines 151-179), clamped to `0..width-352` and `0..height-216`. Window drag
  clamps `x 10..223, y 8..18` (lines 181-193). Close hover is `x+159..249, y+255..283`; click is
  `x+159..249, y+255..282` (`Ctrl_visualdoc.cpp:195-207`, `Sys_mouse.cpp:1930-1941`), plays DialogButtonClick
  and `Close` frees the document graphics (lines 117-122). Escape closes
  (`Animationprotector.cpp:462-466`), no sound. No wheel entry and no Tick? Tick exists for arrows; no
  wheel, no keys besides Escape; right click same as left.
- Limits: view 352x216; window 405x290; drag window x0..405,y0..280; picture/scroll arbitrary. Sounds:
  ItemBelt on use, DialogButtonClick on close.

## 2. Coverage table

Counts are from grep on the area source functions, not from memory. "Covered" means every call/line has a
data element or field in the listed screen(s).

### 2.1 Draw functions and direct draw calls

`Gfx_game.cpp` functions of this area: **242 draw-call lines** (`BltFast`, `Blt`, `AlphaBlt`, `DrawString`
with `(`), all **242 covered**:

| Function (Gfx_game.cpp lines) | Draw lines | Elements |
|---|---|---|
| DrawSocialWindow 1062-1093 | 7 | `social`: background, friends/ignored-highlight, scrollbars arrows/thumb |
| DrawGuildWindow 1094-1188 | 22 | `guild`: background, menu-highlight, icons main/membership/manage/lookup, scrollbar arrows/thumb |
| DrawReportWindow 1189-1221 | 7 | `report`: background, row-highlight, scrollbar arrows/thumb |
| DrawDialogWindow 1222-1264 | 8 | `dialog`: background, quest-list-mark, row-highlight, scrollbar-talk/quests arrows/thumb |
| DrawMemoWindow 1265-1314 | 8 | `memo`: background, preview, row-highlight, scrollbar arrows/thumb |
| DrawInnWindow 1315-1372 | 12 | `inn`: background, menu-highlight, scrollbar arrows, menu/citizenship icons, thumb |
| DrawLawWindow 1373-1425 | 11 | `law`: background, menu-highlight, scrollbar arrows, menu/services icons, thumb |
| DrawQuestWindow 1426-1516 | 13 | `quest`: background, row/history highlights, bullets, step/end/history icons, scrollbars arrows/thumb |
| DrawMsgBoardWindow 1517-1585 | 13 | `message-board`: background cases, post highlights, list/post scrollbar arrows/thumb |
| DrawBookWindow 2013-2077 | 9 | `book`: background, status-icon, line-bullet, scrollbar-track, scroll arrows/thumb |
| DrawVisualDocWindow 2997-3002 | 1 | `visual-doc`: background |
| DrawVisualDocButtons 3003-3014 | 2 | `visual-doc`: close |
| DrawCaptchaWindow 3015-3020 | 1 | `captcha`: background |
| DrawCaptchaButtons 3021-3034 | 2 | `captcha`: ok |
| DrawCaptchaText 3035-3064 | 5 | `captcha`: title, prompt, reward, answer-label, warning |
| DrawQuestButtons 2432-2455 | 4 | `quest`: history-button (cases 8/9), close |
| DrawMsgBoardButtons 2456-2502 | 8 | `message-board`: action-new-post/delete-post/submit-post, close |
| DrawSocialButtons 2503-2523 | 4 | `social`: add, close |
| DrawGuildButtons 2524-2558 | 6 | `guild`: close (cases), back |
| DrawReportButtons 2559-2572 | 2 | `report`: close |
| DrawDialogButtons 2573-2600 | 4 | `dialog`: previous, next (cases) |
| DrawMemoButtons 2601-2613 | 2 | `memo`: close |
| DrawInnButtons 2614-2648 | 6 | `inn`: close (cases), back |
| DrawLawButtons 2649-2683 | 6 | `law`: close (cases), back |
| DrawBookButtons 2814-2826 | 2 | `book`: close |
| DrawQuestText 3309-3382 | 8 | `quest`: title, quest-name, quest-detail, quest-progress, empty-progress, history-name, history-state |
| DrawMsgBoardText 3383-3418 | 4 | `message-board`: post-author, list-title, post-row-author, post-row-subject |
| DrawSocialText 3419-3467 | 3 | `social`: title, friend-name, ignored-name |
| DrawGuildText 3517-3629 | 31 | `guild`: title, all main/membership/manage/lookup labels, line-text, line-rank |
| DrawReportText 3630-3676 | 3 | `report`: title, line-text, line-value |
| DrawDialogText 3677-3749 | 5 | `dialog`: title, line-text, line-right, quest-list-title, quest-name |
| DrawMemoText 3750-3786 | 3 | `memo`: title, line-name, line-value |
| DrawInnText 3787-3851 | 10 | `inn`: title, all menu/citizenship labels, line-text |
| DrawLawText 3852-3915 | 8 | `law`: title, menu/services labels, line-text |
| DrawBookText 4220-4257 | 1 (+7 DrawInfoLine call sites 4232-4238) | `book`: line-text and the seven info labels (`player-name`..`guild-rank-name`) |
| DrawInfoLine 4281-4286 | 1 | `book` info labels (used by paperdoll too, outside area) |

Controller draw calls: **9 draw-call lines**, all covered:

| File lines | Calls | Element |
|---|---|---|
| Ctrl_memo.cpp 259, 269, 303, 345 | preview background/picture BltFast | `memo` preview |
| Ctrl_captcha.cpp 62, 68, 77 | noise, letters, decoy BltFast/AlphaBlt | `captcha` picture special |
| Ctrl_visualdoc.cpp 252, 293 | picture Blt, arrow AlphaBlt | `visual-doc` picture special |

Direct draw calls found by grep in TMainForm for these screens: 0 `DrawString` (the dispatches merely call
the functions above). Total direct draw-call lines covered: **242 + 9 = 251/251**.

Text boxes: grep `AddEdit` in the 12 area controllers finds **3 calls**, all covered:
`Ctrl_msgboard.cpp:41` → `message-board` subject-edit; `:43` → body-edit; `Ctrl_captcha.cpp:117` →
`captcha` answer-edit. `TMainForm.cpp:2788` `DrawEditBoxes(EditGroup_InputForm)` (captcha answer edit) and
`:2907` `DrawEditBoxes(EditGroup_MsgBoard)` (both message-board edits) are covered by those edits; no other
edit belongs to these screens (the amount/input/form edits belong to windows-a).

### 2.2 Screen/state and event coverage

| Source | Lines | Element(s)/fields |
|---|---|---|
| TMainForm.cpp RenderMainLoop game part | 2460-2474,2524-2538,2540-2554,2556-2570,2572-2586,2588-2602,2604-2618,2739-2753,2773-2790,2791-2796,2903-2908,2909-2923 | all 12 screens' background, buttons, text, edits, specials; draw order layers in §1 |
| TMainForm.cpp timers | 1359,1361,1377,1385,1387,1389,1391,1393,1395,1403 | captcha Update; visual-doc Tick; social OnTimer; guild/dialog/memo/report/law/inn/message-board Tick repeats |
| Packetproces.cpp open/data | 663-689,690-691,2794-2859,2912-2977,3059-3406,3408-3421,4381-4640,4687-4783,4901-4930,5213-5225 | state values, titles, lines, pages, message boxes opened by actions |
| Packetproces.cpp ParseOnlineNames | 5213-5225 | `social.friends` item.online |
| Gfxprotection.cpp loads | 411-480,528-549,663 | surfaces/sprites in §1 (graphic 152/159/164/167/169/176/177, library 26, captcha data) |
| Gfx_game.cpp Draw* functions | 242 call lines (table 2.1) | all draw elements listed |
| Ctrl_memo.cpp preview draws | 259,269,303,345 | `memo` preview |
| Ctrl_captcha.cpp Draw | 52-82 | `captcha` picture special + decoy numbers in settings |
| Ctrl_visualdoc.cpp Draw/GetArrowRect | 31-54,217-297 | `visual-doc` picture special + arrow numbers in settings |
| All controllers: coordinate click/hover test lines (grep `window_x\|window_y` with comparisons) | **169 lines** in 12 files: quest 16, dialog 18, memo 8, report 6, guild 14, inn 14, law 14, book 13, msgboard 28, social 21, captcha 9, visualdoc 8 | 169/169 mapped: quest scroll/buttons/drag; dialog scroll/mark/pages/prev/next/drag; memo scroll/close/drag; report scroll/links/close/drag; guild rows/links/scroll/back/close/drag; inn rows/links/scroll/back/close/drag; law rows/links/scroll/back/close/drag; book scroll/close/drag; msgboard rows/scroll/buttons/drag; social rows/scroll/add/close/drag; captcha OK/drag/edit follow; visualdoc view/window drag/close |
| Controllers: Ctrl_msgbd edits/actions | 39-60,189-261,265-355 | message-board edits, submit/delete/read actions, row/header hit areas |
| Ctrl_social.cpp OnMouseClick/OnMouseMove/UpdateScrollbarHover | 386-635 | friends/ignored list row actions, hover highlights, scrollbar parts, add/close |
| Sys_mouse.cpp hover dispatch | 263-272,314-323,334-338,374-403,419-420 | calls all 12 controllers' MouseMove |
| Sys_mouse.cpp click blocks | 1566-1685,1857-1861,1930-1941,1969-1979,2128-2330,2360-2406 | **84 coordinate-test lines** mapped: social rows/buttons, message-board rows/action/close, captcha OK, visual-doc close, book close, guild rows/back/close, dialog prev/next, memo close, report close, law rows/back/close, inn rows/back/close, quest history/close |
| Sys_mouse.cpp social open + player-menu toggles | 3488-3519,2891-2907 | social open buttons, toggle-friend/toggle-ignore actions |
| Sys_mouse.cpp wheel | 4624-4759 | guild/dialog/memo/report/law/inn/message-board scroll actions; absence for quest/book/social/captcha/visual-doc recorded in §1 |
| Sys_mouse.cpp mouse up | 5085-5109 | drag ends for all 12 controllers |
| Sys_keyboard.cpp | 466-470,504-508,759-881,919-1450,1040-1064,2526-2590 | Escape close order; Alt+Q quest list; F keys not owned by this area; edit keys/captcha Enter; #badcaptcha/#item/#npc; window-open guard |
| Animationprotector.cpp CloseTopWindow | 416-569 | Escape close order for social 443, message_board 448, visual_doc 462, book 477, law 517, inn 522, guild 527, report 532, dialog 537, memo 542, quests 562; captcha absent (§3) |
| Packetoperations.cpp requests | 519-576,638-666,703-930,1347-1354 | server requests sent by actions |
| Ctrl_inventory.cpp visual document use | 191-196,616-664 | visual-doc open, ItemBelt sound |
| Animationprotector.cpp / Ctrl_interface.cpp resets | Animationprotector.cpp CloseTopWindow; Ctrl_interface.cpp:160-200 | windows closed on logout; captcha/visualdoc visible flags reset |

No draw call, direct blit/string, AddEdit, click or hover test in this area is without an element/field.
`Packetproces.cpp` result/status handling is described in the screen texts and action descriptions rather
than separate elements (it opens message boxes/status messages owned by windows-a/messages).

## 3. Differences, dead code and original bugs

### Quest book
- History hover checks `lines->Count` (current quests) instead of `history_lines->Count`
  (`Ctrl_quests.cpp:315`), so with more finished quests than current ones the history rows beyond the current
  count cannot be hovered; row highlight and `ResetScroll` set `hovered_line=0` not -1 (`465-471`), so after
  switching pages the first row is highlighted without a pointer over it.
- The controller has no `Tick` and is absent from the wheel handler, so `scroll_up_held`/`scroll_down_held`/
  `scroll_repeat_delay` are dead and held arrows/wheel do nothing (`Ctrl_quests.cpp:261-463`,
  `TMainForm.cpp:1369-1405`, `Sys_mouse.cpp:4613-4759`).
- The history/close button pictures are 90x28 at (288/380,252) while their click/hover boxes are 91x27 at
  y253..279; scroll arrows are 16x15 pictures with 16x16 hits, thumb picture y+60..74 with click y+58..73.
- `Open` hides the message board with `is_visible=false` without freeing its graphics; `MsgBoardController::Open`
  hides quests the same way (`Ctrl_quests.cpp:221`, `Ctrl_msgboard.cpp:73`), so whichever opens second loads
  the shared sheet over the other; `LoadQuestList` sorts the packed string including detail/numbers, not name
  alone (`Ctrl_quests.cpp:114`).

### Quest dialog
- The left button is not drawn on the quest list (`Gfx_game.cpp:2579`) but its click box (`x+89..169,y+153..179`)
  is still active (`Sys_mouse.cpp:2186-2203`); the top-right mark is only drawn when `has_quest_list`
  (`Gfx_game.cpp:1227`) but its click box is always active (`Ctrl_dialog.cpp:273-284`) — modelled as hidden
  `previous-hidden` and `quest-list-mark-hit` areas.
- `DrawDialogButtons` swaps the right button to row 1 on the quest list, but next/previous callbacks are in
  `Sys_mouse`, not the controller; `MouseDown` unconditionally sets `is_dragging=true` for any click in
  `x0..284,y0..190` not on a grabbed thumb (`Ctrl_dialog.cpp:334-339`) even after a link/quest/mark click, so
  those clicks also start a window drag.
- Mark blit has no `DDBLTFAST_SRCCOLORKEY` (`Gfx_game.cpp:1233-1235`), unlike other control-sheet cut-outs;
  the 16x15 mark is drawn as an opaque rectangle. Dialog link lines never change colour on hover
  (`Gfx_game.cpp:3702-3713`), unlike guild/inn/law links; the row highlight still moves.
- Scroll arrows 16x15 vs 16x16 hits; thumb picture y+60+offset vs hit y+58+offset. `ShowPage`/`PreviousPage`/
  `NextPage` leave `link_line_indices` uninitialised if called before any `ClearText` (the constructor does
  not set them, `Ctrl_dialog.cpp:10-38`).

### Memo
- `chat_panel_surface` is never loaded (`Gfx_interface.cpp:38,85-86` only creates it; no `Load...` call writes
  it), yet item/npc previews copy its [0,0,220,99] rectangle into the 223x104 preview surface
  (`Ctrl_memo.cpp:259,303`): the background is uninitialised/black and the remaining 3/5 px are never
  overwritten. The preview is blitted with source top `16*top_line` and height `104-16*top_line`, so it
  shrinks from the bottom rather than clipping at a fixed frame (`Gfx_game.cpp:1275-1285`).
- In item/npc memos the hover highlight is hidden for `hovered_line <= 6 - top_line` (`Gfx_game.cpp:1277-1278`),
  so rows 0..6 (not only the preview-covered rows) never highlight; the data uses normal `item.hovered` and
  notes this here.
- `UpdateScrollHover` calls `DragScrollThumb(y)` for any x when y is 58..229 (`Ctrl_memo.cpp:452`), relying
  on `thumb_grabbed`; all other windows check x too. `ShowItem`/`ShowNpc` update the preview before checking
  name length <3, then return without calling `Show()` (`Ctrl_memo.cpp:271-272,348-349`).
- Scroll thumb picture y+60 vs hit y+58..73 and arrow pictures 15 high vs 16 hits (same as report/guild).

### Help report
- Link colour check reads `MainForm->animation->guild->hovered_row` instead of `report->hovered_line`
  (`Gfx_game.cpp:3652`); links therefore only brighten if a guild window was left with a matching hover row.
  The data models the intended `item.hovered` and this note records the original bug.
- The report background is loaded into the shared shop graphics surface with graphic 164 (`Gfxprotection.cpp:437-450`);
  Close frees the shop graphics, so opening another shop-background window reloads it. Link click order uses
  the absolute top_line offset; same arrow/thumb box mismatches as memo.

### Guild master
- `row_handled` is initialised false and never set true (`Ctrl_guild.cpp:102-352`), so the trailing
  `if (!row_handled)` block (scroll arrows/thumb/window drag) always runs; any click inside
  `x0..284,y0..290` not on a grabbed thumb, including menu rows, links, back and close, also starts dragging
  the window.
- Menu pages drawn with the scroll bar but ScrollUp/Down/thumb drag only move content when page ≥4
  (`Ctrl_guild.cpp:500-564`); the thumb still moves on menu pages. Menu click row formula adds `top_line`
  (normally 0) and truncation makes row 0 cover y44..86 (3 px above y=50 header math); rows 5+ do nothing.
- `info` and `member-list` links play Select with no action because `ClearText` resets `link_line_index=0`
  and click compares row 0 (`Ctrl_guild.cpp:114,576-584`); the data has `link-noop` areas. On pages where the
  first added string does not start `*`, `link_line_index` also stays 0, making row 0 clickable without a
  star and without underline.
- Page numbers 13/14 are not in `GuildPage`; member-list is 15 while the comment/highlight uses page ≤3 vs
  ≥4, so 15 is a text page. Back mapping for every page is listed in §1.
- Arrow/thumb hit vs picture boxes as in the other windows; menu tall highlight at y+49..85 vs icon y+50.

### Inn
- Pages 2..5 are dead: `Open` sets 0, clicks set 1/0 or 6/7, nothing sets 2..5; `DrawInnWindow` treats page
  ≤3 as tall menu highlight (`Gfx_game.cpp:1319`) and `DrawInnText` only draws 0, 1 and ≥6, so 2/3 would
  show a menu highlight with no text.
- Menu/citizenship row clicks do not clear `handled` (local always false, `Ctrl_inn.cpp:115-219`), so arrows,
  row clicks and buttons also start window dragging through the trailing `if (!handled)` block.
- Sleep cooldown is 20 timer ticks (20 * 20 fast timer ticks); there is no visual countdown. On the sign-up
  and unsubscribe pages, `link_line_index` is 0 after `ClearText` even if the first string lacks `*`; text
  pages draw empty strings as blank rows and increment row (unlike book).
- Wheel/arrow scrolling only acts for `page >= 4` (`DEFINE_SCROLL_*`, `Ctrl_trade.h:163-225`), so
  citizenship/menu pages ignore scrolling even if lines were somehow long. Sleep confirm closes inn and
  shows `"zzzz .."` for 40 ticks (`Packetproces.cpp:2803-2819`).

### Law
- Same dead pages 2..5 as inn. Menu page has only one icon/label pair, and only row 0 is clickable
  (`Ctrl_law.cpp:137`); row 1+ no action but start window drag through the always-false `handled` flag.
- The divorce branch does not call `ClearText()` (`Ctrl_law.cpp:127-135`), unlike the marriage branch; the
  data describes the page lines as built fresh and records this inconsistency.
- Menu/services highlight is tall at y+49..85 while icons are at y+50; list arrow/thumb box mismatches as
  elsewhere. Empty lines take rows on text pages.

### Book
- `book_rect` and the window are 405x290, and `DrawBookWindow` blits 405x290 from `book_surface`
  (`Gfx_game.cpp:212-215,2020`), while the supplied 0.0.28 `gfx002.egf` graphic 169 is only 380x290; the
  sprite uses the client's 405x290 blit rect and this mismatch is recorded here. `book_surface` is also
  created 405x290 and `LoadSurface` does not resize it.
- Scroll-bar arrows, thumb and track are blitted without `DDBLTFAST_SRCCOLORKEY` (`Gfx_game.cpp:2052-2074`),
  so the black background of the scroll-icon sheet is copied around the 16x15 arrows/thumb in the original;
  the sprites retain the normal black-transparent cut-outs of this sheet.
- `DragScrollThumb` clamps `>187` to `188` (`Ctrl_book.cpp:164-165`), allowing a one-pixel jump at the end;
  thumb click is 15x16 (x190..204,y+51..66) against a 16x15 picture at x190,y+51, arrows are 16x16 hits for
  16x15 pictures. Book has no `Tick` and no wheel entry: held arrows never repeat (`Ctrl_book.cpp`,
  `TMainForm.cpp:1369-1405`, `Sys_mouse.cpp:4613-4759`).
- The drag hit is only `x0..360,y0..280` of the 405x290 window; right/bottom strips do nothing. Book button
  Close in Sys_mouse sets `is_visible=false` directly rather than calling `BookController::Close`, though both
  only hide; Escape calls Close. Empty lines are skipped without a row in the book (unlike memo/report), and
  the parse loop never adds empty lines.

### Message board
- `MouseDown` has no window bounds on its drag fallback (`Ctrl_msgboard.cpp:346-354`): while the board is
  visible, a click anywhere on the screen that is not a handled row/scroll click starts dragging the board,
  not just a click inside its 484x290 rectangle. The data keeps window drag on the background hit plus this
  note.
- List click is `x window..window+282` (not the full 484 width) for every y in the window and computes
  `row = top_line + (y-window-47)/16`; truncation maps y offsets 32..46 to row 0 (header hit), while x
  outside 0..282 starts dragging. Hover uses `x+17..467,y+43..243` and a row without `top_line` (local row);
  draw highlight is two 215x16 halves spanning x+16..446.
- `SubmitPost` has `if (subject.Length() > 32) body = subject.SubString(1, 32);` (`Ctrl_msgboard.cpp:191-192`):
  it overwrites the body with the subject instead of truncating the subject (subject edit already max 32).
  When both subject and message are empty, two message boxes are raised in a row (`Sys_mouse.cpp:1652-1665`);
  the second replaces the first.
- `Open` sets `quests->is_visible=false` without freeing the quest graphics, while loading the same
  message-board sheet again (`Ctrl_msgboard.cpp:73-75`). Closing a read/write page returns to the list and
  only restores the hidden amount edit on the list page (`Sys_mouse.cpp:1681-1682`); in read/write the amount
  edit stays hidden until list close. Close button plays DialogButtonClick even when only returning to list.
- Read/write scrollbar up hover is 17 px high (y+73..89) vs 16 px click (y+74..89) (`Ctrl_msgboard.cpp:302,472`);
  thumb picture is y+90+offset with click y+88..103; list thumb picture y+60 with click y+58..73.
  `CreatePostEdits` sets the body to `LoadingMessage` before the request; an empty body keeps showing that
  until `SetPostBody` arrives (`Ctrl_msgboard.cpp:52,251-256`). Button sound plays only on successful
  new/submit (and admin delete); failures are silent.

### Social
- Row click handles buttons 0/1, but scroll arrows and the final window-drag block are not exclusive: after
  setting `scrolling_up/down` the `if (!handled)` block still sets `is_dragging_window=true` when the click is
  not on a grabbed thumb (`Ctrl_social.cpp:432-465`), so clicking an arrow also starts a window drag. Ignored
  rows have no left-click action, so a left click on one falls through to drag.
- Hover highlight uses `hover_row` from the local visible row without `scroll_offset`, while click row adds
  `scroll_offset`; because the displayed list also starts at `scroll_offset` these agree for the name under
  the pointer, but `hover_row` is not cleared when the list is scrolled by the thumb/arrows without moving
  the mouse (the highlight can point to the wrong row until the mouse moves). Hover edges are inclusive
  `y+43..243`, `x+17..252` (18..251, 234 wide) while highlight x+16 width232.
- Online colour is based on `online_names` requested only when opening the friend list; opening ignore does
  not request names. `AddOnlineName` only checks duplicates when the friend list has >100 entries
  (`Ctrl_social.cpp:243`). `AddFriend`/`AddIgnore` remove from the other list; toggles sort. The 14-character
  input box override (OpenInputBox `Ctrl_game.cpp:959-963`) turns the requested Alphanumeric filter into
  Letters/no spaces. No wheel; no double click.

### Captcha
- **Not in `CloseTopWindow`/Escape order** (`Animationprotector.cpp:416-569`): Escape only clears the focused
  answer text (`Sys_keyboard.cpp:466-470`), and with the edit empty CloseTopWindow falls through without
  closing the captcha. It can only close by an easy correct answer or the server's close packet.
- `RandomAnswer` starts from the string `"NOYES"` and overwrites each of positions 1..5 with `random(24)+'A'`
  (`Ctrl_captcha.cpp:90-96`); all five are replaced so only `A..X` remains. Hidden indices are 1..5 and can be
  equal, hiding one letter instead of two. `Update` changes hidden letters every 11 update calls (each
  update is every 20 fast ticks), not every frame.
- The shift obfuscation cancels: `SetAnswer` stores `answer - shift` and `Submit` computes `typed - shift`
  before comparing (`Ctrl_captcha.cpp:149-151,178-181`), so the accepted letters are just the displayed
  answer. After the fifth wrong answer the code replaces `answer` but then subtracts `shift` again from the
  old `shifted_answer` instead of copying the new `answer` (`Ctrl_captcha.cpp:205-210`), so the displayed
  letters and accepted answer diverge after a retry.
- Create answer edit max length 5 and upper case; mouse drag uses the else branch only if OK region did not
  match; OK hover is not updated while dragging. The decoy uses the noise surface's letter rect
  (`GetLetterRect` peaks at 34*23+33 = 815 inside 883-width noise) and level 180; `decoy_counter` reaches 17
  before reset. Background 177 is absent from the supplied 0.0.28 `gfx002.egf`; the surface and rect are
  225x185 (`Gfx_game.cpp:105-107,224-227`), used for the sprite.

### Visual document
- Open's horizontal large-image start is `scroll_x += (view_width - view_width)/2` = 0 while vertical large
  starts centred (`scroll_y += (image_height - view_height)/2`) (`Ctrl_visualdoc.cpp:86-109`).
- Picture dragging doubles the mouse delta: `drag_scroll_x = scroll_x + x` and
  `scroll_x = drag_scroll_x - x + dx` with `dx = start_x - x` (`Ctrl_visualdoc.cpp:132-161`), giving
  `scroll_x0 + 2*(start_x - x)`; the same for y. Clamps keep it inside the image.
- The arrow dim conditions are inverted relative to their placement (`Ctrl_visualdoc.cpp:265-292`): the top
  arrow dims at the bottom, bottom at top, left at right, right at left. Arrow rects are 11x7 for up/down
  and 6x12 for left/right, dimmed adds 40 to y; alpha fades in 30-step levels with `blink % 6`.
- The window drag hit `x0..405,y0..280` is shorter than the 290 background; drag clamp is max y 18 (unlike
  `19` in the other windows); the picture drag intercepts clicks in `x+26..378,y+26..242` only when the
  image overflows in either direction. The background 176 is absent from the supplied 0.0.28 `gfx002.egf`;
  the allocated surface is 420x290 (`Gfx_game.cpp:108-111`) while `visual_doc_rect` and the blit are
  405x290 (`220-223,2997-3001`), used for the sprite. The window is not in the wheel handler.

## 4. Format gaps

The 29 December format already covers most needs here: `[[element.case]]` is used for page-dependent
buttons/text colours and the memo preview crop; `alpha` carries the exact levels; `shift` positions menu
row highlights and captures the memo preview cases; `scrollbar` `hit`/`travel`/`step`/`repeat` express the
scroll parts; `underline` is set on labels; previews carry page/empty/long states. Remaining gaps:

1. **Scrollbar target can only be a list or label.** The message board read/write body scroll bar scrolls
   the multiline body `edit` (`target = "body-edit"`), which the format's wording ("list or label id") does
   not include. Used the edit id and documented; proposal: allow edits as scrollbar targets.
2. **Special rule schemas.** `captcha-picture` and `document-picture` are allowed names with free-form
   `settings`, and the visual-document arrows/preview are drawn inside the same special. The data puts all
   numbers in `settings` and this document explains them; proposal: a registry/chapter per special with
   typed keys (as the format says chapters exist in the export guide).
3. **Picture fit/crop/background.** The memo preview composes a background plus an item picture centred at
   `(108-w/2, 50-h/2)` or an npc frame cropped to 200x88 with 20-px vertical trim steps and a 220x99 copy
   from an unloaded surface. `picture` only takes a value, align and size. Used a `picture` value with the
   rule in its description and here; proposal: `fit`/`crop`/`background`/`offset` fields or a `memo-preview`
   special.
4. **Computed rect/clipping from values.** The memo preview's source top `16*scroll` and height
   `104-16*scroll` needed five `[[element.case]]` rect variants; the visual-document picture view clip and
   arrow positions depend on image size/scroll/alpha arithmetic. `shift` covers linear motion but not
   shrinking/clipping rectangles; proposal: allow rect/height expressions or a clip rectangle on elements.
5. **Random screen placement and random content.** Captcha starts at `200+random(20), 60+random(16)` with a
   random frame/answer/hidden letters and random decoys. The screen uses the minimum rect `[200,60,225,185]`
   and the special settings describe randomness; proposal: a screen `place = { x = { random = [...] }, .. }`
   and explicit random choices in special chapters.
6. **List row hit/hover quirks and cross-screen hover.** The message board's click box is `x0..282` for the
   whole window height with row `top_line + (y-47)/16` (header offsets open row 0), its hover is wider
   `x17..467`, and report link colour reads `guild->hovered_row`. The data uses row areas/header-hit and
   `item.hovered` plus notes; proposal: per-list `hit`/`hover_hit` and explicit row-index mapping, or a way
   for a condition to reference another screen's hover row.
7. **Conditional sounds/outcomes on one button.** Message-board new/submit play `click` only when their
   conditions pass, and captcha Submit plays Blocked/Failed/Accept and closes depending on the answer. The
   data attaches the common default sound or leaves it off and describes the conditional outcomes in the
   action; proposal: action-level sound/outcome lists (`when` + `sound` + `closes`) or explicit
   `sound` replacement in cases (we used sound replacement in dialog button cases).
8. **Hidden click areas of hidden controls.** The dialog's previous button and top-right mark stay clickable
   when not drawn, and the message board starts dragging on any unhandled click anywhere on screen. Hidden
   `area` elements and a background hit cover the first; the screen-wide drag is only described. Proposal:
   an explicit `hit` independent of drawing/visibility and a screen-level drag-catch area.
9. **Scrollbar part hover box.** `scrollbar` parts have `rect`/`hit`/`sprite` but no `hover_hit`; the
   message-board read/write up arrow hovers at y+73..89 while clicking is y+74..89
   (`Ctrl_msgboard.cpp:302,472`). Used the click box and documented the one-pixel hover difference.
10. **Case visibility.** `[[element.case]]` can replace fields (we replace rect/hit/sprite/action/sound) but
    there is no case that hides an element; screens with the same button position but different page actions
    or admin-only visibility needed separate conditional elements (message-board action buttons, hidden
    dialog areas). Proposal: allow `hidden = true` or `when` in a case, or a value-to-action table.
11. **No arithmetic/formatting for computed texts.** Captcha's reward line, memo's `Item : name` and npc
    `- lvl N`, and the message-board author (capitalised `PostingNewMessage`) are values with rules, and
    `{value|capitalize}` is used for names. This is workable but the rules live in descriptions; proposal:
    document the small expression set or keep these as value descriptions (current nearest form).
12. **Background resource mismatches.** In the supplied 0.0.28 `gfx002.egf`, graphics 169 is 380x290 while
    code uses `book_rect` 405x290, and graphics 176/177 are absent while code uses rects 405x290 and
    225x185 (surfaces allocated 420x290 and 225x185). The sprites use the client's rect sizes; this is a
    data/client version mismatch rather than a format issue, recorded here so a checker can flag it.

## 5. Second pass

All coordinates, sizes, strings and sound numbers were checked a second time against K, and the checker
was rerun after each correction. Corrections made after the first write:

1. Removed the hover colour change from dialog link rows (`dialog` line-text): `DrawDialogText` always uses
   `dialog-link`, unlike guild/inn/law/report links.
2. Added the two hidden dialog click areas (`quest-list-mark-hit` when `has_quest_list=false`, and
   `previous-hidden` on the quest list), found in `Ctrl_dialog.cpp:273-284` / `Sys_mouse.cpp:2186-2203`.
3. Corrected the dialog scrollbar group rect height from `112` to `100` (y44..143 inclusive).
4. Corrected all three report link area rects from y `-3`, height `19` to y `0`, height `16` (the click test
   is per 16-px row and computes `line = (y-47)/16 + top_line`; the header-offset quirk is documented).
5. Removed `action`/`right_action` from the message-board `posts` list itself (it would have made the whole
   430-px cell clickable); the row areas (`-16..266`) and `header-hit` now carry the 283-px click box.
6. Added the missing numeric settings to `captcha` (`letter_offset_px=34`, `letter_y_sub=1`, decoy base 33,
   pitch 34, y 73..74 plus the 35..37 letter/noise sizes) from `Ctrl_captcha.cpp:62-79`.
7. Added the missing arrow geometry/positions/fade numbers to `visual-doc` from
   `Ctrl_visualdoc.cpp:31-54,253-295`.
8. Corrected `guild` `link-members-noop` rect height from `19` to `16` before the first commit.
9. Corrected the `report.lines` sample to the five actual help strings and their link kinds.
10. Corrected `social.add` description from "alphanumeric" to the effective letters/no-spaces rule from
    `Ctrl_game.cpp:959-963`.
11. Corrected quest and book scroll action descriptions: neither controller has a `Tick` method, so held
    arrows never repeat (contradicting the initial assumption shared with the other windows).
12. Added missing previews (`Quest progress, long list`, `Quest history, empty`, `Ignored players, empty`)
    so each list page has an empty and a long state.

Count of corrected entries/numbers: **19** distinct corrections (3 link rects + 1 dialog rect + 1 dialog
scrollbar height + 1 dialog link colour + 2 hidden dialog areas + 1 message-board list action + 2 special
settings blocks + 1 guild rect + 1 report sample + 1 social description + 2 scroll descriptions + 3 added
previews). All remaining numbers matched their source on the second look; the checker finishes with no
`WRONG` and no `OPEN` lines.
