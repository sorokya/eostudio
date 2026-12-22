//! One "Changed on Disk" dialog for external edits and Save conflicts
//! (r2-files finding 2). Lists every conflicting item by display name and
//! offers Keep Mine, Use Disk and Show Diff for the selected item and for all.

use bevel::{
    Anchors, BorderStyle, Button, Column, FormId, Handle, Label, ListItem, ListView, Memo,
    ScrollBars, Ui,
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
    /// Hash of the disk bytes when the conflict was shown, accepted as the
    /// baseline if the user chooses Keep Mine.
    pub disk_hash: Option<String>,
}

/// Content of the Show Diff preview.
#[derive(Debug, Clone)]
pub enum DiffContent {
    /// Plain text lines or a short binary/size explanation.
    Text(String),
    /// Field rows: `(label, Mine, On Disk)`.
    Table(Vec<(String, String, String)>),
}

impl Default for DiffContent {
    fn default() -> Self {
        Self::Text("Choose Show Diff to compare your version with the version on disk.".to_owned())
    }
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
    pub status: Handle<Label>,
    pub diff: Handle<Memo<Msg>>,
    pub diff_list: Handle<ListView<Msg>>,
    pub items: Vec<ChangedOnDiskItem>,
    pub selected: usize,
    pub mode: ChangedOnDiskMode,
    pub showing_diff: bool,
    pub diff_content: DiffContent,
}

impl ChangedOnDiskDialog {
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
    let metrics = ui.theme_metrics();
    let border = metrics.fixed_border_width.max(0);
    let caption_height = if metrics.fixed_caption_height > 0 {
        metrics.fixed_caption_height
    } else {
        metrics.caption_height
    };
    let client_height = (height - (2 * border + caption_height + 1)).max(260);
    let list_width = width - 24;
    let usable = list_width - 4;
    let mut form = ui
        .form()
        .caption("Changed on Disk")
        .size(width, height)
        .border(BorderStyle::Dialog)
        .modal(owner)
        .centered()
        .on_result(|_| Msg::Watch(WatchMsg::ChangedOnDiskClosed));
    form.add(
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
            .column(Column::new("Item").width(usable))
            .bounds(12, 54, list_width, 132)
            .on_change(|row| Msg::Watch(WatchMsg::ChangedOnDiskSelect(row.unwrap_or(0)))),
    );
    let status = form.add(
        Label::new("")
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(14, 192, width - 28, 32),
    );
    let keep = form.add(
        Button::new("&Keep Mine")
            .default(true)
            .accessible_name("Keep Mine")
            .bounds(14, 232, 108, 23)
            .on_click(Msg::Watch(WatchMsg::ChangedOnDiskKeep)),
    );
    let use_disk = form.add(
        Button::new("&Use Disk")
            .accessible_name("Use Disk")
            .bounds(130, 232, 108, 23)
            .on_click(Msg::Watch(WatchMsg::ChangedOnDiskUse)),
    );
    let show_diff = form.add(
        Button::new("Show &Diff")
            .accessible_name("Show Diff")
            .bounds(246, 232, 108, 23)
            .on_click(Msg::Watch(WatchMsg::ChangedOnDiskShowDiff)),
    );
    let keep_all = form.add(
        Button::new("Keep Mine for &All")
            .accessible_name("Keep Mine for All")
            .bounds(14, 264, 150, 23)
            .on_click(Msg::Watch(WatchMsg::ChangedOnDiskKeepAll)),
    );
    let use_all = form.add(
        Button::new("Use Disk for A&ll")
            .accessible_name("Use Disk for All")
            .bounds(172, 264, 150, 23)
            .on_click(Msg::Watch(WatchMsg::ChangedOnDiskUseAll)),
    );
    let cancel_y = client_height - 12 - 23;
    let diff_y = 298;
    let diff_height = (cancel_y - 10 - diff_y).max(40);
    let diff = form.add(
        Memo::new("")
            .read_only(true)
            .word_wrap(false)
            .scroll_bars(ScrollBars::Both)
            .accessible_name("Difference lines")
            .bounds(12, diff_y, list_width, diff_height),
    );
    let field_width = 160;
    let value_width = (usable - field_width) / 2;
    let diff_list = form.add(
        ListView::new()
            .row_height(crate::list_style::TEXT_ROW_HEIGHT)
            .accessible_name("Differences")
            .show_header(true)
            .visible(false)
            .column(Column::new("Field").width(field_width))
            .column(Column::new("Mine").width(value_width))
            .column(Column::new("On Disk").width(usable - field_width - value_width))
            .bounds(12, diff_y, list_width, diff_height),
    );
    form.add(
        Button::new("&Cancel")
            .accessible_name("Cancel")
            .cancel(true)
            .bounds(width - 14 - 84, cancel_y, 84, 23)
            .anchors(Anchors::RIGHT | Anchors::BOTTOM)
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
        status,
        diff,
        diff_list,
        items,
        selected: 0,
        mode,
        showing_diff: false,
        diff_content: DiffContent::default(),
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
    match &dialog.diff_content {
        DiffContent::Text(text) => {
            ui[dialog.diff].set_visible(true);
            ui[dialog.diff].set_text(text.clone());
            ui[dialog.diff_list].set_visible(false);
        }
        DiffContent::Table(rows) => {
            ui[dialog.diff].set_visible(false);
            ui[dialog.diff_list].set_visible(true);
            let items: Vec<ListItem> = rows
                .iter()
                .map(|(field, mine, disk)| {
                    ListItem::new(field.clone())
                        .subitem(mine.clone())
                        .subitem(disk.clone())
                })
                .collect();
            ui[dialog.diff_list].set_items(items);
        }
    }
}
