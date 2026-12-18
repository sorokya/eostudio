# UX audit: content editors (2026-12)

Scope: map editor (layers, tools, brushes, palettes, entity list, warps/NPC/item
spawns, minimap/zoom/pan, selection/clipboard, bulk fill, map properties),
graphics library, sheet frame-grid editor, record graphic previews, client-data
documents (credits, word filter, credit check, dialog/UI texts with language
columns, song names), map music/ambient sound, map/record cross-references and
validation in those areas. New Project, Import, Build/Targets and the shell are
outside this audit.

Method: read the implementation under `crates/eostudio/src/` and
`crates/eostudio-core/src/`; ran the existing app tests
(`map_edit`, `map_docks`, `map_select`, `gfx_edit`, `sheets`, `client_data`,
`ux_maps`, `ux_records`, `ux_layout`, `ux_words`, `ux_tree`) and the perf tests
`perf_open_map_tab` / `perf_busiest_map_release_timing`; wrote five throwaway
app probes (not committed) for map state after a project command, map keyboard
access, brush-shape accessible names, tool switching, largest-map timing, and
map resize. The shared `../bevel` checkout was mid-edit and failed to compile,
so the tests ran against a temporary clean clone of bevel HEAD `bdc2069`; no
bevel file was changed. Screenshots were not used for layout judgements; rects,
widget bounds and captions were read from code and the test harness.

## 1. Scorecard

### 1.1 `docs/research/productive-tools.md` checklist

Applicable items are scored; shell/New Project/Import/Build items are `n.a.` and
kept only so the checklist is complete.

| # | Check | Result | Evidence |
|---|---|---|---|
| 1 | Window/tab shows project and unsaved changes | partial | Project title shows ` *` (`app.rs:6158`), but graphics/sheet edits use the project undo stack and do not mark the document dirty; a project command clears map `dirty` (`app.rs:3392`, probe `dirty=false`). |
| 2 | Active document and dock clearly distinguished | pass | Active layer has highlight and active palette tab follows (`map_edit/layers.rs:263`, `app.rs:2930`); existing dock/keys tests pass. |
| 3 | Status bar short, primary left, contextual right | pass | Map status strip panels are Tile/Layer/context/zoom (`map_doc.rs:2306`); `maps.md` #9 verified. |
| 4 | Restores layout, docks, documents, active tab, expansion, columns | pass | Per-project workspace state tests (`docks.rs`); map view toggles in settings (`map_doc.rs:68`). |
| 5 | Reset layout easy to find | pass | Options dialog reset command; shell review. |
| 6 | Docks resizable/movable/hidden/reset, clear borders/splitters | pass | Borders review and bevel dock tests; map docks use temporary hide/unhide (`app.rs:2740`). |
| 7 | Default layout fits 1024x768 without clipping | pass | Existing `ux_layout` and `m47_u1` layout tests; map viewport measured 502x440 in probe at 1100x720. |
| 8 | Related fields/columns sized to content, not truncated | partial | Record/layout grids fixed in `ux_layout`; Graphics Add dialog slot filename labels have fixed bounds and no ellipsis/tooltip (`dialogs.rs:1807, 1815`). |
| 9 | Primary tasks complete from keyboard alone | fail | Map layer list is not focusable; palette tile grid ignores keys; Select/brush shape are mouse-only; see C4. |
| 10 | Focus always visible, Tab order follows reading order | partial | Focus cues and pane Tab order fixed in `keys.rs`; layer list is an unnamed non-focusable Canvas (`map_edit/layers.rs:182`); brush-shape cells are unnamed (`map_doc.rs:2057`). |
| 11 | Tab/arrows escape grids/editors; no focus trap | pass | Grid Tab exit and slice Tab stay tests in `keys.rs`; map viewport deliberately ignores arrows (`map_doc.rs:3046`). |
| 12 | Single go-to-anything searches records, maps, files, actions, settings | fail | Ctrl+, `build_entries` only walks `project.tables` and maps (`shell/goto.rs:91-159`); no client files, graphics libs, quests, actions or settings. |
| 13 | Palette shows recent items, scopes, icons/details, create-new | partial | Go to shows icons/names/category (`goto.rs:307-336`), but no recents when empty, no scopes, no create-new/actions. |
| 14 | Verb-based grouped command names, shortcuts, no emoji | n.a. | Shell command palette/menus are owned by the shell review. |
| 15 | Labels, tooltips, menus, command lists show shortcuts; Help cheat sheet | partial | F1 Help and map tool hints exist; sheet grid hint omits Shift-range/Ctrl+A/Home/End (`gfx_sheet_doc.rs:1109`); brush presets have no shortcut. |
| 16 | Filter boxes have prompt, clear button, instant filter, meaningful no-results | partial | Placeholders fixed (`bar.md`); no clear button in Graphics/Entity List; Entity List blank when empty/no matches (`map_edit/entity_list.rs:318`); Graphics says "No entries match the filter" for an empty library (`gfx_doc.rs:1260`). |
| 17 | Standard shortcuts keep conventional meanings | pass | Ctrl+S/Z/Y/C/V/F, Del/Esc/Enter and F2 work; map Ctrl+C/V/Del handled in focused viewport (`map_edit/clipboard.rs:686`). |
| 18 | Focus restored to sensible control after dialogs/doc switch | pass | `focus_document`/dialog focus tests; file/picker dialogs focus inputs and return to document (`app.rs:3741`). |
| 19 | Tabs show short names, dirty state, omit close glyph on non-closable | partial | Non-closable glyph fixed in bevel `a316b2a`; graphics/sheet tabs do not show dirty state after project-stack edits (`app.rs:3406`, C5). |
| 20 | Closing active tab returns to previously used tab | pass | Bevel MRU fix and `fb4_*` tests; shell.md #16. |
| 21 | Ctrl+Tab / Ctrl+Shift+Tab MRU order | pass | `keys.rs` MRU tests and `app.rs` cycle. |
| 22 | Documents side by side/split/pinned | n.a. | Shell/dock scope. |
| 23 | Reference links navigate and offer a way back | partial | Map warp history restores entry view/layer (`map_edit/history.rs`); record/gfx links open preview/persistent tabs and rely on Ctrl+Tab/MRU rather than a shared record back/forward history. |
| 24 | Inapplicable tabs/panels removed or explained, not silently disabled | partial | Sheet editor permanently shows disabled Add Frame/Remove Frame (`gfx_sheet_doc.rs:438-439, 920-934`); tooltip explains, but controls stay as dead toolbar items. |
| 25 | Tool windows remember tab, columns, filter, scroll | partial | Dock layout/sizes/tabs restored; Entity List filter is cleared per map switch and search filters reset on reopen (`app.rs:2878`). |
| 26 | Records referenced by icon + plain name, no raw IDs/keys | partial | Plain display names fixed (`display.rs`, `ux_words`); raw resource IDs remain in Graphics Add/Replace (`dialogs.rs:1597, 1807`) and Ambient sound is a bare numeric spin (`properties.rs:680`). |
| 27 | Tree filter has prompt, keeps selection/expansion/scroll, plain names | pass | `tree.md` #3/#4/#8 and `ux_tree` tests. |
| 28 | Tree/context menus consistent capitalization, ellipses, shortcuts | pass | `tree.md` #6 and `ux_tree` tests. |
| 29 | Editors group fields by task, stable order, same field placement | pass | Schema-driven record forms and task-shaped map entity forms (`map_edit/palette.rs`); record layout review. |
| 30 | Reference fields: searchable picker, icons/names, create-new, broken-ref fix | partial | RefField and pickers search/clear/show names and broken refs red (`editor/ref_field.rs`); no create-new target action in pickers. |
| 31 | Persistent panels commit immediately; modal sheets use OK/Cancel | pass | Map Properties/map stamps commit on change (`map_edit/properties.rs`); graphics/sheet dialogs are modal OK/Cancel. |
| 32 | Editors show useful preview or inline explanation for non-obvious fields | partial | NPC/spell/item previews, graphics/sheet previews and help strips exist; item equipment preview lacks promised controls (C9); Graphics Add/Replace have no image preview (C14). |
| 33 | New records/empty grids teach next step with direct action | partial | Chest "Choose item…" and map forms improved (`maps.md` #4); Entity List has no empty state; Graphics empty library has misleading filter message (C18). |
| 34 | Undo/Redo cover edits, creates, deletes, renames, strokes, picker changes one step each | partial | Map strokes/fill/paste and strings edits are one step (`m7_b1_undo_redo_exact_and_save_line_diff`, `fb4_fill_bucket_250x250_map_is_fast`); graphics/sheet use global project stack (C5); a project command wipes map undo (C1). |
| 35 | F2/Enter/Esc in-place rename preserving scroll/selection | pass | Tree rename dialog and lifecycle tests (`tree.md`, `ux_tree`). |
| 36-42 | New Project, Import, Build/Export flows | n.a. | Explicitly out of scope (being rebuilt; shell/dialogs review). |
| 43 | Problems live results with severity/rule filters, preview, jump, quick fixes | partial | Grouped live results, severity filters, jump to tile/record (`shell/problems.rs`, `ux_maps` tests); no content quick fixes and no preview pane in dock. |
| 44 | Every Problems message specific, plain, names a fix | partial | Plain wording pass (`ux_words`); missing graphics/string encoding are not diagnosed at all (C7, C10); some validation messages still name raw ids (`validate.rs`). |
| 45 | Duplicate diagnostics grouped with count and individually navigable | pass | Problems grouping + Go to Place tests (`shell.md` #5). |
| 46 | Field errors beside field, keep value, focus first invalid | partial | Record forms validate on commit; map/stamp/string edits report failures in status bar (`map_edit/stroke.rs:520`, `strings_doc.rs:1335`); no inline field error for map properties or graphics dialogs. |
| 47 | Simple forms disable OK; complex stay enabled and explain on submit | partial | Graphics Add disables OK with reasons (`dialogs.rs:1999`); Replace stays enabled with warnings; map resize has no validation gate/staged confirmation (`map_resize_request`). |
| 48 | Warnings non-blocking/separate from errors; empty required fields not on blur | pass | Validation severities and graphics warning labels are non-blocking; no required field errors on focus loss observed. |
| 49 | Problems empty state, clear/export/copy actions | partial | Empty state and Copy Message exist; no export/clear actions in Problems. |
| 50 | Technical details behind Details/Output; main message actionable/blameless | partial | Most wording fixed; `dialogs.rs:1676-1687` exposes `BI_RGB`/`BI_BITFIELDS`; `strings_doc.rs:879` prefixes raw parse text; malformed `music.toml` only logs to Output (`app.rs:1457`). |
| 51 | Work over ~1 s shows busy/progress, long work non-modal | pass | Content operations measured fast (largest map open 16.5 ms debug, scene build 0.30 ms; 10-tile 5x5 stroke 20.6 ms); Find reports "Searching…" while slicing (`shell/find.rs`). |
| 52 | Bounded progress monotonic, labelled, cancelable | n.a. | No long bounded content operation in scope (build/import out of scope). |
| 53 | Completion avoids focus steal, closes automatically, details in Output | pass | Graphics/string/sheet dialogs close and leave focus in the editor; errors go to dialogs or Output as appropriate. |
| 54 | Notifications rare, dismissible, auto-removed when resolved | pass | Status bar + Output; modal only for errors that need acknowledgement. |
| 55 | Dialog titles match command, verb labels, Esc cancel, Enter default, initial focus | pass | Dialogs review fixes; graphics/sheet dialogs use specific captions/verbs (`Scale`/`Crop`/`Pad`/`Replace`). |
| 56 | Destructive actions separated, not default, confirmed only when serious | pass | Delete/Remove use Cancel-safe dialogs; map Resize has undo but see C2 for missing confirmation/shrink behaviour. |
| 57 | First run avoids forced tours/promotions, main window productive | n.a. | Start page/New Project shell scope. |

### 1.2 `docs/research/content-tools.md` checklist

| # | Check | Result | Evidence |
|---|---|---|---|
| 1 | References shown as icon/name not raw ids/keys, raw keys only in tooltip/Advanced | partial | Display layer clean (`display.rs`, `ux_words`); Graphics Add/Replace show `#resource` (`dialogs.rs:1597, 1807`); Ambient sound raw number (`properties.rs:680`); Entity List door keys show numeric key (`entity_list.rs:650`). |
| 2 | Every reference picked from searchable picker with graphic/name, clearable without typing id | partial | RefField/lookup/stamp/coord pickers searchable and clearable (`editor/ref_field.rs`, `map_edit/palette.rs`); no create-new; Ambient sound is spin; Graphics entry id is typed in Add. |
| 3 | Referenced record opened in one action with a way back | pass | Ref links open target in preview/persistent tab (`app.rs:4006`, `editor/ref_field.rs:326`); map warp history has Back/Forward (`map_edit/history.rs`); current editor remains open. |
| 4 | Every record shows used-by/referenced-by with readable names and clickable links | partial | Record editor Referenced by groups (`editor/associations.rs`), graphics Used by links (`gfx_doc.rs:1786`); maps have no inbound-reference list (warps pointing at a map only via Find/validation); tile palette has no "used by" affordance. |
| 5 | Bounds/constraints dependent on other fields updated live | pass | Inn/warp coordinate bounds follow chosen map and update live (`records.md` #4, `ux_records`); map stamp coordinate bounds (`map_edit/palette.rs:2076`). |
| 6 | Fields show plain help and units, exact min/max only where helps | partial | Plain help strips and field help exist; map palette entity forms show range labels again (C16). |
| 7 | Validation errors plain names, click-to-locate, no raw codes | partial | Problems plain category/display names and tile jump; missing graphics/encoding absent (C7, C10); some validation text includes ids. |
| 8 | Editor shows game-context preview without leaving screen | partial | NPC/spell/item/graphics/map previews present; item equipment preview lacks promised gender/skin/hair/action controls (C9). |
| 9 | Deleting referenced record lists every reference, never cascades silently | pass | Delete dialog lists references; Graphics Remove lists every referencing record/map (`dialogs.rs:2068`); tests `m6_b_remove_dialog...`, `ux_tree`. |
| 10 | Renaming key one undoable project-wide operation updating records/maps/quests | pass | Rename key command/refactor tests (`tree.md`, `records_crud`, `quests`); map key rename rewrites warps. |
| 11 | Select multiple rows/cells and copy/paste between records/list grids | fail | Client strings Grid edits one cell at a time; no multi-row selection or cell copy/paste; record list grids likewise (other auditor area). Sheet frame grid does support Ctrl/Shift multi-selection (`gfx_sheet_doc.rs:1478-1503, 1547`). |
| 12 | Same property edited across several records at once with mixed values | fail | No multi-record editing/inspector in content editors. |
| 13 | List rows added/removed/reordered/edited by keyboard, one undo per action | pass | Client strings Lines/List Add/Insert/Remove/Up/Down and undo/redo (`strings_doc.rs:1162-1270`, `m6_a_edf_grid...`); sheet frame clear/move/undo (`sheets.rs`); map entity stack add/remove is mouse-button driven. |
| 14 | Grids arrow navigation without Tab trap, resizing/sorting useful, full-text tooltips | partial | Arrow nav and Tab exit fixed (`keys.rs`); strings grid has full-cell tooltip (`strings_doc.rs:740`); no column resize/sort in client strings; map palette grids have no arrow navigation (C4). |
| 15 | Single go-to-anything plus project-wide full-text/reference search | partial | Ctrl+, and Ctrl+F exist, but Go to omits client files/graphics/quests/actions (`goto.rs:91`); Find omits graphics/tile graphics and substring only (C11). |
| 16 | Search typed by attribute (missing reference, used by, field value, type) | fail | Find is substring query with Tables/Maps/Strings/Help checkboxes (`shell/find.rs:440`); no attribute/query language or missing-ref filter. |
| 17 | Results show friendly locations and open directly there | pass | Display names/captions, tile/dialog/string cell/quest line focus (`shell/find.rs:930`, `ux_words` tests). |
| 18 | Filter boxes have label/placeholder, clear button, consistent behaviour | partial | Placeholders consistent (`bar.md`, `ux_polish`); no clear button; Esc clears only strings filter (`strings_doc.rs:351`); Entity List filter resets per map. |
| 19 | Active/visible/locked layers separate; automation respects locks | fail | Active layer and eye are separate and hide/paint states exist; there is no layer lock state at all; layer list is mouse-only (`map_edit/layers.rs`), and hidden active layer can still be painted (no check in `map_edit/stroke.rs`). |
| 20 | Palette/properties follows active layer; clear blank ground distinct from erase | pass | Palette dock follows active layer and entity forms (`map_edit/mod.rs`); Ground's Blank writes explicit 0 distinct from Eraser (`fb5_maps_blank_ground_fill_bucket_writes_explicit_zero`, `fb5_maps_blank_ground_hover...`). |
| 21 | Tile picker multi-tile rectangles/stamps, save/reuse stamps, rotate/flip, accurate cursor preview | partial | Only single-tile selection plus 5×5 brush shape presets/custom; no multi-tile rect/stamps/rotate/flip (`map_edit/palette.rs:498-648`, `map_doc.rs:2098`); cursor preview pixel-accurate (D35 tests, `map_preview.rs`). |
| 22 | Paint/erase/fill/entity stamp/paste single undo step; largest map responsive | pass | Stroke one Composite (`m7_b1_undo_redo...`), fill one step, paste one step (`map_select`); largest probe map 201x201 tiles opened 16.5 ms debug, 10-tile 5x5 stroke 20.6 ms, one undo step; `perf_busiest_map_release_timing` 227 fps CPU debug. |
| 23 | Map entities edited through typed named forms with filterable entity list | pass | Schema entity forms with pickers (`map_edit/palette.rs:1354`), Entity List filter/names/icons/stacks (`map_edit/entity_list.rs`, `m7_b1_entity_stamp_fields...`). |
| 24 | Following warp opens destination centred with back/forward restoring view/active layer | pass | `fb4_warp_follow_carries_view_and_active_layer_and_history_restores_each_view`; history stores view + active layer (`map_edit/history.rs:18`). |
| 25 | Selecting entity/problem reveals tile without losing zoom, panning only if off-screen | pass | `fb5_maps_entity_list_and_problem_rows_reveal_offscreen_tiles_without_zoom_change`; `map_doc::reveal_tile` (`map_doc.rs:3067`). |
| 26 | Marquee selection, copy/cut/paste between maps, pending paste preview, minimap | fail | Selection/clipboard/preview work (`map_select` tests; `fb4-maps-paste-preview`); minimap is absent (removed in `8ba9ed9`, C3); clipboard silently skips hidden layers and has no active-layer scope (C6). |
| 27 | Graphics list virtualised thumbnail grid, clear selection, details id/size/depth/usage | partial | Large-icon grid selection fixed (`ux_layout_graphics_selection...`); info shows entry id/frame/skin count but no pixel size/depth (`gfx_doc.rs:1291-1336`); usage list present. |
| 28 | Used by N with links to each user; removal warns/lists references | partial | Used by links + Remove dialog list every reference (`gfx_doc.rs:1786`, `dialogs.rs:2068`); heading has no count and Remove promises dangling refs show in Problems, which validation does not do (C7). |
| 29 | Add (next free/chosen), replace PNG/BMP checks, export bitmap, drag-drop | pass | `gfx_edit` tests cover Add/Replace/Remove/Export/drop, size/colour warnings, undo; sheet Replace from PNG/BMP with fit prompt (`sheets.rs`). Multi-frame Add friction is C8. |
| 30 | Preview sets in game context (NPC frames/directions, paperdoll, spell effects, map tiles/animation) | pass | `gfx_doc` previews actions/directions/gender/skins/effects/tiles + animation; sheet in-game preview (`gfx_sheet_doc.rs:661`); record previews (item restriction C9). |
| 31 | Replacing bitmap invalidates every derived thumbnail/preview, undoable | pass | `ThumbService::set_bitmap` invalidation and fallback-frame test (`m6_b_npc_fallback...`); sheet reload updates frames/preview; undo exact (`gfx_edit`, `sheets`). |
| 32 | Sheet/palette import/export with offset/grid/padding/tags/layers/layouts/remembered options, source untouched | partial | Frame grid exports selected frames/whole sheet and replaces from image without altering source (`sheets.rs`); fixed client geometry means no offset/grid/padding/layout options; dialogs reset to project root, no remembered folder (C13); Add requires per-resource slots (C8). |
| 33-38 | Import workflows | n.a. | Explicitly out of scope. |
| 39-43 | Export/build workflows | n.a. | Explicitly out of scope. |
| 44 | Same validation rules live, on save, project-wide, CI/CLI | partial | Core `validate` runs live/CLI and is incremental (`validate.rs`, `docs/validation.md`); no graphics-reference/string-encoding/word-delimiter checks (C7, C10). |
| 45 | Problems groups by severity/category, plain owner/target, jumps to location | pass | Problems grouping, plain categories/messages and click/Enter navigation (`shell/problems.rs`, `ux_words`, `fb5_maps...`). |
| 46 | Warnings/info separated from errors; safe quick fixes single undo steps | partial | Severity separation pass; no content quick fixes exist (raw quest number quick-fix aside); `Problems` only exposes Go to/Copy Message. |
| 47 | Automated cleanups/fixes preview changes and report unfixable | n.a. | No content cleanup/fixers exist; list sort is a direct undoable command. |
| 48 | Canonical text, one record/file, stable order, line-level map diffs | pass | Canonical TOML/EDF/PNG store; `m7_b1_undo_redo_exact_and_save_line_diff` asserts one map file and <=3/4 changed lines; `m6_a_unchanged_client_files...` export byte-identical. |
| 49 | Semantic diffs/per-record history/blame/branch/stage/commit without hiding raw git | n.a. | Git/shell scope. |
| 50 | Generated caches/local layout/session kept out of repository | pass | Settings/workspace in user config (`settings.rs`); review artifacts under target; no caches in project format. |
| 51 | Merge conflicts detected in-app with guidance; lock merge driver | n.a. | Shell/Git scope. |
| 52 | External changes reload affected records without clobbering unsaved edits | pass | `watch.rs` robustness tests (`robustness_external_malformed_unreadable_and_deleted_record_files`, missing graphics). |
| 53 | Tab order follows visual order, stays in doc, focus rect every control, F6 panes | partial | Key review fixes plus `keys.rs`; map layer list absent from Tab/F6 and has role Image/name empty (`map_edit/layers.rs:184`; probe); brush-shape cells unnamed; palette canvas gets F6 focus but ignores keys. |
| 54 | Shortcuts discoverable in-app and consistent across editors | partial | F1 Help + map tooltips/context shortcuts; sheet side hint omits Shift-range/Ctrl+A/Home/End (`gfx_sheet_doc.rs:1109-1118`); brush shape presets no shortcut/current-state label. |
| 55 | Every primary workflow without mouse; accessible names on inputs/grids/viewports | fail | Layer list, palette tile selection, Select tool and brush-shape grid cannot be operated by keyboard; 25 brush-shape buttons have empty accessible names (probe: +25 unnamed buttons); palette accessible name is layer label only. |
| 56 | Switching documents/panels preserves view, selection, active layer, undo history | fail | Probe: creating an item while a map was open reset camera, zoom 125→100, active layer Objects→Ground, Eraser→Brush, 3×3→1×1 shape, selection, undo history 1→0, and map tab dirty=false (C1); graphics/sheet also share one project undo stack (C5). |
| 57 | Empty states, loading progress, errors plain language; raw paths/keys in tooltips/Advanced | partial | Good plain wording across strings/graphics/sheets; Entity List blank empty/no-match (`entity_list.rs`), graphics empty library says "No entries match the filter" (`gfx_doc.rs:1260`), malformed `music.toml` only Output, raw resource ids/BI_RGB in Graphics dialogs (C14/C17/C18). |

## 2. Task walkthroughs

### W1. Paint a wall line and undo it

1. Open a map from the Project tree. The map opens with Ground active and Brush
   selected. The layer list is a painted column inside the viewport
   (`map_doc.rs`/`map_edit/layers.rs`); the right dock shows Ground tiles.
2. Click the `Specs` layer row. The dock retargets to the 37 spec icons; hover
   shows each spec label. Pick `Wall`, choose Brush, drag across tiles. The
   preview shows the wall glyph; release.
3. Status strip shows `Tile (x,y)`, `Specs: Wall`, zoom; the stroke is one
   `Command::Composite` undo step. `Ctrl+Z`/Edit > Undo restores the exact map;
   redo restores it; Save rewrites only that map TOML with a 3–4 line diff
   (`m7_b1_undo_redo_exact_and_save_line_diff`).
4. Friction: the layer list cannot be reached by Tab or F6 and has no
   accessible name; the spec tile grid ignores arrow/Enter keys, so choosing
   layer and spec is mouse-only (C4). There is no minimap to orient on a large
   map (C3). If a project-wide action (create/rename record, graphics edit,
   schema update) happens while the map is open, the map's camera, zoom, active
   layer, tool, brush shape, selection and undo stack are wiped (C1).

### W2. Place an NPC spawn and find which NPC it is

1. Click the `NPC Spawns` layer row; the dock shows the stamp stack list with
   `+ Add NPC` / `Remove`, and a generated form with an `NPC` link + picker
   (`map_edit/palette.rs:1377`). Use the drop-down to search/choose an NPC; the
   link shows the NPC icon + name.
2. Paint a tile: the NPC sprite renders and the tile hover names the spawn;
   Entity List gets a row with short caption `Name ×amount`, coordinate detail,
   and a tooltip with type/facing/respawn details (`map_edit/entity_list.rs`).
   Typing in Entity List filter narrows rows; clicking reveals the tile while
   preserving zoom if visible (`fb5_maps_entity_list...`).
3. Double-clicking the map marker opens the NPC record (with a chooser when a
   stack has several entries).
4. Friction: Entity List rows only centre/reveal the tile; Enter/click cannot
   open the NPC/item record from the list and there is no context menu (C19).
   The layer list is mouse-only (C4). Entity List is a blank box when the map
   has no entities or the filter matches nothing (C18).

### W3. Replace one frame of an NPC sheet from a PNG

1. Open a graphics library from the Project tree (e.g. `NPCs`), select an entry
   in the icon grid, then double-click or click `Open Sheet`. The frame-grid
   document uses a plain title (`Goat — NPC graphic`), frames are captioned by
   role (`Stand Down`, `Walk Down 1`, …), with an in-game preview and zoom/Fit
   controls.
2. Click one frame (or Ctrl/Shift-select several), click `Replace…`, choose a
   PNG/BMP. If dimensions match, the frame is rebuilt and applied immediately;
   otherwise a `Fit Image to Frame` modal offers `Scale`, `Crop`, `Pad`,
   `Cancel` and colour-key normalization runs automatically. The status message
   names the replaced frame, the preview/grid update, and Ctrl+Z restores exact
   bytes (`sheets.rs`).
3. Friction: the file dialog opens at the project root every time, and the Fit
   prompt has no image/result preview (C13). `Add Frame`/`Remove Frame` are
   always visible but disabled. If you switch to a map tab after editing, Ctrl+Z
   in the map says nothing to undo for the sheet edit because sheet edits live
   on the shared project undo stack, and the sheet tab itself is not marked
   dirty (C5). A project command in another tab also resets open map state
   (C1). Moving frames silently skips any frame whose bitmap fails to load
   (`gfx_sheet_doc.rs:1886-1894`, C13). Adding a new multi-frame sheet entry
   requires browsing 40–50 individual slot files with partial entries allowed
   (C8).

### W4. Rename an NPC and translate its dialog text into Dutch

1. In the Project tree expand NPCs, select the NPC, F2 / `Rename Key…`; the
   key rename is one project-wide undoable command rewriting records, maps and
   quest references (`tree.md`, `records_crud`). (If a map is open, rename
   also wipes its view/undo state: C1.)
2. Under Client Strings open `Dialog Texts` (or `UI Texts`). The document
   opens at line 1 with columns `ID`, `English`, `Dutch`, `Swedish`,
   `Portuguese`; header detail says e.g. `Dialog texts · 4 languages · 276
   texts`. Filter matches any language column or line number; select a Dutch
   cell, type, commit. Only `dat007` changes (English is untouched), the edit is
   one undoable step, and the full cell text is in the grid tooltip
   (`fb5_client_dialog_and_ui_texts_are_multilingual_language_columns`).
3. Friction: grouped language documents hide Add/Insert/Remove/Up/Down/Sort
   (`strings_doc.rs:984`), so new dialog/UI lines or language columns cannot be
   managed from the editor. Text outside Windows-1252 is accepted and saved but
   fails EDF export at build time; a `:` typed into a Word Filter cell splits
   into two words on save (C10). The filter has no clear button (only Esc).
   Credits and Credits Check work as designed (read-only value page generated
   from Credits with link back; tests `fb5_client_credits_check_*`).

### W5. Find every map that uses tile graphic N

1. From the Project tree open the map tile graphics library (`Map Tiles`
   gfx003, or wall/top/object library as appropriate), filter by entry/search
   record name, select the entry. The Used by panel lists clickable map links
   `Map Name (x,y)` for the first row-major occurrence of the graphic per map,
   including maps that only use it as their layer fill tile (`gfx_usage.rs:108`,
   `first_fill_cell`). Clicking opens the map centred on that tile.
2. Selecting a map-tile entry also previews it in game context with animation;
   Remove lists every referencing record and map before deleting.
3. Friction: the filter is substring-only, so `#5` also matches `#50`, `#51`,
   `#500`; Used by has no count/layer and only the first tile per map; there is
   no way from a tile in the map palette or map status strip to jump to its
   graphics entry/used-by list (C11/C12/C15). Removing a referenced graphic
   nevertheless tells the user references "become dangling and show in
   Problems", but no such Problems appear (C7).

### W6. Shrink a map after painting and clean up the result

1. Open Map Properties, change the Size width/height spins, click `Resize`.
   The button hint says "Resize map, keeping content; entities outside bounds
   are reported". There is no confirmation or preview when shrinking.
2. Probe: resizing a populated map to 1×1 kept 11,200 tile entries and 319
   entity records outside the new bounds. The status message mentions only
   clipped entities. Validation then reports `tile-off-map` for every outside
   tile and `*-off-map` for entities; painting/erasing/selecting are clamped to
   the new bounds, so the out-of-bounds tiles cannot be cleaned up except by
   undoing the resize (`app.rs:5646-5731`, `properties.rs:389-395`,
   `validate.rs:1487-1516`).
3. Friction: no crop-vs-extend choice, no "discard content outside" option, no
   confirmation count of tiles/entities to lose; after shrink Build is blocked
   by validation errors. This is C2.

### W7. Copy a map region with one layer hidden and paste it on another map

1. Press S/click Select, drag an isometric rectangle. The status strip shows
   `Selection W×H · Ctrl+C/X/V · Del`; preview overlay tracks the pointer after
   Ctrl+V (`map_select` tests and `fb4-maps-paste-preview`).
2. If an eye hides a layer (for example Ground to copy only Objects), Ctrl+C
   copies only visible layers (`map_edit/clipboard.rs:100-124`). The status says
   only `Copied N cells`. On paste into another map, hidden destination layers
   are also filtered out and the status reports placed/clipped cell counts only.
   Cut/delete likewise leave hidden layers untouched; there is no All Layers /
   Active Layer scope control despite the M7 plan.
3. Friction: the user cannot tell which layers will be copied/pasted or that
   hidden layer content is being omitted; the same applies to clipboard
   previews (C6). The minimap is also absent for navigating back (C3).

### W8. Operate the map editor with only the keyboard

1. Open a map and Tab around the document pane: the probe found only 2 Tab
   stops (viewport and one other) and the layer list was never focused. The
   layer list Canvas reports role Image with empty name, has no `focusable` or
   key handler (`map_edit/layers.rs:182-218`).
2. Press F6 to reach the right dock: it reaches the Ground palette Canvas
   (accessible role Image, name "Ground"), but Left/Right/Up/Down/Home/End/
   Enter/Space leave the selected graphic unchanged (no `on_key`, C4). Tool
   shortcuts B/E/G/I/S only work while the viewport has focus (`map_doc.rs:3031-3044`),
   so pressing E with the palette focused does nothing.
3. Open Brush shape via the toolbar: the modal has 25 toggle buttons with empty
   captions; the probe counted +25 buttons with empty accessible names. Only
   `Brush cell (dx, dy)` tooltips identify them; there is no Reset/Cancel, and
   toggles mutate the document immediately (`map_doc.rs:2029-2077`).
4. Friction: a keyboard or screen-reader user cannot choose a layer, choose a
   tile/spec, paint, select or configure a brush shape (C4). Sheet frame grid
   and client strings are substantially keyboard-operable by comparison.

## 3. Findings (ranked)

### C1 — Any project-wide command rebuilds open maps and destroys view, tool, brush, selection and undo history
- **Severity:** blocker · **Effort:** M
- **Problem:** `apply_project_effects` always calls `rebuild_open_documents`,
  which recreates every open map document from scratch. A user painting a map
  who renames a record, creates/deletes anything, updates schemas, or edits a
  graphics/sheet bitmap silently loses their pan/zoom, active layer, tool,
  custom brush shape, selection and the entire map undo stack; the map tab's
  dirty marker also resets to clean even though unsaved map changes remain.
- **Evidence:** `app.rs:3299-3400` rebuilds maps with no state/undo/dirty
  preservation; `app.rs:3713` calls it after every `execute_project_command`;
  throwaway probe: before `((109.2,70), zoom 125, layer objects, Eraser, 3×3
  shape, undo 1)` → after creating an item `((-882.5,1770), zoom 100, layer
  ground, Brush, 1×1 shape, undo 0, dirty=false)`. Sheet/graphics edits run
  through `execute_project_command` (`gfx_sheet_doc.rs:1358`,
  `gfx_picker.rs:1768,1820,1862`), so W3 triggers this.
- **Proposed fix:** Make `apply_project_effects` refresh maps in place
  (`refresh_map_after_change`/`refresh_map_document`) instead of recreating the
  `MapDocument`; if recreation is ever needed, preserve `camera`, `zoom`,
  `edit`, `selection`, `clipboard preview`, `undo`, `save_point`, `dirty` and
  pane focus. Add a regression test: paint+tools+zoom, perform each project
  command, assert identical map workspace/undo stack; also keep `Document.undo`
  for project-stack-backed documents or migrate graphics/sheet edits to
  per-document history.
- **Related:** content-tools.md P9, P14, §4 #22/#56; productive-tools.md §1
  principles 2, 13, checklist 34/56.

### C2 — Shrinking a map leaves uneditable tiles/entities outside the new bounds and floods Problems
- **Severity:** major · **Effort:** M
- **Problem:** `Resize` only rewrites the header width/height. Existing tile
  rows and entity records outside the new bounds remain in the project, cannot
  be edited because painting/erasing/selection clamp to the new bounds, and
  validation reports one `tile-off-map` error per tile. The status line only
  counts clipped entities; there is no confirmation or crop/discard option.
- **Evidence:** `app.rs:5646-5731` composes only `SetMapHeader` commands;
  `properties.rs:392` hint; `validate.rs:1487-1516` emits per-tile
  `tile-off-map`; probe on a populated map resized to 1×1 kept 11,200 tiles and
  319 entity records outside bounds. `Map Properties` size spins/button in
  `properties.rs:389-415`.
- **Proposed fix:** Make resize a dedicated command that either clips/drops
  out-of-bounds tiles and entities (with a summary count and one undo step),
  or offers Crop / Keep Hidden choice; validate that out-of-bounds feedback is
  shown in the Resize confirmation before applying, and keep the confirmation
  text counting tiles, specs and entities. Add tests for shrink with painted
  tiles and entities, and for undo restoring them.
- **Related:** content-tools.md P10, P11, §4 #44/#57; productive-tools.md §1
  principles 2, 3, checklist 44/46/56.

### C3 — The minimap is missing (regression from M7 D32)
- **Severity:** major · **Effort:** M
- **Problem:** The toggleable minimap with viewport rectangle and click-to-centre
  required by DESIGN D32/§6.5 and the M7 done criteria is absent from the map
  editor. There is no minimap toolbar button, dock, or file.
- **Evidence:** `git show --stat 8ba9ed9` deletes
  `crates/eostudio/src/map_edit/minimap.rs` (414 lines) in "Map editor: compact
  layout matching the reference design"; `crates/eostudio/src/map_edit/`
  contains no `minimap.rs`; toolbar button list `shell/toolbar.rs:35-56` has no
  minimap command; DESIGN.md:68,438-439 and M7.md:73 still require it.
- **Proposed fix:** Restore the minimap as a compact left-hand tab/panel in the
  map view (or a toggled overlay) with a viewport rectangle and click-to-centre
  preserving zoom/state, wired to the same `MapDocument` camera and
  `MapUsageIndex`-free simple layer/spec dot rendering; cover with a test
  checking toggle, viewport rectangle geometry and click centring.
- **Related:** content-tools.md P14, §4 #26; productive-tools.md §1 principle
  13; DESIGN.md D32, §6.5, M7.md:73.

### C4 — Core map editing (layers, tiles, tools, brush shape) is mouse-only and partly unlabelled
- **Severity:** major · **Effort:** M
- **Problem:** The layer list is a painted Canvas with no tab stop, no
  accessible name and no key handler; the tile/spec palettes are focusable but
  ignore arrow/Enter/Space keys; Select tool has no keyboard route; tool
  shortcuts only work while the viewport is focused. Opening the Brush Shape
  dialog gives 25 toggle buttons with empty accessible names (tooltip-only) and
  no reset/cancel, and the current brush shape/size is not shown on the
  toolbar or status bar.
- **Evidence:** `map_edit/layers.rs:182-218` (`Canvas::new()` no
  focusable/accessible/on_key); `map_edit/palette.rs:548-627, 770-830` (no
  `on_key`); `map_doc.rs:3031-3044` tool shortcuts viewport-only;
  `map_doc.rs:2057` `Button::new("")` + hint only. Probes: document pane had 2
  Tab stops and layer canvas was never focused; F6 reached palette ("Ground")
  but keys left selection unchanged; pressing E with palette focused kept Brush;
  Brush Shape added 25 buttons with empty accessible names (`role=Image
  name=""` for layer canvas). Existing `keys.rs` tests only cover record/quest/
  schema/strings and viewport focus.
- **Proposed fix:** Make the layer list a focusable list control with
  role/list item accessibility names/labels, Up/Down selection and Space/Enter
  eye toggle + arrow-key access; give palette Canvas a roving-focus current
  cell, arrow-key tile selection, Home/End/PageUp/Down, Enter/Space select and
  announce the selected tile/level in accessible value; expose brush shape as a
  checked toggle group with names (`Row 1 column 1` or offset labels), Add/Reset
  + Cancel; show current shape summary in the toolbar/status strip and show
  shortcuts in menu/help. Add keyboard-only map editing tests.
- **Related:** content-tools.md §4 #53/#55, P17; productive-tools.md §1
  principle 9, checklist 9/10/53/55, bevel a11y expectations.

### C5 — Graphics and sheet edits use one global project undo stack (no per-document history or dirty tab)
- **Severity:** major · **Effort:** S/M
- **Problem:** While record/map/string documents have per-document undo
  stacks, all `Gfx`/`GfxSheet` edits are pushed on `project_undo` via
  `execute_project_command`. Ctrl+Z in a graphics/sheet tab undoes the latest
  project command even if it came from a different graphics tab or record
  rename; Ctrl+Z in a map/record tab cannot undo the last sheet/graphics edit
  ("Nothing to undo"); closing/reopening a graphics document loses its history;
  the graphics/sheet tab never shows a dirty marker, only the window title does.
- **Evidence:** `app.rs:2198-2208` forces project stack for `DocKey::Gfx`,
  `GfxSheet`, `Schema`; `gfx_picker.rs:1768,1820,1862`;
  `gfx_sheet_doc.rs:1358`; `execute_project_command` only pushes
  `project_undo` (`app.rs:3235-3264`) and `apply_project_effects` never sets
  `document.dirty`; graphics/sheet documents are created with default dirty
  state (`app.rs:1873-1945`). Undo tests in `gfx_edit`/`sheets` only exercise
  focus in the tree/active doc, not cross-document undo.
- **Proposed fix:** Keep a per-document undo stack for the active graphics
  library/sheet document (or attach `SetGfxBitmap` commands to the owning
  document's stack while preserving project-refresh effects), mark that tab
  dirty and clear on save, and make Ctrl+Z act on the active document only.
  Add tests: edit two graphics tabs then undo in each; edit sheet then switch
  to map and verify map undo is independent and sheet history remains.
- **Related:** content-tools.md P9, §4 #56; productive-tools.md §1 principles
  2, 13, checklist 19/34/56.

### C6 — Clipboard silently omits hidden layers and has no All Layers / Active Layer scope
- **Severity:** major · **Effort:** S
- **Problem:** `selected_layers` copies/cuts/deletes only layers whose eye is
  visible. Pasting also filters out clipboard layers whose destination layer is
  hidden. Status messages only report `Copied N cells` / `Pasted N cells`; there
  is no indication which layers were copied or skipped and no explicit scope
  choice (the M7 plan mentioned all-layers or active-layer scope). Hiding a layer
  for decluttering can therefore silently leave content behind on Cut or omit
  it from a pasted region.
- **Evidence:** `map_edit/clipboard.rs:100-124` filters by
  `layers::is_visible`; `clipboard.rs:139,200` use it for copy/cut/delete;
  `clipboard.rs:612-619` filters paste layers by destination visibility;
  `clipboard.rs:469-481,630-638` report only cell counts; preview also hides
  invisible layers (`clipboard.rs:766`).
- **Proposed fix:** Add an explicit copy/paste scope (All Layers / Active
  Layer) in the Edit menu or status strip, defaulting to All Layers so
  visibility never loses data; when filtering visible layers is intentional,
  state it and list skipped layers in the status message (e.g. "Copied 240
  cells from 4 layers (Ground hidden — not copied)"); include layer count in
  status. Cover hidden-layer copy/cut/paste in tests.
- **Related:** content-tools.md P11, P14, §4 #22/#26; productive-tools.md §1
  principle 1, checklist 34/56.

### C7 — Removing a referenced graphic promises dangling references in Problems, but validation never checks graphics references
- **Severity:** major · **Effort:** M
- **Problem:** The Graphics Remove dialog says references become dangling and
  "show in Problems". In fact validation has no rule for missing/changed
  graphics resources (neither record fields like item/NPC/spell graphics nor
  map graphic tiles/fill tiles), so the item/map keeps pointing at a removed or
  replaced resource and appears blank with no warning anywhere.
- **Evidence:** `dialogs.rs:2107-2115` dialog copy; `crates/eostudio-core/src/validate.rs:240-251`
  calls only record/map/drop/orphan/help/quest validators; no `gfx` references
  in `validate.rs` (grep) and `docs/validation.md` code list has no graphics
  code. Existing test `m6_b_remove_dialog_lists_references_and_undoes` only
  asserts the removal removes bitmaps and keeps records; it never checks
  Problems.
- **Proposed fix:** Add a validation code (e.g. `missing-graphic`) that checks
  schema graphic roles and map layer/fill fields against the project gfx
  library, reports the owning record/map tile plus the missing graphic number
  in plain language, and either warn or block per policy; update the Remove
  dialog copy to match. Add a test removing a referenced graphic then asserting
  Problems contains the new code and clicking it jumps to the owner.
  Alternatively, if graphics are intentionally unchecked, change the dialog
  promise and document it.
- **Related:** content-tools.md P10, P11, §4 #7/#28/#44/#45; productive-tools.md
  §1 principles 10, 11, checklist 44.

### C8 — Adding a multi-frame sheet entry requires per-frame slot files and partial entries are accepted silently
- **Severity:** major · **Effort:** M/L
- **Problem:** The Add Entry dialog creates one slot per resource in the sheet.
  For an NPC sheet that is 40 slot rows, Armor/Shield 50, Weapons 100; each row
  needs a separate PNG/BMP browser pick (or 40 files dropped), with no sheet /
  strip import, frame-size/order configuration, or "new blank entry". The Add
  button enables as soon as any one slot is filled, so a partial NPC/armor sheet
  can be added with missing frame bitmaps and no warning; `sheet_frames` then
  shows only the present frames. The graphics library also cannot be told an
  entry is intentionally complete.
- **Evidence:** `dialogs.rs:1080-1094` (`gfx_entry_slots` uses
  `gfx_lib::entry_resources`, `gfx_lib.rs:378-397` returns `kind.stride()` =
  40/50/100 resources); `dialogs.rs:1746-1808` builds one row per slot and
  `dialogs.rs:1934-2022` labels `Entry id`/slots; `dialogs.rs:1998-1999`
  enables OK on `any_prepared`; `gfx_sheet_doc.rs:792` (`sheet_frames`) only
  emits present resources.
- **Proposed fix:** For sheet libraries provide a sheet import/add mode that
  accepts one image/strip or a folder of frames with explicit frame size/order
  (and a blank sheet template from the client's frame counts), validates all
  expected frames and sizes before adding, and warns/prevents partial entries;
  keep the slot list as an advanced per-frame override with per-slot status.
- **Related:** content-tools.md P11, P12, §4 #29/#32; productive-tools.md §1
  principle 3, checklist 29/33.

### C9 — Item equipment preview lacks the promised gender/skin/hair and walk/attack/sit controls; direction buttons show no active selection
- **Severity:** major · **Effort:** M
- **Problem:** The item record preview shows Inventory/Ground/Equipment panes
  and direction buttons, but the Equipment pane is always `CharacterAction::Stand`
  frame 0 with `Appearance::new(gender)` where gender comes from the item's
  `gender` attribute, defaulting to Female. There are no gender, skin, hair or
  action (walk/attack/sit) controls despite DESIGN §6.3 promising them for
  equipment previews. In NPC/item record previews and the graphics library
  preview, the four Direction buttons are ordinary push buttons with no
  selected/checked state, so the current direction is only inferred from the
  picture.
- **Evidence:** `editor/preview.rs:169-183` `ItemPreview` only has direction
  buttons; `preview.rs:738-865` builds item preview with no gender/skin/hair/
  action widgets; `preview.rs:483-513` uses `Appearance::new(gender)` and
  `CharacterAction::Stand, 0`; `preview.rs:1148-1151` derives gender from
  `project.item_gender(record)`. Direction buttons are plain `Button::new`
  in `preview.rs:649-669` (NPC), `807-831` (item), `gfx_doc.rs:453-485`
  (library, also `465`).
- **Proposed fix:** Add gender/skin/hair and action controls to `ItemPreview`
  (reusing the graphics preview/body skin data and `character_frame` timing),
  drive `item_character_preview_frame` with the selected action/frame/gender
  and appearance; make direction buttons a toggle group with checked state
  (and accessible names/selected state) in both record previews and graphics
  library; add tests that switching action/gender changes the rendered frame.
- **Related:** content-tools.md P1, §4 #8/#30; productive-tools.md §1
  principle 16, checklist 32; DESIGN §6.3.

### C10 — Client-string validation/authoring gaps: unencodable characters, Word Filter delimiter, no row/language management in grouped texts
- **Severity:** minor · **Effort:** M
- **Problem:** Editing EDF strings accepts any Unicode character, but export
  encodes Windows-1252 and will fail at build time rather than warning inline
  or in Problems. In Word Filter (`dat003`), typing the `:` delimiter into a
  word silently splits it into two words when re-formatted. Grouped Dialog/UI
  Texts documents hide Add/Insert/Remove/Up/Down and Sort (`editable` only
  Lines/List), so adding a new localized row or language column is not possible
  in the editor; editing only existing cells works.
- **Evidence:** `strings_doc.rs:982-1010` hides row controls for Group mode;
  `strings_doc.rs:1512` formats words with `format_list_words` (`:`
  used), colon splitting `strings_doc.rs:222,231`; `strings_doc.rs:1462-1565`
  builds cell commands with no character/delimiter validation;
  `eostudio-formats/src/edf.rs:129-138` calls `encode_cp1252` and returns
  `Err`; validation only checks EHF help encoding (`validate.rs:261-320`) and
  never EDF strings.
- **Proposed fix:** Validate on edit/commit that text in EDF tables is
  encodable in the table's codepage (reject or show inline error + Problems),
  reject the Word Filter delimiter in a word cell (or split intentionally with
  a clear notice), and expose Add/Remove row and language column management in
  grouped text documents (writing all language files in one undoable command,
  or disabling missing-language columns clearly). Add tests for invalid
  characters, colon input, and adding a row to a grouped table.
- **Related:** content-tools.md P3, P6, P10, §4 #13/#44; productive-tools.md
  §1 principles 3, 10, checklist 34/44/46.

### C11 — Go to and Find miss graphics libraries, client/quest targets and attribute/reference queries
- **Severity:** minor · **Effort:** M
- **Problem:** Ctrl+, "Go to anything" indexes only `project.tables` and maps;
  it cannot jump to a graphics library entry, client string table/help page,
  quest, schema, or action/setting. Find covers record fields, maps (name/
  signs/warps/spawns), client text, help and quests, but not graphics libraries
  or map tile graphic usage, and is substring-only with only scope checkboxes;
  there is no attribute search ("used by X", "missing reference", type/field
  value). The common tile-usage task depends on the graphics library's Used by
  panel instead of Find.
- **Evidence:** `shell/goto.rs:91-159` `build_entries` loops tables and maps
  only (`entries` skip client/help/gfx/quests); `shell/find.rs:440-503` scope
  checkboxes are Tables/Maps/Strings/Help and `search.rs:416-453` builds
  substring search; `search_map` (`search.rs:853-955`) searches name/signs/
  warps/spawns only, and no graphics search exists in `search.rs`.
- **Proposed fix:** Extend Go to entries to client documents, graphics
  libraries/entries (when opened by name), quests and schema documents, with
  category detail and recency when empty; add result categories/quick filters
  and an explicit "Find usages"/`missing:`/field-value query syntax or
  structured filter rows for references and graphics; link graphics entries in
  Find results and allow tile graphic numbers as searchable values.
- **Related:** content-tools.md P15, §4 #15/#16/#17; productive-tools.md §1
  principles 6, 9, checklist 12/13.

### C12 — Graphic tile palette has no tile identity hover, search, saved multi-tile stamps or transforms
- **Severity:** minor · **Effort:** M
- **Problem:** The dense tile palette is a single-tile picker only: clicking
  picks one graphic; tiles other than Blank have no hover id/name/tooltip, no
  filter box, no multi-tile rectangle selection, saved stamps, rotation or
  flipping (only a configurable 5×5 Brush shape pattern whose presets are not
  named/persisted as stamps). Finding a specific tile in a 1000-entry Ground or
  Objects library requires scrolling through unlabelled thumbnails.
- **Evidence:** `map_edit/palette.rs:498-648` builds the grid canvas with
  single-click `SelectGraphicTile`; hover hint only for `graphic == 0`
  (`palette.rs:563-578`); no `on_key`/filter; `map_doc.rs:2098-2101` sets
  brush presets only; `map_edit/tools.rs` has no named stamp persistence.
- **Proposed fix:** Add a palette filter (id/name), tile hover label/ID in the
  status/palette hint for all tiles, multi-tile rectangle selection with
  rotate/flip and reusable named stamps saved per project/user, plus a
  "show in graphics library" / "used by" link for the selected tile.
- **Related:** content-tools.md P2, P8, §4 #20/#21; productive-tools.md §1
  principles 6, 9.

### C13 — Sheet frame-grid editor polish and error handling
- **Severity:** minor · **Effort:** S
- **Problem:** `Add Frame`/`Remove Frame` are always visible but permanently
  disabled; the Replace/Export folder pickers always start at the project root
  instead of the last-used folder; the Fit Image dialog says only dimensions and
  offers Scale/Crop/Pad with no image or result preview; moving frames silently
  skips frames whose bitmap failed to load because `.ok()` drops the error.
- **Evidence:** `gfx_sheet_doc.rs:438-439` disables add/remove;
  `920-934` always adds both buttons; `1664-1666, 1693-1695, 1727-1729` set
  `initial_dir` to project root; `dialogs.rs:2185-2245` fit prompt has only a
  text Label; `gfx_sheet_doc.rs:1884-1894` loads frames with `.ok()`.
- **Proposed fix:** Remove/hide unsupported Add/Remove buttons or show one
  disabled explanation; remember the last open/export folder in settings;
  include a preview thumbnail (and fitted preview) in the Fit dialog; propagate
  frame load errors to the error dialog and abort the move instead of silently
  omitting frames.
- **Related:** content-tools.md P11, P14, P17, §4 #24/#32; productive-tools.md
  §1 principles 11, 13, checklist 24/32/57.

### C14 — Graphics Add/Replace dialogs expose raw resource IDs and bitmap jargon, and give no image preview
- **Severity:** minor · **Effort:** S
- **Problem:** Frame/row labels append raw internal resource numbers
  (`Stand Down (#6913)`), depth info shows `BI_RGB`/`BI_BITFIELDS`, and the Add/
  Replace dialogs have no thumbnail of the selected file or replacement result.
  The user must commit or read a compression acronym to know what is about to
  change.
- **Evidence:** `dialogs.rs:1591-1597` frame combo `format!("{name}
  (#{resource})")`; `dialogs.rs:1807` slot labels `format!("{} (#{})", ...)`;
  `dialogs.rs:1676-1687` `BI_RGB`/`BI_BITFIELDS`; `GfxReplaceDialog` and
  `GfxAddDialog` structs (`dialogs.rs:1520-1534, 1699-1720`) contain no image
  preview widget; warnings/preview only shown for existing Replace; Add shows
  file names only (`dialogs.rs:1988-1996`).
- **Proposed fix:** Use human labels (`Front stand`, `Facing down, frame 1`)
  and move resource ids to the row tooltip; replace compression jargon with
  plain "8-bit RGB"/"32-bit RGBA (library format)"; show a small preview of the
  chosen/changed frame and resulting colour-key/alpha conversion, with a
  before/after diff in Replace.
- **Related:** content-tools.md P2, P11, §4 #29/#57; productive-tools.md §1
  principles 5, 7, checklist 26/32/50.

### C15 — Graphics library details omit bitmap size/depth and Used by lacks a count
- **Severity:** polish · **Effort:** S
- **Problem:** The detail line gives name, entry id and frame/skin/icon count,
  but not pixel dimensions or bit depth, and the Used by heading does not say
  how many users there are. Users checking a bitmap before replacing or
  removing it must open Replace just to see its original size.
- **Evidence:** `gfx_doc.rs:1291-1336` builds `info_caption` from display name,
  kind, entry id and `summary` count only; `gfx_doc.rs:614,1764` sets caption
  `"Used by:"` with no count; tooltips show image + usage summary but no
  dimensions/depth (`gfx_doc.rs:115-129`).
- **Proposed fix:** Add `Width × Height · depth-bit · frames` for the selected
  entry to the info caption (from `source.size`/format), and change the Used by
  heading to `Used by (N):` (including map tiles and records); show dimensions
  in the rich tooltip too.
- **Related:** content-tools.md P2, §4 #27/#28; productive-tools.md §1
  principle 1, checklist 8.

### C16 — Entity stamp forms have range-label clutter again (regression of `maps.md` #5)
- **Severity:** polish · **Effort:** S
- **Problem:** Palette entity forms again render range labels (`0–64,008`,
  `0–252`) beside narrow 150 px controls (chest Amount/Refill, warp destination
  bounds), crowding the form and selectively shrinking spin boxes. The maps UX
  review recorded this as fixed, and the current tests explicitly assert the
  labels.
- **Evidence:** `map_edit/palette.rs:1172-1184,1240-1250` computes/adds
  `field_range_label` for every numeric stamp control; existing assertions in
  `map_edit.rs:2787` and `map_edit.rs:3126` expect `0–64,008` / `0–252`.
- **Proposed fix:** Keep range info in tooltips/help as done in record editors
  or make the range label opt-in only for short forms with ample width; remove
  the palette-only `Label::new(range)` and update the two assertions.
- **Related:** content-tools.md P6, §4 #6; productive-tools.md §1 principle 16,
  checklist 29; `docs/ux-review/maps.md` #5.

### C17 — Ambient sound is a raw numeric spin and music names are not editable in-app
- **Severity:** minor · **Effort:** S/M
- **Problem:** Map Properties gives music a named track picker, but Ambient
  Sound is a bare `0–64,008` spin with no sound names/picker and no indication
  that the value is a sound id beyond the schema help. Track names come only
  from hand-edited `music.toml`; a malformed file only logs to Output and
  silently shows "Track N", with no in-app way to name tracks. This conflicts
  with D30's "no raw ids anywhere in the map editor".
- **Evidence:** `crates/eostudio-core/presets/0.3.x/maps.toml:408-414`
  (`ambient_sound_id` int 0–64008); generic Int editor in
  `map_edit/properties.rs:680-710`; `properties.rs:37-105` `MusicNames`
  display-only parser; `app.rs:1457-1465` malformed `music.toml` is only
  `log_output`, no status/dialog; no other UI references `music.toml`.
- **Proposed fix:** Represent ambient sound with a named picker or at least
  `None · <name/id>` display and a searchable id list sourced from a
  project/user sound-name table if available; let users edit track names in a
  small manager writing `music.toml` canonically (undoable), and report parse
  errors in the status bar/Problems.
- **Related:** content-tools.md P2, P3, §4 #6/#57; productive-tools.md §1
  principles 3, 6, 10, checklist 26/30/50; DESIGN D30.

### C18 — Empty states: Entity List is blank and an empty Graphics library misreports a filter miss
- **Severity:** minor · **Effort:** S
- **Problem:** Entity List shows an empty tree with no "No entities on this
  map" or "No entities match the filter" message, so a legitimately empty map
  is indistinguishable from a failed load. A graphics library with no entries
  shows the detail "No entries match the filter" even when no filter is active;
  its Used by panel is hidden while the heading remains blank.
- **Evidence:** `map_edit/entity_list.rs:227-373` clears and rebuilds the tree
  with no placeholder/empty label; `gfx_doc.rs:1256-1279` uses the same string
  for any `selected == None`, including `entries.is_empty()` and empty filter;
  `gfx_doc.rs:1261-1263` leaves `used_by_heading` visible with
  `used_by_scroll/empty` hidden.
- **Proposed fix:** Add explicit Entity List empty labels and actions ("No
  entities in this map — choose a layer and paint one" / "No entities match
  <filter> — Esc clears the filter"); distinguish "This library has no entries
  yet" from "No entries match the filter" in graphics documents, and show an
  explicit no-selection message in Used by.
- **Related:** content-tools.md P17, §4 #57; productive-tools.md §1 principles
  14, 18, checklist 33/57; NN/g Empty States.

### C19 — Entity List rows do not open the referenced NPC/item and maps lack an inbound-reference view
- **Severity:** minor · **Effort:** S/M
- **Problem:** Entity List rows identify NPC/item/sign/warp spawns with names
  and icons, but click/Enter only centres the tile; there is no context menu or
  link to open the referenced NPC/item record from the list. Maps also have no
  inbound "referenced by" list (e.g. which maps warp here), unlike records' Your
  referenced-by panel, so bidirectional reference navigation is incomplete.
- **Evidence:** `app.rs:5487-5540` `map_entity_activate` only sets selection and
  calls `reveal_tile`; `map_edit/entity_list.rs` TreeView has no context menu or
  open-record action; `map_edit/properties.rs`/map docks expose no references
  panel; map activation double-click opens NPC/item via `map_doc.rs:975` only
  from the viewport.
- **Proposed fix:** Add Enter/F2/context-menu "Open NPC/Item/Sign record" and a
  link/icon click on Entity List rows that calls `open_record_ref_persistent`
  (keeping the map tab), and add a compact "Referenced by" section in Map
  Properties or a map dock listing incoming warps with map/tile links; include
  a keyboard route and test.
- **Related:** content-tools.md P2, P4, §4 #3/#4/#23; productive-tools.md §1
  principle 17, checklist 23/30.

## 4. Verification

- Existing app tests passed against clean bevel `bdc2069`:
  `map_edit` (20 passed, 1 ignored), `map_docks` (8), `map_select` (6),
  `gfx_edit` (10), `sheets` (7), `client_data` (19), `ux_maps` (4),
  `ux_records` (8), `ux_layout` (8), `ux_words` (4), `ux_tree` (9).
- Perf tests: `perf_open_map_tab` 38.9 ms debug for `hall_of_pain` (90×140,
  scene build 3.44 ms); `perf_busiest_map_release_timing` 0.60 ms scene build,
  4.40 ms CPU frame (227 fps) debug; throwaway largest-map probe `map_0107`
  stored 200×200 (201×201 tiles) opened in 16.5 ms debug with 0.30 ms scene
  build, and a 10-move 5×5 brush stroke took 20.6 ms with one undo step.
- Throwaway probes (deleted, not committed) confirmed C1, C2 and C4, and
  confirmed that a toolbar tool switch retains the brush shape and selection
  (`3×3` shape and selection survived a toolbar tool switch, but not a project
  command).
- No product code was changed. `git status` is clean except for this report.
