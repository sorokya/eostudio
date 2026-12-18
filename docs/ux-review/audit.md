# UX audit — fresh-eyes tour and defect list

Review date: 2026-12-17. Scope: whole app shell, record editors, maps/quests,
graphics/client-data editors, panels and dialogs, as a first-time user who knows
classic Windows tools. No product code was changed in this task.

## Tour and evidence

The `#[ignore]` test `ux_audit_tour` in
`crates/eostudio/src/tests/tour.rs` walks the real imported test project at
1024x768 and 1920x1080 in one realistic session:

start page → Open Project → expanded project tree → item, NPC, spell, class,
shop, inn and skill-master editors → formulas → schema editor → graphics
library → client strings → help page → quest source and state graph → a big map
and a small map with each right-hand tab → select an entity in the Entity List →
Find → Problems → Git → Build dialog → Options → About → Close All.

It writes 35 screenshots per size as
`/tmp/claude-1000/s/063824200243/scratchpad/ux-audit-<size>-<nn>-<step>.png`
(70 files) and a keyboard/focus trace per size as
`ux-audit-focus-<size>.log` in the same directory. The trace records the focused
widget, its accessible name/value and its desktop rectangle after each Tab,
plus focused-control screenshots for the item editor, Build dialog and Options
dialog.

Run it with:

```sh
export EOSTUDIO_TESTDATA=/home/sorokya/Projects/EO/eostudio/target/testdata
export XDG_CONFIG_HOME=/tmp/claude-1000/s/063824200243/scratchpad/xdg
cargo test -p eostudio --bin eostudio ux_audit_tour -- --ignored --nocapture
```

Every screenshot was inspected at full size, with `magick` crops/zooms for
small text, clipping, table columns, graph labels and focus cues.

## Keyboard and focus audit

| Screen | Tab order follows visual order? | Focus visible? | Notes |
|---|---|---|---|
| Start page (Welcome) | No | Partly | Focus starts on an unmapped main-form widget, then visits the empty Project tree filter, tree, Problems severity buttons, Collapse and list (tabs 1–7) before New Project… / Open Project… / Import… (tabs 8–10). |
| Open Project dialog | Yes | Yes | Edit → Browse… → recent list → OK → Cancel → Edit. Selection/dotted focus cue visible. |
| Item editor | No | No on reference fields | PageControl (General) → Subtype/Special/Inventory → requirement spin → **RefField Canvas** (no focus cue) → Special/Entity/Weight; then the shell tree, Problems, Used-by link and only then header Graphic/Type/Name. |
| NPC editor | No | No on reference fields | Type → Shop RefField Canvas (no cue) → Shop drop → Boss → Child → shell tree/Problems → Used-by map link → Name → Graphic → Direction/Action controls. |
| Spell editor | No | Yes on edit/combo | Nature → Type → Icon/Effect → cost fields → targeting → healing; then shell tree/Problems before preview/header controls. |
| Class editor | No | Yes | Name → help collapse `-` (bottom right) → PageControl → Parent class RefField → Stat group → stats; then shell and Used-by links. |
| Shop editor | No | Grids/cells visible; RefField no cue | Name → Min/Max level → Class RefField → collapse `-` → Trades grid (tabs 7–24 walked cells) → shell. Craft/other tabs not reached before limit. |
| Inn editor | No | RefField no cue | Name → collapse `-` → Spawn map RefField → map drop → Pick on map → Show on map → Spawn X/Y → Sleep controls → questions grid. |
| Skill master editor | No | RefField no cue | Name → Min/Max → Class RefField → collapse `-` → Skills grid cells (tabs 6–23) before Add. |
| Formulas | No | Yes on buttons/memo | Starts in expression Memo, tab goes to Open Combat Simulator (bottom), variable grid cells, Reset, then unmapped/shell, ListBox and back to Memo. |
| Schema editor | No — grid traps Tab | Grid selection visible | 28 Tabs in Fields grid never left the grid (20+ rows × 12 columns); Add Field/Remove/Description and the detail editor were not reached. |
| Client strings | No — grid traps Tab | Grid selection visible | Tab walks Line/Text cells (`2`, empty, `3`, `Programming`, …); Add/Insert/Remove/Up/Down are unreachable by normal Tab from the grid. |
| Graphics library | No | Buttons/combo visible; list not captured | Starts in grid ListView (selected cell only subtly marked), then Down/Left/Up/Right → Action combo → Animate → Used-by link → shell → search box/Add…/…/ListView. |
| Help page | No | Memo caret only | Memo → unmapped widget → shell tree/Problems/list → Memo again; toolbar/source focus does not reach the header controls first. |
| Quest source | No | Memo caret only | Memo → unmapped widget → shell tree/Problems/list → Edit Title → Translate to EO+… → Notes → PageControl → Memo. |
| Map editor | No | Viewport not visibly focused | Starts with no focus; Tab reaches an unmapped widget (viewport), then shell tree/Problems, then Map Properties fields. Map toolbar/palette controls are not in the first pass. |
| Build dialog | Yes | Yes | List → Manage Targets… → Build All → Build → Cancel → List. Dotted focus rectangle visible. |
| Options dialog | Yes | Yes | Edit/Browse pairs in row order → recent list → Clear recent → Reset layout → OK → Cancel → first Edit. Dotted focus rectangle visible. |
| About dialog | Yes (single control) | Yes | OK has dotted focus rectangle; repeated Tab keeps OK. |

Summary: dialogs behave well and show a clear dotted focus cue. Record/map
editors leak Tab into background shell panels, generally follow creation order
rather than visual order, hide focus on reference-field canvases, and grids
consume Tab for rows of cells. Many record-form controls expose an empty
accessible name.

## Defects

Sorted by severity: **bug** first, then **rough**, then **polish**. All are open
and unfixed (this task only reports defects and adds the tour test).

| ID | Screen | What is wrong | Why it matters to a user | Severity | Suggested fix |
|---|---|---|---|---|---|
| U1 | Start page | Tab order starts on an unmapped main-form widget and walks the background Project filter/tree and empty Problems controls before New Project… / Open Project… / Import…. The Project tree filter is also visible as a blank box with no project. | A keyboard user pressing Tab on a blank start page lands in empty shell panels and needs seven Tabs to reach the only useful actions. | bug | Scope the focus chain to the active Welcome document while no project is open; hide/disable the Project filter and tree tab stops (and ideally the empty Problems controls) until a project exists. |
| U2 | Record and map editors | Tab order does not follow visual top-to-bottom/left-to-right order and leaks out of the active document into the Project tree, Problems buttons/list and other shell panels. Examples: item editor General fields → header Graphic/Type/Name; class/inn Name → help collapse `-` → body fields; map viewport → shell → Map Properties. | Keyboard users lose their place, have to count Tabs through unrelated docks, and can accidentally trigger shell shortcuts while editing a document. | bug | Scope Tab to the active document panel and assign explicit tab order (or creation order) per visual group/row; make shell docks reachable only when clicked/focused (or via pane shortcuts), and put the help collapse button at the end of the form order. |
| U3 | Record editors, all RefFields | Reference fields tab to a transparent focusable `Canvas` behind the link/label; the canvas paints no focus rectangle or highlight (visible in item log tab 05 `Canvas @(741,470) 220x21`, plus NPC Shop, Inn Spawn map, etc.). | Keyboard focus disappears on many common fields; typing/Alt+Down acts on a field the user cannot see is focused. | bug | Draw a focus rectangle/selection state around the RefField input area (or make the link focusable and paint its focus state); keep the canvas only as an input shim. |
| U4 | Schema editor, Client strings, grids in shop/skill/formulas | Tab is swallowed by grid cell navigation for dozens of cells; in 28 Tabs the schema Fields grid never left the grid and Client strings only reached line 11. Toolbar controls become effectively unreachable from the keyboard. | Keyboard users cannot reach Add Field, Remove, Add/Insert/Remove/Up/Down or other form controls without dozens of Tabs. | bug | Let Escape or Ctrl+Tab leave a grid (or make Tab exit the grid after one cell and use arrows for cells); verify tab order from grid to toolbar and detail pane. |
| U5 | Map editor, Entity List, NPC associations, Find | Internal map keys are shown in user-facing text: tab/header `Unnamed map (map_0107)`, Entity List rows `Warp to Unnamed map (map_0107) (55,23)`, NPC Referenced by `Unnamed map (map_0193) (6,2) ×1` (also truncated at 1024), and search results. | Raw keys are noise and contradict the “no raw ids/keys” promise; the repeated `(map_0107)` is especially hard to scan. | bug | Return a plain display name for unnamed maps (e.g. `Unnamed map`), and keep the key in a tooltip/Advanced field only; if disambiguation is needed, use size or coordinates, not the file key. |
| U6 | Quest editor | The document header/tab shows `Ayla's Quest (rep) (quest_0002)`, appending the raw key to the quest name. | Every quest tab/header exposes a snake_case key; users see duplicate names/keys instead of a clean title. | bug | Show only the quest display name in the header/tab (keep `(quest_0002)` in the tooltip/Advanced), consistent with record editors. |
| U7 | Record editors | Every record header shows `Key: ablo_staff` / `Key: ben` / `Key: admin_heal` / `Key: aeven_store` / `Key: citizen_of_aeven` / `Key: aeven_master` in muted text under the title. | Keys are internal identifiers; DESIGN §4.2 says the UI shows names/graphics, never keys except in Advanced and diffs. The header also competes with the real name field. | bug | Remove the key row from the normal header (show record type/table or nothing); put the key in a tooltip or a collapsible Advanced section. |
| U8 | Quest state graph | At 1024x768, node titles/descriptions and edge labels are heavily truncated and tiny: `GetRewa…`, `Give a…`, `Talk to…`, `Kill 20…`, `Have Potion of…`, `Lose Potion of…`; descriptions under state names are clipped. | State names and transition meanings are the point of the graph; at the supported minimum size many are unreadable without hover, and labels look cramped/overlapping. | bug | Reflow the graph to keep boxes wide enough for titles and a second description line at 1024, allow zoom/pan controls with a sensible minimum, and only ellipsize with a full tooltip; increase label spacing/height. |
| U9 | Problems panel | Code column shows raw kebab-case codes (`warp-target-off-map`, `chest-off-map`, `dangling-ref`), and messages include raw ids/table names (`Dangling reference id 8 in Quests`, `id 42 in Quests`). | New users cannot tell what a “dangling reference id 8” is or what `warp-target-off-map` means; it reads like debug output. | rough | Map codes to plain category names (or hide the raw code behind a tooltip), resolve referenced ids to names, and word messages as actions (“Quest … refers to missing NPC 8”). |
| U10 | Project tree, Entity List, Graphics library | Filter/search box is an unlabeled blank white field; the hint only appears as a tooltip. Entity List has a blank white strip above rows; Project tree shows the same blank box even with no project; Graphics library has a blank box beside the title. Client Strings and Find show a `Filter:`/`Find:` label, so the treatment is inconsistent. | Users cannot discover what the box filters or whether it is active; the Entity List box looks like an empty/unimplemented control. | rough | Add a visible `Filter:` label or watermark placeholder (e.g. `Filter entities…`) and a consistent magnifier/clear affordance; hide the Project filter while no project is open. |
| U11 | Schema editor, Fields grid | Columns and headers are clipped at both sizes: `enum item…`, `item_type, equip…`, `Maximum dama…`, `Too…`, `Reserv…`; a horizontal scrollbar appears even at 1920x1080 while the detail pane has plenty of width. | Schema authors cannot read field types, roles or flags at a glance, and must scroll sideways to inspect basic metadata. | rough | Let the fields grid fill available width with sensible min/max column widths (or move secondary columns to the detail pane), make headers short and complete, and avoid horizontal scrolling at 1920. |
| U12 | Schema editor, Min/Max column | Bounds are rendered with raw schema syntax and no separators: `0..64008`, `0..252`, `0..16194276`. Record editors use `0–64,008` / `0–16,194,276`. | Inconsistent formatting makes large bounds harder to read and leaks the schema file syntax. | rough | Use the shared range formatter (`0–64,008`, `0–16,194,276`) in the fields grid and error text; accept both formats when editing. |
| U13 | Shop editor, Trades grid | The Item column is too narrow: `Peasant Clot…` is truncated even at 1920x1080, while there is large empty space to the right of the columns/table. | Item names are the primary data in the trade list; truncation hides the distinction between items (e.g. “Peasant Clothes” vs other clothes). | rough | Give the Item column remaining width (or auto-size to longest visible name), distribute spare width across columns, and show full text in a tooltip when ellipsized. |
| U14 | Map editor, Layers list | `Legacy Door Keys` appears as a normal paint layer in the layer list alongside Ground, Objects, …, Signs, with legacy/internal wording. | It looks like an unfinished or leaked internal layer; users do not know what painting door keys means or why it is here. | rough | Hide legacy door keys from the layer list (edit them in Map Properties) or rename to a plain `Door Keys` entry with a short explanation/tooltip. |
| U15 | Map Properties | A grey helper line under Size reads `No clipped entities` with no context. | “Clipped entities” is internal/validation jargon; users do not know whether this is a status, an action or an error. | rough | Use plain language (`All entities are inside the map bounds`) and only show a warning line when entities are actually outside; add a tooltip explaining what happens on resize. |
| U16 | Formulas editor | The description under the expression starts with internal references: `Combat_CalcHitRate (combat.md §2.11): …`, and the underlying docs include `combat.md §9.6`, `original-server quirk`, etc. | Exposes developer notes and documentation section numbers instead of a short user explanation; makes a maths tool feel like a code dump. | rough | Rewrite formula descriptions as plain sentences (name, range, inputs) and keep source references out of the normal UI (or behind a “Details” link). |
| U17 | Find results | Result captions read `Wraith Key — Key` and `Wraith Key — Name`, while Match shows `wraith_key` / `ancient_wraith`; quest matches use raw `quest_0002 — line N` captions. | Reading “Wraith Key — Key” is confusing (same word twice) and raw snake_case in the main results list looks unfinished; users cannot tell what field matched. | rough | Use plain field labels (“Record key” or “Name”) and avoid repeating the record name when the field is the key; show friendly names for quests/unnamed maps in captions. |
| U18 | Map editor, Entity List | Big map lists dozens of identical `Warp to Unnamed map (map_0107) (x,y)` rows; only the source coordinate differs. | The list is repetitive and hard to scan; users cannot see where a warp leads (event area/sign) or distinguish warps without reading coordinates. | rough | Put source tile first (`(55,23) Warp to …`), include destination map/event context or group warps, and resolve destination names without raw keys. |
| U19 | Record forms | Accessible names are empty for combos, spins, edits, grids and preview canvases in the focus trace (`ComboBox ""`, `SpinEdit ""`, `Grid ""`). | Screen-reader and keyboard users hear only control types/values, not which field they are editing, and automation/accessibility tests cannot identify fields. | rough | Associate visual labels with controls as accessible names (or set `accessible`/hints from the schema field label) and add names to list/grid controls. |
| U20 | Build dialog | Target summary reads `… Writes SQL migration scripts for eoserv.` (lowercase raw format id) and wraps with a lone `eoserv.` line. | Mixed raw key and awkward wrapping looks unpolished in a primary workflow dialog. | rough | Use the display label `EOSERV / etheos` and keep the summary sentence/line wrapping balanced. |
| U21 | Graphics library | The selected grid cell (#5) is marked only by a subtle caption color change; the cell background/border looks the same as unselected cells. | Users can lose track of which sheet/entry is being previewed and edited (Remove/Replace act on it). | rough | Paint a clear selection fill/border in the grid cell, consistent with ListView/Grid selection in other editors. |
| U22 | Open Project dialog | Empty recent list is a large blank white box with `(No recent projects)` as a selectable-looking row; dialog is mostly empty space. | On first run the main way to open a project looks unfinished and the placeholder row looks like a dead entry. | rough | Use a proper empty-state message/icon inside the list (non-selectable) or collapse the list when empty; keep the path edit and Open action prominent. |
| U23 | Help page and Client strings headers | Header titles repeat raw paths/filenames: `index (help/index.txt)` plus detail `help/index.txt · …`; `Credits (dat001)` plus detail `dat001 · Plain text …`. | Duplicated raw file paths waste space and look technical; the title already identifies the document. | rough | Show the page/table name as the title and one plain detail line (encoding/line count/purpose); keep the relative path in the tooltip or save/diff views. |
| U24 | Options dialog | Recent projects list shows only a raw full path (e.g. `/tmp/.../project`), unlike the Start page which shows manifest name + shortened path. | Long paths are hard to scan and inconsistent with the recent list the user just saw on the Welcome page. | rough | Reuse the Start page’s recent-project row formatting (name + shortened path, missing indicator/tooltip) in Options and Open Project. |
| U25 | Record editors at 1920x1080 | Large empty areas: Class General group box stays tall with only two combo rows and blank space below; item/NPC/spell editors leave a large blank area below groups and above the help strip. | The layout looks unfinished at the larger supported size and wastes attention on dead regions. | rough | Size group boxes to content (or align groups to fill height usefully), keep the help strip adjacent to the form, and use extra width for columns only where content exists. |
| U26 | Problems panel in map layouts | At 1024x768 with the map docks open, Location and Message columns truncate heavily (`Castle maze (8 plac…`, `Item spawn (4,53) is outside map boun…`). | Validation results become unreadable while editing a map, exactly when map data errors matter most. | rough | Ensure row tooltips show the full message, allow column resizing/auto-fit and/or wrap message text in the narrow dock; consider a detail line for the selected problem. |
| U27 | Quest source editor | Symbolic references are drawn as chips that still expose the raw `@npc` prefix (e.g. `@npc:Ayla (rep)`) instead of just an icon + name as DESIGN §4.4 promises. | The source reads with mixed raw syntax and chips; users do not know whether `@npc` is editable text or a reference badge. | rough | Draw a compact NPC/item icon + display name in the chip (keep the raw `@npc:key` in tooltip/advanced editing) and style the chip as one unit. |
| U28 | Start page at 1920x1080 | Welcome content and action buttons remain a fixed 620 px block pinned to the top-left; most of the window is blank beige, with the “Open a project…” hint isolated far below. | At a large window the first screen looks sparse/unbalanced rather than a designed start page. | polish | Centre the welcome block vertically/with a max readable width, or add useful recent-project/help content so the space is intentional. |
| U29 | Map Properties | Combo values mix casing/technical labels (`normal`, `none`, `If diff, once`, `Track 3`), and `Relog X` / `Relog Y` have no explanation of what “relog” means or its units. | Inconsistent casing and unexplained server terms slow down new users editing map headers. | polish | Present schema labels in sentence case consistently, and add help text/tooltip for relog fields (what relog coordinates do). |
| U30 | Item editor | `Inventory size: Size2x3` is an unspaced code-like enum label; help text uses `1x1`, `2x3` while toolbars use `×`. | The value reads like an internal token rather than a user-facing size. | polish | Use friendly enum labels (`Size 2×3`) and consistent multiplication sign in help text. |
| U31 | Record previews | Label punctuation/capitalisation is inconsistent: `Inv.` vs `Ground` / `Equipment`, while sibling labels use `Direction:` and `Action:`. | Small inconsistency noticed immediately in the header of the three main record editors. | polish | Use one style for all preview labels (e.g. `Inventory`, `Ground`, `Equipment`, `Direction:`, `Action:` without trailing dots). |
| U32 | About dialog | Sections are separated by large uneven gaps, and `Licence: MIT (see the LICENSE file)` references a file the user cannot open from the dialog. | The dialog feels slightly unfinished and gives no way to view the licence it mentions. | polish | Tighten vertical spacing and either omit the file reference or make it a link/open button. |
| U33 | Schema editor header | Header/tab reads `Schema: items` (raw lowercase table id) instead of a display table name. | Mixed raw table name in a user-facing title, inconsistent with Title Case and named tables elsewhere. | polish | Use the schema display/table label (`Schema: Items` or `Item schema`) and keep the raw file/table id in a tooltip. |
| U34 | Map Properties | For an unnamed map the `Name` edit is empty while the title says `Unnamed map (map_… )`; there is no placeholder explaining that leaves it unnamed. | Users wonder why the title says unnamed and whether editing Name will fix it; combined with U5 it looks raw. | polish | Show a placeholder/secondary hint (`Leave empty to show “Unnamed map”`) and use the plain displayed title once U5 is fixed. |
| U35 | Skill master grid | Computed columns are labelled `Requires` and `Req.`; `Req.` is ambiguous (required spells count vs level/price) and the grid leaves unused width. | Users have to guess what the last number means, and table space is not used to make columns clearer. | polish | Rename columns to `Stat requirements` and `Required spells` (or similar) and distribute width; show `—` for empty. |

## Screenshot coverage

The 35 steps per size are:
01 start-page, 02 open-project-dialog, 03 project-loaded, 04 tree-expanded,
05 item-editor, 06 item-editor-focus, 07 npc-editor, 08 spell-editor,
09 class-editor, 10 shop-editor, 11 inn-editor, 12 skill-master-editor,
13 formulas-editor, 14 schema-editor, 15 graphics-library, 16 client-strings,
17 help-page, 18 quest-source, 19 quest-graph, 20 big-map-palette,
21 big-map-entities, 22 big-map-entity-selected, 23 big-map-properties,
24 small-map-palette, 25 small-map-entities, 26 small-map-properties,
27 find-results, 28 problems, 29 git-panel, 30 build-dialog,
31 build-dialog-focus, 32 options, 33 options-focus, 34 about, 35 closed-all.

## Follow-ups

- All findings above are product-code fixes outside this audit task’s scope.
  U2/U3/U4/U19 likely need small bevel/app cooperation (grid tab exit, focus
  painting/accessible names) plus explicit tab order in the record/map forms.
- The tour test intentionally records focus traces and does not assert UX
  details, so it stays useful as a baseline while fixes land; add assertions as
  the defects above are fixed.

## Outcomes — keyboard and focus fixes

Keyboard/focus task completed 2026-12-17 on branch `ux-keys`, with generic support in bevel
(`cd219bf`, `6efc4bb`, logged in `docs/bevel-gaps.md`).

| Defect | Outcome |
|---|---|
| U1 | Fixed. Dock panes and documents are bevel focus scopes; the Welcome document focuses New Project… on open and owns Tab (New Project…, Open Project…, Import…, recent list, wrapping) while no project is open. The Project filter/tree and Problems controls are removed from the Tab order until a project opens (`App::sync_shell_tab_stops`). Regression test: `tests::keys::start_page_tab_order_reaches_actions_and_recent_projects`. |
| U2 | Fixed. Dock panes are focus scopes with visual Tab order (laid-out top-to-bottom, then left-to-right) inside each pane; Tab no longer leaks from record/map/quest/graphics editors into the Project tree, Problems, or other docks. The record help collapse button sorts last visually, header/reference controls follow layout order, and F6/Shift+F6 cycles focus between the document area, Project tree, right map dock and bottom dock (focuses the active panel's first control; click/tab activation does the same). Regression tests: `tests::keys::record_editor_tab_order_and_accessible_names`, `tests::keys::f6_cycles_focus_between_panes_and_shift_f6_reverses`, `tests::keys::start_and_grid_tab_leave_the_widget_and_stay_in_the_document`. |
| U3 | Fixed. Focusable `Canvas` and `Viewport` widgets now paint a dotted focus rectangle while focused; the RefField's focus shim therefore draws a visible focus box around the reference input (verified by `ux-keys-ref-field-focus.png`). Map viewport, quest state graph (now focusable), graphics grid and the map palette grids all show focus cues (`ux-keys-map-view-focus.png`, `ux-keys-quest-graph-focus.png`, `ux-keys-graphics-grid-focus.png`). Regression test: `tests::keys::focus_cues_show_on_ref_fields_viewports_and_graphics_grid`; bevel test `focused_canvas_draws_a_focus_rectangle`. |
| U4 | Fixed. `Grid` and `PropertyGrid` no longer consume Tab; arrow keys move between cells/rows, Enter/F2 edit, and Tab/Shift+Tab move to the next/previous control in the focused pane. Toolbar buttons after the grid (for example Client strings Add/Insert/Remove/Up/Down and shop/skill grid buttons) are reachable with one Tab. Regression tests: `tests::keys::start_and_grid_tab_leave_the_widget_and_stay_in_the_document`; bevel tests `the_keyboard_moves_the_focused_cell`, `tab_leaves_the_grid_and_arrows_move_the_rows`. |
| U19 | Fixed. Added bevel's `accessible_name` override (reported by the accessibility tree and harness) and set names from labels/context across record form combos, spins, edits, check boxes, reference focus shims/pickers and list grids; schema editor fields/detail controls/grids; client strings filter/grid; formulas list/expression/variables; graphics filter/list/action/gender; quest title/notes/tabs/source/graph; map viewport, palette/strip controls and Map Properties fields; shell Project tree/filter, Problems, Find, Git, Output; and the main dialogs (Open Project, Options, Build, New Project, Import/Export, Manage Targets). The audit tour focus trace now has no empty accessible names. Regression test: `tests::keys::record_editor_tab_order_and_accessible_names` and `tests::keys::start_and_grid_tab_leave_the_widget_and_stay_in_the_document`. |
| Keyboard/focus audit summary | Fixed: Ctrl+Tab / Ctrl+Shift+Tab switch documents even from inside a record/quest/schema `PageControl` (`PageControl::ctrl_tab_pages(false)`, test `tests::keys::ctrl_tab_switches_documents_from_inside_a_page_control`); F6/Shift+F6 are shown in the F1 Help shortcut table and the empty-workspace shortcut list. |

Follow-ups: the remaining audit items (U5–U18, U20–U35) are outside this task; in particular
U21's stronger selection fill for the graphics-grid cell is untouched beyond showing the
existing dotted focus ring. The map palette tile grids are focusable for F6/Tab and show a
focus rectangle, but do not yet have arrow-key tile navigation.

## Outcomes — wording, raw keys and jargon (ux-words)

All user-facing display text now goes through `crates/eostudio/src/display.rs`
(record/map/quest/help/string names, field and enum labels, Problems
categories/messages/locations, Find captions/tooltips, recent project captions,
formula list names and build target schema labels). Regression coverage:
`tests/ux_words.rs` (unit tests plus a tour-screen caption walk that rejects raw
`snake_case`/`(quest_NNNN)` keys, literal `&` and `?` glyph substitutes), and
the ignored `ux_words_screenshots` tour writes `ux-words-<size>-*.png`.

| ID | Outcome |
|---|---|
| U5 | Map/record/quest/client names resolve through `display`; unnamed maps are `Unnamed map N` everywhere (editor, Entity List, NPC associations, Find, Problems, Git panel, loss report). Record header keys, map-panel keys and association raw keys are gone. |
| U6 | Quest tab and header show the display name only (`Pjedro's Son`), never `(quest_0002)`; the key stays in the tab tooltip and Rename Key… dialog. |
| U7 | Removed the `Key: snake_case` row from every record header; the key moved to the Record group tooltip and stays in Rename Key…/tree tooltips. Header fields moved up to fill the freed row. |
| U9 | Problems has a plain `Category` column (`Warp leads off the map`, `Missing reference`, `Item spawn off the map`, …) with the raw code only in the row tooltip. Dangling/missing references resolve owner and target names (`Archeologist refers to a quest that no longer exists (id 8)`), raw quest-number diagnostics are reworded, and file locations use page/quest/string display names. |
| U14 | The legacy door-key layer is hidden while the map has no door keys; when present it is labelled `Door Keys (old format)` with a plain one-line help strip. |
| U15 | Map Properties shows no empty status line; a warning appears only when entities fall outside the map (`3 entities are outside the map`). |
| U16 | Formula descriptions are plain sentences without `combat.md §…`, `original-server quirk` or code identifiers; the Formulas list also uses friendly names (`Hit chance`, `Maximum weight`, …) instead of raw snake_case ids. |
| U17 | Find captions use plain field labels (`Wraith Key · Name`, `Record key`) and friendly quest/map/string/help names; record-key matches show humanised text rather than `wraith_key`. Tooltips use friendly locations. |
| U18 | Entity List warps lead with the source tile and name the destination plainly (`(55,23) Warp to Unnamed map 107`); tooltip keeps destination coordinates. |
| U20 | Build summary and Manage Targets use display schema labels (`EOSERV / etheos`), never the raw `eoserv` id, with balanced wrapping. |
| U23 | Client strings and help headers show the display name only (`Credits`, `Index`) with one plain detail line (`String table · Plain text · 28 lines`, `Help page · 51 lines · …`); the relative path moved to the header tooltip. |
| U24 | Options recent projects (and the Open Project dialog) reuse the start page's `Name — shortened path` format with missing indicator in the tooltip. |
| U27 | Quest reference chips show the record icon + display name (unnamed/unresolved fallbacks are plain too); the raw `@npc:key` syntax remains in the editable source. A per-chip raw-syntax tooltip would need a bevel `Chip` hint API (recorded as follow-up; bevel is frozen for this task). |
| U29 | Map Properties enum combos use Title Case display labels (`Normal`, `None`, `If Different, Once`, `Very Fast`); Relog X/Y help explains reconnecting (`X tile where players reappear after reconnecting on this map.`). |
| U30 | `Size2x3` renders as `2 × 3` in editors/tooltips/grids/help; map sizes, tile counts and item counts consistently use `×`. |

Similar leftovers fixed: record reference fields now say `missing reference` /
`missing (id 251)` instead of raw `missing: key` / `dangling id`;
loss-report record links show display names only; Git panel/history/diff paths
use display names; Go to, tree captions, delete dialogs and schema titles use
one shared table/record/quest/client naming path.
## Layout and grid outcomes (ux-layout)

Handled in the `ux-layout` task; screenshots `ux-layout-<width>-*.png` in the scratchpad
(regenerated by the ignored test `tests::ux_layout::ux_layout_review_screenshots`).

| ID | Outcome |
|---|---|
| U8 | Quest state graph reflows to the canvas size: node boxes size to the widest state name, descriptions wrap to two lines, and `layout_for_canvas` picks the widest band that fits the graph legibly (75–100%) or, when it cannot all fit, opens at 100% with the start state in view and pan available. Off-canvas edge labels are no longer pulled into the visible viewport. Hovering a state shows its full name and description in the tooltip (edge tooltips still show the full raw rule). Regression: `ux_layout_quest_graph_reflows_legibly_and_tooltips_full_state`. |
| U11 | Schema editor Fields grid sizes each column to its header/cell text; Label is the flexible column and takes spare width, the grid is hidden-indicator and stacks full-width below ~900 px, and the detail pane can widen to 680 px at 1920. The Cases grid's Help column also flexes so both grids fit at 1920 without a horizontal scrollbar. Regression: `ux_layout_schema_fields_fit_columns_and_format_ranges`. |
| U12 | Min/Max uses the shared record-editor range formatter (`0–64,008`, `0–16,194,276`), cases Min/Max use grouped bounds, and schema bounds editing accepts `0–64,008`, `0..64008`, `0..=64008` and hyphen forms. Error text uses the same display form. Regression: `schema_doc::tests::bounds_use_the_shared_range_format_and_accept_both_notations`. |
| U13 | Record list grids stretch their first/name column to the grid width (accounting for a vertical scrollbar) while numeric columns stay compact and right-aligned: shop Trades/Crafts (including nested ingredients), NPC drops, skill master skills and client strings (Line right-aligned, Text stretched). Regression: `ux_layout_list_grids_stretch_names_and_right_align_numbers`. |
| U21 | Graphics library selected cell paints a clear full-cell selection fill and border in large-icon view, and keeps it visible when focus moves away (`hide_selection(false)`). Bevel change `efb2018` recorded in `docs/bevel-gaps.md`. Regression: `ux_layout_graphics_selection_is_visibly_painted`. |
| U22 | Open Project dialog has a proper empty state inside a shorter recent-list area ("No recent projects yet" plus Browse hint) instead of a selectable `(No recent projects)` row. Regression: `ux_layout_open_project_empty_state_and_centered_start_page`. |
| U25 | Record forms size group boxes to content; short forms move the help strip directly below the page content instead of stranding it at the bottom of a 1920 window, while tall forms keep the full scrolling area. Selected tabs re-layout and 1024 forms keep all content inside their scroll pane. Regression: `ux_layout_record_forms_size_to_content_and_keep_help_adjacent`. |
| U26 | Problems columns in the narrow map dock shrink Severity/Code/Location so Message gets the flexible majority width; Location ellipsizes and row tooltips keep the full location/message. Regression: `ux_layout_map_problems_message_column_and_tooltip` and `shell::problems::tests::narrow_map_dock_gives_message_the_flexible_width`. |
| U28 | Welcome start page uses a centred, max-620 px content block (horizontally and vertically centred, recentreing on resize). Regression: `ux_layout_open_project_empty_state_and_centered_start_page`. |

## Outcomes — UX polish (U10 leftovers, U31–U35 and caption sweep)

Completed 2026-12-17 on branch `ux-polish`, without modifying bevel. Screenshots are
`ux-polish-1024-*.png` and `ux-polish-1920-*.png` in the scratchpad (regenerated by the
ignored test `tests::ux_polish::ux_polish_review_screenshots`), reviewed at both sizes.

| ID | Outcome |
|---|---|
| U10 | Project tree filter is hidden and disabled while no project is open, and returns (with its `Filter…` placeholder) when a project opens. Entity List, Graphics library and Client Strings all use the same placeholder-only `Filter…` treatment with rows starting directly under the box. Find uses the placeholder-only `Search the project` box and a shorter idle status line that fits at 1024. Removed the leftover `Filter:`/`Find:` labels from Client Strings, Find and the graphics picker dialog. Regression: `tests::ux_tree::ux_polish_filter_boxes_consistent_and_project_filter_hidden_without_project`. |
| U31 | Preview labels are now `Inventory`, `Ground`, `Equipment` and `Direction:` / `Action:` (no `Inv.` or trailing dots). Regression: `tests::ux_records::ux_polish_preview_labels_and_record_captions_are_consistent`. |
| U32 | About dialog height tightened to 268 px with even gaps; the licence line is simply `Licence: MIT` (no `LICENSE` file reference). Regression assertions in `tests::shell::ux_shell_about_help_shortcuts_and_dirty_caption`. |
| U33 | Schema tab/header uses the display table name (`Schema: Items`) and the tab tooltip carries `schema/items.toml`. Regression assertions in `tests::schema_editor::m5_c2_tree_schemas_node_opens_schema_document`. |
| U34 | Map Properties `Name` edit shows the placeholder `Unnamed map — type a name` when empty; the document title stays the plain display name (`Unnamed map N`). Regression assertions in `tests::ux_tree::ux_tree_unnamed_maps_and_records_use_plain_names`. |
| U35 | Skill master grid columns are `Spell`, `Level`, `Class`, `Price`, `Stat requirements` and `Required spells`; spare width is distributed proportionally across all columns instead of all going to `Spell`; empty computed cells show `—`. At 1024 the master-detail split gives the grid enough room for every header, and the stats detail form wraps to two columns so no field clips. Regression: `tests::skill_masters::ux_polish_skill_master_grid_labels_distribution_and_dashes`; updated `m47_w3` and `m47_u1` expectations. |

Consistency sweep: record-editor group/tab captions are Title Case (`Alternate Spawn`,
`Skill Requirements`, `Effect Preview`, `Stat Curve`); preset labels spell out abbreviations
(`Minimum level`, `Maximum level`, `Maximum amount`, short grid label `Level`), and the Title
Case caption sweep covers every record editor in `ux_records` above.
