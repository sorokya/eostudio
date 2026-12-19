//! Shared sizing for document grids and report lists (VC1: one list style).
//!
//! Grids use [`TEXT_ROW_HEIGHT`] for single-line rows; report-style
//! `ListView`s fill their name/last column to the client width. Bevel's list
//! view has no per-column flex flag, so the app computes the usable width from
//! the theme metrics and the scrollbar state.

use bevel::{Handle, ListView, Ui};

use crate::msg::Msg;

/// Single-line row height for text grids in list/document editors (VC1).
pub(crate) const TEXT_ROW_HEIGHT: i32 = 18;

/// Usable column width of a report-style `ListView` (inside its border, minus
/// the vertical scrollbar when the rows overflow). The columns should sum to
/// this width so the header stretches to the right edge without a stub.
pub(crate) fn report_usable_width(
    ui: &Ui<Msg>,
    list: Handle<ListView<Msg>>,
    width: i32,
    rows: usize,
    image_height: i32,
) -> i32 {
    let metrics = ui.theme_metrics();
    let border = metrics.field_border.max(0);
    let inner_w = (width - border * 2).max(0);
    let text_h = ui.text_size("Ag", false).height.max(1);
    let row_h = (text_h + 1).max(image_height + 1);
    let header_h = metrics.header_height;
    let inner_h = ui
        .widget_rect(list)
        .map_or(0, |rect| (rect.height - border * 2).max(0));
    let visible_h = (inner_h - header_h).max(0);
    let vbar = inner_h == 0 || (rows as i64) * i64::from(row_h) > i64::from(visible_h);
    let usable = inner_w
        - if vbar {
            metrics.scrollbar_size.max(0)
        } else {
            0
        };
    usable.max(120)
}
