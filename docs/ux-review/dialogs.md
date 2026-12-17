# UX review: Git, build, import/export and dialogs

Scope: Git panel, New Project, Import/Export, Build and Manage Targets, loss report
tab (body), Options, delete-with-references, rename/new-record dialogs, schema
update, lock repair/external-change prompts, unsaved-changes prompts and message
boxes. Reviewed at 1024×768 and 1920×1080 through the headless harness.

Screenshots: `/tmp/claude-1000/s/063824200243/scratchpad/ux-dialogs-1024-*.png`
and `ux-dialogs-1920-*.png` (captured by `ux_dialogs_screenshot_tour` and
`ux_dialogs_git_state_screens`).

## Build dialog and Manage Targets

| # | Severity | Defect | Outcome |
|---|---|---|---|
| B1 | rough | Build dialog was a tall fixed table with a large empty area for one target. | Fixed: list height follows the target count (compact for 0–1 targets, grows to 196 px), dialog is a resizable dialog and resizes only its list/summary area. |
| B2 | rough | “Id policy” column and “id policy stable, migrations for eoserv” summary were jargon. | Fixed: column removed; summary reads “Existing numeric IDs are kept / Numeric IDs are renumbered in key order” and names SQL migrations in plain words. Manage Targets uses “File IDs” with “Keep existing IDs (stable)” / “Renumber in key order (compact)”. |
| B3 | rough | No obvious way to add or edit targets from the Build dialog. | Fixed: added a `Manage Targets…` button; it opens the target editor over Build and returns to a refreshed Build dialog after OK. |
| B4 | rough | Build target format names were lowercase (`eoserv`, `deep`); Manage Targets called Deep “Deep” only and had a large empty table. | Fixed: friendly format names (`EOSERV / etheos`, `Deep (EoPub serv_*.epf)`), compact target list height, target rows carry a plain-language tooltip. |

## Loss report

| # | Severity | Defect | Outcome |
|---|---|---|---|
| L1 | rough | Severity column was always “Loss”, repeating the same value in every row. | Fixed: Severity is shown only when a report mixes severities; hidden when uniform. |
| L2 | rough | Detail text was truncated with no way to read the rest. | Fixed: added a resizable-height detail pane below the list showing file, table, record, field, action, severity, full detail and before/after values; selected rows update it. Full text is also in the row tooltip. |
| L3 | rough | Group headers (“drops.ini (4)”) were ordinary data rows that could be selected and looked like entries. | Fixed: file/table headings are now native `ListView` group headings with the theme’s bold heading + rule; only entries are selectable rows. |
| L4 | bug | Raw numeric record ids in drop-loss rows and lowercase format heading `Export (eoserv)`. | Record labels already resolve to display names with keys for drop rows; added regression assertions. Heading now reads `Export (EOSERV / etheos)`. |
| L5 | rough | Columns overflowed at 1024×768 (horizontal scrollbar, clipped Detail), while leaving unused space at 1920. | Fixed: columns fill the document width and stretch Detail to fit; border/scrollbar space is reserved so no horizontal scrollbar appears when a vertical one is needed. |
| L6 | polish | Header/export button and detail pane did not follow dock resizes. | Fixed: a resize probe updates header rows, button, migration links and detail pane to the current width; Export JSON stays at the right edge. |

## New Project, Import and Export dialogs

| # | Severity | Defect | Outcome |
|---|---|---|---|
| N1 | bug | New Project opened on the default folder itself (often non-empty) instead of a fresh project folder, and long paths were scrolled to the tail. | Fixed: the Options default projects folder (or current/project parent) is the parent; the dialog offers `<parent>/New Project`. Long path edits show the start, carry the full path as a tooltip, and Browse resets to the start. |
| N2 | polish | New Project was wide with a large empty validation area; validation said `schema/ files` awkwardly. | Fixed: tighter 720×304 layout; messages read “Folder is available. Preset … will copy the schema files.”, “The project folder is not empty. Choose a new or empty folder.”, etc. Name starts focused/selected so typing replaces it. |
| N3 | rough | Import had dense paragraphs at top and bottom. | Fixed: one-line purpose at top; short bottom help: “Skip keeps existing records and files; Overwrite replaces them. The loss report opens in a tab when the import finishes.” |
| N4 | rough | Format/Schema/Source/Target read across columns and conflict Skip/Overwrite was unexplained. | Fixed: fields stack in reading order (Format, Schema, Source folder, Project folder, If data exists, Progress, status). Radios read “Skip (keep existing)” / “Overwrite (replace existing)”. Deep is always “Deep (EoPub serv_*.epf)”, never REOSERV. |
| N5 | bug | Import allowed a missing source folder and only failed after starting; long target path was clipped at the left. | Fixed: update_dialog validates the source exists and target is a folder up front, disables Import with a plain reason, shows full paths in tooltips and keeps the start of path edits visible. Dialog widened to 760 so typical long paths fit at 1024. |
| N6 | rough | Import failure status was overwritten by generic validation text; Export/Import error wording leaked raw errors. | Fixed: failed import keeps `Import failed: …` (with offset on detection failures) until an input changes; export/build/import errors point to Output in plain words. Export dialog copy is short; File IDs choices read “Keep existing IDs (stable)” / “Renumber in key order (compact)”; status explains the choice in plain words. |

## Options dialog

| # | Severity | Defect | Outcome |
|---|---|---|---|
| O1 | rough | Empty Default folders boxes gave no hint of what blank meant; tooltips absent. | Fixed: visible grey help explains blank defaults for projects/import/export; each box has a specific tooltip. |
| O2 | polish | “Restore the default dock arrangement when you click OK.” / “will be reset when you click OK.” wording. | Fixed: initial “Restore the default dock arrangement.”; clicking Reset layout shows “Layout reset is pending. Click OK to apply.” |

## Git panel

| # | Severity | Defect | Outcome |
|---|---|---|---|
| G1 | bug | Without a repository the panel was hidden, giving no explanation or disabled controls. | Fixed: panel stays visible and reports “No Git repository. Use Git > Initialize Repository to create one.” with all repository actions disabled and reasons in tooltips. |
| G2 | rough | No remote, missing git, merge conflicts and clean/unstaged state were not stated plainly; Commit disabled without a reason. | Fixed: the notice line states each state in plain words (“Working tree clean. Nothing to commit. No remote configured.”, “Git is not installed; pull, push and fetch are unavailable.”, “Merge conflict in N file(s). Resolve conflicts, then stage and commit.”, staged/message prompts). Disabled buttons carry the specific reason as a tooltip (Commit: Nothing to commit / Stage changes first / Enter a commit message / Resolve merge conflicts first). Commit is enabled only with a message and staged changes and no conflicts. Pull/Push/Fetch are disabled for no remote, missing git, conflicts or busy. |
| G3 | bug | Raw gix/git errors were shown in the notice line; no path to details. | Fixed: errors are mapped to plain sentences (no remote, unreachable remote, authentication failed, pull before pushing, conflicts, missing git). Raw output goes to Output; a `Details in Output` link appears beside the error and opens the Output panel. |
| G4 | rough | Unstage All disabled state and Pull/Push/Fetch button sizing/icons were inconsistent-looking. | Fixed: all buttons update enabled state and hints together; Pull/Push/Fetch share the same width, icon size and ordering; Unstage All is visibly disabled with its reason. |
| G5 | rough | Git changes list columns were wider than the dock at 1024, forcing an unnecessary horizontal scrollbar. | Fixed: a resize probe fits Name and Status columns to the panel width; saved per-project column widths are still preserved when present. |
| G6 | polish | Branch dialog labels/validation and Git menu commands had raw wording. | Branch dialogs keep consistent 400×176 size, right-aligned OK/Cancel, default OK, Esc cancel, focus on the field/list; notice/error wording and tooltips tightened. |

## Record dialogs (delete, rename, new map/quest/help)

| # | Severity | Defect | Outcome |
|---|---|---|---|
| R1 | rough | Delete dialog repeated `Delete Gold` as caption and `Delete Gold?` in the body; fixed size clipped long reference lists. | Fixed: caption `Delete <name>`, body “This will delete <name>.” then reference detail; resizable dialog with the reference list filling height and buttons anchored bottom-right. Cancel is the safe default and initial focus; Enter cancels, Esc cancels, Delete requires a click or mnemonic. |
| R2 | polish | Rename/New Help/New Map put the caret at the end of default text; New Map help mentioned stored EMF header values. | Fixed: default text is selected so typing replaces it; New Map copy is “Width and height are in tiles” / “Choose a width and height from 0 to 252.” |
| R3 | polish | New Quest help mentioned a “unique key”. | Fixed: “Create a new quest from a minimal template.” |

## Schema update from preset

| # | Severity | Defect | Outcome |
|---|---|---|---|
| S1 | rough | Fixed-size dialog with raw table keys (`Table \`items\``) and dense paragraph; long checkbox captions could clip. | Fixed: resizable dialog (list grows), shorter purpose line, friendly headings (`Items (items)`), warning text reads “— alters or removes existing data”, and every checkbox carries its full caption as a tooltip. Initial focus is the preset combo; Apply Selected disabled when nothing is selected. |
| S2 | polish | Summary mentioned change(s)/table(s); errors showed raw error text. | Summary kept accurate counts; error message boxes now say “Could not update the schemas. No changes were made. See Output for details.” |

## Lock repair, external change and unsaved prompts

| # | Severity | Defect | Outcome |
|---|---|---|---|
| P1 | rough | A repaired conflicted `ids.lock.toml` was only in Output/status, with no user-facing prompt. | Fixed: an “ID Lock Repaired” information box explains the conflict was repaired automatically and asks the user to review and save; repeated repairs replace the previous prompt. Regression test in `tests/watch.rs`. |
| P2 | polish | External-change notice bar has Reload / Keep mine and full text; verified at 1024 and 1920. | No layout change needed; reload/keep behaviour and notice text remain covered by `tests/watch.rs`. |
| P3 | bug | Closing a dirty document used a Yes/No/Cancel message box that did not say Save/Don’t Save and did not list what was unsaved. Project Close and Exit discarded unsaved work silently. | Fixed: new shared **Unsaved Changes** dialog lists every dirty document (or project-level edits when no dirty document exists), with `Save` (default), `Don't Save` (N mnemonic) and `Cancel`; Enter saves, Esc cancels. Used for document close, Close Project, Exit and the window close button. Tests in `tests/build_ui.rs` and `tests/shell.rs`. |
| P4 | rough | Build validation prompt used a Yes/No message box with no Cancel/Esc and vague buttons. | Fixed: custom “Validation Errors” dialog lists the target and up to six errors; buttons `Build Anyway` / `Cancel`, with Cancel as safe default and Esc; Enter cancels. |

## Message boxes and common dialog rules

| # | Severity | Defect | Outcome |
|---|---|---|---|
| M1 | rough | Several error boxes showed raw errors with no next step. | Save, Open Project, New Project and Schema Update error boxes now state what failed and what to do; raw details stay in Output. |
| M2 | rough | Dialogs with lists were fixed-size; Open Project/Delete/Targets/Build/Schema update needed resize and anchors. | Fixed for Delete, Build, Manage Targets, Schema update and Open Project (lists/headers grow or fill, buttons anchored bottom-right). Export/New Project/Options/message boxes stay fixed dialogs with consistent padding, right-aligned OK/Cancel order, default Enter button, Esc cancel, and initial focus on the first input or safe button. |

## Cross-area observations / follow-ups

- Welcome page layout (shell worker): at 1920 the welcome document is anchored top-left with the Open Project button above Recent projects; looked fine but belongs to the shell review.
- Project tree record creation (`New` in tree) and `Duplicate` are immediate commands (no dialog); they give status/output feedback and open the new record/document. If a confirmation dialog for duplicate or a key/name dialog for new records is wanted, that is a product decision beyond this pass.
- Loss report tab header chrome (tab strip, diff header) is owned by the shell worker; only the report body/header rows were changed here.
- The Bevel `message_box` API only exposes fixed captions (OK/Cancel/Yes/No); the custom Save / Don't Save / Cancel and Build Anyway prompts are app-side forms so no bevel change was needed.
