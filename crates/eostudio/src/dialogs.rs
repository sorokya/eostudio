//! Small custom dialogs. The path prompt is isolated here so it can be replaced with
//! bevel's folder picker when B2 lands.

use bevel::{BorderStyle, Button, Edit, FormId, Label, ModalResult, Ui};

use crate::msg::{Msg, ProjectMsg};

/// Shows the modal path prompt for File > Open Project.
pub fn show_open_project_dialog(ui: &mut Ui<Msg>, owner: FormId, initial_path: &str) {
    let mut form = ui
        .form()
        .caption("Open Project")
        .size(460, 150)
        .border(BorderStyle::Dialog)
        .modal(owner)
        .centered()
        .on_result(|result| Msg::Project(ProjectMsg::OpenDialogResult(result)));
    form.add(Label::new("Project &folder:").bounds(12, 12, 150, 14));
    let edit = form.add(
        Edit::new(initial_path)
            .bounds(12, 28, 436, 21)
            .on_change(|text| Msg::Project(ProjectMsg::OpenDialogPath(text))),
    );
    form.add(
        Button::new("&OK")
            .default(true)
            .modal_result(ModalResult::Ok)
            .bounds(288, 100, 75, 23),
    );
    form.add(
        Button::new("Cancel")
            .cancel(true)
            .modal_result(ModalResult::Cancel)
            .bounds(372, 100, 75, 23),
    );
    form.ui().focus(edit);
}
