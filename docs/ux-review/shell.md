# UX review: Shell

Area: Welcome page, main window frame, docked workspace and document tabs, menus/toolbar,
status bar, Problems, Find results, Output, About/Help, window title, shortcuts and layout
persistence. Reviewed headlessly on the real test project at 1024×768, 1366×768 and
1920×1080, using `crates/eostudio/src/tests/harness.rs`; screenshots live in
`/tmp/claude-1000/s/063824200243/scratchpad/ux-shell-*.png`.

## Defects and outcomes

| # | Severity | Where | Defect | Outcome |
|---|---|---|---|---|
| 1 | rough | `shell/welcome.rs` | Start page was plain and oddly ordered: Open Project, Recent, then New/Import underneath; a single long path per recent with no name; large empty area; missing projects were indistinguishable from present ones. | Rebuilt as a start page: heading + one-sentence “what is this” text, three icon actions (New Project…, Open Project…, Import…) in one row, a recent list showing manifest name + shortened path, missing projects greyed with a Remove link, and a quiet “open a project” note. `Remove` updates settings and refreshes the page. |
| 2 | bug | `shell/welcome.rs` | Recent project names fell back to the folder name (`project`) instead of the manifest name because manifest parsing used the wrong TOML entry point. | Fixed (`toml::from_str`); recent rows now show e.g. `A4 Test Project — …/project`. |
| 3 | rough | `app.rs`, `shell/welcome.rs` | With a project open and all documents closed the centre was a flat grey void. | Added a calm non-closable “Start” placeholder: “No documents open”, “Open a record, map or quest from the Project tree”, and the main shortcuts (Ctrl+F, Ctrl+, Ctrl+S, Ctrl+W, Ctrl+Tab, F1). It appears/disappears with the document list and is excluded from saved layouts. |
| 4 | bug | `settings.rs`, `app.rs`, `shell/problems.rs` | Default dock sizes: Problems took too much height. Root cause was not only the default constant (140): opening Find/Git enlarged the shared bottom zone to 230/220 and `persist_layout` saved that as the Problems height, so after using Find once Problems stayed ~1/3 of the window. | Default is 140 px (toolbar row tightened to 24 px so three report rows fit at 1024×768). Only the active Problems height is remembered; temporary taller Find/Git heights are normalised before saving, and returning to the Problems tab (or closing Find/Git) restores the remembered Problems height. Verified editor height ≥ 512 px at 1024×768 and ≥ 824 px at 1920×1080. |
| 5 | rough | `shell/problems.rs` | Repeated diagnostics flooded the list (e.g. eight identical `warp-target-off-map` rows for Castle maze tiles). | Rows are grouped by code + record identity + message. One row shows the count (`Castle maze (8 places)`), the tooltip lists every place, and the context menu has `Go to Place (N)` entries for each tile. Double-click/Enter still opens the map at the first tile. Status-bar totals still count every finding. |
| 6 | rough | `shell/problems.rs` | Messages exposed raw syntax: backticked keys (`castle_maze`) and `0..=240` ranges. | Added plain-language formatting: backticked map keys become map names, record keys become record names when resolvable, table names become display labels; `a..=b` becomes `a–b`; first letter capitalised. Raw validation data is still kept for CLI/tests. |
| 7 | rough | `shell/find.rs` | Match column wrapped matches in literal `[wraith]` brackets. | Match snippets are now plain text (ListView report rows have no per-substring styling); still centred around the match with ellipses. |
| 8 | polish | `shell/find.rs` | At 1024×768 the one-line Find options bar clipped its status label on the right. | Split into two rows: query + match case/whole word + status (anchored to the panel width); scope checkboxes on a second row. |
| 9 | bug | `settings.rs`, `documents.rs`, `app.rs`, `shell/dock.rs`, `shell/find.rs` | fb2-docks follow-ups: Problems/Find column widths were not persisted (and auto-fit overwrote them), project tree expansion was lost, and open documents/active tab were not restored. | Per-project workspace state stores encoded document keys, active document and expanded tree sections; project columns now save Git, Problems and Find widths and restore them (custom-width flag stops auto-fit from overwriting). Verified across Close Project → Open Recent. |
| 10 | rough | `git_diff_doc.rs`, `help_doc.rs`, `strings_doc.rs`, `quest_doc/mod.rs`, new `shell/doc_header.rs` | Document header strips were crammed at top-left and full of jargon (`HEAD -> working tree`, `encoding plain · trailing newline no`, `EHF source and 0.3.29K help window preview`, combined quest name/dialect). | One shared header strip (`doc_header`: padding, bold 11pt title, muted detail) used by record/map/text/history diffs, help pages, client strings and the quest editor. Plain language: “Working tree changes since the last commit”, “Plain text · no final line break · N lines”, “Edit the page source on the left; the preview matches the game window”, “Original quest format (.oqf)”. Help group boxes renamed “Help page source” / “Preview (game help window)”. |
| 11 | rough | `app.rs`, new `shell/about.rs` | About was a tiny generic message box without the app icon; later custom draft also had clipped OK/Close buttons and concatenated version/licence lines. | Modest modal About dialog with 32×32 app icon, bold “EO Studio 0.1.0”, one-sentence description, version/licence/bevel lines on separate rows, link-free credit line and OK. Added F1 Help dialog with a short overview, core shortcuts and Close; both fit at 1024×768 with visible buttons. |
| 12 | rough | `shell/menus.rs`, `app.rs` | Menu review: ASCII `...` mixed with `…`, inconsistent capitalisation, no Save All, no Close Document, no Help item/F1, no visible next/previous document commands, Git > Commit promised a dialog with `…` but only focuses the panel. | Converted dialog commands to `…`, standardised Title Case (`Update Schemas from Preset…`, `Manage Targets…`), added Save All (Ctrl+Shift+S), Close Document (Ctrl+W), Help (F1), Window > Next/Previous Document (Ctrl+Tab/Ctrl+Shift+Tab) enabled with 2+ documents, removed Commit’s misleading ellipsis. Ctrl+N is shown on New Project only when no project is open; with a project open it remains New record in the tree. All disabled items correspond to unavailable context (no project/selection/repo). |
| 13 | bug | `app.rs` | File > Close Project / Exit discarded unsaved project/document edits without asking. | Both now open a Yes/No/Cancel “Save changes to <project> before closing?” prompt; Yes saves then closes, No discards, Cancel keeps the project. |
| 14 | bug | `app.rs` | Window title dirty marker was untested. | Confirmed and covered: edits add ` *` to `EO Studio — <project>`; Ctrl+S and Ctrl+Shift+S clear it; Cancel from close prompt keeps both project and dirty title. |
| 15 | polish | `shell/status.rs`, `shell/problems.rs` | Status problem summary always used plural (“1 errors, … warnings”); Problems toolbar row and column split truncated the Message column at 1024. | Singular/plural labels fixed and unit-tested; Location column ratio reduced (22%, clamp 130–220) so the natural message fits at 1024; toolbar row 24 px. |
| 16 | bug | `DockHost` (bevel), `app.rs` | Closing the active document tab always activated the first tab instead of returning to the previous document in most-recently-used order; Window > Next/Previous Document walked tab order instead of the dock's MRU order. | Fixed in bevel: the active-document close uses the MRU history, falling back to the left neighbour (right if first), and closing a non-active tab keeps the active tab; `document_mru_order()` exposes the same order for the menu. App close focuses the newly active document and Ctrl+Tab records the visited tab. Regression: bevel `closing_a_document_activates_mru_then_neighbour_never_first_tab` and app `fb4_closing_documents_activates_mru_and_keeps_non_active_tab`. |

## Additional findings folded into the work

- `ui.activate_panel` in the screenshot tour bypasses the dock `Activate` message, so tour
  screenshots after opening Find can still show a temporarily tall bottom dock; the user
  path (click Problems tab / close Find) restores the remembered height. Fresh review
  screenshots start at the real default.
- Non-closable document tabs (Welcome, Start) still paint bevel’s tab close glyph because
  bevel draws it for every document tab when `tab_close_buttons` is on; clicking it is
  ignored by bevel (`close_user` checks `closable`). This is a bevel gap; bevel must not be
  modified in this task (see Follow-ups).

## Verification

- `cargo xtask check` (log: `/tmp/claude-1000/s/063824200243/scratchpad/ux-shell-check.log`)
  — passed.
- `cargo run -q -p eostudio-cli -- roundtrip vanilla /home/sorokya/Projects/EO/eostudio/target/testdata/server`
  — 337/337 passed.
- Targeted app tests added:
  - `tests::shell::ux_shell_review_layouts_and_screenshots` (screenshots at 1024×768 and 1920×1080; layout and grouping checks)
  - `tests::shell::ux_shell_problems_grouping_plain_messages_and_navigation`
  - `tests::shell::ux_shell_welcome_actions_missing_recent_remove_and_placeholder`
  - `tests::shell::ux_shell_about_help_shortcuts_and_dirty_caption`
  - `tests::shell::ux_shell_header_strips_use_plain_language`
  - `tests::docks::workspace_restores_tree_documents_active_and_panel_columns`
  - `shell::status::tests::problem_summary_uses_singular_and_plural_labels`
- Screenshots reviewed: `ux-shell-welcome-1024/1920.png`, `ux-shell-empty-1024/1920.png`,
  `ux-shell-editor-1024/1920.png`, `ux-shell-problems-1024/1920.png`,
  `ux-shell-about-1024.png`, `ux-shell-help-1024.png`, `ux-shell-find-1024.png`,
  `ux-shell-strings-1024.png`, `ux-shell-help-page-1024.png`, `ux-shell-quest-1024.png`.
  Refreshed `m11_final_tour` screenshots (in `scratchpad/final/`) also confirm the shared
  headers on record/map diffs and the plain Problems messages.

## Follow-ups

- **bevel gap (not modified here):** non-closable document tabs show a close `×`. Fix in
  bevel’s `paint_document_tabs`/`rebuild_tabs` so entries with `closable == false` get no
  close glyph; record in `docs/bevel-gaps.md` when bevel edits are allowed.
- Opening another project (File > Open Project/Open Recent) while the current project has
  unsaved changes still loads the new project without the Save/Don’t Save/Cancel prompt
  added to Close Project/Exit; consider routing `open_project` through the same prompt.
- Menu items have no hover tooltip where bevel menus don’t support one; disabled states
  are contextual (no project/selection/repo), and empty submenus state the reason inline
  (`(No build targets)`, `(No recent projects)`).
- Problems groups are not expandable inline as tree rows (bevel `ListView` is flat); the
  count row plus tooltip/place submenu covers listing the tiles.
