//! The "Could Not Open Project" dialog shown when `eostudio.toml` or a schema
//! cannot be read. Shows the file, line and reason, with Open File and Open
//! Folder actions.

use std::path::Path;

use bevel::{Anchors, BorderStyle, Button, FormId, Label, Ui};

use crate::msg::{HelpMsg, Msg};

pub(crate) fn show_open_error_dialog(
    ui: &mut Ui<Msg>,
    owner: FormId,
    details: &crate::msg::OpenErrorInfo,
) -> FormId {
    let width = 540;
    let height = 260;
    let metrics = ui.theme_metrics();
    let border = metrics.fixed_border_width.max(0);
    let caption_height = if metrics.fixed_caption_height > 0 {
        metrics.fixed_caption_height
    } else {
        metrics.caption_height
    };
    let client_height = (height - (2 * border + caption_height + 1)).max(200);
    let mut form = ui
        .form()
        .caption("Could Not Open Project")
        .size(width, height)
        .border(BorderStyle::Dialog)
        .modal(owner)
        .centered()
        .on_result(|_| Msg::Help(HelpMsg::OpenErrorClosed));
    let file_text = if details.file.is_empty() {
        "eostudio.toml".to_owned()
    } else {
        details.file.clone()
    };
    let file_display = {
        let normalized = file_text.replace('\\', "/");
        if let Some(index) = normalized.rfind("/schema/") {
            normalized[index + 1..].to_owned()
        } else if normalized.ends_with("eostudio.toml") {
            "eostudio.toml".to_owned()
        } else {
            Path::new(&file_text)
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| file_text.clone())
        }
    };
    form.add(
        Label::new("Could not open the project:")
            .show_accel_char(false)
            .bold(true)
            .bounds(14, 14, width - 28, 18),
    );
    form.add(
        Label::new(format!("File: {file_display}"))
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(14, 40, width - 28, 20),
    );
    let mut y = 64;
    if let Some(line) = details.line {
        form.add(
            Label::new(format!("Line: {line}"))
                .show_accel_char(false)
                .bounds(14, y, width - 28, 18),
        );
        y += 20;
    }
    let buttons_y = client_height - 12 - 23;
    let reason_height = (buttons_y - 12 - y).max(40);
    form.add(
        Label::new(format!("Reason: {}", details.reason))
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(14, y, width - 28, reason_height),
    );
    let allow_file = crate::external_open::can_open_file(&file_text);
    let open_file = allow_file.then(|| {
        form.add(
            Button::new("Open &File")
                .accessible_name("Open File")
                .bounds(14, buttons_y, 100, 23)
                .anchors(Anchors::LEFT | Anchors::BOTTOM)
                .on_click(Msg::Help(HelpMsg::OpenExternalFile(file_text.clone()))),
        )
    });
    let folder = if details.file.is_empty() {
        String::new()
    } else {
        Path::new(&details.file)
            .parent()
            .map(|parent| parent.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    let folder_x = if allow_file { 122 } else { 14 };
    let open_folder = form.add(
        Button::new("Open F&older")
            .accessible_name("Open Folder")
            .bounds(folder_x, buttons_y, 110, 23)
            .anchors(Anchors::LEFT | Anchors::BOTTOM)
            .on_click(Msg::Help(HelpMsg::OpenExternalFolder(folder))),
    );
    let ok = form.add(
        Button::new("&OK")
            .modal_result(bevel::ModalResult::Ok)
            .default(true)
            .cancel(true)
            .accessible_name("OK")
            .bounds(width - 14 - 84, buttons_y, 84, 23)
            .anchors(Anchors::RIGHT | Anchors::BOTTOM),
    );
    form.ui().focus(ok);
    let _ = (open_file, open_folder);
    form.id()
}
