# Visual review A — tour screens 01–28 (December 2026)

Scope: `target/review/tour/1024x768-01…28-*.png`, each read on its own, plus the matching
`1920x1080-*` shots (contact sheets and crops) for layout scaling. This is a visual review only:
no code was read or changed. Where a finding confirms a code-level finding from
`2026-12-audit-shell.md` (S#) or `2026-12-audit-content.md` (C#), the id is cited. Checklist
references: `productive-tools.md` §4 = "PT#", `content-tools.md` §4 = "CT#".

Severity: blocker / major / minor / polish. Effort: S (hours), M (a day or two), L (more).

---

## Cross-screen findings (seen on many screens)

### VA1 — Record editors are unusable at 1024x768: about 90 px of editable fields
- Screens: 1024x768-16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 27, 28
- Severity: **major** · Effort: M
- What is wrong: with the default bottom dock open (Output, 230 px tall), the record editor shows
  the Preview group (~130 px), the Record header (~120 px), a tab strip, then a tab body only
  ~90 px tall (y≈390–478) with its own scrollbar, then the field-help strip. Item General shows
  two and a half fields (the third label "Inventory size" is cut through its middle); Item Stats
  shows one row of fields; NPC Drops shows two help paragraphs and the grid header with **zero
  drop rows**; NPC Talk shows the talk-line grid's top border and a clipped "Add" button
  (`…dd` at x≈916–985); in 21 the "Simulate drops" button and the Simulated results are not
  visible at all, so screens 20 and 21 are pixel-identical. Shop Trades grid is two rows tall
  inside an outer scrolling pane (nested scrollbars). PT#7, PT#8.
- Fix: (1) make the Preview group and the Record header one compact header row (preview on the
  left, Name/Graphic/Type next to it, Referenced by on the right — the layout already used at
  1920x1080) at every width; (2) give the bottom dock a default height of ~150 px at 768 px
  window height and let documents claim a minimum height before docks grow; (3) let list tabs
  (Drops, Talk, Trades) fill the remaining height with the grid instead of scrolling the tab.

### VA2 — At 1920x1080 record editors stop half way; the field-help strip floats mid-screen
- Screens: 1920x1080-16, 17, 18, 19, 23, 24, 25, 28
- Severity: **major** · Effort: S
- What is wrong: the tab body ends where its content ends, the white field-help strip
  ("Name — Item name shown in inventory…") is drawn directly beneath it at y≈495, and a 300+ px
  empty grey void follows down to the Output dock (item editor y≈520–830; class editor
  y≈200–420 on the sheet). It reads as a rendering bug. PT#7.
- Fix: dock the field-help strip to the bottom edge of the document (VS6 property-page
  description pane), and let the tab body fill the space above it (grids stretch, forms top-align).

### VA3 — Reference "picker" controls are a bare value plus a stranded ▽ button
- Screens: 25 (Parent class), 27 (Class), 28 (Spawn map, Sleep map, Alternate spawn map);
  worst at 1920x1080-16 (Class requirement), 27, 28
- Severity: **major** · Effort: M
- What is wrong: the control is an icon + text ("(none)", "Unnamed map 4", "Upstairs") with no
  field border, and a small ▽ button placed at the far end of its grid cell. At 1920 the button
  is 270–320 px away from the value (shop "Class: (none)" value at x≈985, button at x≈1300;
  item "Class requirement" button at x≈1868). In the inn editor one map reference uses four
  controls (value link, ▽, "Pick on map…" button, "Show on map" link). Next to real combo boxes
  ("Stat group", "Type") it looks unfinished. PT#30, CT#2. Related: S3.
- Fix: render reference fields as a sunken, combo-box-sized field (icon + name inside the
  border, drop arrow attached at its right edge, fixed width like other combos), with Go to /
  Pick on map / Show on map in a small "…" menu or a single adjacent button.

### VA4 — Range hints and unit words repeat on every numeric field
- Screens: 16, 17, 19, 22, 25, 27, 28 (both sizes)
- Severity: minor · Effort: S
- What is wrong: almost every spin box carries both a unit and a grey range: "Level requirement:
  [0] level 0-253", "Minimum level: [0] level 0-252", "HP: [4000] hp 0-16,194,276", "Sleep cost:
  [0] gold 0-16,194,276", "Talk rate: [100] % 0-100 100% (always)", and the class editor lists
  "0-64,008" six times in a column. "level" after "Level requirement" is redundant; ranges such as
  16,194,276 are storage limits, not design guidance. The same clutter was removed from stamp
  forms once (C16, maps.md #5).
- Fix: drop the range text from the form; show min/max in the tooltip and in the field-help
  strip; keep units only where they add meaning (gold, %, ms), and drop "level" after level fields.

### VA5 — Button and caption capitalisation is inconsistent across the app
- Screens: 01, 03, 13, 15, 20/21, 28; group captions in 13
- Severity: minor · Effort: S
- What is wrong: buttons mix Title Case ("New Project…", "Open Project…", "Add Files…",
  "Add Folder…") with sentence case ("Reset layout", "Clear recent", "Simulate drops", "Pick on
  map…", "Show on map"). The same command is "Reset layout" in Options (13) and "Reset Layout" in
  Help (15). Options group captions "Default folders" and "Recent projects" break the brief's
  "Title Case group captions" rule; record editors use "Alternate Spawn", "Effect Preview"
  (Title Case). Bottom tab "Find results" vs title-cased menu items.
- Fix: one rule, VS6/Office 2000 style: Title Case for buttons, tabs, group captions, menu items
  and dialog titles; sentence case only for labels' explanatory text. Add a test that scans
  visible captions.

### VA6 — Inactive bottom-dock tabs look disabled, with a trailing separator
- Screens: every screen (01–28), e.g. 06 bottom strip "Problems | Output | Find results | Git |"
- Severity: minor · Effort: S (bevel)
- What is wrong: the unselected tabs Output, Find results and Git are drawn in grey (disabled)
  text with no tab outline, separated by "|" bars, and a stray "|" follows the last tab. They read
  as unavailable commands, not as clickable tabs. PT#2.
- Fix: draw unselected bottom tabs in normal text with the classic VS6 flat-tab outline; remove
  the trailing separator. Log as a bevel gap.

### VA7 — The field-help strip shows jargon and table blurbs, and has an unlabelled button
- Screens: 17, 19, 24 (and 20 where it is blank)
- Severity: **major** (24) · Effort: S
- What is wrong: when no field has focus the strip shows the table description instead of
  being useful: 24 "Spells and skills: spell/skill pub records (not the shop ESF)." — raw format
  jargon ("pub records", "ESF") on a main surface; 17 "Items: equipment, consumables and special
  items."; 20/21 the strip is empty white. The tiny "·" button at the strip's right edge has no
  glyph meaning or visible label.
- Fix: rewrite table descriptions in plain words (no file-format names), show "Select a field to
  see what it does." when nothing is focused, and give the button a clear ▾/▴ collapse glyph plus
  a tooltip "Hide description".

### VA8 — Screenshot window is offset by 8 px; status bar text is cut off on every screen
- Screens: all (e.g. 06 status bar "Loaded project in 179 ms" clipped through the baseline)
- Severity: minor · Effort: S
- What is wrong: the main window sits at (8, 8) on a 1024x768 desktop, so a teal band shows top
  and left and the bottom 8 px (status bar text) and right edge are cut. Either the tour does not
  maximise, or the app does not size to the work area. Every review shot looks broken because of it.
- Fix: maximise the main window on first run (and in the tour harness), or size it to the
  screen's work area.

---

## Start, new project, import, open (01–06)

### VA9 — Welcome page: stranded content and an empty Problems dock with no project
- Screens: 1024x768-01, 1920x1080-01
- Severity: minor · Effort: S
- What is wrong: the welcome block starts at y≈230 with 130 px of blank space above it and its
  left edge at x≈331 (not centred at 1024; centred at 1920 — inconsistent). The Problems dock is
  open with "Errors (0) Warnings (0) Info (0)" and an empty grid with no message, though no project
  is open (S8 confirms the blank empty state). The last line ("Open a project to browse its
  records…") repeats the purpose sentence. The Project tree shows a dotted tree connector in front
  of "No project open". The toolbar has Open but no New Project button.
- Fix: hide the bottom dock until a project is open (or show "Open a project to see problems.");
  top-align the welcome block with a fixed left margin; drop the redundant last line; render the
  tree placeholder as a centred empty-state label, not a tree node; add New Project to the toolbar.

### VA10 — "Welcome" and "Start" are two names for the same page
- Screens: 01–05 ("Welcome" tab), 06–15 ("Start" tab), 15 (Help says "Open a project from the
  Welcome page")
- Severity: minor · Effort: S
- Fix: pick one name ("Start Page", as VS does) for the tab, the menu item and Help text.

### VA11 — New Project: jargon and label/ordering differ from Import
- Screens: 1024x768-02, 03, 04
- Severity: minor · Effort: S
- What is wrong: description "Create a project folder with a manifest, schema files, build
  targets and Git setup." and checkbox "…configure the ID-lock merge driver" are internals.
  "Preset: 0.3.x" does not say what it presets. New Project orders Folder then Name and labels them
  "Folder:"/"Preset:"; Import orders "Project folder:" then "Name:" and says "Game version:" for
  the same choice. The default folder in 02 is inside the source tree
  (`…/crates/eostudio/New Project`). Large blank band between the status line and the buttons.
- Fix: description "Create an empty EO Studio project."; checkbox "Track changes with Git";
  label "Game version:" in both dialogs; order Name, then Location (VS convention) in both; default
  location from Tools > Options or `~/EO Studio Projects`; tighten the dialog height.

### VA12 — Import: Source File column truncates the part that matters
- Screens: 1024x768-04, 1920x1080-04
- Severity: **major** · Effort: S
- What is wrong: every Source File cell shows
  "/home/sorokya/Projects/EO/eostudio-tour-refresh/target…" — the identical prefix — and the
  file name (`dat001.eif`, `00001.emf`) is cut off, so the user cannot tell sources apart, even
  for the bold conflict rows. The dialog does not grow at 1920x1080, so the column is just as
  truncated. CT#36.
- Fix: show the path relative to the added folder (`client/pub/dat001.eif`), elide in the
  middle, full path in the tooltip; make the dialog resizable and larger by default.

### VA13 — Import: "Conflict, identical", "Vanilla pub", "Map 1" and an idle progress bar
- Screens: 1024x768-03, 04
- Severity: minor · Effort: S
- What is wrong: Status "Conflict, identical" contradicts itself (two identical sources are not a
  conflict the user must resolve). Format "Vanilla pub" is lower-case jargon. Maps are listed as
  "Map 1", "Map 2" although EMF files carry names. "395 data sets ready to import; 5 conflicts; 238
  files skipped." gives no way to see which files were skipped. A "Progress:" label with an empty
  bar is shown before anything runs, below a 90 px blank band. Two drop hints say the same thing
  ("You can also drop files or folders onto this dialog." and "Drop files or folders here").
  "0.3.x and 0.0.28 all parse…" ("all" for two).
- Fix: status "Same in both sources" (not bold, no choice needed); format "Vanilla (pub file)"
  or just "Vanilla"; map rows "Aeven (map 1)"; make "238 files skipped" a link that lists them;
  show the progress bar only while importing; keep one drop hint; "Both 0.3.x and 0.0.28 can read
  these files; choose the game version."

### VA14 — Open Project: file-name jargon, generic OK, stale status bar
- Screens: 1024x768-05
- Severity: minor · Effort: S
- What is wrong: label "Project folder or eostudio.toml:" exposes the manifest file name; the
  commit button is "OK" (PT#55 wants a verb); the status bar still says "Import dialog opened",
  left over from the previous dialog (also on 03/04 where it is just noise).
- Fix: label "Project folder:"; button "Open"; stop writing "X dialog opened" to the status bar
  and reset it to "Ready" when a dialog closes.

### VA15 — Problems panel wording and grouping
- Screens: 1024x768-06, 07, 11
- Severity: minor · Effort: S
- What is wrong: Category mixes case ("Unknown State" vs "Item spawn off the map"); Location
  "The maze (daily) · Line 113" capitalises "Line". Rows read "Death Cave #3 (2 places)" three
  times in a row with three different messages, so "(2 places)" is unclear (two maps? two tiles?).
  The Severity column repeats text that the icon already shows. The "Collapse" button next to the
  filter toggles has no object (collapse what?). The first message is cut ("…bounds 0-240, 0…")
  with no tooltip visible. S8 covers the missing empty state and quick fixes.
- Fix: sentence case for categories and "line 113"; group by map, then list each place as a
  child row; make the Severity column icon-only and narrow; rename "Collapse" to "Collapse All"
  or use the standard ⊟ tool icon with tooltip; tooltip the full message.

## Shell panels and dialogs (07–15)

### VA16 — Command palette: no shortcuts, no prompt, and weak fuzzy matches
- Screens: 1024x768-08, 1920x1080-08
- Severity: minor · Effort: S
- What is wrong: results show no shortcut column (the tour text promises shortcuts; PT#14).
  The input has no prompt text ("Type a command"). Typing "item" returns "Open Skill Masters
  Schema" (scattered-letter match) but no "Go to item…" entry; "Open Map Items" is ambiguous (item
  spawns?). At 1024 the popup straddles the tree splitter (x 232–791) instead of sitting in the
  document area. Related: S1, S6.
- Fix: right-aligned grey shortcut column; prompt text; require contiguous or word-start
  matches; rename to "Open Map Item Spawns"; anchor the popup to the top centre of the document
  area.

### VA17 — Go to: four identical "Wraith" rows
- Screens: 1024x768-09
- Severity: **major** · Effort: S
- What is wrong: the list shows "Wraith / NPCs" four times with nearly identical icons; the user
  cannot tell which to open. PT#13, CT#17. Related: S1.
- Fix: add a grey detail after the name when names repeat (level, graphic number or key, e.g.
  "Wraith — level 12, Ghost Mansion"), and put the key in the tooltip.

### VA18 — Find results: "Record key" rows hide the record name
- Screens: 1024x768-10, 1920x1080-10
- Severity: **major** · Effort: S
- What is wrong: key matches show Result "Record key" and Match "Wraith key" / "Ancient wraith"
  (the key, humanised), so the Result column does not say which record matched, while the next
  row says "Wraith Key · Name". "Record key" is jargon. The search option checkbox "Tables" is also
  jargon (the tree says Items, NPCs…; "Records" is the user's word). "108 results in 6 groups, 17
  ms" shows a timing. Matched text is not highlighted. CT#17.
- Fix: Result "Wraith Key · Key" (record name first, always); label the option "Records";
  drop the ms timing (keep it in Output); bold the matched substring.

### VA19 — Output panel looks disabled and has no tools
- Screens: 1024x768-12 (and every later screen, where Output stays open)
- Severity: polish · Effort: S
- What is wrong: the log has the grey dialog background (looks like a disabled edit), an empty
  horizontal scrollbar is always shown, lines have no time or source, and there is no Clear/Copy.
  The tour says it shows "validation" lines; there is none.
- Fix: white read-only background like the VS6 Output window; scrollbars only when needed;
  a small toolbar (Clear, Copy All); log the validation summary line.

### VA20 — Options: bare blank folder fields and an almost empty dialog
- Screens: 1024x768-13
- Severity: minor · Effort: S
- What is wrong: three empty edits, explained by a grey paragraph underneath ("Leave a folder
  blank to use the default: the current folder…"). The user cannot see what the default is.
  Group captions "Default folders"/"Recent projects" (see VA5). The "Layout" group holds one button.
  The recent-project row is "A4 Test Project – …r-refresh-1054338-…/project" (elided at the start,
  hiding where it is).
- Fix: show the effective default as grey prompt text inside each field; Title Case captions;
  elide the path in the middle; merge "Layout" into a "General" group.

### VA21 — About and Help dialogs: duplicated version, jargon, Mac key names
- Screens: 1024x768-14, 15
- Severity: polish · Effort: S
- What is wrong: About shows "EO Studio 0.1.0" and "Version 0.1.0"; "one deterministic project";
  "Built with the bevel UI toolkit 0.0.1." (only line with a full stop); "Icons, the UI toolkit and
  the data format readers are part of the EO Studio project." is unclear; no copyright line.
  Help lists "Ctrl+P / Cmd+P" in a Windows-style app; "View > Reset Layout" wraps between "View >"
  and "Reset Layout"; Ctrl+N is overloaded ("New project (or a new record in the Project tree)").
- Fix: About: title line, one-line description, "Version 0.1.0", "© 2026 EO Studio
  contributors. MIT licence.", "Built with bevel 0.0.1"; Help: drop "Cmd+P", keep menu paths on one
  line (non-breaking), add F2/Del/F5 entries (S18).

## Record editors (16–28)

### VA22 — Item editor: clipped inventory preview, unclear direction buttons, stretched fields
- Screens: 1024x768-16/17, 1920x1080-16
- Severity: minor · Effort: S
- What is wrong: the Inventory preview is cropped on the left and bottom (only part of the slot
  grid shows). Direction buttons are a 2x2 block "Down Left / Up Right" with no pressed state for
  the current direction (C9). At 1920 the Name edit stretches to ~600 px and the Type combo to
  ~380 px while numeric fields stay small. The General tab contains a group also captioned
  "General". Labels "Special 2", "Special 3" and "Doll graphic" are internal names.
- Fix: size the inventory preview to the slot graphic; use toggle buttons (or a single
  ↻ "Rotate" button with a direction label) that show the current direction; cap text fields at a
  sensible width (~40 characters); rename the inner group ("Properties") and give Special/Doll
  fields type-dependent names ("Paperdoll graphic", "Teleport map", etc.).

### VA23 — NPC Drops: Item column collapses after Simulate drops
- Screens: 1920x1080-20 vs 1920x1080-21
- Severity: **major** · Effort: S
- What is wrong: before simulating, the Item column fills the grid width. After pressing Simulate
  drops, the Item column shrinks to ~130 px ("small Health Po…" truncated) and a wide empty filler
  column appears to the right of "Simulated". The name column must stretch (brief: "Grids size
  their columns to content and stretch the name column").
- Fix: re-run the stretch-name-column layout whenever cell contents change; add a regression
  test in `tests/npcs.rs` that compares column widths before and after Simulate.

### VA24 — NPC Drops: two explanations that contradict each other
- Screens: 20, 21 (both sizes)
- Severity: minor · Effort: S
- What is wrong: grey line "Drop rows rolled once when a fightable NPC spawns; a winning row
  puts its item on the ground when the NPC dies." followed by black paragraph "Drop rows rolled once
  when the NPC spawns. Rates are out of 64000 and summed top to bottom in one roll; keep the total
  at or under 64000, because the row that crosses 64000 gets only the remainder…". Same subject
  twice, "64000" three times, and the Simulate drops button sits at the bottom left, far from
  Add/Remove/Up/Down.
- Fix: one sentence ("Each time this NPC spawns, one roll picks at most one drop; Chance shows
  each row's odds.") and move the 64000 detail to the Rate column tooltip; put Simulate next to the
  other grid buttons.

### VA25 — NPC "Referenced by" rows repeat the same map with "×3"
- Screens: 18–22
- Severity: polish · Effort: S
- What is wrong: "Ghost Mansion #4 (11,28) ×3", "Ghost Mansion #4 (15,3) ×3", "Ghost Mansion #4
  (28,14) ×3" — reads like three references counted three times each.
- Fix: "Ghost Mansion #4 — 3 spawns at 11, 28" or group under the map name with child rows.

### VA26 — Spell editor puts Icon in a tab; record header is half empty
- Screens: 23, 24
- Severity: minor · Effort: S
- What is wrong: items and NPCs show "Graphic" in the Record header; spells show only Name and
  Chant there (60 px of empty header below) and put Icon/Effect graphic in General > Graphics.
  "Referenced by (0)" sits above "Not referenced" (says it twice). The label "Nature:" is unclear.
  Play/Loop look like latched toggle buttons with a sunken frame. PT#29 (same field in the same
  place across record types).
- Fix: move Icon into the Record header beside Name like Graphic on items; header "Referenced
  by" without "(0)" when the list shows "Not referenced"; label "Kind:" (Spell/Skill); make Play a
  normal push button and Loop a check box.

### VA27 — "(none)" vs "None" and other inconsistent empty values
- Screens: 16 (Subtype "None"), 25 (Parent class "(none)"), 27 (Class "(none)"),
  28 (Alternate spawn map "(none)"), 27 Crafts "(empty slot)"
- Severity: polish · Effort: S
- Fix: one convention: "(None)" for an empty reference, "None" only for an enum value named None.

### VA28 — Class Stat Curve: abbreviations
- Screens: 26 (both sizes)
- Severity: minor · Effort: S
- What is wrong: legend "Dmg Acc Eva Arm HP TP SP"; preset hint "Even: 3 pts/lvl into STR, AGI,
  CON"; left axis caption "Derived". The x axis ticks are 1, 100, 200, 253 (253 crowds 200 at
  1024).
- Fix: legend "Damage, Accuracy, Evade, Armor, HP, TP, SP"; hint "3 points per level into STR,
  AGI and CON"; axis caption "Combat stats"; ticks every 50 and label the end only when it does
  not collide.

### VA29 — Shop editor: two layouts for one kind of list, nested scrolling
- Screens: 27 (both sizes)
- Severity: minor · Effort: S
- What is wrong: at 1024 Trades has Add/Remove/Up/Down under the grid in a row, Crafts has
  Add/Remove to the right in a column; at 1920 both are to the right. The Trades grid is only two
  rows tall at 1024 and scrolls inside the scrolling editor. Trades grid rows are 24 px tall,
  Problems/Find rows 17 px. The Crafts detail text "A slot with item 0 or amount 0 is ignored"
  exposes "item 0" and is clipped at the bottom at 1024.
- Fix: buttons always in a right-hand column for every editable grid; one row height for all
  grids; Trades/Crafts as tabs at narrow widths so each grid gets the full height; reword
  "an empty slot is ignored".

### VA30 — Inn editor at 1920: X and Y split onto two rows
- Screens: 1920x1080-28
- Severity: **major** · Effort: S
- What is wrong: the flow layout puts "Spawn map … Pick on map… Spawn X: [24]" on one row and
  "Spawn Y: [27]" alone on the next, likewise "Sleep cost … Sleep map …" then "Sleep X / Sleep Y",
  and the alternate spawn block. A coordinate pair is split across rows and columns, and the ▽
  button floats ~100 px from its map name (VA3).
- Fix: fixed rows per group at every width: row 1 "Map: [picker] [Pick on map…]"; row 2
  "X: [ ] Y: [ ]" side by side. Put "Sleep cost" on its own row.

---

## Overall impression

The screens already look like the right kind of product: classic chrome, real game graphics in
previews and trees, clickable "Referenced by" lists, plain-language help on most groups, and
dialogs with good empty states (Open Project, Import). What stops it feeling professional is
mostly **layout**, not features. At 1024x768 the record editors show only a sliver of their
content, so every record tab looks broken; at 1920x1080 the same editors stop half way and leave a
grey void, and flow layouts split coordinate pairs and strand picker buttons. Small inconsistencies
add up: Welcome/Start, Title vs sentence case, "(none)"/"None", "Folder"/"Project folder",
"Preset"/"Game version", two button layouts in one editor. A handful of jargon strings ("pub
records", "ESF", "Record key", "eostudio.toml", "ID-lock merge driver", "Tables") and the clipped
status bar in every shot make it look unfinished in ways a VS6/Office 2000 user would notice
straight away.

## The five changes that would help most

1. **Fix the record-editor frame (VA1, VA2):** compact header row at every width, field-help strip
   docked to the bottom, list tabs fill the height, smaller default bottom dock at 768 px.
2. **One real reference-picker control (VA3, VA30):** combo-sized, arrow attached, used for every
   map/class/item reference; fixed X/Y rows in the inn and other location groups.
3. **Fix grid column layout after data changes (VA23) and unify grid buttons/row height (VA29).**
4. **A jargon and wording sweep (VA7, VA11, VA13, VA14, VA18, VA21, VA27, VA28):** no file-format
   names or internal terms, Title Case captions and buttons (VA5), one name for the Start page
   (VA10).
5. **Make search results identify records (VA12, VA17, VA18):** disambiguate duplicate names in Go
   to, put the record name first in Find, show relative source paths in Import.
