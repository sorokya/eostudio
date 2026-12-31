//! Settings dialog (M11 B, Tools > Options): theme and color scheme, default
//! folders, recent projects, startup and layout reset. Preferences are stored
//! per user in `settings.rs`.

use bevel::{
    BorderStyle, Button, CheckBox, Column, ComboBox, ComboStyle, Edit, FormId, GroupBox, Handle,
    Label, ListItem, ListView, Ui,
};

use crate::app::App;
use crate::appearance::{self, Appearance};
use crate::dialogs::messages::{FolderTarget, WorkMsg};
use crate::msg::Msg;
use crate::settings::Settings;
use crate::shell::status;

pub struct SettingsDialog {
    #[allow(dead_code)] // kept for tests and future focus handling
    pub form: FormId,
    #[allow(dead_code)] // kept for tests and appearance focus handling
    pub theme_combo: Handle<ComboBox<Msg>>,
    pub scheme_combo: Handle<ComboBox<Msg>>,
    pub projects_edit: Handle<Edit<Msg>>,
    pub import_edit: Handle<Edit<Msg>>,
    pub export_edit: Handle<Edit<Msg>>,
    pub recent_list: Handle<ListView<Msg>>,
    #[allow(dead_code)] // kept for tests and future focus tweaks
    pub reopen_check: Handle<CheckBox<Msg>>,
    #[allow(dead_code)] // kept for tests and future focus handling
    pub start_page_check: Handle<CheckBox<Msg>>,
    pub layout_label: Handle<Label>,
    pub theme_index: usize,
    pub scheme_index: usize,
    pub schemes: Vec<String>,
    pub projects_folder: String,
    pub import_folder: String,
    pub export_folder: String,
    pub recent_projects: Vec<String>,
    pub reset_layout: bool,
    pub reopen_last_project: bool,
    pub show_start_page_on_open: bool,
}

fn recent_items(recent: &[String]) -> Vec<ListItem> {
    if recent.is_empty() {
        vec![ListItem::new("(No Recent Projects)")]
    } else {
        recent
            .iter()
            .map(|path| {
                let caption = crate::display::recent_project_caption_short(path);
                let hint = crate::display::recent_project_tooltip(path);
                ListItem::new(caption).hint(hint)
            })
            .collect()
    }
}

pub fn show_settings_dialog(
    ui: &mut Ui<Msg>,
    owner: FormId,
    settings: &Settings,
    appearance: &Appearance,
) -> SettingsDialog {
    let width = 640;
    let height = 605;
    let metrics = ui.theme_metrics();
    let mut form = ui
        .form()
        .caption("Options")
        .client_size(width, height)
        .border(BorderStyle::Dialog)
        .modal(owner)
        .centered()
        .on_result(|result| Msg::Work(WorkMsg::SettingsResult(result)));

    let appearance_group = form.add(GroupBox::new("Appearance").bounds(12, 10, width - 24, 64));
    form.add_to(
        appearance_group,
        Label::new("&Theme:").bounds(12, 28, 70, 14),
    );
    let theme_names = appearance::theme_names();
    let theme_index = theme_names
        .iter()
        .position(|name| *name == appearance.theme)
        .unwrap_or(0);
    let theme_combo = form.add_to(
        appearance_group,
        ComboBox::new()
            .style(ComboStyle::DropDownList)
            .with_accessible_name("Theme")
            .with_hint("Window and control style")
            .items(theme_names)
            .with_selected(theme_index)
            .bounds(86, 24, 186, 21)
            .on_change(|row| Msg::Work(WorkMsg::SettingsTheme(row.unwrap_or(0)))),
    );
    form.add_to(
        appearance_group,
        Label::new("&Color Scheme:").bounds(292, 28, 96, 14),
    );
    let themes = appearance::build_theme(&appearance.theme);
    let schemes = appearance::scheme_names(&themes);
    let scheme_index = schemes
        .iter()
        .position(|name| *name == appearance.scheme)
        .unwrap_or(0);
    let scheme_combo = form.add_to(
        appearance_group,
        ComboBox::new()
            .style(ComboStyle::DropDownList)
            .with_accessible_name("Color Scheme")
            .with_hint("Colors for the selected theme")
            .items(schemes.clone())
            .with_selected(scheme_index)
            .bounds(392, 24, 212, 21)
            .on_change(|row| Msg::Work(WorkMsg::SettingsScheme(row))),
    );

    let folders = form.add(GroupBox::new("Default Folders").bounds(12, 80, width - 24, 160));
    form.add_to(folders, Label::new("&Projects:").bounds(12, 28, 80, 14));
    let projects_edit = form.add_to(
        folders,
        Edit::new(settings.default_projects_folder.clone())
            .with_accessible_name("Projects folder")
            .with_hint("Leave blank to use the current folder")
            .bounds(98, 24, 380, 21)
            .on_change(|text| Msg::Work(WorkMsg::SettingsProjectsFolder(text))),
    );
    form.add_to(
        folders,
        Button::new("&Browse\u{2026}")
            .bounds(486, 23, 96, 23)
            .on_click(Msg::Work(WorkMsg::BrowseFolder(
                FolderTarget::SettingsProjects,
            ))),
    );
    form.add_to(folders, Label::new("&Import:").bounds(12, 62, 80, 14));
    let import_edit = form.add_to(
        folders,
        Edit::new(settings.default_import_folder.clone())
            .with_accessible_name("Import folder")
            .with_hint("Leave blank to use the open project folder (or its parent)")
            .bounds(98, 58, 380, 21)
            .on_change(|text| Msg::Work(WorkMsg::SettingsImportFolder(text))),
    );
    form.add_to(
        folders,
        Button::new("B&rowse\u{2026}")
            .bounds(486, 57, 96, 23)
            .on_click(Msg::Work(WorkMsg::BrowseFolder(
                FolderTarget::SettingsImport,
            ))),
    );
    form.add_to(folders, Label::new("&Export:").bounds(12, 96, 80, 14));
    let export_edit = form.add_to(
        folders,
        Edit::new(settings.default_export_folder.clone())
            .with_accessible_name("Export folder")
            .with_hint("Leave blank to use build inside the project folder")
            .bounds(98, 92, 380, 21)
            .on_change(|text| Msg::Work(WorkMsg::SettingsExportFolder(text))),
    );
    form.add_to(
        folders,
        Button::new("Bro&wse\u{2026}")
            .bounds(486, 91, 96, 23)
            .on_click(Msg::Work(WorkMsg::BrowseFolder(
                FolderTarget::SettingsExport,
            ))),
    );
    form.add_to(
        folders,
        Label::new(
            "Leave a folder blank to use the default: the current folder for projects, \
             the project folder for imports, and build inside the project for exports.",
        )
        .show_accel_char(false)
        .word_wrap(true)
        .text_color(bevel::ColorRole::GrayText)
        .bounds(98, 120, 480, 32),
    );

    let recent_group = form.add(GroupBox::new("Recent Projects").bounds(12, 248, width - 24, 118));
    let recent_button_x = width - 24 - 12 - 96;
    let recent_list_width = recent_button_x - 8 - 12;
    // Fit the single column inside the field border and (when the list
    // overflows) its vertical scroll bar, so no horizontal scroll bar appears.
    let recent_entries = settings.recent_projects.len().max(1);
    let list_row = crate::list_style::TEXT_ROW_HEIGHT;
    let visible_rows = (62 / list_row.max(1)).max(1) as usize;
    let recent_column = recent_list_width
        - 2 * metrics.field_border.max(0)
        - if recent_entries > visible_rows {
            metrics.scrollbar_size.max(0)
        } else {
            0
        }
        - 1;
    let recent_list = form.add_to(
        recent_group,
        ListView::new()
            .row_height(list_row)
            .with_accessible_name("Recent Projects")
            .row_select(true)
            .show_header(false)
            .column(Column::new("Project").with_width(recent_column.max(120)))
            .items(recent_items(&settings.recent_projects))
            .bounds(12, 24, recent_list_width, 62),
    );
    form.add_to(
        recent_group,
        Button::new("&Clear Recent")
            .bounds(recent_button_x, 24, 96, 23)
            .on_click(Msg::Work(WorkMsg::SettingsClearRecent)),
    );
    form.add_to(
        recent_group,
        Label::new("Most recent first, up to 10 entries.")
            .show_accel_char(false)
            .text_color(bevel::ColorRole::GrayText)
            .bounds(12, 90, 400, 14),
    );

    let startup_group = form.add(GroupBox::new("Startup").bounds(12, 374, width - 24, 96));
    let reopen_check = form.add_to(
        startup_group,
        CheckBox::new("Reopen last project on start")
            .checked(settings.reopen_last_project)
            .with_hint("Open the most recent project when EO Studio starts")
            .bounds(12, 22, 300, 18)
            .on_change(|on| Msg::Work(WorkMsg::SettingsReopenLastProject(on))),
    );
    form.add_to(
        startup_group,
        Label::new("Opens the most recent project when the app starts.")
            .show_accel_char(false)
            .text_color(bevel::ColorRole::GrayText)
            .bounds(12, 40, 480, 14),
    );
    let start_page_check = form.add_to(
        startup_group,
        CheckBox::new("Show Start page when a project opens")
            .checked(settings.show_start_page_on_open)
            .with_hint("Open the Start page when a project opens with no documents")
            .bounds(12, 58, 360, 18)
            .on_change(|on| Msg::Work(WorkMsg::SettingsShowStartPage(on))),
    );
    form.add_to(
        startup_group,
        Label::new("Shows the Start page when a project opens and no documents are restored.")
            .show_accel_char(false)
            .text_color(bevel::ColorRole::GrayText)
            .bounds(12, 76, 520, 14),
    );

    let layout_group = form.add(GroupBox::new("Layout").bounds(12, 478, width - 24, 76));
    form.add_to(
        layout_group,
        Button::new("&Reset Layout")
            .bounds(12, 24, 120, 23)
            .on_click(Msg::Work(WorkMsg::SettingsResetLayout)),
    );
    let layout_label = form.add_to(
        layout_group,
        Label::new("Restore the default dock arrangement.")
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(144, 22, 460, 32),
    );

    form.add(
        Button::new("&OK")
            .default(true)
            .modal_result(bevel::ModalResult::Ok)
            .bounds(width - 12 - 75 - 8 - 78, height - 35, 75, 23),
    );
    form.add(
        Button::new("Cancel")
            .cancel(true)
            .modal_result(bevel::ModalResult::Cancel)
            .bounds(width - 12 - 78, height - 35, 78, 23),
    );
    form.ui()[projects_edit].set_selection(0, 0);
    form.ui()[import_edit].set_selection(0, 0);
    form.ui()[export_edit].set_selection(0, 0);
    form.ui().focus(projects_edit);
    SettingsDialog {
        form: form.id(),
        theme_combo,
        scheme_combo,
        projects_edit,
        import_edit,
        export_edit,
        recent_list,
        reopen_check,
        start_page_check,
        layout_label,
        theme_index,
        scheme_index,
        schemes,
        projects_folder: settings.default_projects_folder.clone(),
        import_folder: settings.default_import_folder.clone(),
        export_folder: settings.default_export_folder.clone(),
        recent_projects: settings.recent_projects.clone(),
        reset_layout: false,
        reopen_last_project: settings.reopen_last_project,
        show_start_page_on_open: settings.show_start_page_on_open,
    }
}

impl App {
    pub(crate) fn handle_settings_message(&mut self, ui: &mut Ui<Msg>, message: WorkMsg) {
        match message {
            #[cfg(test)]
            WorkMsg::TestSetScheme(scheme) => {
                ui.set_scheme(scheme);
                self.appearance.scheme = ui.scheme().name.clone();
                self.refresh_after_appearance(ui);
            }
            #[cfg(test)]
            WorkMsg::TestOpenLossReport => {
                let content = crate::dialogs::messages::LossContent::new(
                    eostudio_formats::loss::LossReport::new("build", "project", ""),
                    "Build Report",
                );
                crate::loss_doc::open_loss_report(self, ui, content);
            }
            WorkMsg::SettingsTheme(index) => {
                let theme_names = appearance::theme_names();
                let Some(theme_name) = theme_names.get(index).copied() else {
                    return;
                };
                let previous = ui.scheme().clone();
                let applied = appearance::switch_theme(ui, theme_name, &previous);
                self.appearance = applied.clone();
                self.refresh_after_appearance(ui);
                if let Some(dialog) = self.settings_dialog.as_mut() {
                    dialog.theme_index = index;
                    let theme = appearance::build_theme(&applied.theme);
                    dialog.schemes = appearance::scheme_names(&theme);
                    dialog.scheme_index = dialog
                        .schemes
                        .iter()
                        .position(|name| *name == applied.scheme)
                        .unwrap_or(0);
                    ui[dialog.theme_combo].set_selected(Some(dialog.theme_index));
                    ui[dialog.scheme_combo].set_items(dialog.schemes.clone());
                    ui[dialog.scheme_combo].set_selected(Some(dialog.scheme_index));
                }
            }
            WorkMsg::SettingsScheme(index) => {
                let Some(index) = index else {
                    return;
                };
                let Some(name) = self
                    .settings_dialog
                    .as_ref()
                    .and_then(|dialog| dialog.schemes.get(index))
                    .cloned()
                else {
                    return;
                };
                if let Some(actual) = appearance::select_scheme(ui, &name) {
                    if let Some(dialog) = self.settings_dialog.as_mut() {
                        dialog.scheme_index = index;
                        ui[dialog.scheme_combo].set_selected(Some(index));
                    }
                    self.appearance.scheme = actual;
                    self.refresh_after_appearance(ui);
                }
            }
            WorkMsg::SettingsProjectsFolder(text) => {
                if let Some(dialog) = self.settings_dialog.as_mut() {
                    dialog.projects_folder = text;
                }
            }
            WorkMsg::SettingsImportFolder(text) => {
                if let Some(dialog) = self.settings_dialog.as_mut() {
                    dialog.import_folder = text;
                }
            }
            WorkMsg::SettingsExportFolder(text) => {
                if let Some(dialog) = self.settings_dialog.as_mut() {
                    dialog.export_folder = text;
                }
            }
            WorkMsg::SettingsResetLayout => {
                if let Some(dialog) = self.settings_dialog.as_mut() {
                    dialog.reset_layout = true;
                    ui[dialog.layout_label]
                        .set_caption("Layout reset is pending. Click OK to apply.");
                }
            }
            WorkMsg::SettingsReopenLastProject(on) => {
                if let Some(dialog) = self.settings_dialog.as_mut() {
                    dialog.reopen_last_project = on;
                }
            }
            WorkMsg::SettingsShowStartPage(on) => {
                if let Some(dialog) = self.settings_dialog.as_mut() {
                    dialog.show_start_page_on_open = on;
                }
            }
            WorkMsg::SettingsClearRecent => {
                if let Some(dialog) = self.settings_dialog.as_mut() {
                    dialog.recent_projects.clear();
                    ui[dialog.recent_list].set_items(recent_items(&[]));
                }
            }
            WorkMsg::SettingsResult(result) => {
                let Some(dialog) = self.settings_dialog.take() else {
                    return;
                };
                if result != bevel::ModalResult::Ok {
                    self.appearance = appearance::apply(
                        ui,
                        &self.settings.theme,
                        &self.settings.color_scheme,
                        Some(&self.appearance.theme),
                    );
                    self.refresh_after_appearance(ui);
                    return;
                }
                self.commit_settings(ui, dialog);
            }
            _ => {}
        }
    }

    fn commit_settings(&mut self, ui: &mut Ui<Msg>, dialog: SettingsDialog) {
        self.settings.default_projects_folder = dialog.projects_folder.trim().to_owned();
        self.settings.default_import_folder = dialog.import_folder.trim().to_owned();
        self.settings.default_export_folder = dialog.export_folder.trim().to_owned();
        self.settings.recent_projects = dialog.recent_projects;
        self.settings.reopen_last_project = dialog.reopen_last_project;
        self.settings.show_start_page_on_open = dialog.show_start_page_on_open;
        self.settings.theme = appearance::theme_names()
            .get(dialog.theme_index)
            .copied()
            .unwrap_or(appearance::DEFAULT_THEME)
            .to_owned();
        self.settings.color_scheme = dialog
            .schemes
            .get(dialog.scheme_index)
            .cloned()
            .unwrap_or_else(|| self.appearance.scheme.clone());
        self.appearance = Appearance {
            theme: self.settings.theme.clone(),
            scheme: self.settings.color_scheme.clone(),
        };
        if dialog.reset_layout {
            self.reset_layout(ui);
        }
        self.save_settings(ui);
        self.refresh_recent_menu(ui);
        if self.open.is_none() && self.welcome_panel.is_some() {
            self.close_welcome(ui);
            self.show_welcome(ui);
        }
        status::set_message(
            ui,
            self.status,
            if dialog.reset_layout {
                "Settings saved; layout reset"
            } else {
                "Settings saved"
            },
        );
        self.log_output(ui, "Saved user settings".to_owned());
    }

    pub(crate) fn open_settings_dialog(&mut self, ui: &mut Ui<Msg>) {
        if self.settings_dialog.is_some() {
            return;
        }
        let dialog = show_settings_dialog(ui, self.form, &self.settings, &self.appearance);
        self.settings_dialog = Some(dialog);
    }
}
