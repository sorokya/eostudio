# Record editing: UX audit

**How I checked:** I read the source only. No build, no tests, no running app, no file changes.
- **CONFIRMED** means I traced the code path. Nothing was reproduced in the running app.
- **LIKELY** means part of the path or its effect is unchecked. The finding says which part.

**Paths:** `app.rs`, `editor/…` and `dialogs/…` are under `crates/eostudio/src/`. `core/…` is `crates/eostudio-core/src/`. `bevel/…` is `../bevel/crates/bevel/src/`. `~` marks an approximate line.

**The December plan:**
- S3 (reference pickers) is incomplete; see finding 4.
- S9 and S13 (grid clipboard) work for rows copied inside the app. The gaps are in findings 2, 6 and 11.

## Findings, most important first

### 1. Ctrl+S saves the old value while you are still typing
- **Bug, high, S/M, CONFIRMED** (the silent loss on exit is LIKELY)
- **Experience:** Type a number in a spin box or grid cell and press Ctrl+S. The app says "Project saved", but the file has the old value. The project then counts as clean, so exiting may not warn.
- **Evidence:** Menu shortcuts run before the focused control (app.rs:328; bevel/keyboard.rs ~188–205). `save_project` never commits the focused editor (app.rs:1844). Spin boxes commit on Enter, arrows or blur (bevel/widgets/spin.rs:603), and grid cells do the same (bevel/widgets/grid.rs:1298). Existing Ctrl+S tests commit first, so they miss this.
- **Fix:** Add a "commit focused editor" call in bevel. Run it before save, build, export, undo, close and exit, and stop the action if the value is invalid.

### 2. Delete while editing a grid cell can delete the whole row
- **Bug, high, S, CONFIRMED**
- **Experience:** Press F2 in a drops cell, move the caret, press Delete to remove one character: the row disappears. The open cell editor can then commit its text into the row that moved up.
- **Evidence:** Plain Delete is not a text-local key (bevel/keyboard.rs ~633). The cell editor declines Delete when nothing is selected (bevel/widgets/grid.rs:1471; edit.rs ~805). The handler then deletes the rows (app.rs:4522–4553). `set_cells` does not end editing (bevel/widgets/grid.rs:565). The strings grid falls through the same way (app.rs ~4577).
- **Fix:** Treat plain Delete as text-local in bevel while a text editor is active. Refuse row commands while `editing()`.

### 3. Undo runs in the wrong order after a bulk edit
- **Bug, high, M, CONFIRMED**
- **Experience:** Change a value 10→20 in a tab, bulk edit it to 50, then press Ctrl+Z twice in that tab. It ends at 20, not 10.
- **Evidence:** The tab's own stack always goes first, and the project stack is used only when that is empty (app.rs:2505–2525, 2553). Bulk edits go on the project stack (dialogs/bulk_edit.rs ~1180). Reverting writes the old value without checking the current one (core/edit.rs:948).
- **Fix:** Give both stacks one shared sequence number and undo the newest step that touches the active document.

### 4. Reference pickers can't create a record and still show raw keys (S3 incomplete)
- **Missing, high, M, CONFIRMED**
- **Experience:** If the item you want doesn't exist, you must cancel, create it in the tree, return, find the row and pick again. Every row shows its raw key, and quests are listed only by key.
- **Evidence:** The detail column is always the key (editor/ref_field.rs ~945, ~1000), and quest names are the key (~1036–1047). The plan did the framed field only.
- **Fix:** Add a "Create "<typed text>"…" row that creates, names and assigns the record, then returns focus to the same cell. Show useful detail instead of keys (type, level, price), use quest titles, and add an extra detail only for duplicate names.

### 5. Grids can't be filled quickly from the keyboard
- **Missing, high, M, CONFIRMED**
- **Experience:** Tab leaves the grid, Enter commits but stays in place, and Down on the last row adds nothing. After Add, focus stays on the button and the item picker doesn't open. Ten drops take many mouse trips.
- **Evidence:** bevel/widgets/grid.rs:1509–1518 (`tabs: false`), 2125–2220; app.rs:5307–5364 (selects the row but never focuses the grid).
- **Fix:** Add an entry mode to the bevel grid: Tab and Shift+Tab move between cells, and Enter moves on. Tab past the last cell, or Down on the last row, adds a row. Add should focus the new row and open its picker. Keep Ctrl+Tab or Esc then Tab as the way out.

### 6. Pasting from a spreadsheet doesn't work
- **Missing, high, M/L, CONFIRMED**
- **Experience:** Pasting several rows from a spreadsheet puts all the text in one cell. Number cells show an error, reference cells say "This cell is read-only", and an empty grid does nothing. You also can't copy one cell's value to another cell, because Copy takes the whole row.
- **Evidence:** app.rs:4283–4315 (single-cell fallback), 4522–4540 (Copy is row-based), 8341 (`parse_cell_value` rejects references).
- **Fix:** Parse tab-separated text into cells from the selected cell, adding rows as needed. Match reference names to records, and list unmatched or ambiguous names in one small dialog. Apply it as one undo step.

### 7. Bulk-changing a type leaves its linked reference wrong
- **Bug, high, S, CONFIRMED**
- **Experience:** Bulk-change NPC Type and the linked shop, inn or similar reference isn't adjusted. It can point at the wrong table.
- **Evidence:** Single edits add `polymorphic_dependent_changes` (app.rs:3863–3885). Bulk edit sends only plain `SetValue` commands (dialogs/bulk_edit.rs ~1112–1150).
- **Fix:** Build both paths through one shared core function.

### 8. A new shop can't be attached to an NPC from the shop
- **Missing, high, M, CONFIRMED**
- **Experience:** After building a shop you must open the NPC, change its Type, then pick the shop. "Hosted by" on the shop is display only. Inns and skill masters work the same way.
- **Evidence:** editor/associations.rs `reference_groups`; editor/record.rs:6424 (links only).
- **Fix:** Add "Attach to NPC…" beside Hosted by. It sets Type and reference in one undo step. Drive it from the polymorphic reference map in the schema, and warn before replacing an existing link.

### 9. Some imported NPCs have no Drops or Talk tab, and none can be added
- **Bug, high, S/M, CONFIRMED** (how many NPCs are affected depends on the source data)
- **Experience:** If the imported files had no drops row for an NPC, its editor has no Drops tab and no way to create one. New NPCs do get both.
- **Evidence:** The Vanilla importer attaches records only for rows in the file (`crates/eostudio-formats/src/vanilla.rs`:752, 812). The editor skips empty attached tables (editor/record.rs ~4118–4132). `default_attached_records` is only called when creating a record (core/edit.rs:1450).
- **Fix:** Always show the tab when the schema says it applies, and create the attached record on the first edit.

### 10. The Delete key can do nothing in text and number fields
- **Bug, medium, S** (shares a fix with 2), **CONFIRMED**
- **Experience:** Tab into a field, press Home, then Delete. Nothing happens.
- **Evidence:** Tabbing in selects all and enables Edit > Delete. Moving the caret doesn't refresh the command, so the shortcut is swallowed and the edit declined (bevel/menu.rs:187, 1214; bevel/widgets/edit.rs ~805; app.rs:4522, ~4586).
- **Fix:** Same as finding 2.

### 11. Row buttons act on one row, and there is no Duplicate
- **Rough edge, medium, M, CONFIRMED**
- **Experience:** Select five rows and press Remove or Up: only the first is affected, though the Delete key removes all five. After pasting several rows only the first is selected. There is no Duplicate row and no move shortcut.
- **Evidence:** app.rs:5366–5480 vs 4172; app.rs:4270; buttons in editor/record.rs:2841–2946.
- **Fix:** Make every row command use the whole selection and keep it selected. Add Ctrl+D, Alt+Up/Down and Insert.

### 12. An invalid value in a master-detail form can block saving with no visible cause
- **Bug, medium, S/M, CONFIRMED**
- **Experience:** Type a bad value for one skill in a skill master, then select another skill. The typed text is gone but the error remains, so Save is refused and can't take you to the field.
- **Evidence:** editor/record.rs:7601–7655 (errors aren't remapped), 8193–8228 (`focus_first_invalid`); app.rs:3977 (`block_save_if_invalid`).
- **Fix:** Key errors by full row path. Reselect that row when jumping to the error, and restore the typed text.

### 13. Returning to a tab loses your place
- **Rough edge, medium, S/M, CONFIRMED**
- **Experience:** Switch to another tab to check something and come back: focus is on the first field, not the drops cell you were editing.
- **Evidence:** Tab clicks and Ctrl+Tab call `focus_document` (app.rs:694–722; `cycle_document` 1435), which always calls `focus_first_field` (app.rs:2422; editor/record.rs:7980).
- **Fix:** Remember the focused control, grid cell and scroll position per document. Use the first field only on first open.

### 14. Undo doesn't show what it changed
- **Rough edge, medium, S/M, CONFIRMED**
- **Experience:** The status bar says only "Undid edit". If the change was on another page of the record, you see nothing happen.
- **Evidence:** app.rs ~2728–2733; labels already exist (`undo_redo_labels`, app.rs:8034).
- **Fix:** Say what was undone ("Undid Rate change on Goblin"), then open that page and select the field or cell. Also start a new undo step when focus leaves a field; record editors never call `seal()` (core/edit.rs:4202).

### 15. Renaming a key can make a later undo restore a broken reference
- **Bug, medium, M, CONFIRMED**
- **Experience:** Point an NPC at item A, change it to B, rename A's key, then undo the reference change. The field points at a key that no longer exists.
- **Evidence:** `remap_command_record` rewrites only the command target, not references stored in old and new values (core/edit.rs:4580–4607).
- **Fix:** Rewrite matching references inside stored values too, and add a test.

### 16. Drop rates are awkward to enter, and new rows never drop
- **Rough edge, medium, M, CONFIRMED**
- **Experience:** You type a number out of 64000, and the percent column is read-only. When rows total over 100%, the Chance column still shows each row's raw percentage, though later rows are cut or never drop. A new row starts at rate 0 and minimum 0, so it never drops, and the drop check doesn't flag it.
- **Evidence:** editor/record.rs ~8485, 8660–8683; core/drops.rs:42 (`effective_drop_rates`); core/validate.rs:1984–1995 (reports only rates cut by earlier rows); presets/0.3.x/drops.toml:45–48.
- **Fix:** Make the percent column editable ("2.5%"). Show the effective chance and mark cut rows. Set useful row defaults in the schema (amount 1 to 1), and warn on rows that can never drop.

### 17. Selecting records for bulk edit is slow, and it can only set values
- **Rough edge, medium, M/L, CONFIRMED**
- **Experience:** To edit 20 items you tick 20 boxes in a list of names only. Your tree filter isn't carried over, and there is no range check. You can't raise prices by 10%, or change Type and a field that depends on the new Type in one pass.
- **Evidence:** dialogs/bulk_edit.rs ~238–330 (list), ~640 (`applicable_keys` uses the old state), ~908, ~1112.
- **Fix:** Start from the tree selection or filter. Add Shift+click ranges and filters by type or level, plus "+, −, %" for numbers and a before/after preview. Evaluate applicability against the edited record.

### 18. No compare, no copy-values command, and no help with armor sets
- **Missing, medium, L, CONFIRMED** (no such command found)
- **Experience:** For a four-piece set you duplicate four times and retype shared stats, then check them by eye in two tabs. The preview dresses the character in one piece only.
- **Evidence:** Tree Duplicate makes one "<name> copy" (core/edit.rs:1460). `equipment_with` fills one slot (editor/preview.rs:1413). A diff view exists for Git only (git_diff_doc.rs).
- **Fix:** Add "Compare With…" using the Git diff view, with arrows to copy fields across. Let the equipment preview hold other worn items. Add a shortcut for Duplicate and start renaming straight away.

### 19. The graphic picker is slow for finding art
- **Rough edge, medium, M, CONFIRMED** (the opening delay is LIKELY, not timed)
- **Experience:** Focus starts in the grid rather than the filter, and you can't show only unused graphics. If no graphic is set, the first one is preselected, so Enter assigns it. An empty library gives only a status message.
- **Evidence:** editor/gfx_picker.rs: `initial_selected` falls back to entry 0 and `form.ui().focus(list)` in `build_picker_dialog` (~560–700); thumbnails are built for every entry before the dialog shows; `entry_matches` ~181; `open_gfx_picker` ends at "No graphics are available…".
- **Fix:** Typing should go to the filter. Add an "Unused only" checkbox and "Import graphic…". Preselect nothing when unset, and load thumbnails as they scroll into view.

### 20. Most grids have no right-click menu
- **Missing, medium, S/M, CONFIRMED**
- **Experience:** Right-clicking a drop, trade, craft or talk row does nothing.
- **Evidence:** The menu needs map coordinates in the row (editor/coord_picker.rs:923–929).
- **Fix:** Give every grid one menu: Pick, Open, Duplicate, Move, Cut, Copy, Paste, Delete. Show shortcuts and append the coordinate entries.

### 21. After picking a reference, typing no longer opens the picker
- **Rough edge, medium, S, CONFIRMED**
- **Experience:** Pick the wrong item and start typing to correct it: nothing happens until you click or tab back. F12 also does nothing in plain reference-list columns.
- **Evidence:** Focus moves to the link, not the field's focus target (editor/ref_field.rs ~297–350, 1650–1672, ~1493).
- **Fix:** Always return focus to the field frame. Make typing, Alt+Down and F12 work the same in fields and grids.

### 22. Esc can't undo an invalid grid cell
- **Rough edge, medium, S, CONFIRMED**
- **Experience:** After a bad value is committed, the red text stays and blocks saving until you type a valid one. Esc doesn't bring the old value back.
- **Evidence:** editor/record.rs ~8610–8617; bevel/widgets/grid.rs:1298–1327.
- **Fix:** Esc on an invalid cell restores the stored value and clears the error, as form fields do.

### 23. Each keystroke refreshes every open record
- **Rough edge, medium, M, LIKELY** (path traced, cost not measured)
- **Experience:** Typing a name may lag with many tabs open.
- **Evidence:** Any project revision refreshes all open editors and their "Referenced by" links (app.rs ~497–520, 2792–2830; editor/record.rs:6523).
- **Fix:** Refresh only editors affected by the changed record, and mark hidden tabs to refresh when shown.

### 24. Column widths reset after every edit
- **Rough edge, low, S, CONFIRMED**
- **Experience:** Widen the Item column, edit a cell, and it snaps back.
- **Evidence:** `refresh_grid` recalculates widths each time (editor/record.rs ~8574–8608). `build_list_grid` doesn't handle column resizing (2711).
- **Fix:** Keep user-set widths per table and column in settings. Autosize only untouched columns.

### 25. Developer wording and hard-coded table names remain
- **Rough edge, low, S, CONFIRMED**
- **Experience:** Messages include "`x` is not a boolean", "Reference has no target table for this record type" and "Dropped N undo step(s) targeting deleted table/key". Link tooltips show "#id". The reference-list dialog is hard-coded for spells, which breaks the schema-driven rule.
- **Evidence:** app.rs:8341+, ~4905; editor/ref_field.rs ~665, ~752; editor/record.rs ~9112–9150.
- **Fix:** Rewrite these using field and record names. Take the dialog's table and wording from the schema.

## The three changes that would most improve daily productivity

1. **Make every grid work like a spreadsheet** (5, 6, 11, 20, 22, 24). Tab through cells, add rows from the keyboard, duplicate and move blocks, paste from a spreadsheet, and use one right-click menu. Drops, trades, crafts and talk all gain from work done mostly once in bevel and the shared grid code.
2. **Finish a job without leaving it** (4, 8, 9, 21). Create a missing record from the picker and return to the same cell, attach a shop to its NPC from the shop, and always offer Drops and Talk. This removes most tab-hopping when building a monster or shop.
3. **Make edits trustworthy** (1, 2, 3, 7, 10, 12, 14, 15). Commit before saving, make Delete safe, and keep one undo order that shows what changed. I would do this batch first: it prevents lost or wrong data, and 1, 2, 7 and 10 are small.

## Not covered
I did not fully read `display.rs`, `tooltips.rs`, `thumbs.rs`, `editor/stat_curve.rs` or the items preset, so I report nothing specific to them. I checked `editor/preview.rs` only for how equipment is shown.
