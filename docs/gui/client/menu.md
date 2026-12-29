# Menu area survey (0.3.29K client)

Source root: `/home/sorokya/Projects/EO/eo-verity/client/game-0.3.29k/` ("K" below). Everything in the menu area was read from K; no Rust, build or game data is included in this task.

Delivered data in `crates/eostudio-core/presets/gui/`:

- `sprites.common.toml` — 1,157 shared cut-outs of `InterfaceGraphics`, `GameGraphics` and `MenuGraphics` getters (section 4).
- `theme.toml` and `theme.menu.toml` — all 27 theme colours and the text styles the client uses, plus the fixed-colour credits styles.
- `sprites.menu.toml` — 108 menu surfaces, panel pieces, keypad pieces, badges, loading frames and character heads.
- `screens/` — 15 screen files, 331 elements.
- `values.menu.toml` — 88 values (including list/record field keys) and `actions.menu.toml` — 58 actions.

Conventions used in this document and in the data:

- Rectangles are `[x, y, width, height]` in source-surface pixels for sprites, or screen pixels for elements. Element coordinates are relative to their screen/window origin (the window `rect` is its default place on the 640x480 screen; default places: message box 175,166; text window 140,110; forms 100,112).
- Inclusive client tests (`x >= a && x <= b`) become `[a, ..., b - a + 1, ...]`. Both the drawn rectangle and the click rectangle are recorded where they differ: `rect` is what is drawn, `hit` is the click area. Hover bounds are separate in the client and are described in the screen text and coverage table; the data's sprite `hover` state is the hover picture.
- `theme.toml` colours are converted from Delphi `TColor` `0x00BBGGRR` to `#rrggbb`.
- `AlphaBlt(..., level)` in K is a 0–255 source-weight blend (`Gfx_alpha.cpp:2640-2658`; `dest = dest + (source - dest) * level / 256`). Format opacity is 0–100 rounded from `level * 100 / 255`. Menu uses level 94 at `Gfx_menu.cpp:594,605,656` → opacity 37, and the edit strength panel uses level 25 at `Gfx_edits.cpp:156` → opacity 10.
- `[text key]` in element text templates follows `format.md`: `{text:game.X}` and `{text:dialog.X}` for client string tables, `{menu...}` values for client state/literals constructed in code.
- `special` elements are used only where the client's draw rule depends on runtime values (random artwork, scrolling credits, composed hair preview, animated cursors, scroll thumb, solid fills, markers). Their settings are described in §6 (format gaps) and in the screen descriptions.

## 1. Loading and screen flow (menu part of Gfxprotection / TMainForm)

`GfxController::LoadMenuGraphics(char single_panel)` (`Gfxprotection.cpp:567-609`) loads the menu library gfx001 and gfx002 depending on the "skip soft keypad" setting (`Configuration.cpp:23`, default `skip_softpad = true`):

- Always: intro graphic 101 (`MenuBitmap_Intro`), slot frame 111, label sheet 112, main-menu buttons 113, wide buttons 114, small buttons 115, message box 118, progress bar 119, slot icons 122, corner button 124, list/filter backgrounds 140, change-password panel 121/create-character panel 120 (loaded on demand), and from gfx002: animation sheet 133, scroll icons 129.
- `single_panel` true (soft keypad skipped): lower panel 102 (`MenuBitmap_SingleLowerPanel`), checkbox sheet 103, form sheet 104; no upper panel and no key sheet.
- `single_panel` false (soft keypad shown): lower panel 200, upper panel 201, key sheet 202; form sheet/checkbox sheet are not loaded. This is a bug for password reset and signup screens which draw from `form_sheet`/`cursor_rect` while `single_panel` is false (`Gfx_menu.cpp:577,626,656,1239,1275`).

`GfxController` screen loaders (`Gfxprotection.cpp:682-895`):

- `LoadMainMenuScreen(random)` loads background `background_id` (random 130..136 at construction, `Gfx_menu.cpp:39-40`) and artwork `artwork_id` (random 141..144 if `random_artwork`), draws artwork at `MENU_ARTWORK_X=229, MENU_ARTWORK_Y=70` with black transparent (`Gfx_menu.h:10-11`, `Gfx_menu.cpp:483-491`).
- `LoadCreateAccountScreen` loads background, draws `DrawFormLabels(0,0)`, then side artwork (random 161..168) at `SIDE_ARTWORK_X=42, SIDE_ARTWORK_Y=140` (`Gfx_menu.h:13-14`).
- `LoadSignupCodeScreen(style, random)` and `LoadPasswordResetScreen(step, random)` load background, draw their form background for the style/step, then side artwork (new random or the last `side_artwork_id`).
- `LoadLoginScreen` loads background and existing artwork, then lower panel at (266,284) (`Gfx_menu.cpp:494-502`, `Gfxprotection.cpp:840-854`).
- `LoadPasswordScreen` loads background and existing artwork, then upper panel at (266,184) (`Gfxprotection.cpp:814-838`).
- `LoadCharacterSelectScreen` loads background, draws three slot frames at (334,36), (334,160), (334,284), then random side artwork (`Gfxprotection.cpp:856-868`).
- `LoadCreateCharacterPanel` / `LoadChangePasswordPanel` load graphics 120 / 121 into the 465x257 create-character surface (`Gfxprotection.cpp:884-895`).
- `LoadMenuBackground` reloads only the backdrop (no artwork) for credits; `NextMenuBackground` advances background 130..136 and redraws artwork (`Gfxprotection.cpp:805-812`).

`AnimationController` starts in intro when `GetSkipIntro()` is false and in menu when true (`Animationprotector.cpp:44-61`, `TMainForm.cpp:419`); the constructor's parameter/comment names are inverted. The menu screen substates are `MenuScreen_Main=1`, `Credits=2`, `CreateAccount=3`, `Login=4`, `CharacterSelect=5`, `GridAccountName=7`, `PasswordGrid=8`, `PasswordReset=9`, `SignupCode=10` (`Animationprotector.h:62-73`); 6 is unused.

Drawing order in `RenderMainLoop_Menu` (`TMainForm.cpp:3487-3765`):

1. Blit background 640x480 (3492).
2. If Main/Credits/Login/GridAccountName/PasswordGrid: `DrawMainMenuButtons` (3493-3496). The four main buttons are therefore visible on all three login layouts too.
3. Substate-specific controls/text: CharacterSelect controls + preview figures + names (3497-3512); CreateAccount buttons (3513-3514); PasswordReset text/controls (3515-3529); SignupCode text/controls (3530-3544); Login/Grid/PasswordGrid confirm buttons (3545-3547); PasswordGrid login text + keypad highlights (3548-3562); Main version text (3563-3578).
4. Loading world overlay (3579-3673).
5. Open form window and form controls/preview (3674-3681).
6. All edit boxes via `EditCanvas::DrawEditBoxes(EditGroup_All)` (3682-3690).
7. Credits lines (3691-3730).
8. Text window (3731-3747).
9. Message box (3748-3764).

## 2. Screens

Each screen file has the element ids named below. Screen layers in the data: intro 50; base screens 100; loading overlay 110; forms 120; text window 140; message box 150. No screen has `closes` because the client closes/switches screens explicitly through state changes rather than by opening a fixed set of neighbours.

### 2.1 Intro (`intro`, layer 50, pages `clear`, `logo`)

- Opening: startup when intro is not skipped (`Animationprotector.cpp:47-52`, `TMainForm.cpp:1459`, `Gfx_intro.cpp:11-33`). The surface is 358x187 loaded with graphic 101 from gfx001 (`Gfxprotection.cpp:578`, `Gfx_intro.cpp:12-33`). The fill colour is `0xFFFFFF` (`Gfx_intro.cpp:11`).
- States/timeline: `UpdateIntroAndDelays` runs every 40th fast timer tick (`TMainForm.cpp:1428-1437`). On `frame_counter` 1 and 2 `clear_screen_pending` is set → full 640x480 white fill (`Animationprotector.cpp:738-739`, `TMainForm.cpp:3800-3808`). Frame 3 plays `SfxSound_Intro` (1) and sets `logo_redraw_pending` (`Animationprotector.cpp:740-745`) → logo at (141,125), source rect 358x187 (`TMainForm.cpp:3810-3818`). Frames 13..15 clear the flags and set `clear_screen_pending` again (`Animationprotector.cpp:746-752`). Frame 19 queues `Music_TitleTheme`, sets cursor default, switches to `ScreenMode_Menu`, `MenuScreen_Main`, `intro_finished=true`, frees intro graphics (`Animationprotector.cpp:753-763`). Frames 16–18 draw nothing after the last clear.
- Clicks/keys/wheel/right/double: none are handled; mouse and keyboard menu handling checks `ScreenMode_Menu`/`Game` (`Sys_mouse.cpp:450`, `Sys_keyboard.cpp:200`), so intro ignores input. No sounds except intro jingle; music starts at frame 19.
- Page mapping in data: `clear` = white fill (clear frames), `logo` = logo frames.

### 2.2 Main menu (`main-menu`, layer 100)

- Opens: after intro, logout/disconnect, account created, login failure thresholds, cancel buttons (`Animationprotector.cpp:760`, `Packetcontrols.cpp:860,936`, `Packetproces.cpp:392,423,595`, `Sys_mouse.cpp:4032,4184,4222,4231,4342,4357,4432`). `LoadMainMenuScreen(true/false)` (above) sets backdrop and artwork.
- Idle timer: `MenuController::OnTimer` (every 20th fast tick, `TMainForm.cpp:1363-1368`) increments `title_idle_ticks` (initially 40); once >48 increments `title_idle_cycles`; over 4 calls `NextMenuBackground`, resetting both (`Ctrl_menu.cpp:122-137`). Because `title_idle_ticks` is not reset when the first cycle begins, the backdrop advances after 13 timer ticks (about 260 fast ticks); after a reset change it takes 53 timer ticks because cycles increments on every tick once ticks>48. This is recorded as a bug in §5.
- Drawing: backdrop 130..136 at (0,0) 640x480; artwork special; four main buttons at (25,280), (25,320), (25,360), (25,400), each 179x39 drawn with `GetMainMenuButtonRect(button,state)` (`Gfx_menu.cpp:1181-1207`); version text at (28,456) in Arial 7 (`TMainForm.cpp:3563-3578`).
- Interaction:
  - Create Account button: drawn 25..203 x 280..318; click test `click_x 30..210, click_y 280..320` (`Sys_mouse.cpp:4533-4605`); hover test x30..210 y282..318 (`Sys_mouse.cpp:728-731`). If not connected, activates client and sets `connect_for_create_account=1` (sound click inside the condition) and waits for `ShowPendingScreen`; if connected opens Create Account. Sound `SfxSound_ButtonClick` (2).
  - Play button: drawn 25,320 179x39; click x30..210 y320..360 (`Sys_mouse.cpp:4531-4532`); hover y322..358 (`732-735`). Calls `OpenLoginScreen` (`Sys_mouse.cpp:5312-5375`) which toggles connection/recovery/login and opens Login/Grid or waits. Sound click.
  - Credits button: click x30..210 y360..400 (`Sys_mouse.cpp:4519-4530`); hover y362..398 (`736-739`). Clears edits, sets `MenuScreen_Credits`, if credits not running calls `LoadMenuBackground`, `credits->Start()`, `SampleCreditNameColor()`. Sound click.
  - Exit button: click x30..210 y400..440 (`Sys_mouse.cpp:4488-4518`); hover y402..438 (`740-743`). Terminates app; no sound.
  - Adjacent click regions overlap by one pixel row (320,360,400 inclusive in both neighbours), so e.g. click_y 320 triggers both Play and Create Account handlers; hover bands have gaps.
  - Keys: Enter while Main sets `login_screen_delay=1` (`Sys_keyboard.cpp:206-223`); timer then calls `OpenLoginScreen` (`TMainForm.cpp:434,1259-1264`). Escape clears focused text; Tab moves focus if edits exist (none on Main). Copy/paste Ctrl+V only records chat flood and pastes if an edit is focused.
  - Right click and double click are not distinguished in menu handlers (`Mouser::HandleMouseDown` passes button but menu code ignores it).
- Limits/text: version line is `VersionString(major,minor,build,letter) + " -h: " + host + optional " -t: " + theme_name` (`TMainForm.cpp:3570-3575`), drawn as one line, no clipping.

### 2.3 Credits (`credits`, layer 100)

- Opens from the Credits button (`Sys_mouse.cpp:4519-4530`); returns to Main only through Play/Create/Exit or connection changes (there is no automatic substate return after the credits finish). `LoadMenuBackground` reloads the plain backdrop (erases artwork) and `CreditsController::Start` resets counters (`Ctrl_credits.cpp:117-123`).
- Credits data: built-in list in `Ctrl_credits.cpp:17-92` (seeded from DeobfuscateString literals plus theme author/co-authors). Each line has a style: `t` title (white), `h` heading (`0x28E6FA` → `#fae628`), `n` name (sampled `credit_name_color`, default `0xA1428` → `#28140a`, dark `0x78828C` → `#8c8278`), `s` subtitle (`0x808080`, size 10, indent 10). All use Arial 10 (`TMainForm.cpp:3691-3730`). `credit_name_color` is sampled from two background pixels (500,240)/(500,340) and conditions (`TMainForm.cpp:3767-3794`).
- Scrolling: `AnimationController::UpdateTimers` every 10th fast tick (`TMainForm.cpp:1355-1356`): new line after 1 tick for `h`, 22 for `t`, 10 otherwise; lines start at y 420 and move up 3 px per tick; lines removed once y <= 50; when all lines are added and `420 - 50 + 10 <= 3 * tick_counter` (tick_counter ≥127) it calls `LoadMainMenuScreen(true)` and stops (`Animationprotector.cpp:283-327`). Credits are drawn at x 340 + indent (`n` and `s` indent 10) with y from the shown_y list (`TMainForm.cpp:3698-3723`). When stopped the lines disappear (`is_running` check) and the new main artwork appears; the screen stays Credits.
- The four main buttons remain drawn/clickable while Credits is showing because `DrawMainMenuButtons` includes Credits (`TMainForm.cpp:3493-3496`, `Sys_mouse.cpp:722-744,4483-4605`). Clicking credits again while running does nothing except clear edits/play sound (restart only if not running).
- No clicks/text window/text editing on the credits themselves.

### 2.4 Create Account (`create-account`, layer 100)

- Opens from Main/Credits/Login/Grid/PasswordGrid main button (`Sys_mouse.cpp:4533-4605`; `Packetcontrols.cpp:734-790` when connection was needed). `LoadCreateAccountScreen` draws backdrop, seven label pieces from label sheet 112 (`Gfx_menu.cpp:527-565`), side artwork 161..168 at (42,140); labels stay under artwork. Six edits are added and the legal text window is opened over the form (`Sys_mouse.cpp:4561-4603`, `Packetcontrols.cpp:748-789`).
- Elements: labels at (580,362,20x20), (358,50,110x13), (360,102,61x13), (362,153,124x16), (362,243,124x15), (361,293,124x16), (361,344,70x14). Button “@” at (580,362) click x580..600 y363..383 (`Sys_mouse.cpp:4035-4040`); corner close 589,0; wide buttons Create at 358,416 and Cancel at 480,416 (`Gfx_menu.cpp:1210-1230`).
- Edits (positions from `Packetcontrols.h:18-24` and `Sys_mouse.cpp:4561-4595`):
  - Account Name (358,69,242x20): max 16, filter Alphanumeric, spaces allowed, no leading/double spaces, focus initially.
  - Password (358,120,242x20): max 16, Password filter, no spaces, password mode, strength shown.
  - Confirm Password (358,171,242x20): max 16, Password filter, no spaces, password mode.
  - Detail A (358,260,242x20): Letters filter, spaces allowed, no leading/double, max default 64.
  - Detail B (358,311,242x20): same as A.
  - Email (358,362,221x20): Email filter, no spaces, max default 64.
- Clicks: Create button region x358..476 y416..455 (`Sys_mouse.cpp:4041-4177`), hover x358..478 y416..455 (wider by 2 px). Checks all non-empty; shows Plain message boxes for wrong account (title/body from string table), leading/trailing space, too few distinct characters (`HasFewDistinctChars`), password mismatch, password problems 4/5/−1/−2/−3, invalid email, missing required fields, or account name <4 / password <6; otherwise disables create, requests account-name check, and later progress box. Cancel x480..598 y416..455 and corner close x594..624 slanted (`Sys_mouse.cpp:4178-4186,4025-4034`) stop progress, clear edits and load main. Plays click on create/cancel/corner; @ button click plays click.
- Text window: opens over this screen with 3 wrapped paragraphs, so until its OK is clicked, overlay branch (`is_text_window_open`) consumes clicks and blocks screen buttons (`Sys_mouse.cpp:452-455`, `Ctrl_menu.cpp:205-237`).
- Edits focus: clicking any edit focuses it with select sound (global `FormMouseDown` test listed in §4.4). Tab cycles edits with select sound. Typing filtered as in §3.
- Limits/text: longest name/password 16, detail/email 64 (soft keyboard path sets none so default 64). Password strength shown only on first password.

### 2.5 Login (`login`, layer 100) — soft keypad skipped layout

- When `GetSkipSoftpad()` is true (default), `OpenLoginScreen`/`ShowPendingScreen` sets `MenuScreen_Login`, adds two edits and draws the single lower panel at (266,284) over backdrop+artwork (`Packetcontrols.cpp:791-820`, `Sys_mouse.cpp:5341-5354`, `Gfxprotection.cpp:840-854`). The four main buttons remain drawn on the left.
- Edits: Account Name (402,309,141x20) and Password (402,340,141x20) from `Packetcontrols.cpp:804-805`; the direct `OpenLoginScreen` path uses y=308/339 instead (`Sys_mouse.cpp:5344-5345`) — 1 px difference. Account max 16, Alphanumeric, spaces allowed; Password max 16, Password filter, no spaces, password mode, initial focus Password if auto-account name configured else Account Name (`Packetcontrols.cpp:813-819`).
- Confirm controls (`Gfx_menu.cpp:1332-1352`): left Log In button at (360,394) sprite row 0, hover x360..450 y394..423; click x360..450 y394..426 (`Sys_mouse.cpp:4365-4383`) and requires `login_enabled` and both boxes non-empty; sends login and stores host/port/account. Right Cancel at (452,394) row 1; hover x452..542 y394..423, click same (`Sys_mouse.cpp:4429-4434`); clears edits and returns Main. Recovery row sprite (344,371,199x14) drawn from checkbox sheet with lit state under hover; its click/hover region is only x460..542 y374..389 (`Sys_mouse.cpp:4384-4388`, `633-636`), sends recover request with 2200 ms timeout and `ShowRecoverStep(0)` on reply. Sounds: login plays click only when actually sending; cancel/recover play no sound.
- Note: the client's click tests for Login use last mouse-move `x,y`, not `click_x, click_y` (`Sys_mouse.cpp:4367,4384,4429`). Right click behaves as left click. Double click is two clicks. Mouse wheel ignored.
- Esc clears focused text; Enter does not submit on menu (handleEditKeys sends linebreak/chat delay); Tab moves focus between the two boxes with select sound. The cancel-recovery path after 3 login failures returns to Main.

### 2.6 Account Name Grid (`account-name-grid`, layer 100) — soft keypad shown, name step

- `GetSkipSoftpad()` false: `MenuScreen_GridAccountName`, lower panel 200 at (266,284), one edit Account Name at (402,353,161x20), max 16; initial filter Letters, spaces allowed, focus (`Packetcontrols.cpp:821-830`, `Sys_mouse.cpp:5355-5362`). If returned after a login failure the filter is Email instead (`Packetproces.cpp:402-405`).
- Drawing: backdrop, artwork, lower panel, four main buttons, edit, confirm (row 4 at 382,391) and cancel (row 1 at 474,391) (`Gfx_menu.cpp:1360-1370`).
- Clicks/hover: The Continue button hover region is x382..472 y391..420 (`Sys_mouse.cpp:640-643`); however its click handler has **no coordinate test**: any click while this substate is active and the edit is non-empty reads/capitalises the name, picks a random grid cell 1..4, clears password/edits, loads password screen, switches to `MenuScreen_PasswordGrid` (`Sys_mouse.cpp:4401-4428`). This includes clicks on Cancel/recovery/main-menu areas; then the later cancel block below can immediately switch back to Main if the click was in x452..542 y394..423. Documented as a bug in §5.
- Cancel button drawn at 474,391; hover x474..564 y391..420; click region x452..542 y394..423 (`Sys_mouse.cpp:4429-4434`), returns Main. Recovery hidden hot area x460..542 y374..389 (`4384-4388`).
- Keys: Enter in edit does not continue (only linebreak/delay); typing allowed; Tab moves focus if only one edit? none? single edit => Tab toggles minimap per shared edit rule. There is no explicit Enter handler for this screen; the client's continue requires mouse click. Right/double/wheel as login.

### 2.7 Password Grid (`password-grid`, layer 100) — soft keypad shown, password step

- Entered from Account Name Grid (`Sys_mouse.cpp:4401-4428` or keyboard Enter path `Sys_keyboard.cpp:1426-1455`; both seed grid column/row random 1..4, clear password/edits, load password background with upper panel 201 at (266,184)). Four main buttons remain drawn on left.
- Drawing: upper panel, account name text at (450,261), masked password text at (450,305) (`Gfx_menu.cpp:660-676`), keypad cursor highlight and lit keys (`DrawKeyHighlights` `Gfx_menu.cpp:1301-1329`), confirm buttons row 2 at (382,391) and row 1 at (474,391) (`Gfx_menu.cpp:1355-1371`).
- Keypad: 6 columns x 6 rows (columns 0..5, rows 0..5) mapping `abc def / ghi jkl / mno pqr / stu vwx / yz0123 / 456789` (`Ctrl_menu.cpp:612-714`). Cursor blinks: `OnTimer` increments `cursor_blink`, wraps 9→0 (`Ctrl_menu.cpp:138-140`); when `cursor_blink > 4` (values 5..8) the cursor cell at (294+22*col, 250+20*row) is blitted from `GetKeyRect(col,row)` (`Gfx_menu.cpp:1307-1314`). There is no click on grid cells to move the cursor; clicking the whole grid area 289..423 x 240..374 opens the information message box with picture (`Sys_mouse.cpp:4438-4445`).
- Mouse controls:
  - Arrows/space/select/delete drawn lit from key sheet at fixed rects (`Gfx_menu.cpp:1315-1328`); hit tests are listed in §4.4. Up/down/left/right click areas are offset from their drawn pictures (e.g. up drawn at 464,334 23x20, click x464..486 y335..354); delete drawn at 548,283 15x15, click only x558..562 y284..298 (right 5 px). Clicking moves cursor/space/select/delete with sounds: arrows/select play `SfxSound_ItemPickup` (20) for arrows and `DialogButtonClick` (3) when selected password length becomes even (plus random cursor jump to col/row 1..4) or `ButtonClick` (2) when odd; space plays click; delete plays `SfxSound_Send` (19).
  - Confirm/Send button click x360..450 y388..417 and `login_enabled`; requires account name and password non-empty; sends lower-case login (`Sys_mouse.cpp:4390-4400`) and plays click. Cancel button click x452..542 y394..423 returns Main (`4429-4434`, no sound). Recovery hidden hot area same x460..542 y374..389 (`4384`).
  - Hover: confirm hover region x382..472 y391..420, cancel x474..564 y391..420; key lit hover regions match click areas except drawn offsets above (`Sys_mouse.cpp:640-679`).
- Keyboard: Enter adds selected letter (with 24-tick repeat gate); Backspace deletes last; arrows move cursor with 16-tick gate; typing any of `0,1,3,5,7,9,A..Z` opens the information+image message box (`Sys_keyboard.cpp:316-440`). Note digits 2,4,6,8 and arrow/numpad keys are not in that list; typing while message closed shows the same box as clicking the grid, and `caret_enabled` is turned off. ESC/Enter close message boxes globally.
- Limits: password max 16 characters (guard checks `Length() > 15` before append, so 16 allowed; comment says 16, constant `GRID_PASSWORD_LIMIT` is 15), spaces allowed via space key similarly; selected letter delay counter 4 initialized but not read elsewhere (dead). `letter_gap` none.

### 2.8 Password Reset (`password-reset`, layer 100, pages `enter-account`, `waiting`, `enter-code`, `new-password`)

- Opens from password recovery request reply (`Packetproces.cpp:470-481` calls `ShowRecoverStep(0)`; waiting step 1 set when RecoverAccepted message closes; step 2 after timer; step 3 after code accepted). `ShowRecoverStep` (`Ctrl_menu.cpp:779-830`) maps to pages: 0 = enter-account (background style 1), 1 = waiting (style 0), 2 = enter-code (style 2), 3 = new-password (style 3). Each load clears edits, loads background with that step, adds that step's one/two edit boxes, and sets caret.
- Background labels (`Gfx_menu.cpp:609-657`): step 1 label header at (362,283); step 2 code label at (362,283); step 3 password label at (362,283) and confirm label at (360,333); always field top (362,123), form lines at (357,140) and (357,240), translucent fill at (358,143) level 94 → opacity 37; side artwork 161..168 at (42,140).
- Text (`Gfx_menu.cpp:803-816`): title at (370,152); line 1 at (378,178) either “1. Enter your accountname.” when page enter-account or “1. Account: <name>” otherwise; lines at (378,192), (378,206), (378,220). Style menu (MS Sans Serif 8, #dcdcdc).
- Edits: enter-account Account Name (358,300,242x20) max 16 alphanumeric, spaces allowed; enter-code Code (358,300,80x20) max 7 alphanumeric code case (uppercase), no spaces; new-password New Password (358,300,242x20) max 16 password filter, password mode, strength on, no spaces; Confirm (358,351,242x20) max 16 same but no strength. All border/background visible.
- Controls (`Gfx_menu.cpp:1234-1263`): cursor arrow sprite from form_sheet `cursor_rect` at x=370 + ticks/20 (ticks wrap at >60 to 0; x 370..373) and y = 181 + 14 * recover_step (181/195/209/223); corner close 589,0; Confirm wide button (358,416) shown when page != waiting (`recover_step != 1`); Cancel wide button (480,416).
- Clicks/hover: Confirm click x358..476 y416..455 (`Sys_mouse.cpp:4237-4334`), hover x358..478 y416..455; corner close x594..624 slanted (`4335-4344`); old at-sign hot area x580..600 y353..373 (`4345-4350`) focuses the (non-existent) Email edit and types `@` (no visible effect); Cancel x480..598 y416..455 (`4351-4359`). Confirm action: page enter-account validates non-empty name (min 4) and sends reset request; page enter-code validates length 7 and sends code; page new-password validates matching/password problems and sends new password. Sounds: click on confirm/cancel/corner/at-sign; validation messages as in §2.10. Corner/cancel stop account progress, clear edits, load main menu and switch to Main; confirm is disabled during a request; if no recover reply arrives within 2200 ms, `StartRecoverTimeout` shows `ShowMessageBox(MessageBoxKind_RecoverNotice, "Account Recover", "The account recover feature is not supported on this server.")` (`Ctrl_menu.cpp:145-152`).
- Waiting step: after RecoverAccepted box closes, `recover_step=1`, `LoadPasswordResetScreen(0,false)` (no step labels), Confirm hidden; timer (`Ctrl_menu.cpp:164-173`) counts `recover_wait` (initialized 70 in ShowRecoverStep(0)) down and then moves to step 2 on next timer tick. No edit shown while waiting. `recover_wait` is not reset when entering step 1, so if step 1 begins after 70 timer ticks from step 0 it can advance immediately.
- Limits: account 16, code7, passwords16; text lengths one line; side artwork chosen randomly once per show (or reused).
- Keys: edits follow shared key rules (Tab moves between two boxes in new-password; Enter no submit); ESC clears focused edit; no click on password reset text.

### 2.9 Signup Code (`signup-code`, layer 100, pages `waiting`, `enter-code`)

- Opened by account confirm reply 1 → `ShowActivationStep(0)` (`Packetproces.cpp:554-558`, `Ctrl_menu.cpp:749-775`): page waiting (`activation_step=1`), background style 0, no edit, confirm hidden, cancel/corner present, `activation_wait=40` ticks; after 40 menu timer ticks it switches `activation_step=2` and calls `ShowActivationStep(1)` → page enter-code, background style 1, adds Code edit at (358,320,80x20) max7 alphanumeric, case Code (uppercase), no spaces, focus; `email_text_set=false` resets email scroll. Confirm shown when activation_step>=2. Wrong PIN reply sets activation_step=2 (`Packetproces.cpp:628-636`).
- Background (`Gfx_menu.cpp:568-606`): style 1 draws code label at (362,303); always header label (362,123), lines at (357,140), (357,210), (357,220), (357,270), translucent fills at (358,143) rect 241x67 and (358,224) rect 241x47 (level 94 → opacity 37); side artwork 42,140.
- Text (`Gfx_menu.cpp:835-863`): notice at (370,152) “A signup code has been send to your email.” (original spelling), account line (370,172), email label (370,186), email value at (416,186) (long emails >175 px scroll 26 characters; scroll tick advances every draw and resets at `10*len + 120`, start = (tick-50)/10 clamped to len-25), step lines at (378,232)/(378,246). Style menu.
- Controls (`Gfx_menu.cpp:1267-1298`): cursor arrow from form_sheet at x=369 + ticks/20 (369..372), y = 235 + 14*min(activation_step-1,1) (235 waiting, 249 enter-code); corner close 589,0; confirm wide button 358,416 only when activation_step>=2; cancel 480,416.
- Clicks/hover: Confirm click x358..476 y416..455 (`Sys_mouse.cpp:4190-4214`), hover x358..478 y416..455; corner close x594..624 slanted (`4215-4224`); Cancel x480..598 y416..455 (`4225-4233`). Confirm only acts when activation_step>=2 and `create_account_enabled`: code length <7 → plain message “Wrong PIN” / “Please enter the 7-digit code you received in your email.”, clears code and focuses it; otherwise disables create and sends account create packet with stored account details and code. Confirm always plays click even if step<2; corner/cancel play click.
- Limits: code 7; no other fields; background side artwork reused from account screen or random (`LoadSignupCodeScreen(..., false)` uses `side_artwork_id`); email scroll.

### 2.10 Menu message boxes (`menu-message-box`, layer 150, pages plain/progress/confirm/recover-notice/recover-accepted)

`MenuController::ShowMessageBox(kind,title,text)` (`Ctrl_menu.cpp:303-338`) sets `is_message_open`, clears image flag, one body line, kind/title, clears hovers; default `message_x=175, message_y=166` (`Ctrl_menu.h:6-7`, `Ctrl_menu.cpp:60-63`). Every kind uses the same 290x157 box background graphic 118 (`Gfx_menu.cpp:452-455`) and title/body drawing (`Gfx_menu.cpp:740-800`):

- Title at (60,26) style `popup-caption` (MS Sans Serif 10, #f0f0c8); body lines at (20,61) and (20,77) style `popup` (MS Sans Serif 10, #dcdcc8). If `message_shows_image`, text moves to x=100 and wrap width 170 instead of 250, and image from key_sheet `message_icon_rect` [181,41,252,99] (71x58) is drawn at (16,56). Long first line wraps at spaces into lines 0/1 (`Gfx_menu.cpp:755-792`); the algorithm scans backwards, drops a leading space on continuation, and overwrites lines[0]/lines[1] each draw. Line 2 is not wrapped from its own text. Title is not wrapped/truncated.
- Kinds (`Ctrl_menu.h:19-26`): Plain=1 (one OK button, sprite row 4 at x181,y113), Progress=2 (one button row 1 at x181,y113 + progress bar), Confirm=3 (two buttons: Cancel/No row 1 at x181,y113 and OK/Yes row 4 at x88,y113), RecoverNotice=4 and RecoverAccepted=5 (same drawing as plain, one OK button row 4 at x181,y113). For Confirm `ok_button` local becomes 1 (sprite row 1), for Progress `ok_button=1` + bar (`Gfx_menu.cpp:898-944`).
- Progress: track sprite `menu.progress-bar` (260x12) at (14,91) `Gfx_menu.cpp:918-919`; fill is `DDBLT_COLORFILL` `FillColor=0xDCDCB4` (`Gfx_menu.cpp:48`) → `#b4dcdc` at (16,93) width `GetAccountProgress()` (0..256) height 8 (`Gfx_menu.cpp:914-920`; `Animationprotector.cpp:698-728`: `reply_progress = waited / timeout * 256`, timeout seconds, then sends request/reopens signup). While the box is open the account timer counts; closing it first cancels the request (`Animationprotector.cpp:700-706`). Progress box is shown after account accepted without confirm mode with DialogText_AccountAccepted, or with confirm mode title "Account Validation"/body "Email validation required by server." (`Packetproces.cpp:644-658`).
- Confirm kind is opened by character deletion reply `OP_CHARACTER AC_SET` with title DialogText_DeleteCharacterSure and body `"Character '<name>' " + DialogText_DeleteCharacterSure` (`Packetproces.cpp:1290-1302`). Its second button sends `ConfirmCharacterDelete` and closes (`Sys_mouse.cpp:3585-3593`); the first/OK button closes without deleting (`Sys_mouse.cpp:3560-3584`).
- RecoverNotice/RecoverAccepted are used by recover replies (`Packetproces.cpp:482-531`): titles/bodies include "Account not found", "Account recover", "Too many attempts", "Recover Disabled", "Too Busy", "Wrong code", "Recovery Failed", "Recovery Complete"; the timeout message is "Account Recover"/"The account recover feature is not supported on this server." (`Ctrl_menu.cpp:150-151`). RecoverNotice OK over PasswordReset stops progress, clears edits, loads main menu and sets substate Main; RecoverAccepted OK sets recover_step=1, clears edits and loads password reset waiting background (`Sys_mouse.cpp:3567-3583`). On any other substate their OK just closes.
- Mouse: Click OK/close region x+182..270, y+114..140 (`Sys_mouse.cpp:3560-3564`); Confirm region x+89..177, y+114..140 (`3585-3588`). Hover uses same relative bounds (`Sys_mouse.cpp:466-481`). Dragged by pressing anywhere in box x..x+290, y..y+157 inclusive (`Ctrl_menu.cpp:480-487`), moved in `OnMouseMove` clamped x 0..350, y 0..323 (`Ctrl_menu.cpp:520-532`); dragging is started even on buttons because `OnMouseDown` runs before button tests, then button action fires same click. Sound `SfxSound_DialogButtonClick` (3) on close; no sound on Confirm.
- Keyboard: Enter (`Sys_keyboard.cpp:206-223`) and Escape (`255-265`) close any message box and set `caret_enabled=true`; Enter plays `DialogButtonClick`; Escape also plays `DialogButtonClick` and closes; neither runs the RecoverNotice/RecoverAccepted side effects, which live only in the `Sys_mouse` close-button handler. Documented in §5.
- `message_shows_image=true` only for keypad information box: title `{text:game.Information}`, body `{text:game.UseYourArrowkeysAnd}` (`Sys_mouse.cpp:4440-4444`, `Sys_keyboard.cpp:432-436`), so the key picture appears and text shifts.

### 2.11 Menu text window (`menu-text-window`, layer 140)

- Opened by `OpenTextWindow()` (`Ctrl_menu.cpp:205-237`) from Create Account (`Sys_mouse.cpp:4597`, `Packetcontrols.cpp:784`); default size 360x240, place 140,110. `OpenTextWindow` clears lines, resets scroll offset/bar position to 0, sets open true, clears all button hover flags; it does not reset x/y (position persists after dragging). `AddWrappedText(text, add_blank_line)` wraps at spaces to max width 280 with MS Sans Serif 8; adds blank line after paragraphs flagged true; first two legal paragraphs are added with true, third false (`Sys_mouse.cpp:4598-4603`).
- Drawing: background graphic 140 (`Gfx_menu.cpp:446-449`) 360x240. `DrawListBoxText` (`Gfx_menu.cpp:714-736`) draws up to 7 lines from `GetScrollOffset()` at x+30, y+70+16*row, style `dialog-soft` (MS Sans Serif 8, #b4b4b4); empty lines take a row but draw nothing. Controls (`Gfx_menu.cpp:866-895`): up arrow at x+320,y+66 (normal scroll icon 10, hover 11), down at y+170 (normal 8, hover 9), thumb at y+82+`text_scrollbar_position` (icon 7), OK small button row 4 at x+137,y+196 (hover row 4 lit). Longest visible line width 280; number of visible lines fixed 7; total lines unbounded (scroll offset max `line_count - 7`).
- Mouse: OnMouseDown checks thumb first (x+320..335, y+position+81..96; sets dragging thumb and grab offset), then form window drag, then text window: arrows x+320..335 y+66..81 and y+170..185 start held scrolling (`scroll_repeat_delay=4`), otherwise dragging the window from anywhere in x..x+360,y..y+240 (`Ctrl_menu.cpp:433-488`). `OnMouseMove` updates scroll arrow hover (x+320..335 y+66..81 / 170..185) and calls DragScrollbar (`Ctrl_menu.cpp:535-558`); thumb track 72 px (`MENU_THUMB_TRAVEL=72.0`, `Ctrl_menu.h:9`), thumb clamp 0..72, line offset = `(line_count - 7) * thumb_position / 72` truncated to int (`Ctrl_menu.cpp:560-582`). ScrollUp increments offset while >0 and moves thumb `72 * offset/(line_count-7)`; ScrollDown decrements while below line_count-7 (`Ctrl_menu.cpp:584-610`). Timer decrements repeat delay and scrolls held arrows each menu timer tick (`Ctrl_menu.cpp:111-121`). Hover mirror bounds same as click; no wheel on menu (`Sys_mouse.cpp:4613` only Game).
- OK button click/hover x+137..225, y+196..224 (`Sys_mouse.cpp:3549-3557`, `456-464`) closes text window, sets caret_enabled true, plays `SfxSound_DialogButtonClick`; hover region height29 vs drawn/click? Hit in data [137,196,89,29]. Dragged window clamps x 0..280, y 0..240 (`Ctrl_menu.cpp:494-506`); drag state starts before OK/arrow tests so pressing those also sets window drag, but mouse-up stops it. Dragging does not change scroll.
- Keys: no scrolling keys; ESC clears focused edits under overlay (edits behind exist on create account); Enter closes? On menu Enter only closes message boxes, not text window (`Sys_keyboard.cpp:206-223`); no keyboard close for text window. Clicking OK or closing? no close corner.

### 2.12 Create Character (`create-character`, layer 120, default rect 100,112,465x257, draggable bounds 0..171, 0..220)

- Opens from server CharacterReply_SessionBase (>=10) (`Packetproces.cpp:1355-1383`): loads panel 120, adds preview player at (0,0), positions re-preview initially at form_x+385, form_y+94, adds Name edit at form_x+113, form_y+38 132x20 (filter Letters, CaseMode_Name, no spaces, max `name_max_length` default12 clamped 12..14 from OP_LOGIN AC_CONFIG `Packetproces.cpp:356-369`, background/border hidden, text color popup_edits), focuses it, opens form kind CHARACTER_CREATE_DIALOG (`Sys_mouse.h:17`). Default form position from controller constructor is 100,112 (`Ctrl_menu.cpp:72-73`), but x/y persists from any earlier form drag because `OpenFormWindow` does not reset them.
- Drawing (`Gfx_menu.cpp:974-1093`, `TMainForm.cpp:3674-3681`): panel background at form origin; inside `DrawCreateCharacterControls` when form_kind==CHARACTER_CREATE_DIALOG:
  - Preview toggle at (429,46) slot_icons rect [76,14,87,30] (11x16), shift +11 x when `preview_hover`; hit/click x+430..445, y+44..66 (16x23).
  - Gender icon at (30,28) slot_icons 32x32: rect [0,0,32,32] for gender0, [32,0,64,32] for gender1. Click x+30..62, y+28..60 toggles gender; plays select.
  - 12 skin head sprites from stand_sheet `GetHeadRect(0,i)` at x=41+22*i, y=87, each 15x16 (file 8 graphic 101 rect [0,58*i,15,16]); lock icon slot_icons [72,23,76,31] at x+16,y+8 for each i>=skin_count; extra lock at (410,90) when selected skin>=skin_count; marker slot_icons [66,13,70,17] at x=47+22*skin,y=87. Click skin slots x=37+22*i..58+22*i, y=86..109 (22x24) selects even locked skin.
  - Hair arrows: left at (35,137) slot_icons GetArrowRect(left_arrow_state) arrow0 [65,0,7,11]/hover arrow1 [73,0,7,11] drawn only page>0; right at (297,137) arrow2 [81,0,7,11]/hover arrow3 [89,0,7,11] drawn when 8*page+8<hair_style_count. Hover/click boxes left x+25..44,y+125..161 and right x+292..313,y+125..161.
  - Hair preview surface `hair_styles` 252x32 (`Gfx_menu.cpp:131-148`, `1097-1178`): cache key gender/skin/page/hair color; clears to black (clear_fx FillColor 0); for style=8*page.. while <hair_style_count and shown<8: loads hair resources from library `GfxLibrary_FemaleHair` (gfx010) if gender==0 else `GfxLibrary_MaleHair` (gfx009): resource id `40*style + 4*hair_color + 101` then `+102`, drawn into 28x(27 or 29)-high `hair_rect` (top5, bottom32, bottom+=2 if gender0) at x=31*shown+6, y=2*gender; head from stand_sheet `GetHeadAndNeckRect(gender,skin)` (width15, height22 male/20 female; `Gfx_global_sprites.cpp:277-298`) at x=12+31*shown, y=2*gender+7; copies to screen at form+41, form+127 source rect 248x32. Click hair cells: x+45+31*slot .. +76+31*slot, y+127..160 (32x34, shifted 4 px right of drawn cells and one px taller); only selects if index < count; sound select.
  - Hair style marker at x=31*column+28, y=126 (marker 4x4), column = hair_style %8 with 0→8, only when `8*page < hair_style <= 8*page+8` and `hair_style <= hair_style_count`; base/default hair style is 1.
  - Hair color marker at x=66+22*color, y=165 (4x4); click swatches x=56+22*slot..77+22*slot, y=164..187 (22x24), slots0..9; marker and click are unrelated to background swatch positions; sound select.
  - Preview turn click region form+335..448, y+38..202 (114x165): rotates preview direction 0→1→2→3→0, sound select. It overlaps the skin/hair/color swatch clicks and both fire on one click because the code has a series of independent `if`s (except toggle vs turn are `if/else if`), so clicking a hair style also turns the preview.
  - OK and Cancel small buttons row 4 and row1 at form+79,216 and form+172,216 (90x28 drawn); hover/click region x+button_x..+button_x+88, y+216..242 (89x27, smaller than drawn); sounds click/dialog-click.
- Preview figure: `DrawPreviewPlayers(1)` after controls (`TMainForm.cpp:3680`) draws the preview at player x/y form+385,94 into rect 68x84 centered (form+351,76 to +419,160), shifted right 18 px for directions up/right (>Left) and mirrored for up/right (`Gfx_global_sprites.cpp:1184-1224`); file format figure element at [351,76,68,84] with direction value.
- Name edit drawn after form block by EditCanvas at (113,38,132x20) relative form; text color popup_edits (#dcc8b4), style popup-edits; case Name mode; max dynamic.
- Actions/limits: OK (enabled flag `create_character_enabled`) plays click; empty name does nothing visible; length<4 opens plain message Wrong Name and clears/focuses name; locked skin opens plain message "Skin Lock"/"The selected skin is not supported on this server, please pick another one."; otherwise disables create and sends character create with name/gender/hair_style/hair_color/skin. Cancel clears preview player, closes form, clears edits, plays dialog click. Dragging form: click inside form_x..+465,y..+257 inclusive starts drag (`Ctrl_menu.cpp:448-454`); moves clamp x0..171,y0..220 (`509-519`); edit and preview positions update on mouse move (`Sys_mouse.cpp:485-502`). `Sys_mouse.cpp` click tests for form controls use last mouse-move x/y, not click_x/click_y; right click same as left; wheel ignored; keys edit name via shared text rules and Tab/Enter as shared.

### 2.13 Change Password (`change-password`, layer 120, default rect 100,112,465x257, draggable 0..171,0..220)

- Opens from Character Select change-password button (`Sys_mouse.cpp:3968-4013`): `LoadChangePasswordPanel` graphic 121, adds four edits at form+200: Account Name y+39, Old Password y+76, New Password y+128, Confirm New Password y+166, width226,height20; all background/border hidden, text color popup_edits, max16; Account Name alphanumeric spaces allowed; three passwords Password filter, no spaces, Old/Retype not password-masked? Look at code: SetPasswordMode NewPassword true, ConfirmNewPassword true; OldPassword **not** set password mode! It uses CharFilter_Password but displays plain; note in differences. New password has strength shown. Sets account name spaces allowed, old/new/confirm false. Caret enabled true, clears edits, plays click, Focus AccountName, `OpenFormWindow(CHANGE_PASSWORD_DIALOG)` (`Sys_mouse.h:16`).
- Drawing: panel background at origin; labels in `DrawChangePasswordText` (`Gfx_menu.cpp:947-970`) at (40,40) "Account name", (40,78) "Current password", (40,130) "New password", (40,168) "Retype password" style dialog (MS Sans Serif8 #c8c8c8); OK/Cancel at (218,216) and (311,216) row4/row1 90x28 drawn, hit 89x27; labels drawn before buttons; edits drawn after form.
- Clicks: OK region form+218..306, y+216..242 (`Sys_mouse.cpp:3713-3809`); only if `change_password_enabled` and all four boxes non-empty; compares New vs Confirm → WrongPasswordTwo message + clears new/confirm; checks `GetPasswordProblem(NewPassword)` 4/5/−1/−2/−3 messages; on problem clears new/confirm; otherwise disables and sends change password with account, old, new. Sound click. Cancel form+311..399 y+216..242 closes form, removes preview player, clears edits, dialog click. Both use last mouse-move x/y.
- Edits focus/drag as create-character; dragging form updates positions in `Sys_mouse.cpp:485-495`; it calls `players->SetPreviewPosition` only for character create, not change password. No preview figure drawn (no preview player added, although shared `DrawPreviewPlayers(1)` runs it finds none).
- Limits: all four 16 chars; password problems and strength rules in §3.

### 2.14 Loading world overlay (`menu-loading`, layer 110)

- Triggered by `OP_PLAY AC_RESULT` WelcomeReply_FileCheck (1): sets `is_loading_world=true`, `loading_frame=0`, random `loading_tip` from 9 strings (indices 0..6 map `GetText(tip_index+369)`, 7 = GameText_ItsRecommendedToChange, 8 = GameText_MakeSureNooneIs`, `Packetproces.cpp:237-246`), creates/loads game graphics; `StartReplyTimeout`. Loading flags `map_needed`, `item_file_needed`, `npc_file_needed`, `skill_file_needed`, `class_file_needed`, `reserved_file_needed` are set from checksum mismatches in the file check packet (`Packetproces.cpp:149-224`) and cleared as each download part completes (`Packetproces.cpp:77-133`); `entering_game` set true when the world reply arrives at reply_timeout 12 (`Animationprotector.cpp:675-684`), `loading_frame` increments each `UpdateIntroAndDelays` and wraps at 8 (`Animationprotector.cpp:669-674`), spinner shows frame `loading_frame/2` (0..3) for 2 increments each. On reply_timeout>=150 (if still loading) game graphics freed, ServerBusy message shown, loading stopped (`Animationprotector.cpp:685-694`). WelcomeReply_EnterGame (2) stops loading, clears edits/players/effects/map items, enters game, frees menu graphics (`Packetproces.cpp:253-292`).
- Drawing (`TMainForm.cpp:3579-3673`): spinner get animation sheet graphic 133 source rect x=220*(loading_frame/2), y0, 220x127, drawn at (397,333). Status text at (410,341) style dialog-caption (MS Sans Serif 10, #f0f0c8), first true in priority order when entering: Map needed → GameText_UpdatingMap; Item → UpdatingItems; NPC → UpdatingNpcs; Skill → UpdatingSkills; Class → UpdatingClasses; Guild(reserved) → UpdatingGuilds; else if entering → LoadingGame; if not entering → Wait (even if flags true). Tip at (416,394) style dialog-soft (MS Sans Serif 8, #b4b4b4), wrapped at spaces to width 180, line height 16, as many lines as needed (no max); bug if a >180px tip has no space: loop draws/deletes zero and can hang (see §5).
- Interactions: `Sys_mouse.cpp:3545-3547` includes `is_loading_world` in the overlay branch that calls `menu->OnMouseDown` (so dragging message/text/form if open? normally none) and processes text window/message/form clicks if also open; while loading the menus' background buttons are not reachable because overlay branch takes precedence. No wheel/keys specific to loading; compression loading has no cancel button. `GetSubState` remains whatever screen was current (usually CharacterSelect after character login); loading overlay draws on top after base screen/controls. No sounds; tips/status text are transparent text over background (no message box).
- Page/value fields: `menu.loading.entering-game`, six needed flags, `menu.loading.tip`; label conditions encode exact priority.

### 2.15 Character Select (`character-select`, layer 100)

- Opens on `LoginReply_Ok` with matching challenge: clears edits/players/effects, `AddCharacterSlots()`, `LoadCharacterSelectScreen`, sets `MenuScreen_CharacterSelect`, plays `SfxSound_Notice`, enables login, `delete_armed_slot=0`, parses character list (`Packetproces.cpp:428-445`, `ParseCharacterList` 5294-5330). Slot players are fixed at (390,71), (390,195), (390,319), draw_group empty(0) when occupied, `Taken`(2) when empty (`Sys_players.cpp:1714-1740`, `Packetproces.cpp:5298-5311`); only occupied (!draw_group) have figures/names/numbers/badges and active login/delete.
- Drawing: backdrop, three slot frame graphics 111 at (334,36),(334,160),(334,284) 276x123, side artwork; controls (`Gfx_menu.cpp:1376-1461`): corner close 589,0; Change Password wide row3 at (452,416); New Character wide row0 at (332,416); three login small row2 at (485,93/217/341); three delete small row3 at (485,121/245/369); badge loop: if occupied badge_level==1 draw slot_icons [252,39,269,55] (17x16) at (handle.x+40,handle.y+62) = (430,133/257/381); >1 draw [233,39,250,55] (17x16); preview figures group0 rect 356,53/177/301 68x84; names centered at x=529 - textwidth/2 at y66/190/313, numbers at x356 y136/260/384 (`Gfx_menu.cpp:679-711`). All text style dialog-soft.
- Clicks (character-select branch uses `click_x/click_y` except some? Verify: lines3829 uses click_y/click_x, 3836 click_x.. yes; uses click coords; hover uses x/y):
  - corner close slanted region `((click_y>10 && <17 && 3*click_y+560>click_x) || (click_y>16 && <31 && click_y+594>click_x)) && click_x 594..624` (`Sys_mouse.cpp:3829-3835`): closes client socket if active, sets `is_loading_world=false`; does not change substate; no sound.
  - slot figure regions x345..450 y45..150 / y170..275 / y294..399 (`3836-3844`, `3860-3868`, `3884-3892`): increments that player's direction mod 4; sound select.
  - login buttons x485..585 y93..120 / 217..244 / 341..368 (`3845-3859`, `3869-3883`, `3893-3907`): requires cooldown==0 and occupied!draw_group; stores char name, plays click, sets cooldown=10 (`Sys_mouse.h:18`), clears file-needed and entering flags, selects character id on server. Hover lights button even when empty; empty slot click does nothing.
  - delete buttons x485..585 y121..148 / 245..272 / 369..396 (`3908-3927`, `3928-3947`, `3948-3967`): requires cooldown==0 and occupied; first click sets `delete_armed_slot=N` and opens Plain message box title DialogText_DeleteCharacterConfirm body `"Character '<name>' " + DialogText_DeleteCharacterConfirm` (no sound); second click while armed plays click, sets cooldown=10, closes form, asks server `RequestCharacterDelete(id)`. Server reply opens the Confirm message box (`Packetproces.cpp:1290-1302`).
  - Change Password x452..570 y416..456 (`3968-4013`): loads change password panel, sets change_password_enabled, clears edits, plays click, adds 4 edits, opens form. New Character x332..450 y416..456 (`4014-4021`): requires cooldown==0; clears edits, plays click, sets cooldown, `RequestCharacterCreate()`; server reply >=10 opens Create Character form. Hover bounds same rectangles as clicks.
- Keyboard: keys 1/2/3 (and Numpad1 selects first? code lines268-270 includes DIK_1/NUMPAD0/NUMPAD1; 2/NUMPAD2; 3/NUMPAD3) select occupied slot if no cooldown and no message/form/loading; plays click; same as login (`Sys_keyboard.cpp:266-310`). Enter/Escape from shared; no text edits on this screen unless form open.
- Limits: 3 slots, level/name lengths from server (name display centered, no clipping), cooldown10 `UpdateIntroAndDelays` calls while substate CharacterSelect (`Animationprotector.cpp:730-734`). `GetDrawGroup` returns empty=0 for occupied and taken=2 for empty; confusing naming but verified (`Sys_player.h:6-10`, `Play` parse).


## 3. Shared parts for everybody

### 3.1 Text boxes: Edits and EditCanvas

`Edit` (`Sys_edit.h:5-53`) is created with `focused=true`, `visible=true`, `editable=true`, `border_visible=true`, `background_visible=true`, `max_length=64`, `case_mode=0`, `char_filter=0` (no filter), `allow_spaces=true`, `no_double_spaces=false`, `no_leading_space=false`, `password=false`, `show_strength=false`, `text_color=default_text_color`, `multi_line=false`, `line_count=0`, `visible_line_count=0`, `scroll_offset=0`, `pending_scroll=-1`, `no leading` etc (`Sys_edit.cpp:15-49`). `Edits::AddEdit` unfocuses all existing boxes, inserts the new box focused and sets its `text_color` to the default `color_edits` (`Sys_edits.cpp:497-504`, `TMainForm.cpp:432`).

- Drawing (`Gfx_edits.cpp:107-382`): `EditCanvas` surface 410x20 loaded from gfx002 graphic `InterfaceBitmap_ResourceBitmap` = 173 (`Gfx_edits.cpp:20-26,89-104`, `Gfxprotection.h:80`), black transparent. Source rects: `GetBoxRect(width)` = `[0,0,width-3,20]` (width capped 298, so max 295), `end_rect=[297,0,3,20]`, `caret_rect=[302,2,2,10]`, `meter_rect=[313,0,49,19]`, `meter_back_rect=[321,1,40,1]`, `GetFillRect(level)` = `[370+0, 2*(level/2), 4*level, 1]` (level clamped 0..10, row 2*floor(level/2)) (`Gfx_edits.cpp:27-42,57-87`).
- Border: if `border_visible`, blit `GetBoxRect(edit.width)` at (x,y) and `end_rect` at (x+width-3,y) (`Gfx_edits.cpp:144-150`). `background_visible` has an empty `if` block: no background is drawn (`Gfx_edits.cpp:151-153`); all edits paint only border/text/caret. Text origin is edit.x+5, edit.y+3; text face always MS Sans Serif (face 1), size 8, color `edit.text_color` (`Gfx_edits.cpp:182-183,191`).
- Password mode: every character replaced by `*` before width measurement/drawing (`Gfx_edits.cpp:193-200`); text length still full. The masked string is used for clipping/caret width.
- Strength meter (`Gfx_edits.cpp:154-163,335-358`, `Sys_edits.cpp:302-390`): when `show_strength`, `AlphaBlt` the 49x19 `meter_rect` at (x+width-51,y+1) with level 25 (opacity 10); draw `meter_back_rect` at (x+width-46,y+height-3) then `GetFillRect(strength)` at same point (1 px tall fill, 4*strength px wide — note `GetFillRect` returns source rect from x=370 while destination is x+width-46, so fill is a 1-pixel-high strip from the sheet). Strength score: +1 per character past 6; +1 for any A-Z; +1 for any character >= 'a' (not bounded above, bug); +1 if any digit; +1 if any of `! _ + - * ^ @ &`; +1 if all four kinds (upper/lower/digit/symbol); kinds cap: <=1 kind caps at5, <=2 kinds caps at6 (7 if length>=16), max10 (`Sys_edits.cpp:304-390`). Strength label drawn at `x + (width-27) - TextWidth(label)/2`, y+2: `weak` up to4, `okay` 5-6, `good` 7-9, `strong` 10; when `redraw_ticks>0` also draws `len/max_length` at `x+(width-55)-TextWidth`,y+3 (`Sys_edits.cpp:90-93`, `Gfx_edits.cpp:340-357`). `redraw_ticks` is set to 2 on `TypeText` and decremented in `Edits::TimerTick` (`Sys_edits.cpp:91`, `31-63`).
- Single-line text clipping (`Gfx_edits.cpp:317-334`): if `TextWidth(text) < width-18`, draw whole text at x+5,y+3; otherwise compute `overflow = text_width - (width-18)`, accumulate character widths from 1 until `cut_width >= overflow`, then set `line_buffer = text.SubString(c, length)` (starts at char c, not c+1, so the visible text can still be wider than width-18 by up to one character) and draw that. No horizontal scroll offset; the right end stays visible, cursor is always at the end. `caret_x = TextWidth(line_buffer)+edit.x+7`, `caret_y = edit.y+5` (`Gfx_edits.cpp:360-376`); caret sprite is 2x10 at that point, only if focused && editable && `caret_blink_on` && `caret_enabled` (`Gfx_edits.cpp:360-367,127-130`). Blink toggles in `Edits::TimerTick` every slow edit tick (`TMainForm.cpp:1442`, every 100th fast timer tick); focused box dirty marked each tick.
- Multi-line (`Gfx_edits.cpp:206-314`): `line_height = TextHeight("T")`, `max_lines = (height - line_height)/(line_height+3)`. Text split at width `edit.width-18` or `\r` (CR, char13; `TypeLineBreak` appends CR only in multi-line); trailing CR sets `ends_in_return=true` and suppresses the final blank line; if lines exceed max, `first_line = line_count - max_lines - scroll_offset` clamped>=0; draws from first_line up to `lines->Count - scroll_offset` with stride `line_height+3` starting y+3, x+5; updates `first_visible_line`, `line_count`, `visible_line_count`. `scroll_offset` counts lines back from end; `ScrollUp` increments (scroll toward older text) capped `line_count-visible_line_count`, `ScrollDown` decrements (`Sys_edits.cpp:770-850`); `SetText` sets scroll_offset=10000 to jump to end (`1052-1065`); `SetPendingScroll` applied when visible line count is set (`785-795,879-902`); `SetScrollOffset` clamps (`797-816`). Typing/Backspace/ClearFocusedText reset multi-line scroll to0. Menu has no multi-line edit; this is shared client behaviour.
- Caret/typing/filters/case (`Sys_edits.cpp:76-300`):
  - `TypeText` only acts if focused, editable, and text length < max_length; types each char through TypeChar (which again checks length < max_length per char); sets `redraw_ticks=2`; applies case mode (below); change_notify marks changed. It always inserts at the end (no cursor position; left/right/delete/home/end are not handled by edits).
  - `TypeChar`: rejects space at start when `no_leading_space` and after space when `no_double_spaces`; if numeric, only '0'..'9': if max_value<10 replaces the whole text with the digit, else appends; clamps `StrToInt(text)` to `max_value` (does not check min here); breaks. For space, appends only if `allow_spaces`, breaks. With `char_filter` 0 appends any char. Filters are cumulative `<=`: filter <=5 (Letters) allows A-Z/a-z; <=4 (Alphanumeric) additionally 0-9; <=3 (Password) additionally symbols `#`..`&`, `!`, `_`, `+`, `-`, `*`, `^`, `@`, `&`; <=2 (Email) additionally `.`; <=1 (Printable) allows any `!`..`~`. So enum values 5 Letters, 4 Alphanumeric, 3 Password, 2 Email, 1 Printable. Note char_filter is not applied to spaces (spaces are decided before filter) and `TypeChar` never enforces `no_leading_space`/`no_double_spaces` for pasted strings other than per char.
  - Case modes (`Sys_edits.cpp:94-127`, `Sys_edits.h:29-37`): 0 None; 1 Upper (`UpperCase(text)`); 2 Lower; 3 CapitalFirst (uppercases char1 only); 4 Code (`UpperCase(text)`); 5 Name: uppercases char1, then scans: uppercase letters count up to two allowed (second capital only if not immediately after a capital/space via `after_space` flag), further uppercase lowercased; lowercase/digit/sign resets `after_space=false` (see exact code lines104-127). Applied after every TypeText to the whole text; TypeChar alone when called directly does not apply case.
  - `TypeLineBreak`: focused/editable and length<max_length; if multi_line appends char13 and resets scroll_offset=0; change_notify marks changed.
  - `ClearFocusedText`: clears focused editable text (or resets numeric to `min_value`), returns whether changed; multi-line scroll reset; called by Escape on menu and by game commands.
  - `Backspace`: removes last char of focused editable text, sets dirty, resets multi-line scroll; repeat in keyboard handler after initial 64 fast ticks then every 16 (`Sys_keyboard.cpp:2475-2487`).
  - Focus: click hit test in `TMainForm::FormMouseDown` uses inclusive `X >= x && X <= x+width` and `Y >= y && Y <= y+height` (width+1 x height+1 pixels), only when `caret_enabled`, focuses the edit and plays `SfxSound_Select` (`TMainForm.cpp:1142-1156`). Tab in `HandleEditKeys` (`Sys_keyboard.cpp:919-947`) cycles focus with `FocusNext` and select sound; if only one edit and not Alt, Tab toggles minimap (global behaviour, happens on menu screens with one edit too); wait 60 fast ticks. Enter in HandleEditKeys (`948-960` and `HandleTypedKeys:2468-2473`) adds line break/submits chat, not menu form; Escape in HandleMenuKeys (`255-265`) clears focused text. Ctrl+V pastes clipboard up to 64 chars if `IsChatAllowed()` and records chat message (`Sys_keyboard.cpp:227-253`). Numpad digits/point type only on menu (`2387-2467`).
  - Validation helpers: `HasFewDistinctChars` returns true when <3 different chars (including empty) (`Sys_edits.cpp:1105-1137`); `GetPasswordProblem` length<6 →4, few distinct →5, no A-Z → −1, no char >= 'a' (unbounded bug) → −2, no digit or listed symbol → −3, returns0 (or −100 if id missing) (`393-495`); `IsValidEmail` requires length>=5, an '@' at index>=2 and a '.' after any '@' (`1139-1156`).
  - Chat lock helper hides/edits chat box for 150 slow ticks (`1158-1172`) — game only.

### 3.2 Fonts (Fonts.cpp)

`Fonts::DrawString(x,y,text)` uses a VCL `TCanvas` with `Font->Color = (TColor)color` (`0x00BBGGRR`), `Font->Size` in points, face mapping `face` 0 = `"Arial"`, 1 = `"MS Sans Serif"`, 2 = `"Forte"`; any other value leaves the previous face (`Fonts.cpp:58-83`). Underline is controlled by `is_underlined` and reset after one DrawString (`Fonts.cpp:74-80`). `TextWidth`/`TextHeight` use the same face/size selection and return 0 when drawing is disabled (`Fonts.cpp:105-137`). The only text colour transforms are `DarkenColor` halving each R/G/B channel in place (`Fonts.cpp:144-151`, used by game captcha) and per-draw `color` values. Loaded `TColor` values are `0xBBGGRR` and every theme conversion is in `theme.toml`; fixed-colour menu styles (`credits*`) are in `theme.menu.toml`. Font styles used by the client and exported by name: `dialog`, `dialog-soft`, `dialog-caption`, `dialog-link`, `dialog-link-over`, `popup`, `popup-caption`, `popup-edits`, `panel`, `panel-list`, `menu`, `menu-version`, `chat-*`, `locker-item`, `locker-item-highlight`, `top-bar`, `bottom-bar`, `edits`, `chat-edit` and the six `credits*` styles. Face 0 is Arial (points 7/10), face 1 MS Sans Serif (8/10), face 2 Forte is defined but unused in menu.

### 3.3 Scroll bars and the DEFINE_ macros

- `DEFINE_GET_SCROLL_ICON_RECT(Class)` in `Tmainform.h:262-272`: scroll sheet cut `[0, 15*icon, 16, 15]` from gfx002 graphic 129 (surface 16x330, icons 0..21). Used for all panel/window scroll arrows and thumbs; `GetScrollIconRect(0)` is a 16x15 thumb, icon numbers at pairs (3/4 up hover,1/2 down hover, etc.).
- `DEFINE_GET_CORNER_BUTTON_RECT(Class)` in `Gfx_interface.h:262-272`: corner button cut `[0, 53*state, 50, 53]`; used by MenuGraphics corner button (gfx001 graphic 124) and InterfaceGraphics has its own variant `[0,22*tab,39,22]` (gfx002 graphic 139).
- Shared scroll logic macros:
  - `DEFINE_TICK(Class)` (`Tmainform.h:369-382`): if `scroll_repeat_delay>0` decrement and return; else call `ScrollUp()` when `scroll_up_held` and `ScrollDown()` when `scroll_down_held`. MenuController implements the same manually in `OnTimer` (`Ctrl_menu.cpp:111-121`) with `scroll_repeat_delay=4` on mouse down.
  - `DEFINE_HELP_UPDATE_SCROLL_HOVER(Class)` (`Tmainform.h:385-433`): calls `DragScrollThumb(y)` first every mouse move, then checks x 569..585 and y350..365 (up) / y432..447 (down); entering sets `scroll_up_held`/`down_held`, leaving clears held and hover, and changes mark `scroll_dirty`. Several controllers define custom equivalents (`DEFINE_SHOP_UPDATE_SCROLL_HOVER`, `DEFINE_UPDATE_SCROLL_HOVER` in `Ctrl_inn.h/Ctrl_law.h` etc.).
  - `DEFINE_DRAG_SCROLL_THUMB(Class)` (`Ctrl_trade.h:91-120`): while `thumb_grabbed`, thumb offset = `y - thumb_grab_offset - window_y`, clamped 0..152 (track length `NPC_THUMB_TRAVEL`), if page>=4 and line_count>12 sets `top_line = (line_count-12) * thumb_offset / 152.0` truncated; stores offset and marks changed/redraw. `DEFINE_SCROLL_UP/DOWN` (`Ctrl_trade.h:123-162`) scroll one line (page>=4, lines>12, top_line 0..line_count-12) and set thumb to `152 * top_line/(line_count-12)`. Memo/report variants (`DEFINE_MEMO_*`, `Ctrl_trade.h:165-230`) do the same without page>=4. Skill/spell grid variants (`Ctrl_skills.h:101-166`) use 4 rows visible? `row_count=4`, `top_row` range0..2 (`row_count-2`), track travel `GRID_THUMB_TRAVEL`, thumb clamp0..68, marks dirty/buttons_dirty.
  - `DEFINE_TEST_AND_CLEAR_SCROLL_DIRTY`/`LIST_DIRTY`/`DRAG_DIRTY`/`BUTTONS_DIRTY` (`Tmainform.h:435-475`, `Ctrl_skills.cpp:433`) just reset and report a dirty flag.
  - Menu text window uses its own copy of the same rules: 7 visible lines, track 72 px (`MENU_THUMB_TRAVEL`), thumb region 16x16 at y+81..96 while drawn 16x15 at y+82..96, held arrow repeat delay4, drag offset `mouse_y - mouse_y0` (`Ctrl_menu.cpp:431-610`). Chat panel uses 50-px bar positions and 7 visible lines, scrollbar straddling 0..50 etc (`Ctrl_chat.cpp:199-300,920-982`); wheel is handled only in `ScreenMode_Game` (`Sys_mouse.cpp:4613-4795`), so **menu screen has no wheel scrolling**.
- All scroll thumb lost-motion hit boxes include the 1-2 px margins around the 15-px-high sprite; window scroll positions persist while the window stays open and menu scroll offset persists after text is cleared/reset by OpenTextWindow.

### 3.4 Window dragging and click routing when windows overlap

- Draggable windows are the create-character/change-password form (465x257), the text window (360x240), and the message box (290x157). They share one `is_dragging_window` and `dragged_window` state in `MenuController` (`Ctrl_menu.h:133-137`). On mouse down in `Sys_mouse.cpp:3545-3548` the menu controller's `OnMouseDown(click_x, click_y)` runs **before** any button click tests:
  1. If text window open: presses in thumb rect x+320..335, y+position+81..96 set `is_dragging_thumb=true`, grab offset `y - position - window_y`, and call `DragScrollbar`.
  2. If form open and press in form_x..+465 & form_y..+257 inclusive: sets `dragged_window=Form`, offsets from form.
  3. If text window open and press within x..+360 & y..+240 inclusive: arrow rects x+320..335 y+66..81 / y+170..185 set `scrolling_up/down=true`, `scroll_repeat_delay=4`, call ScrollUp/Down; if not dragging thumb sets `dragged_window=TextWindow` (overriding form drag from step 2).
  4. If message open and press within x..+290 & y..+157 inclusive: sets `dragged_window=MessageBox` (overriding text/form drag).
  So drag priority is message box > text window > form; thumb drag remains true independently (but a simultaneously active window drag only moves the last-wins window). `OnMouseMove` (`Ctrl_menu.cpp:491-533`) first calls `UpdateScrollbarHover` (which also drags thumb whenever `is_dragging_thumb` is true, even if another window was assigned), then moves whichever `dragged_window` is set, clamping: text x0..280,y0..240; form x0..171,y0..220; message x0..350,y0..323. `Sys_mouse.cpp:4798-4800` calls `MenuController::StopDragging` on mouse up, clearing held scroll flags, thumb drag and window drag (`Ctrl_menu.cpp:740-746`). The client drags from any pixel in the window including its buttons/controls (down starts drag and the click handler still fires); no title bar-only rule. Positions persist in controller fields across close/reopen.
- Overlay click routing (`Sys_mouse.cpp:3543-3600`): if any of `is_message_open || is_text_window_open || is_form_open || is_loading_world`, the **whole** click goes to the overlay branch; the base screen's controls are not tested at all. Within the overlay branch, after `OnMouseDown`, click tests run in this order:
  1. Text-window OK (x+137..225, y+196..224) — checked before message box, so if message overlaps text window both OK handlers can fire. Closes text window, dialog click, `caret_enabled=true`.
  2. Message box close (x+182..270,y+114..140) any kind; RecoverNotice over PasswordReset return to Main, RecoverAccepted start waiting step; sets `is_message_open=false`, caret true, dialog click.
  3. Message box confirm (x+89..177,y+114..140) only when kind Confirm; sends delete confirm, closes, caret true (no sound). This check is inside same `if (is_message_open)` after close button; if a message is Confirm and click falls in both? rectangles don't overlap (88..177 vs181..270).
  4. Form branch only when `is_form_open && !is_message_open`: all form controls (create character swatch/turn/preview/ok/cancel, or change password ok/cancel). If both form and text window are open, text-window OK is checked first but form controls are still in a separate `if` later (not else), so overlapping regions can both fire; form itself is not hidden by text window. All form clicks use last mouse-move x/y instead of click coordinates (`Sys_mouse.cpp:3599-3814`).
  5. Note `is_loading_world` enters this branch too, so while loading any open windows' controls still route, but base screen clicks do not.
- Base screen routing when no overlay: `Sys_mouse.cpp:3823-4608` tests in substate order: CharacterSelect (3827), otherwise CreateAccount (4023), SignupCode (4188), PasswordReset (4235), then Login/Grid/PasswordGrid block (4361), then PasswordGrid keypad block (4436), then Main/Credits/Login/Grid/PasswordGrid main menu buttons (4483). These are sequential `if`s, not `else-if`, so e.g. on PasswordGrid a click can also match main menu buttons only if regions overlap (they don't), but a click at borders of main menu buttons fires two handlers because the rectangles overlap by one row (see §2.2). On CreateAccount the automatically opened text window triggers overlay branch, hiding Create/Cancel/etc until OK clicked. Right-click is treated identically to left-click in every menu handler (`button` parameter is ignored); no double-click or drop handling exists in the menu area; mouse wheel is ignored on menu; drag images/drop only apply to game (`Sys_mouse.cpp:4613-5114`).
- Hover routing: `Mouser::HandleMove` (`Sys_mouse.cpp:450-745`) has two exclusive branches: if overlay (message/text/form/loading) it updates text-window OK hover, message button hovers, form positions/hover flags (only while no message open), and calls `menu->OnMouseMove` which updates scrollbar drag/arrow hover; else it updates screen button hovers and keypad key hover flags. Dead hover flags `gender_arrow_hover`, `hair_style_arrow_hover`, `hair_color_arrow_hover`, `skin_arrow_hover` are still computed (`Sys_mouse.cpp:503-531`) but never read. Hover and click regions differ in many places; all are listed per test in §4.4 and differences in §5.
- Screen-level placement: layers in data follow the render order above (base < loading < form < text window < message). Edits are drawn after forms and screen controls, before credits/text-window/message; therefore an open message box sits above edits and text window, but clicks to text-window OK are checked first as noted.

### 3.5 Shared cut-outs and theme inventory

`sprites.common.toml` contains 1,157 entries made from every getter of InterfaceGraphics, GameGraphics and MenuGraphics:

- MenuGraphics: `menu.key-<column>-<row>` (0..5 x 0..5 from grid positions), `menu.scroll-icon-7..11`, `menu.main-menu-button-0..3` (hover), `menu.wide-button-0,1,3,4` (hover; 2 never used), `menu.small-button-0..4` (hover), `menu.corner-button` (hover), `menu.arrow-0..3`, `menu.checkbox-0/1`.
- GameGraphics: `game.button-1,3..9` (hover; 0 and 2 never used), `game.icon-0..5,8..24` (6,7 unused), `game.paperdoll-frame-0..1`, `game.popup-item-0..7`, `game.list-box-body-2,3,4,5,9`, `game.list-box-footer-0..2`.
- InterfaceGraphics: `iface.chat-tab-0..6`, `iface.damage-digit-<style>-<digit>` (style 0..4, digit 0..9), `iface.miss-0..4`, `iface.health-bar-fill-<color>-<length>` (color 0,1,2,4,5; length 0..36, the 0..100 percent * 0.36 range), `iface.status-bar-fill-<bar>-<segments>` (bar 0..3, 0..20 segments), `iface.list-icon-0-0..5` and `1-0`, `iface.tab-button-0..10` (hover), `iface.setting-marker` (hover), `iface.raise-button-0/1`, `iface.chat-mode-icon-0..8`, `iface.small-icon--1,0..7,9..23`, `iface.corner-button` (hover), `iface.small-button-0/1`, `iface.minimap-tile-<row>-<edge>` (six used), `iface.list-icon-inner-<row>-<col>` (25 used: row0 cols4,5,7,8,9; row1 2,3,9,10; row3 0..7; row4 0..7), `iface.list-icon-mark-<row>-<col>` (17 used: row1 4..8; row2 0..10; row3 8), `iface.minimap-mark-<row>-<col>` (18 used: row1 4..8; row2 0..10; row3 1,8), `iface.status-icon-low-<row>-<col>` (17 used: row0 0,1,3..10; row1 0..3,9,10; row3 0), `iface.marker-2-<direction>` (0..3), `iface.element-icon-1..6`, `iface.weakness-icon-0..6`, `iface.popup-frame`, `iface.bar-row-0`, `iface.percent-bar-<percent>-<row>` (rows0..2 all percents0..100 and row3 percent100 — 304 entries), `iface.cell-<effect>-<direction>` (effects0,1,2,3,4,5,7,8 x dirs0..3), `iface.list-mode-icon-0..3`, `iface.back` (dynamic GetBackRect crop of the filled dark panel surface; see gap), `iface.status-icon-0..5` plus `-false`/`-0` aliases (normal-size used), `iface.wide-cell-0..4`, `iface.group-icon-0..2`, `iface.spell-progress-1..100` (width = int(progress * HEALTH_BAR_SCALE=0.36)), `iface.slot-highlight-1/2`, `iface.spell-slot-label-0..15`, `iface.spell-slot-frame-1/2`, `iface.skill-slot-frame-1/2`, `iface.inventory-button-2/3` (hover), `iface.small-tab-button-0/1` (hover), `iface.inventory-wide-button-0..3`, `iface.wide-icon-0..59` (60 emote frames; `emote_frame` runs 0..3 per 4-frame emote after starting at -1).
- Rule checks: hover argument (state) is stripped from the key and stored as `[sprite.states] hover`; all other arguments stay as numeric suffix. Non-hover states that are discrete alternatives (checkbox checked, raise blink, spell/skill frame states) were given separate keys rather than hidden aliases. `iface.status-icon-<n>` bare aliases are included alongside `-false`/`-0` because the only call passes `small_icon=false`; `tile-cursor`, `scroll-icons`, `control-sheet` etc use the graphic ids from `Gfxprotection.h` (gfx001 file1, gfx002 file2). `sprites.menu.toml` holds 108 menu-specific sprites: 7 backdrops, panels, label/form sheet pieces, boxes, slot-icons pieces, key-sheet key overlays, loading frames/spinner, intro logo, 4×12 head/head-and-neck cuts from body sheet file8 graphic101, and aliases for hovered arrows/scroll controls/checkbox row.
- Theme: 27 colours from `Filethemes.cpp:21-47` (`menu`, `menu-version`, `edits`, `chat-edit`, `top-bar`, `bottom-bar`, `dialog`, `dialog-soft`, `dialog-caption`, `dialog-link-over`, `dialog-link`, `popup-caption`, `popup`, `popup-edits`, `locker-item`, `locker-item-highlight`, `panel`, `panel-list`, `chat-default`, `chat-private`, `chat-system`, `chat-warning`, `chat-global`, `chat-admin`, `chat-tab`, `chat-tab-active`, `chat-tab-highlight`) and matching styles (`theme.toml`): MS Sans Serif 8 for dialog/dialog-soft/panel/menu/links/chat/locker/edits; MS Sans Serif 10 for dialog-caption/popup/popup-caption; Arial 7 for menu-version/bottom-bar; Arial 10 for credits styles in `theme.menu.toml`.

## 4. Coverage

### 4.0 Data counts

`python3 gui-check.py` on the folder reports `331 elements, 1265 sprites, 88 values, 58 actions` and no messages. The tables below use grep over the source files; every listed call/test is mapped to the element id in the delivered screen files (ids qualified by screen file name when needed). Screen names are the file stems.
### 4.1 Direct drawing calls

Grep for `BltFast|AlphaBlt|Blt[[:space:]]*\(|DrawString` in the menu scope found **155** calls in `Gfx_menu.cpp`, **19** in the menu/intro render region of `TMainForm.cpp`, **10** in `Gfx_edits.cpp` and **0** in `Gfx_intro.cpp`: **184** direct calls, **184** covered (0 gaps).

| File:line | Call | Element id |
|---|---|---|
| Gfx_menu.cpp:490 | `background->BltFast(x, y, artwork, &source_rect, DDBLTFAST_SRCCOLORKEY \| DDBLTFA` | artwork (all screens that draw artwork) |
| Gfx_menu.cpp:501 | `background->BltFast(x, y, upper_panel, &source_rect, DDBLTFAST_WAIT);` | password-grid.upper-panel |
| Gfx_menu.cpp:512 | `background->BltFast(x, y, lower_panel, &source_rect, DDBLTFAST_WAIT);` | login.lower-panel / account-name-grid.lower-panel |
| Gfx_menu.cpp:523 | `background->BltFast(x, y, slot_frame, &source_rect, DDBLTFAST_WAIT);` | character-select.slot-frame-1..3 |
| Gfx_menu.cpp:534 | `background->BltFast(580, 362, label_sheet, &label_left, DDBLTFAST_SRCCOLORKEY \| ` | create-account.label-account-name |
| Gfx_menu.cpp:539 | `background->BltFast(358, 50, label_sheet, &label_left, DDBLTFAST_SRCCOLORKEY \| D` | create-account.label-account-name |
| Gfx_menu.cpp:544 | `background->BltFast(360, 102, label_sheet, &label_left, DDBLTFAST_SRCCOLORKEY \| ` | create-account.label-password |
| Gfx_menu.cpp:549 | `background->BltFast(362, 153, label_sheet, &label_left, DDBLTFAST_SRCCOLORKEY \| ` | create-account.label-confirm-password |
| Gfx_menu.cpp:554 | `background->BltFast(362, 243, label_sheet, &label_left, DDBLTFAST_SRCCOLORKEY \| ` | create-account.label-detail-a |
| Gfx_menu.cpp:559 | `background->BltFast(361, 293, label_sheet, &label_left, DDBLTFAST_SRCCOLORKEY \| ` | create-account.label-detail-b |
| Gfx_menu.cpp:564 | `background->BltFast(361, 344, label_sheet, &label_left, DDBLTFAST_SRCCOLORKEY \| ` | create-account.label-email |
| Gfx_menu.cpp:577 | `background->BltFast(362, 303, form_sheet, &rect, DDBLTFAST_SRCCOLORKEY \| DDBLTFA` | signup-code.label-code |
| Gfx_menu.cpp:583 | `background->BltFast(362, 123, label_sheet, &rect, DDBLTFAST_SRCCOLORKEY \| DDBLTF` | signup-code.label-header |
| Gfx_menu.cpp:588 | `background->BltFast(357, 140, form_sheet, &rect, DDBLTFAST_SRCCOLORKEY \| DDBLTFA` | signup-code.form-line-1 |
| Gfx_menu.cpp:589 | `background->BltFast(357, 210, form_sheet, &rect, DDBLTFAST_SRCCOLORKEY \| DDBLTFA` | signup-code.form-line-2 |
| Gfx_menu.cpp:594 | `MainForm->blitter->AlphaBlt(358, 143, background, form_sheet, &rect, 94);` | signup-code.form-fill-top |
| Gfx_menu.cpp:599 | `background->BltFast(357, 220, form_sheet, &rect, DDBLTFAST_SRCCOLORKEY \| DDBLTFA` | signup-code.form-line-3 |
| Gfx_menu.cpp:600 | `background->BltFast(357, 270, form_sheet, &rect, DDBLTFAST_SRCCOLORKEY \| DDBLTFA` | signup-code.form-line-4 |
| Gfx_menu.cpp:605 | `MainForm->blitter->AlphaBlt(358, 224, background, form_sheet, &rect, 94);` | signup-code.form-fill-bottom |
| Gfx_menu.cpp:618 | `background->BltFast(362, 283, label_sheet, &rect, DDBLTFAST_SRCCOLORKEY \| DDBLTF` | password-reset.label-account-name |
| Gfx_menu.cpp:626 | `background->BltFast(362, 283, form_sheet, &rect, DDBLTFAST_SRCCOLORKEY \| DDBLTFA` | password-reset.label-code |
| Gfx_menu.cpp:634 | `background->BltFast(362, 283, label_sheet, &rect, DDBLTFAST_SRCCOLORKEY \| DDBLTF` | password-reset.label-password |
| Gfx_menu.cpp:639 | `background->BltFast(360, 333, label_sheet, &rect, DDBLTFAST_SRCCOLORKEY \| DDBLTF` | password-reset.label-confirm-password |
| Gfx_menu.cpp:645 | `background->BltFast(362, 123, form_sheet, &rect, DDBLTFAST_SRCCOLORKEY \| DDBLTFA` | password-reset.form-field-top |
| Gfx_menu.cpp:650 | `background->BltFast(357, 140, form_sheet, &rect, DDBLTFAST_SRCCOLORKEY \| DDBLTFA` | password-reset.form-line-1 |
| Gfx_menu.cpp:651 | `background->BltFast(357, 240, form_sheet, &rect, DDBLTFAST_SRCCOLORKEY \| DDBLTFA` | password-reset.form-line-2 |
| Gfx_menu.cpp:656 | `MainForm->blitter->AlphaBlt(358, 143, background, form_sheet, &rect, 94);` | password-reset.form-fill |
| Gfx_menu.cpp:666 | `MainForm->fonts->DrawString(450, 261, MainForm->animation->menu->account_name);` | password-grid.account-name |
| Gfx_menu.cpp:674 | `MainForm->fonts->DrawString(450, 305, masked_password);` | password-grid.password-shown |
| Gfx_menu.cpp:695 | `MainForm->fonts->DrawString(name_x, 66, handle.name);` | character-select.name-1 |
| Gfx_menu.cpp:696 | `MainForm->fonts->DrawString(356, 136, IntToStr(handle.display_number));` | character-select.number-1 |
| Gfx_menu.cpp:700 | `MainForm->fonts->DrawString(name_x, 190, handle.name);` | character-select.name-2 |
| Gfx_menu.cpp:701 | `MainForm->fonts->DrawString(356, 260, IntToStr(handle.display_number));` | character-select.number-2 |
| Gfx_menu.cpp:705 | `MainForm->fonts->DrawString(name_x, 313, handle.name);` | character-select.name-3 |
| Gfx_menu.cpp:706 | `MainForm->fonts->DrawString(356, 384, IntToStr(handle.display_number));` | character-select.number-3 |
| Gfx_menu.cpp:732 | `MainForm->fonts->DrawString(text_x, text_y, entry);` | menu-text-window.line-text (inside lines) |
| Gfx_menu.cpp:793 | `MainForm->fonts->DrawString((short)MainForm->animation->menu->message_x + 60,` | menu-message-box.title |
| Gfx_menu.cpp:796 | `MainForm->fonts->DrawString((short)MainForm->animation->menu->message_x + text_x` | menu-message-box.line-1 / line-1-image |
| Gfx_menu.cpp:798 | `MainForm->fonts->DrawString((short)MainForm->animation->menu->message_x + text_x` | menu-message-box.line-2 / line-2-image |
| Gfx_menu.cpp:808 | `MainForm->fonts->DrawString(370, 152, "Password reset instructions:");` | password-reset.instructions-title |
| Gfx_menu.cpp:810 | `MainForm->fonts->DrawString(378, 178, "1. Enter your accountname.");` | password-reset.step-1-enter |
| Gfx_menu.cpp:812 | `MainForm->fonts->DrawString(378, 178, "1. Account: " + MainForm->animation->acco` | password-reset.step-1-account |
| Gfx_menu.cpp:813 | `MainForm->fonts->DrawString(378, 192, "2. Receive an email with 7-digit code.");` | password-reset.step-2 |
| Gfx_menu.cpp:814 | `MainForm->fonts->DrawString(378, 206, "3. Enter the code in the next step.");` | password-reset.step-3 |
| Gfx_menu.cpp:815 | `MainForm->fonts->DrawString(378, 220, "4. Setup and confirm a new password.");` | password-reset.step-4 |
| Gfx_menu.cpp:854 | `MainForm->fonts->DrawString(416, 186, email_text.SubString(start, 26));` | signup-code.email |
| Gfx_menu.cpp:857 | `MainForm->fonts->DrawString(416, 186, email_text);` | signup-code.email |
| Gfx_menu.cpp:858 | `MainForm->fonts->DrawString(370, 152, "A signup code has been send to your email` | signup-code.notice |
| Gfx_menu.cpp:859 | `MainForm->fonts->DrawString(370, 172, "account: " + MainForm->animation->account` | signup-code.account |
| Gfx_menu.cpp:860 | `MainForm->fonts->DrawString(370, 186, "email:");` | signup-code.email-label |
| Gfx_menu.cpp:861 | `MainForm->fonts->DrawString(378, 232, "1. Receive an email with 7-digit code.");` | signup-code.step-1 |
| Gfx_menu.cpp:862 | `MainForm->fonts->DrawString(378, 246, "2. Enter the code in the next step.");` | signup-code.step-2 |
| Gfx_menu.cpp:869 | `MainForm->OffscreenSurface->BltFast(MainForm->animation->menu->text_window_x + 3` | menu-text-window.scroll-up (hover) |
| Gfx_menu.cpp:873 | `MainForm->OffscreenSurface->BltFast(MainForm->animation->menu->text_window_x + 3` | menu-text-window.scroll-up |
| Gfx_menu.cpp:877 | `MainForm->OffscreenSurface->BltFast(MainForm->animation->menu->text_window_x + 3` | menu-text-window.scroll-down (hover) |
| Gfx_menu.cpp:881 | `MainForm->OffscreenSurface->BltFast(MainForm->animation->menu->text_window_x + 3` | menu-text-window.scroll-down |
| Gfx_menu.cpp:884 | `MainForm->OffscreenSurface->BltFast(MainForm->animation->menu->text_window_x + 3` | menu-text-window.scroll-thumb |
| Gfx_menu.cpp:888 | `MainForm->OffscreenSurface->BltFast(MainForm->animation->menu->text_window_x + 1` | menu-text-window.ok (hover) |
| Gfx_menu.cpp:892 | `MainForm->OffscreenSurface->BltFast(MainForm->animation->menu->text_window_x + 1` | menu-text-window.ok |
| Gfx_menu.cpp:918 | `MainForm->OffscreenSurface->BltFast(MainForm->animation->menu->message_x + 14,` | menu-message-box.progress-track |
| Gfx_menu.cpp:920 | `MainForm->OffscreenSurface->Blt(&fill_rect, 0, 0, DDBLT_COLORFILL \| DDBLT_WAIT, ` | menu-message-box.progress-fill |
| Gfx_menu.cpp:923 | `MainForm->OffscreenSurface->BltFast(MainForm->animation->menu->message_x + 181,` | menu-message-box.close (hover) |
| Gfx_menu.cpp:927 | `MainForm->OffscreenSurface->BltFast(MainForm->animation->menu->message_x + 181,` | menu-message-box.close |
| Gfx_menu.cpp:933 | `MainForm->OffscreenSurface->BltFast(MainForm->animation->menu->message_x + 88,` | menu-message-box.confirm (hover) |
| Gfx_menu.cpp:937 | `MainForm->OffscreenSurface->BltFast(MainForm->animation->menu->message_x + 88,` | menu-message-box.confirm |
| Gfx_menu.cpp:942 | `MainForm->OffscreenSurface->BltFast(MainForm->animation->menu->message_x + 16,` | menu-message-box.picture |
| Gfx_menu.cpp:956 | `MainForm->fonts->DrawString((short)MainForm->animation->menu->form_x + 40,` | change-password.label-account-name |
| Gfx_menu.cpp:958 | `MainForm->fonts->DrawString((short)MainForm->animation->menu->form_x + 40,` | change-password.label-current-password |
| Gfx_menu.cpp:960 | `MainForm->fonts->DrawString((short)MainForm->animation->menu->form_x + 40,` | change-password.label-new-password |
| Gfx_menu.cpp:962 | `MainForm->fonts->DrawString((short)MainForm->animation->menu->form_x + 40,` | change-password.label-retype-password |
| Gfx_menu.cpp:1002 | `MainForm->OffscreenSurface->BltFast(MainForm->animation->menu->form_x + 429,` | create-character.preview-toggle |
| Gfx_menu.cpp:1016 | `MainForm->OffscreenSurface->BltFast(MainForm->animation->menu->form_x + 30,` | create-character.gender-0 / gender-1 |
| Gfx_menu.cpp:1025 | `MainForm->OffscreenSurface->BltFast(MainForm->animation->menu->form_x + x,` | create-character.skin-head-0..11 |
| Gfx_menu.cpp:1029 | `MainForm->OffscreenSurface->BltFast(MainForm->animation->menu->form_x + x + 16,` | create-character.skin-lock-0..11 |
| Gfx_menu.cpp:1034 | `MainForm->OffscreenSurface->BltFast(MainForm->animation->menu->form_x + 410,` | create-character.skin-selected-lock |
| Gfx_menu.cpp:1037 | `MainForm->OffscreenSurface->BltFast(MainForm->animation->menu->form_x + skin_mar` | create-character.skin-marker |
| Gfx_menu.cpp:1041 | `MainForm->OffscreenSurface->BltFast(MainForm->animation->menu->form_x + 35,` | create-character.hair-prev |
| Gfx_menu.cpp:1045 | `MainForm->OffscreenSurface->BltFast(MainForm->animation->menu->form_x + 297,` | create-character.hair-next |
| Gfx_menu.cpp:1050 | `MainForm->OffscreenSurface->BltFast(MainForm->animation->menu->form_x + 41,` | create-character.hair-styles |
| Gfx_menu.cpp:1062 | `MainForm->OffscreenSurface->BltFast(MainForm->animation->menu->form_x + 31 * col` | create-character.hair-style-marker |
| Gfx_menu.cpp:1073 | `MainForm->OffscreenSurface->BltFast(MainForm->animation->menu->form_x + color_ma` | create-character.hair-color-marker |
| Gfx_menu.cpp:1078 | `MainForm->OffscreenSurface->BltFast(MainForm->animation->menu->form_x + left_but` | create-character.ok / change-password.ok (hover) |
| Gfx_menu.cpp:1082 | `MainForm->OffscreenSurface->BltFast(MainForm->animation->menu->form_x + left_but` | create-character.ok / change-password.ok |
| Gfx_menu.cpp:1086 | `MainForm->OffscreenSurface->BltFast(MainForm->animation->menu->form_x + right_bu` | create-character.cancel / change-password.cancel (hover) |
| Gfx_menu.cpp:1090 | `MainForm->OffscreenSurface->BltFast(MainForm->animation->menu->form_x + right_bu` | create-character.cancel / change-password.cancel |
| Gfx_menu.cpp:1109 | `hair_styles->Blt(&hair_styles_rect, 0, 0, DDBLT_COLORFILL \| DDBLT_WAIT, clear_fx` | create-character.hair-styles |
| Gfx_menu.cpp:1143 | `hair_styles->BltFast(31 * shown + 6, 2 * gender, hair_surface, &hair_rect,` | create-character.hair-styles |
| Gfx_menu.cpp:1147 | `hair_styles->BltFast(x, head_y, MainForm->gfx->sprites->stand_sheet,` | create-character.hair-styles |
| Gfx_menu.cpp:1164 | `hair_styles->BltFast(31 * shown + 6, 2 * gender, hair_surface, &hair_rect,` | create-character.hair-styles |
| Gfx_menu.cpp:1184 | `MainForm->OffscreenSurface->BltFast(25, 280, main_menu_buttons, &GetMainMenuButt` | create-account (hover) |
| Gfx_menu.cpp:1187 | `MainForm->OffscreenSurface->BltFast(25, 280, main_menu_buttons, &GetMainMenuButt` | create-account |
| Gfx_menu.cpp:1190 | `MainForm->OffscreenSurface->BltFast(25, 320, main_menu_buttons, &GetMainMenuButt` | play (hover) |
| Gfx_menu.cpp:1193 | `MainForm->OffscreenSurface->BltFast(25, 320, main_menu_buttons, &GetMainMenuButt` | play |
| Gfx_menu.cpp:1196 | `MainForm->OffscreenSurface->BltFast(25, 360, main_menu_buttons, &GetMainMenuButt` | credits (hover) |
| Gfx_menu.cpp:1199 | `MainForm->OffscreenSurface->BltFast(25, 360, main_menu_buttons, &GetMainMenuButt` | credits |
| Gfx_menu.cpp:1202 | `MainForm->OffscreenSurface->BltFast(25, 400, main_menu_buttons, &GetMainMenuButt` | exit (hover) |
| Gfx_menu.cpp:1205 | `MainForm->OffscreenSurface->BltFast(25, 400, main_menu_buttons, &GetMainMenuButt` | exit |
| Gfx_menu.cpp:1213 | `MainForm->OffscreenSurface->BltFast(589, 0, MainForm->gfx->menu->corner_button,` | create-account.corner-close (hover) |
| Gfx_menu.cpp:1216 | `MainForm->OffscreenSurface->BltFast(589, 0, MainForm->gfx->menu->corner_button,` | create-account.corner-close |
| Gfx_menu.cpp:1219 | `MainForm->OffscreenSurface->BltFast(358, 416, wide_buttons, &GetWideButtonRect(0` | create-account.create (hover) |
| Gfx_menu.cpp:1222 | `MainForm->OffscreenSurface->BltFast(358, 416, wide_buttons, &GetWideButtonRect(0` | create-account.create |
| Gfx_menu.cpp:1225 | `MainForm->OffscreenSurface->BltFast(480, 416, wide_buttons, &GetWideButtonRect(1` | create-account.cancel (hover) |
| Gfx_menu.cpp:1228 | `MainForm->OffscreenSurface->BltFast(480, 416, wide_buttons, &GetWideButtonRect(1` | create-account.cancel |
| Gfx_menu.cpp:1239 | `MainForm->OffscreenSurface->BltFast(MainForm->animation->menu->reset_anim_ticks ` | password-reset.cursor |
| Gfx_menu.cpp:1243 | `MainForm->OffscreenSurface->BltFast(589, 0, MainForm->gfx->menu->corner_button,` | password-reset.corner-close (hover) |
| Gfx_menu.cpp:1246 | `MainForm->OffscreenSurface->BltFast(589, 0, MainForm->gfx->menu->corner_button,` | password-reset.corner-close |
| Gfx_menu.cpp:1251 | `MainForm->OffscreenSurface->BltFast(358, 416, wide_buttons, &GetWideButtonRect(4` | password-reset.confirm (hover) |
| Gfx_menu.cpp:1254 | `MainForm->OffscreenSurface->BltFast(358, 416, wide_buttons, &GetWideButtonRect(4` | password-reset.confirm |
| Gfx_menu.cpp:1258 | `MainForm->OffscreenSurface->BltFast(480, 416, wide_buttons, &GetWideButtonRect(1` | password-reset.cancel (hover) |
| Gfx_menu.cpp:1261 | `MainForm->OffscreenSurface->BltFast(480, 416, wide_buttons, &GetWideButtonRect(1` | password-reset.cancel |
| Gfx_menu.cpp:1275 | `MainForm->OffscreenSurface->BltFast(MainForm->animation->menu->signup_anim_ticks` | signup-code.cursor |
| Gfx_menu.cpp:1278 | `MainForm->OffscreenSurface->BltFast(589, 0, MainForm->gfx->menu->corner_button,` | signup-code.corner-close (hover) |
| Gfx_menu.cpp:1281 | `MainForm->OffscreenSurface->BltFast(589, 0, MainForm->gfx->menu->corner_button,` | signup-code.corner-close |
| Gfx_menu.cpp:1286 | `MainForm->OffscreenSurface->BltFast(358, 416, wide_buttons, &GetWideButtonRect(0` | signup-code.confirm (hover) |
| Gfx_menu.cpp:1289 | `MainForm->OffscreenSurface->BltFast(358, 416, wide_buttons, &GetWideButtonRect(0` | signup-code.confirm |
| Gfx_menu.cpp:1293 | `MainForm->OffscreenSurface->BltFast(480, 416, wide_buttons, &GetWideButtonRect(1` | signup-code.cancel (hover) |
| Gfx_menu.cpp:1296 | `MainForm->OffscreenSurface->BltFast(480, 416, wide_buttons, &GetWideButtonRect(1` | signup-code.cancel |
| Gfx_menu.cpp:1313 | `MainForm->OffscreenSurface->BltFast(key_x, key_y, key_sheet, &GetKeyRect(key_col` | password-grid.cursor-key |
| Gfx_menu.cpp:1316 | `MainForm->OffscreenSurface->BltFast(464, 334, key_sheet, &up_key_rect, DDBLTFAST` | password-grid.key-up-lit |
| Gfx_menu.cpp:1318 | `MainForm->OffscreenSurface->BltFast(441, 354, key_sheet, &left_key_rect, DDBLTFA` | password-grid.key-left-lit |
| Gfx_menu.cpp:1320 | `MainForm->OffscreenSurface->BltFast(464, 354, key_sheet, &down_key_rect, DDBLTFA` | password-grid.key-down-lit |
| Gfx_menu.cpp:1322 | `MainForm->OffscreenSurface->BltFast(487, 354, key_sheet, &right_key_rect, DDBLTF` | password-grid.key-right-lit |
| Gfx_menu.cpp:1324 | `MainForm->OffscreenSurface->BltFast(514, 354, key_sheet, &lower_wide_key_rect, D` | password-grid.key-select-lit |
| Gfx_menu.cpp:1326 | `MainForm->OffscreenSurface->BltFast(514, 334, key_sheet, &upper_wide_key_rect, D` | password-grid.key-space-lit |
| Gfx_menu.cpp:1328 | `MainForm->OffscreenSurface->BltFast(548, 283, key_sheet, &small_key_rect, DDBLTF` | password-grid.key-delete-lit |
| Gfx_menu.cpp:1337 | `MainForm->OffscreenSurface->BltFast(360, 394, small_buttons, &GetSmallButtonRect` | login.log-in (hover) |
| Gfx_menu.cpp:1340 | `MainForm->OffscreenSurface->BltFast(360, 394, small_buttons, &GetSmallButtonRect` | login.log-in |
| Gfx_menu.cpp:1343 | `MainForm->OffscreenSurface->BltFast(452, 394, small_buttons, &GetSmallButtonRect` | login.cancel (hover) |
| Gfx_menu.cpp:1346 | `MainForm->OffscreenSurface->BltFast(452, 394, small_buttons, &GetSmallButtonRect` | login.cancel |
| Gfx_menu.cpp:1349 | `MainForm->OffscreenSurface->BltFast(344, 371, checkbox_sheet, &GetCheckboxRect(1` | login.recover (hover) |
| Gfx_menu.cpp:1351 | `MainForm->OffscreenSurface->BltFast(344, 371, checkbox_sheet, &GetCheckboxRect(0` | login.recover |
| Gfx_menu.cpp:1360 | `MainForm->OffscreenSurface->BltFast(382, 391, small_buttons, &GetSmallButtonRect` | account-name-grid.continue / password-grid.log-in (hover) |
| Gfx_menu.cpp:1363 | `MainForm->OffscreenSurface->BltFast(382, 391, small_buttons, &GetSmallButtonRect` | account-name-grid.continue / password-grid.log-in |
| Gfx_menu.cpp:1366 | `MainForm->OffscreenSurface->BltFast(474, 391, small_buttons, &GetSmallButtonRect` | account-name-grid.cancel / password-grid.cancel (hover) |
| Gfx_menu.cpp:1369 | `MainForm->OffscreenSurface->BltFast(474, 391, small_buttons, &GetSmallButtonRect` | account-name-grid.cancel / password-grid.cancel |
| Gfx_menu.cpp:1380 | `MainForm->OffscreenSurface->BltFast(589, 0, MainForm->gfx->menu->corner_button,` | character-select.corner-close (hover) |
| Gfx_menu.cpp:1383 | `MainForm->OffscreenSurface->BltFast(589, 0, MainForm->gfx->menu->corner_button,` | character-select.corner-close |
| Gfx_menu.cpp:1386 | `MainForm->OffscreenSurface->BltFast(452, 416, wide_buttons, &GetWideButtonRect(3` | character-select.change-password (hover) |
| Gfx_menu.cpp:1389 | `MainForm->OffscreenSurface->BltFast(452, 416, wide_buttons, &GetWideButtonRect(3` | character-select.change-password |
| Gfx_menu.cpp:1392 | `MainForm->OffscreenSurface->BltFast(332, 416, wide_buttons, &GetWideButtonRect(0` | character-select.new-character (hover) |
| Gfx_menu.cpp:1395 | `MainForm->OffscreenSurface->BltFast(332, 416, wide_buttons, &GetWideButtonRect(0` | character-select.new-character |
| Gfx_menu.cpp:1398 | `MainForm->OffscreenSurface->BltFast(485, 93, small_buttons, &GetSmallButtonRect(` | character-select.login-1 (hover) |
| Gfx_menu.cpp:1401 | `MainForm->OffscreenSurface->BltFast(485, 93, small_buttons, &GetSmallButtonRect(` | character-select.login-1 |
| Gfx_menu.cpp:1404 | `MainForm->OffscreenSurface->BltFast(485, 217, small_buttons, &GetSmallButtonRect` | character-select.login-2 (hover) |
| Gfx_menu.cpp:1407 | `MainForm->OffscreenSurface->BltFast(485, 217, small_buttons, &GetSmallButtonRect` | character-select.login-2 |
| Gfx_menu.cpp:1410 | `MainForm->OffscreenSurface->BltFast(485, 341, small_buttons, &GetSmallButtonRect` | character-select.login-3 (hover) |
| Gfx_menu.cpp:1413 | `MainForm->OffscreenSurface->BltFast(485, 341, small_buttons, &GetSmallButtonRect` | character-select.login-3 |
| Gfx_menu.cpp:1416 | `MainForm->OffscreenSurface->BltFast(485, 121, small_buttons, &GetSmallButtonRect` | character-select.delete-1 (hover) |
| Gfx_menu.cpp:1419 | `MainForm->OffscreenSurface->BltFast(485, 121, small_buttons, &GetSmallButtonRect` | character-select.delete-1 |
| Gfx_menu.cpp:1422 | `MainForm->OffscreenSurface->BltFast(485, 245, small_buttons, &GetSmallButtonRect` | character-select.delete-2 (hover) |
| Gfx_menu.cpp:1425 | `MainForm->OffscreenSurface->BltFast(485, 245, small_buttons, &GetSmallButtonRect` | character-select.delete-2 |
| Gfx_menu.cpp:1428 | `MainForm->OffscreenSurface->BltFast(485, 369, small_buttons, &GetSmallButtonRect` | character-select.delete-3 (hover) |
| Gfx_menu.cpp:1431 | `MainForm->OffscreenSurface->BltFast(485, 369, small_buttons, &GetSmallButtonRect` | character-select.delete-3 |
| Gfx_menu.cpp:1446 | `MainForm->OffscreenSurface->BltFast(handle.x + 40, handle.y + 62, slot_icons, &s` | character-select.badge-1/2/3-single |
| Gfx_menu.cpp:1456 | `MainForm->OffscreenSurface->BltFast(handle.x + 40, handle.y + 62, slot_icons, &b` | character-select.badge-1/2/3-multi |
| TMainForm.cpp:3492 | `OffscreenSurface->BltFast(0, 0, gfx->menu->background, &gfx->menu->background_re` | background-130..136 / screen background (all menu screens) |
| TMainForm.cpp:3575 | `fonts->DrawString(28, 456, version_text);` | main-menu.version |
| TMainForm.cpp:3585 | `OffscreenSurface->BltFast(397, 333, gfx->menu->animation_sheet, &loading_rect, D` | menu-loading.spinner |
| TMainForm.cpp:3596 | `fonts->DrawString(410, 341, MainForm->strings->GetText(GameText_UpdatingMap));` | menu-loading.updating-map |
| TMainForm.cpp:3601 | `fonts->DrawString(410, 341, MainForm->strings->GetText(GameText_UpdatingItems));` | menu-loading.updating-items |
| TMainForm.cpp:3606 | `fonts->DrawString(410, 341, MainForm->strings->GetText(GameText_UpdatingNpcs));` | menu-loading.updating-npcs |
| TMainForm.cpp:3611 | `fonts->DrawString(410, 341, MainForm->strings->GetText(GameText_UpdatingSkills))` | menu-loading.updating-skills |
| TMainForm.cpp:3616 | `fonts->DrawString(410, 341, MainForm->strings->GetText(GameText_UpdatingClasses)` | menu-loading.updating-classes |
| TMainForm.cpp:3621 | `fonts->DrawString(410, 341, MainForm->strings->GetText(GameText_UpdatingGuilds))` | menu-loading.updating-guilds |
| TMainForm.cpp:3627 | `fonts->DrawString(410, 341, MainForm->strings->GetText(GameText_LoadingGame));` | menu-loading.loading-game |
| TMainForm.cpp:3629 | `fonts->DrawString(410, 341, MainForm->strings->GetText(GameText_Wait));` | menu-loading.wait |
| TMainForm.cpp:3650 | `fonts->DrawString(416, tip_y, tip.SubString(1, line_end - 1));` | menu-loading.tip |
| TMainForm.cpp:3660 | `fonts->DrawString(416, tip_y, tip);` | menu-loading.tip |
| TMainForm.cpp:3676 | `OffscreenSurface->BltFast(animation->menu->form_x, animation->menu->form_y,` | create-character.background / change-password.background |
| TMainForm.cpp:3722 | `fonts->DrawString((short)line_end + 340, StrToInt(animation->credits->shown_y->S` | credits.credit-lines |
| TMainForm.cpp:3733 | `OffscreenSurface->BltFast(animation->menu->text_window_x, animation->menu->text_` | menu-text-window.background |
| TMainForm.cpp:3750 | `OffscreenSurface->BltFast(animation->menu->message_x, animation->menu->message_y` | menu-message-box.background |
| TMainForm.cpp:3806 | `OffscreenSurface->Blt(&clear_rect, 0, 0, DDBLT_COLORFILL \| DDBLT_WAIT, gfx->intr` | intro.clear-screen |
| TMainForm.cpp:3816 | `OffscreenSurface->BltFast(141, 125, gfx->intro->surface, &logo_rect, DDBLTFAST_W` | intro.logo |
| Gfx_edits.cpp:129 | `MainForm->OffscreenSurface->BltFast(caret_x, caret_y, surface, &caret_rect, DDBL` | all focused edit elements (caret) |
| Gfx_edits.cpp:146 | `MainForm->OffscreenSurface->BltFast(edit.x, edit.y, surface, &GetBoxRect(edit.wi` | all edit elements with border=true |
| Gfx_edits.cpp:148 | `MainForm->OffscreenSurface->BltFast(edit.x + edit.width - 3, edit.y, surface, &e` | all edit elements with border=true |
| Gfx_edits.cpp:156 | `MainForm->blitter->AlphaBlt(edit.x + edit.width - 51, edit.y + 1, MainForm->Offs` | edit elements with strength=true |
| Gfx_edits.cpp:159 | `MainForm->OffscreenSurface->BltFast(edit.x + edit.width - 46, edit.y + edit.heig` | edit elements with strength=true |
| Gfx_edits.cpp:161 | `MainForm->OffscreenSurface->BltFast(edit.x + edit.width - 46, edit.y + edit.heig` | edit elements with strength=true |
| Gfx_edits.cpp:307 | `MainForm->fonts->DrawString(edit.x + 5, (short)((line_height + 3) * drawn) + (sh` | all edit elements with multiline=true (none on menu; shared rule) |
| Gfx_edits.cpp:334 | `MainForm->fonts->DrawString(edit.x + 5, (short)edit.y + 3, edit.line_buffer);` | all edit elements |
| Gfx_edits.cpp:346 | `MainForm->fonts->DrawString(edit.x + (short)text_x, (short)edit.y + 3, length_te` | edit elements with strength=true |
| Gfx_edits.cpp:357 | `MainForm->fonts->DrawString(edit.x + (short)text_x, (short)edit.y + 2, strength_` | edit elements with strength=true |

### 4.2 Draw functions

Grep `^(void|bool|int|TRect) (MenuGraphics|IntroGraphics|EditCanvas)::(Draw|Render)` and the two render loops found **31** drawing functions (25 in `Gfx_menu.cpp`, 4 in `Gfx_edits.cpp`, the 2 `RenderMainLoop_*` loops in `TMainForm.cpp`). Instruction `IntroGraphics::LoadSurface` and `MenuGraphics::Load...` are loaders, listed in §1; all 31 are covered.

| Function | Covered by |
|---|---|
| Gfx_menu.cpp:483 DrawArtworkOnBackground | screen artwork special (all screens with artwork) |
| Gfx_menu.cpp:494 DrawUpperPanelOnBackground | password-grid.upper-panel |
| Gfx_menu.cpp:505 DrawLowerPanelOnBackground | login.lower-panel, account-name-grid.lower-panel |
| Gfx_menu.cpp:516 DrawSlotFrameOnBackground | character-select.slot-frame-1..3 |
| Gfx_menu.cpp:527 DrawFormLabels | create-account.label-* and .at-sign |
| Gfx_menu.cpp:568 DrawSignupFormBackground | signup-code.label-code/label-header/form-line-1..4/form-fill-top/bottom |
| Gfx_menu.cpp:609 DrawPasswordResetBackground | password-reset.label-*/form-field-top/form-line-1..2/form-fill |
| Gfx_menu.cpp:660 DrawLoginText | password-grid.account-name, password-grid.password-shown |
| Gfx_menu.cpp:679 DrawCharacterSlotText | character-select.name-1..3, number-1..3 |
| Gfx_menu.cpp:714 DrawListBoxText | menu-text-window.lines, .line-text |
| Gfx_menu.cpp:740 DrawMessageBoxText | menu-message-box.title, .line-1/2, .line-1-image/2-image |
| Gfx_menu.cpp:803 DrawPasswordResetText | password-reset.instructions-title, step-1-enter/account, step-2..4 |
| Gfx_menu.cpp:835 DrawSignupCodeText | signup-code.notice/account/email-label/email/step-1/2 |
| Gfx_menu.cpp:866 DrawListBoxControls | menu-text-window.scroll-up/down/thumb/ok |
| Gfx_menu.cpp:898 DrawMessageBoxControls | menu-message-box.progress-track/fill/picture/close-*/confirm |
| Gfx_menu.cpp:947 DrawChangePasswordText | change-password.label-* |
| Gfx_menu.cpp:974 DrawCreateCharacterControls | create-character preview-toggle/gender/skin-*/hair-*/markers/ok/cancel |
| Gfx_menu.cpp:1097 RenderHairStyles | create-character.hair-styles |
| Gfx_menu.cpp:1181 DrawMainMenuButtons | create-account/play/credits/exit in main-menu, credits, login, account-name-grid, password-grid |
| Gfx_menu.cpp:1210 DrawAccountCreationButtons | create-account.corner-close/create/cancel |
| Gfx_menu.cpp:1234 DrawPasswordResetControls | password-reset.cursor/corner-close/confirm/cancel |
| Gfx_menu.cpp:1267 DrawSignupCodeControls | signup-code.cursor/corner-close/confirm/cancel |
| Gfx_menu.cpp:1301 DrawKeyHighlights | password-grid.cursor-key/key-*-lit |
| Gfx_menu.cpp:1332 DrawConfirmButtons | login.log-in/cancel/recover; account-name-grid.continue/cancel; password-grid.log-in/cancel |
| Gfx_menu.cpp:1376 DrawCharacterSelect | character-select.corner-close/change-password/new-character/login-*/delete-*/badge-* |
| Gfx_edits.cpp:107 DrawEditBoxes | all edit elements; see §3 text boxes |
| Gfx_edits.cpp:127 DrawCaret | focused edit element of the active screen |
| Gfx_edits.cpp:134 DrawBoxes | all edit elements with border/strength |
| Gfx_edits.cpp:172 DrawTexts | all edit elements |
| TMainForm.cpp:3487 RenderMainLoop_Menu | all menu screens (layered; see §1 and §3.4) |
| TMainForm.cpp:3796 RenderMainLoop_Intro | intro.clear-screen / intro.logo |

TMainForm.cpp also calls the Draw functions at lines 3496, 3499, 3500, 3505, 3514, 3521, 3528, 3536, 3543, 3547, 3554, 3561, 3678, 3679, 3680, 3689, 3739, 3746, 3756, 3763; each maps to the screen/element rows above. `DrawPreviewPlayers(0)` (3500) maps to `character-select.figure-1..3`; `DrawPreviewPlayers(1)` (3680) maps to `create-character.preview`.


### 4.3 Text boxes (`AddEdit`)

Grep for `AddEdit` in the menu paths found **29** calls; **29** covered (each call is one edit element in the screen table).

| File:line | Element id |
|---|---|
| Sys_mouse.cpp:3975 | change-password.account-name |
| Sys_mouse.cpp:3977 | change-password.old-password |
| Sys_mouse.cpp:3979 | change-password.new-password |
| Sys_mouse.cpp:3982 | change-password.confirm-password |
| Sys_mouse.cpp:4561 | create-account.account-name |
| Sys_mouse.cpp:4563 | create-account.password |
| Sys_mouse.cpp:4565 | create-account.confirm-password |
| Sys_mouse.cpp:4567 | create-account.detail-a |
| Sys_mouse.cpp:4569 | create-account.detail-b |
| Sys_mouse.cpp:4571 | create-account.email |
| Sys_mouse.cpp:5344 | login.account-name (alternate y=308) |
| Sys_mouse.cpp:5345 | login.password (alternate y=339) |
| Sys_mouse.cpp:5357 | account-name-grid.account-name |
| Packetcontrols.cpp:748 | create-account.account-name |
| Packetcontrols.cpp:750 | create-account.password |
| Packetcontrols.cpp:752 | create-account.confirm-password |
| Packetcontrols.cpp:754 | create-account.detail-a |
| Packetcontrols.cpp:756 | create-account.detail-b |
| Packetcontrols.cpp:758 | create-account.email |
| Packetcontrols.cpp:804 | login.account-name |
| Packetcontrols.cpp:805 | login.password |
| Packetcontrols.cpp:824 | account-name-grid.account-name |
| Packetproces.cpp:402 | account-name-grid.account-name (alternate Email filter) |
| Packetproces.cpp:1366 | create-character.name |
| Ctrl_menu.cpp:766 | signup-code.code |
| Ctrl_menu.cpp:789 | password-reset.account-name |
| Ctrl_menu.cpp:801 | password-reset.code |
| Ctrl_menu.cpp:814 | password-reset.new-password |
| Ctrl_menu.cpp:816 | password-reset.confirm-password |
### 4.4 Click, hover, drag and focus tests

The menu ranges `Sys_mouse.cpp:400-748`, `Sys_mouse.cpp:3540-4609`, `Ctrl_menu.cpp:433-556` and `TMainForm.cpp:1142-1156` contain **103** test blocks enumerated below: **102** are covered by an element/action and **1** is a gap (the four dead hover flags at `Sys_mouse.cpp:503-531` which no drawing code reads). The screens also respond to keyboard keys; those are described in §2 and are not mouse tests.

| File:line | Test | Element id | Notes |
|---|---|---|---|
| Sys_mouse.cpp:456-464 | hover | menu-text-window.ok | x+137..225, y+196..224; sets text_window_ok_button_hover |
| Sys_mouse.cpp:466-474 | hover | menu-message-box.close-* | x+182..270, y+114..140; sets message_close_button_hover |
| Sys_mouse.cpp:475-481 | hover | menu-message-box.confirm | x+89..177, y+114..140; sets message_confirm_button_hover (set in every kind, only drawn for Confirm) |
| Sys_mouse.cpp:503-531 | hover | GAP: dead flags gender_arrow_hover, hair_style_arrow_hover, hair_color_arrow_hover, skin_arrow_hover | x+162..217, four y bands; flags are written but never read anywhere (dead code) |
| Sys_mouse.cpp:540-544 | hover | create-character.hair-prev | x+25..44, y+125..161; sets left_arrow_state |
| Sys_mouse.cpp:545-549 | hover | create-character.hair-next | x+292..313, y+125..161; sets right_arrow_state |
| Sys_mouse.cpp:550-554 | hover | create-character.preview-toggle | x+430..445, y+44..66; sets preview_hover |
| Sys_mouse.cpp:555-561 | hover | create-character.ok, change-password.ok | form_x+button_x..+88, form_y+216..242; sets form_ok_button_hover |
| Sys_mouse.cpp:562-568 | hover | create-character.cancel, change-password.cancel | form_x+second_button_x..+88, form_y+216..242; sets form_cancel_button_hover |
| Sys_mouse.cpp:576-584 | hover | character-select.corner-close | slanted test, x 594..624, y 11..30; sets corner_close_hover |
| Sys_mouse.cpp:585-588 | hover | character-select.change-password | x452..570, y416..456 |
| Sys_mouse.cpp:589-592 | hover | character-select.new-character | x332..450, y416..456 |
| Sys_mouse.cpp:593-596 | hover | character-select.login-1 | x485..585, y93..120 |
| Sys_mouse.cpp:597-600 | hover | character-select.login-2 | x485..585, y217..244 |
| Sys_mouse.cpp:601-604 | hover | character-select.login-3 | x485..585, y341..368 |
| Sys_mouse.cpp:605-608 | hover | character-select.delete-1 | x485..585, y121..148 |
| Sys_mouse.cpp:609-612 | hover | character-select.delete-2 | x485..585, y245..272 |
| Sys_mouse.cpp:613-616 | hover | character-select.delete-3 | x485..585, y369..396 |
| Sys_mouse.cpp:625-628 | hover | login.log-in (skip softpad) | x360..450, y394..423; sets confirm_ok_hover |
| Sys_mouse.cpp:629-632 | hover | login.cancel (skip softpad) | x452..542, y394..423; sets login_ok_button_hover |
| Sys_mouse.cpp:633-636 | hover | login.recover (skip softpad) | x460..542, y374..389; sets login_cancel_button_hover and lights checkbox row |
| Sys_mouse.cpp:640-643 | hover | account-name-grid.continue, password-grid.log-in | x382..472, y391..420; sets confirm_ok_hover |
| Sys_mouse.cpp:644-647 | hover | account-name-grid.cancel, password-grid.cancel | x474..564, y391..420; sets login_ok_button_hover |
| Sys_mouse.cpp:652-655 | hover | password-grid.key-up-lit, .key-up | x464..486, y335..354 |
| Sys_mouse.cpp:656-659 | hover | password-grid.key-left-lit, .key-left | x445..463, y355..374 |
| Sys_mouse.cpp:660-663 | hover | password-grid.key-down-lit, .key-down | x464..486, y355..374 |
| Sys_mouse.cpp:664-667 | hover | password-grid.key-right-lit, .key-right | x487..509, y355..374 |
| Sys_mouse.cpp:668-671 | hover | password-grid.key-space-lit, .key-space | x514..562, y335..354 |
| Sys_mouse.cpp:672-675 | hover | password-grid.key-select-lit, .key-select | x514..562, y355..374 |
| Sys_mouse.cpp:676-679 | hover | password-grid.key-delete-lit, .key-delete | x558..562, y284..298 |
| Sys_mouse.cpp:683-691 | hover | create-account.corner-close | slanted test, x594..624, y11..30 |
| Sys_mouse.cpp:692-695 | hover | create-account.create | x358..478, y416..455 |
| Sys_mouse.cpp:696-699 | hover | create-account.cancel | x480..598, y416..455 |
| Sys_mouse.cpp:704-712 | hover | password-reset.corner-close, signup-code.corner-close | slanted test, x594..624, y11..30 |
| Sys_mouse.cpp:713-716 | hover | password-reset.confirm, signup-code.confirm | x358..478, y416..455 |
| Sys_mouse.cpp:717-720 | hover | password-reset.cancel, signup-code.cancel | x480..598, y416..455 |
| Sys_mouse.cpp:728-731 | hover | create-account (main button) in main-menu, credits, login, account-name-grid, password-grid | x30..210, y282..318 |
| Sys_mouse.cpp:732-735 | hover | play in main-menu, credits, login, account-name-grid, password-grid | x30..210, y322..358 |
| Sys_mouse.cpp:736-739 | hover | credits in main-menu, credits, login, account-name-grid, password-grid | x30..210, y362..398 |
| Sys_mouse.cpp:740-743 | hover | exit in main-menu, credits, login, account-name-grid, password-grid | x30..210, y402..438 |
| Ctrl_menu.cpp:541-548 | hover | menu-text-window.scroll-up | x+320..335, y+66..81; sets text_scroll_up_hover |
| Ctrl_menu.cpp:549-556 | hover | menu-text-window.scroll-down | x+320..335, y+170..185; sets text_scroll_down_hover |
| TMainForm.cpp:1142-1156 | click | every edit element (edit hit test) | X in x..x+width inclusive, Y in y..y+height inclusive; focuses clicked edit and plays select sound; only when caret_enabled |
| Ctrl_menu.cpp:437-445 | drag | menu-text-window.scroll-thumb | thumb x+320..335, y+position+81..+96 starts drag; sets thumb grab offset |
| Ctrl_menu.cpp:448-454 | drag | create-character / change-password window (draggable) | form_x..+465, form_y..+257 inclusive; starts form drag |
| Ctrl_menu.cpp:458-464 | click | menu-text-window.scroll-up | x+320..335, y+66..81 starts held scroll and ScrollUp |
| Ctrl_menu.cpp:465-471 | click | menu-text-window.scroll-down | x+320..335, y+170..185 starts held scroll and ScrollDown |
| Ctrl_menu.cpp:472-479 | drag | menu-text-window window (draggable) | whole window x..+360,y..+240 unless dragging thumb |
| Ctrl_menu.cpp:480-487 | drag | menu-message-box window (draggable) | whole window x..+290,y..+157 inclusive; overrides form/text drag |
| Sys_mouse.cpp:3549-3557 | click | menu-text-window.ok | x+137..225, y+196..224 closes text window, plays dialog click |
| Sys_mouse.cpp:3560-3584 | click | menu-message-box.close-* (plain/recover-notice/recover-accepted/progress) | x+182..270, y+114..140; recover notice over reset returns Main; recover accepted starts step 1 |
| Sys_mouse.cpp:3585-3593 | click | menu-message-box.confirm | x+89..177, y+114..140 and kind Confirm; sends ConfirmCharacterDelete |
| Sys_mouse.cpp:3599-3609 | click | create-character.preview-toggle | x+430..445, y+44..66; clears preview hair if set, plays arrow sound |
| Sys_mouse.cpp:3610-3620 | click | create-character.preview-rotate | else-if after toggle; x+335..448, y+38..202 turns preview |
| Sys_mouse.cpp:3621-3631 | click | create-character.gender-hit | x+30..62, y+28..60 toggles gender |
| Sys_mouse.cpp:3632-3650 | click | create-character.hair-slot-0..7 | x+45+31*slot .. +76+31*slot, y+127..160; sets hair style when index < count |
| Sys_mouse.cpp:3651-3668 | click | create-character.skin-slot-0..11 | x+37+22*slot .. +58+22*slot, y+86..109; sets skin even if locked |
| Sys_mouse.cpp:3669-3675 | click | create-character.hair-prev | x+25..44, y+125..161 and hair_page>0 |
| Sys_mouse.cpp:3676-3685 | click | create-character.hair-next | x+292..313, y+125..161 and page<last page |
| Sys_mouse.cpp:3686-3703 | click | create-character.hair-color-slot-0..9 | x+56+22*slot .. +77+22*slot, y+164..187 |
| Sys_mouse.cpp:3713-3748 | click | create-character.ok | form_x+79..167, form_y+216..242; creates character or shows Wrong Name/Skin Lock |
| Sys_mouse.cpp:3713-3809 | click | change-password.ok | form_x+218..306, form_y+216..242; changes password or shows validation message |
| Sys_mouse.cpp:3811-3820 | click | create-character.cancel, change-password.cancel | form_x+cancel_x..+88, form_y+216..242; closes form |
| Sys_mouse.cpp:3829-3835 | click | character-select.corner-close | slanted region; closes client connection and stops loading |
| Sys_mouse.cpp:3836-3844 | click | character-select.rotate-1 | x345..450, y45..150 |
| Sys_mouse.cpp:3845-3859 | click | character-select.login-1 | x485..585, y93..120; needs no cooldown and occupied slot |
| Sys_mouse.cpp:3860-3868 | click | character-select.rotate-2 | x345..450, y170..275 |
| Sys_mouse.cpp:3869-3883 | click | character-select.login-2 | x485..585, y217..244 |
| Sys_mouse.cpp:3884-3892 | click | character-select.rotate-3 | x345..450, y294..399 |
| Sys_mouse.cpp:3893-3907 | click | character-select.login-3 | x485..585, y341..368 |
| Sys_mouse.cpp:3908-3927 | click | character-select.delete-1 | x485..585, y121..148; arms slot 1 or requests delete |
| Sys_mouse.cpp:3928-3947 | click | character-select.delete-2 | x485..585, y245..272 |
| Sys_mouse.cpp:3948-3967 | click | character-select.delete-3 | x485..585, y369..396 |
| Sys_mouse.cpp:3968-4013 | click | character-select.change-password | x452..570, y416..456; opens change password form |
| Sys_mouse.cpp:4014-4021 | click | character-select.new-character | x332..450, y416..456; requests character creation |
| Sys_mouse.cpp:4025-4034 | click | create-account.corner-close | slanted region; returns to main menu |
| Sys_mouse.cpp:4035-4040 | click | create-account.at-sign | x580..600, y363..383; types @ in Email |
| Sys_mouse.cpp:4041-4177 | click | create-account.create | x358..476, y416..455; validates and starts account check/progress |
| Sys_mouse.cpp:4178-4186 | click | create-account.cancel | x480..598, y416..455; returns to main menu |
| Sys_mouse.cpp:4190-4214 | click | signup-code.confirm | x358..476, y416..455; validates 7-char code or sends account create |
| Sys_mouse.cpp:4215-4224 | click | signup-code.corner-close | slanted region; returns to main menu |
| Sys_mouse.cpp:4225-4233 | click | signup-code.cancel | x480..598, y416..455 |
| Sys_mouse.cpp:4237-4334 | click | password-reset.confirm | x358..476, y416..455; step 1/2/3 actions |
| Sys_mouse.cpp:4335-4344 | click | password-reset.corner-close | slanted region; returns to main menu |
| Sys_mouse.cpp:4345-4350 | click | password-reset.old-at-sign | x580..600, y353..373; focuses absent Email and types @ (no visible effect) |
| Sys_mouse.cpp:4351-4359 | click | password-reset.cancel | x480..598, y416..455 |
| Sys_mouse.cpp:4365-4383 | click | login.log-in | x360..450, y394..426 and login_enabled; sends login |
| Sys_mouse.cpp:4384-4388 | click | login.recover, account-name-grid.recover, password-grid.recover | x460..542, y374..389 and not recover_pending; sends recover request |
| Sys_mouse.cpp:4390-4400 | click | password-grid.log-in | x360..450, y388..417 and login_enabled; sends keypad login |
| Sys_mouse.cpp:4401-4428 | click | account-name-grid.continue | NO coordinate guard: any click while account text non-empty advances to password grid |
| Sys_mouse.cpp:4429-4434 | click | login.cancel, account-name-grid.cancel, password-grid.cancel | x452..542, y394..423; returns to main menu |
| Sys_mouse.cpp:4438-4445 | click | password-grid.keypad-info | x289..423, y240..374; opens information message box with image |
| Sys_mouse.cpp:4446-4451 | click | password-grid.key-up | x464..486, y335..354 and row>0 |
| Sys_mouse.cpp:4452-4457 | click | password-grid.key-left | x445..463, y355..374 and column>0 |
| Sys_mouse.cpp:4458-4463 | click | password-grid.key-down | x464..486, y355..374 and row<5 |
| Sys_mouse.cpp:4464-4469 | click | password-grid.key-right | x487..509, y355..374 and column<5 |
| Sys_mouse.cpp:4470-4474 | click | password-grid.key-space | x514..562, y335..354; adds space |
| Sys_mouse.cpp:4475-4476 | click | password-grid.key-select | x514..562, y355..374; adds selected letter |
| Sys_mouse.cpp:4477-4481 | click | password-grid.key-delete | x558..562, y284..298; removes last letter |
| Sys_mouse.cpp:4488-4518 | click | exit in main-menu, credits, login, account-name-grid, password-grid | x30..210, y400..440; exits application |
| Sys_mouse.cpp:4519-4530 | click | credits in main-menu, credits, login, account-name-grid, password-grid | x30..210, y360..400; opens credits |
| Sys_mouse.cpp:4531-4532 | click | play in main-menu, credits, login, account-name-grid, password-grid | x30..210, y320..360; opens login |
| Sys_mouse.cpp:4533-4605 | click | create-account in main-menu, credits, login, account-name-grid, password-grid | x30..210, y280..320; opens create account, or connects first |
## 5. Differences, bugs and things that do not match

1. `AnimationController` constructor parameter is named `show_intro` but receives `config->GetSkipIntro()` and `if (!show_intro)` starts the intro (`Animationprotector.cpp:44-61`, `TMainForm.cpp:419`) — naming/comment inverted.
2. `MenuScreen` enum skips value 6 (`Animationprotector.h:62-73`).
3. Main menu button click areas overlap by one row (e.g. click_y 320 matches both Play and Create Account, 360 matches Play/Credits, 400 matches Credits/Exit; `Sys_mouse.cpp:4488-4605`) and hover bands use 282..318 etc with gaps. Create Account button hover x358..478 vs click x358..476 (`Sys_mouse.cpp:4533`, `692`).
4. Main-menu painting includes login/grid/password screens (`TMainForm.cpp:3493-3496`) and the four left buttons are clickable there too; this was easy to miss but is recorded in all three screens.
5. Menu screen click handlers sometimes use last mouse-move `x,y` instead of `click_x,click_y`: overlay text/message clicks, all form controls, login submit/cancel/recover, keypad keys, password-grid confirm, while character-select/create-account/signup/password-reset/main buttons use click coordinates (`Sys_mouse.cpp:3549-4560`). Right-click is not distinguished in menu.
6. Login layouts shift by 1 px depending on route: `ShowPendingScreen` creates edits at y309/340 (`Packetcontrols.cpp:804-805`) while `OpenLoginScreen` uses 308/339 (`Sys_mouse.cpp:5344-5345`); we store 309/340 and note the alternate. Login/Grid/Pwd Grid click tests all use last-move x/y; `account-name-grid` Continue handler has no coordinate test at all (`Sys_mouse.cpp:4401-4428`): any click continues when name nonempty, and if the click also falls in cancel region (x452..542,y394..423) the later cancel handler immediately returns to Main (two state changes in one click).
7. Login skip-softpad checkbox/recovery row is drawn 199x14 at (344,371) but hover/click only x460..542 y374..389 (`Sys_mouse.cpp:633-636,4384`); variable is named `login_cancel_button_hover` although it lights recovery. On non-skip layouts the recovery hot area exists with no drawn row. When login fails >3 (name) or >2 (password) the client returns to Main (`Packetproces.cpp:388-407,419-427`); grid returned after failure sets Account Name filter to Email (and filter remains Letters on initial open). Login refusal increments `login_failure_count` and sets `login_enabled` again; the 500-tick retry window is recorded in the action descriptions.
8. Password grid: arrow/delete lit pictures are offset from click boxes (up drawn y334 click y335..354, left drawn x441 click x445..463, delete drawn 548..562 y283..297 but click only x558..562 y284..298; `Gfx_menu.cpp:1316-1328`, `Sys_mouse.cpp:4446-4481`). Only 5 rightmost pixels of delete key clickable; keyboard `0,1,3,5,7,9,A-Z` opens the info box while 2,4,6,8 do not (`Sys_keyboard.cpp:399-437`). Deleting returns a different sound (`SfxSound_Send`) than space (click). `letter_delay_ticks` is decremented but never read (`Ctrl_menu.cpp:98,141-142,715`). Cursor blink uses `cursor_blink>4`; `cursor_blink` is not initialized in controller constructor (`Ctrl_menu.cpp:11-102`). Password limit guard is `>15` so 16 letters allowed though constant name `GRID_PASSWORD_LIMIT` is 15. `cursor_blink` and grid_column/grid_row are not initialized in the controller constructor; column/row are set randomly when entering the screen and cursor_blink by movement.
9. Create character: hair/colour/skin/skin-lock markers and arrows are offset from click regions:
   - skin heads drawn at x=41+22i, marker x=47+22*skin (4px wide), click region x=37+22i..58+22i (starts 4px left of head, 1px wider each side), y 86..109 vs head y87..102/104;
   - hair samples drawn at x=41+31*slot.. (span ~279) but click x=45+31*slot..+76 (32 wide vs 31 pitch, 4px right), y 127..160 (height34 vs image height32);
   - hair samples processing has per-style `continue`/`shown++` and only 8 columns; marker x=31*column+28 for column=hair_style%8 with 0→8, y126, only when on current page and <= count; default hair_style=1 so style 0 sample has no marker until changed;
   - hair colour marker x=66+22*color y165 (4x4), click swatches x=56+22s..77+22s (22 wide), y164..187 (24 high);
   - preview turn rectangle (form+335..448 y+38..202) overlaps all swatches and gender/hair/skin clicks; because the toggle test is `if`/`else if` with turn, but skin/hair/colour tests are separate `if`s, clicking a swatch also turns the preview; clicking gender/hair also rotates; clicking locked skin is allowed and only rejected on OK with "Skin Lock"; skin count/hair count are server values from OP_LOGIN AC_CONFIG (defaults4/20);
   - preview toggle normal drawn at (429,46) 11x16, hover drawn shifted +11px x (440..450), hit/hover x430..445 y44..66;
   - hair style render uses `GfxLibrary_FemaleHair` for gender0 and `GfxLibrary_MaleHair` for gender1 (`Gfx_menu.cpp:1126-1138`) — opposite of the newly labeled gender icons if icons depict male/female; sampled at face value in data/doc;
   - editing uses `GetHeadRect(0,i)` for all skin heads regardless gender, but composed hair preview uses current gender in `GetHeadAndNeckRect`.
   - form OK/Cancel click areas are 89x27 vs drawn 90x28; toggle/click use x/y last move. Form background 465x257 is drawn while `form_x`/`form_y` not reset on open; drag hit includes +1 px beyond width/height. Preview player rect shifts right 18px when direction >1 (up/right) and mirrors up/right; our figure rect uses left-facing base.
10. Change password: Old Password is constructed with Password filter and no spaces but **not** `SetPasswordMode(...true)`, so it is displayed in plain text, unlike New/Confirm (`Sys_mouse.cpp:3977-4010`); labels are at y40/78/130/168 while boxes y39/76/128/166 (1-2px offsets); labels drawn with `dialog`, edit text `popup-edits`; Cancel removes preview player (harmless here) and both buttons use last-move x/y. `GetPasswordProblem` lowercase check is `password[k] >= 'a'` without upper bound (`Sys_edits.cpp:421`), so symbols `{|}~` satisfy "lowercase" check; `GetFillRect` draws fill at destination x+width-46 but source x=370 on sheet from y=2*row, 1px high while meter back is 40x1 at same y (`Gfx_edits.cpp:159-162`). Old password icon etc.
11. Password reset waiting step: `recover_wait=70` is set only in `ShowRecoverStep(0)`, not in ShowRecoverStep(1) (which is entered from message close by direct assignment), so if the user or server takes >=70 timer ticks before the accepted box closes the waiting screen advances to code entry on the next tick (`Ctrl_menu.cpp:164-173,783-795`, `Sys_mouse.cpp:3578-3583`). `reset_anim_ticks`/`signup_anim_ticks` are incremented per *render*, not timer, and are uninitialized in the controller constructor (`Ctrl_menu.cpp:11-102`, `Gfx_menu.cpp:1236-1276`). Password reset has an invisible old at-sign hot area at (580,353,21,21) that tries to focus non-existent Email edit (`Sys_mouse.cpp:4345-4350`). `form_sheet` is not loaded when `skip_softpad=false`, so reset/signup cursor and form fill are blank there (§1).
12. Signup code: waiting step lasts `activation_wait=40` timer ticks (`Ctrl_menu.cpp:154-162,749-775`); cursor y uses `14*row+235` with row min(activation_step-1,1); confirm button only from step2; email scroll is advanced per render not timer and draws 26-char window (`Gfx_menu.cpp:842-857`); background style1 only adds code label at 362,303; `LoadSignupCodeScreen(0)` reuses previous `side_artwork_id` (can be unset if account screen wasn't shown? normally set). Wrong PIN reply sets `activation_step=2` but does not call ShowActivationStep(1) so code edit already exists; okay. Confirm click always plays click even if step<2/disabled. On success account created reply returns to main and shows Welcome plain message (`Packetproces.cpp:592-600`).
13. Message box: wrapping mutates `message_lines[0]`/`[1]` every render and only wraps first line; line2 not wrapped; body values appended with a space (`"... "`), long title no clip; Close/Confirm button hit regions are 89x27 vs drawn 90x28 (`Gfx_menu.cpp:923-939`, `Sys_mouse.cpp:3560-3588`); pressing OK/close starts window drag via OnMouseDown before click closes it; Enter/Escape close message boxes with sound/no sound but skip RecoverNotice/RecoverAccepted/recover-step side effects; Enter also closes while `account_progress` timer then re-enables Create Account and cancels send (`Animationprotector.cpp:698-706`). Progress bar fill color `0x00DCDCB4` → `#b4dcdc`, width can be up to 256 inside a 260 bar; `GetAccountProgress` uses reply timeout and `waited/timeout*256` double truncation. Message box positions persist across opens (default 175,166). Confirm box after server delete confirm is separate from the first plain "Confirm?" box.
14. Text window: `AddWrappedText` has no guard for a single word wider than 280; if `fitting_part` never reaches width and text has no space before max? The loop `for i` sets fitting_part each space and if prefix>=max adds fitting_part (possibly previous word) and deletes; if a single unbroken word >280 no space condition `i==text.Length` sets prefix whole word >=max, adds `fitting_part` from previous (empty) and deletes empty -> text.Length unchanged -> infinite loop (`Ctrl_menu.cpp:241-291`). Empty lines consume a row without drawing; dragging from arrows/OK also initiates window drag; scrollbar thumb drawn at y+82 while hit starts +81; OK hit height29 vs drawn28; no wheel/keyboard scrolling; text window OK can fire under an overlapping message box because checked before message handlers. `UpdateScrollbarHover` calls `DragScrollbar` on every move even when not dragging (no effect unless flag). Thumb position/scroll offset double→int truncation.
15. Loading: tip wrapping can hang on an unbroken tip wider than 180 (`TMainForm.cpp:3637-3664`); `loading_frame`/tip scroll advance in `UpdateIntroAndDelays` every 40th fast tick not per render; spinner frame `loading_frame/2` is 0..3 for frame0..7; `loading_tip` is random 9 strings; Map/Item/NPC/Skill/Class/Guild priority tested top-down; `entering_game` starts false so early loading shows "Wait" then after 12 passes "Loading Game"; stop conditions at reply timeout 150; `GetText(tip_index+369)` has typo/off-by-one? Stringunit GameText_Wait=368; tips indices 369..375 exist in string data; recorded as value. `is_loading_world` keeps base substate visible behind spinner; base screen controls blocked.
16. Character select: corner close only closes socket/stops loading, does not switch substate (may leave screen until disconnect handler); corner hit is slanted not rectangular (`3*y+560>x` for y11..16, `y+594>x` for y17..30, x594..624; `Sys_mouse.cpp:576,3829`); login/delete buttons drawn 90 wide but hover/click region 101 wide (extends 11px right); slot figure click regions are 106x106 rectangles around figures; change/new buttons click y416..456 (41 high) vs drawn 39 high; badges are drawn with `WAIT` only (no SRCCOLORKEY) from a color-keyed sheet (may show black corners); empty slots still hover buttons but clicks require occupied; name centering formula uses `TextWidth/2`; slot frames use same graphic three times; `GetDrawGroup` returns 0 for occupied and 2 for empty (naming inversion); keyboard `1` also accepts Numpad0/1, `2` Numpad2, `3` Numpad3 (`Sys_keyboard.cpp:268-309`); `ParseCharacterList` sets draw_group Empty for characters, Taken for empty slots; badges only if occupied; rows sizes 10; delete first click opens Plain message not Confirm, then server reply Confirm box (two stages).
17. Fonts/styles: `color_popup_edits` is initialized at `Filethemes.cpp:34` (0xB4C8DC → #dcc8b4); `color_edits` and `color_chat_edit` default 0 (#000000) make edit text black; `color_menu_version` #beaa96; `color_popup_caption` and `dialog_caption` are 0xC8F0F0 → #f0f0c8; `color_top_bar` 0xC8C8C8 and `color_bottom_bar` 0 (#000000); `color_dialog_link_over` #dcdcdc and `dialog_link` #b4b4b4; `color_chat_*` converted values are in theme.toml. `Fonts::DrawString` doesn't reset font face/size between calls, so callers must set both; menu does (`Gfx_menu.cpp:663-665` etc). `Fonts::TextWidth` returns 0 when fonts disabled, which makes wrapping algorithms treat text as fitting (control flow quirk).
18. `Gfx_edits.cpp`: `background_visible` has an empty implementation (never paints a background); strength meter uses a source x of 370 in a 410-pixel surface while destination x is edit width - 46; caret x uses current line_buffer width +7 (text starts at x+5, so 2 px gap), single-line clipping starts at the crossing character (can overflow by a character); multi-line split does not clamp `first_line` after `scroll_offset` subtraction? It clamps; `GetVisibleLineCount` returns stored count +1 (off-by-one for callers); `SetText` sets scroll_offset 10000 relying on draw clamp; invalid `Edit` id operations return 0; `FocusClickedEdit` compares id string; editing never supports cursor movement/selection.
19. `Gfx_menu.cpp`/surface loading: menu loads surfaces via `LoadSurface` without checking return beyond bool; `LoadArtwork` uses bitmap width/height for source rect and sets black color key; `LoadMenuGraphics` single_panel branch fails to load `form_sheet`/`checkbox_sheet` when keypad is used; `GetScrollIconRect`/button rects are 1 px narrower/shorter than their sheet pitch cells by design; `GetMainMenuButtonRect` width179,height39, `GetWideButtonRect`119x39, `GetSmallButtonRect`90x28, `GetArrowRect`7x11, `GetCheckboxRect`199x14, `GetBackRect` dynamic; `GetKeyRect` width21,height19 pitch22/20; `GetScrollIconRect` width16,height15; `GetIconRect` width32,height31 while formula left31 spacing; `GetCellRect` 58x58; `GetPaperdollFrameRect` 405x290 with only two frames in 580-high surface, no clamp for server frame values >1; `GetListIconRect` 15x15; all literal values are in sprites.common.toml.
20. `GetSmallIconRect(-1)` is actually called for chat continuation lines whose stored icon is `ChatIcon_None = -1` (`Ctrl_chat.cpp:537,662,795`, `Gfx_interface.cpp:1476-1557`): the getter returns `[0,-13,13,13]` (negative top) which is invalid for a surface blit; stored as `iface.small-icon--1` with the source numbers and noted as a client bug.
21. `GetSpellProgressRect(progress)` computes `width = progress * 0.36` as double and truncates to the integer `right` field, so progress 1 and 2 have width 0 (invisible) and the bar only reaches 36 px at 100 (`Gfx_interface.cpp:662-670`); `GetHealthBarFillRect` uses the same 0.36 scale via `HEALTH_BAR_SCALE` in `Sys_players.h:20` (classic percent math).
22. Dead/unused data: `MainForm->animation->menu->gender_arrow_hover`, `hair_style_arrow_hover`, `hair_color_arrow_hover`, `skin_arrow_hover` are set but never read; `letter_delay_ticks` tracked never read; `title_idle_ticks/cycles` background change algorithm odd (background changes after ~13 timer ticks because ticks not reset while title_idle_cycles increments each tick after threshold); `MenuController::unused_value`; `Gfx_menu.cpp:149-204` has many fixed rects for fields; `RenderHairStyles` uses `stand_sheet` head `GetHeadAndNeckRect` but skin selector uses `GetHeadRect(0,i)`; `MainForm->animation->menu->intro_finished` set but not used elsewhere; `connect_for_login` is cleared in ShowPendingScreen/HandleDisconnect but never set true in `OpenLoginScreen` (which sets connect_for_recovery=true for Play, a probable bug/oddity in the rebuilt client); `GetSkipSoftpad` default true.
23. Credits: line spacing/delay style `s` draws at x+10 in grey; `h` color #fae628, `t` white, `n` sampled colors; initial `/Gfxprotection` credits uses `LoadMenuBackground` erasing artwork until finished, then random artwork appears while still Credits; no mouse handling on credit lines; `credit_name_color` checks red<60 & green<60 & blue<60 or 2R+B<120 (reads bottom_red etc; `SampleCreditNameColor` uses raw pixel byte order) — literal colors stored.
24. Menu loading/update texts: `GameText_UpdatingMap` etc are `{text:game.UpdatingMap}`; `loading_tip` uses arbitrary string index 369..375 not named enum in K (we define `menu.loading.tip`).
25. The file `Gfx_menu.cpp` `GetMainMenuButtonRect`/wide/small functions return RECT right/bottom exclusive dimensions 179x39,119x39,90x28 (one less than the sheet pitch 180/40,120/40,91/29); all sprites use width=right-left, height=bottom-top. This is intentional padding in the source art and is preserved.

## 6. Format gaps

1. **Screens have no visibility/condition**: overlay screens (message box, text window, loading overlay, form windows) are represented as always-existing screen files; format has no `when`/`visible` field on a screen and no "overlay open" value relation. Proposal: allow `when` on screens or `opens` flags/conditions; document that these screens are shown only when their client controller open flag is true (message/text/form/loading values).
2. **Dynamic getter geometry**: `GetBackRect(width,height)` returns a variable crop of a solid-filled `chat_panel_surface` (no bitmap resource); we stored synthetic `iface.back` with `file=0, graphic=0` and `color` in document (fill #0c0c0c). `GetPercentBarRect(percent,row)`, `GetHealthBarFillRect(color,length)`, `GetStatusBarFillRect(bar,segments)`, `GetSpellProgressRect(progress)` return variable-width strips; we enumerated the bounded client ranges as separate sprites, but a format-native `bar` would be better. Proposal: add `sprite` with `fill`/`crop_from` or allow `bar` to name a source strip plus `value`/`max`; define how dynamic argument sprite keys are represented (or add `sprite = "pattern"` with parameter expressions).
3. **Runtime-valued sprite/position/index**: keypad cursor position `x=22*col+294`, `GetKeyRect(column,row)` depends on values; hair preview is composed from dynamic gfx009/gfx010 resources with cache key; hair-style marker x depends on `hair_style %8`; scroll thumb y depends on `scrollbar-position`; step arrows move with tick/20; artwork/background choice is random. Format has no expressions, no `x = base + step * value`, no dynamic sprite lookup by value, and `[sprite.frames]` only expresses fixed source step/animation. We used `special` elements with documented `settings`, but an export player cannot render them from plain `image` rules. Proposal: add optional `place`/`offset_by` value binding on elements and `sprite`/`graphic` value selection (e.g. `when` on derived values or `sprite = "{value}"`), and represent composed graphics as a documented `special` recipe.
4. **Conditions can only compare a value to a literal**, not two values or compounds (`8*hair_page < hair_style <= 8*hair_page+8 && hair_style <= hair_style_count`, `skin_count <= skin`, `8*page+8 < count`). We introduced derived flag values (`menu.preview.skin-locked`, `menu.preview.hair-style-visible`, `menu.preview.next-hair-page`) computed in the client, described in values.menu.toml; proposal allow arithmetic/comparison conditions or bound expressions. Also `is/not` has no empty-string test, so `DrawLoginText`'s "only if password != ''" is described in prose rather than condition.
5. **One `hit` per element cannot model separate hover, click and drawing boxes**: many controls have three different rectangles (e.g. login recover 199x14 drawn, 83x16 hit, hover same hit; login confirm 90x28 drawn but hover 91x30 and click 91x33; delete key 15x15 drawn but 5x15 click; create-character OK 90x28 drawn vs 89x27 hit; character-select buttons 90 wide drawn vs 101 wide hit; slanted corner close). Proposal: separate `hover`, `click`/`hit` (already) and `rect`, plus a shape/polygon or `slant` field for corner close; document format currently only allows rect/hit and we put click bounds in `hit` and hover differences in text/coverage.
6. **Edit fields missing** for the client's edit rules: `allow_spaces` / `no_leading_space` / `no_double_spaces`, numeric `min`/`max` (format has min/max fields but not documented in format.md), `char_filter` exact enum semantics, `case` mode semantics (names like Upper/Lower/CapitalFirst/Code/Name differ from free text), `strength` meter thresholds/colours and `len/max` counter, `redraw_ticks`, `editable`, `background_visible` (empty), `multiline` scroll offset/lines count, `max_length` default 64, caret blink/hit rules. We stored `filter` as descriptive strings (`alphanumeric`, `password`, `letters`, `email`) and `case` as `code`/`name`, `border`/`background`, `password`, `strength`, but the space flags and numeric restrictions are only in this document. Proposal: extend edit schema with `spaces`, `leading_space`, `double_space`, `numeric_min`, `numeric_max`, enumerated filters/case values and strength rule reference.
7. **Screens/pages cannot express per-page button sprite/action ids cleanly in one element**: we used five separate `close-*` elements with `when` page (same rect) and four separate `password-reset` confirm conditions; format allows duplicate rects but editor/export will show multiple overlapping elements. Proposal: `pages` on elements or conditional fields (`sprite_by_page`, `action_by_page`) or a `page` variant element. Similarly screen pages are a flat list; page names are ours (`enter-account` etc) mapping to enum numbers (documented).
8. **Sprite rectangle convention / right-bottom exclusive** is not stated in format.md; source code `right/bottom` are exclusive (width = right-left, height = bottom-top). Format examples use width/height; we converted all; add note to format.md. Also `transparent` only `black`/`none`, while surfaces may be color-keyed or alpha-blended (`AlphaBlt` level) — `opacity` is only on image elements, not sprites, and `bar` has no background sprite.
9. **`special` settings are untyped/unchecked**; `credits-scroll`, `graphic-at`, `hair-styles`, `hair-style-marker`, `value-marker`, `keypad-cursor`, `menu-step-cursor`, `scroll-thumb`, `fill-color` have settings objects documented only here. Proposal: define a named settings schema per special rule in format.md or add first-class kinds for fill/scroll/animation/composed graphic.
10. **Sound names / drag targets / hints**: `sound` is free text; no enumeration or mapping to `SfxSound_*`. We used readable names (`click`, `dialog-click`, `arrow`, `select`, `item-pickup`, `send`, `notice`, `delete`, `disconnect`) and mapped them to client constants in §2; `drag` values and slider track travel are free text. Proposal: define shared sound keys and drag/drop target conventions.
11. **Hidden hot areas and dead controls**: login/grid/password recover hot area without visible checkbox in two layouts, password reset old at-sign hot area with no visible control, and dead hover flags have no natural element semantics; we added `area` elements without sprites and documented dead flags as gaps. `account-name-grid.continue` click is unconditional (whole-screen click) which `hit` cannot express without pretending a whole-screen button; we kept its visual/hover bounds (`382,391,91,30`) and documented the actual handler. Proposal: allow `hit = "screen"` or an `area` element with `when` state (and separate `click`/`hover`).
12. **Sprite aliases**: `iface.status-icon-<n>` bare aliases next to `-false`/`-0` and `menu.arrow-*`/menu-specific arrow aliases are duplicate cut-outs for tool compatibility; format has no alias keyword. Proposal: allow multiple keys or canonicalization rule; currently harmless duplicate sprites.

## 7. Second pass corrections

Numbers and elements were compared line by line with `Gfx_menu.cpp`, `Gfx_menu.h`, `Gfxprotection.cpp`, `TMainForm.cpp` menu ranges, `Ctrl_menu.cpp`, `Ctrl_credits.cpp`, `Ctrl_into.cpp`, `Gfx_intro.cpp`, `Gfx_edits.cpp`, `Sys_edits.cpp`, `Sys_edit.cpp`, `Sys_mouse.cpp` menu ranges, `Sys_keyboard.cpp` menu ranges, `Filethemes.cpp`, `Fonts.cpp`, `Gfx_alpha.cpp`, `Packetcontrols.cpp`, `Packetproces.cpp`, `Animationprotector.cpp`. Corrections made during the second pass:

1. Added the four main-menu buttons (Create Account, Play, Credits, Exit) and their click/hover regions to `login`, `account-name-grid` and `password-grid`; `RenderMainLoop_Menu` draws them on those substates too (`TMainForm.cpp:3493-3496`) — a missing-screen-element correction.
2. Corrected `account-name-grid.continue` hit region from the PasswordGrid submit rectangle `[360,388,91,30]` to its actual visual/hover `[382,391,91,30]` and recorded the coordinate-less click handler as a difference.
3. Corrected hair-style-marker special settings from a misleading `pitch_column` to `column_pitch=31, offset=28` after checking `31*column+28`.
4. Corrected sprite display names for menu backgrounds/loading frames (removed raw graphic numbers from names) and rechecked all 1,265 sprite rectangles against getter formulas (`right-left`, `bottom-top`), including the 0.36 health/spell progress rounding and 2-px percent bar height.
5. Expanded `iface.wide-icon-*` from 45 guessed 3-frame emotes to all 60 frames (`Sys_players.cpp:69-72` shows `emote_frame` takes values 0..3 before wrapping, so `emote_first_frame + emote_frame - 1` reaches every frame 0..59).
6. Verified every `AddEdit` (29), every direct draw call (184 across `Gfx_menu.cpp`, `TMainForm.cpp`, `Gfx_edits.cpp`), all 31 drawing functions, and all 103 mouse/hover/drag/focus test blocks (102 covered, 1 dead-flag gap); no WRONG line from `gui-check.py` (frontend check reports 331 elements, 1265 sprites, 88 values, 58 actions, 0 messages).

