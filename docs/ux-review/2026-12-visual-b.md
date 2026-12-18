# Visual review B — screens 29–55 (December 2026)

Scope: `target/review/tour/1024x768-{29..55}-*.png` (each read individually) and the
`1920x1080-*` versions (contact sheets plus crops). Screens: skill master editor and dialog,
Formulas, Schema editor (five tabs) and Update Schemas dialog, Quest editor (Source, State
graph, Translate dialog), map editor layers/palettes, entity stamp forms and Entity List.
Measured against `docs/research/productive-tools.md` §4, `docs/research/content-tools.md`
§4 and the "UX bar" in `.claude/dispatch/brief.md`. Where a finding confirms a code-level
audit item it cites the id (`S…` = `2026-12-audit-shell.md`, `C…` = `2026-12-audit-content.md`).

Severity: blocker / major / minor / polish. Effort: S (hours), M (a day or two), L (more).

---

## Cross-cutting (seen on most screens)

**VB1 — Tour screenshot 54 "Sign layer" shows the Item Spawns form** — `*-54-map-layer-sign.png`
— major (for review coverage) — S
- 1024x768-54 is byte-identical to 1024x768-53 (same md5). The 1920 version differs in bytes but
  still shows the `Item Spawns` layer selected, `Layer: Item Spawns` in the status strip and the
  Item Spawns dock form. The Sign stamp form was never captured, so it has had no visual review.
- Fix: in `tests/tour.rs` (`("sign", "map-layer-sign", "Sign")`) wait for/assert the active
  layer is Signs before saving; have the tour assert that consecutive shots differ.

**VB2 — Status bar text is cut off at the bottom of every screenshot** — all screens, both sizes —
major — S/M
- The status-bar line "Opened Aeven Master", "22 errors, 59 warnings, 4 info", "A4 Test Project"
  shows only the top half of its glyphs; the window's bottom edge runs off the capture (there is
  also a 2–3 px desktop strip on the left). Either the window is sized taller than the screen or
  the status bar is shorter than its font.
- Fix: check the window placement/size in the screenshot harness and the status bar's min
  height in bevel; the status bar must be fully visible at 1024x768.

**VB3 — Range hints after every spin box clutter the forms** — 29, 51, 52, 53 — minor — S
(confirms C16 visually, and extends it to the skill master)
- "0-252", "0-16,194,276", "0-64,008", "max 252" sit in grey after nearly every field. In 53 the
  string "0-16,194,276" appears four times and "periods 0-64,008" four times in one column; in 29
  "0-16,194,276" after Price pushes the Skill Requirements group wider.
- Fix: move ranges into the tooltip and the help strip; keep only units ("gold", "s").
  Show a range inline only when the limit is unusual (e.g. warp X/Y bounded by the target map).

**VB4 — Pickers render as a value plus a detached ▽ button, without a field frame** — 29, 51,
52, 53 — major — M
- Skill master "Class: (none)" at 1024 has its ▽ ~150 px right of the text; at 1920 the gap is
  ~340 px (Class at x≈880, button at x≈1300). Warp "Destination Map", "Key", NPC "NPC", item
  "Item" use the same pattern. Values are blue like hyperlinks, including "(none)", which links
  nowhere. The empty "(none)" still shows an item/class icon (pencil/wand) — reads as a real value.
- Fix: draw reference pickers as one sunken combo-like control (icon + name + ▽ inside the
  frame, width capped like other inputs), grey "(none)" with no icon, link styling only on a
  real target. A bevel-level control (record a bevel gap).

**VB5 — Inconsistent label and caption capitalisation across editors** — 29, 30, 31, 32, 37, 38,
51 — minor — S
- Dialog titles: "Required spells" (sentence) vs "Update Schemas from Preset" (title).
- Tabs: Quest "Source | State graph" vs Schema "File Layouts | Sample Record".
- Field labels: warp "Destination Map:" (title) vs "Level required:" (sentence) in the same
  form, and skill master "Minimum level:". Group captions: "Skill Requirements" vs "Formulas and
  stat groups" vs "Variables (edit sample values):".
- Ellipsis: "Required spells (0)…" uses "…" but "Translate to EO+...", "Pick on map..." use
  three dots.
- Fix: one rule (brief: Title Case for captions, dialog titles and tabs; sentence case for
  field labels) applied through `display.rs`/a lint test over visible strings; use "…".

**VB6 — Add buttons have three styles** — 32, 33, 34, 52, 53 — polish — S
- "Add Field", "Add Group", "Add Value", "Add Flag", "Add Attr" (abbreviation, 1920 Enums tab),
  "+ Add NPC", "+ Add item", "+ Add slot" (literal "+" and lower-case noun). Remove buttons are
  plain "Remove" and the per-item remove is a tiny lower-case "x" button (53).
- Fix: "Add <Noun>" Title Case everywhere, no "+" prefix, "Add Attribute" spelled out; the
  per-row remove uses the same "Remove" button or a proper close glyph with a tooltip.

**VB7 — Bottom/right dock tab strips have a trailing separator and inactive tabs look
disabled** — every screen — polish — S
- "Problems | Output | Find results | Git |" and "Ground | Entity List | Map Properties |" end
  with a stray "|"; the unselected tab captions are grey like disabled text.
- Fix (bevel): no separator after the last tab; inactive tab text in normal colour, only the
  selected tab raised.

---

## 29 — Skill master editor

**VB8 — "Required spells" column and button disagree for the same row** — 29 — minor — S
- Selected row Heal Self shows "–" in the Required spells column while the detail button
  reads "Required spells (0)…". Other rows show "1".
- Fix: show the same thing in both places: "None" (or blank) in the grid and "Required Spells…"
  with the count only when > 0, or list the spell names in the grid cell ("Heal Self").

**VB9 — Record group wastes space; at 1920 its three fields are stranded** — 29 (both) — minor — M
- At 1024 the Record group has ~30 px of dead space under Class; at 1920 Name, Minimum level,
  Maximum level and Class are spread over 1300 px with Class's button stranded (VB4), and
  "Referenced by (1)" is a tall empty box holding one row.
- Fix: cap form width (two label/field columns, ~600 px max) and put Referenced by beside it at
  a fixed width; shrink the Referenced by list to its content up to N rows.

**VB10 — Skills grid selection looks unfocused and the detail group doesn't name its row** —
29 — polish — S
- The selected row is drawn light grey (inactive selection) right after opening, so it is not
  obvious which skill the right-hand form edits. Skill Requirements has no caption naming the
  row ("Heal Self").
- Fix: caption the group "Requirements for Heal Self"; draw the selection with the inactive
  colour only when focus is elsewhere, and focus the grid on open if the Name field isn't the
  user's target.

**VB11 — Help strip under the editor uses a tiny "-" button** — 29 — polish — S
- The white strip "Name  Trainer name shown in the skill master window title." ends with a
  12 px push-button showing "-"; it looks like a stray control.
- Fix: use a standard collapse chevron or a close "×" with a tooltip "Hide help"; or move the
  description into the status bar / a dockable Description pane like VS6's property window.

## 30 — Required spells dialog

**VB12 — Dialog does not match the tour description and wastes half its height** — 30 — major — M
- tour-index says "four spell slots and a searchable spell list"; the dialog shows only four
  full-width push buttons "(none)" and ~100 px of empty space above OK/Cancel. No list, no
  search, no way to clear a slot visible. Instruction "Choose up to 4 entries; each empty slot
  is ignored." is jargon ("entries", "slot").
- Fix: either embed the searchable spell list (checked list, max 4) or make each slot a
  picker combo (VB4) with a Clear action; reword to "Pick up to four spells a character must
  already know." Shrink the dialog to content. Update tour-index if the list was dropped.

**VB13 — Slot pickers look like command buttons; OK isn't the visible default** — 30 — minor — S
- "Slot 1:"… "(none)" are raised, centred push buttons with a wand icon; the focus frame is on
  Slot 1 and OK has no default (thick) border.
- Fix: left-aligned sunken picker fields; OK as the default button.

## 31 — Formulas editor

**VB14 — Expression is plain wrapped text that breaks tokens; result is buried** — 31 — major — M
- The Hit chance expression wraps mid-expression ("max(0," / "target_evade - …"); no syntax
  colouring or bracket matching although the quest editor has both. "Result: 66" sits at the
  bottom-left of the Formula column, 120 px under the description, far from the variables that
  drive it. At 1920 the formula is one long line with an empty 500 px box under it.
- Fix: reuse the quest code editor (monospace, colouring, bracket match) and put a bold
  "Result: 66" directly under the variables grid (or in a "Preview" group) so input → output
  read together.

**VB15 — Formula list shows raw indexes and jargon** — 31 — minor — S
- "Class group 0 · Damage", "Class group 1 · Accuracy" … (zero-based numbers), "Cast timestamp",
  "Element table index", "Equipped minimum damage".
- Fix: name class groups after the classes they cover ("Warrior class · Damage") or one-based
  "Class group 1"; tree the list by category (Stats, Combat, Regeneration, Class groups) instead
  of 40 flat rows; plain words for the jargon entries with detail in the help text.

**VB16 — Caption styles and the Reset button are inconsistent** — 31 — minor — S
- "Formula" is a group-box caption, "Formulas and stat groups" and "Variables (edit sample
  values):" are plain labels (one with a colon). Variables grid has an empty third column.
  "Reset to default" sits under the Variables grid, so it reads as resetting the sample values
  (confirms S15).
- Fix: three matching group boxes ("Formulas", "Expression", "Sample Values"); size the grid to
  two columns; move "Reset Formula to Default" next to the expression.

## 32–36 — Schema editor

**VB17 — Fields tab overflows at 1024: right edges clipped, details hidden below the fold** — 32 —
major — M
- Description box and the property form's text boxes run under the outer scrollbar with no
  right border; the grid's own vertical scrollbar is half covered; a ninth column header is cut
  at x≈990; "Applies:" is half visible; the "Cases of spec2 (2)" section that 1920 shows beside the
  grid is not reachable without scrolling the whole tab. The grid shows only five 24 px rows.
- Fix: at narrow widths stack grid over details inside a splitter, size inputs to the panel
  (no outer horizontal scroll), cap the grid's rows at a sensible minimum (~10) and let the
  details scroll on their own.

**VB18 — Groups tab: unlabelled input, starved Help column, empty columns, no reorder** — 33 —
major — S/M
- The text box left of "Add Group" has no label or prompt. Help text is cut ("Bonus stat points
  added to the char…") while Applies, Detail label, Detail help are empty and as wide. tour-index
  promises "editor group ordering", but there are no Up/Down buttons and rows are alphabetical.
- Fix: label "New group:" (or a prompt "Group name"); stretch Help, size the empty columns to
  their headers; add Move Up/Move Down (as File Layouts has) if order is editable.

**VB19 — Enums tab: grids too short, flags invisible, Add Attr hidden at 1024** — 34 — major — M
- "Values of Element (7)" grid shows 3½ rows at 1024 ("Light" half cut) and 6½ at 1920
  ("Wind" cut) — fixed height, not content-sized. "Flag: [ ] Add Flag Remove" has no list of
  existing flags, so the user can't see what Remove removes. "Attributes of Dark (0)" is an empty
  grid with no empty text; its "Name/Value/Add Attr/Remove" row only exists below the fold at 1024.
  Three "Remove" buttons in one column. "Enum:" and "Id:" are developer jargon.
- Fix: size the values grid to its rows (min 8); show flags as a checked list; give empty grids a
  line ("No attributes. Add one below."); rename "Enum" → "Choice list", "Id" → "ID"/"Number";
  name buttons "Remove Value", "Remove Flag", "Remove Attribute".

**VB20 — File Layouts tab shows code syntax and starves the header grid** — 35 — major — M
- Layout combo shows the raw key "vanilla"; info text "magic "EIF" · 42 item(s), 4 header item(s)"
  (the "(s)" plural, "item" ambiguous with game items). Encoding cells show
  "length `name_length`…", "string(length `name_le…" with backticks and truncation; Length/Count
  "length name_length". Item and Field columns repeat the same value for most rows. Below,
  "Magic: EIF [Add] [Remove]" — Add/Remove actually act on the header grid, which has no caption
  and shows 1½ rows at both 1024 and 1920.
- Fix: display name "Vanilla (EO 0.0.28)"; proper plurals; render encodings as "Text, length
  from name_length" or put the expression in a tooltip; hide Field when equal to Item; caption
  "File Header" over a grid with ≥4 rows, Magic as its own labelled field without Add/Remove.

**VB21 — Sample Record: Rust range syntax, raw keys, odd hex width** — 36 — minor — S/M
- Field grid uses "45..46" (exclusive Rust range for one byte) and raw keys "intl", "wis",
  "water_resistan…"; Bytes column "38 FE FE" cut under the scrollbar; last row half hidden
  under the horizontal scrollbar. Hex rows are 9 bytes at 1024 (offsets 0000, 0009, 0012…) —
  neither 8 nor 16 — with no ASCII column; the highlighted byte (row 0036) has no visible
  matching row in the field grid. Record list carries a useless horizontal scrollbar.
- Fix: show "Offset 45, 1 byte" or "45–46" inclusive; Label column from the schema with the key
  in a tooltip; round hex width to 8/16 and add an ASCII column; scroll the field grid to the
  selected byte's field.

**VB22 — Schema grids use three different styles** — 32–36 — polish — S
- Fields grid: no row selectors, 24 px rows; Groups/Enums/Layouts: Access-style row selector
  column with "▶"; Sample Record: row selectors; record-editor grids (29): none. Fields grid at
  1920 leaves a half-row clipped under the header when scrolled to the selection.
- Fix: one grid style app-wide (no row selector column, standard row height); scroll to whole
  rows.

**VB23 — Raw identifiers in Schema Fields grid** — 32 (1920) — polish — S
- Type "enum:ItemType", Roles "graphic:gfx023", "item_type, equip_slot", "stats.str",
  "doll_graphic", Applies "type = Teleport, Armor". Fine for a schema author, but Label and
  Group are already plain — mixing the two in one grid is noisy.
- Fix: show "Choice: Item Type", "Graphic (items)" etc. with the raw value in the tooltip and in
  the details form.

## 37 — Update Schemas from Preset dialog

**VB24 — Preset name, counts and the "data loss" warning confuse** — 37 — major — S
- Combo shows "0.0.28" while the summary says "(preset 0.3.x)". "1 of 2 change(s) selected across
  1 table(s)" — "(s)" plurals and "table" jargon. The unchecked item "Update labels and help for
  Type – alters or removes existing data" claims a label/help text change removes data, which
  will scare users off a harmless change; "Type" doesn't say which file/field. "Skill type: new
  choice Discover (3)" shows the raw value 3.
- Fix: one preset name everywhere ("EO 0.0.28 (vanilla)"); "1 of 2 changes selected in Spells";
  split warnings: "Changes labels shown in the editor" vs "Removes a choice used by 4 spells";
  drop "(3)" or move it to a tooltip.

**VB25 — Dialog is mostly empty and "Apply All" sits beside "Apply Selected"** — 37 — minor — S
- 900×550 dialog for two checkboxes; "Spells", "Field Labels", "Choices" are all bold, so the
  file-vs-category hierarchy is only indentation. "Apply All" next to the default "Apply
  Selected" applies the unchecked destructive changes in one click.
- Fix: size to content (min ~560×360); file names bold, category normal-weight with a rule;
  remove "Apply All" (Check All already exists) or make it ask first.

## 38–40 — Quest editor

**VB26 — State graph is clipped at 1024 with no scrollbars; edge labels are ambiguous** — 39 —
major — M
- At 1024 the graph ends at the dock edge; GetReward and GetReward2 (visible at 1920 bottom-left)
  are cut off, with only two "Talk to Ayla (rep)" lines running off-canvas and no scrollbar.
  Labels from Begin ("Choose answer 1", "Kill 20 × Rat") merge at one junction so you cannot
  tell which goes to Talk1 vs Reset; "Have Potion of Terror/Love" labels are stacked against each
  other; arrowheads are 3 px. At 1920 the graph is one 1600 px row leaving the top half empty.
- Fix: scrollbars plus Zoom to Fit/zoom controls; route edges with separate ports per edge and
  place labels on the edge's own segment; larger arrowheads; layered layout that wraps to the
  viewport aspect. Mark the tab "(read-only)" or show a one-line note.

**VB27 — Header repeats the title and mixes file jargon** — 38–40 — minor — S
- "Ayla's Quest (rep)" appears as tab, bold header and Title field. Subtitle "Original quest format
  (.oqf)"; translate dialog: "Translate quest Ayla's Quest (rep) from Original (.oqf) to EO+
  (.eqf)." — unquoted name runs into the sentence.
- Fix: drop the bold header (tab + Title field suffice) or the Title field; "Format: Original
  (EOSERV 0.x quests)"; quote the name: "Translate “Ayla's Quest (rep)” to EO+".

**VB28 — Reference chips break code alignment; no caret position shown** — 38 — minor — M
- Chips "▌Ayla (rep)" are boxed proportional widgets inside a monospace line, so the following
  ", "Hellow stranger"" no longer lines up with column-aligned code; chips sit slightly above the
  baseline. The status bar has no Ln/Col (VS6 standard); tour-index mentions completion and
  diagnostics, but none appear in the shot.
- Fix: chip width = text width in the code font with a thin underline/background instead of a
  box; add "Ln 16, Col 12" to the status bar for text editors; re-shoot with a diagnostic.

**VB29 — Translate dialog states "no loss" three times** — 40 — polish — S
- "No information is lost.", "Losses (0)" and a list box "No losses." all say the same thing.
- Fix: when there are no losses, hide the list and keep one sentence; show the list only when
  non-empty.

## 41–50 — Map editor, graphic layers and palettes

**VB30 — At 1024 the map canvas gets a sixth of the screen** — 41–55 — major — M
- Canvas is ~425×400 px: Project dock (180 px), in-document Layers list (120 px), palette dock
  (270 px) and the Output dock (230 px tall) all stay open. Output only shows load messages.
- Fix: per-document layouts — a map tab hides/minimises Output by default (auto-hide like VS
  tool windows) and remembers it; let the Project dock collapse to an auto-hide tab.

**VB31 — Map canvas has no scrollbars and a dead status panel** — 41–55 — minor — S
- No horizontal/vertical scrollbars show where the view sits on the map; the minimap is also
  missing (confirms C3). The status strip has an empty third panel between "Layer: Ground" and
  "Zoom 100%". "Centre (43, 43)" shows the view centre, not the hovered tile.
- Fix: add scrollbars; show "Tile (x, y)" under the cursor in that empty panel (audit W1 says
  this exists on hover — make sure it shows something before hover, e.g. last tile).

**VB32 — Palettes give no identity for tiles** — 41–49 — minor — M (confirms C12)
- Ground, Walls, Roof palettes contain many near-identical cells (Down Wall rows 5–9 are mostly
  the same red sliver) with no number, name or selected-tile readout; the dock title just
  repeats the layer name.
- Fix: dock subtitle/status "Tile 37 of 212"; hover tooltip with number and size; optional
  filter by number.

**VB33 — Palette background stops at the content** — 43, 46, 48, 49, 50 — polish — S
- On short palettes (Overlay, Roof, Shadow, Overlay 2, Specs) the white well ends right under the
  last row, leaving a grey band to the dock bottom; Ground/Top fill the dock. Ground's first cell
  is an outline "no tile" while Objects/Overlay start with a real tile (no eraser cell).
- Fix: fill the dock with the well; consistent first "Empty" cell on every layer (or none).

**VB34 — Specs palette is unlabelled icons; Specs is active while hidden** — 50 — major — S/M
- 37 diamond icons with no names; nine cells are the same grey "□" placeholder, indistinguishable.
  tour-index calls it a "tile-spec list". The Specs layer has the crossed-eye (hidden) icon yet is
  the active layer, so painting leaves no visible mark.
- Fix: show specs as a list with icon + name ("Wall", "Chair Down", "Jukebox"…), or icon grid
  with names under; auto-show a hidden layer when it becomes active (or warn in the status strip
  "Specs layer is hidden").

**VB35 — Layer list has no grouping and a weak hidden cue** — 41–55 — polish — S
- Graphic layers, Specs and entity layers (NPC Spawns, Item Spawns, Warps, Signs) are one flat
  list; the hidden icon is a small grey eye with a red slash that looks like a selected/inactive
  eye at 100 %.
- Fix: separators or headings ("Graphics", "Tile Specs", "Entities"); an empty box for hidden
  instead of the slashed eye, or a checkbox per layer.

## 51–54 — Entity stamp forms

**VB36 — Stamp forms don't say what they are** — 51, 52, 53 — major — S
- tour-index: "a real Warp at (3, 0) copied into the stamp form"; the dock shows only "Warps" and
  the fields. Nothing tells the user these values are what the next click will place, nor where
  they came from, nor whether editing them changes an existing warp.
- Fix: caption "New warp — click a tile to place" with "Copied from (3, 0)" under it; when a
  placed entity is selected, caption "Warp at (3, 0)" instead.

**VB37 — Warp form alignment** — 51 — polish — S
- Level required spin box is ~6 px narrower than Destination X/Y; "Pick on map..." is a wide
  button under the map picker rather than beside it; large empty area (y 270–655) between form and
  help.
- Fix: same width for all spins; "Pick on Map…" as a small button beside the picker; move the help
  directly under the form.

**VB38 — NPC spawn form refers to a field that isn't there** — 52 — minor — S
- Help: "Behaviour controls movement; static NPCs use Direction." — no Direction field visible
  (Behaviour = Normal). Respawn shows "60 s 0-64,008".
- Fix: show Direction disabled with "(only for Stationary)" or rephrase the help; unit as
  "seconds".

**VB39 — Item spawn "Slot 1" hierarchy is unreadable** — 53 — major — M
- One "Slot 1" heading followed by four "Item/Amount/Refill time" blocks without separators;
  "+ Add item" at the slot header, "+ Add slot" at the bottom, "max 5 slots" in grey at the top.
  It is unclear that these four Gold rows are alternatives within one slot. "Refill time: 960
  periods" — "periods" is unexplained jargon. The slot explanation is repeated in the help pane.
- Fix: a small grid per slot (Item | Amount | Refill) with a group box "Slot 1 (one of these is
  picked)"; unit as seconds or "ticks (×… s)" with the conversion in the tooltip.

**VB40 — Two tabs both named "Aeven"** — 53, 54, 55 — major — S
- `aeven` and `aeven_11` both display as "Aeven"; the tab strip shows "Aeven ×" twice (one greyed).
- Fix: disambiguate duplicate display names in tabs ("Aeven (11)") and tooltip the file/key, as
  VS does for same-named files.

## 55 — Entity List

**VB41 — Entity List row formats are inconsistent and cryptic** — 55 — minor — S/M
- NPC rows put coordinates last in grey ("Crow ×2 (6,3)"); warp rows put them first ("(3,0) Warp
  to Event Area (GM)"). Coordinates have no space "(80,1)" while the status strip uses "(80, 1)".
  "Rat ×4 +1 more", "Dan (daily) ×1 +5 more" do not say more of what. No section headings, so NPCs,
  warps, items and signs are one long list; "Unnamed map 103" is the only label for many warps.
- Fix: group under expandable "NPC Spawns (24)", "Warps (40)" … ; same layout per row:
  "Name ×N — (x, y)"; "+1 more NPC"; show warp target name with map number in tooltip.

---

## Overall impression

The screens are recognisably a VS6-era tool and the map editor is the strongest part: real game
graphics, a clear layer list, docked palettes and forms with help text. What breaks the
professional feel is the finishing rather than the structure. Layouts are tuned for one size:
at 1024 the Schema editor clips controls and hides whole sections, and the state graph is cut off
with no scrollbar. At 1920 the record forms spread their fields and leave picker buttons stranded.
Fixed-height grids show 1½ to 3½ rows. Developer language leaks into text users read ("0-16,194,276",
"(s)", "Enum", "45..46", backtick code, "periods", "Class group 0"). Similar controls use
different styles (three Add-button styles, two caption styles, two grid styles, sentence vs
title case). Each issue is small, but together they make the screens feel unfinished rather than
well tested.

## The 5 changes that would most improve these screens

1. **One reference-picker control** (sunken field with icon, name and ▽ inside; grey "(none)") used
   for Class, Spell slots, Map, Key, NPC and Item (VB4, VB12, VB13).
2. **Responsive layout pass for the Schema editor and the quest graph**: no clipping at
   1024, content-sized grids with sensible minimums, scrollbars and Zoom to Fit on the graph
   (VB17, VB19, VB20, VB26).
3. **A visible-text sweep**: ranges to tooltips, plurals, Title Case captions, "…", no
   raw keys, code syntax or Rust ranges (VB3, VB5, VB6, VB15, VB20, VB21, VB24).
4. **Map editor screen economy**: Output auto-hidden for map documents, scrollbars and a
   tile readout on the canvas, a labelled Specs list, and auto-showing a hidden active layer (VB30, VB31, VB34).
5. **Clear entity forms**: "New warp — click a tile to place / copied from (3, 0)" captions,
   a readable item-slot grid, and unique tab names (VB36, VB39, VB40). Also fix the tour so
   the Sign form and the status bar are captured (VB1, VB2).
