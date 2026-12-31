//! Build dialog (M11 C): choose one export target or Build All.

use bevel::{
    Anchors, BorderStyle, Button, Column, FormId, Handle, Label, ListItem, ListView, ModalResult,
    Ui,
};
use eostudio_core::project::{Target, TargetFormat};

use crate::app::App;
use crate::dialogs::messages::WorkMsg;
use crate::msg::{MenuMsg, Msg};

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
    pub game_version: String,
}

impl BuildDialog {
    pub fn selected_name(&self) -> Option<String> {
        self.names.get(self.selected).cloned()
    }
}

pub(crate) fn target_format_label(format: TargetFormat) -> &'static str {
    crate::display::target_name(format)
}

pub(crate) fn target_summary(target: &Target, game_version: &str) -> String {
    let ids = match target.id_policy {
        eostudio_core::idlock::IdPolicy::Stable => "Existing numeric IDs are kept",
        eostudio_core::idlock::IdPolicy::Compact => "Numeric IDs are renumbered in key order",
    };
    let migrations = target
        .server_schema
        .map(|schema| {
            format!(
                " Writes SQL migration scripts for {}.",
                crate::display::server_schema_label(schema)
            )
        })
        .unwrap_or_default();
    format!(
        "{}: writes to {} (game version {}).\n{ids}.{migrations}",
        target_format_label(target.format),
        target.output,
        game_version
    )
}

pub fn show_build_dialog(
    ui: &mut Ui<Msg>,
    owner: FormId,
    targets: &[(String, Target)],
    game_version: &str,
) -> BuildDialog {
    let width = 700;
    let list_width = width - 24;
    let usable = list_width - 4;
    let metrics = ui.theme_metrics();
    let row_h = crate::list_style::TEXT_ROW_HEIGHT;
    let list_height = (metrics.field_border.max(0) * 2
        + metrics.header_height
        + targets.len() as i32 * row_h
        + 4)
    .clamp(44, 240);
    let summary_y = 48 + list_height + 8;
    let summary_height = 48;
    let buttons_y = summary_y + summary_height + 10;
    let height = buttons_y + 23 + 12;
    let mut form = ui
        .form()
        .caption("Build Project")
        .client_size(width, height)
        .border(BorderStyle::ResizableDialog)
        .modal(owner)
        .centered()
        .on_result(|result| Msg::Work(WorkMsg::BuildResult(result)));
    form.add(
        Label::new(
            "Choose a target to build, or build every target in order. Details are written to Output.",
        )
        .show_accel_char(false)
        .word_wrap(true)
        .bounds(14, 12, width - 28, 30)
        .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP),
    );
    let items: Vec<ListItem> = targets
        .iter()
        .map(|(_name, target)| {
            let label = target_format_label(target.format);
            ListItem::new(label)
                .subitem(target.output.clone())
                .hint(target_summary(target, game_version))
        })
        .collect();
    let list = form.add(
        ListView::new()
            .row_height(crate::list_style::TEXT_ROW_HEIGHT)
            .with_accessible_name("Build targets")
            .row_select(true)
            .show_header(true)
            .column(Column::new("Target").with_width(180))
            .column(Column::new("Output").with_width(usable - 180))
            .items(items)
            .bounds(12, 48, list_width, list_height)
            .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP | Anchors::BOTTOM)
            .on_change(|row| Msg::Work(WorkMsg::BuildSelect(row.unwrap_or(0)))),
    );
    if !targets.is_empty() {
        form.ui()[list].set_selected(Some(0));
        form.ui().focus(list);
    }
    let summary = form.add(
        Label::new("")
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(14, summary_y, width - 28, summary_height)
            .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::BOTTOM),
    );
    let has_targets = !targets.is_empty();
    form.add(
        Button::new("&Manage Targets\u{2026}")
            .bounds(14, buttons_y, 124, 23)
            .anchors(Anchors::LEFT | Anchors::BOTTOM)
            .on_click(Msg::Menu(MenuMsg::ManageTargets)),
    );
    let all = form.add(
        Button::new("Build &All")
            .enabled(has_targets)
            .bounds(146, buttons_y, 92, 23)
            .anchors(Anchors::LEFT | Anchors::BOTTOM)
            .on_click(Msg::Work(WorkMsg::BuildStartAll)),
    );
    let ok = form.add(
        Button::new("&Build")
            .default(true)
            .enabled(has_targets)
            .bounds(width - 14 - 82 - 8 - 78, buttons_y, 82, 23)
            .anchors(Anchors::RIGHT | Anchors::BOTTOM)
            .on_click(Msg::Work(WorkMsg::BuildStart)),
    );
    form.add(
        Button::new("Cancel")
            .cancel(true)
            .modal_result(bevel::ModalResult::Cancel)
            .bounds(width - 14 - 78, buttons_y, 78, 23)
            .anchors(Anchors::RIGHT | Anchors::BOTTOM),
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
        game_version: game_version.to_owned(),
    };
    refresh_summary(ui, &dialog);
    dialog
}

fn refresh_summary(ui: &mut Ui<Msg>, dialog: &BuildDialog) {
    let text = if dialog.targets.is_empty() {
        "No build targets yet. Choose Manage Targets to restore the defaults.".to_owned()
    } else if let Some(target) = dialog.targets.get(dialog.selected) {
        target_summary(target, &dialog.game_version)
    } else {
        String::new()
    };
    ui[dialog.summary].set_caption(text);
}

/// Confirmation shown when validation errors block a build: Build Anyway / Cancel.
pub fn show_build_blocked_dialog(ui: &mut Ui<Msg>, owner: FormId, text: &str) -> FormId {
    let width = 560;
    let line_count = text.lines().count().max(1) as i32;
    let body_height = (line_count * 16 + 10).clamp(56, 220);
    let buttons_y = 16 + body_height + 14;
    let height = buttons_y + 23 + 12;
    let mut form = ui
        .form()
        .caption("Validation Errors")
        .client_size(width, height)
        .border(BorderStyle::Dialog)
        .modal(owner)
        .centered()
        .on_result(|result| Msg::Work(WorkMsg::BuildOverrideResult(result)));
    form.add(
        Label::new(text)
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(16, 16, width - 32, body_height),
    );
    form.add(
        Button::new("&Show Problems")
            .on_click(Msg::Work(WorkMsg::BuildShowProblems))
            .bounds(16, buttons_y, 122, 23),
    );
    form.add(
        Button::new("&Build Anyway")
            .modal_result(ModalResult::Yes)
            .bounds(width - 16 - 110 - 8 - 78, buttons_y, 110, 23),
    );
    let cancel = form.add(
        Button::new("Cancel")
            .default(true)
            .cancel(true)
            .modal_result(ModalResult::Cancel)
            .bounds(width - 16 - 78, buttons_y, 78, 23),
    );
    form.ui().focus(cancel);
    form.id()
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
        if self.open.is_none() {
            return;
        }
        let committed = self.commit_focused_edit(ui);
        crate::editor::grid_ops::finish_pending_row(self, ui);
        if self.block_save_if_invalid(ui) || !committed {
            return;
        }
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let names = eostudio_core::project::ordered_target_names(&open.project.manifest.targets);
        let targets: Vec<(String, Target)> = names
            .into_iter()
            .filter_map(|name| {
                open.project
                    .manifest
                    .targets
                    .get(&name)
                    .map(|target| (name.clone(), target.clone()))
            })
            .collect();
        let game_version = open.project.manifest.target_game_version().to_owned();
        let dialog = show_build_dialog(ui, self.form, &targets, &game_version);
        self.build_dialog = Some(dialog);
    }
}
