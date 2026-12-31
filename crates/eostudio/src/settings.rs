//! Per-user settings (recent projects and the saved dock layout), stored in the OS config
//! directory and never inside a project (DESIGN.md §6.1, M3 A1).

#[cfg(test)]
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::client_view::ClientPlace;
use crate::map_doc::{MapPosition, MapViewState};
use crate::outfit::OutfitSettings;

/// Maximum number of recent projects remembered.
pub const RECENT_LIMIT: usize = 10;

/// Maximum number of recent documents remembered per project.
pub const RECENT_DOCUMENTS_LIMIT: usize = 10;

/// Default height of the Problems dock in logical pixels: title bar, filter row and
/// three report rows plus bevel's bottom tab strip; editors keep the rest of the height.
pub const PROBLEMS_DOCK_DEFAULT_HEIGHT: i32 = 140;

const SETTINGS_FILE: &str = "settings.toml";
const APP_DIR: &str = "eostudio";

/// Reopenable per-project workspace: open document tabs, the active one and the
/// expanded Project tree sections.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectWorkspace {
    /// Document keys encoded with `documents::encode_document_key`, in left-to-right tab
    /// order across both groups (left group first, then right).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub documents: Vec<String>,
    /// The globally active document key (encoded), if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active: Option<String>,
    /// Document keys in the right-hand (second) side-by-side group, in tab order. Empty
    /// when the document area is not split.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub right_documents: Vec<String>,
    /// The active document of the left group, encoded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left_active: Option<String>,
    /// The active document of the right group, encoded (when split).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right_active: Option<String>,
    /// Pinned document keys, encoded.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pinned: Vec<String>,
    /// Expanded Project tree section ids (`items`, `maps`, ...).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tree_expanded: Vec<String>,
    /// Saved map view centre and zoom by encoded document key.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub map_positions: BTreeMap<String, MapPosition>,
}

/// Remembered quest editor side panel state: an explicit show/hide choice and width.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestPanelPrefs {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visible: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<i32>,
}

fn default_true() -> bool {
    true
}

fn default_body_strength() -> u8 {
    40
}

fn is_zero(value: &i64) -> bool {
    *value == 0
}

/// Remembered Client View choices for one project (place, grid and zoom),
/// stored with the user's settings rather than in the project.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaintClientPrefs {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<ClientPlace>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grid: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zoom: Option<u16>,
}

/// One project's remembered Export Client Drawing choices.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientDrawingExportSettings {
    /// Selected export format index (`ClientDrawingFormat::ALL` order).
    #[serde(default)]
    pub format: usize,
    /// Whether only values changed from the client default are exported.
    #[serde(default)]
    pub changed_only: bool,
    /// Selected category keys; `None` means every category.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub categories: Option<Vec<String>>,
    /// Last output folder chosen for this project.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub output: String,
}

/// One project's remembered Export Interface choices.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuiExportSettings {
    /// Selected export format index (`GuiExportFormat::ALL` order).
    #[serde(default)]
    pub format: usize,
    /// Selected pictures mode index (`GuiPictures::ALL` order).
    #[serde(default)]
    pub pictures: usize,
    /// Whether GUIDE.md and the example viewer page are written.
    #[serde(default = "default_true")]
    pub include_example: bool,
    /// Whether previews are written with the screens.
    #[serde(default)]
    pub include_previews: bool,
    /// Whether sample item, spell and NPC pictures are written.
    #[serde(default)]
    pub include_pictures: bool,
    /// Last output folder chosen for this project.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub output: String,
}

impl Default for GuiExportSettings {
    fn default() -> Self {
        Self {
            format: 0,
            pictures: 0,
            include_example: true,
            include_previews: false,
            include_pictures: false,
            output: String::new(),
        }
    }
}

/// The user's settings file contents.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    /// Project directory paths, most recent first.
    #[serde(default)]
    pub recent_projects: Vec<String>,
    /// Date each recent project was last opened, keyed by [`Self::recent_key`].
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub recent_project_dates: BTreeMap<String, String>,
    /// The default dock host layout as RON text (`DockLayout::save`), used for new
    /// projects and as the fallback when a project has no saved layout. Also kept in
    /// sync with the last saved project layout for compatibility with older settings.
    #[serde(default)]
    pub dock_layout: Option<String>,
    /// Dock host client size when `dock_layout` was captured, so restoring it in
    /// a smaller window can limit panel sizes to what fits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dock_layout_size: Option<(i32, i32)>,
    /// Saved dock host layouts by canonical project path (RON text). Layouts are
    /// per project but stored with the user's settings, never inside the project.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub project_layouts: BTreeMap<String, String>,
    /// Dock host client size when each project layout was captured.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub project_layout_sizes: BTreeMap<String, (i32, i32)>,
    /// Remembered record-editor tab captions per canonical project path and table.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub project_tabs: BTreeMap<String, BTreeMap<String, String>>,
    /// Last folder used by a graphics import file dialog per canonical project path.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub project_import_folders: BTreeMap<String, String>,
    /// Last folder used by a graphics export file or folder dialog per canonical project path.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub project_export_folders: BTreeMap<String, String>,
    /// Remembered list-column widths per canonical project path and panel id.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub project_columns: BTreeMap<String, BTreeMap<String, Vec<i32>>>,
    /// Remembered record-grid column widths per canonical project path, record
    /// table and column key. Columns present here are user-set and never
    /// overwritten by autosize.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub project_grid_columns: BTreeMap<String, BTreeMap<String, BTreeMap<String, i32>>>,
    /// Reopenable document tabs, active document and tree expansion per project.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub project_workspace: BTreeMap<String, ProjectWorkspace>,
    /// Quest editor side panel visibility and width per project.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub quest_side_panels: BTreeMap<String, QuestPanelPrefs>,
    /// Remembered equipment-preview outfit (chosen worn items and appearance) per project.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub project_outfits: BTreeMap<String, OutfitSettings>,
    /// Sorted short hashes of the distinct linkable items the user chose not
    /// to link, per canonical project path. A new item asks again.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub project_declined_link_items: BTreeMap<String, Vec<String>>,
    /// Whether Paint shows the live Client View beside the canvas (on by default).
    #[serde(default = "default_true")]
    pub paint_client_view: bool,
    /// Remembered Client View divider position in thousandths of the split area
    /// (`None` uses 50/50).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paint_client_split: Option<u16>,
    /// Remembered Client View place, grid and zoom per project.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub paint_client_projects: BTreeMap<String, PaintClientPrefs>,
    /// Whether Paint shows the see-through character body behind worn art.
    #[serde(default = "default_true")]
    pub paint_show_body: bool,
    /// Whether the Interface editor collapses its Parts/Properties side pane.
    #[serde(default)]
    pub gui_side_collapsed: bool,
    /// Remembered Try It Contents panel state (`None` lets it start expanded or
    /// collapse when that gives a 1:1 game view).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub try_it_side_collapsed: Option<bool>,
    /// Remembered What Happened strip height in logical pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub try_it_log_height: Option<i32>,
    /// Whether the Interface editor shows windows on the dimmed game screen.
    #[serde(default = "default_true")]
    pub gui_show_game_screen: bool,
    /// Body opacity strength in percent (10..=100, default 40).
    #[serde(default = "default_body_strength")]
    pub paint_body_strength: u8,
    /// Chosen body skin row (0-based; default 0).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub paint_body_skin: i64,
    /// Explicit body gender when one picture serves both (None defaults by
    /// graphic kind).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paint_body_male: Option<bool>,
    /// Remembered Problems dock height in logical pixels (`None` uses the 120 px default).
    #[serde(default)]
    pub problems_dock_height: Option<i32>,
    /// Remembered client-strings detail pane height in logical pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strings_detail_height: Option<i32>,
    /// App-wide map viewer toggles (grid, specs, overlays, layer groups,
    /// animation), shared across maps and sessions.
    #[serde(default)]
    pub map_view: MapViewState,
    /// Default folder offered by the New Project dialog.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub default_projects_folder: String,
    /// Default folder offered by the Import dialog.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub default_import_folder: String,
    /// Default folder offered by the Export dialog.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub default_export_folder: String,
    /// Remembered Client Drawing export choices per canonical project path.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub project_client_drawing_exports: BTreeMap<String, ClientDrawingExportSettings>,
    /// Remembered Export Interface choices per canonical project path.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub project_gui_exports: BTreeMap<String, GuiExportSettings>,
    /// Output folders outside the project that the user allowed builds into,
    /// keyed by canonical project folder then canonical output folder.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub build_output_consents: BTreeMap<String, BTreeSet<String>>,
    /// Remembered recent documents per canonical project path, most recent
    /// first (encoded with `documents::encode_document_key`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub project_recent_documents: BTreeMap<String, Vec<String>>,
    /// Counter raised whenever the recent-document list or the current project
    /// changes, for the Start page's cheap change check. Not saved.
    #[serde(skip)]
    pub recent_documents_revision: u64,
    /// Name of the bevel theme the user chose (Classic, XP or Vista).
    #[serde(default = "default_theme_name")]
    pub theme: String,
    /// Name of the active theme's color scheme.
    #[serde(default = "default_color_scheme_name")]
    pub color_scheme: String,
    /// Reopen the last project when the app starts.
    #[serde(default = "default_true")]
    pub reopen_last_project: bool,
    /// Show the Start page when a project opens (and when no documents are open).
    #[serde(default = "default_true")]
    pub show_start_page_on_open: bool,
    /// Set just before an automatic startup open; cleared when the project
    /// loads or fails cleanly. A leftover value means the previous start
    /// crashed or hung while opening the recent project.
    #[serde(default, skip_serializing_if = "is_false")]
    pub auto_open_in_progress: bool,
}

fn is_false(value: &bool) -> bool {
    !*value
}

fn default_theme_name() -> String {
    crate::appearance::DEFAULT_THEME.to_owned()
}

fn default_color_scheme_name() -> String {
    crate::appearance::DEFAULT_SCHEME.to_owned()
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            recent_projects: Vec::new(),
            recent_project_dates: BTreeMap::new(),
            dock_layout: None,
            dock_layout_size: None,
            project_layouts: BTreeMap::new(),
            project_layout_sizes: BTreeMap::new(),
            project_tabs: BTreeMap::new(),
            project_import_folders: BTreeMap::new(),
            project_export_folders: BTreeMap::new(),
            project_client_drawing_exports: BTreeMap::new(),
            project_gui_exports: BTreeMap::new(),
            project_columns: BTreeMap::new(),
            project_grid_columns: BTreeMap::new(),
            project_workspace: BTreeMap::new(),
            quest_side_panels: BTreeMap::new(),
            project_outfits: BTreeMap::new(),
            project_declined_link_items: BTreeMap::new(),
            paint_client_view: true,
            paint_client_split: None,
            paint_client_projects: BTreeMap::new(),
            paint_show_body: true,
            gui_side_collapsed: false,
            try_it_side_collapsed: None,
            try_it_log_height: None,
            gui_show_game_screen: true,
            paint_body_strength: default_body_strength(),
            paint_body_skin: 0,
            paint_body_male: None,
            problems_dock_height: None,
            strings_detail_height: None,
            map_view: MapViewState::default(),
            default_projects_folder: String::new(),
            default_import_folder: String::new(),
            default_export_folder: String::new(),
            build_output_consents: BTreeMap::new(),
            project_recent_documents: BTreeMap::new(),
            recent_documents_revision: 0,
            theme: default_theme_name(),
            color_scheme: default_color_scheme_name(),
            reopen_last_project: true,
            show_start_page_on_open: true,
            auto_open_in_progress: false,
        }
    }
}

impl Settings {
    /// Loads the user's settings, or defaults if the file is absent or unreadable.
    pub fn load() -> Self {
        let Some(path) = settings_path() else {
            return Self::default();
        };
        let Ok(text) = fs::read_to_string(path) else {
            return Self::default();
        };
        let mut settings: Self = toml::from_str(&text).unwrap_or_default();
        settings.dedupe_recent();
        settings
    }

    /// Writes the settings as canonical TOML.
    pub fn save(&self) -> Result<(), String> {
        let Some(path) = settings_path() else {
            return Ok(());
        };
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        let text = toml::to_string(self).map_err(|error| error.to_string())?;
        fs::write(&path, text).map_err(|error| error.to_string())
    }

    /// Records `path` as the most recent project, deduplicated by
    /// [`Self::recent_key`] (so Windows paths differing only in letter case or
    /// slashes are one entry) and capped at 10 entries.
    pub fn add_recent(&mut self, path: &str) {
        if path.trim().is_empty() {
            return;
        }
        let stored = std::fs::canonicalize(path)
            .map(|resolved| crate::display::display_path(&resolved.to_string_lossy()))
            .unwrap_or_else(|_| crate::display::display_path(path));
        if stored.is_empty() {
            return;
        }
        let key = Self::recent_key(&stored);
        self.recent_projects
            .retain(|entry| Self::recent_key(entry) != key);
        self.recent_projects.insert(0, stored);
        self.recent_projects.truncate(RECENT_LIMIT);
        let today = bevel::Date::today().short();
        let kept: BTreeSet<String> = self
            .recent_projects
            .iter()
            .map(|entry| Self::recent_key(entry))
            .collect();
        self.recent_project_dates
            .retain(|key, _| kept.contains(key));
        self.recent_project_dates.insert(key, today);
    }

    /// Removes every recent entry matching `path` under [`Self::recent_key`].
    /// Returns whether any entry was removed.
    pub fn remove_recent(&mut self, path: &str) -> bool {
        let key = Self::recent_key(path);
        let before = self.recent_projects.len();
        let removed: Vec<String> = self
            .recent_projects
            .iter()
            .filter(|entry| Self::recent_key(entry) == key)
            .cloned()
            .collect();
        self.recent_projects
            .retain(|entry| Self::recent_key(entry) != key);
        for entry in removed {
            self.recent_project_dates.remove(&Self::recent_key(&entry));
        }
        self.recent_projects.len() != before
    }

    /// The date a recent project was last opened, or the manifest's modified
    /// date when no stored date is known (for settings written before dates).
    pub fn recent_project_date(&self, path: &str) -> Option<String> {
        let key = Self::recent_key(path);
        if let Some(date) = self.recent_project_dates.get(&key) {
            return Some(date.clone());
        }
        let manifest = if Path::new(path).is_file() {
            PathBuf::from(path)
        } else {
            Path::new(path).join(eostudio_core::project::MANIFEST_FILE)
        };
        let modified = fs::metadata(manifest).ok()?.modified().ok()?;
        let seconds = modified
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_secs())
            .unwrap_or(0) as i64;
        Some(bevel::Date::from_days(seconds.div_euclid(86_400)).short())
    }

    /// Remembered recent documents for `project`, most recent first, encoded
    /// with `documents::encode_document_key`.
    pub fn recent_documents_for(&self, project: &str) -> Vec<String> {
        self.project_recent_documents
            .get(project)
            .cloned()
            .unwrap_or_default()
    }

    /// Remembers `encoded` as the most recent document of `project`. Returns
    /// whether the list changed.
    pub fn add_recent_document(&mut self, project: &str, encoded: &str) -> bool {
        if encoded.is_empty() {
            return false;
        }
        let entry = self
            .project_recent_documents
            .entry(project.to_owned())
            .or_default();
        let before = entry.clone();
        entry.retain(|existing| existing != encoded);
        entry.insert(0, encoded.to_owned());
        entry.truncate(RECENT_DOCUMENTS_LIMIT);
        let changed = *entry != before;
        if changed {
            self.recent_documents_revision = self.recent_documents_revision.wrapping_add(1);
        }
        changed
    }

    /// Marks the Start page's recent-document view as changed (for example
    /// when another project opens or closes).
    pub fn mark_recent_documents_changed(&mut self) {
        self.recent_documents_revision = self.recent_documents_revision.wrapping_add(1);
    }

    /// Stable comparison key for a recent-project path. Existing paths are
    /// resolved through the filesystem first; Windows-style paths (drive or
    /// UNC) compare slashes and letter case the way Windows does.
    pub fn recent_key(path: &str) -> String {
        let cleaned = crate::display::display_path(path);
        let resolved = std::fs::canonicalize(&cleaned)
            .map(|resolved| crate::display::display_path(&resolved.to_string_lossy()))
            .unwrap_or(cleaned);
        let windows = cfg!(windows) || crate::display::looks_windows_path(&resolved);
        let mut key = if windows {
            resolved.replace('/', "\\").to_lowercase()
        } else {
            resolved
        };
        key = crate::display::trim_trailing_path_separators(&key).to_owned();
        key
    }

    fn dedupe_recent(&mut self) {
        let mut seen = BTreeSet::new();
        self.recent_projects.retain(|entry| {
            let key = Self::recent_key(entry);
            !key.is_empty() && seen.insert(key)
        });
        self.recent_projects.truncate(RECENT_LIMIT);
    }

    /// The stable key used for per-project layout and UI state.
    pub fn project_key(path: &Path) -> String {
        std::fs::canonicalize(path)
            .unwrap_or_else(|_| path.to_path_buf())
            .to_string_lossy()
            .into_owned()
    }

    /// Whether the user allowed builds into `output` for `project`.
    pub fn build_output_allowed(&self, project: &str, output: &str) -> bool {
        self.build_output_consents
            .get(project)
            .is_some_and(|outputs| outputs.contains(output))
    }

    /// Remembers that builds into `output` are allowed for `project`.
    /// Returns whether anything changed.
    pub fn allow_build_output(&mut self, project: &str, output: &str) -> bool {
        self.build_output_consents
            .entry(project.to_owned())
            .or_default()
            .insert(output.to_owned())
    }

    /// The sorted short item hashes the user declined for `project`.
    pub fn declined_link_items(&self, project: &str) -> &[String] {
        self.project_declined_link_items
            .get(project)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// Replaces the declined linkable-item hashes for `project`.
    pub fn set_declined_link_items(&mut self, project: &str, items: &[String]) {
        if items.is_empty() {
            self.project_declined_link_items.remove(project);
            return;
        }
        let mut sorted = items.to_vec();
        sorted.sort();
        sorted.dedup();
        self.project_declined_link_items
            .insert(project.to_owned(), sorted);
    }

    /// The saved layout for `project`, falling back to the default layout.
    pub fn layout_for(&self, project: Option<&str>) -> Option<&str> {
        self.layout_with_size(project).map(|(layout, _)| layout)
    }

    /// The saved layout for `project` and the dock host size where it was captured.
    pub fn layout_with_size(&self, project: Option<&str>) -> Option<(&str, Option<(i32, i32)>)> {
        if let Some(key) = project
            && let Some(text) = self.project_layouts.get(key)
        {
            return Some((
                text,
                self.project_layout_sizes
                    .get(key)
                    .copied()
                    .or(self.dock_layout_size),
            ));
        }
        self.dock_layout
            .as_deref()
            .map(|text| (text, self.dock_layout_size))
    }

    /// Saves (or clears) a layout for `project`. The default layout follows the most
    /// recent project layout so new projects inherit the user's arrangement; clearing
    /// a project layout also clears the default fallback.
    pub fn set_layout(
        &mut self,
        project: Option<&str>,
        layout: Option<String>,
        size: Option<(i32, i32)>,
    ) {
        if let Some(key) = project {
            match &layout {
                Some(text) => {
                    self.project_layouts.insert(key.to_owned(), text.clone());
                    match size {
                        Some(size) => {
                            self.project_layout_sizes.insert(key.to_owned(), size);
                        }
                        None => {
                            self.project_layout_sizes.remove(key);
                        }
                    }
                }
                None => {
                    self.project_layouts.remove(key);
                    self.project_layout_sizes.remove(key);
                }
            }
        }
        self.dock_layout_size = if layout.is_some() { size } else { None };
        self.dock_layout = layout;
    }

    /// Remembered equipment-preview outfit for `project`.
    pub fn outfit_for(&self, project: &str) -> OutfitSettings {
        self.project_outfits
            .get(project)
            .cloned()
            .unwrap_or_default()
    }

    /// Saves (or clears) the equipment-preview outfit for `project`.
    pub fn set_outfit(&mut self, project: &str, outfit: OutfitSettings) {
        if outfit == OutfitSettings::default() {
            self.project_outfits.remove(project);
        } else {
            self.project_outfits.insert(project.to_owned(), outfit);
        }
    }

    /// Remembered Client View prefs for `project`.
    pub fn paint_client_for(&self, project: &str) -> PaintClientPrefs {
        self.paint_client_projects
            .get(project)
            .cloned()
            .unwrap_or_default()
    }

    /// Saves (or clears) the Client View prefs for `project`.
    pub fn set_paint_client(&mut self, project: &str, prefs: PaintClientPrefs) {
        if prefs == PaintClientPrefs::default() {
            self.paint_client_projects.remove(project);
        } else {
            self.paint_client_projects.insert(project.to_owned(), prefs);
        }
    }

    /// Remembered editor tabs for `project`.
    pub fn tabs_for(&self, project: &str) -> BTreeMap<String, String> {
        self.project_tabs.get(project).cloned().unwrap_or_default()
    }

    /// Saves the remembered editor tabs for `project`.
    pub fn set_tabs(&mut self, project: &str, tabs: BTreeMap<String, String>) {
        if tabs.is_empty() {
            self.project_tabs.remove(project);
        } else {
            self.project_tabs.insert(project.to_owned(), tabs);
        }
    }

    /// The last import folder used in `project`, if any.
    pub fn import_folder_for(&self, project: &str) -> Option<String> {
        self.project_import_folders.get(project).cloned()
    }

    /// Remembers the last graphics import folder for `project`.
    pub fn set_import_folder(&mut self, project: &str, folder: &str) {
        if folder.trim().is_empty() {
            self.project_import_folders.remove(project);
        } else {
            self.project_import_folders
                .insert(project.to_owned(), folder.to_owned());
        }
    }

    /// The last export folder used in `project`, if any.
    pub fn export_folder_for(&self, project: &str) -> Option<String> {
        self.project_export_folders.get(project).cloned()
    }

    /// Remembers the last graphics export folder for `project`.
    pub fn set_export_folder(&mut self, project: &str, folder: &str) {
        if folder.trim().is_empty() {
            self.project_export_folders.remove(project);
        } else {
            self.project_export_folders
                .insert(project.to_owned(), folder.to_owned());
        }
    }

    /// Remembered Export Client Drawing choices for `project`.
    pub fn client_drawing_export_for(&self, project: &str) -> ClientDrawingExportSettings {
        self.project_client_drawing_exports
            .get(project)
            .cloned()
            .unwrap_or_default()
    }

    /// Saves or clears the remembered Export Client Drawing choices for `project`.
    pub fn set_client_drawing_export(
        &mut self,
        project: &str,
        settings: ClientDrawingExportSettings,
    ) {
        if settings == ClientDrawingExportSettings::default() {
            self.project_client_drawing_exports.remove(project);
        } else {
            self.project_client_drawing_exports
                .insert(project.to_owned(), settings);
        }
    }

    /// Remembered Export Interface choices for `project`.
    pub fn gui_export_for(&self, project: &str) -> GuiExportSettings {
        self.project_gui_exports
            .get(project)
            .cloned()
            .unwrap_or_default()
    }

    /// Saves or clears the remembered Export Interface choices for `project`.
    pub fn set_gui_export(&mut self, project: &str, settings: GuiExportSettings) {
        if settings == GuiExportSettings::default() {
            self.project_gui_exports.remove(project);
        } else {
            self.project_gui_exports
                .insert(project.to_owned(), settings);
        }
    }

    /// The reopenable workspace saved for `project`.
    pub fn workspace_for(&self, project: &str) -> ProjectWorkspace {
        self.project_workspace
            .get(project)
            .cloned()
            .unwrap_or_default()
    }

    /// Saves (or clears) the reopenable workspace for `project`.
    pub fn set_workspace(&mut self, project: &str, workspace: ProjectWorkspace) {
        if workspace == ProjectWorkspace::default() {
            self.project_workspace.remove(project);
        } else {
            self.project_workspace.insert(project.to_owned(), workspace);
        }
    }

    /// Saves the remembered panel column widths for `project`.
    pub fn set_columns(&mut self, project: &str, columns: BTreeMap<String, Vec<i32>>) {
        if columns.is_empty() {
            self.project_columns.remove(project);
        } else {
            self.project_columns.insert(project.to_owned(), columns);
        }
    }

    /// Remembered record-grid column widths for `project`, keyed by table then
    /// column key.
    pub fn grid_columns_for(&self, project: &str) -> BTreeMap<String, BTreeMap<String, i32>> {
        self.project_grid_columns
            .get(project)
            .cloned()
            .unwrap_or_default()
    }

    /// Remembers one record-grid column's width for a project's table.
    pub fn set_grid_column_width(&mut self, project: &str, table: &str, column: &str, width: i32) {
        let entry = self
            .project_grid_columns
            .entry(project.to_owned())
            .or_default();
        let table = entry.entry(table.to_owned()).or_default();
        *table.entry(column.to_owned()).or_insert(width) = width;
    }

    /// Forgets one record-grid column's width so it autosizes again.
    pub fn remove_grid_column_width(&mut self, project: &str, table: &str, column: &str) {
        let Some(entry) = self.project_grid_columns.get_mut(project) else {
            return;
        };
        if let Some(columns) = entry.get_mut(table) {
            columns.remove(column);
            if columns.is_empty() {
                entry.remove(table);
            }
        }
        if entry.is_empty() {
            self.project_grid_columns.remove(project);
        }
    }
}

fn settings_path() -> Option<PathBuf> {
    config_dir().map(|dir| dir.join(SETTINGS_FILE))
}

/// Root folder for crash-recovery data, outside every project.
pub(crate) fn recovery_root() -> Option<PathBuf> {
    config_dir().map(|dir| dir.join("recovery"))
}

fn config_dir() -> Option<PathBuf> {
    #[cfg(test)]
    if let Some(dir) = test_config_dir() {
        return Some(dir);
    }
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("APPDATA")
            .filter(|value| !value.is_empty())
            .map(|base| PathBuf::from(base).join(APP_DIR))
    }
    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME")
            .filter(|value| !value.is_empty())
            .map(|home| {
                PathBuf::from(home)
                    .join("Library")
                    .join("Application Support")
                    .join(APP_DIR)
            })
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME").filter(|value| !value.is_empty()) {
            return Some(PathBuf::from(xdg).join(APP_DIR));
        }
        std::env::var_os("HOME")
            .filter(|value| !value.is_empty())
            .map(|home| PathBuf::from(home).join(".config").join(APP_DIR))
    }
}

/// The user's home folder, read from the same environment as [`config_dir`].
pub(crate) fn home_folder() -> Option<PathBuf> {
    #[cfg(test)]
    if let Some(home) = TEST_HOME_FOLDER.with(|home| home.borrow().clone()) {
        return Some(home);
    }
    #[cfg(windows)]
    let home = std::env::var_os("USERPROFILE")
        .filter(|value| !value.is_empty())
        .or_else(|| std::env::var_os("HOME").filter(|value| !value.is_empty()));
    #[cfg(not(windows))]
    let home = std::env::var_os("HOME").filter(|value| !value.is_empty());
    home.map(PathBuf::from)
}

/// The folder where a new or imported project starts when no default or open project
/// folder is available: the user's Documents folder if it exists, else the home folder.
pub(crate) fn default_project_parent() -> Option<PathBuf> {
    let home = home_folder()?;
    let documents = home.join("Documents");
    Some(if documents.is_dir() { documents } else { home })
}

#[cfg(test)]
thread_local! {
    /// Per-thread override so app tests in parallel isolate their settings files.
    static TEST_CONFIG_DIR: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
    /// Per-thread injected home folder for tests that open the New Project dialog.
    static TEST_HOME_FOLDER: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

#[cfg(test)]
fn test_config_dir() -> Option<PathBuf> {
    TEST_CONFIG_DIR.with(|dir| dir.borrow().clone())
}

/// Redirects [`Settings::load`]/[`Settings::save`] to a temporary directory in tests.
#[cfg(test)]
pub(crate) fn set_config_dir_for_test(dir: Option<PathBuf>) {
    TEST_CONFIG_DIR.with(|slot| *slot.borrow_mut() = dir);
}

/// Replaces the home folder used by [`default_project_parent`] in tests.
#[cfg(test)]
pub(crate) fn set_home_folder_for_test(home: Option<PathBuf>) {
    TEST_HOME_FOLDER.with(|slot| *slot.borrow_mut() = home);
}
