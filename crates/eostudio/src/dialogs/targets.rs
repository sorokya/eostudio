//! Manage Targets dialog (M11 C): edit `[targets.<name>]` with validation.

use std::collections::BTreeMap;

use bevel::{
    BorderStyle, Button, CheckBox, Column, ComboBox, ComboStyle, Edit, FormId, Handle, Label,
    ListItem, ListView, Ui,
};
use eostudio_core::idlock::IdPolicy;
use eostudio_core::keys::Key;
use eostudio_core::project::{ServerSchema, SqlEngine, TARGET_GAME_VERSIONS, Target, TargetFormat};

use crate::app::App;
use crate::dialogs::messages::{FolderTarget, WorkMsg};
use crate::msg::Msg;
use crate::shell::status;

const FORMATS: [TargetFormat; 4] = [
    TargetFormat::Vanilla,
    TargetFormat::Eoserv,
    TargetFormat::Deep,
    TargetFormat::Client,
];

const SERVER_SCHEMAS: [Option<ServerSchema>; 4] = [
    None,
    Some(ServerSchema::EoVerity),
    Some(ServerSchema::Eoserv),
    Some(ServerSchema::Reoserv),
];

pub struct TargetsDialog {
    pub form: FormId,
    pub list: Handle<ListView<Msg>>,
    pub name_edit: Handle<Edit<Msg>>,
    pub format_combo: Handle<ComboBox<Msg>>,
    pub version_combo: Handle<ComboBox<Msg>>,
    pub output_edit: Handle<Edit<Msg>>,
    pub id_policy_combo: Handle<ComboBox<Msg>>,
    pub server_schema_combo: Handle<ComboBox<Msg>>,
    pub sqlite_check: Handle<CheckBox<Msg>>,
    pub mysql_check: Handle<CheckBox<Msg>>,
    pub validation: Handle<Label>,
    pub add_button: Handle<Button<Msg>>,
    #[allow(dead_code)] // kept for tests and dialog focus
    pub ok: Handle<Button<Msg>>,
    pub pending: BTreeMap<String, Target>,
    pub names: Vec<String>,
    pub selected: Option<String>,
    pub name: String,
    pub format_index: usize,
    pub version_index: usize,
    pub output: String,
    pub id_policy_index: usize,
    pub server_schema_index: usize,
    pub sqlite: bool,
    pub mysql: bool,
}

fn format_index_of(format: TargetFormat) -> usize {
    FORMATS.iter().position(|f| *f == format).unwrap_or(0)
}

fn version_index_of(version: &str) -> usize {
    TARGET_GAME_VERSIONS
        .iter()
        .position(|v| *v == version)
        .unwrap_or(0)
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
    default_version: &str,
) -> TargetsDialog {
    let width = 700;
    let height = 440;
    let mut form = ui
        .form()
        .caption("Manage Build Targets")
        .size(width, height)
        .border(BorderStyle::Dialog)
        .modal(owner)
        .centered()
        .on_result(|result| Msg::Work(WorkMsg::TargetsResult(result)));
    form.add(
        Label::new(
            "Named export targets live in eostudio.toml under [targets]. Select one to edit it, \
             or use New to add another.",
        )
        .show_accel_char(false)
        .word_wrap(true)
        .bounds(12, 10, width - 24, 30),
    );
    let list = form.add(
        ListView::new()
            .row_select(true)
            .show_header(true)
            .column(Column::new("Target").width(130))
            .column(Column::new("Format").width(80))
            .column(Column::new("Output").width(245))
            .column(Column::new("Id policy").width(85))
            .column(Column::new("Migrations").width(130))
            .bounds(12, 44, width - 24, 150)
            .on_change(|row| Msg::Work(WorkMsg::TargetsSelect(row.unwrap_or(usize::MAX)))),
    );
    form.add(
        Button::new("&New")
            .bounds(12, 200, 82, 23)
            .on_click(Msg::Work(WorkMsg::TargetsNew)),
    );
    form.add(
        Button::new("&Remove")
            .bounds(102, 200, 82, 23)
            .on_click(Msg::Work(WorkMsg::TargetsRemove)),
    );

    form.add(
        Label::new("&Name:")
            .show_accel_char(false)
            .bounds(12, 238, 60, 14),
    );
    let name_edit = form.add(
        Edit::new("")
            .max_length(64)
            .bounds(76, 234, 180, 21)
            .on_change(|text| Msg::Work(WorkMsg::TargetsName(text))),
    );
    form.add(
        Label::new("&Format:")
            .show_accel_char(false)
            .bounds(270, 238, 58, 14),
    );
    let format_combo = form.add(
        ComboBox::new()
            .style(ComboStyle::DropDownList)
            .items(FORMATS.iter().map(|f| f.as_str()))
            .selected(0)
            .bounds(332, 234, 140, 21)
            .on_change(|row| Msg::Work(WorkMsg::TargetsFormat(row.unwrap_or(0)))),
    );
    form.add(
        Label::new("&Version:")
            .show_accel_char(false)
            .bounds(484, 238, 62, 14),
    );
    let version_combo = form.add(
        ComboBox::new()
            .style(ComboStyle::DropDownList)
            .items(TARGET_GAME_VERSIONS.iter().copied())
            .selected(0)
            .bounds(548, 234, 140, 21)
            .on_change(|row| Msg::Work(WorkMsg::TargetsVersion(row.unwrap_or(0)))),
    );
    form.add(
        Label::new("&Output:")
            .show_accel_char(false)
            .bounds(12, 266, 60, 14),
    );
    let output_edit = form.add(
        Edit::new("")
            .bounds(76, 262, 504, 21)
            .on_change(|text| Msg::Work(WorkMsg::TargetsOutput(text))),
    );
    form.add(
        Button::new("B&rowse\u{2026}")
            .bounds(588, 261, 100, 23)
            .on_click(Msg::Work(WorkMsg::BrowseFolder(FolderTarget::TargetOutput))),
    );
    form.add(
        Label::new("Id &policy:")
            .show_accel_char(false)
            .bounds(12, 294, 70, 14),
    );
    let id_policy_combo = form.add(
        ComboBox::new()
            .style(ComboStyle::DropDownList)
            .items(["stable", "compact"])
            .selected(0)
            .bounds(88, 290, 180, 21)
            .on_change(|row| Msg::Work(WorkMsg::TargetsIdPolicy(row.unwrap_or(0)))),
    );
    form.add(
        Label::new("Server &schema:")
            .show_accel_char(false)
            .bounds(286, 294, 96, 14),
    );
    let server_schema_combo = form.add(
        ComboBox::new()
            .style(ComboStyle::DropDownList)
            .items(["(none)", "eo-verity", "eoserv", "reoserv"])
            .selected(0)
            .bounds(386, 290, 164, 21)
            .on_change(|row| Msg::Work(WorkMsg::TargetsServerSchema(row.unwrap_or(0)))),
    );
    form.add(
        Label::new("Migration engines:")
            .show_accel_char(false)
            .bounds(12, 322, 130, 14),
    );
    let sqlite_check = form.add(
        CheckBox::new("SQLite")
            .checked(true)
            .bounds(150, 318, 110, 17)
            .on_change(|checked| Msg::Work(WorkMsg::TargetsEngineSqlite(checked))),
    );
    let mysql_check = form.add(
        CheckBox::new("MySQL / MariaDB")
            .checked(true)
            .bounds(270, 318, 160, 17)
            .on_change(|checked| Msg::Work(WorkMsg::TargetsEngineMysql(checked))),
    );
    let validation = form.add(
        Label::new("")
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(12, 344, width - 24, 34),
    );
    let add_button = form.add(
        Button::new("&Add")
            .bounds(12, height - 53, 110, 23)
            .on_click(Msg::Work(WorkMsg::TargetsAddOrUpdate)),
    );
    let ok = form.add(
        Button::new("&OK")
            .default(true)
            .bounds(width - 12 - 75 - 8 - 78, height - 53, 75, 23)
            .on_click(Msg::Work(WorkMsg::TargetsCommit)),
    );
    form.add(
        Button::new("Cancel")
            .cancel(true)
            .modal_result(bevel::ModalResult::Cancel)
            .bounds(width - 12 - 78, height - 53, 78, 23),
    );
    let mut dialog = TargetsDialog {
        form: form.id(),
        list,
        name_edit,
        format_combo,
        version_combo,
        output_edit,
        id_policy_combo,
        server_schema_combo,
        sqlite_check,
        mysql_check,
        validation,
        add_button,
        ok,
        pending: targets.clone(),
        names: Vec::new(),
        selected: None,
        name: String::new(),
        format_index: 0,
        version_index: version_index_of(default_version),
        output: "build/local".to_owned(),
        id_policy_index: 0,
        server_schema_index: 0,
        sqlite: true,
        mysql: true,
    };
    form.ui().focus(name_edit);
    rebuild_list(ui, &mut dialog);
    if let Some(first) = dialog.names.first().cloned() {
        load_target(ui, &mut dialog, &first);
    } else {
        clear_fields(ui, &mut dialog);
    }
    dialog
}

pub(crate) fn update_dialog(ui: &mut Ui<Msg>, dialog: &TargetsDialog) {
    match validate_fields(dialog) {
        Ok((_, target)) => {
            ui[dialog.validation].set_caption(format!(
                "Target fields are valid (output {}, format {}, id policy {}).",
                target.output, target.format, target.id_policy
            ));
            ui[dialog.add_button].set_enabled(true);
        }
        Err(error) => {
            ui[dialog.validation].set_caption(error);
            ui[dialog.add_button].set_enabled(false);
        }
    }
}

fn validate_fields(dialog: &TargetsDialog) -> Result<(String, Target), String> {
    let name = dialog.name.trim().to_owned();
    let key = Key::new(name.clone()).map_err(|error| format!("Target name: {error}"))?;
    if key.as_str() != dialog.name {
        return Err("Target name must not have leading or trailing spaces.".to_owned());
    }
    if dialog.selected.as_deref() != Some(name.as_str()) && dialog.pending.contains_key(&name) {
        return Err(format!("Target `{name}` already exists."));
    }
    if dialog.output.trim().is_empty() {
        return Err("Enter an output folder (relative to the project or absolute).".to_owned());
    }
    let format = FORMATS
        .get(dialog.format_index)
        .copied()
        .ok_or_else(|| "Choose a format.".to_owned())?;
    let target_game_version = TARGET_GAME_VERSIONS
        .get(dialog.version_index)
        .copied()
        .ok_or_else(|| "Choose a target game version.".to_owned())?
        .to_owned();
    let id_policy = if dialog.id_policy_index == 0 {
        IdPolicy::Stable
    } else {
        IdPolicy::Compact
    };
    let server_schema = SERVER_SCHEMAS
        .get(dialog.server_schema_index)
        .copied()
        .flatten();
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
    Ok((
        name,
        Target {
            format,
            target_game_version,
            output: dialog.output.trim().to_owned(),
            id_policy,
            server_schema,
            engines,
        },
    ))
}

fn target_migrations_label(target: &Target) -> String {
    let Some(schema) = target.server_schema else {
        return "(none)".to_owned();
    };
    let engines = if target.engines.is_empty() {
        "default".to_owned()
    } else {
        target
            .engines
            .iter()
            .map(|engine| engine.as_str())
            .collect::<Vec<_>>()
            .join("+")
    };
    format!("{schema} {engines}")
}

fn rebuild_list(ui: &mut Ui<Msg>, dialog: &mut TargetsDialog) {
    dialog.names = dialog.pending.keys().cloned().collect();
    let items: Vec<ListItem> = dialog
        .pending
        .iter()
        .map(|(name, target)| {
            ListItem::new(name.clone())
                .subitem(target.format.as_str())
                .subitem(target.output.clone())
                .subitem(target.id_policy.as_str())
                .subitem(target_migrations_label(target))
        })
        .collect();
    ui[dialog.list].set_items(items);
    if let Some(selected) = dialog.selected.as_ref()
        && let Some(row) = dialog.names.iter().position(|name| name == selected)
    {
        ui[dialog.list].select(Some(row));
    } else {
        ui[dialog.list].select(None);
    }
}

fn load_target(ui: &mut Ui<Msg>, dialog: &mut TargetsDialog, name: &str) {
    let Some(target) = dialog.pending.get(name).cloned() else {
        return;
    };
    dialog.selected = Some(name.to_owned());
    dialog.name = name.to_owned();
    dialog.format_index = format_index_of(target.format);
    dialog.version_index = version_index_of(&target.target_game_version);
    dialog.output = target.output.clone();
    dialog.id_policy_index = if target.id_policy == IdPolicy::Compact {
        1
    } else {
        0
    };
    dialog.server_schema_index = schema_index_of(target.server_schema);
    dialog.sqlite = target.engines.contains(&SqlEngine::Sqlite)
        || target.server_schema.is_none()
        || target.engines.is_empty();
    dialog.mysql = target.engines.contains(&SqlEngine::Mysql)
        || target.server_schema.is_none()
        || target.engines.is_empty();
    ui[dialog.name_edit].set_text(dialog.name.clone());
    ui[dialog.format_combo].select(Some(dialog.format_index));
    ui[dialog.version_combo].select(Some(dialog.version_index));
    ui[dialog.output_edit].set_text(dialog.output.clone());
    ui[dialog.id_policy_combo].select(Some(dialog.id_policy_index));
    ui[dialog.server_schema_combo].select(Some(dialog.server_schema_index));
    ui[dialog.sqlite_check].set_checked(dialog.sqlite);
    ui[dialog.mysql_check].set_checked(dialog.mysql);
    ui[dialog.add_button].set_caption("&Update");
    update_dialog(ui, dialog);
}

fn clear_fields(ui: &mut Ui<Msg>, dialog: &mut TargetsDialog) {
    dialog.selected = None;
    dialog.name.clear();
    dialog.format_index = 0;
    dialog.output = "build/local".to_owned();
    dialog.id_policy_index = 0;
    dialog.server_schema_index = 0;
    dialog.sqlite = true;
    dialog.mysql = true;
    ui[dialog.name_edit].set_text("");
    ui[dialog.format_combo].select(Some(0));
    ui[dialog.version_combo].select(Some(dialog.version_index));
    ui[dialog.output_edit].set_text(dialog.output.clone());
    ui[dialog.id_policy_combo].select(Some(0));
    ui[dialog.server_schema_combo].select(Some(0));
    ui[dialog.sqlite_check].set_checked(true);
    ui[dialog.mysql_check].set_checked(true);
    ui[dialog.add_button].set_caption("&Add");
    update_dialog(ui, dialog);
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
            WorkMsg::TargetsNew => {
                if let Some(dialog) = self.targets_dialog.as_mut() {
                    clear_fields(ui, dialog);
                }
            }
            WorkMsg::TargetsRemove => {
                let Some(dialog) = self.targets_dialog.as_mut() else {
                    return;
                };
                if let Some(selected) = dialog.selected.take() {
                    dialog.pending.remove(&selected);
                    rebuild_list(ui, dialog);
                    clear_fields(ui, dialog);
                    ui[dialog.validation].set_caption(format!("Removed target `{selected}`."));
                }
            }
            WorkMsg::TargetsName(text) => {
                if let Some(dialog) = self.targets_dialog.as_mut() {
                    dialog.name = text;
                    update_dialog(ui, dialog);
                }
            }
            WorkMsg::TargetsFormat(row) => {
                if let Some(dialog) = self.targets_dialog.as_mut() {
                    dialog.format_index = row.min(FORMATS.len() - 1);
                    update_dialog(ui, dialog);
                }
            }
            WorkMsg::TargetsVersion(row) => {
                if let Some(dialog) = self.targets_dialog.as_mut() {
                    dialog.version_index = row.min(TARGET_GAME_VERSIONS.len() - 1);
                    update_dialog(ui, dialog);
                }
            }
            WorkMsg::TargetsOutput(text) => {
                if let Some(dialog) = self.targets_dialog.as_mut() {
                    dialog.output = text;
                    update_dialog(ui, dialog);
                }
            }
            WorkMsg::TargetsIdPolicy(row) => {
                if let Some(dialog) = self.targets_dialog.as_mut() {
                    dialog.id_policy_index = row.min(1);
                    update_dialog(ui, dialog);
                }
            }
            WorkMsg::TargetsServerSchema(row) => {
                if let Some(dialog) = self.targets_dialog.as_mut() {
                    dialog.server_schema_index = row.min(SERVER_SCHEMAS.len() - 1);
                    update_dialog(ui, dialog);
                }
            }
            WorkMsg::TargetsEngineSqlite(checked) => {
                if let Some(dialog) = self.targets_dialog.as_mut() {
                    dialog.sqlite = checked;
                    update_dialog(ui, dialog);
                }
            }
            WorkMsg::TargetsEngineMysql(checked) => {
                if let Some(dialog) = self.targets_dialog.as_mut() {
                    dialog.mysql = checked;
                    update_dialog(ui, dialog);
                }
            }
            WorkMsg::TargetsAddOrUpdate => {
                let Some(dialog) = self.targets_dialog.as_mut() else {
                    return;
                };
                match validate_fields(dialog) {
                    Ok((name, target)) => {
                        if let Some(old) = dialog.selected.take()
                            && old != name
                        {
                            dialog.pending.remove(&old);
                        }
                        dialog.pending.insert(name.clone(), target);
                        dialog.selected = Some(name);
                        rebuild_list(ui, dialog);
                        ui[dialog.validation]
                            .set_caption(format!("Saved target `{}`.", dialog.name.trim()));
                        ui[dialog.add_button].set_caption("&Update");
                    }
                    Err(error) => {
                        ui[dialog.validation].set_caption(error);
                        ui[dialog.add_button].set_enabled(false);
                    }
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
        for (name, target) in &dialog.pending {
            if let Err(error) = Key::new(name.clone()) {
                ui[dialog.validation].set_caption(format!("Invalid target name `{name}`: {error}"));
                return;
            }
            if target.output.trim().is_empty() {
                ui[dialog.validation].set_caption(format!("Target `{name}` has no output folder."));
                return;
            }
        }
        let pending = dialog.pending.clone();
        let dialog = self.targets_dialog.take();
        if let Some(dialog) = dialog {
            ui.close(dialog.form);
        }
        self.edit_project(|project, _| {
            project.manifest.targets = pending;
            project.mark_manifest_dirty();
        });
        self.log_output(
            ui,
            format!("Updated build targets ({})", self.targets_summary()),
        );
        status::set_message(ui, self.status, "Build targets updated");
        self.refresh_commands(ui);
        self.sync_caption(ui);
    }

    fn targets_summary(&self) -> String {
        let Some(open) = self.open.as_ref() else {
            return "no project".to_owned();
        };
        let names: Vec<&str> = open
            .project
            .manifest
            .targets
            .keys()
            .map(String::as_str)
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
        let version = open.project.manifest.target_game_version.clone();
        let dialog = show_targets_dialog(ui, self.form, &targets, &version);
        self.targets_dialog = Some(dialog);
    }
}
