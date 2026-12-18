# UX audit — shell and record editing (December 2026)

Scope: welcome screen, main window, menus/toolbar, project tree/filter, document tabs and
docking (preview tabs, MRU), command palette (Ctrl+P), Find, Problems, status bar, Settings,
record editors (items, NPCs, spells, classes, shops, inns, skill masters, drops incl.
"Simulate drops", talk), schema editor and schema-update dialog, quests (editor and graph),
formulas/stat curves, Git panels (changes, history, diff), undo/redo and keyboard navigation.
New Project, Import and Build/Targets dialogs are out of scope (being rebuilt).

Method: read `crates/eostudio/src/...`, ran the existing app tests, and drove the real test
project through throwaway probe tests (removed before committing; observations below cite
them as "probe"). No product code was changed. Existing app tests passed:
`cargo test -p eostudio --bin eostudio` → `319 passed; 0 failed; 30 ignored`.

## 1. Scorecard

Result values: **pass**, **partial**, **fail**, **n.a.** Evidence points to code, tests or a
probe observation. Existing review outcomes already recorded as fixed (for example raw key
removal from tree/Problems/Go to/tab titles, MRU tab close, grid Tab escape, reference-field
focus cues, accessible names in editors) were not re-reported unless a survivor or regression
was found.

### 1.1 `docs/research/productive-tools.md` §4 checklist

| # | Check | Result | Evidence |
|---|---|---|---|
| 1 | Window title/tab bar shows project and unsaved changes | partial | `app.rs:6158-6172` sets `EO Studio — <project> *` and tabs show a star, but the `*` stays after undo back to the save point while the tab clears (probe; S11). |
| 2 | Active document and active dock clearly distinguished | pass | bevel `DockHost` tab/active cues; `tests::shell::ux_shell_review_layouts_and_screenshots`, `tests::docks` selection checks. |
| 3 | Status bar short, primary left, contextual right, no colour noise | pass | `shell/status.rs:13-18`: Ready spring-left message, Problems count, Project name right; tests `shell::status::tests`. |
| 4 | Restore layout, dock sizes, documents, active tab, expansion, columns | pass | `settings.rs:26-79`, `app.rs:5888-5937`; `tests::docks::workspace_restores_tree_documents_active_and_panel_columns`, `dock_layout_persists_per_project_pin_sizes_tabs_and_map_docks`. |
| 5 | Reset Layout / Restore Defaults easy to find | pass | View > Reset Layout (`shell/menus.rs:182`) and Options > Reset layout with pending hint (`dialogs/settings.rs:153-166`); test `ux_import_build_targets_settings_copy_and_states`. |
| 6 | Docks resize, move, hide, maximize/reset; borders/splitters clear | pass | bevel DockHost resize/pin/float/auto-hide/regroup; map-dock state tests `tests::map_docks`; raised borders `tests::docks::fb5_pinned_dock_panels_have_classic_raised_borders_on_all_four_sides`. |
| 7 | Default layout fits 1024×768 without clipping/h-scroll | pass | `tests::ux_layout::ux_layout_review_screenshots`, `ux_layout_map_problems_message_column_and_tooltip`; default sizes `shell/dock.rs:46-52`. |
| 8 | Related fields/columns/controls sized to content | pass | Responsive layouts and stretched name columns (`tests::ux_layout::ux_layout_list_grids_stretch_names_and_right_align_numbers`, `ux_layout_record_forms_size_to_content_and_keep_help_adjacent`). |
| 9 | Every primary task keyboard-only | partial | Editor/tree/dialog paths work (`tests::keys`), but failing: palette/Ctrl+, Esc leaves focus on the closed picker (probe), grouped Problems places are context-menu-only (`shell/problems.rs:816-838`), and Edit menu commands are disabled outside maps (S9). |
| 10 | Focus always visible; Tab in visual order | pass | Dotted cues on Canvas/Viewport/Grid; `tests::keys::focus_cues_show_on_ref_fields_viewports_and_graphics_grid`; class/item/shop Tab-order assertions in `tests::keys::record_editor_tab_order_and_accessible_names`. |
| 11 | Tab/arrows escape grids/editors | pass | `tests::keys::start_and_grid_tab_leave_the_widget_and_stay_in_the_document`; bevel grid tests. |
| 12 | Single go-to-anything / command palette covering records, maps, files, actions, settings | fail | Split: Ctrl+P only commands + open/add actions (`shell/palette.rs:19-48`, `shell/commands.rs:824-904`); Ctrl+, only tables + maps (`shell/goto.rs:91-158`; probe: 1,164 entries, no quests/graphics/text/formulas/schemas). No settings search. |
| 13 | Palette shows recent when empty, scoped/grouped results, icons/details, create-new | fail | Empty palette lists all 55 commands flat, no recent/grouping (`commands.rs:824-904` probe); Go to lists all entries; record pickers have no create-new row (`editor/ref_field.rs:886-891, 916-923`). |
| 14 | Verb-based grouped names, no emojis, shortcuts shown | partial | Shared registry gives consistent verbs and right-aligned shortcuts (`commands.rs:976-993`), no emojis; flat ungrouped list, disabled state ignored (S6), some format captions carry `serv_*.epf` jargon. |
| 15 | Menus/tooltips/command lists show shortcuts; shortcut list in Help | partial | Menus/tooltips show shortcuts; F1 dialog has a core table (`shell/about.rs:130-147`) but omits F2/Delete/Alt+Down/F12/Ctrl+Space and Options has no shortcut; Ctrl+, is repurposed (scorecard #17). |
| 16 | Filter/search boxes: visible prompt, clear button, instant filtering, meaningful no-results | partial | Placeholders present (`shell/dock.rs:76-86`, `shell/find.rs:448-455`); instant filtering tested; no clear buttons anywhere, tree goes completely blank on no match (probe `root_count=0`), Find says "No results" even with every scope unchecked and Esc does not clear Find (probe). |
| 17 | Standard shortcut meanings kept | partial | Ctrl+S/Z/Y/C/V/F/P/F3/Esc/Enter work as expected; Ctrl+F always opens project Find (no in-document find), Ctrl+, opens Go to instead of Settings/Options, Ctrl+N is context-dependent. |
| 18 | Focus restored after dialogs/switch | fail | Palette and Go to Esc leave focus on the closed `PickList`; next Tab jumps to the Project filter (probe). Reference grid picker restores focus correctly; MRU switch focuses new doc (`tests::keys::ctrl_tab_switches_documents_from_inside_a_page_control`). |
| 19 | Tabs: short names, dirty marker, no close glyph on non-closable | pass | `documents.rs:157-187`, bevel close-glyph fix `a316b2a`; `tests::robustness::robustness_non_closable_welcome_and_start_tabs_have_no_close_glyph`. |
| 20 | Closing active tab returns to MRU tab | pass | bevel test `closing_a_document_activates_mru_then_neighbour_never_first_tab`; `tests::docks::fb4_closing_documents_activates_mru_and_keeps_non_active_tab`. |
| 21 | Ctrl+Tab / Ctrl+Shift+Tab MRU order | pass | `tests::keys::ctrl_tab_switches_documents_from_inside_a_page_control`; `tests::docks` MRU checks. |
| 22 | Side-by-side/split/move between groups/pinned documents | fail | Single document area in `app.rs:1760-2011`; no split, editor groups, document drag-between-groups or pinned-tab commands (S5). |
| 23 | Every reference link navigates and offers a way back | fail | Links open target in one action (`app.rs:4005-4058`), but records/quests have no back/forward history and preview links replace the origin preview; only map warps have history (`app.rs:339, 1014-1021`) (S5). |
| 24 | Inapplicable tabs/panels removed or explained | pass | Map toolbar buttons hidden for non-maps (`shell/toolbar.rs:250-265`); map docks hide/unhide (`tests::map_docks`); Git panel states no-repo with actions disabled + reasons (`shell/git_panel.rs:526-642`); inapplicable schema tabs dimmed with reason (`editor/record.rs:4297`). |
| 25 | Tool windows remember tab, columns, filter, scroll | partial | Problems/Find/Git column widths and Problems height persist (`app.rs:1476-1501`, `settings.rs:57-59`), map dock tab state persists (`tests::map_docks`); filters/queries/severity toggles/sort/scroll are not saved (`shell/project_tree.rs:608-633` clears filter). |
| 26 | Records referenced by icon + plain name, no raw IDs/keys/codes in primary surfaces | fail | Tree/tabs/Problems/Go to fixed, but reference picker detail shows raw keys (`editor/ref_field.rs:917-923`; probe `Peasant detail=Some("peasant")`) and quest picker labels are raw keys (`quest_0001`; probe; `ref_field.rs:1013-1022`) (S3). |
| 27 | Tree filter has visible prompt; keeps selection/expansion/scroll; plain names | partial | Placeholder `Filter…` (`dock.rs:76-86`), selection/expansion preserved on edits/filter restore (`tests::ux_tree::ux_tree_keyboard_scroll_filter_and_context_menus`), plain names fixed; filter clears on project load/reload, no no-results message (S12). |
| 28 | Tree/context menu consistency (case, ellipsis, shortcuts, ordering, applicability) | pass | `tests::ux_tree::ux_tree_keyboard_scroll_filter_and_context_menus`; Problems/Git/editor menus use Title Case and accelerators (`problems.rs:816-838`, `git_panel.rs:1368`). |
| 29 | Editors group by task, stable order, same field same place | pass | Schema-driven header/sections/tabs (`editor/record.rs:1539-1644`), record review layouts; schema field order honoured. |
| 30 | References use searchable picker with icons/names; create new target; broken ref fix | partial | Picker is searchable with icons/names and `(none)` clear (`editor/ref_field.rs:780-950`); broken refs show red text + Pick/Clear quick fixes (`ref_field.rs:250-260, 430-650`); no create-new target in pickers (S3). |
| 31 | Persistent panels commit immediately; OK/Cancel only modal | pass | Record editors commit on change (`app.rs:3073-3131`); Options applies on OK (`dialogs/settings.rs:230-267`); schema update applies chosen changes; no redundant Apply. |
| 32 | Editor previews/inline explanations for non-obvious fields | pass | Item/NPC/spell previews, class stat curve, drop odds and simulation, help strip/hints; `tests::ux_records::ux_fix1_record_previews_render_visible_art`, `fb5_all_record_preview_graphics_fit_their_viewports`. |
| 33 | New records/empty grids teach next step instead of zeroed blanks | partial | Add buttons exist and master-detail fields disable when no row is selected (`editor/record.rs:7110-7150`); new shop Trades/Crafts grids are blank with only Add/Remove/Up/Down and a zeroed new row (`editor/record.rs:2912-2928`; probe; S12). |
| 34 | Undo/Redo cover edits/creates/deletes/renames/strokes/pickers, one step | pass | `tests::records_crud::m5_a_rename_dialog_validates_rewrites_and_undoes_as_one_step`, `tests::npcs::record_editor_edits_npc_undo_redo_save_and_snapshot`, map edit undo tests, schema update composite command; typing coalesces (`edit.rs:3992-4020`). Caveats: dirty caption (S11), stale cross-doc captions (S4). |
| 35 | F2/Enter/Esc in-place rename; preserve scroll/selection | partial | F2 opens the modal Rename Key dialog (`shell/project_tree.rs:367-368`, `dialogs.rs:642-750`) rather than in-place rename; tree selection/scroll preserved after rename (`tests::ux_tree`). |
| 36 | Start page: New/Open/Import prominent, recognizable recent, missing handled | pass | `shell/welcome.rs:56-267`; `tests::shell::ux_shell_welcome_actions_missing_recent_remove_and_placeholder`, `tests::ux_layout::ux_layout_open_project_empty_state_and_centered_start_page`. |
| 37–42 | New project/import/export/build/target checks | n.a. | Out of scope (dialogs being rebuilt). |
| 43 | Problems: live results, severity/rule filters/grouping, counts, preview, jump, quick fixes | partial | Live debounce/incremental validation (`shell/problems.rs:490-636`), severity toggles, grouping, sortable list, counts, click/Enter jump; no rule/category filter, no preview content beyond jumping, no quick fixes (S8). |
| 44 | Every Problems message specific, plain-language, names a fix | partial | Dangling/missing refs and common messages resolve names (`display.rs:1098-1254`; `tests::ux_shell_problems_grouping_plain_messages_and_navigation`); many messages describe the problem only (e.g. "Warp leads off the map") and schema errors keep raw file path + field path (`schema_doc.rs:3880-3905`). |
| 45 | Duplicate diagnostics grouped with count and individually navigable | pass | Group key/count/places (`problems.rs:338-411`), tooltip lists places, `Go to Place` submenu; shell test above. Keyboard route missing (S8). |
| 46 | Field errors beside field, keep invalid value, focus first invalid | fail | Invalid grid cell/numeric text/schema detail input writes "Invalid value: …" to the status bar and re-reads/reverts the control instead of an inline error (`app.rs:4079-4095, 4168-4196`; `schema_doc.rs:1709-1738`); existing `tests::npcs` asserts the cell reverts (S10). |
| 47 | Simple forms disable OK until required; complex stay enabled and explain submit | pass | New Help/New Map/Rename Key validate live and disable OK; schema update Apply Selected disabled when nothing selected (`dialogs/schema_update.rs:255-272`); branch dialog validates (`git_panel.rs:1596`). |
| 48 | Warnings non-blocking, separate from errors; no empty required validation on blur | pass | Severity toggles/counts separate errors/warnings/info; unused/unreachable drops are Info; validation is debounced after edits. |
| 49 | Problems explicit empty state, clear/export/copy actions | fail | No empty label in `problems.rs:217-309`; `refresh_problems_view` simply sets 0 virtual rows (`problems.rs:721-738`). Probe with all severities off: 0 rows, no "No problems" text in the panel (only status bar/status panel). Copy exists in context menu; no Clear/Export (S8). |
| 50 | Raw technical details behind Details/Output; actionable/blameless message | pass | Raw code/path in row tooltips (`problems.rs:64-85`); Git errors plain + Details in Output (`git_panel.rs:741-795`); dialogs review M1/M2. |
| 51–54 | Long operations, progress, notifications | n.a. | Build/import progress and notifications are out of scope; Find/validation show slice/status feedback and are responsive. |
| 55 | Dialog titles match command; specific buttons; Esc/Enter; initial focus | pass | Dialogs review; `tests::keys::open_project_dialog_tab_sequence`; schema update title/preset focus (`dialogs/schema_update.rs:61,137`); unsaved dialog focus Save (`dialogs/unsaved.rs:92`). |
| 56 | Destructive actions separated from default; confirm only when serious | pass | Delete dialog Cancel default (`dialogs.rs:582-590`), unsaved dialog Save/Don't Save/Cancel, Reset layout left of OK/Cancel. |
| 57 | First run avoids forced tours/promotions; minimal setup; productive immediately | pass | Welcome has New/Open/Import + recent, no forced tour; empty shell panels hidden from Tab (`tests::keys::start_page_tab_order_reaches_actions_and_recent_projects`). |

### 1.2 `docs/research/content-tools.md` §4 checklist

| # | Check | Result | Evidence |
|---|---|---|---|
| 1 | References show icon/name, raw ids/keys confined to tooltips/Advanced | fail | Record fields/tree/references use names+icons; picker detail column shows raw keys and quest picker labels are raw keys (`editor/ref_field.rs:917-923, 1013-1022`; probe `quest_0001`) (S3). |
| 2 | Every reference chosen from searchable picker showing graphic/name, clearable without typing id | pass | `RefField`/grid app-edit opens `RecordPicker` with `(none)` row, search filter, icons (`editor/ref_field.rs:780-950`); `tests::records::ref_field_keyboard_pick_follow_undo_redo_save_and_snapshot`, `tests::npcs`. |
| 3 | Referenced record opens in one action and there is a way back | partial | Link/Enter opens target in one action (`app.rs:4005-4058`); no back/forward history for records/quests; preview link replaces origin (S5). |
| 4 | Every record shows "used by/referenced by" readable clickable links | partial | Record editors show grouped Referenced by links (`editor/record.rs:6301-6440`; `tests::associations`); quest documents have no used-by/referenced-by panel (only the record usage list/delete dialog include quest refs). |
| 5 | Bounds dependent on other fields update live | pass | Map-coordinate bounds follow chosen map (`tests::ux_records::ux_records_coordinate_ranges_follow_target_map`); Teleport cases; picker bounds exclude off-map (`workspace`). |
| 6 | Each field shows plain help and units, exact min/max where helpful | pass | Help strip/tooltips/encoding ranges/unit labels (`editor/record.rs:1317-1450`); schema-driven tooltips tests `tests::tooltips`. |
| 7 | Validation errors use plain record/field names + click-to-locate, never raw codes | partial | Problems categories/messages rewritten and tabular; invalid input errors are status-bar `Invalid value: …` (`app.rs:4087, 4193`); schema Problems keep raw file path and `(at fields.…)` (`schema_doc.rs:3880-3905`). |
| 8 | Record editor shows game-context preview without leaving screen | pass | Item paperdoll/ground, NPC sprite, spell effect, class stat curve, drop odds/simulation; `tests::ux_records::ux_fix1_record_previews_render_visible_art`, `tests::npcs` simulation test. |
| 9 | Deleting referenced record lists every reference, never cascades | pass | Delete dialog references with links (`dialogs.rs:435-596`); `tests::records_crud::m5_a_delete_dialog_lists_references_links_and_undoes`. |
| 10 | Renaming a key is one undoable project-wide operation updating records/maps/quests | pass | `tests::records_crud::m5_a_rename_dialog_validates_rewrites_and_undoes_as_one_step`; quest/map rename tests `tests::ux_tree`; key rename rebuilds open docs (`app.rs:3299-3375`). |
| 11 | Multi-row/cell select and copy/paste between records/list grids | fail | Grid selection is single cell/block but record grids expose no copy/paste/bulk command (`editor/record.rs:2639-2762`); Edit menu copy/paste is map-only (`app.rs:495-545`) (S13). |
| 12 | Same property edited across several records at once, mixed values | fail | No multi-record selection: one document per record (`documents.rs`, `app.rs:1760-2011`); property pane edits only active record; S13. |
| 13 | List rows added/removed/reordered/edited by keyboard with one undo per action | pass | Add/Remove/Up/Down buttons reachable after grid Tab (`tests::keys::record_editor_tab_order_and_accessible_names`); grid Enter/F2/arrows; each row command pushed once (`app.rs:3831-4003`). |
| 14 | Grids arrow nav without trapping Tab, resize/sort where useful, full tooltips on truncated cells | partial | Arrow nav + Tab exit tested (`tests::keys`); record grids do not wire header sorting or column-resize persistence and have no cell tooltips/ellipsis reveal (`editor/record.rs:2639-2762`, bevel Grid supports `on_header_click`/`on_column_resized`). |
| 15 | Single "go to anything" + project-wide full-text/reference search | fail | Ctrl+P/Ctrl+, split, shallow; Find is substring; S1/S2/S5. |
| 16 | Searches by attribute (missing reference, used by X, field value, type) | fail | Find has only text + match case/whole word (`shell/find.rs:448-495`); Go to matches name/key/id prefix (`shell/goto.rs:161-208`); no field/type/reference query language. |
| 17 | Results show friendly locations and open directly there | pass | `display.rs` find captions/tooltips; `shell/find.rs:940-1012` opens field/tile/line/quest state; `tests::find`. |
| 18 | Filter boxes have visible label/placeholder, clear button, consistent behaviour | partial | Placeholders present; no clear buttons; tree Esc clears (`project_tree.rs:1678-1684`) but Find Esc does not (probe); S12. |
| 19–26 | Map editor checks | n.a. | Map editor out of scope. |
| 27–32 | Sprite/graphics editor checks | n.a. | Graphics editor out of scope (record picker icon usage only). |
| 33–38 | Import checks | n.a. | Import out of scope. |
| 39–43 | Export/build checks | n.a. | Build/export dialogs out of scope. |
| 44 | Same validation rules live, on save, project-wide and in CI/CLI | pass | Core `validate` run by Problems live debounce, save, Project > Validate and CLI; tests in core/CLI and shell. |
| 45 | Problems groups by severity/category, names owner/target plainly, jumps to location | partial | Severity toggles, grouping, plain owner/target and click/Enter jump; no category/rule filter and no preview pane; grouped places only in context menu (S8). |
| 46 | Warnings/info separated from errors; quick fixes single undo | partial | Severity toggles/counts and Info unreachable-drop; no quick fixes in Problems (broken ref has pick/clear quick fixes in the field; schema enum removal refuses and lists users) (S8). |
| 47 | Automated cleanups/fixes preview changes and report what they cannot fix | partial | Schema update dialog lists changes with checkboxes/warnings and applies as one step (`dialogs/schema_update.rs`); enum removal blocks and lists users; no preview/cleanup in Problems. |
| 48 | Canonical text, one record per file, stable field order, line-level map diffs | pass | Canonical TOML/map row serialisers (DESIGN §4.1/§4.5); core round-trip tests; map rows one line per row. |
| 49 | Semantic diffs, per-record history, blame, branch/stage/commit without hiding raw git | partial | Semantic record/map/text diffs and per-record history (`git_diff_doc.rs`); branch/stage/commit; no blame, no raw diff/git view, and repository history opens only the first semantic change in a commit (`git_diff_doc.rs:320-377`) (S17). |
| 50 | Generated caches/local layout/session state kept out of repository | partial | User layout/settings live in OS config (`settings.rs`); `.eostudio/backup` is written inside the project (`project/mod.rs:69,304-307,1412-1416`) but `.gitignore` omits `.eostudio/` (`project/mod.rs:1880-1883`) and backups are never removed after the next commit (S16). |
| 51 | Merge conflicts detected in app with guidance; lock file merge driver/path | pass | Git panel conflict notice/disabled commit (`git_panel.rs:653-657`), lock repair prompt (`app.rs:1132-1146`), `eostudio-cli merge-ids`; tests `tests::watch`, `tests::robustness`, `tests::git`. |
| 52 | External changes reload without clobbering unsaved local edits | pass | `watch.rs` reload + Reload/Keep mine notice; `tests::watch`, `tests::robustness::robustness_external_malformed_unreadable_and_deleted_record_files`. |
| 53 | Tab order visual, inside active doc, focus rect every control incl ref fields, F6 panes | pass | `tests::keys` Tab order/F6/focus-cue tests; bevel focus rectangle tests. |
| 54 | Shortcuts discoverable in help/cheat sheet, tooltips, context menus; consistent | partial | F1 Help core table (`shell/about.rs:130-147`) and tooltips/menus; editor keys (F2, Delete, Alt+Down, F12, Ctrl+Space) are absent from Help; Options has no shortcut; Ctrl+, repurposed (S18/scorecard #15). |
| 55 | Every primary workflow without mouse; accessible names on inputs/grids/viewports | partial | Editors/tree/map accessible names fixed (`tests::keys`); palette, Go to and reference PickList popups report an empty accessible name in probes; grouped Problems places need right-click (S7/S8). |
| 56 | Switching documents/panels preserves view, selection, active layer, undo history | partial | Per-document undo and map/view state retained on tab switch (`tests::map_docks`, `tests::docks`); project-wide key/schema changes rebuild all open editors and reset record scroll/selection (`app.rs:3299-3375`); workspace reload does not restore filter/scroll/selection (S14). |
| 57 | Empty states, loading progress, errors plain-language; raw paths/keys in tooltips/Advanced | partial | Many wording/key fixes landed (U5–U35/words tour); remaining blank/placeholder states (`problems.rs`, `dialogs/settings.rs:29-45` probe `(No recent projects)`, new shop grids) and raw keys in reference pickers (S3/S8/S12). |

## 2. Task walkthroughs

### 2.1 "Find the NPC that drops item X and change the drop rate"

1. Ctrl+, → type the item name → Enter (or click the item in the Project tree). Opens the item
   in the preview tab. The right-hand Record panel has `Referenced by (N)`; drop-site rows read
   like `Ancient Wraith – Drop` (one row per owning NPC, no item context beyond the source
   field).
2. Open the NPC link. This follows in the preview tab, replacing the item tab, so there is no
   Back command to return to the item. If several NPCs drop the item, the References list is
   a flat scroll of links; there is no shortcut (`F3` is Find Next, not Find References) and
   tabbing to the links crosses the earlier header/form controls.
3. Select the `Drops` tab (PageControl arrows/Enter; Ctrl+Tab switches documents, not tabs).
   The drops grid shows Item, Minimum amount, Maximum amount, Rate (out of 64,000), Chance
   and Simulated. Locate X's row by eye; there is no filter or sort on the grid and no row
   highlighting when arriving from a reference.
4. F2/Enter the Rate cell, type the new rate in 1/64,000 units, Enter. One undo step; the
   `Total drop chance` summary and `Chance` update. `Simulate drops` runs 100,000 kills and
   fills the Simulated column and "Nothing: x%" summary; it is view-only and does not dirty
   the project (covered by `tests::npcs`).

Friction: rate entry requires 1/64,000 units even though the primary readout is percent;
there is no "edit as %" affordance, no grid filter for multi-drop NPCs, no Find References
shortcut, no Back after the preview replacement, and the reference caption doesn't say which
item row/drop index matched.

### 2.2 "Rename an item and see every reference"

1. Open item X, edit the `Name` field. The active tab title and tree row update live; typing
   coalesces into one undo step (`edit.rs:3992-4020`), and the item's own `Referenced by`
   list rebuilds on the next message (`app.rs:2424-2443`).
2. With the item and its dropping NPC open together, rename the item from `Borg Metal` to
   `Borg Metal Renamed`. Probe result: the NPC's Drops grid still displays `Borg Metal` after
   the edit and still shows `Borg Metal` after activating the NPC tab. Only reopening the
   NPC editor shows the new name. Same staleness exists for any open record/document holding
   a reference caption because only the active document's fields are refreshed
   (`app.rs:3122-3130, 2391-2405`).
3. Ctrl+, still contains the old name (one entry) and no entry for the new name because Go to
   entries are built once at project load (`shell/goto.rs:211-225`). Probe: after Add Shop,
   Go to entry count stayed 1,164.
4. F2 on the tree opens the modal Rename Key dialog (not an inline rename); key rename does
   rewrite references and rebuild open documents, but rebuilding resets record-editor scroll
   and selection (`app.rs:3299-3375`). Undo of the display-name edit clears the tab's dirty
   marker but leaves the window caption ` *` (probe; S11).

Friction: "see every reference" works in the target's References list, but live updates in
other open documents and Go to are missing; key rename is modal and resets views.

### 2.3 "Add a shop selling 3 items"

1. Ctrl+P → type `add shop` → Enter (`tests::shell::command_palette_filters_fuzzy_and_runs_add_shop`
   uses this path). A new shop record is created immediately and opened; no name/behaviour id
   prompt. The shop is one untabbed panel with Record header, Trades and Crafts grids.
2. Probe on a new shop: Trades has 0 rows, Crafts has 0 rows; the only text near them is an
   `Ingredients of (no row selected)` label; the visible buttons are Add/Remove/Up/Down for
   each grid. There is no "No trades yet — Add an item to sell" empty state and no hint that
   a new row starts with zeroed Item/Buy price/Sell price/Maximum amount until a cell is
   edited (the field help explains 0 means hidden/blocked only in the help strip/tooltip).
3. Repeat three times: focus Trades grid → Tab to Add → Space → select the new row → F2/Enter
   on Item → picker → type the item name → Enter; then edit Buy price, Sell price and (for
   the buy amount box) Maximum amount, whose default 0 blocks buying in the window despite
   the row looking ready. No row can be duplicated, copied or pasted to make the next trade.
4. Name/behaviour id are in the header: default empty name and id 0; the behaviour id help
   says stay starting at 1, but nothing pre-fills or warns when it collides with another
   shop until validation.

Friction: zeroed new row with non-obvious max-amount default, no empty-state guidance, no
row copy/paste, and three items mean three full Add + picker + three numeric edits with no
bulk shortcut.

### 2.4 "Open a specific quest/graphic/client file from one search box, then get back"

1. Ctrl+P, type a quest title (e.g. `Pjedro's Son`) → no result; Ctrl+, type the same → no
   result. Probe: Go to contains 1,164 entries: 8 classes, 6 inns, 490 items, 282 maps,
   302 NPCs, 41 shops, 4 skill masters, 31 spells; it has no quests (36), graphics (25),
   client files (44), Formulas or schemas. Those are only reachable from the tree or specific
   palette "Open …" commands, one kind at a time.
2. Open a quest from the tree; Ctrl+F searches text and can jump to a line, but there are no
   attribute queries (e.g. missing references/used by). Clicking a Find result previews the
   quest and moves focus to its line.
3. Getting back to the previous record requires reopening it from the tree or Go to; there is
   no Back/Forward for record/quest navigation. Ctrl+P or Ctrl+, → Esc leaves focus on the
   closed picker and the next Tab jumps to the Project filter (probe).

Friction: two half-search boxes, incomplete coverage, stale Go to entries, no history.

### 2.5 "Diagnose and fix a validation problem from the Problems panel"

1. Open the bottom Problems tab. Severity toggle buttons show counts, rows are grouped by
   category/location/message, and `Category` names are plain. However there is no rule/category
   filter, and grouped rows (e.g. map off-bound findings) navigate to their first place only
   on Enter/double-click; other places require right-click → Go to Place (probe/code).
2. Activate a row: it opens/previews the record or map at the field/tile/line. There is no
   quick fix in Problems to jump to the fix or apply a safe repair; the goal is to find the
   field yourself and edit it. After fixing, debounced validation updates the list and counts.
3. Turn all three severity toggles off (or have a project with no problems): the list is
   completely blank — no "No problems" message, no explanation that filters are hiding
   results, no Clear filters action (probe: 0 rows, no explanatory label in the panel; only
   the status bar/panel says `No problems`).
4. Enter an invalid value in a grid cell: the cell snaps back to the old value and the only
   message is `Invalid value: \`abc\` is not a whole number` in the status bar (existing
   `tests::npcs` test asserts the revert); no inline error remains beside the cell and the
   typed text is lost.

Friction: blank empty state, mouse-only place navigation for groups, no quick fixes, and
field-level errors are remote and destructive of input.

### 2.6 "Rename a schema field / update a schema from the preset and keep backups safe"

1. Open `Open Items Schema` from Ctrl+P (or the tree). The Fields grid sizes columns to content
   and the detail pane edits role/bounds/help; Add Field/Remove etc. are reachable by Tab
   (fixed U4). Sample Record shows live re-encoding; destructive removals confirm and keep a
   backup.
2. Changing a field that records use validates values first and refuses with a failure dialog
   linking affected records; undo is one project step on the project stack and open documents
   rebuild. Renaming/changing schema fields rebuilds every open record editor, resetting its
   scroll and selection (only active tab caption is preserved; `app.rs:3299-3375`).
3. Open Project > Update Schemas from Preset…: grouped table/category changes with checkboxes,
   warnings marked "alters or removes existing data", preset combo focused, Apply Selected
   disabled with no selection, responsive dialog (S1/S2 fixed). Changes apply as one composite
   undo step; status/log message names changed tables and counts.
4. After removing a field with stored values, the backup is written inside the project at
   `.eostudio/backup/...` and the status says it is "kept until the next commit"
   (`schema_doc.rs:1463`). Probe/code: project `.gitignore` contains only `.DS_Store`,
   `Thumbs.db`, `*.swp`, `*~` (`project/mod.rs:1880-1883`); `.eostudio` is not ignored and no
   code deletes the backup after a commit, so Git reports untracked backup files.

Friction: view/selection reset on schema/refactor rebuilds; backup directory not ignored or
cleaned; otherwise the dialog and live sample feedback match the research well.

## 3. Findings (ranked)

### S1 — "Go to anything" is two incomplete, shallow pickers
- **Severity:** major · **Effort:** M
- **Problem:** Ctrl+P only searches commands/actions plus "Open <file-type>" commands; it does
  not search records, maps, settings or individual settings. Ctrl+, ("Go to…") only lists
  record tables and maps (1,164 entries in the test project) and excludes quests (36),
  graphics files (25), client strings/help files (44), Formulas and schemas. Neither searches
  field values/attributes (only name/key/id substring for Go to; substring for Find). Users
  must remember which of three surfaces (Ctrl+P, Ctrl+,, Ctrl+F) covers their target, and none
  shows recent items when empty, category grouping, or scoped prefixes.
- **Evidence:** `shell/commands.rs:824-904` (palette specs only fixed commands, import/export,
  add/open record kinds), `shell/goto.rs:91-158` (tables + maps only), `shell/find.rs` (text
  options only), `shell/palette.rs:30-32` (empty filter shows all specs), probe `goto kinds =
  {"classes":8,"inns":6,"items":490,"maps":282,"npcs":302,"shops":41,"skill_masters":4,"spells":31}`,
  `goto has quest=false gfx=false text=false formula=false schema=false`.
- **Fix:** Make one picker the complete index with scope prefixes/categories (`>` commands,
  record tables, maps, quests, files, formulas/schemas, and `/` or a settings filter over
  Options controls), show recent items when empty, and keep `Go to` (or Ctrl+,) as an alias
  that shares the same entry model. Add attribute/reference search to Find (or the picker)
  for "missing reference", "used by X", field/type filters, reusing `RefIndex`/`SearchJob`.
- **Principle:** productive-tools §1.6 recognition over recall, §1.9 keyboard-first, §1.18
  speed, §2.4 command palettes/search, checklist 12–16; content-tools P15 search as core
  tool, checklist 15–16.

### S2 — Go to entries stay stale after records are created, renamed or deleted
- **Severity:** major · **Effort:** S
- **Problem:** `goto_state.entries` is built once when a project loads and never rebuilt or
  patched on edits or project commands. After an item display-name rename the old name is
  still listed and the new name is absent; a newly added shop is absent; a deleted record
  remains listed (and a renamed key entry holds the stale key). Probe: count 1,164 before and
  after both rename and Add Shop; old-name matches 1→1, new-name matches 0; filter for the
  new name returned 0 rows.
- **Evidence:** `shell/goto.rs:211-225` (only call site of `goto_project_loaded` in
  `app.rs:1524`), `app.rs:3122-3130`/`3406-3755` (no goto refresh), probe output above.
- **Fix:** Rebuild or incrementally patch `goto_state.entries` whenever project revision
  changes (on rename/edit/add/delete/undo/redo and project load), keeping the filter/selection
  behaviour; add a regression test that renames, adds and deletes and then checks Go to.
- **Principle:** productive-tools §1.6 recognition over recall, §1.1 show system state
  continuously, checklist 12–13, 18; content-tools P15/P17, checklist 15/17.

### S3 — Reference pickers expose raw keys and cannot create a missing target
- **Severity:** major · **Effort:** S/M
- **Problem:** Every reference picker row shows the record's snake_case key in a dimmed
  detail column (e.g. `Peasant detail=Some("peasant")`), violating the "no keys in primary
  surfaces" rule; the quest branch of the picker uses the raw key as the *label*
  (`quest_0001`), not the quest display name. Pickers only list existing records plus
  `(none)`: there is no "New item…/Create <type>…" action, so choosing a missing target
  means cancelling, creating it elsewhere in the tree, and coming back.
- **Evidence:** `editor/ref_field.rs:916-923` (`detail = Some(record.key.as_str().to_owned())`),
  `1013-1022` (`name: key.as_str().to_owned()` for quests), `886-891` entries start with
  `(none)` only, `1035-1045` picker widget; probe opened item class picker (`Peasant` /
  `detail=Some("peasant")`) and quest NPC behaviour picker (`quest_0001` /
  `detail=Some("quest_0001")`).
- **Fix:** Use `display::record_name`/`display::quest_name`/`display::map_name` for every
  picker label; replace the dimmed key column with context the user needs (category/id for
  disambiguation, or nothing); add a trailing "Create new <type>…" action in pickers that
  can create records (and wire its undo/refresh path). Add regression coverage for picker
  labels/details rejecting snake_case keys.
- **Principle:** content-tools P2 show real things never raw identifiers, P3 references are
  picked not typed, checklist 1/30; productive-tools §1.7 speak the user's language, §1.6
  recognition over recall, checklist 13/26/30.

### S4 — Renaming a record leaves stale names in other open documents
- **Severity:** major · **Effort:** M
- **Problem:** Editing a record's display Name refreshes only the active document's fields
  and the target's references list; other open documents that reference the record keep the
  old display name in grids and reference fields, even after switching to that tab. Probe:
  with an item (`Borg Metal`) and its dropping NPC open, renaming the item to
  `Borg Metal Renamed` left the NPC Drops grid cell `Borg Metal`; activating the NPC document
  still showed `Borg Metal`.
- **Evidence:** `app.rs:3122-3130` (`execute_command` refreshes commands/caption/tree, not
  other docs), `app.rs:2391-2405` (`refresh_fields_for_doc` only the target document),
  `app.rs:470, 2424-2443` (`refresh_live_references` only rebuilds reference panels/quests),
  probe output `drops cell ... -> "Borg Metal"`, `after activating NPC doc cell = "Borg Metal"`.
- **Fix:** After any project edit that changes a display name (or on revision change), refresh
  open reference fields/grid ref cells and picker rows in all open documents (or invalidate
  them by revision and repaint on activation); keep scroll/selection intact. Add a regression
  test with two open documents and a reference rename.
- **Principle:** content-tools P1 show results immediately, P4 references navigable/current,
  P14 navigation must not leave stale context, checklist 1/4/8; productive-tools §1.1 show
  system state continuously, §1.7 speak the user's language, checklist 26/32.

### S5 — Multi-document navigation loses context: no record/quest history, no split or pinned documents
- **Severity:** major · **Effort:** L
- **Problem:** Reference links and single-click tree/Go to/Find opens use one preview tab that
  is replaced by the next preview (`reserve_preview_tab` removes the prior clean preview), so
  following A → B → C discards A with no Back/Forward command outside the map viewer. There is
  also only one document area: no side-by-side/split documents, no moving a tab to another
  group, and no pinned tabs; comparing an item with its drop owner means repeated tab
  switching and losing the origin chain.
- **Evidence:** `app.rs:4005-4058` (`open_record_ref` always preview), `app.rs:1729-1743`
  (`reserve_preview_tab` removes existing preview), map-only history `app.rs:339, 1014-1021`
  and `map_edit/history.rs`; single document host `shell/dock.rs:44-67`, `app.rs:1760-2011`;
  no split/pin commands in `shell/commands.rs:154-211`; Menu Bar Edit/View/Window in
  `shell/menus.rs:141-226` have no Back/Forward.
- **Fix:** Add shared navigation history for record/quest/text/map opens with Back/Forward
  commands (Alt+Left/Alt+Right) that remember the prior document and focused field, and keep
  map warp history in the same stack or coordinate it; when following a reference from a
  preview, keep the origin in history rather than silently dropping it. Add editor groups
  (split active document area, move tab between groups), pinned tabs and workspace restore of
  groups. Start with history (M) and split/pin (L) as separate milestones if needed.
- **Principle:** productive-tools §1.17 make multi-document work fluid, §1.13 preserve
  context, §2.5 tabs/docking, checklist 22–23; content-tools P4/P14, checklist 3/24/56.

### S6 — Command palette presents unavailable commands as enabled and runs no-op stubs
- **Severity:** major · **Effort:** S/M
- **Problem:** `palette_specs` copies `CommandSpec.enabled` defaults and `pick_rows` never
  reads `enabled`, so every command looks and behaves available regardless of state. With no
  project open the palette lists 55 rows (33 marked disabled internally) and choosing `Save`
  does nothing (status stays "Ready"); in a record editor, choosing `Cut` from the palette
  runs the handler and shows `Cut is not available yet`. The palette is also a flat ungrouped
  list and includes its own `Command Palette…` entry.
- **Evidence:** `shell/commands.rs:976-993` (ignores `spec.enabled`), `shell/commands.rs:824-904`
  (no live state), `shell/palette.rs:19-48, 60-70`; probe `no-project palette rows = 55`,
  `disabled specs = 33`, `status after picking first 'save' = Some("Ready")`,
  `palette 'cut' matches = ["Cut", ...] enabled=[false, ...]`,
  `status after palette Cut in record editor = Some("Cut is not available yet")`.
- **Fix:** Compute live enabled state for palette commands from the same logic as menus (and
  hide or grey rows with a plain disabled reason; do not invoke disabled actions). Remove the
  palette's own command or mark it; group entries under short category headings or accept
  scope prefixes (see S1). Make picking a disabled/no-op action never reach a stub message.
- **Principle:** productive-tools §1.9 keyboard-first speed, §1.8 consistency, §2.4 command
  palettes, checklist 9/12–14/17; content-tools P17 tool as product, checklist 54–55.

### S7 — Esc from Command Palette/Go to strands focus on the closed picker; pickers are unnamed
- **Severity:** major · **Effort:** S
- **Problem:** Closing Ctrl+P or Ctrl+, with Esc leaves `ui.focused()` on the hidden `PickList`
  (the next Tab then lands on the Project tree filter rather than the control the user came
  from). The popup also has an empty accessible name ("PickList (unnamed)" in the probe), as
  does the reference picker popup; only the reference picker restores the prior focus
  correctly.
- **Evidence:** `shell/palette.rs:71-73` and `shell/goto.rs:287-289` only set `open=false` /
  leave picker focus; probe `before GoTo focus = Edit: Filter records, maps and files`, `after
  GoTo Esc focus = PickList (unnamed)`, `after palette Esc focus = PickList (unnamed)`, `after
  Tab focus = Edit: Filter records...`; `shell/commands.rs:963-973`, `shell/goto.rs:61-70`
  `PickList::new()` without accessible name.
- **Fix:** Store the focused widget when a popup opens and restore it on cancel/close (both
  palette and Go to; use the same path the reference picker uses). Give each `PickList` an
  accessible name (e.g. "Command palette", "Go to record or map", "Choose a record") that
  includes its placeholder text; add keyboard tests for Esc → focus restored and accessible
  names.
- **Principle:** productive-tools §1.9 keyboard-first, §1.1 visible focus/state, checklist
  9/18; content-tools P17 / checklist 53–55.

### S8 — Problems has no complete loop: blank empty state, no quick fixes, mouse-only grouped places
- **Severity:** major · **Effort:** M
- **Problem:** With no problems (or all severity toggles off) the Problems panel is a blank
  list; there is no "No problems" message or "filters hiding results" explanation, no Clear
  filters action, no category/rule filter, and no preview pane. Quick fixes are absent:
  grouped problems only jump to the first place on Enter/double-click; other places are
  reachable only by right-click → Go to Place. Copy message exists only in the context menu;
  there is no export. The sort by Category uses the raw code comparator rather than the
  displayed category text (`problems.rs:428-435`).
- **Evidence:** `shell/problems.rs:217-309` (no empty label), `problems.rs:721-738`
  (`set_virtual_rows(view.len())` with zero rows), `problems.rs:816-838` (context menu places
  only), `problems.rs:412-434`; probe all severities off: `problems rows = 0`, no
  "No problems" label in panel (only `status.rs:29-46` status panel); shell empty state
  review `tests::shell::ux_shell_problems_grouping_plain_messages_and_navigation` covers
  grouping/plain messages but not an empty panel.
- **Fix:** Overlay an empty-state label inside the list when `view.is_empty()` ("No problems"
  when `all.is_empty()`, else "No problems match the filters" + Clear filters link); add a
  keyboard-accessible place chooser/expander for grouped rows (or make Enter open the first
  place and a keyboard shortcut open the place menu), a rule/category filter, and a one-click
  quick-fix action for problems that have a safe single-undo fix (broken ref clear/pick, raw
  number conversion, unreachable-drop reorder hints) with preview in the field. Sort
  Category/Location/Message by displayed text.
- **Principle:** productive-tools §2.3 Problems complete loop, §2.6 empty states, §1.10
  local actionable errors, §1.11 lightest feedback, checklist 43–49; content-tools P10
  continuous actionable validation, P17, checklist 45–47.

### S9 — Edit menu Cut/Copy/Paste/Delete are map-only and advertise "not available yet"
- **Severity:** major · **Effort:** S/M
- **Problem:** Outside map selection, the Edit menu's Cut/Copy/Paste/Delete are disabled
  because `set_map_selection_commands` derives all five from map selection/clipboard; the
  handlers only implement map selection and print "Cut/Copy/Paste/Delete is not available
  yet" otherwise. In record text fields, quest/help/script memos and grids, standard Ctrl+C/V
  works inside bevel widgets, but the menu commands are disabled and the palette runs the
  stub. Delete/Select None also stay disabled in list grids/text editors.
- **Evidence:** `app.rs:495-545` (map-only handlers + stub status), `app.rs:6137-6140` and
  `shell/menus.rs:498-521` (menu enabled states are map-only), probe palette Cut status
  `Cut is not available yet`; bevel Edit/Memo implement Ctrl+C/V locally
  (`../bevel/.../edit.rs:741-753`, `memo.rs:2851-2858`).
- **Fix:** Route Edit menu commands through the focused widget first (bevel `copy`/`cut`/
  `paste`/`select_all`/`delete` commands or a Ui helper) and fall back to map/grid handlers
  only when focus is in the map/grid; compute menu enabled states from the focused widget
  capability. Remove the "not available yet" wording; add tests for Edit menu on a record
  text field, a grid cell and a quest memo.
- **Principle:** productive-tools §1.8 consistency/platform conventions, §2.4 shortcut
  meanings, checklist 9/17; content-tools P17, checklist 53/55.

### S10 — Invalid field/grid values are rejected in the status bar and discarded
- **Severity:** major · **Effort:** M
- **Problem:** Typing a non-number into a grid cell (or schema detail value) leaves the cell
  in edit mode only until Enter; on failure the editor re-reads the old value, discarding
  what was typed, and the only feedback is a status-bar message ("Invalid value: `abc` is not
  a whole number"). There is no inline error at the field, no focus on the first invalid
  field, and errors from `Command::validate` can surface as raw `Invalid value: {error}`.
  Schema detail edits similarly write a status line and refresh the document.
- **Evidence:** `app.rs:4079-4090` (`IntText` error → status + refresh_field), `app.rs:4168-4196`
  (`EditorMsg::Cell` parse error → status + refresh_grid), `app.rs:3096-3103`
  (`Invalid value: {error}`), `schema_doc.rs:1709-1738`; existing test
  `tests::npcs::record_editor_edits_npc_undo_redo_save_and_snapshot` asserts invalid grid input
  reverts the cell and status contains "Invalid value" and "whole number".
- **Fix:** Keep the editor/input text open on validation failure, paint an inline error
  marker/red border with the reason beside the cell/field (and in a tooltip), select the
  invalid text, and only apply after valid input; for out-of-range values offer the valid
  range in the same inline message. Put raw schema/command errors in Output/tooltip, not in
  the primary message. Add tests for keeping input, inline error visibility and focus on the
  first invalid field.
- **Principle:** productive-tools §1.3 prevent errors, §1.10 errors local/specific/
  actionable, §2.3 validation timing, checklist 46/47/50; content-tools P10, checklist 7/46.

### S11 — Dirty title marker and close prompt stay dirty after undo back to the save point
- **Severity:** minor · **Effort:** S/M
- **Problem:** Document dirty is computed from the undo save point, but `Project::is_dirty()`
  tracks dirty file keys and reverting a command still marks those files dirty. After editing
  a record and pressing Ctrl+Z back to the save point, the tab star clears and the menu says
  "Undid edit", yet the window caption still reads `EO Studio — <project> *`, Close Project
  still prompts that there are unsaved changes, and Save is still meaningful. (Probe: caption
  `... *`, doc dirty false, project dirty true after undo.) Undoing a newly created/deleted
  record can similarly leave project-dirty state.
- **Evidence:** `app.rs:6158-6172` (`sync_caption` uses `project.is_dirty()`),
  `eostudio-core/src/project/mod.rs:530-531`; `app.rs:2278-2373` document undo updates only
  `document.dirty`; `app.rs:735-758` unsaved prompts use `Project::is_dirty`; probe output
  `after undo: caption = Some("EO Studio — A4 Test Project *"), doc dirty = Some(false),
  project dirty = true, status = Some("Undid edit")`.
- **Fix:** Track a project-level clean/save point (or pending command stack) and clear the
  window dirty marker and unsaved prompt when the last applied change is undone/reverted to
  the saved state (matching file content hash after revert); keep per-document save points
  consistent. Add a regression test: edit → caption `*` → Ctrl+Z → caption clean and Close
  Project no prompt; redo → dirty again.
- **Principle:** productive-tools §1.1 show system state continuously, checklist 1, 13, 34;
  content-tools P9 undo, checklist 56.

### S12 — Filter boxes lack clear controls and consistent no-results/empty states
- **Severity:** minor · **Effort:** S
- **Problem:** Search/filter boxes have placeholders but no visible clear button; Escape clears
  the Project tree filter (`project_tree.rs:1678-1684`) but not the Find query (probe: query
  stayed `gold`). Filtering the tree to no matches leaves a completely blank tree with no
  "No matches" message or clear-filter link (probe `root_count=0`); unchecking all Find
  scopes still says "No results" rather than "No scopes selected" (`find.rs:811-835, 412-434`).
  Other empty surfaces are inconsistent: Options' recent list still shows a selectable-looking
  `(No recent projects)` row (`dialogs/settings.rs:29-45`; probe) and a new shop's
  Trades/Crafts grids are blank with no "No trades yet" guidance (probe; `editor/record.rs:2912-2928`).
- **Evidence:** `shell/dock.rs:76-86`, `shell/find.rs:448-503`, `shell/find.rs:811-835`,
  `shell/find.rs:412-434`, `shell/project_tree.rs:797-905, 1678-1684`, `dialogs/settings.rs:29-45`,
  `editor/record.rs:2912-2928`; probes: tree `root_count=0`, Find all-scopes-off status
  `"No results"`, Find query after Esc `"gold"`, Options recent item `"(No recent projects)"`,
  new shop grid labels only `"Ingredients of (no row selected)"`.
- **Fix:** Add a small clear (×) affordance to every filter/search Edit (or a shared helper),
  wire Esc consistently (clear query in Find; Esc on empty query closes panel), show an
  inline "No matches" state with Clear in the tree, distinguish "No scopes selected" from
  "No results" in Find, replace the Options placeholder row with the welcome-style empty
  message, and give empty record grids a one-line "No trades yet — Add an item" hint next to
  Add. Use placeholders that name the scope (e.g. `Filter records, maps and files` in the
  tree).
- **Principle:** productive-tools §1.14 first-run/empty states, §2.4 filter boxes, §4.2 16,
  §4.6 49; content-tools P17, checklist 11/18/57.

### S13 — No bulk editing across records or grid rows
- **Severity:** minor · **Effort:** L
- **Problem:** There is no way to select multiple records in the tree/project views and edit
  a shared property (with mixed-value indication), and list grids expose only single-cell/
  row editing with no copy/paste/duplicate/delete of multiple rows. Repeating a price/rate
  change across many items, drops or trades means editing each record/grid cell one by one;
  a shop selling several items cannot copy a row to duplicate one.
- **Evidence:** `editor/record.rs:2639-2762` (list grids wire edit/app-edit/context-menu only;
  no multi-row clipboard), `app.rs:495-545` (clipboard map-only), `app.rs:1760-2011` (one
  document per record, no multi-record inspector); bevel `Grid` exposes single cell/selection
  (`../bevel/.../grid.rs:752-765`) but app has no bulk command wrapping it.
- **Fix:** Add grid row multi-selection with copy/paste/duplicate/delete as one undo step and
  keyboard support (Shift+arrows, Ctrl+C/V, Delete), starting with the shared list-grid
  component so drops, trades, crafts, talk and skill lists all gain it. For multi-record
  editing, add a table/multi-select view or tree multi-selection with a mixed-value property
  panel (Unity-Inspector style) that applies an edit as one project-wide command.
- **Principle:** content-tools P8 bulk editing first-class, checklist 11–12; productive-tools
  §2.6 property sheets (mixed values), §1.2 undo/per-action step.

### S14 — Workspace restore is partial; project-wide refactors reset open editor state
- **Severity:** minor · **Effort:** M
- **Problem:** Per-project workspace saves only persistent open documents, active document and
  expanded tree sections (`ProjectWorkspace`); panel filters/queries (`Filter…`, Find query,
  Problems severity toggles/sort, Git message), selection/scroll positions and active tool
  panel per bottom group are lost on reopen. Run-time project commands that rebuild documents
  (key rename, schema change) rebuild every open record editor and map document, preserving
  only the active record tab caption; record scroll/selection and map selection/active layer/
  entity filter reset.
- **Evidence:** `settings.rs:26-37` (workspace fields), `settings.rs:17-79` (only columns/
  height/tabs persisted), `project_tree.rs:608-633` (load clears filter), `app.rs:5916-5937`
  (restore only opens documents and activates one), `app.rs:3299-3375` (rebuild removes and
  rebuilds panels; map rebuild passes only `view_state`), `tests::docks::workspace_restores_tree_documents_active_and_panel_columns`.
- **Fix:** Persist panel-local state alongside layout (tree filter + selection, Find query/
  options, Problems toggles/sort, Git draft message, per-document scroll/caret/active tab) and
  restore it after documents open; avoid tearing down documents on schema/key updates by
  refreshing schemas/widgets/ref captions in place (or snapshot/restore view state, scroll and
  selection around the rebuild). Keep destructive cleanup explicit.
- **Principle:** productive-tools §1.13 preserve context, §2.5 workspace state, checklist 4,
  25; content-tools P14 navigation must not destroy working state, checklist 56.

### S15 — Formulas "Reset to default" resets the formula, not the sample Values it sits under
- **Severity:** minor · **Effort:** S
- **Problem:** The `Reset to default` button is laid out beneath the `Variables (edit sample
  values)` grid, but it sends `ResetDefault`, which rewrites the selected formula's expression
  (`SetFormula`) to its default; the edited sample input values are untouched. A user who
  edits sample inputs and clicks the button under that grid loses formula edits instead, and
  there is no button to reset the sample inputs. The parse error label is also only 24 px tall
  and says "Parse error: …" (jargon).
- **Evidence:** `formula_doc.rs:182-187` (button built/labelled), `242-249` (positioned at
  `vars_x, reset_y` below variables grid), `444-456` (VariableEdited only updates sample
  inputs; no reset), `411-443` (ResetDefault resets formula expression), `129-138` (error label
  height 24).
- **Fix:** Move/rename the control to `Reset formula to default` next to the expression editor
  (with tooltip naming the selected formula), and add a separate `Reset sample values` button
  under the Variables grid; reword parse errors as plain sentences and let the label size to
  its content.
- **Principle:** productive-tools §1.7 speak the user's language, §1.8 consistency, §2.6
  editors; content-tools P17 / checklist 57.

### S16 — Schema backups live inside the project as un-ignored, never-cleaned files
- **Severity:** minor · **Effort:** S
- **Problem:** Removing a schema field with stored values writes a backup under
  `.eostudio/backup/...` inside the project, and status/help says it is "kept until the next
  commit." The generated `.gitignore` does not contain `.eostudio/`, and no code deletes the
  backup after the next commit, so Git (and the Git panel/CLI) sees untracked backup files
  containing removed content; users can accidentally commit them or carry stale copies
  forever.
- **Evidence:** `project/mod.rs:69` (`BACKUP_DIR`), `304-307`, `1412-1416` (save writes
  backups), `schema_doc.rs:1463` ("kept until the next commit"), `project/mod.rs:1880-1883`
  (`project_gitignore` has no `.eostudio`), no cleanup mentions outside tests.
- **Fix:** Add `.eostudio/` (or `.eostudio/backup/`) to `project_gitignore()` and offer a
  migration for existing projects; clean/purge backups after the next successful commit (or
  on project open when commit no longer matches) and report the path in Output. Add a test
  that a new project ignores `.eostudio/` and a removed-field backup is cleaned after commit.
- **Principle:** content-tools P11 never discard silently/report changes, P12/§3 generated
  state out of VCS, checklist 50; productive-tools §1.1 show state.

### S17 — Git history/diff misses blame, raw-diff escape hatch, and multi-file commit browsing
- **Severity:** minor · **Effort:** M
- **Problem:** History is a flat commit list whose only action (double-click/Enter) opens one
  semantic diff: for repository history it opens only the *first* changed file in the commit
  and has no file list for the rest; for a root commit it compares the commit to the current
  working tree instead of an empty tree. There is no blame view, no raw text diff/git output
  toggle or "open in external git" escape hatch, and no per-commit change list. (The panel's
  working-tree status, staging, branch and commit flows are otherwise solid.)
- **Evidence:** `git_diff_doc.rs:224-317` (history list columns Commit/Summary/Author/Date,
  only `HistoryActivate`), `320-377` (`open_commit_diff` opens first semantic file; root
  commit uses `(Some(commit), None)` → working tree), `shell/git_panel.rs` (stage/unstage/
  branch/commit; no blame/raw diff command), `shell/menus.rs:204-216`.
- **Fix:** Add a commit-detail/document view listing every changed file grouped by table with
  selectable semantic diff plus a Raw diff toggle (and an "Open in Git" / copy command path);
  make root commits compare against the empty tree; add blame per record/file (using `gix`
  blame or shell git blame with a reasonable fallback) and a per-line blame view in client
  text/quest/schema docs. Keep raw git output available in Output for power users.
- **Principle:** content-tools P4 bidirectional references, P11 report what changed, P17
  tool as product, checklist 49; productive-tools §1.5 progressive disclosure, §1.9
  keyboard/quick access.

### S18 — Help/settings discoverability polish: missing editor shortcuts and no Settings shortcut
- **Severity:** polish · **Effort:** S
- **Problem:** F1 Help lists core shortcuts but omits the shortcuts users need inside editors
  (F2 rename/rename state, Delete, Alt+Down picker, F12 go-to-definition/state, Ctrl+Space
  completion, Ctrl+, context), and the Tools > Options command has no shortcut while Ctrl+,
  (the common Settings shortcut on Windows/VS Code) opens Go to. Table rename (F2) opens a
  modal Rename Key dialog rather than inline F2 rename of the display name, so users who
  expect F2 = rename the record name get a key editor.
- **Evidence:** `shell/about.rs:130-147` (shortcut list), `shell/commands.rs:718-724`
  (Options no shortcut), `shell/commands.rs:424-434` (Go to = Ctrl+,), `shell/project_tree.rs:367-368`
  (F2 → KeyRename), `dialogs.rs:642-750` (modal Rename Key); keys tests cover F6/Ctrl+Tab but
  no Help-sheet completeness test.
- **Fix:** Extend the F1 shortcut table from the same registry with an Editor section and make
  the dialog scrollable if needed; give Options a conventional shortcut if acceptable (or
  document Ctrl+, explicitly and keep it consistent); consider an inline F2 rename for a
  record's Name (with key rename still available as "Rename Key…") or label the dialog
  clearly as "Rename Key". Add a test that every registered `Shortcut` appears in Help or a
  documented tooltip.
- **Principle:** productive-tools §1.8 platform conventions, §1.9 discoverable shortcuts,
  §2.4 shortcut cheat sheet, checklist 15/17; content-tools P17, checklist 54.

## 4. Follow-ups (out of scope, not reported as findings)

- The out-of-scope New Project, Import, Build/Targets dialogs were not audited; the Welcome
  page and shell integration around them were.
- Map editing, graphics/image editing, and import/export/build progress were outside scope.
- Throwaway probe tests were deleted before commit; no product code was changed. Existing app
  tests: `cargo test -p eostudio --bin eostudio` → 319 passed, 0 failed, 30 ignored.
