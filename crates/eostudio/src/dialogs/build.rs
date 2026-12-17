//! Build dialog (M11 C): choose one export target or Build All.

use bevel::{BorderStyle, Button, Column, FormId, Handle, Label, ListItem, ListView, Ui};
use eostudio_core::project::Target;

use crate::app::App;
use crate::dialogs::messages::WorkMsg;
use crate::msg::Msg;

pub struct BuildDialog {
    pub form: FormId,
    #[allow(dead_code)] // kept for tests and list navigation
    pub list: Handle<ListView<Msg>>,
    pub summary: Handle<Label>,
    #[allow(dead_code)] // read by tests and focus handling
    pub ok: Handle<Button<Msg>>,
    #[allow(dead_code)] // kept for tests and Build All handling
    pub all: Handle<Button<Msg>>,
    pub names: Vec<String>,
    pub targets: Vec<Target>,
    pub selected: usize,
}

impl BuildDialog {
    pub fn selected_name(&self) -> Option<String> {
        self.names.get(self.selected).cloned()
    }
}

pub fn show_build_dialog(
    ui: &mut Ui<Msg>,
    owner: FormId,
    targets: &[(String, Target)],
) -> BuildDialog {
    let width = 640;
    let height = 340;
    let mut form = ui
        .form()
        .caption("Build Project")
        .size(width, height)
        .border(BorderStyle::Dialog)
        .modal(owner)
        .centered()
        .on_result(|result| Msg::Work(WorkMsg::BuildResult(result)));
    form.add(
        Label::new(
            "Build one named export target or every target in order. Progress is written to Output; \
             validation errors ask before overriding, and the loss report opens in a tab.",
        )
        .show_accel_char(false)
        .word_wrap(true)
        .bounds(12, 10, width - 24, 32),
    );
    let items: Vec<ListItem> = targets
        .iter()
        .map(|(name, target)| {
            ListItem::new(name.clone())
                .subitem(target.format.as_str())
                .subitem(target.output.clone())
                .subitem(target.id_policy.as_str())
        })
        .collect();
    let list = form.add(
        ListView::new()
            .row_select(true)
            .show_header(true)
            .column(Column::new("Target").width(120))
            .column(Column::new("Format").width(80))
            .column(Column::new("Output").width(270))
            .column(Column::new("Id policy").width(100))
            .items(items)
            .bounds(12, 48, width - 24, 202)
            .on_change(|row| Msg::Work(WorkMsg::BuildSelect(row.unwrap_or(0)))),
    );
    if !targets.is_empty() {
        form.ui()[list].select(Some(0));
    }
    let summary = form.add(
        Label::new("")
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(12, 254, width - 24, 30),
    );
    let has_targets = !targets.is_empty();
    let all = form.add(
        Button::new("Build &All")
            .enabled(has_targets)
            .bounds(12, height - 53, 92, 23)
            .on_click(Msg::Work(WorkMsg::BuildStartAll)),
    );
    let ok = form.add(
        Button::new("&Build")
            .default(true)
            .enabled(has_targets)
            .bounds(width - 12 - 82 - 8 - 78, height - 53, 82, 23)
            .on_click(Msg::Work(WorkMsg::BuildStart)),
    );
    form.add(
        Button::new("Cancel")
            .cancel(true)
            .modal_result(bevel::ModalResult::Cancel)
            .bounds(width - 12 - 78, height - 53, 78, 23),
    );
    let dialog = BuildDialog {
        form: form.id(),
        list,
        summary,
        ok,
        all,
        names: targets.iter().map(|(name, _)| name.clone()).collect(),
        targets: targets.iter().map(|(_, target)| target.clone()).collect(),
        selected: 0,
    };
    refresh_summary(ui, &dialog);
    dialog
}

fn refresh_summary(ui: &mut Ui<Msg>, dialog: &BuildDialog) {
    let text = if dialog.targets.is_empty() {
        "No build targets. Use Build > Manage targets… to add one.".to_owned()
    } else if let Some(target) = dialog.targets.get(dialog.selected) {
        let schema = target
            .server_schema
            .map(|schema| format!(", migrations for {schema}"))
            .unwrap_or_default();
        format!(
            "Target {}: format {}, output {}, id policy {}, target game version {}{}.",
            dialog
                .names
                .get(dialog.selected)
                .map(String::as_str)
                .unwrap_or(""),
            target.format,
            target.output,
            target.id_policy,
            target.target_game_version,
            schema
        )
    } else {
        String::new()
    };
    ui[dialog.summary].set_caption(text);
}

impl App {
    pub(crate) fn handle_build_dialog_only(&mut self, ui: &mut Ui<Msg>, message: WorkMsg) {
        if let WorkMsg::BuildSelect(row) = message
            && let Some(dialog) = self.build_dialog.as_mut()
        {
            dialog.selected = row.min(dialog.names.len().saturating_sub(1));
            refresh_summary(ui, dialog);
        }
    }

    pub(crate) fn open_build_dialog(&mut self, ui: &mut Ui<Msg>) {
        if self.build_dialog.is_some() {
            return;
        }
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let targets: Vec<(String, Target)> = open
            .project
            .manifest
            .targets
            .iter()
            .map(|(name, target)| (name.clone(), target.clone()))
            .collect();
        let dialog = show_build_dialog(ui, self.form, &targets);
        self.build_dialog = Some(dialog);
    }
}
