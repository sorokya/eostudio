//! One "Changed on Disk" dialog for external edits and Save conflicts
//! (r2-files finding 2). Lists every conflicting item by display name and
//! offers Keep Mine, Use Disk and Show Diff for the selected item and for all.

use bevel::{
    BorderStyle, Button, Column, FormId, Handle, Label, ListItem, ListView, Memo, ScrollBars, Ui,
};

use crate::msg::{Msg, WatchMsg};

/// How the dialog was opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangedOnDiskMode {
    /// External file changes arrived while the project had unsaved edits.
    External,
    /// Ctrl+S found newer disk versions that it would overwrite.
    Save,
}

/// One conflicting path shown in the dialog.
#[derive(Debug, Clone)]
pub struct ChangedOnDiskItem {
    pub path: String,
    pub display: String,
    pub reason: String,
}

/// State and widget handles of the Changed on Disk dialog.
#[derive(Debug)]
pub struct ChangedOnDiskDialog {
    pub form: FormId,
    pub list: Handle<ListView<Msg>>,
    pub keep: Handle<Button<Msg>>,
    pub use_disk: Handle<Button<Msg>>,
    pub show_diff: Handle<Button<Msg>>,
    pub keep_all: Handle<Button<Msg>>,
    pub use_all: Handle<Button<Msg>>,
    pub cancel: Handle<Button<Msg>>,
    pub heading: Handle<Label>,
    pub status: Handle<Label>,
    pub diff: Handle<Memo<Msg>>,
    pub items: Vec<ChangedOnDiskItem>,
    pub selected: usize,
    pub mode: ChangedOnDiskMode,
    pub showing_diff: bool,
    pub diff_text: String,
}

impl ChangedOnDiskDialog {
    #[allow(dead_code)]
    pub fn selected_item(&self) -> Option<&ChangedOnDiskItem> {
        self.items.get(self.selected)
    }

    pub fn is_save(&self) -> bool {
        self.mode == ChangedOnDiskMode::Save
    }
}

pub(crate) fn show_changed_on_disk_dialog(
    ui: &mut Ui<Msg>,
    owner: FormId,
    mode: ChangedOnDiskMode,
    heading: &str,
    items: Vec<ChangedOnDiskItem>,
) -> ChangedOnDiskDialog {
    let width = 640;
    let height = 540;
    let mut form = ui
        .form()
        .caption("Changed on Disk")
        .size(width, height)
        .border(BorderStyle::Dialog)
        .modal(owner)
        .centered()
        .on_result(|result| {
            let _ = result;
            Msg::Watch(WatchMsg::ChangedOnDiskClosed)
        });
    let heading_label = form.add(
        Label::new(heading)
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(14, 12, width - 28, 36),
    );
    let list = form.add(
        ListView::new()
            .row_height(crate::list_style::TEXT_ROW_HEIGHT)
            .accessible_name("Changed items")
            .row_select(true)
            .show_header(true)
            .column(Column::new("Item").width(width - 48))
            .bounds(12, 54, width - 24, 132)
            .on_change(|row| Msg::Watch(WatchMsg::ChangedOnDiskSelect(row.unwrap_or(0)))),
    );
    let status = form.add(
        Label::new("")
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(14, 192, width - 28, 32),
    );
    let keep = form.add(
        Button::new("Keep Mine")
            .accessible_name("Keep Mine")
            .bounds(14, 232, 108, 23)
            .on_click(Msg::Watch(WatchMsg::ChangedOnDiskKeep)),
    );
    let use_disk = form.add(
        Button::new("Use Disk")
            .accessible_name("Use Disk")
            .bounds(130, 232, 108, 23)
            .on_click(Msg::Watch(WatchMsg::ChangedOnDiskUse)),
    );
    let show_diff = form.add(
        Button::new("Show Diff")
            .accessible_name("Show Diff")
            .bounds(246, 232, 108, 23)
            .on_click(Msg::Watch(WatchMsg::ChangedOnDiskShowDiff)),
    );
    let keep_all = form.add(
        Button::new("Keep All Mine")
            .accessible_name("Keep All Mine")
            .bounds(14, 264, 132, 23)
            .on_click(Msg::Watch(WatchMsg::ChangedOnDiskKeepAll)),
    );
    let use_all = form.add(
        Button::new("Use All Disk")
            .accessible_name("Use All Disk")
            .bounds(154, 264, 132, 23)
            .on_click(Msg::Watch(WatchMsg::ChangedOnDiskUseAll)),
    );
    let diff = form.add(
        Memo::new("Choose Show Diff to compare your version with the version on disk.")
            .read_only(true)
            .word_wrap(false)
            .scroll_bars(ScrollBars::Both)
            .accessible_name("Differences")
            .bounds(12, 302, width - 24, 190),
    );
    let cancel = form.add(
        Button::new("Cancel")
            .accessible_name("Cancel")
            .cancel(true)
            .bounds(width - 14 - 84, height - 40, 84, 23)
            .on_click(Msg::Watch(WatchMsg::ChangedOnDiskCancel)),
    );
    let mut dialog = ChangedOnDiskDialog {
        form: form.id(),
        list,
        keep,
        use_disk,
        show_diff,
        keep_all,
        use_all,
        cancel,
        heading: heading_label,
        status,
        diff,
        items,
        selected: 0,
        mode,
        showing_diff: false,
        diff_text: "Choose Show Diff to compare your version with the version on disk.".to_owned(),
    };
    refresh_changed_on_disk_dialog(ui, &mut dialog);
    dialog
}

/// Rebuilds the item list and selected-item controls from the dialog state.
pub(crate) fn refresh_changed_on_disk_dialog(ui: &mut Ui<Msg>, dialog: &mut ChangedOnDiskDialog) {
    let rows: Vec<ListItem> = dialog
        .items
        .iter()
        .map(|item| ListItem::new(item.display.clone()).hint(item.reason.clone()))
        .collect();
    ui[dialog.list].set_items(rows);
    let has_items = !dialog.items.is_empty();
    if has_items {
        dialog.selected = dialog.selected.min(dialog.items.len() - 1);
        if ui[dialog.list].selection() != Some(dialog.selected) {
            ui[dialog.list].select(Some(dialog.selected));
        }
    } else {
        dialog.selected = 0;
        ui[dialog.list].select(None);
    }
    let count = dialog.items.len();
    ui[dialog.status].set_caption(if count == 0 {
        String::new()
    } else if let Some(item) = dialog.items.get(dialog.selected) {
        item.reason.clone()
    } else {
        format!("{count} changed item(s)")
    });
    for (button, enabled) in [
        (dialog.keep, has_items),
        (dialog.use_disk, has_items),
        (dialog.show_diff, has_items),
        (dialog.keep_all, has_items),
        (dialog.use_all, has_items),
    ] {
        ui[button].set_enabled(enabled);
    }
    ui[dialog.diff].set_text(dialog.diff_text.clone());
    let _ = dialog.heading;
    let _ = dialog.cancel;
}
