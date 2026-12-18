# Visual review C: screens 56–82 (December 2026)

Scope: tour screenshots 56–82 in `target/review/tour/` at 1024x768 and 1920x1080. This is a
visual review only; no code was read or changed. Ids from the code-level audits are cited where a
screenshot confirms one (`S#` = `2026-12-audit-shell.md`, `C#` = `2026-12-audit-content.md`).
Checklist numbers refer to `productive-tools.md` §4 (PT#) and `content-tools.md` §4 (CT#).

Severity: blocker / major / minor / polish. Effort: S / M / L.

## Cross-screen findings (seen on many screens)

### VC1 — Grids of the same kind look different on every screen
- **Screens:** 61–64 (client strings), 67 (history), 66/74 (Git and loss report), 71–72 (build lists)
- **Severity:** major · **Effort:** M
- **Problem:** Each grid uses a different style. The client-string grids have a grey row-header
  column with a ▶ marker, 24 px rows and a white blank cell above the scrollbar at the right end of
  the header. The History grid has 16 px rows, no row header, and its columns stop at "Date",
  leaving an empty header stub (about 70 px at 1024, about 500 px at 1920). The Build and Targets
  lists use a third, denser style. The number column is "Line" in Credits, "No." in Word Filter
  and "ID" in Dialog/UI Texts.
- **Fix:** Use one grid style for list documents: no row-header column (the number column already
  identifies the row), the same row height (about 18 px for single-line text), the header
  continued over the scrollbar, and the last or name column stretched to fill (brief: "Grids size
  their columns to content and stretch the name column"). Use one name for the number column:
  "#" or "Line" everywhere.

### VC2 — Inactive document tabs and dock tabs look disabled
- **Screens:** 56, 57, 59, 60, 62–64, 68–74, every bottom dock strip
- **Severity:** minor · **Effort:** S (bevel)
- **Problem:** Inactive tab captions ("Aeven", "NPCs", "Credits", "History: Ablo Staff…") and
  inactive dock tabs ("Problems | Output | Find results | Git |") use the same grey text as
  disabled buttons (compare "Add Frame" on 59). Both dock strips also end with a stray separator
  (`Git |`, `Map Properties |`). In VS6 and Office 2000, inactive tabs keep black text on a flat
  face, and only the active tab is raised.
- **Fix (bevel):** Draw inactive tab text in the normal text colour, keep grey for disabled
  controls only, and drop the trailing separator after the last tab. Log the change in
  `docs/bevel-gaps.md`.

### VC3 — Bottom dock takes a third of the window at 1024x768 and strands the document
- **Screens:** 56–68, 80–82 at 1024; 66, 80 at 1920
- **Severity:** major · **Effort:** S
- **Problem:** The Output or Git dock is about 230 px high at 1024x768. The map viewport on 56 is
  420x400, and on 80–82 the item editor's Stats tab shows only three rows of fields above it. At
  1920 the reverse happens: the item editor on 80 leaves about 250 px of empty grey under the
  "Name" description strip, while the Git dock list shows only two rows.
- **Fix:** Default the bottom dock to about 160 px at 1024 (or a fraction of the height with a
  minimum), and let document content fill the remaining height (property area or description
  strip anchored to the bottom). Make Output collapse to its tab after project load, as VS6 does.

### VC4 — The Output log echoes "Opened …" for every document and shows a raw temp path
- **Screens:** 56–65
- **Severity:** minor · **Effort:** S
- **Problem:** Output fills with one line per click: "Opened NPCs", "Opened NPCs" (a duplicate),
  "Opened Crow – NPC graphic", "Opened Schema: Items", "Opened Ayla's Quest (rep)". The first line
  is the full `/tmp/eostudio-a1-ux-tour-refresh-…/project` path. "(rep)" is unexplained jargon,
  and the status bar repeats the same "Opened X" text.
- **Fix:** Log builds, imports, validation and errors in Output, not document navigation. Show
  the project path once, shortened in the middle with an ellipsis and the full path in a tooltip.
  Replace "(rep)" with the readable dialect name, or drop it.

### VC5 — Header and summary lines repeat the title and mix in instructions
- **Screens:** 59, 60, 61–65, 67, 68, 74
- **Severity:** minor · **Effort:** S
- **Problem:** Subtitles under titles repeat them: "Credits / Text lines · 28 lines", "Dialog
  Texts / Dialog texts · 4 languages · 276 texts", "UI Texts / UI texts · …". The Help page header
  packs an instruction into the subtitle ("Help page · 51 lines · Edit the page source on the
  left; the preview matches the game window"). The two sheet editors (59, 60) skip the bold title
  that every other document has and use a plain label ("Crow – NPC graphic · 18 frames · 100%"),
  so the header style changes between documents.
- **Fix:** Use one document header everywhere: a bold title, then grey facts that do not repeat
  the title ("28 lines", "4 languages · 276 texts"). Move instructions to the empty-state area or
  a tooltip. Give the sheet editor the same bold title ("Crow") with "NPC graphic · 18 frames"
  beneath it.

### VC6 — Validation and help text shows before the user has typed
- **Screens:** 69, 76, 79
- **Severity:** minor · **Effort:** S
- **Problem:** New Branch opens with the error-style text "Enter a branch name." under an empty
  field. Rename Key opens with "Key is available." while the field still contains the old key
  `gold`, and OK is enabled, so pressing OK does nothing useful. New Help Page shows "Name is
  available." for the generated default `new_page`. (PT#47, PT#48: empty required fields are not
  validated on input. Simple forms disable OK.)
- **Fix:** Show nothing (or neutral help) until the first edit. In Rename Key, disable OK while
  the new key equals the old key. Reserve the status line for real conflicts ("A branch named
  'dev' already exists").

## Map editor (56, 57)

### VC7 — Same map open twice as two "Aeven" tabs
- **Screens:** 56 (`Aeven ×` and a grey `Aeven`), 57 (two grey `Aeven` tabs)
- **Severity:** major · **Effort:** S
- **Problem:** Two tabs show the same caption. Either the map was opened twice (opening an open
  document should activate the existing tab), or the two tabs are different maps with the same
  name and nothing tells them apart.
- **Fix:** Re-activate the open document instead of opening a second one. If two different
  documents share a caption, add a short disambiguator, as VS does ("Aeven — map 5").

### VC8 — Map status strip shows raw numbers and changes its layout between views
- **Screens:** 56, 57
- **Severity:** minor · **Effort:** S
- **Problem:** On 56 the strip reads "Tile (45, 43) | Ground: 295 | Paste 3×3 at (45, 43) · Esc
  cancels | Zoom 100%". On 57 it reads "Centre (100, 100) | Layer: Ground | (empty) | Zoom 25%".
  The first field changes meaning (hovered tile against view centre), "Ground: 295" is a raw
  graphic id, and the third pane is an empty sunken box on 57. The status bar says "Copied 126
  cells" after a 3×3 copy, which counts cells × layers and reads like a bug.
- **Fix:** Fix the order to Tile | Layer: graphic name or thumbnail (tooltip "graphic 295") |
  Tool hint | Zoom. Hide the hint pane when it is empty. Report "Copied 3×3 tiles (all layers)".

### VC9 — Largest map at 25% still does not fit; no Fit command or overview
- **Screens:** 57 (1024 and 1920)
- **Severity:** major · **Effort:** M
- **Problem:** "Unnamed map 107" at the minimum zoom shows only a corner of the map, mostly
  water. The user cannot see the whole map at either resolution, and the toolbar has Zoom
  In/Out/Actual but no Zoom to Fit. This confirms C3 (minimap missing). The tab and tree name
  "Unnamed map 107" is a fallback label for a map without a name. See VC24: New Map never asks
  for one.
- **Fix:** Add View > Zoom to Fit (and a toolbar button) and allow zoom below 25% down to "fit".
  Restore the minimap (C3).

### VC10 — Tile palette has an unneeded horizontal scrollbar and the dock lacks a close button
- **Screens:** 56, 57
- **Severity:** polish · **Effort:** S
- **Problem:** The "Ground" palette always shows a horizontal scrollbar with nothing to scroll.
  Its caption bar has a pin button but no ×, unlike "Project" and "Output". Its tab strip reads
  "Ground | Entity List | Map Properties |": the active layer name is used as a dock name, so it
  changes with the layer.
- **Fix:** Wrap tiles to the dock width (vertical scroll only). Use the same caption buttons on
  every dock. Name the dock "Tiles" and show the layer in the palette header ("Tiles — Ground").

## Graphics library and sheet editors (58–60)

### VC11 — Library captions are truncated into identical "NPC graphic" labels
- **Screens:** 58 (both resolutions)
- **Severity:** major · **Effort:** S
- **Problem:** Captions from 10 upward are clipped to "NPC graphic" with no ellipsis, so every
  cell after the ninth has the same label. The selected caption "NPC graphic 5" also spills
  outside its highlight. The captions are generic even when the sheet is used: cell 5 is used by
  "Fox", yet its label says "NPC graphic 5".
- **Fix:** Caption each cell with the first user's name ("Fox", "+2 more" in the tooltip), or
  "#14" when unused. Shorten long captions with an ellipsis, and size the highlight to the
  caption.

### VC12 — Library layout does not scale: 4-column grid, huge empty "Used by" box
- **Screens:** 58 at 1920 (also 1024)
- **Severity:** major · **Effort:** M
- **Problem:** At 1920 the thumbnail grid stays 4 columns (about 340 px) wide. The preview stays
  220×200, and the "Used by" list stretches to about 1,400×600 px to show one row ("Fox").
  "NPCs – graphics library" floats next to the filter as plain text instead of a title. The
  detail line "NPCs sheet #5 · 18 frames" uses a raw "#5" and awkward wording.
- **Fix:** Give the thumbnail grid the flexible width (as many columns as fit), and give the
  detail column a fixed width with preview above and a compact Used-by list (C15: add a count,
  "Used by (1)"). Use the bold document header from VC5 ("NPC Graphics"). Detail line: "Fox ·
  18 frames · 64×80 px".

### VC13 — Library and NPC records share the caption "NPCs"
- **Screens:** 58, 59 (tab "NPCs")
- **Severity:** minor · **Effort:** S
- **Problem:** The graphics library tab is captioned "NPCs", the same as the NPC records table.
  Output also logs "Opened NPCs" twice for different things.
- **Fix:** Caption library tabs "NPC Graphics", "Character Bodies" (already right on 60),
  "Item Graphics", and so on.

### VC14 — Sheet editor toolbar: three button rows of mixed widths and two dead buttons
- **Screens:** 59, 60
- **Severity:** minor · **Effort:** S
- **Problem:** Eleven push buttons sit in three rows (Replace/Export Frames/Export
  Sheet/Clear Frame; Move Left/Move Right/Add Frame/Remove Frame/Animate; Zoom In/Zoom
  Out/Fit/Actual Size). Their widths differ, and they take about 90 px of height. "Add Frame" and
  "Remove Frame" are always disabled (confirms C13). "Animate" is a toggle drawn as a pressed
  push button, which reads as stuck. At 1920 the frame grid on 59 runs as a single line of 16
  cells, leaving the rest of the page empty.
- **Fix:** Use one bevel toolbar with icon buttons and tooltips (Replace, Export, Clear | Move
  ◀ ▶ | Animate as a checkable toolbar button | Zoom −/+/Fit/1:1). Remove Add Frame and Remove
  Frame until they work.

### VC15 — Frame preview hint is grey "disabled" text far from its context
- **Screens:** 59, 60
- **Severity:** polish · **Effort:** S
- **Problem:** "Arrow keys move; Ctrl+click selects more; drop a PNG on a frame to replace it."
  floats in grey about 80 px below the preview and looks disabled. The detail line on 60 wraps
  as "… Stand Female Down · 18 × 58 / pixels", leaving "pixels" alone on the second line. Body
  frame captions read "Stand Female Down" and "Walk Male Left 3", an awkward word order.
- **Fix:** Put the hint in the status bar or the grid's tooltip. Use a short unit ("18×58 px").
  Caption body frames "Female · Stand · Down" or group the rows by gender.

### VC16 — Sheet tab "Skin 0" uses a zero-based raw index
- **Screens:** 60
- **Severity:** minor · **Effort:** S
- **Problem:** The tab and header read "Skin 0", which is a programmer's index.
- **Fix:** Number skins from 1 or name them by colour ("Skin 1 (light)"), and keep the index in
  the tooltip.

## Client strings (61–64)

### VC17 — Dialog Texts and UI Texts have no edit toolbar and truncate every long line
- **Screens:** 63, 64 (both resolutions)
- **Severity:** major · **Effort:** M
- **Problem:** Credits and Word Filter have Add/Insert/Remove/Up/Down (Word Filter also has
  Sort). The four-language grids have only a filter box and an empty band where the toolbar
  should be (confirms C10). At 1024, most English and Dutch cells end in "…" ("The server could
  not process the l…"), with no detail pane or wrap. Dialog Texts are title/message pairs (1
  "Server busy", 2 "The server could not…"), yet the grid shows them as unrelated numbered rows.
- **Fix:** Add a detail pane under the grid that shows the selected row in all languages with
  multi-line edits, and give these grids the same toolbar (or an explanation of why rows are
  fixed). Show dialog texts as one row per dialog with Title and Message columns.

### VC18 — "Up"/"Down" and "Add"/"Insert" are unclear labels
- **Screens:** 61, 62
- **Severity:** polish · **Effort:** S
- **Problem:** "Up"/"Down" could be read as scrolling, and the difference between "Add" and
  "Insert" is not visible. Word Filter shows numbered rows ("No." 1–164) for a list whose order
  has no meaning.
- **Fix:** Use "Move Up"/"Move Down", or arrow icons with tooltips. Use "Add" to append and
  "Insert Above" to insert. Hide the number column for Word Filter, or keep it sorted.

### VC19 — Single-column grids stretch across 1,800 px at 1920
- **Screens:** 61, 62 at 1920
- **Severity:** polish · **Effort:** S
- **Problem:** "Text" and "Word" columns span the whole document for values of 3–20 characters,
  so the eye travels a long way from the line number to an empty row stripe.
- **Fix:** Cap the content width of single-column list documents (about 700 px) or add a detail
  pane on the right.

## Help page editor (65)

### VC20 — Help editor captions and preview proportions
- **Screens:** 65 (both resolutions)
- **Severity:** minor · **Effort:** S
- **Problem:** The group captions "Help page source" and "Preview (game help window)" are in
  sentence case, while the brief requires Title Case group captions. The preview draws a narrow
  white "game window" (about 200 px), and the rest of its half of the screen is plain grey. The
  tab is captioned "Index", which says nothing about what kind of document it is.
- **Fix:** Use "Page Source" and "Game Preview". Centre the game-sized preview in a dark or
  sunken frame so the unused area reads as deliberate. Caption the tab "Help: Index".

## Start page and Git (66–70)

### VC21 — Start page: greyed descriptions and a jargon sentence
- **Screens:** 66, 75–79 (behind dialogs), 1920 version
- **Severity:** minor · **Effort:** S
- **Problem:** The shortcut descriptions ("Find in the project", "Switch between panes") are in
  disabled grey. "Edits are saved with the project; Problems and Find stay in the bottom dock."
  explains internal behaviour rather than a next step. "Ctrl+," is easy to misread. At 1920 the
  content sits in the top-left 500×200 px of a 1,700 px document.
- **Fix:** Use normal text colour for descriptions. Replace the sentence with actions (Open
  Item…, New Map…, Recent documents). Write the shortcut as "Ctrl+Comma" or draw a key cap.
  Centre the block, or give it a max width.

### VC22 — Git panel: ambiguous "New..." button, single-line message, unclear staging
- **Screens:** 66–74 (Git dock)
- **Severity:** minor · **Effort:** S
- **Problem:**
  - The button next to the branch combo is labelled "New..." with three periods instead of an
    ellipsis, and does not say what it creates.
  - Pull, Push and Fetch are permanently disabled. The reason ("No remote configured.") is in a
    sentence below rather than in the buttons' tooltips.
  - The commit "Message:" field is a one-line edit.
  - Only "Stage All" exists: the rows have no per-row stage checkbox or button.
  - "Modified (unstaged)" repeats on every row.
  - At 1920 the Status column sits about 1,500 px from the names.
- **Fix:** Label it "New Branch…". Move the disabled reason into tooltips or hide remote buttons
  when there is no remote. Make the message box multi-line (2–3 lines). Add stage checkboxes per
  row with Staged/Changes groups so Status can read "Modified". Size the Name column to content.

### VC23 — Switch Branch with no other branch shows an empty, highlighted combo
- **Screens:** 70
- **Severity:** minor · **Effort:** S
- **Problem:** The "Switch to branch:" combo is empty but drawn with the blue selection bar, so it
  looks broken. Below it: "There is no other local branch to switch to.", OK is disabled, and the
  dialog has a large empty band.
- **Fix:** Disable Git > Switch Branch… when only one branch exists (tooltip with the reason), or
  show the current branch greyed in the combo with a "New Branch…" button in the dialog. Also
  fixes the empty space.

### VC24 — Diff and history headers expose raw keys, git jargon and bare graphic ids
- **Screens:** 67, 68
- **Severity:** minor · **Effort:** S
- **Problem:** On 68 the diff subtitle reads "Items · ablo_staff · Modified · 2 fields changed ·
  Working tree changes since the last commit". It shows the raw key, and "working tree" is git
  jargon. The Graphic row shows "360" → "361" as plain numbers next to tiny icons. On 67 there is
  no hint that double-clicking a commit opens its changes, and the grid leaves a blank header
  stub (VC1).
- **Fix:** Subtitle: "Item · 2 fields changed since the last commit", with the key in a tooltip.
  Show graphics as larger thumbnails with "#360" in grey. Add a status hint or a "View Changes"
  button on History. (Related: S17.)

## Build and export (71–74)

### VC25 — Build Project: Build All placed with secondary actions; list leaves empty rows
- **Screens:** 71
- **Severity:** minor · **Effort:** S
- **Problem:** "Build All" sits at the bottom left beside "Manage Targets…", away from "Build" and
  "Cancel", so a primary command reads like a secondary one. The target list is about 110 px high
  for 4 rows and shows no last-build result or format. The summary "Client: writes to build/client
  (game version 0.0.28). Existing numeric IDs are kept." is placed far below the list.
- **Fix:** Put "Build", "Build All" and "Cancel" together on the right, with "Manage Targets…" on
  the left. Add a Last Build column ("Passed 14:02" / "2 errors"). Fit the list to its rows.

### VC26 — Manage Build Targets: server-only options are active for the Client target
- **Screens:** 72
- **Severity:** major · **Effort:** S
- **Problem:**
  - With "Client" selected, "SQL migrations: (none)" is enabled and both "Migration engines"
    checkboxes (SQLite, MySQL / MariaDB) are enabled and ticked, although a client build has no
    database.
  - The intro sentence names a raw file ("…the game version comes from the project.schema.") and
    wraps across two lines.
  - The list says "Keep IDs" while the combo says "Keep existing IDs (stable)".
  - "Remove" is enabled although the intro implies every project has these four targets.
  - The title "Manage Build Targets" does not match the menu item "Manage Targets…".
  - The footnote "Output folder, file IDs and SQL migrations are saved when you choose OK." adds
    noise.
- **Fix:** Disable the migration controls for the Client target (or hide them, with a note:
  "Client builds have no database"). Make the File IDs labels match. Drop the file name and the
  footnote. Match the title to the menu.

### VC27 — Export dialog: ragged field widths, long temp path, redundant note
- **Screens:** 73
- **Severity:** minor · **Effort:** S
- **Problem:** The Format combo ends at x≈620, File IDs at ≈658 and Output folder at ≈697, so
  the right edges are ragged. The output path is a long `/tmp/…/expo` string cut at the right
  edge. "Export as EOSERV / etheos. Note: existing numeric IDs are kept." repeats the two combos
  above it. "The loss report opens in a tab" uses jargon before the user knows what a loss report
  is. Export overlaps Build > Build Project (both write EOSERV output), and the dialog does not
  explain how the two differ.
- **Fix:** Align all field right edges to the Browse button. Shorten the path in the middle with
  an ellipsis (tooltip shows the full path). Replace the note with "Anything EOSERV cannot store
  is listed in a report when the export finishes." Point to the Build targets, or merge Export
  into Build.

### VC28 — Loss report is a developer log: raw codes, file names, backtick code
- **Screens:** 74 (both resolutions)
- **Severity:** blocker · **Effort:** M
- **Problem:** This is the most "unfinished"-looking screen in this set.
  - The "Code" column shows `drop-rate-normalised` and `formula-conversion`.
  - Group headers are file names ("drops.ini (4)", "formulas.ini (40)").
  - Actions are lowercase ("normalised", "approximated", "dropped").
  - The Field column shows raw names ("rate", "formula `hp` (fu…").
  - Detail text contains code ("EOSERV has no trunc; emitted as `x < 0 ? ceil(x) : floor(x)`
    (argument evaluated twice)").
  - The 40 formula rows have an empty Record column.
  - The detail pane shows "Before: 51200/64000 After: 47360/64000" instead of percentages.
  - The header reads "Build EOSERV Server – 112 issue(s)…", which says "Server" twice, uses
    "(s)", and comes from the Export command.
  - The tab caption "Loss report" is lowercase, and the button is "Export JSON…".
  - At 1920 the Field column is still truncated while Detail has spare room.
- **Fix:** Group by severity, then by plain category ("Drop chances rounded (4)", "Formulas
  approximated (20)", "Formulas not exported (22)"). Columns: Severity icon, What, Record or
  Formula (readable name), Change. Show odds as "80% → 73.9%". Move codes and file names to the
  detail pane's "Technical details" line or tooltip. Header: "Export to EOSERV — 112 changes: 22
  removed, 20 approximated, 70 adjusted". Tab: "Export Report". Rename "Export JSON…" to "Save
  Report…".

## Delete and rename (75, 76)

### VC29 — Delete dialog: links in a modal, duplicate rows, "dangling"
- **Screens:** 75
- **Severity:** major · **Effort:** S
- **Problem:**
  - The 166 references are blue underlined-style links inside a modal, where they cannot be
    followed without closing it.
  - Rows repeat with nothing to tell them apart ("Marble Shop - Craft Ingredient" ×2,
    "Witch - Craft Ingredient" ×2).
  - They use a hyphen separator while elsewhere the app uses an en dash ("Crow – NPC graphic").
  - The text "these references become dangling and show in Problems" is jargon.
  - "Delete" is the neutral left button, but for an item with 166 references nothing signals
    danger: no warning icon, no "Delete Anyway".
- **Fix:** Group references by type with counts ("Shops — 7 crafts", "NPCs — 152 drops"), and add
  the craft or slot to repeated rows ("Witch — craft 'Gold Ring'"). Use plain black text, and
  offer a "Show References in Find" button instead of links. Add the Win32 warning icon and the
  text "166 places will point to a missing item. You can undo this." Use a consistent separator
  (" — "). Make Cancel the default.

### VC30 — Rename Key dialog shows the raw key and a misleading OK state
- **Screens:** 76
- **Severity:** minor · **Effort:** S
- **Problem:** "Rename the key of Gold (gold)". Extra blank lines are uneven (one gap above
  "166 references will be rewritten." but none between the other messages). See VC6 for the
  pre-validation problem.
- **Fix:** "Rename the internal key used to link Gold. 166 references will be updated." Keep
  the rule line. Show the status line only after an edit. Use even spacing.

## New-record dialogs (77–79)

### VC31 — New Map asks for "highest tile coordinate" and no name
- **Screens:** 77 (and the result on 57, "Unnamed map 107")
- **Severity:** major · **Effort:** S
- **Problem:** "Width and height are the highest tile coordinate on each axis." The fields
  default to 49, and a three-line footnote then explains that "49 gives 50 tiles across"
  followed by "Map size: 50 × 50 tiles". The user has to think in the file format's off-by-one.
  There is no Name field, so every new map becomes "Unnamed map N". "Height:" sits inline after
  the Width field, not on its own row as in other dialogs.
- **Fix:** Add a Name field (focused first). Ask "Width (tiles): 50" and "Height (tiles): 50"
  with "1–253" in a tooltip, and convert to max coordinate internally. Drop the explanation.
  Stack fields in one label column.

### VC32 — New Quest: "Dialect", grammar jargon, no name
- **Screens:** 78
- **Severity:** minor · **Effort:** S
- **Problem:** "Dialect:" with "Original (.oqf)" and the hint "Original is the 0.0.28 grammar;
  EO+ is the .eqf grammar." are format jargon. The dialog has no quest name field, and the combo
  is half the dialog's width.
- **Fix:** Label it "Quest script format:" with "Original (works with every server)" and "EO+
  (EOSERV and etheos extensions)". Put file extensions in the tooltip. Add a Name field. Size the
  combo to the dialog's field column.

### VC33 — New Help Page exposes file-system details
- **Screens:** 79
- **Severity:** minor · **Effort:** S
- **Problem:** "Create a new EHF help page under client/help/:" (ends with a colon, uses a format
  acronym and a path). The default name `new_page` is snake_case. "File-name characters only; the
  .ehf extension is added on export." The tour index lists the page as `help/index.txt` while this
  dialog says `client/help/` and `.ehf`, three different descriptions of the same location.
- **Fix:** "Create a help page shown in the game's Help window." Default to "New Page" and derive
  the file name, shown in grey ("Saved as new_page.txt").

## Unsaved-changes prompts (80–82)

### VC34 — Save prompts lack an icon and a per-document choice
- **Screens:** 80, 81, 82
- **Severity:** minor · **Effort:** S
- **Problem:** All three use the title "Unsaved Changes", no icon, a question, a single bullet
  ("• Unsaved Item"), and Save / Don't Save / Cancel. That is correct and consistent. But Close
  Project and Exit, which can list several documents, offer no way to choose which to save, as
  the VS6 and Office "Save changes to the following items?" list does. The window title already
  shows "A4 Test Project *", while the prompt's question does not name the project.
- **Fix:** Add the standard warning icon. For Close Project and Exit, show a checkable list
  (all ticked) with "Save Selected / Don't Save / Cancel" once there are 2 or more documents.
  Ask "Save changes to A4 Test Project before closing?"

### VC35 — Status bar and Git panel are stale after renaming the record
- **Screens:** 80–82
- **Severity:** minor · **Effort:** S
- **Problem:** The open tab is "Unsaved Item *", but the status bar still says "Opened Ablo
  Staff (final tour)". The Git panel still lists "Ablo Staff (final tour)" as the modified item.
  If this is the same record renamed, both are stale (compare S4). The item editor also shows
  range clutter ("max 252", "0-64,008", "0-252" after every spin box; confirms C16 for item
  stats) and a lowercase unit "tp" after "TP bonus".
- **Fix:** Refresh the Git row names and drop stale status text when a record's name changes.
  Move ranges into tooltips (C16).

## Overall impression

The core flows are all present and consistent: dialogs centre correctly, buttons use verbs, and
destructive confirmations list references. At a glance the app reads as a competent Win32 tool.
What breaks the "professional product" feel is the detail in the second half of each workflow.
The export report reads like a debug dump, library captions collapse into identical labels,
grids change style from one document to the next, inactive tabs look disabled, and several
dialogs explain file formats ("highest tile coordinate", "EHF", "dialect", "dangling") instead
of the task. At 1920x1080 most documents keep their 1024 layout and strand content in a corner
or stretch one list across the screen. At 1024x768 the bottom dock squeezes editors to a few
rows. None of these is deep work. Most are S-effort label, layout and default-size changes.

### The 5 changes that would most improve how professional these screens feel

1. **Rewrite the loss report for humans** (VC28): plain categories, readable names, percentages,
   codes and file names moved to details.
2. **One grid style and one document header across the app** (VC1, VC5): row height, no row
   header, stretched name column, the same column names, and a bold title with a non-repeating
   subtitle.
3. **Fix tab and dock chrome in bevel** (VC2, VC3, VC10): black inactive tab text, no trailing
   separators, a smaller default bottom dock at 1024, and content that fills the height at 1920.
4. **Make the graphics library readable and scalable** (VC11, VC12, VC14): named or numbered
   captions with ellipses, a flexible thumbnail grid with a fixed detail column, and a real toolbar
   for the sheet editor.
5. **Make new-record and confirmation dialogs task-first** (VC6, VC26, VC29, VC31, VC32, VC33):
   name fields in New Map and New Quest, tiles rather than coordinates, no validation before
   typing, server-only options disabled for Client, and a grouped, plain-text reference list with
   a warning icon on Delete.
