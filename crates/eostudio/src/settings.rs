//! Per-user settings (recent projects and the saved dock layout), stored in the OS config
//! directory and never inside a project (DESIGN.md §6.1, M3 A1).

#[cfg(test)]
use std::cell::RefCell;
use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::map_doc::MapViewState;

/// Maximum number of recent projects remembered.
pub const RECENT_LIMIT: usize = 10;

/// Default height of the Problems dock in logical pixels: title bar, filter row, three
/// report rows and bevel's bottom tab strip.
pub const PROBLEMS_DOCK_DEFAULT_HEIGHT: i32 = 140;

const SETTINGS_FILE: &str = "settings.toml";
const APP_DIR: &str = "eostudio";

/// The user's settings file contents.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    /// Project directory paths, most recent first.
    #[serde(default)]
    pub recent_projects: Vec<String>,
    /// The dock host's saved layout as RON text (`DockLayout::save`).
    #[serde(default)]
    pub dock_layout: Option<String>,
    /// Remembered Problems dock height in logical pixels (`None` uses the 120 px default).
    #[serde(default)]
    pub problems_dock_height: Option<i32>,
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
        toml::from_str(&text).unwrap_or_default()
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

    /// Records `path` as the most recent project, deduplicated and capped at 10 entries.
    pub fn add_recent(&mut self, path: &str) {
        if path.is_empty() {
            return;
        }
        self.recent_projects.retain(|entry| entry != path);
        self.recent_projects.insert(0, path.to_owned());
        self.recent_projects.truncate(RECENT_LIMIT);
    }
}

fn settings_path() -> Option<PathBuf> {
    config_dir().map(|dir| dir.join(SETTINGS_FILE))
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

#[cfg(test)]
thread_local! {
    /// Per-thread override so app tests in parallel isolate their settings files.
    static TEST_CONFIG_DIR: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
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
