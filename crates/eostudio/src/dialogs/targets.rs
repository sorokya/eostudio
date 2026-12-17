//! Manage Targets dialog (M11 C): edit `[targets.<name>]` with validation.

use std::collections::BTreeMap;

use bevel::{
    Anchors, BorderStyle, Button, CheckBox, Column, ComboBox, ComboStyle, Edit, FormId, GroupBox,
    Handle, Label, ListItem, ListView, Ui,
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
    pub remove_button: Handle<Button<Msg>>,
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
    let width = 740;
    let list_width = width - 24 - 24;
    let list_height = (26 + targets.len() as i32 * 22).clamp(44, 140);
    let targets_group_height = 60 + list_height;
    let settings_y = 44 + targets_group_height + 10;
    let settings_height = 204;
    let buttons_y = settings_y + settings_height + 12;
    let height = buttons_y + 23 + 32;
    let mut form = ui
        .form()
        .caption("Manage Build Targets")
        .size(width, height)
        .border(BorderStyle::ResizableDialog)
        .modal(owner)
        .centered()
        .on_result(|result| Msg::Work(WorkMsg::TargetsResult(result)));
    form.add(
        Label::new(
            "Export targets are saved in eostudio.toml. Select a target to edit it, or choose New to add another.",
        )
        .show_accel_char(false)
        .word_wrap(true)
        .bounds(14, 12, width - 28, 28)
        .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP),
    );
    let targets_group = form.add(
        GroupBox::new("Targets")
            .bounds(12, 44, width - 24, targets_group_height)
            .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP | Anchors::BOTTOM),
    );
    let list = form.add_to(
        targets_group,
        ListView::new()
            .accessible_name("Targets")
            .row_select(true)
            .show_header(true)
            .column(Column::new("Target").width(132))
            .column(Column::new("Format").width(152))
            .column(Column::new("Output").width(170))
            .column(Column::new("File IDs").width(75))
            .column(Column::new("Migrations").width(usable_width(list_width)))
            .bounds(12, 22, list_width, list_height)
            .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP | Anchors::BOTTOM)
            .on_change(|row| Msg::Work(WorkMsg::TargetsSelect(row.unwrap_or(usize::MAX)))),
    );
    form.add_to(
        targets_group,
        Button::new("&New")
            .bounds(12, list_height + 28, 82, 23)
            .anchors(Anchors::LEFT | Anchors::BOTTOM)
            .on_click(Msg::Work(WorkMsg::TargetsNew)),
    );
    let remove_button = form.add_to(
        targets_group,
        Button::new("&Remove")
            .bounds(102, list_height + 28, 82, 23)
            .anchors(Anchors::LEFT | Anchors::BOTTOM)
            .on_click(Msg::Work(WorkMsg::TargetsRemove)),
    );

    let settings = form.add(
        GroupBox::new("Target settings")
            .bounds(12, settings_y, width - 24, settings_height)
            .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::BOTTOM),
    );
    let inner_right = width - 24 - 12;
    form.add_to(settings, Label::new("&Name:").bounds(12, 26, 48, 14));
    let name_edit = form.add_to(
        settings,
        Edit::new("")
            .accessible_name("Name")
            .max_length(64)
            .bounds(66, 22, 176, 21)
            .on_change(|text| Msg::Work(WorkMsg::TargetsName(text))),
    );
    form.add_to(settings, Label::new("&Format:").bounds(258, 26, 56, 14));
    let format_combo = form.add_to(
        settings,
        ComboBox::new()
            .accessible_name("Format")
            .style(ComboStyle::DropDownList)
            .items(
                FORMATS
                    .iter()
                    .map(|f| super::build::target_format_label(*f)),
            )
            .selected(0)
            .bounds(318, 22, 150, 21)
            .on_change(|row| Msg::Work(WorkMsg::TargetsFormat(row.unwrap_or(0)))),
    );
    form.add_to(settings, Label::new("&Version:").bounds(484, 26, 60, 14));
    let version_combo = form.add_to(
        settings,
        ComboBox::new()
            .accessible_name("Version")
            .style(ComboStyle::DropDownList)
            .items(TARGET_GAME_VERSIONS.iter().copied())
            .selected(0)
            .bounds(548, 22, 150, 21)
            .on_change(|row| Msg::Work(WorkMsg::TargetsVersion(row.unwrap_or(0)))),
    );
    form.add_to(settings, Label::new("&Output:").bounds(12, 58, 70, 14));
    let browse_x = inner_right - 100;
    let output_edit = form.add_to(
        settings,
        Edit::new("")
            .accessible_name("Output folder")
            .bounds(84, 54, browse_x - 8 - 84, 21)
            .on_change(|text| Msg::Work(WorkMsg::TargetsOutput(text))),
    );
    form.add_to(
        settings,
        Button::new("B&rowse\u{2026}")
            .bounds(browse_x, 53, 100, 23)
            .on_click(Msg::Work(WorkMsg::BrowseFolder(FolderTarget::TargetOutput))),
    );
    form.add_to(settings, Label::new("File &IDs:").bounds(12, 90, 100, 14));
    let id_policy_combo = form.add_to(
        settings,
        ComboBox::new()
            .accessible_name("File IDs")
            .style(ComboStyle::DropDownList)
            .items([
                "Keep existing IDs (stable)",
                "Renumber in key order (compact)",
            ])
            .selected(0)
            .bounds(116, 86, 200, 21)
            .on_change(|row| Msg::Work(WorkMsg::TargetsIdPolicy(row.unwrap_or(0)))),
    );
    form.add_to(
        settings,
        Label::new("SQL &migrations:").bounds(330, 90, 92, 14),
    );
    let server_schema_combo = form.add_to(
        settings,
        ComboBox::new()
            .accessible_name("SQL migrations")
            .style(ComboStyle::DropDownList)
            .items([
                "(none)",
                crate::display::server_schema_label(ServerSchema::EoVerity),
                crate::display::server_schema_label(ServerSchema::Eoserv),
                crate::display::server_schema_label(ServerSchema::Reoserv),
            ])
            .selected(0)
            .bounds(426, 86, 200, 21)
            .on_change(|row| Msg::Work(WorkMsg::TargetsServerSchema(row.unwrap_or(0)))),
    );
    form.add_to(
        settings,
        Label::new("Migration engines:")
            .show_accel_char(false)
            .bounds(12, 122, 130, 14),
    );
    let sqlite_check = form.add_to(
        settings,
        CheckBox::new("SQLite")
            .checked(true)
            .bounds(150, 118, 110, 17)
            .on_change(|checked| Msg::Work(WorkMsg::TargetsEngineSqlite(checked))),
    );
    let mysql_check = form.add_to(
        settings,
        CheckBox::new("MySQL / MariaDB")
            .checked(true)
            .bounds(270, 118, 160, 17)
            .on_change(|checked| Msg::Work(WorkMsg::TargetsEngineMysql(checked))),
    );
    let validation = form.add_to(
        settings,
        Label::new("")
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(12, 146, width - 24 - 24, 48)
            .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::BOTTOM),
    );
    let add_button = form.add(
        Button::new("&Add Target")
            .bounds(14, height - 53, 110, 23)
            .anchors(Anchors::LEFT | Anchors::BOTTOM)
            .on_click(Msg::Work(WorkMsg::TargetsAddOrUpdate)),
    );
    let ok = form.add(
        Button::new("&OK")
            .default(true)
            .bounds(width - 14 - 75 - 8 - 78, height - 53, 75, 23)
            .anchors(Anchors::RIGHT | Anchors::BOTTOM)
            .on_click(Msg::Work(WorkMsg::TargetsCommit)),
    );
    form.add(
        Button::new("Cancel")
            .cancel(true)
            .modal_result(bevel::ModalResult::Cancel)
            .bounds(width - 14 - 78, height - 53, 78, 23)
            .anchors(Anchors::RIGHT | Anchors::BOTTOM),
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
        remove_button,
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

fn usable_width(list_width: i32) -> i32 {
    (list_width - 4 - 132 - 152 - 170 - 75).max(80)
}

pub(crate) fn update_dialog(ui: &mut Ui<Msg>, dialog: &TargetsDialog) {
    ui[dialog.remove_button].set_enabled(dialog.selected.is_some() && !dialog.pending.is_empty());
    match validate_fields(dialog) {
        Ok((name, _target)) => {
            let action = if dialog.selected.is_some() {
                "update"
            } else {
                "add"
            };
            ui[dialog.validation].set_caption(format!("Target `{name}` is ready to {action}."));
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
        IdPolicy::Stable => "Keep IDs",
        IdPolicy::Compact => "Renumber",
    }
}

fn rebuild_list(ui: &mut Ui<Msg>, dialog: &mut TargetsDialog) {
    dialog.names = dialog.pending.keys().cloned().collect();
    let items: Vec<ListItem> = dialog
        .pending
        .iter()
        .map(|(name, target)| {
            ListItem::new(name.clone())
                .subitem(super::build::target_format_label(target.format))
                .subitem(target.output.clone())
                .subitem(id_policy_short(target.id_policy))
                .subitem(target_migrations_label(target))
                .hint(super::build::target_summary(name, target))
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
    ui[dialog.name_edit].select(0, 0);
    ui[dialog.output_edit].set_hint(dialog.output.clone());
    ui[dialog.id_policy_combo].select(Some(dialog.id_policy_index));
    ui[dialog.server_schema_combo].select(Some(dialog.server_schema_index));
    ui[dialog.sqlite_check].set_checked(dialog.sqlite);
    ui[dialog.mysql_check].set_checked(dialog.mysql);
    ui[dialog.add_button].set_caption("&Update Target");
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
    ui[dialog.output_edit].set_hint(dialog.output.clone());
    ui[dialog.id_policy_combo].select(Some(0));
    ui[dialog.server_schema_combo].select(Some(0));
    ui[dialog.sqlite_check].set_checked(true);
    ui[dialog.mysql_check].set_checked(true);
    ui[dialog.add_button].set_caption("&Add Target");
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
                let name_edit = if let Some(dialog) = self.targets_dialog.as_mut() {
                    clear_fields(ui, dialog);
                    Some(dialog.name_edit)
                } else {
                    None
                };
                if let Some(name_edit) = name_edit {
                    ui.focus(name_edit);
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
                        ui[dialog.add_button].set_caption("&Update Target");
                        ui[dialog.remove_button].set_enabled(true);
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
        let reopen_build = self.build_dialog.take();
        if let Some(build) = reopen_build.as_ref() {
            ui.close(build.form);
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
        if reopen_build.is_some() && self.build_dialog.is_none() {
            self.open_build_dialog(ui);
        }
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
        let owner = self
            .build_dialog
            .as_ref()
            .map(|build| build.form)
            .unwrap_or(self.form);
        let dialog = show_targets_dialog(ui, owner, &targets, &version);
        self.targets_dialog = Some(dialog);
    }
}
