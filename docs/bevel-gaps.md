# bevel gaps

Gaps found while building EO Studio and how they were fixed in `../bevel` (DESIGN.md D3).
Each entry: the gap, the change, the bevel files and commit.

| Gap | Change | bevel files | Commit |
|---|---|---|---|
| Dock panel titles did not update host tabs | `Ui::set_panel_title`, `DockPanel::set_title` notifies the host | `app.rs`, `widgets/dock.rs` | bevel `12627ab` |
| Closed document panels were only hidden | `Ui::remove_panel`, `DockHost::on_close_requested`; `Ui::remove` now closes owned popups/menus/timers/drags and moves focus | `app.rs`, `widgets/dock.rs` | bevel `12627ab` |
| No folder picker | `commdlg::FolderDialog` | `commdlg/folder.rs` | bevel `12627ab` |
| No hit_test / row context menu on ListView, Grid | `hit_test`, `on_context_menu` | `widgets/list_view.rs`, `widgets/grid.rs` | bevel `12627ab` |
| **Label colour / validation styling** (red broken-reference text, §6.2) | **Open** (B1 added images on Label/Button, not colour). `Label` has no colour or inline style; A4 used a `Canvas` to draw the read-only reference stub's text in red. | `widgets/label.rs` | open |
| **Hyperlink label / clickable text row** (`RefField` "Go to", Used by links, §6.2–6.3) | Fixed by B1: `LinkLabel` (+ `Scheme::link`, `Cursor::Hand`). App still uses Buttons until A5. | `widgets/label.rs` | bevel `975338a` |
| **Edit consumes Ctrl+Z before document undo** (Edit > Undo, D18) | **Open.** `Edit` handles Ctrl+Z as its local text undo before the form's menu shortcuts run, so while a text field or spin edit has focus Ctrl+Z does not reach the active document's undo stack. Menu shortcuts and Ctrl+Y work; documented limitation. | `widgets/edit.rs`, `keyboard.rs` | open |
| **Ask before closing a dirty document** (A4 close semantics) | Fixed by B2: `DockHost::on_close_requested` + `Ui::remove_panel`. The app still has to adopt it (A4 keeps edits in the project). | `widgets/dock.rs`, `app.rs` | bevel `12627ab` |
| **Flow / grouped form layout helpers** (generated record form, §6.3) | **Open.** No FlowPanel/GridPanel/margins; the form computes explicit bounds in `crates/eostudio/src/editor/record.rs`. | `layout.rs`, `widgets/container.rs` | open |
| TreeView has no visibility filter or external row model; filtering rebuilds nodes app-side (`widgets/tree_view.rs` `set_children`/`clear`/`expand` each call `rebuild()`, §5/§8 of bevel-notes) | None (A3 works around by keeping the model app-side and rebuilding the tree on each filter edit) | `crates/bevel/src/widgets/tree_view.rs` | open |
| `TreeView` has no `set_images` and `ImageList` is immutable, so arrived thumbnails cannot replace row icons in place; A3 swaps the `TreeView` widget for one with a new `ImageList` (batched with a timer) | None | `crates/bevel/src/widgets/tree_view.rs`, `crates/bevel/src/image/mod.rs` | open |
| `TreeNode` captions are one styled string (no secondary grey text column), so record ids are shown as `Name (#id)` | None | `crates/bevel/src/widgets/tree_view.rs` | open |
| Keyboard handling returns on plain Esc before widgets or `FormBuilder::on_key` when the focused widget does not want all keys (`keyboard.rs:161-167`); Esc cannot clear an `Edit` | None (A3 places a zero-size, non-tab-stop cancel `Button` to receive Esc) | `crates/bevel/src/keyboard.rs`, `crates/bevel/src/widgets/edit.rs` | open |
| No searchable picker popup | `PickList` + `PickRow`, `Ui::open_pick_list*` | `widgets/pick_list.rs`, `app.rs` | bevel `975338a` |
| No images on Label/Button | `Label::image`, `Button::image`, `set_image` | `widgets/label.rs`, `widgets/button.rs` | bevel `975338a` |
| No image cells / app-driven editors in Grid | `GridEdit::App`, `GridColumn::app_edit`, `Grid::set_cell_image`, `on_app_edit`, `on_app_edit_text` | `widgets/grid.rs`, `widget.rs`, `app.rs` | bevel `b8a001c` |
| **`LinkLabel` has no image and no key hook** (`RefField` name link + "Used by" row icons, §6.2–6.3) | **Open.** `LinkLabel` cannot carry a 16×16 image and handles only Enter/Space. A5 pairs an `ImageView` beside each link, and focuses a transparent `Canvas` behind the `RefField` for Alt+Down and typed characters (`LinkLabel::tab_stop(false)`; Enter on the focused link still follows it). | `widgets/label.rs` | open |
| **Toggle/checked `Button`** (Problems severity filter buttons, A6) | **Open.** `Button` has no checked/down state (ToolBar check buttons exist, but their captions cannot be updated with problem counts). A6 prefixes the caption with `[x]`/`[ ]` to show the toggle state. | `widgets/button.rs` | open |
| **`ListView::select` cannot scroll to an off-screen row before a key/pointer sync** (A6 test / programmatic navigation) | **Open.** `select` calls `ensure_visible`, but the scroll range/page is only fitted by input handlers (`sync`); `set_virtual_rows` does not fit it, so after filtering or before interaction `select` clamps `top_row` to 0. A6's test uses keyboard focus to fit the range before clicking a row. | `widgets/list_view.rs`, `widgets/list.rs` | open |
| **Grid cells have no text colour** (red missing/dangling reference cells, §6.2/M3 A7) | **Open.** `Grid` cells draw all text in one colour; A7 shows `missing: key` / `dangling #id` in the normal colour instead of red. | `widgets/grid.rs` | open |
