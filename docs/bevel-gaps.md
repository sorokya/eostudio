# bevel gaps

Gaps found while building EO Studio and how they were fixed in `../bevel` (DESIGN.md D3).
Each entry: the gap, the change, the bevel files and commit.

| Gap | Change | bevel files | Commit |
|---|---|---|---|
| TreeView has no visibility filter or external row model; filtering rebuilds nodes app-side (`widgets/tree_view.rs` `set_children`/`clear`/`expand` each call `rebuild()`, §5/§8 of bevel-notes) | None (A3 works around by keeping the model app-side and rebuilding the tree on each filter edit) | `crates/bevel/src/widgets/tree_view.rs` | open |
| `TreeView` has no `set_images` and `ImageList` is immutable, so arrived thumbnails cannot replace row icons in place; A3 swaps the `TreeView` widget for one with a new `ImageList` (batched with a timer) | None | `crates/bevel/src/widgets/tree_view.rs`, `crates/bevel/src/image/mod.rs` | open |
| `TreeNode` captions are one styled string (no secondary grey text column), so record ids are shown as `Name (#id)` | None | `crates/bevel/src/widgets/tree_view.rs` | open |
| Keyboard handling returns on plain Esc before widgets or `FormBuilder::on_key` when the focused widget does not want all keys (`keyboard.rs:161-167`); Esc cannot clear an `Edit` | None (A3 places a zero-size, non-tab-stop cancel `Button` to receive Esc) | `crates/bevel/src/keyboard.rs`, `crates/bevel/src/widgets/edit.rs` | open |
