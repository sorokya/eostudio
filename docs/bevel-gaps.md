# bevel gaps

Gaps found while building EO Studio and how they were fixed in `../bevel` (DESIGN.md D3).
Each entry: the gap, the change, the bevel files and commit.

| Gap | Change | bevel files | Commit |
|---|---|---|---|
| **Label colour / validation styling** (red broken-reference text, §6.2) | **Open.** `Label` has no colour or inline style; A4 used a `Canvas` to draw the read-only reference stub's text in red. | `widgets/label.rs` | open |
| **Hyperlink label / clickable text row** (`RefField` "Go to", Used by links, §6.2–6.3) | **Open.** No `LinkLabel` or clickable `Label`; A4 used small `Button`s for "Go to" and the "Used by" rows. | `widgets/label.rs` | open |
| **Edit consumes Ctrl+Z before document undo** (Edit > Undo, D18) | **Open.** `Edit` handles Ctrl+Z as its local text undo before the form's menu shortcuts run, so while a text field or spin edit has focus Ctrl+Z does not reach the active document's undo stack. Menu shortcuts and Ctrl+Y work; documented limitation. | `widgets/edit.rs`, `keyboard.rs` | open |
| **Ask before closing a dirty document** (A4 close semantics) | **Open.** `DockHost` emits `on_close` after marking the panel closed and has no cancel/confirmation hook; A4 keeps the edits in the project (saved with Ctrl+S) instead. | `widgets/dock.rs`, `app.rs` | open |
| **Flow / grouped form layout helpers** (generated record form, §6.3) | **Open.** No FlowPanel/GridPanel/margins; the form computes explicit bounds in `crates/eostudio/src/editor/record.rs`. | `layout.rs`, `widgets/container.rs` | open |
