//! Shared sizing for document grids and report lists (VC1: one list style).
//!
//! Grids and report `ListView`s use [`TEXT_ROW_HEIGHT`] for single-line rows. A
//! report `ListView` header spans the full inner width (including over the vertical
//! scrollbar), while its rows stop short of the scrollbar when they overflow, so the
//! app computes the usable row width from the theme metrics and that fixed row height.

use bevel::{Handle, ListView, Ui};

use crate::msg::Msg;

/// Single-line row height for text grids and report lists in list/document editors (VC1).
pub(crate) const TEXT_ROW_HEIGHT: i32 = 18;

/// Usable column width of a report-style `ListView` (inside its border, minus the
/// vertical scrollbar when the rows overflow). The columns should sum to this width so
/// they fill the rows area cleanly without a horizontal scrollbar.
pub(crate) fn report_usable_width(
    ui: &Ui<Msg>,
    list: Handle<ListView<Msg>>,
    width: i32,
    rows: usize,
) -> i32 {
    let metrics = ui.theme_metrics();
    let border = metrics.field_border.max(0);
    let inner_w = (width - border * 2).max(0);
    let header_h = metrics.header_height;
    let inner_h = ui
        .widget_rect(list)
        .map_or(0, |rect| (rect.height - border * 2).max(0));
    let visible_h = (inner_h - header_h).max(0);
    let vbar = inner_h == 0 || (rows as i64) * i64::from(TEXT_ROW_HEIGHT) > i64::from(visible_h);
    let usable = inner_w
        - if vbar {
            metrics.scrollbar_size.max(0)
        } else {
            0
        };
    usable.max(120)
}
