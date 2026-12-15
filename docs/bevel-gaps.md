# bevel gaps

Gaps found while building EO Studio and how they were fixed in `../bevel` (DESIGN.md D3).
Each entry: the gap, the change, the bevel files and commit.

| Gap | Change | bevel files | Commit |
|---|---|---|---|
| Dock panel titles did not update host tabs | `Ui::set_panel_title`, `DockPanel::set_title` notifies the host | `app.rs`, `widgets/dock.rs` | bevel `12627ab` |
| Closed document panels were only hidden | `Ui::remove_panel`, `DockHost::on_close_requested`; `Ui::remove` now closes owned popups/menus/timers/drags and moves focus | `app.rs`, `widgets/dock.rs` | bevel `12627ab` |
| No folder picker | `commdlg::FolderDialog` | `commdlg/folder.rs` | bevel `12627ab` |
| No hit_test / row context menu on ListView, Grid | `hit_test`, `on_context_menu` | `widgets/list_view.rs`, `widgets/grid.rs` | bevel `12627ab` |
