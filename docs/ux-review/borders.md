# Dock borders review (fb5-borders)

Screenshots: `fb5-borders-all-sides-1024.png`, `fb5-borders-all-sides-1080.png`,
`fb5-borders-flyout-1024.png`, `fb5-borders-flyout-1080.png`. Native verification:
`BEVEL_SCREENSHOT` capture of `ide` and EO Studio.

| # | Area | Where | Severity | Finding and fix |
|---|---|---|---|---|
| 1 | Docked tool panes | All four dock sides, pinned panels | bug | Owner reported pinned panels still had no border; the old 1 px sunken overlay frame read as a faint divider. Fixed in bevel `664f7a1`: 2 px classic raised frame around every pinned pane including its caption, 3 px button-face splitter gap, 2 px sunken client edge around the document area, and a 2 px raised frame around auto-hide flyouts, at 1× and 2×. Regression test `fb5_pinned_dock_panels_have_classic_raised_borders_on_all_four_sides` checks frame and gap pixels at 1024×768 and 1920×1080 plus the flyout frame; bevel test `pinned_panels_have_raised_frames_and_face_gaps_at_1x_and_2x`. |
| 2 | Bevel dock state | Pinning a pane / layout round trip | bug | Pinning the active pane left `active_group` invalid (repair was skipped because clearing to `None` looked valid), so active captions vanished; `apply_layout` treated per-panel active tab flags as the active group, so a layout saved with a document active did not round-trip. Both fixed in bevel `664f7a1`; bevel `tests/dock.rs` passes without reblessing those tests. |
| 3 | Bevel CI hygiene | `../bevel` clippy | bug | Pre-existing `clippy -D warnings` errors in `unhide_panel` (`app.rs` collapsible if, `dock.rs` expect after is_some) fixed in `664f7a1`. `cargo xtask check` now also runs `cargo test --workspace --locked` in `../bevel`. |

Follow-ups: none.
