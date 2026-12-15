//! The EO Studio application state and message loop.

use std::path::{Path, PathBuf};
#[cfg(test)]
use std::sync::Mutex;

use bevel::{
    Application, CommandBarStyle, DockHost, DockLayout, DockPanel, Font, FormId, Handle, ListView,
    Memo, MessageButtons, MessageIcon, ModalResult, ScrollBars, StatusBar, ToolBar, TreeView, Ui,
};
use eostudio_core::index::RefIndex;
use eostudio_core::project::{NativeFs, Project};
use eostudio_core::validate::{self, Problem};

use crate::art;
use crate::dialogs;
use crate::documents::{DocKey, Document, document_title, placeholder_text};
use crate::msg::{DockMsg, DocumentMsg, HelpMsg, MenuMsg, Msg, PanelKind, ProjectMsg, ViewMsg};
use crate::settings::Settings;
use crate::shell::project_tree::{self, ProjectTreeState};
use crate::shell::{dock, menus, status, toolbar};

const FONT: &[u8] = include_bytes!("../../../../bevel/assets/fonts/wine-ms-sans-serif.bvf");

const WINDOW_WIDTH: i32 = 1100;
const WINDOW_HEIGHT: i32 = 720;

/// A loaded project together with its derived reference index and validation findings.
#[derive(Debug, Clone)]
pub struct OpenProject {
    pub path: PathBuf,
    pub project: Project,
    pub refs: RefIndex,
    pub problems: Vec<Problem>,
    pub load_ms: u64,
}

/// The application shell state.
pub struct App {
    pub(crate) form: FormId,
    pub(crate) dock: Handle<DockHost<Msg>>,
    pub(crate) project_panel: Handle<DockPanel>,
    pub(crate) problems_panel: Handle<DockPanel>,
    pub(crate) output_panel: Handle<DockPanel>,
    pub(crate) project_tree: Handle<TreeView<Msg>>,
    pub(crate) tree: ProjectTreeState,
    pub(crate) problems_list: Handle<ListView<Msg>>,
    pub(crate) output: Handle<Memo<Msg>>,
    pub(crate) toolbar: Handle<ToolBar<Msg>>,
    pub(crate) status: Handle<StatusBar>,
    pub(crate) default_layout: Option<DockLayout>,
    pub(crate) settings: Settings,
    pub(crate) open: Option<OpenProject>,
    pub(crate) documents: Vec<Document>,
    pub(crate) output_lines: Vec<String>,
    pub(crate) pending_load: Option<u64>,
    pub(crate) load_task: Option<bevel::Task>,
    pub(crate) next_load_token: u64,
    pub(crate) open_dialog: bool,
    pub(crate) open_dialog_path: String,
}

impl Application for App {
    type Message = Msg;

    fn init(ui: &mut Ui<Msg>) -> Self {
        ui.set_font(Font::from_bytes(FONT).expect("the bundled font is valid"));
        ui.set_theme(bevel::Theme::classic());
        ui.set_command_bar_style(CommandBarStyle::Flat);
        let images = art::images();
        ui.set_menu_images(images.clone());

        let settings = Settings::load();
        let mut form = ui
            .form()
            .caption("EO Studio")
            .icon(art::app_icon())
            .size(WINDOW_WIDTH, WINDOW_HEIGHT)
            .menu(menus::main_menu(&settings.recent_projects, &[]))
            .on_key(project_tree::form_key)
            .on_context_menu(project_tree::form_context_menu)
            .on_close(Msg::Menu(MenuMsg::Exit));
        let form_id = form.id();
        let toolbar = form.add(toolbar::build(images));
        let status = form.add(status::build());
        let chrome = dock::build(&mut form);
        let default_layout = chrome.default_layout;
        let tree = ProjectTreeState::new(chrome.project_body, chrome.project_filter);

        let mut app = App {
            form: form_id,
            dock: chrome.host,
            project_panel: chrome.project_panel,
            problems_panel: chrome.problems_panel,
            output_panel: chrome.output_panel,
            project_tree: chrome.project_tree,
            tree,
            problems_list: chrome.problems_list,
            output: chrome.output,
            toolbar,
            status,
            default_layout,
            settings,
            open: None,
            documents: Vec::new(),
            output_lines: Vec::new(),
            pending_load: None,
            load_task: None,
            next_load_token: 1,
            open_dialog: false,
            open_dialog_path: String::new(),
        };

        // Restore the saved dock layout after the default arrangement has been captured.
        if let Some(text) = app.settings.dock_layout.as_deref()
            && let Ok(layout) = DockLayout::load(text)
        {
            ui.apply_dock_layout(app.dock, &layout);
        }

        app.refresh_view_checks(ui);
        app.refresh_commands(ui);
        app.refresh_window_menu(ui);
        app.sync_caption(ui);
        app.log_output(ui, "EO Studio ready".to_owned());

        if let Some(path) = startup_path() {
            app.open_project(ui, path);
        }
        app
    }

    fn update(&mut self, message: Msg, ui: &mut Ui<Msg>) {
        self.handle_message(message, ui);
    }
}

impl App {
    fn handle_message(&mut self, message: Msg, ui: &mut Ui<Msg>) {
        match message {
            Msg::Menu(message) => self.handle_menu(ui, message),
            Msg::Dock(message) => self.handle_dock(ui, message),
            Msg::Project(message) => self.handle_project(ui, message),
            Msg::Document(message) => self.handle_document(ui, message),
            Msg::View(message) => self.handle_view(ui, message),
            Msg::Help(message) => self.handle_help(ui, message),
            Msg::Tree(message) => self.handle_tree_message(ui, message),
        }
    }

    fn handle_menu(&mut self, ui: &mut Ui<Msg>, message: MenuMsg) {
        match message {
            MenuMsg::NewProject => {
                status::set_message(ui, self.status, "New Project is not available yet");
            }
            MenuMsg::OpenProject => self.show_open_dialog(ui),
            MenuMsg::OpenRecent(path) => self.open_project(ui, path),
            MenuMsg::Save => self.save_project(ui),
            MenuMsg::CloseProject => self.close_project(ui),
            MenuMsg::Exit => self.exit(ui),
            MenuMsg::Undo => status::set_message(ui, self.status, "Undo is not available yet"),
            MenuMsg::Redo => status::set_message(ui, self.status, "Redo is not available yet"),
            MenuMsg::Cut => status::set_message(ui, self.status, "Cut is not available yet"),
            MenuMsg::Copy => status::set_message(ui, self.status, "Copy is not available yet"),
            MenuMsg::Paste => status::set_message(ui, self.status, "Paste is not available yet"),
            MenuMsg::Find => status::set_message(ui, self.status, "Find is not available yet"),
            MenuMsg::Validate => self.validate_project(ui),
            MenuMsg::Unavailable(label) => {
                status::set_message(ui, self.status, format!("{label} is not available yet"));
            }
        }
    }

    fn handle_dock(&mut self, ui: &mut Ui<Msg>, message: DockMsg) {
        match message {
            DockMsg::Close(id) => {
                if let Some(document) = self
                    .documents
                    .iter_mut()
                    .find(|document| document.key.panel_id() == id)
                {
                    document.open = false;
                    self.refresh_window_menu(ui);
                }
                self.refresh_view_checks(ui);
            }
            DockMsg::Activate(id) => {
                let _ = id;
            }
            DockMsg::StateChanged(id, state) => {
                let _ = (id, state);
            }
            DockMsg::LayoutChanged => self.persist_layout(ui),
            DockMsg::DocumentOrderChanged(order) => {
                let _ = order;
                self.persist_layout(ui);
            }
        }
    }

    fn handle_project(&mut self, ui: &mut Ui<Msg>, message: ProjectMsg) {
        match message {
            ProjectMsg::OpenDialogPath(path) => self.open_dialog_path = path,
            ProjectMsg::OpenDialogResult(result) => {
                self.open_dialog = false;
                if result == ModalResult::Ok {
                    let path = self.open_dialog_path.trim().to_owned();
                    if path.is_empty() {
                        status::set_message(ui, self.status, "No project folder entered");
                    } else {
                        self.open_project(ui, PathBuf::from(path));
                    }
                }
            }
            ProjectMsg::Loaded {
                token,
                path,
                result,
            } => {
                if self.pending_load != Some(token) {
                    return;
                }
                self.pending_load = None;
                self.load_task = None;
                match result {
                    Ok(open) => self.finish_open_project(ui, *open),
                    Err(error) => self.report_open_error(ui, &path, &error),
                }
            }
        }
    }

    fn handle_document(&mut self, ui: &mut Ui<Msg>, message: DocumentMsg) {
        match message {
            DocumentMsg::Open(key) => self.open_document(key, ui),
            DocumentMsg::Activate(key) => self.activate_document(ui, &key),
            DocumentMsg::CloseAll => self.close_all_documents(ui),
        }
    }

    fn handle_view(&mut self, ui: &mut Ui<Msg>, message: ViewMsg) {
        match message {
            ViewMsg::TogglePanel(kind) => {
                let (panel, id) = self.panel_handle(kind);
                let closed = ui[self.dock].is_panel_closed(id).unwrap_or(false);
                if closed {
                    ui.show_panel(panel);
                    ui.activate_panel(panel);
                } else {
                    ui.close_panel(panel);
                }
                self.refresh_view_checks(ui);
                self.persist_layout(ui);
            }
            ViewMsg::ResetLayout => self.reset_layout(ui),
        }
    }

    fn handle_help(&mut self, ui: &mut Ui<Msg>, message: HelpMsg) {
        match message {
            HelpMsg::About => {
                let text = format!(
                    "EO Studio {}\nA source-controlled data studio for Endless Online.\n\nBuilt on bevel {}.",
                    env!("CARGO_PKG_VERSION"),
                    bevel::VERSION
                );
                ui.message_box(
                    self.form,
                    &text,
                    "About EO Studio",
                    MessageIcon::Information,
                    MessageButtons::Ok,
                    |_| Msg::Help(HelpMsg::MessageBoxClosed),
                );
            }
            HelpMsg::MessageBoxClosed => {}
        }
    }

    fn show_open_dialog(&mut self, ui: &mut Ui<Msg>) {
        if self.open_dialog {
            return;
        }
        let initial = self
            .open
            .as_ref()
            .map(|open| open.path.to_string_lossy().into_owned())
            .or_else(|| self.settings.recent_projects.first().cloned())
            .unwrap_or_default();
        self.open_dialog_path = initial.clone();
        self.open_dialog = true;
        dialogs::show_open_project_dialog(ui, self.form, &initial);
    }

    fn open_project(&mut self, ui: &mut Ui<Msg>, path: PathBuf) {
        let path = if path.is_absolute() {
            path
        } else if let Ok(cwd) = std::env::current_dir() {
            cwd.join(path)
        } else {
            path
        };
        if let Some(task) = self.load_task.take() {
            task.abort();
        }
        let token = self.next_load_token;
        self.next_load_token += 1;
        self.pending_load = Some(token);
        status::set_message(ui, self.status, format!("Opening {}...", path.display()));
        self.log_output(ui, format!("Opening project: {}", path.display()));

        let loaded_path = path.clone();
        let task = ui.spawn(async move {
            let start = std::time::Instant::now();
            let root = loaded_path.to_string_lossy().into_owned();
            let result = match Project::load(&NativeFs, &root) {
                Ok(project) => {
                    let refs = RefIndex::build(&project);
                    let problems = validate::validate(&project, &refs);
                    let elapsed = start.elapsed().as_millis();
                    let load_ms = elapsed.min(u128::from(u64::MAX)) as u64;
                    Ok(Box::new(OpenProject {
                        path: loaded_path.clone(),
                        project,
                        refs,
                        problems,
                        load_ms,
                    }))
                }
                Err(error) => Err(error.to_string()),
            };
            Msg::Project(ProjectMsg::Loaded {
                token,
                path: loaded_path,
                result,
            })
        });
        self.load_task = Some(task);
    }

    fn finish_open_project(&mut self, ui: &mut Ui<Msg>, open: OpenProject) {
        self.discard_documents(ui);
        let name = open.project.manifest.name.clone();
        let problems = open.problems.clone();
        let load_ms = open.load_ms;
        let path = open.path.to_string_lossy().into_owned();
        self.open = Some(open);

        self.tree_project_loaded(ui);
        dock::set_problems_rows(ui, self.problems_list, &problems);
        status::set_project(ui, self.status, name);
        status::set_problems(ui, self.status, &problems);
        let loaded = format!("Loaded project in {load_ms} ms");
        status::set_message(ui, self.status, loaded.clone());
        self.log_output(ui, loaded);

        self.settings.add_recent(&path);
        self.save_settings(ui);
        self.refresh_recent_menu(ui);
        self.refresh_commands(ui);
        self.refresh_window_menu(ui);
        self.refresh_view_checks(ui);
        self.sync_caption(ui);
    }

    fn report_open_error(&mut self, ui: &mut Ui<Msg>, path: &Path, error: &str) {
        status::set_message(ui, self.status, "Failed to open project");
        self.log_output(ui, format!("Failed to open {}: {error}", path.display()));
        let text = format!("Could not open project:\n{}\n\n{error}", path.display());
        ui.message_box(
            self.form,
            &text,
            "Open Project",
            MessageIcon::Error,
            MessageButtons::Ok,
            |_| Msg::Help(HelpMsg::MessageBoxClosed),
        );
    }

    fn save_project(&mut self, ui: &mut Ui<Msg>) {
        let Some(open) = self.open.as_mut() else {
            return;
        };
        let root = open.path.to_string_lossy().into_owned();
        let result = open
            .project
            .save(&NativeFs, &root)
            .map_err(|error| error.to_string());
        match result {
            Ok(()) => {
                status::set_message(ui, self.status, "Project saved");
                self.log_output(ui, "Saved project".to_owned());
                self.sync_caption(ui);
            }
            Err(error) => {
                status::set_message(ui, self.status, "Save failed");
                self.log_output(ui, format!("Save failed: {error}"));
                let text = format!("Could not save project:\n\n{error}");
                ui.message_box(
                    self.form,
                    &text,
                    "Save Project",
                    MessageIcon::Error,
                    MessageButtons::Ok,
                    |_| Msg::Help(HelpMsg::MessageBoxClosed),
                );
            }
        }
    }

    fn close_project(&mut self, ui: &mut Ui<Msg>) {
        if let Some(task) = self.load_task.take() {
            task.abort();
        }
        self.pending_load = None;
        self.discard_documents(ui);
        self.open = None;
        self.tree_project_closed(ui);
        dock::set_problems_rows(ui, self.problems_list, &[]);
        status::set_project(ui, self.status, "No project");
        status::set_problems(ui, self.status, &[]);
        status::set_message(ui, self.status, "Closed project");
        self.log_output(ui, "Closed project".to_owned());
        self.refresh_commands(ui);
        self.refresh_window_menu(ui);
        self.sync_caption(ui);
    }

    fn validate_project(&mut self, ui: &mut Ui<Msg>) {
        let Some(open) = self.open.as_mut() else {
            return;
        };
        let refs = RefIndex::build(&open.project);
        let problems = validate::validate(&open.project, &refs);
        open.refs = refs;
        open.problems = problems;
        let problems = open.problems.clone();
        dock::set_problems_rows(ui, self.problems_list, &problems);
        status::set_problems(ui, self.status, &problems);
        let message = format!("Validated project: {} problem(s)", problems.len());
        status::set_message(ui, self.status, message.clone());
        self.log_output(ui, message);
    }

    /// Opens (or reactivates) a placeholder document tab.
    pub fn open_document(&mut self, key: DocKey, ui: &mut Ui<Msg>) {
        if let Some(index) = self.documents.iter().position(|doc| doc.key == key) {
            let panel = self.documents[index].panel;
            if self.documents[index].open {
                ui.activate_panel(panel);
            } else {
                ui.show_panel(panel);
                ui.activate_panel(panel);
                self.documents[index].open = true;
                self.refresh_window_menu(ui);
            }
            return;
        }

        let project = self.open.as_ref().map(|open| &open.project);
        let title = document_title(project, &key);
        let text = placeholder_text(project, &key, &title);
        let id = key.panel_id();
        let body = Memo::new(text)
            .read_only(true)
            .word_wrap(false)
            .scroll_bars(ScrollBars::Both);
        let (panel, _) = ui.dock_document(self.dock, DockPanel::new(title.as_str()).id(id), body);
        self.documents.push(Document {
            key,
            panel,
            open: true,
            dirty: false,
        });
        ui.activate_panel(panel);
        self.refresh_window_menu(ui);
        let message = format!("Opened {title}");
        status::set_message(ui, self.status, message);
    }

    fn activate_document(&mut self, ui: &mut Ui<Msg>, key: &DocKey) {
        let Some(index) = self.documents.iter().position(|doc| &doc.key == key) else {
            self.open_document(key.clone(), ui);
            return;
        };
        let panel = self.documents[index].panel;
        if !self.documents[index].open {
            ui.show_panel(panel);
            self.documents[index].open = true;
            self.refresh_window_menu(ui);
        }
        ui.activate_panel(panel);
    }

    fn close_all_documents(&mut self, ui: &mut Ui<Msg>) {
        for document in &mut self.documents {
            if document.open {
                ui.close_panel(document.panel);
                document.open = false;
            }
        }
        self.refresh_window_menu(ui);
        status::set_message(ui, self.status, "Closed all documents");
    }

    fn discard_documents(&mut self, ui: &mut Ui<Msg>) {
        for document in &self.documents {
            if document.open {
                ui.close_panel(document.panel);
            }
        }
        self.documents.clear();
    }

    fn panel_handle(&self, kind: PanelKind) -> (Handle<DockPanel>, &'static str) {
        match kind {
            PanelKind::Project => (self.project_panel, dock::PROJECT_ID),
            PanelKind::Problems => (self.problems_panel, dock::PROBLEMS_ID),
            PanelKind::Output => (self.output_panel, dock::OUTPUT_ID),
        }
    }

    fn reset_layout(&mut self, ui: &mut Ui<Msg>) {
        let Some(mut layout) = self.default_layout.clone() else {
            ui.reset_dock_layout(self.dock);
            self.refresh_view_checks(ui);
            return;
        };
        if let Some(current) = ui.dock_layout(self.dock) {
            for panel in current.panels {
                if panel.document {
                    layout.panels.push(panel);
                }
            }
        }
        ui.apply_dock_layout(self.dock, &layout);
        self.settings.dock_layout = None;
        self.save_settings(ui);
        self.refresh_view_checks(ui);
        status::set_message(ui, self.status, "Layout reset");
    }

    fn persist_layout(&mut self, ui: &mut Ui<Msg>) {
        if let Some(text) = ui.save_dock_layout(self.dock) {
            self.settings.dock_layout = Some(text);
        }
        self.save_settings(ui);
    }

    fn save_settings(&mut self, ui: &mut Ui<Msg>) {
        let result = self.settings.save();
        if let Err(error) = result {
            self.log_output(ui, format!("Could not save settings: {error}"));
        }
    }

    fn exit(&mut self, ui: &mut Ui<Msg>) {
        if let Some(text) = ui.save_dock_layout(self.dock) {
            self.settings.dock_layout = Some(text);
        }
        let result = self.settings.save();
        if let Err(error) = result {
            self.log_output(ui, format!("Could not save settings: {error}"));
        }
        ui.close(self.form);
    }

    fn log_output(&mut self, ui: &mut Ui<Msg>, line: String) {
        self.output_lines.push(line);
        dock::set_output_lines(ui, self.output, &self.output_lines);
    }

    fn refresh_recent_menu(&self, ui: &mut Ui<Msg>) {
        menus::update_recent_menu(ui, self.form, &self.settings.recent_projects);
    }

    fn refresh_window_menu(&self, ui: &mut Ui<Msg>) {
        let project = self.open.as_ref().map(|open| &open.project);
        let documents: Vec<(DocKey, String)> = self
            .documents
            .iter()
            .filter(|document| document.open)
            .map(|document| (document.key.clone(), document_title(project, &document.key)))
            .collect();
        menus::update_window_menu(ui, self.form, &documents);
    }

    fn refresh_commands(&self, ui: &mut Ui<Msg>) {
        let has_project = self.open.is_some();
        menus::set_project_commands(ui, self.form, has_project);
        toolbar::set_enabled(ui, self.toolbar, has_project);
    }

    fn refresh_view_checks(&self, ui: &mut Ui<Msg>) {
        for (kind, id) in [
            (PanelKind::Project, dock::PROJECT_ID),
            (PanelKind::Problems, dock::PROBLEMS_ID),
            (PanelKind::Output, dock::OUTPUT_ID),
        ] {
            let closed = ui[self.dock].is_panel_closed(id).unwrap_or(true);
            menus::set_view_check(ui, self.form, kind, !closed);
        }
    }

    fn any_dirty(&self) -> bool {
        self.open
            .as_ref()
            .is_some_and(|open| open.project.is_dirty())
            || self.documents.iter().any(|document| document.dirty)
    }

    fn sync_caption(&self, ui: &mut Ui<Msg>) {
        let mut caption = String::from("EO Studio");
        if let Some(open) = &self.open {
            caption.push_str(" \u{2014} ");
            caption.push_str(&open.project.manifest.name);
        }
        if self.any_dirty() {
            caption.push_str(" *");
        }
        ui.set_caption(self.form, caption);
    }
}

#[cfg(test)]
static TEST_STARTUP_PATH: Mutex<Option<PathBuf>> = Mutex::new(None);

#[cfg(test)]
pub(crate) fn set_startup_path_for_test(path: Option<PathBuf>) {
    if let Ok(mut guard) = TEST_STARTUP_PATH.lock() {
        *guard = path;
    }
}

#[cfg(test)]
fn startup_path() -> Option<PathBuf> {
    TEST_STARTUP_PATH
        .lock()
        .ok()
        .and_then(|mut guard| guard.take())
}

#[cfg(not(test))]
fn startup_path() -> Option<PathBuf> {
    std::env::args_os().nth(1).map(PathBuf::from)
}
