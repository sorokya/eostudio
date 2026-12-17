# UX review: Project tree, record lifecycle and graphics library management

Area: the Project dock (filter box, expand/collapse, icons, counts, sorting,
selection, keyboard navigation, context menus, tooltips), record lifecycle
flows (new / duplicate / rename display name and key / delete with references /
undo, id and key feedback), "Go to record or map" (Ctrl+,), graphics library
management in the browser (Add…, Replace…, Remove, Export…, drag-and-drop,
feedback, undo, removed-graphic references), and create/rename/delete flows for
client strings, help pages, quests and maps. Reviewed headlessly through the
real test project with `tests::ux_tree` at 1024×768 and 1920×1080; screenshots:
`ux-tree-1024-*.png` and `ux-tree-1920-*.png` in
`/tmp/claude-1000/s/063824200243/scratchpad`.

## Defects and outcomes

| # | Severity | Where | Defect | Outcome |
|---|---|---|---|---|
| 1 | bug | `shell/project_tree.rs`, tree rows and tooltips | Every record row appended a grey raw id (`Gold  #1`, `Shop  #1`, …), including classes, inns and skill masters, contradicting the owner's no-raw-ids rule. | Removed the grey `#id` suffix from every tree row. The locked id and key stay in the row tooltip (`ID: 1 · Key: gold`); filter matching still accepts the numeric id. |
| 2 | bug | `eostudio-core/src/map_model.rs`, `edit.rs`, `keys.rs`, `shell/project_tree.rs`, `shell/goto.rs`, `documents.rs`, `editor/gfx_picker.rs` | Maps with an empty header name rendered as `Unnamed map (map_0002)`. Duplicating an unnamed map/record or a source-named quest produced raw-key names (`map_0002 copy`, `item_0491 copy`, identical quest title). New/unnamed records, quests and help pages exposed raw keys/snake_case, and string/schema tree rows carried raw file codes (`Credits (dat001)`, `schema/items.toml`). | Plain fallback names everywhere: `map_display_name` gives `Unnamed map 2` for `map_0002`, `Unnamed map` otherwise; `plain_record_name` gives `Unnamed item 491` / `New quest copy` / humanised slugs; map/record/quest duplicates get plain copy names; quest duplicates also suffix a source `questname`; tree, tabs, Go to, tooltips and delete dialogs all use plain names. Tree captions drop `(key)` / `(dat001)` / raw schema paths (`Credits`, `Getting started`, `Items schema`). |
| 3 | rough | `shell/dock.rs` | The filter box looked like an unexplained empty white field: `Edit::hint` in bevel is only a tooltip and paints no placeholder, so the empty box had no visible hint. | Added a quiet grey caption `Filter records, maps and files` directly under the filter box (same text as the tooltip hint). Verified at both resolutions. |
| 4 | bug | `shell/project_tree.rs` | Expanding any big section (Items, 490 rows) rebuilt and cleared the whole `TreeView`; scroll position could jump, and expanding a second section reset the view. Rename help/string/schema nodes could not select/expand their section because `section_for_node_key` only knew record/map/quest/gfx. | Expanding a section now materialises its children in place through `expand_section` without clearing the tree, preserving selection, expansion and scroll. Right-click `Expand All`/`Collapse All` now act on the clicked section. `section_for_node_key` covers help, strings and schemas so new/renamed rows select and reveal. Measured debug expansion of Items (490 rows) 19–48 ms; filter `"wooden"` ~0.1–0.5 ms per keystroke. |
| 5 | bug | `app.rs`, `shell/project_tree.rs`, `editor/record.rs` callers | Editing a record's Name field (or a map's Name in Map Properties) updated the project and editor but left the tree caption and document tab title stale until another project command; Undo/Redo of that edit did not restore the tree caption or tab title, and the Scroll position could reset. | `execute_command` and document Undo/Redo now refresh the affected tree row in place (`refresh_record_row` / `refresh_map_row`: caption, lens, thumbnail) and update the panel title/window menu without rebuilding the tree. Verified live edit + undo at a scrolled tree position. |
| 6 | rough | `shell/project_tree.rs` context menus, `form_key` | Context menus mixed casing (`Expand all`, `Simulate combat…`), omitted ellipses on dialog-opening `New` for maps/quests/help, showed no shortcuts, ordered Delete before Rename, offered a dead `Copy Key` on Formulas, omitted `Git History` on strings/schemas/formulas, and F2 on a graphics library did nothing. `Ctrl+N` only worked on table rows. | Menus are Title Case, use `…` on dialog commands (`New Map…`, `New Quest…`, `New Help Page…`, `Delete…`, `Rename Key…`, `Rename Library…`, `Rename Help Page…`, `Simulate Combat…`, `Translate…`), show shortcuts (`Enter`, `Ctrl+N`, `F2`, `Del`), order Rename before Delete, only add `Copy Key` when a key exists, show `Git History` wherever a history path exists, and `Ctrl+N` works from records/maps/quests/help. F2 renames the selected record key, help page or graphics library; F2/Ctrl+N routing goes through the selected node. |
| 7 | rough | `editor/gfx_picker.rs`, `app.rs`, `gfx_doc.rs` | Every graphics Add/Replace/Remove/Undo closed and reopened the graphics document, resetting filter, selection and scroll to entry 1. Adding an entry did not select the new entry. Status messages used raw resource/file ids and `"bitmap(s)"`. | Graphics documents now reload in place (`gfx_doc::reload_document`), preserving filter, selected entry id and scroll band; Remove selects the nearest visible entry; Add clears a hiding filter and selects the new entry. Feedback uses plain pluralised wording (`Added 1 bitmap to Effects #23`, `Replaced bitmap in Item Icons #1`, `Removed … (1 bitmap)`, `Exported 1 bitmap from …`). Existing drop/Add/Replace/Remove/Export and undo tests pass; the fallback-icon test now accepts the preserved selection's immediate refresh. |
| 8 | rough | `shell/project_tree.rs` lifecycle status messages | New/Duplicate/Delete wrote raw table/key paths into the status bar (`Created items/item_0491`, `Deleted maps/map_0002`). | Status messages use plain display names (`Created Unnamed item 491`, `Duplicated as …`, `Deleted Unnamed map 2`, `Created quest New Quest`, `Created help page Getting started`), while key-rename messages keep the old/new keys because the key is the subject of that action. |
| 9 | bug | `app.rs` Undo routing | Immediately after New/Duplicate record/map/quest/help, focus is placed in the new document editor; Ctrl+Z/Edit > Undo saw the empty document stack and could not undo the creation. | Undo/Redo falls back to the project stack when the focused document has no own undo/redo history and the project's next command created that document (New/Duplicate record, map, quest, help). Normal document edits still undo on the document stack; the existing M5 focus-routing test passes. |
| 10 | rough | `shell/goto.rs` | Go to rows showed `Items · #1 · gold`: raw id and snake_case key in the picker's detail column. | Detail column shows only the plain category ("Items", "Maps"); matching still works by name, key and id. |
| 11 | polish | `documents.rs`, `shell/project_tree.rs` | Client string tabs repeated the raw file stem (`Credits (dat001)`); quest headers were already fixed by the map/quest review. | Client string titles show the friendly name (`Credits`); help titles/captions humanise the page name (`Getting started`) while keeping the file stem internally. |

## Checked, no defect found

- **Keyboard navigation:** Right expands, Down/Up move selection, Enter opens,
  F2 opens rename, Delete opens the delete confirmation, Ctrl+N creates,
  Ctrl+, opens Go to, Escape clears the filter; expansion/selection survive
  thumbnail swaps and filter changes.
- **Big categories:** Items (490) expands in ~20–50 ms in debug builds; filtering
  is O(rows) at ~0.1–0.5 ms per keystroke; icons/thumbnails load lazily without
  changing scroll or selection.
- **Record / map / quest / help / strings lifecycle:** New in every record
  category selects the new row and opens its editor; Duplicate, Rename Key (F2),
  Delete with reference links and Undo/Redo all work as one project step.
  Help New/Rename/Delete rewrites links; map Delete warns with warps; quest
  Delete lists quest refs; client string line Add/Remove/Insert/Move and Undo
  work in the document.
- **Graphics management:** Add/Replace/Remove/Export, drag-and-drop onto an
  entry (Replace) or empty space (Add), warning/error dialogs for malformed or
  oversized images, Remove reference links and dangling references in Problems,
  and undo/redo of bitmap snapshots (covered by `tests::gfx_edit` plus the
  selection/filter preservation checks in `tests::ux_tree`).
- **Dialogs owned by other workers:** Delete/Rename/New Map/New Quest/Add/
  Replace/Remove/Export layouts were not changed; the flows through them work.
  Existing dialog caption/validation content is unchanged.

## Additional findings folded into the work

- `gfx_doc::reload_document` keeps the selected entry; the existing fallback-icon
  test previously relied on reopening and dropping selection, so it now waits
  for the refreshed green thumbnail instead of asserting an empty cache.
- `m47_w1_problems_tree_tooltips_and_screenshots` still passes; its tree/table
  menu captions were updated to Title Case (`Expand All` / `Collapse All`).

## Verification

- `cargo xtask check` (log:
  `/tmp/claude-1000/s/063824200243/scratchpad/ux-tree-check.log`) — passed.
- `cargo run -q -p eostudio-cli -- roundtrip vanilla /home/sorokya/Projects/EO/eostudio/target/testdata/server`
  — 337/337 passed.
- Targeted tests added in `crates/eostudio/src/tests/ux_tree.rs` (module
  registered in `tests/mod.rs`):
  - `ux_tree_review_screenshots` (1024×768 and 1920×1080 screenshots)
  - `ux_tree_no_raw_ids_plain_captions_and_tooltips`
  - `ux_tree_unnamed_maps_and_records_use_plain_names`
  - `ux_tree_keyboard_scroll_filter_and_context_menus`
  - `ux_tree_lifecycle_new_duplicate_rename_delete_undo`
  - `ux_tree_goto_and_graphics_management`
- Existing regressions re-run: `tests::records_crud`, `tests::gfx_edit`,
  `tests::shell::project_tree_expands_filters_and_opens_record`,
  `tests::shell::m47_w1_problems_tree_tooltips_and_screenshots`,
  `tests::client_data::m6_a_help_page_new_rename_delete_links_and_dialog`,
  `tests::tooltips::f7a_*`, `tests::quests::polish1_quest_tree_shows_metadata_title_and_notes_tooltip`
  and `editor::record::tests::used_by_shows_quest_name_and_state` (expectations
  updated for plain quest captions and the tooltip identity line).
- Screenshots reviewed: `ux-tree-1024-tree/filter/item-menu/table-menu/goto/graphics.png`
  and `ux-tree-1920-*.png`; all text fits, menus show ellipses and shortcuts,
  and no raw ids/keys appear in tree captions or Go to details.

## Follow-ups (other areas / bevel)

- **bevel gap (not modified in this task):** `Edit` has no placeholder painting;
  its `hint` is tooltip-only. The tree filter therefore uses a visible caption
  under the box; other filter fields in the app (graphics browser filter, map
  Entity List filter, Go to's popup filter) still rely on tooltip hints. A
  bevel placeholder-paint change would let all filters show their hint inside
  the box.
- Context-menu shortcuts are display strings on bevel `MenuItem`s; the menu
  popup itself does not dispatch them. The same keys are handled by the tree's
  form key handler, so they work while the tree has focus.
- Client string tables are fixed client data files (`dat001`…`dat013`); line
  create/edit/delete is supported and tested. File-level create/rename/delete
  of EDF files was left out because the client only references those fixed
  table names.
- Record names that themselves contain `#` (for example the test project's
  `Shopkeeper #1` item data) are shown verbatim; only the synthetic id suffix
  was removed.
