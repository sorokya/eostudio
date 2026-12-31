//! Manage Targets dialog (M11 C): edit the fixed build targets'
//! output folders, id policies and player-data migration options. Formats are
//! fixed by the target and the game version comes from the project schema
//! preset, so neither is a choice here.

use std::collections::BTreeMap;

use bevel::{
    Anchors, BorderStyle, Button, CheckBox, Column, ComboBox, ComboStyle, Edit, FormId, GroupBox,
    Handle, Label, ListItem, ListView, Ui,
};
use eostudio_core::idlock::IdPolicy;
use eostudio_core::keys::Key;
use eostudio_core::project::{
    ServerSchema, SqlEngine, Target, TargetFormat, default_targets, ordered_target_names,
};

use crate::app::App;
use crate::dialogs::messages::{FolderTarget, WorkMsg};
use crate::msg::Msg;
use crate::shell::status;

const SERVER_SCHEMAS: [Option<ServerSchema>; 4] = [
    None,
    Some(ServerSchema::EoVerity),
    Some(ServerSchema::Eoserv),
    Some(ServerSchema::Reoserv),
];

/// File-ID policy wording shared by the target list and the combo box.
const ID_POLICY_LABELS: [&str; 2] = [
    "Keep existing IDs (stable)",
    "Renumber in key order (compact)",
];

pub struct TargetsDialog {
    pub form: FormId,
    pub list: Handle<ListView<Msg>>,
    #[allow(dead_code)] // read by tests and focus handling
    pub target_label: Handle<Label>,
    pub output_edit: Handle<Edit<Msg>>,
    pub id_policy_combo: Handle<ComboBox<Msg>>,
    pub server_schema_combo: Handle<ComboBox<Msg>>,
    pub sqlite_check: Handle<CheckBox<Msg>>,
    pub mysql_check: Handle<CheckBox<Msg>>,
    pub validation: Handle<Label>,
    pub remove_button: Handle<Button<Msg>>,
    pub restore_button: Handle<Button<Msg>>,
    #[allow(dead_code)] // kept for tests and dialog focus
    pub ok: Handle<Button<Msg>>,
    pub pending: BTreeMap<String, Target>,
    pub original_outputs: BTreeMap<String, String>,
    pub project_root: String,
    pub protected_dirs: Vec<String>,
    pub protected_files: Vec<String>,
    pub names: Vec<String>,
    pub selected: Option<String>,
    pub output: String,
    pub id_policy_index: usize,
    pub server_schema_index: usize,
    pub sqlite: bool,
    pub mysql: bool,
    pub game_version: String,
}

fn schema_index_of(schema: Option<ServerSchema>) -> usize {
    SERVER_SCHEMAS
        .iter()
        .position(|s| *s == schema)
        .unwrap_or(0)
}

pub fn show_targets_dialog(
    ui: &mut Ui<Msg>,
    owner: FormId,
    targets: &BTreeMap<String, Target>,
    game_version: &str,
    project_root: &str,
    protected_dirs: &[String],
    protected_files: &[String],
) -> TargetsDialog {
    let width = 900;
    let list_width = width - 24 - 24;
    let metrics = ui.theme_metrics();
    let row_h = crate::list_style::TEXT_ROW_HEIGHT;
    let list_height = (metrics.field_border.max(0) * 2
        + metrics.header_height
        + targets.len() as i32 * row_h
        + 4)
    .clamp(44, 180);
    let targets_group_height = 60 + list_height;
    let settings_y = 44 + targets_group_height + 10;
    let settings_height = 196;
    let buttons_y = settings_y + settings_height + 12;
    let height = buttons_y + 23 + 12;
    let mut form = ui
        .form()
        .caption("Manage Targets")
        .client_size(width, height)
        .border(BorderStyle::ResizableDialog)
        .modal(owner)
        .centered()
        .on_result(|result| Msg::Work(WorkMsg::TargetsResult(result)));
    form.add(
        Label::new(
            "Each project builds Client, Vanilla Server, EOSERV Server, Deep Server and REOSERV Server. Choose a target to edit its output folder, file IDs or SQL migrations.",
        )
        .show_accel_char(false)
        .word_wrap(true)
        .bounds(14, 12, width - 28, 30)
        .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP),
    );
    let targets_group = form.add(
        GroupBox::new("Targets")
            .bounds(12, 46, width - 24, targets_group_height)
            .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP | Anchors::BOTTOM),
    );
    let output_width = (list_width - 4 - 110 - 200 - 245).max(120);
    let list = form.add_to(
        targets_group,
        ListView::new()
            .row_height(crate::list_style::TEXT_ROW_HEIGHT)
            .with_accessible_name("Targets")
            .row_select(true)
            .show_header(true)
            .column(Column::new("Target").with_width(110))
            .column(Column::new("Output").with_width(output_width))
            .column(Column::new("File IDs").with_width(200))
            .column(Column::new("Migrations").with_width(245))
            .bounds(12, 22, list_width, list_height)
            .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP | Anchors::BOTTOM)
            .on_change(|row| Msg::Work(WorkMsg::TargetsSelect(row.unwrap_or(usize::MAX)))),
    );
    let remove_button = form.add_to(
        targets_group,
        Button::new("&Remove")
            .bounds(12, list_height + 28, 82, 23)
            .anchors(Anchors::LEFT | Anchors::BOTTOM)
            .on_click(Msg::Work(WorkMsg::TargetsRemove)),
    );
    let restore_button = form.add_to(
        targets_group,
        Button::new("Restore &Defaults")
            .bounds(102, list_height + 28, 128, 23)
            .anchors(Anchors::LEFT | Anchors::BOTTOM)
            .on_click(Msg::Work(WorkMsg::TargetsRestoreDefaults)),
    );

    let settings = form.add(
        GroupBox::new("Target Settings")
            .bounds(12, settings_y, width - 24, settings_height)
            .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::BOTTOM),
    );
    let inner_right = width - 24 - 12;
    form.add_to(settings, Label::new("&Target:").bounds(12, 28, 60, 14));
    let target_label = form.add_to(
        settings,
        Label::new("")
            .show_accel_char(false)
            .bounds(80, 28, width - 24 - 24 - 80, 14),
    );
    form.add_to(settings, Label::new("&Output:").bounds(12, 60, 70, 14));
    let browse_x = inner_right - 100;
    let output_edit = form.add_to(
        settings,
        Edit::new("")
            .with_accessible_name("Output folder")
            .bounds(84, 56, browse_x - 8 - 84, 21)
            .on_change(|text| Msg::Work(WorkMsg::TargetsOutput(text))),
    );
    form.add_to(
        settings,
        Button::new("B&rowse\u{2026}")
            .bounds(browse_x, 55, 100, 23)
            .on_click(Msg::Work(WorkMsg::BrowseFolder(FolderTarget::TargetOutput))),
    );
    form.add_to(settings, Label::new("File &IDs:").bounds(12, 92, 70, 14));
    let id_policy_combo = form.add_to(
        settings,
        ComboBox::new()
            .with_accessible_name("File IDs")
            .style(ComboStyle::DropDownList)
            .items(ID_POLICY_LABELS)
            .with_selected(0)
            .bounds(84, 88, 220, 21)
            .on_change(|row| Msg::Work(WorkMsg::TargetsIdPolicy(row.unwrap_or(0)))),
    );
    form.add_to(
        settings,
        Label::new("SQL &Migrations:").bounds(330, 92, 92, 14),
    );
    let server_schema_combo = form.add_to(
        settings,
        ComboBox::new()
            .with_accessible_name("SQL migrations")
            .style(ComboStyle::DropDownList)
            .items([
                "(none)",
                crate::display::server_schema_label(ServerSchema::EoVerity),
                crate::display::server_schema_label(ServerSchema::Eoserv),
                crate::display::server_schema_label(ServerSchema::Reoserv),
            ])
            .with_selected(0)
            .bounds(426, 88, 220, 21)
            .on_change(|row| Msg::Work(WorkMsg::TargetsServerSchema(row.unwrap_or(0)))),
    );
    form.add_to(
        settings,
        Label::new("Migration Engines:")
            .show_accel_char(false)
            .bounds(12, 124, 130, 14),
    );
    let sqlite_check = form.add_to(
        settings,
        CheckBox::new("SQLite")
            .checked(true)
            .bounds(150, 120, 110, 17)
            .on_change(|checked| Msg::Work(WorkMsg::TargetsEngineSqlite(checked))),
    );
    let mysql_check = form.add_to(
        settings,
        CheckBox::new("MySQL / MariaDB")
            .checked(true)
            .bounds(270, 120, 160, 17)
            .on_change(|checked| Msg::Work(WorkMsg::TargetsEngineMysql(checked))),
    );
    let validation = form.add_to(
        settings,
        Label::new("")
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(12, 148, width - 24 - 24, 40)
            .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::BOTTOM),
    );
    let ok = form.add(
        Button::new("&OK")
            .default(true)
            .bounds(width - 14 - 75 - 8 - 78, height - 35, 75, 23)
            .anchors(Anchors::RIGHT | Anchors::BOTTOM)
            .on_click(Msg::Work(WorkMsg::TargetsCommit)),
    );
    form.add(
        Button::new("Cancel")
            .cancel(true)
            .modal_result(bevel::ModalResult::Cancel)
            .bounds(width - 14 - 78, height - 35, 78, 23)
            .anchors(Anchors::RIGHT | Anchors::BOTTOM),
    );
    let mut dialog = TargetsDialog {
        form: form.id(),
        list,
        target_label,
        output_edit,
        id_policy_combo,
        server_schema_combo,
        sqlite_check,
        mysql_check,
        validation,
        remove_button,
        restore_button,
        ok,
        pending: targets.clone(),
        original_outputs: targets
            .iter()
            .map(|(name, target)| (name.clone(), target.output.clone()))
            .collect(),
        project_root: project_root.to_owned(),
        protected_dirs: protected_dirs.to_vec(),
        protected_files: protected_files.to_vec(),
        names: Vec::new(),
        selected: None,
        output: String::new(),
        id_policy_index: 0,
        server_schema_index: 0,
        sqlite: true,
        mysql: true,
        game_version: game_version.to_owned(),
    };
    form.ui().focus(list);
    rebuild_list(ui, &mut dialog);
    if let Some(first) = dialog.names.first().cloned() {
        load_target(ui, &mut dialog, &first);
    } else {
        clear_fields(ui, &mut dialog);
    }
    dialog
}

pub(crate) fn update_dialog(ui: &mut Ui<Msg>, dialog: &TargetsDialog) {
    let has_selected = dialog
        .selected
        .as_ref()
        .is_some_and(|name| dialog.pending.contains_key(name));
    ui[dialog.remove_button].set_enabled(has_selected);
    let missing_defaults = default_targets()
        .keys()
        .any(|name| !dialog.pending.contains_key(name));
    ui[dialog.restore_button].set_enabled(missing_defaults);
    if !has_selected {
        // An empty list can still be committed; the empty-state text explains
        // how to bring the default targets back.
        ui[dialog.ok].set_enabled(true);
        return;
    }
    match validate_fields(dialog) {
        Ok(_) => ui[dialog.ok].set_enabled(true),
        Err(error) => {
            ui[dialog.validation].set_caption(error);
            ui[dialog.ok].set_enabled(false);
        }
    }
}

fn validate_fields(dialog: &TargetsDialog) -> Result<Target, String> {
    let name = dialog
        .selected
        .as_deref()
        .ok_or_else(|| "Choose a target to edit.".to_owned())?;
    let format = dialog
        .pending
        .get(name)
        .map(|target| target.format)
        .ok_or_else(|| "Choose a target to edit.".to_owned())?;
    if dialog.output.trim().is_empty() {
        return Err("Enter an output folder (relative to the project or absolute).".to_owned());
    }
    if let Err(refusal) = eostudio_core::project::check_output_target(
        &dialog.project_root,
        &dialog.output,
        &dialog.protected_dirs,
        &dialog.protected_files,
    ) {
        return Err(refusal.message().to_owned());
    }
    let id_policy = if dialog.id_policy_index == 0 {
        IdPolicy::Stable
    } else {
        IdPolicy::Compact
    };
    let is_client = format == TargetFormat::Client;
    let server_schema = if is_client {
        None
    } else {
        SERVER_SCHEMAS
            .get(dialog.server_schema_index)
            .copied()
            .flatten()
    };
    let mut engines = Vec::new();
    if server_schema.is_some() {
        if dialog.sqlite {
            engines.push(SqlEngine::Sqlite);
        }
        if dialog.mysql {
            engines.push(SqlEngine::Mysql);
        }
        if engines.is_empty() {
            return Err(
                "Choose at least one migration engine (SQLite or MySQL/MariaDB).".to_owned(),
            );
        }
    }
    Ok(Target {
        format,
        output: dialog.output.trim().to_owned(),
        id_policy,
        server_schema,
        engines,
    })
}

fn target_migrations_label(target: &Target) -> String {
    if target.format == TargetFormat::Client {
        return "(none)".to_owned();
    }
    let Some(schema) = target.server_schema else {
        return "(none)".to_owned();
    };
    let engines = if target.engines.is_empty() {
        "default".to_owned()
    } else {
        target
            .engines
            .iter()
            .map(|engine| match engine {
                SqlEngine::Sqlite => "SQLite",
                SqlEngine::Mysql => "MySQL",
            })
            .collect::<Vec<_>>()
            .join(" + ")
    };
    let label = crate::display::server_schema_label(schema);
    format!("{label} ({engines})")
}

fn id_policy_short(policy: IdPolicy) -> &'static str {
    match policy {
        IdPolicy::Stable => ID_POLICY_LABELS[0],
        IdPolicy::Compact => ID_POLICY_LABELS[1],
    }
}

fn rebuild_list(ui: &mut Ui<Msg>, dialog: &mut TargetsDialog) {
    dialog.names = ordered_target_names(&dialog.pending);
    let items: Vec<ListItem> = dialog
        .names
        .iter()
        .filter_map(|name| dialog.pending.get(name).map(|target| (name, target)))
        .map(|(_name, target)| {
            ListItem::new(crate::display::target_name(target.format))
                .subitem(target.output.clone())
                .subitem(id_policy_short(target.id_policy))
                .subitem(target_migrations_label(target))
                .hint(super::build::target_summary(target, &dialog.game_version))
        })
        .collect();
    ui[dialog.list].set_items(items);
    if let Some(selected) = dialog.selected.as_ref()
        && let Some(row) = dialog.names.iter().position(|name| name == selected)
    {
        ui[dialog.list].set_selected(Some(row));
    } else {
        ui[dialog.list].set_selected(None);
    }
}

fn load_target(ui: &mut Ui<Msg>, dialog: &mut TargetsDialog, name: &str) {
    let Some(target) = dialog.pending.get(name).cloned() else {
        return;
    };
    dialog.selected = Some(name.to_owned());
    dialog.output = target.output.clone();
    dialog.id_policy_index = if target.id_policy == IdPolicy::Compact {
        1
    } else {
        0
    };
    let is_client = target.format == TargetFormat::Client;
    dialog.server_schema_index = if is_client {
        0
    } else {
        schema_index_of(target.server_schema)
    };
    dialog.sqlite = !is_client
        && (target.engines.contains(&SqlEngine::Sqlite)
            || target.server_schema.is_none()
            || target.engines.is_empty());
    dialog.mysql = !is_client
        && (target.engines.contains(&SqlEngine::Mysql)
            || target.server_schema.is_none()
            || target.engines.is_empty());
    ui[dialog.target_label].set_caption(crate::display::target_name(target.format));
    ui[dialog.output_edit].set_text(dialog.output.clone());
    ui[dialog.output_edit].set_hint(dialog.output.clone());
    ui[dialog.output_edit].set_selection(0, 0);
    ui[dialog.id_policy_combo].set_selected(Some(dialog.id_policy_index));
    ui[dialog.server_schema_combo].set_selected(Some(dialog.server_schema_index));
    ui[dialog.sqlite_check].set_checked(dialog.sqlite);
    ui[dialog.mysql_check].set_checked(dialog.mysql);
    ui[dialog.server_schema_combo].set_enabled(!is_client);
    ui[dialog.sqlite_check].set_enabled(!is_client);
    ui[dialog.mysql_check].set_enabled(!is_client);
    ui[dialog.validation].set_caption(if is_client {
        "Client builds have no database."
    } else {
        ""
    });
    update_dialog(ui, dialog);
}

fn clear_fields(ui: &mut Ui<Msg>, dialog: &mut TargetsDialog) {
    dialog.selected = None;
    dialog.output.clear();
    dialog.id_policy_index = 0;
    dialog.server_schema_index = 0;
    dialog.sqlite = true;
    dialog.mysql = true;
    ui[dialog.target_label].set_caption("No target selected");
    ui[dialog.output_edit].set_text("");
    ui[dialog.output_edit].set_hint("");
    ui[dialog.id_policy_combo].set_selected(Some(0));
    ui[dialog.server_schema_combo].set_selected(Some(0));
    ui[dialog.sqlite_check].set_checked(false);
    ui[dialog.mysql_check].set_checked(false);
    ui[dialog.server_schema_combo].set_enabled(false);
    ui[dialog.sqlite_check].set_enabled(false);
    ui[dialog.mysql_check].set_enabled(false);
    ui[dialog.validation]
        .set_caption("All targets were removed. Choose Restore Defaults to bring them back.");
    update_dialog(ui, dialog);
}

fn apply_fields(ui: &mut Ui<Msg>, dialog: &mut TargetsDialog) {
    let Some(name) = dialog.selected.clone() else {
        update_dialog(ui, dialog);
        return;
    };
    match validate_fields(dialog) {
        Ok(target) => {
            let is_client = target.format == TargetFormat::Client;
            dialog.pending.insert(name, target);
            rebuild_list(ui, dialog);
            update_dialog(ui, dialog);
            ui[dialog.validation].set_caption(if is_client {
                "Client builds have no database."
            } else {
                "Changes saved."
            });
        }
        Err(error) => {
            ui[dialog.validation].set_caption(error);
            update_dialog(ui, dialog);
        }
    }
}

impl App {
    pub(crate) fn handle_targets_message(&mut self, ui: &mut Ui<Msg>, message: WorkMsg) {
        match message {
            WorkMsg::TargetsSelect(row) => {
                let Some(dialog) = self.targets_dialog.as_mut() else {
                    return;
                };
                if let Some(name) = dialog.names.get(row).cloned() {
                    load_target(ui, dialog, &name);
                }
            }
            WorkMsg::TargetsRemove => {
                let Some(dialog) = self.targets_dialog.as_mut() else {
                    return;
                };
                if let Some(selected) = dialog.selected.take() {
                    let removed = dialog
                        .pending
                        .remove(&selected)
                        .map(|target| crate::display::target_name(target.format));
                    rebuild_list(ui, dialog);
                    if let Some(first) = dialog.names.first().cloned() {
                        load_target(ui, dialog, &first);
                        if let Some(label) = removed {
                            ui[dialog.validation].set_caption(format!("Removed {label}."));
                        }
                    } else {
                        clear_fields(ui, dialog);
                    }
                }
            }
            WorkMsg::TargetsOutput(text) => {
                if let Some(dialog) = self.targets_dialog.as_mut() {
                    dialog.output = text;
                    apply_fields(ui, dialog);
                }
            }
            WorkMsg::TargetsIdPolicy(row) => {
                if let Some(dialog) = self.targets_dialog.as_mut() {
                    dialog.id_policy_index = row.min(1);
                    apply_fields(ui, dialog);
                }
            }
            WorkMsg::TargetsServerSchema(row) => {
                if let Some(dialog) = self.targets_dialog.as_mut() {
                    dialog.server_schema_index = row.min(SERVER_SCHEMAS.len() - 1);
                    apply_fields(ui, dialog);
                }
            }
            WorkMsg::TargetsEngineSqlite(checked) => {
                if let Some(dialog) = self.targets_dialog.as_mut() {
                    dialog.sqlite = checked;
                    apply_fields(ui, dialog);
                }
            }
            WorkMsg::TargetsEngineMysql(checked) => {
                if let Some(dialog) = self.targets_dialog.as_mut() {
                    dialog.mysql = checked;
                    apply_fields(ui, dialog);
                }
            }
            WorkMsg::TargetsRestoreDefaults => {
                let Some(dialog) = self.targets_dialog.as_mut() else {
                    return;
                };
                let mut added = Vec::new();
                for (name, target) in default_targets() {
                    if !dialog.pending.contains_key(&name) {
                        dialog.pending.insert(name.clone(), target);
                        added.push(name);
                    }
                }
                rebuild_list(ui, dialog);
                if !added.is_empty() {
                    if let Some(first) = added.first().cloned() {
                        load_target(ui, dialog, &first);
                    }
                    ui[dialog.validation].set_caption(if added.len() == 1 {
                        "Restored 1 missing default target.".to_owned()
                    } else {
                        format!("Restored {} missing default targets.", added.len())
                    });
                    update_dialog(ui, dialog);
                } else if dialog.selected.is_none()
                    && let Some(first) = dialog.names.first().cloned()
                {
                    load_target(ui, dialog, &first);
                } else {
                    ui[dialog.validation].set_caption("All default targets are already listed.");
                    update_dialog(ui, dialog);
                }
            }
            WorkMsg::TargetsCommit => self.commit_targets(ui),
            WorkMsg::TargetsResult(result) => {
                if result != bevel::ModalResult::Ok
                    && let Some(dialog) = self.targets_dialog.take()
                {
                    ui.close(dialog.form);
                }
            }
            _ => {}
        }
    }

    fn commit_targets(&mut self, ui: &mut Ui<Msg>) {
        let Some(dialog) = self.targets_dialog.as_ref() else {
            return;
        };
        if dialog
            .selected
            .as_ref()
            .is_some_and(|name| dialog.pending.contains_key(name))
            && let Err(error) = validate_fields(dialog)
        {
            ui[dialog.validation].set_caption(error);
            return;
        }
        for (name, target) in &dialog.pending {
            if let Err(error) = Key::new(name.clone()) {
                ui[dialog.validation].set_caption(format!("Invalid target name `{name}`: {error}"));
                return;
            }
            if target.output.trim().is_empty() {
                ui[dialog.validation].set_caption(format!(
                    "{} has no output folder.",
                    crate::display::target_name(target.format)
                ));
                return;
            }
            if let Err(refusal) = eostudio_core::project::check_output_target(
                &dialog.project_root,
                &target.output,
                &dialog.protected_dirs,
                &dialog.protected_files,
            ) {
                ui[dialog.validation].set_caption(refusal.message().to_owned());
                return;
            }
        }
        let pending = dialog.pending.clone();
        let original_outputs = dialog.original_outputs.clone();
        let project_root = dialog.project_root.clone();
        let protected_dirs = dialog.protected_dirs.clone();
        let protected_files = dialog.protected_files.clone();
        let dialog = self.targets_dialog.take();
        if let Some(dialog) = dialog {
            ui.close(dialog.form);
        }
        let reopen_build = self.build_dialog.take();
        if let Some(build) = reopen_build.as_ref() {
            ui.close(build.form);
        }
        let project_consent = self
            .open
            .as_ref()
            .map(|open| crate::settings::Settings::project_key(&open.path));
        self.edit_project(|project, _| {
            project.manifest.targets = pending.clone();
            project.mark_manifest_dirty();
        });
        if let Some(project_key) = project_consent {
            let mut changed = false;
            for (name, target) in &pending {
                if original_outputs.get(name) == Some(&target.output) {
                    continue;
                }
                if let Ok(Some(folder)) = eostudio_core::project::check_output_target(
                    &project_root,
                    &target.output,
                    &protected_dirs,
                    &protected_files,
                ) {
                    changed |= self.settings.allow_build_output(
                        &project_key,
                        &eostudio_core::project::output_folder_key(&folder.path),
                    );
                }
            }
            if changed {
                self.save_settings(ui);
            }
        }
        self.log_output(
            ui,
            format!("Updated build targets ({})", self.targets_summary()),
        );
        status::set_message(ui, self.status, "Build targets updated");
        self.refresh_commands(ui);
        self.sync_caption(ui);
        if reopen_build.is_some() && self.build_dialog.is_none() {
            self.open_build_dialog(ui);
        }
    }

    fn targets_summary(&self) -> String {
        let Some(open) = self.open.as_ref() else {
            return "no project".to_owned();
        };
        let names: Vec<String> = ordered_target_names(&open.project.manifest.targets)
            .into_iter()
            .filter_map(|name| {
                open.project
                    .manifest
                    .targets
                    .get(&name)
                    .map(|target| crate::display::target_name(target.format).to_owned())
            })
            .collect();
        if names.is_empty() {
            "none".to_owned()
        } else {
            names.join(", ")
        }
    }

    pub(crate) fn open_targets_dialog(&mut self, ui: &mut Ui<Msg>) {
        if self.targets_dialog.is_some() {
            return;
        }
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let targets = open.project.manifest.targets.clone();
        let version = open.project.manifest.target_game_version().to_owned();
        let project_root = open.path.to_string_lossy().into_owned();
        let (protected_dirs, protected_files) =
            eostudio_core::project::project_protected_paths(&open.project);
        let owner = self
            .build_dialog
            .as_ref()
            .map(|build| build.form)
            .unwrap_or(self.form);
        let dialog = show_targets_dialog(
            ui,
            owner,
            &targets,
            &version,
            &project_root,
            &protected_dirs,
            &protected_files,
        );
        self.targets_dialog = Some(dialog);
    }
}
