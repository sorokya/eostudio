//! Settings dialog (M11 B, Tools > Options): default folders, recent projects
//! and layout reset. Preferences are stored per user in `settings.rs`.

use bevel::{
    BorderStyle, Button, CheckBox, Column, Edit, FormId, GroupBox, Handle, Label, ListItem,
    ListView, Ui,
};

use crate::app::App;
use crate::dialogs::messages::{FolderTarget, WorkMsg};
use crate::msg::Msg;
use crate::settings::Settings;
use crate::shell::status;

pub struct SettingsDialog {
    #[allow(dead_code)] // kept for tests and future focus handling
    pub form: FormId,
    pub projects_edit: Handle<Edit<Msg>>,
    pub import_edit: Handle<Edit<Msg>>,
    pub export_edit: Handle<Edit<Msg>>,
    pub recent_list: Handle<ListView<Msg>>,
    #[allow(dead_code)] // kept for tests and future focus tweaks
    pub reopen_check: Handle<CheckBox<Msg>>,
    #[allow(dead_code)] // kept for tests and focus handling
    pub start_page_check: Handle<CheckBox<Msg>>,
    pub layout_label: Handle<Label>,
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
) -> SettingsDialog {
    let width = 640;
    let height = 587;
    let mut form = ui
        .form()
        .caption("Options")
        .client_size(width, height)
        .border(BorderStyle::Dialog)
        .modal(owner)
        .centered()
        .on_result(|result| Msg::Work(WorkMsg::SettingsResult(result)));

    let folders = form.add(GroupBox::new("Default Folders").bounds(12, 10, width - 24, 160));
    form.add_to(folders, Label::new("&Projects:").bounds(12, 28, 80, 14));
    let projects_edit = form.add_to(
        folders,
        Edit::new(settings.default_projects_folder.clone())
            .accessible_name("Projects folder")
            .hint("Leave blank to use the current folder")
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
            .accessible_name("Import folder")
            .hint("Leave blank to use the open project folder (or its parent)")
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
            .accessible_name("Export folder")
            .hint("Leave blank to use build inside the project folder")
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

    let recent_group = form.add(GroupBox::new("Recent Projects").bounds(12, 178, width - 24, 174));
    let recent_button_x = width - 24 - 12 - 96;
    let recent_list = form.add_to(
        recent_group,
        ListView::new()
            .row_height(crate::list_style::TEXT_ROW_HEIGHT)
            .accessible_name("Recent Projects")
            .row_select(true)
            .show_header(false)
            .column(Column::new("Project").width(recent_button_x - 8 - 12))
            .items(recent_items(&settings.recent_projects))
            .bounds(12, 24, recent_button_x - 8 - 12, 116),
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
            .bounds(12, 144, 400, 14),
    );

    let startup_group = form.add(GroupBox::new("Startup").bounds(12, 360, width - 24, 96));
    let reopen_check = form.add_to(
        startup_group,
        CheckBox::new("Reopen last project on start")
            .checked(settings.reopen_last_project)
            .hint("Open the most recent project when EO Studio starts")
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
            .hint("Open the Start page when a project opens with no documents")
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

    let layout_group = form.add(GroupBox::new("Layout").bounds(12, 464, width - 24, 76));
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
    form.ui()[projects_edit].select(0, 0);
    form.ui()[import_edit].select(0, 0);
    form.ui()[export_edit].select(0, 0);
    form.ui().focus(projects_edit);
    SettingsDialog {
        form: form.id(),
        projects_edit,
        import_edit,
        export_edit,
        recent_list,
        reopen_check,
        start_page_check,
        layout_label,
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
        let dialog = show_settings_dialog(ui, self.form, &self.settings);
        self.settings_dialog = Some(dialog);
    }
}
