# UX review: Robustness

Area: bug-free behaviour under random UI actions, project switching, external file changes,
malformed/unreadable files, missing graphics and read-only folders. Exercised headlessly on a
real imported project and an empty new project with `crates/eostudio/src/tests/robustness.rs`;
screenshots live in `/tmp/claude-1000/s/063824200243/scratchpad/ux-robust-*.png`.

## Random UI exercise

Added a seeded deterministic exercise in `tests/robustness.rs`:

- `robustness_random_ui_smoke_real_project` and `robustness_random_ui_smoke_empty_project`:
  non-ignored, fixed seeds, 300 steps each.
- `robustness_random_ui_long` (`#[ignore]`): runs many seeds in parallel threads
  (`EOSTUDIO_ROBUST_SEEDS` default 50, `EOSTUDIO_ROBUST_STEPS` default 2000,
  `EOSTUDIO_ROBUST_THREADS` default up to 8).

Each step is a user-level action through the headless harness: open records/maps/quests/
graphics/strings/help from the tree (lazy expand + activate), open directly, switch/close
tabs, Ctrl+Tab, edit text/number/enum/bool fields including empty, extreme, invalid, very long
and unicode values, open/pick/clear reference pickers, click visible buttons in the active
editor, undo/redo bursts, paint/erase/fill/eyedrop strokes on random map layers with random
brush shapes, select/copy/cut/paste/delete on maps, map view controls, toggle docks and panels,
save, close/reopen the project, resize to 640x480 … 2560x1440, and Escape/Enter/typing/button
clicks in open dialogs and pickers.

After every step the test renders and asserts: the window caption dirty marker matches the
project/document unsaved state, every document's undo stack cursor/flags are consistent, every
open tab's dirty flag matches the dock tab dirty marker, the main dock/toolbar/status/active
document panel stay inside the main form, and the active record editor has no layout
violations. Periodically it saves, checks that all dirty markers clear, reloads the project
from disk and compares manifest, schemas, tables, attached records, maps, quests, client
files, graphics, lock, formulas and quest catalogue override.

## Defects and outcomes

| # | Severity | Where | Defect | Outcome |
|---|---|---|---|---|
| 1 | bug | `eostudio-core/src/map_model.rs` | New map entity records used `type_default` per field, so reference fields such as a chest's `item` defaulted to `Value::Int(0)` instead of `Value::Ref(RefValue::None)`. Painting a new chest and saving wrote `0`; reloading produced `Ref(None)` — in-memory state and disk disagreed. | `entity_record` now builds defaults with the reference-aware `default_record_for_fields`; regression test `robustness_map_entity_defaults_use_reference_aware_values`. |
| 2 | bug | `editor/record.rs`, `app.rs` | Record editors restored or laid out while their tab was inactive stayed on the 850 px fallback width after activation/resize/dock-toggle, overflowing the header/Record group; a tall stacked header/preview/references list was clipped at 640x480 and list tab heights could be sized from the wrong root rect. | `layout_editor_in` accepts the available root width and height, remembers the last known height for hidden refreshes, hides the preview and references list in short windows, and uses that height for list tab sizing; `EditorMsg::Resize` and `focus_document` take the shared document-content rect when the editor root is hidden or not laid out yet. The hidden anchored resize probe uses a large base size so anchored clamping cannot swallow resizes back to smaller windows. Regression test `robustness_record_editor_layout_survives_hidden_resize_and_dock_changes`. |
| 3 | bug | `editor/record.rs`, `editor/ref_field.rs`, `eostudio-core/src/edit.rs` | Clearing a polymorphic reference whose current discriminator maps to no table wrote `Ref(None)`; changing the discriminator enum (e.g. NPC `type` Shop → Passive) left the reference in the wrong representation. Saving produced TOML that could not be read back (`expected integer, found string at behavior_id`) and differed from memory after reload. | `ref_clear_value` writes `0` when no target table resolves; `polymorphic_dependent_changes` converts dependent polymorphic reference values between `Ref` and integer forms atomically in the same undo step when the discriminator changes. Regression test `robustness_polymorphic_reference_survives_type_change_and_reload`. |
| 4 | bug (hang) | `map_edit/stroke.rs` | Fill Bucket on a large map (e.g. the empty legacy-doors entity layer) froze the UI: flood-fill scanned the whole entity layer per tile and created tens of thousands of entity commands with quadratic rewrites. | Flood-fill stops at `MAX_FILL_CELLS = 4096` and reports a plain status message instead of freezing; entity signatures use a one-pass coordinate index. Regression test `robustness_large_fill_is_refused_quickly_instead_of_freezing`. |
| 5 | bug (crash) | bevel `widgets/dock.rs` | Closing a document tab after a layout restore with documents active panicked with `index out of bounds: the len is 4 but the index is 4` because `active_group` may use the document-area sentinel `zone: 4` and several `DockHost` paths indexed `state.zones[active.zone]` directly. | Fixed in bevel `f9a49f7`: added `active_group_valid`/`repair_active_group`, guarded all zone lookups and handled the document sentinel in `switch_pane`. Bevel test `removing_panels_after_a_restored_layout_with_documents_keeps_the_host_consistent`; logged in `docs/bevel-gaps.md`. |
| 6 | bug | bevel `widgets/dock.rs` + `shell/dock.rs` | Non-closable document tabs (Welcome, Start placeholder) still drew bevel's per-tab close glyph and reserved glyph width even though clicking it was ignored. | Fixed in bevel `a316b2a`: tab rebuild tracks each tab's `closable` flag, reserves no glyph space and emits no `tab_close_rect` for non-closable tabs. Bevel test `non_closable_document_tab_has_no_per_tab_close_glyph`; app test `robustness_non_closable_welcome_and_start_tabs_have_no_close_glyph`; logged in `docs/bevel-gaps.md`. |
| 7 | bug | `app.rs`, `dialogs/new_project.rs`, `msg.rs` | Opening another project (Recent Projects, Open Project dialog, New Project) while the current project had unsaved edits discarded changes without prompting. | Added `PendingSwitch` + `MenuMsg::SwitchPromptResult`: opening another project or creating a new one now asks Save / Don't Save / Cancel like Close Project/Exit; Cancel creates no new folder and keeps the current project and dirty edits. Import into the open project already saved first and importer-created projects only exist when no project is open. Regression test `robustness_switching_projects_prompts_save_dont_save_cancel`. |
| 8 | rough | `watch.rs` | External reload failures (malformed/unreadable TOML) were logged to Output but the status bar still showed the previous status, so the failure was easy to miss. | `apply_report` now also sets the status bar to the plain `Reload failed: <path>: <error>` message; the previous model and open clean document are preserved. Tests `robustness_external_malformed_unreadable_and_deleted_record_files`. |
| 9 | bug | `watch.rs`/project open | Malformed record TOML on open, unreadable record files, external deletes and missing graphics were checked end-to-end. | Opening a project with malformed TOML shows the plain “Could not open project” dialog naming the file and line; malformed/unreadable external changes keep the last good model and document; external delete removes the record and closes its clean document; missing graphics renders blank and keeps editors/maps usable and saveable. Tests `robustness_opening_project_with_malformed_record_toml_reports_a_plain_error`, `robustness_missing_graphics_does_not_crash_editors_or_maps`. |
| 10 | bug | `app.rs` save path | Read-only project folders: save failures were already caught, but the behaviour was unverified for dirty state, title marker, disk content and Close Project. | Verified: failed save shows “Save failed”, a plain “Could not save project” dialog and an Output line, keeps the document dirty and the in-memory edit, leaves the file unchanged, and Close Project → Save keeps the project open. Regression test `robustness_read_only_project_reports_save_failure_and_keeps_edits` (Unix permissions). |
| 11 | bug | `editor/ref_field.rs` | Reference field `LinkLabel`s kept bevel's default `auto_size = true`, so a long referenced record name expanded the link past the field width and group box (seen with an item's long class requirement name at 1024x768 and after resizes). | Fixed-bounds labels/links in reference fields now use `auto_size(false)` so their bounds stay inside the input area and are clipped/laid out consistently. Regression test `robustness_long_reference_caption_fits_field_width`. |
| 12 | bug | `editor/record.rs` | `max_tab_height` read the root widget rect instead of the height passed into `layout_editor_in`, so a newly opened or newly activated record editor whose root panel had not been laid out yet sized single-list tabs (such as Shop Trades) from the 110 px fallback instead of the available document height. | `max_tab_height` uses the resolved available height (explicit, measured root, or last known hidden height) before falling back to the active tab scroll rect or 110 px. Covered by the record layout suite (`m47_u1_record_editor_layouts_and_screenshots`) and the random long run. |

## Verification

- Random smoke: both real and empty project, 300 steps, passed.
- Long ignored run: 50 seeds × 2000 steps, passed clean (log:
  `/tmp/claude-1000/s/063824200243/scratchpad/ux-robust-long.log`).
- `cargo xtask check` (log: `/tmp/claude-1000/s/063824200243/scratchpad/ux-robust-check.log`):
  passed.
- `cargo run -q -p eostudio-cli -- roundtrip vanilla
  /home/sorokya/Projects/EO/eostudio/target/testdata/server`: 337/337 passed.
- Screenshots reviewed: `ux-robust-welcome-1024.png`, `ux-robust-editor-1024.png`,
  `ux-robust-editor-1920.png`, `ux-robust-editor-2560.png`, `ux-robust-editor-640.png`, `ux-robust-switch-prompt-1024.png`.

## Follow-ups

- Record editor compact layout in very short windows hides the preview and references list
  instead of providing a vertically scrollable form; a flow/scroll panel in bevel would be a
  better long-term fix.
- The Fill Bucket safety cap (4096 tiles) is a robustness guard; a bulk map-fill command in
  `eostudio-core` would allow whole-map fills without thousands of undo commands.
- Missing graphics currently fall back to blank bitmaps without a per-resource warning; a
  plain “bitmap missing on disk” notice in the graphics document/preview would be clearer.
- `polymorphic_dependent_changes` normalises top-level record fields (the current schemas'
  polymorphic reference layout); nested polymorphic struct/list fields would need recursive
  support if added to schemas later.
