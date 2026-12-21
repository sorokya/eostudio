# UX audit: quests, graphics, schema, formulas, strings, help

I read the code only: no edits, no cargo, no app run. CONFIRMED means I traced the code path end to end. LIKELY means part of it is inferred.

App paths are relative to `crates/eostudio/src/`. `core/` is `crates/eostudio-core/src/`, `quest/` is `crates/eostudio-quest/src/`, and `bevel/` is `../bevel/crates/bevel/src/`. "~" marks an approximate line.

## Findings

**1. Shortcuts stop working after clicking a sheet frame, paint layer or palette swatch** (bug, high, S, CONFIRMED)
- **Experience:** Click a swatch or layer, then press Ctrl+Z, Ctrl+S, Ctrl+W, or a tool letter (P/B/E/F/I). Nothing happens. The sheet frame grid does the same.
- **Evidence:** `on_key` returns `Some` for every key at `gfx_sheet_doc.rs:1069-1074`, `gfx_paint_doc.rs:1377-1382` and `:1421-1426`. `bevel/keyboard.rs:204-216` then returns before the menu shortcuts run. The main paint canvas filters this correctly (`gfx_paint_doc.rs:1331-1339`).
- **Fix:** Return `Some` only for keys the widget handles, and forward tool letters from layers and palette to the paint handler. Add a Ctrl+Z test for each.

**2. Schema detail boxes fight your typing** (bug, high, S/M, CONFIRMED)
- **Experience:** In a field's "applies" condition box, the first letter is an invalid condition, so the box is reset at once; you can only paste a complete condition. In the comma-list boxes (columns, labels) the comma you type is removed and the caret jumps to the start. Every character in Help, Unit or Description is its own undo step and rebuilds all open record editors.
- **Evidence:** The boxes use per-change `on_change` (`schema_doc/ui.rs:125-140, 198-226`; `bevel/widgets/edit.rs:567-569, 658`). Errors call `refresh_schema_doc` (`schema_doc.rs:1744-1850`), which rewrites the text and calls `select(0,0)` with no focus guard (`schema_doc/ui.rs:~1230-1255`). `schema_doc.rs:1588` pushes with `coalesce=false`, and `app.rs:4641-4680` does the rebuild.
- **Fix:** Commit on Enter or focus loss. Keep invalid text in the box with an inline error.

**3. Insert, Remove and Move in Dialog Texts / UI Texts break the game's messages** (bug, high, S, CONFIRMED)
- **Experience:** Inserting or removing a row shifts every later message, so the game shows the wrong text everywhere after it. There is no warning.
- **Evidence:** Handlers are at `strings_doc.rs:1553-1716`. The client looks texts up by fixed line number: `../eo-verity/client/game-0.3.29k/Stringunit.cpp:65-83` (`2 * dialog_id - 2`) and `GetText(text_id)` at `:87`.
- **Plan status:** This makes W9 of the December plan harmful for these two tables.
- **Fix:** For fixed-position tables, offer only "Add at end" and "Clear text". Keep insert/move for true lists such as the word filter.

**4. The quest editor has no Tab key and no auto-indent** (missing, high, M, CONFIRMED)
- **Experience:** Tab moves focus out of the editor. Enter starts at column 0, so every line inside a state is indented by hand. There is also no block indent or comment toggle.
- **Evidence:** The Memo at `quest_doc/mod.rs:578-611` never sets `want_tab`. It defaults to false (`bevel/widgets/memo.rs:1318, 2870`), and Enter inserts a plain newline (`memo.rs:2867`).
- **Fix:** Turn on `want_tab`. Add auto-indent, block indent (Tab/Shift+Tab) and Ctrl+/ to bevel's Memo.

**5. Undo steps are the wrong size in text editors** (bug, high, M, CONFIRMED)
- **Experience:** In quests, Ctrl+Z removes one character at a time, only the last 200 edits are kept, and the caret position is not restored. In help pages and formulas it is the reverse: one Ctrl+Z can wipe a whole session of typing.
- **Evidence:**
  - Quests: `quest_doc/mod.rs:966-980` (snapshot per change, cap 200, restore passes `None` for the caret) and `:1034-1056`.
  - Help and formulas coalesce without limit (`core/edit.rs:~4266-4292`). The only `seal()` call in the app is `strings_doc.rs:1458`.
- **Fix:** Use one shared rule: start a new step on a pause, a newline, a caret jump, a paste or focus loss. Store the caret with each step.

**6. Ctrl+Z on a Schema tab can undo something unrelated** (bug, high, M, CONFIRMED)
- **Experience:** Schema tabs use the project-wide undo list, so Ctrl+Z there can reverse the latest project change made elsewhere, such as a record delete.
- **Evidence:** `schema_doc.rs:1588` pushes to `project_undo`; `app.rs:2550-2580` and `:8039-8054` use it for any Schema tab.
- **Fix:** Give schema documents their own undo stack, or undo only that schema's commands. Name the step in the status bar.

**7. Paint has no selection, clipboard or shapes** (missing, high, L, CONFIRMED)
- **Experience:** You cannot select, move, copy or paste pixels, draw a line or rectangle, or flip. Making an icon from an existing one, or reusing a part across frames, needs an external program.
- **Evidence:** The only tools are Pencil, Brush, Eraser, Fill and Eye Dropper (`msg.rs:495-541`; hint at `gfx_paint_doc.rs:1315`).
- **Fix:** Add rectangle select with move, cut, copy and paste (including the system clipboard), line/rectangle, flip, and right-click to pick a colour. Then add next/previous frame with onion skin.

**8. Most libraries cannot start a new graphic from blank** (missing, high, M, CONFIRMED)
- **Experience:** Blank Entry exists only for sheet libraries. A new tile, object or spell icon needs an external PNG first. For sheets the size is copied from the library's first entry with no choice, and Paint does not open afterwards.
- **Evidence:** `dialogs.rs:~1961-1978, 2016-2100`; `core/gfx_sheet.rs:~864-943`; `apply_added_resources` in `editor/gfx_picker.rs`.
- **Fix:** Offer Blank Entry everywhere with a size (defaulting to the common size) and "Copy of selected entry". Open Paint on the result.

**9. Adding an NPC sheet from PNGs dead-ends** (bug, high, M, CONFIRMED; the December C8 fix is incomplete)
- **Experience:** Only one strip or grid in the exact template size is accepted. Dropping a set of frame PNGs is refused. For mixed frame sizes the message says "Add its bitmaps individually", but the dialog has no way to do that. Export Sheet writes one PNG per bitmap, so an exported sheet cannot be imported again.
- **Evidence:** `dialogs.rs:1887-1902`; `editor/gfx_picker.rs:~1694-1705`; `sheet_folder_result` in `gfx_sheet_doc.rs`.
- **Fix:** Accept several files, map them to frame slots by name or order with a preview, and let sizes differ. Make export and import use the same layouts.

**10. A misspelt reference in a quest is not marked in the editor** (rough edge, high, S/M, CONFIRMED)
- **Experience:** `@item:swrod` looks fine in the source. The error appears only later, in the Problems panel.
- **Evidence:** Squiggles come only from the language analysis (`quest_doc/highlight.rs:194`), which accepts any reference of the right kind (`check_arg_type` in `quest/analyze.rs`). The existence check is only in `core/validate.rs:~492-512`.
- **Fix:** Check existence through the quest environment when building decorations, and suggest the closest names.

**11. Quest quick fixes are computed but never offered** (missing, medium, S/M, CONFIRMED)
- **Experience:** The analyser already knows how to turn a raw number into a named reference, but there is no menu, key or button for it.
- **Evidence:** Produced at `quest/analyze.rs:353-359` and `quest/diagnostics.rs:128-198`. Nothing in the app's source uses them.
- **Fix:** Add Ctrl+. and a context-menu "Fix" on squiggles and Problems rows, plus "Fix all in this quest".

**12. Quest completion needs internal keys and inserts bare names** (rough edge, high, M, CONFIRMED)
- **Experience:** Typing "Ayla" finds nothing if the record's key is `npc_12`. The list opens by itself only inside arguments, so actions, rules and `goto` targets need Ctrl+Space. Accepting an action inserts just its name, with no parentheses or arguments.
- **Evidence:** `quest/completion.rs:315-345` (key prefix only); `reference_match_text` and the Argument check at `quest_doc/mod.rs:~430-480`; prefix-only filter at `bevel/widgets/completion.rs:307-315`.
- **Fix:** Match any word of the display name, open automatically for actions, rules and states, and insert a call template with the first argument selected.

**13. After translating a quest, completion still uses the old dialect** (bug, medium, S, CONFIRMED)
- **Experience:** After "Translate to EO+", suggestions and parameter hints stay in the previous dialect until the tab is reopened. Undoing the translation has the same fault.
- **Evidence:** `dialect` is captured by value at `quest_doc/mod.rs:585-590`. `apply_translation` (`:1082`) and `restore_snapshot` (`:977`) do not rebuild the sources.
- **Fix:** Read the dialect from the shared `data` snapshot.

**14. Every quest keystroke does whole-project work on the UI thread** (rough edge, medium, M, path CONFIRMED, cost not measured)
- **Experience:** Typing may lag in large projects.
- **Evidence:** `after_source_changed` (`quest_doc/mod.rs:982-1032`) writes the project, rebuilds `QuestEnvData` by scanning all items, NPCs, spells and classes (`quest_doc/env.rs:54-90`), and rebuilds the graph even when it is hidden. The held project `Arc` makes `Arc::make_mut` (`app.rs:81`) deep-clone the project.
- **Fix:** Debounce the project write and graph, build the graph only when visible, and reuse the environment until records change. Add a perf test for typing.

**15. New Quest gives an unnamed, empty quest** (missing, medium, M, CONFIRMED)
- **Experience:** The dialog asks only for a dialect, in jargon ("0.0.28 grammar", ".eqf grammar"). Quests become `new_quest`, `new_quest_2` and so on, containing only Begin/End.
- **Evidence:** `dialogs.rs:1017-1072`; `core/edit.rs:1870-1885`.
- **Fix:** Ask for a name, and offer templates in both dialects: Talk, Kill, Fetch, Deliver. Let NPC, item and reward be picked in the dialog.

**16. Touchpad zoom is wrong in paint, sheet and quest graph** (bug, high for this Wayland touchpad user, M, CONFIRMED)
- **Experience:** In paint, Ctrl+two-finger scroll moves a full zoom level per tiny event, so it jumps between 100% and 1600%. Pinch works only with Ctrl held. The sheet grid ignores touchpad scroll and pinch for zoom. In the quest graph, two-finger scroll zooms instead of panning.
- **Evidence:** `gfx_paint_doc.rs:1317-1325, 2157-2171`; `gfx_sheet_doc.rs:~1050-1068`; `quest_doc/mod.rs:2161-2173`.
- **Fix:** Use one shared helper: accumulate pixel deltas, pinch zooms at the pointer, plain two-finger scroll pans.

**17. Broken formulas are saved silently, with no help writing them** (missing, medium, M, CONFIRMED)
- **Experience:** A formula that does not parse never appears in Problems. A mistyped variable just becomes a new sample row with value 0. There is no list of variables or functions, and no before/after comparison.
- **Evidence:** `formula_doc.rs:287, 336-372`; `core/validate.rs` checks only `max_level` (877, 1634); `core/formula.rs:236-243` detects unknown variables only at evaluation.
- **Fix:** Validate parsing and variable names per formula. Add completion, a click-to-insert variable list, and a table over levels showing default against edited results.

**18. Adding a custom field means knowing the schema syntax** (rough edge, medium, M/L, CONFIRMED; last point LIKELY)
- **Experience:** Add Field instantly creates `new_field`, an integer. Type, roles, reference, condition and widget are free-text cells. A mistake shows only in the status bar and the typed value is lost. Nothing appears to warn that a field missing from every file layout will not be exported (LIKELY).
- **Evidence:** `schema_doc.rs:1908-2240`; columns at `schema_doc/ui.rs:149-159`.
- **Fix:** Add a dialog with name, label, type, "refers to", group and "store in file", using dropdowns. Show errors in the cell, and mark fields that are not in any layout.

**19. Adding a string while filtered edits the wrong row** (bug, medium, S, CONFIRMED)
- **Experience:** With a filter on, the new blank row is hidden and selection falls back to the first visible row. Your next typing changes that row.
- **Evidence:** `strings_doc.rs:1978-1990`; filter at `:906-930`.
- **Fix:** Clear the filter or always show the new row, then select it and focus its text box.

**20. Translating strings has no translator view** (missing, medium, M, CONFIRMED)
- **Experience:** The detail pane shows one language cell, not the source text beside it. You cannot filter to untranslated rows or jump to the next one.
- **Evidence:** `strings_doc.rs:906-930` (text filter only) and the single-cell detail pane.
- **Fix:** Show source and target side by side. Add an "Untranslated" filter with a count, and Ctrl+Enter for "save and next missing".

**21. Help editing floods Output and gives no tag help** (rough edge, medium, S for the log, M for tools, CONFIRMED)
- **Experience:** Every keystroke logs "Edited help/….txt". Links and titles are typed as raw tags with no insert button or page list. A broken link offers no "create page".
- **Evidence:** `help_doc.rs:950`; raw Memo in the same file.
- **Fix:** Remove the log line. Add Insert Link (page picker), Title and Bold buttons, tag completion, and "Create this page".

**22. Graphics libraries redo all thumbnails on every change** (rough edge, medium, M, path CONFIRMED, cost not measured)
- **Experience:** Opening a large library may stall. With the library tab open, each paint stroke also rebuilds its whole entry list.
- **Evidence:** Synchronous decode at `gfx_doc.rs:~655-662`; `rebuild_entries` at `:1198-1240`. Paint calls `execute_command` (`gfx_paint_doc.rs:2279`), which reaches `apply_gfx_effects` (`app.rs:4813-4845`) and `refresh_gfx_doc` (`:5206-5229`). That path also rebuilds the project tree model.
- **Fix:** Use the background thumbnail service, load visible rows first, and update only the changed entry.

**23. Quest graph and source are linked one way only** (missing, medium, M, CONFIRMED)
- **Experience:** Clicking a node jumps to the source, but switching to the graph does not show the state you were editing. Go to Definition on `@npc:…` says "Place the caret on a state name…" instead of opening the NPC.
- **Evidence:** `quest_doc/mod.rs:2349` (tab switch only redraws), `:1318, 1348, 1505`.
- **Fix:** Select and centre the caret's state when the graph opens. Make F12 and Ctrl+click open the referenced record.

**24. Sheet editor has dead buttons and can lose frames** (bug, medium, S, CONFIRMED; still present from December C13)
- **Experience:** Add Frame and Remove Frame are always shown but only print "The client fixes the frame count". Move silently drops frames that fail to load.
- **Evidence:** `gfx_sheet_doc.rs:928-943, 1806-1812`; move code at `~1905-1960`.
- **Fix:** Remove the two buttons. Stop the move with an error if any frame cannot be read.

**25. Graphics file dialogs forget your folder** (rough edge, low/medium, S, CONFIRMED)
- **Experience:** Every Replace, Add or Export starts at the project root, so you navigate back to your art folder each time.
- **Evidence:** `editor/gfx_picker.rs:1149, 1268, 1553`; `gfx_sheet_doc.rs:1691, 1720, 1754`.
- **Fix:** Remember the last import and export folders per project in local settings.

## Task coverage notes
- **Find which quests use an item:** I found nothing broken. Quest references are in the reference index (`core/index.rs:204, 531`), and project Find covers quest source.
- **Replace a graphic used by many records:** replacing the bitmap works and a "Used by" list exists. I saw no way to repoint all those records to a different graphic (LIKELY missing; not in the list above).
- **Loss report:** I only skimmed `loss_doc.rs`, so no findings there does not mean it is clean.

## The 3 changes that would most improve daily productivity
1. **Make the quest editor pleasant to type in** (4, 5, 10, 11, 12, 13): Tab and auto-indent, sensible undo, completion by display name with call templates, live marking of bad references, and one-key fixes. Named templates (15) are the natural next step.
2. **Make graphics work possible without leaving the app** (7, 8, 9, 16): selection and clipboard in Paint, blank or duplicated entries in every library, multi-PNG sheet import, and correct touchpad zoom.
3. **Make keyboard, undo and typing trustworthy everywhere** (1, 2, 3, 6, 19): these are mostly small fixes, and they remove the cases where the app ignores you, reverses the wrong thing or damages data. I would do this batch first.
