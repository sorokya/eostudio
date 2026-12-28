//! Unsaved-changes prompt shared by document close, Close Project and Exit:
//! lists what would be lost and offers Save / Don't Save / Cancel.

use bevel::{BorderStyle, Button, FormId, Label, ModalResult, Ui};

use crate::msg::{DocumentMsg, MenuMsg, Msg};

/// Which pending action the answer applies to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnsavedAction {
    /// Close one open document (`ClosePromptResult`).
    Document,
    /// Close All / Close Others (`CloseBulkPromptResult`).
    CloseDocuments,
    /// Close the whole project (`ProjectClosePromptResult`).
    ProjectClose,
    /// Quit the application (`ExitPromptResult`).
    Exit,
    /// Open or create another project (`SwitchPromptResult`).
    Switch,
    /// Import into the open project (`ImportPromptResult`).
    Import,
}

/// Shows the unsaved-changes prompt. `items` lists the unsaved documents or a
/// single descriptive line for project-level edits.
pub fn show_unsaved_dialog(
    ui: &mut Ui<Msg>,
    owner: FormId,
    heading: &str,
    items: &[String],
    action: UnsavedAction,
) -> FormId {
    let width = 520;
    let shown = items.len().min(8);
    let hidden = items.len().saturating_sub(shown);
    let mut list_text = items
        .iter()
        .take(shown)
        .map(|item| format!("  \u{2022} {item}"))
        .collect::<Vec<_>>()
        .join("\n");
    if hidden > 0 {
        if !list_text.is_empty() {
            list_text.push('\n');
        }
        list_text.push_str(&format!("  \u{2026} and {hidden} more"));
    }
    let list_height = ((shown + usize::from(hidden > 0)) as i32 * 17 + 6).max(22);
    let heading_y = 14;
    let list_y = 40;
    let buttons_y = list_y + list_height + 12;
    let height = buttons_y + 23 + 32;

    let mut form = ui
        .form()
        .caption("Unsaved Changes")
        .client_size(width, height)
        .border(BorderStyle::Dialog)
        .modal(owner)
        .centered()
        .on_result(move |result| match action {
            UnsavedAction::Document => Msg::Document(DocumentMsg::ClosePromptResult(result)),
            UnsavedAction::CloseDocuments => {
                Msg::Document(DocumentMsg::CloseBulkPromptResult(result))
            }
            UnsavedAction::ProjectClose => {
                Msg::Document(DocumentMsg::ProjectClosePromptResult(result))
            }
            UnsavedAction::Exit => Msg::Document(DocumentMsg::ExitPromptResult(result)),
            UnsavedAction::Switch => Msg::Menu(MenuMsg::SwitchPromptResult(result)),
            UnsavedAction::Import => Msg::Work(
                crate::dialogs::messages::WorkMsg::ImportPromptResult(result),
            ),
        });
    form.add(
        Label::new(heading)
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(14, heading_y, width - 28, 22),
    );
    form.add(
        Label::new(list_text)
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(18, list_y, width - 36, list_height),
    );
    let cancel_x = width - 12 - 78;
    let dont_x = cancel_x - 8 - 96;
    let save_x = dont_x - 8 - 75;
    let save = form.add(
        Button::new("&Save")
            .default(true)
            .modal_result(ModalResult::Yes)
            .bounds(save_x, buttons_y, 75, 23),
    );
    form.add(
        Button::new("Do&n't Save")
            .modal_result(ModalResult::No)
            .bounds(dont_x, buttons_y, 96, 23),
    );
    form.add(
        Button::new("Cancel")
            .cancel(true)
            .modal_result(ModalResult::Cancel)
            .bounds(cancel_x, buttons_y, 78, 23),
    );
    form.ui().focus(save);
    form.id()
}
