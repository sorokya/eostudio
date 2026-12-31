//! Project > Update schemas from preset dialog: compares each project schema
//! with a built-in preset, lists additions/changes grouped by table with
//! checkboxes (additive checked by default, destructive unchecked with a
//! warning), and applies the selected changes as one undoable schema edit.

use std::collections::BTreeMap;

use bevel::{
    Anchors, BorderStyle, Button, CheckBox, ComboBox, ComboStyle, FormId, Handle, Label, ScrollBox,
    Ui,
};
use eostudio_core::edit::Command;
use eostudio_core::project::Project;
use eostudio_core::schema::presets;
use eostudio_core::schema_update::{self, SchemaUpdateItem, SchemaUpdatePlan};

use crate::app::App;
use crate::dialogs::messages::WorkMsg;
use crate::display;
use crate::msg::{HelpMsg, Msg};
use crate::shell::status;

pub struct SchemaUpdateDialog {
    pub form: FormId,
    #[allow(dead_code)] // kept for tests and dialog focus
    pub preset_combo: Handle<ComboBox<Msg>>,
    pub scroll: Handle<ScrollBox>,
    pub summary: Handle<Label>,
    pub ok: Handle<Button<Msg>>,
    pub apply_all: Handle<Button<Msg>>,
    pub check_all: Handle<Button<Msg>>,
    pub uncheck_all: Handle<Button<Msg>>,
    pub plan: SchemaUpdatePlan,
    pub selected: Vec<bool>,
    pub preset_index: usize,
    pub checks: Vec<Handle<CheckBox<Msg>>>,
    pub headings: Vec<Handle<Label>>,
    pub table_titles: BTreeMap<String, String>,
}

pub fn show_schema_update_dialog(
    ui: &mut Ui<Msg>,
    owner: FormId,
    project: &Project,
) -> SchemaUpdateDialog {
    let width = 900;
    let height = 560;
    let presets_list = presets::preset_names();
    let preset_index = presets_list
        .iter()
        .position(|name| *name == project.manifest.preset)
        .unwrap_or(0);
    let preset = presets_list
        .get(preset_index)
        .copied()
        .unwrap_or(presets::DEFAULT_PRESET);
    let plan = schema_update::plan(project, preset).unwrap_or_else(|_| SchemaUpdatePlan {
        preset: preset.to_owned(),
        items: Vec::new(),
    });
    let selected = plan.default_selection();
    let mut form = ui
        .form()
        .caption("Update Schemas from Preset")
        .client_size(width, height)
        .border(BorderStyle::ResizableDialog)
        .modal(owner)
        .centered()
        .on_result(|result| Msg::Work(WorkMsg::SchemaUpdateResult(result)));
    form.add(
        Label::new(
            "Compare project schemas with a built-in preset. Additions are checked; changes \
             that alter or remove existing data are unchecked and marked.",
        )
        .show_accel_char(false)
        .word_wrap(true)
        .bounds(14, 10, width - 28, 32)
        .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP),
    );
    form.add(Label::new("&Preset:").bounds(14, 50, 60, 14));
    let preset_combo = form.add(
        ComboBox::new()
            .with_accessible_name("Preset")
            .style(ComboStyle::DropDownList)
            .items(
                presets_list
                    .iter()
                    .map(|preset| display::game_version_label(preset)),
            )
            .with_selected(preset_index)
            .bounds(78, 46, 180, 21)
            .on_change(|row| Msg::Work(WorkMsg::SchemaUpdatePreset(row.unwrap_or(0)))),
    );
    let summary = form.add(
        Label::new("")
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(272, 46, width - 286, 32)
            .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP),
    );
    let scroll = form.add(
        ScrollBox::new()
            .bounds(14, 86, width - 28, height - 148)
            .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP | Anchors::BOTTOM),
    );
    let apply_all = form.add(
        Button::new("Apply &All")
            .with_hint("Apply every pending change in one undoable step.")
            .enabled(false)
            .bounds(width - 14 - 78 - 8 - 90, height - 35, 90, 23)
            .anchors(Anchors::RIGHT | Anchors::BOTTOM)
            .on_click(Msg::Work(WorkMsg::SchemaUpdateApplyAll)),
    );
    let ok = form.add(
        Button::new("&Apply Selected")
            .default(true)
            .enabled(false)
            .bounds(width - 14 - 78 - 8 - 90 - 8 - 118, height - 35, 118, 23)
            .anchors(Anchors::RIGHT | Anchors::BOTTOM)
            .on_click(Msg::Work(WorkMsg::SchemaUpdateApply)),
    );
    form.add(
        Button::new("Cancel")
            .cancel(true)
            .modal_result(bevel::ModalResult::Cancel)
            .bounds(width - 14 - 78, height - 35, 78, 23)
            .anchors(Anchors::RIGHT | Anchors::BOTTOM),
    );
    let check_all = form.add(
        Button::new("&Check All")
            .with_hint("Check every pending change.")
            .enabled(false)
            .bounds(14, height - 35, 86, 23)
            .anchors(Anchors::LEFT | Anchors::BOTTOM)
            .on_click(Msg::Work(WorkMsg::SchemaUpdateCheckAll)),
    );
    let uncheck_all = form.add(
        Button::new("&Uncheck All")
            .with_hint("Uncheck every pending change.")
            .enabled(false)
            .bounds(14 + 86 + 8, height - 35, 98, 23)
            .anchors(Anchors::LEFT | Anchors::BOTTOM)
            .on_click(Msg::Work(WorkMsg::SchemaUpdateUncheckAll)),
    );
    form.ui().focus(preset_combo);
    let mut dialog = SchemaUpdateDialog {
        form: form.id(),
        table_titles: project
            .schemas
            .keys()
            .map(|table| (table.clone(), display::table_title_in(Some(project), table)))
            .collect(),
        preset_combo,
        scroll,
        summary,
        ok,
        apply_all,
        check_all,
        uncheck_all,
        plan,
        selected,
        preset_index,
        checks: Vec::new(),
        headings: Vec::new(),
    };
    populate(ui, &mut dialog, project);
    dialog
}

fn kind_rank(category: &str) -> usize {
    match category {
        "Description" => 0,
        "Fields" => 1,
        "Hints" => 2,
        "Enums" => 3,
        "Flags" => 4,
        "Attributes" => 5,
        "Groups" => 6,
        "Layouts" => 7,
        "Maps" => 8,
        _ => 9,
    }
}

fn populate(ui: &mut Ui<Msg>, dialog: &mut SchemaUpdateDialog, project: &Project) {
    for handle in dialog.checks.drain(..) {
        ui.remove(handle);
    }
    for handle in dialog.headings.drain(..) {
        ui.remove(handle);
    }
    let mut y = 6i32;
    let grouped = dialog.plan.grouped();
    if grouped.is_empty() {
        let label = ui.add(
            dialog.scroll,
            Label::new("Project schemas already match the selected preset.")
                .show_accel_char(false)
                .bounds(8, y, 812, 18)
                .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP),
        );
        dialog.headings.push(label);
    }
    for (table, entries) in grouped {
        let title = display::table_title_in(Some(project), table);
        let heading = ui.add(
            dialog.scroll,
            Label::new(title)
                .show_accel_char(false)
                .bold(true)
                .bounds(6, y, 812, 18)
                .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP),
        );
        dialog.headings.push(heading);
        y += 22;
        let mut kinds: Vec<(&'static str, Vec<(usize, &SchemaUpdateItem)>)> = Vec::new();
        for (index, item) in entries {
            if let Some((_, group)) = kinds.iter_mut().find(|(kind, _)| *kind == item.category) {
                group.push((index, item));
            } else {
                kinds.push((item.category, vec![(index, item)]));
            }
        }
        kinds.sort_by_key(|(category, _)| kind_rank(category));
        for (category, entries) in kinds {
            let kind_heading = ui.add(
                dialog.scroll,
                Label::new(display::schema_update_kind(category))
                    .show_accel_char(false)
                    .bold(true)
                    .bounds(18, y, 800, 16)
                    .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP),
            );
            dialog.headings.push(kind_heading);
            y += 18;
            for (index, item) in entries {
                let mut caption = display::schema_update_description(project, item);
                if let Some(warning) = &item.warning {
                    caption.push_str(&format!(" \u{2014} {warning}"));
                }
                let mut detail = item.description.clone();
                if let Some(warning) = &item.warning {
                    detail.push('\n');
                    detail.push_str(warning);
                }
                let checked = dialog.selected.get(index).copied().unwrap_or(false);
                let check = ui.add(
                    dialog.scroll,
                    CheckBox::new(caption)
                        .with_hint(detail)
                        .checked(checked)
                        .bounds(32, y, 786, 17)
                        .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP)
                        .on_change(move |checked| {
                            Msg::Work(WorkMsg::SchemaUpdateToggle(index, checked))
                        }),
                );
                dialog.checks.push(check);
                y += 20;
            }
            y += 4;
        }
        y += 6;
    }
    refresh_summary(ui, dialog);
}

fn join_names(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [only] => only.clone(),
        [first, second] => format!("{first} and {second}"),
        many => {
            let (last, rest) = many.split_last().expect("non-empty");
            format!("{} and {last}", rest.join(", "))
        }
    }
}

fn refresh_summary(ui: &mut Ui<Msg>, dialog: &SchemaUpdateDialog) {
    let selected = dialog.selected.iter().filter(|selected| **selected).count();
    let total = dialog.plan.items.len();
    let preset = display::game_version_label(&dialog.plan.preset);
    let text = if total == 0 {
        format!("No differences from {preset}.")
    } else {
        let tables: Vec<String> = dialog
            .plan
            .grouped()
            .into_iter()
            .map(|(table, _)| {
                dialog
                    .table_titles
                    .get(table)
                    .cloned()
                    .unwrap_or_else(|| table.to_owned())
            })
            .collect();
        format!(
            "{selected} of {total} {} selected in {} ({preset}).",
            if total == 1 { "change" } else { "changes" },
            join_names(&tables)
        )
    };
    ui[dialog.summary].set_caption(text);
    ui[dialog.ok].set_enabled(selected > 0);
    ui[dialog.apply_all].set_enabled(total > 0);
    ui[dialog.check_all].set_enabled(total > 0);
    ui[dialog.uncheck_all].set_enabled(total > 0);
}

fn set_all_selected(ui: &mut Ui<Msg>, dialog: &mut SchemaUpdateDialog, checked: bool) {
    dialog.selected.fill(checked);
    for &check in &dialog.checks {
        ui[check].set_checked(checked);
    }
    refresh_summary(ui, dialog);
}

fn rebuild_for_preset(app: &App, ui: &mut Ui<Msg>, dialog: &mut SchemaUpdateDialog) {
    let presets_list = presets::preset_names();
    let preset = presets_list
        .get(dialog.preset_index)
        .copied()
        .unwrap_or(presets::DEFAULT_PRESET);
    let Some(open) = app.open.as_ref() else {
        return;
    };
    let plan = schema_update::plan(&open.project, preset);
    match plan {
        Ok(plan) => {
            dialog.selected = plan.default_selection();
            dialog.plan = plan;
        }
        Err(error) => {
            dialog.plan = SchemaUpdatePlan {
                preset: preset.to_owned(),
                items: Vec::new(),
            };
            dialog.selected.clear();
            ui[dialog.summary].set_caption(error.to_string());
        }
    }
    populate(ui, dialog, &open.project);
}

fn apply_selected(app: &mut App, ui: &mut Ui<Msg>, all: bool) {
    let Some(dialog) = app.schema_update_dialog.as_ref() else {
        return;
    };
    let plan = dialog.plan.clone();
    let selected = if all {
        vec![true; plan.items.len()]
    } else {
        dialog.selected.clone()
    };
    let Some(open) = app.open.as_ref() else {
        return;
    };
    let commands = match schema_update::build_commands(&open.project, &plan, &selected) {
        Ok(commands) => commands,
        Err(error) => {
            let message = format!("Schema update failed: {error}");
            app.log_output(ui, message.clone());
            status::set_message(ui, app.status, "Schema update failed");
            ui.message_dialog(
                app.form,
                "Could not update the schemas.\n\nNo changes were made. See Output for details.",
                "Update Schemas",
                bevel::MessageIcon::Error,
                bevel::MessageButtons::Ok,
                |_| Msg::Help(HelpMsg::MessageBoxClosed),
            );
            return;
        }
    };
    if commands.is_empty() {
        status::set_message(ui, app.status, "No schema changes selected");
        return;
    }
    let changed: Vec<String> = plan
        .grouped()
        .into_iter()
        .filter_map(|(table, entries)| {
            entries
                .iter()
                .any(|(index, _)| selected.get(*index).copied().unwrap_or(false))
                .then(|| {
                    open.project
                        .schema(table)
                        .and_then(|schema| schema.label.clone())
                        .unwrap_or_else(|| display::table_title(table))
                })
        })
        .collect();
    let command = Command::Composite(commands);
    match app.execute_project_command(ui, command) {
        Ok(notice) => {
            let count = selected.iter().filter(|checked| **checked).count();
            let message = format!(
                "Updated {} schema{} from {} ({} {} selected)",
                join_names(&changed),
                if changed.len() == 1 { "" } else { "s" },
                display::game_version_label(&plan.preset),
                count,
                if count == 1 { "change" } else { "changes" }
            );
            if let Some(notice) = notice {
                app.log_output(ui, format!("{message} ({notice})"));
            } else {
                app.log_output(ui, message.clone());
            }
            status::set_message(ui, app.status, message);
            if let Some(dialog) = app.schema_update_dialog.take() {
                ui.close(dialog.form);
            }
        }
        Err(error) => {
            let message = format!("Schema update failed: {error}");
            app.log_output(ui, message.clone());
            status::set_message(ui, app.status, "Schema update failed");
            ui.message_dialog(
                app.form,
                "Could not update the schemas.\n\nNo changes were made. See Output for details.",
                "Update Schemas",
                bevel::MessageIcon::Error,
                bevel::MessageButtons::Ok,
                |_| Msg::Help(HelpMsg::MessageBoxClosed),
            );
        }
    }
}

impl App {
    pub(crate) fn open_schema_update_dialog(&mut self, ui: &mut Ui<Msg>) {
        if self.schema_update_dialog.is_some() {
            return;
        }
        let Some(open) = self.open.as_ref() else {
            status::set_message(ui, self.status, "No project open");
            return;
        };
        let dialog = show_schema_update_dialog(ui, self.form, &open.project);
        self.schema_update_dialog = Some(dialog);
        status::set_message(ui, self.status, "Schema update dialog opened");
    }

    pub(crate) fn handle_schema_update_message(&mut self, ui: &mut Ui<Msg>, message: WorkMsg) {
        match message {
            WorkMsg::SchemaUpdatePreset(row) => {
                let max = presets::preset_names().len().saturating_sub(1);
                if let Some(dialog) = self.schema_update_dialog.as_mut() {
                    dialog.preset_index = row.min(max);
                }
                let Some(mut dialog) = self.schema_update_dialog.take() else {
                    return;
                };
                ui[dialog.preset_combo].set_selected(Some(dialog.preset_index));
                rebuild_for_preset(self, ui, &mut dialog);
                self.schema_update_dialog = Some(dialog);
            }
            WorkMsg::SchemaUpdateToggle(index, checked) => {
                let Some(dialog) = self.schema_update_dialog.as_mut() else {
                    return;
                };
                if let Some(slot) = dialog.selected.get_mut(index) {
                    *slot = checked;
                }
                refresh_summary(ui, dialog);
            }
            WorkMsg::SchemaUpdateCheckAll => {
                let Some(mut dialog) = self.schema_update_dialog.take() else {
                    return;
                };
                set_all_selected(ui, &mut dialog, true);
                self.schema_update_dialog = Some(dialog);
            }
            WorkMsg::SchemaUpdateUncheckAll => {
                let Some(mut dialog) = self.schema_update_dialog.take() else {
                    return;
                };
                set_all_selected(ui, &mut dialog, false);
                self.schema_update_dialog = Some(dialog);
            }
            WorkMsg::SchemaUpdateApply => apply_selected(self, ui, false),
            WorkMsg::SchemaUpdateApplyAll => apply_selected(self, ui, true),
            WorkMsg::SchemaUpdateResult(result) => {
                let _ = result;
                if let Some(dialog) = self.schema_update_dialog.take() {
                    ui.close(dialog.form);
                }
            }
            _ => {}
        }
    }
}
