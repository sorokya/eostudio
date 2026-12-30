//! Project overlay files under `gui/`: a file present replaces the built-in
//! one and new screen files add screens.

use std::collections::BTreeMap;

use super::builtin::{builtin, builtin_for_preset};
use super::model::*;
use super::parse::*;
use super::write::*;
use crate::project::{DirEntry, Fs, FsError, OUTSIDE_LINK_MESSAGE, link_is_outside};

/// Project folder holding the GUI overlay files.
pub const GUI_DIR: &str = "gui";

/// Top-level GUI files in canonical order.
pub const TOP_FILES: [&str; 8] = [
    "theme.toml",
    "sprites.toml",
    "values.toml",
    "actions.toml",
    "messages.toml",
    "texts.toml",
    "sounds.toml",
    "parts.toml",
];

/// Parsed project overlay; `None` means the built-in file is used.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GuiProject {
    pub theme: Option<GuiTheme>,
    pub sprites: Option<BTreeMap<String, SpriteDef>>,
    pub values: Option<BTreeMap<String, ValueDef>>,
    pub actions: Option<BTreeMap<String, ActionDef>>,
    pub messages: Option<MessagesFile>,
    pub texts: Option<BTreeMap<String, TextDef>>,
    pub sounds: Option<BTreeMap<String, SoundDef>>,
    pub parts: Option<BTreeMap<String, SavedPart>>,
    pub screens: BTreeMap<String, Screen>,
}

/// Result of loading the project overlay through [`Fs`].
#[derive(Debug, Clone, Default)]
pub struct GuiProjectLoad {
    pub project: GuiProject,
    /// `(gui-relative path, raw bytes)` for every file found on disk.
    pub disk_files: Vec<(String, Vec<u8>)>,
    /// `(project-relative path, file text, parse message)`.
    pub broken: Vec<(String, String, String)>,
}

/// One parsed project file.
#[allow(clippy::large_enum_variant)]
enum Fragment {
    Theme(GuiTheme),
    Sprites(Vec<SpriteDef>),
    Values(Vec<ValueDef>),
    Actions(Vec<ActionDef>),
    Messages(MessagesFile),
    Texts(Vec<TextDef>),
    Sounds(Vec<SoundDef>),
    Parts(Vec<SavedPart>),
    Screen(Screen),
}

fn parse_fragment(relative: &str, text: &str) -> Result<Fragment, GuiError> {
    let file = format!("{GUI_DIR}/{relative}");
    if relative == "theme.toml" {
        Ok(Fragment::Theme(parse_theme(&file, text)?))
    } else if relative == "sprites.toml" {
        Ok(Fragment::Sprites(parse_sprites(&file, text)?))
    } else if relative == "values.toml" {
        Ok(Fragment::Values(parse_values(&file, text)?))
    } else if relative == "actions.toml" {
        Ok(Fragment::Actions(parse_actions(&file, text)?))
    } else if relative == "messages.toml" {
        Ok(Fragment::Messages(parse_messages(&file, text)?))
    } else if relative == "texts.toml" {
        Ok(Fragment::Texts(parse_texts(&file, text)?))
    } else if relative == "sounds.toml" {
        Ok(Fragment::Sounds(parse_sounds(&file, text)?))
    } else if relative == "parts.toml" {
        Ok(Fragment::Parts(parse_parts(&file, text)?))
    } else if let Some(stem) = relative
        .strip_prefix("screens/")
        .and_then(|rest| rest.strip_suffix(".toml"))
    {
        if stem.contains('/') || stem.is_empty() {
            return Err(GuiError::new(
                &file,
                "file",
                "screen file name is not valid",
            ));
        }
        let screen = parse_screen(&file, text)?;
        if screen.key != stem {
            return Err(GuiError::new(
                &file,
                "screen",
                format!(
                    "`key` is `{}` but the file name is `{stem}.toml`",
                    screen.key
                ),
            ));
        }
        Ok(Fragment::Screen(screen))
    } else {
        Err(GuiError::new(&file, "file", "unknown GUI file name"))
    }
}

fn elements_to_map<T>(
    items: Vec<T>,
    key: impl Fn(&T) -> &str,
    file: &str,
    kind: &str,
) -> Result<BTreeMap<String, T>, GuiError> {
    let mut map = BTreeMap::new();
    for item in items {
        let key_value = key(&item).to_owned();
        if map.insert(key_value.clone(), item).is_some() {
            return Err(GuiError::new(
                file,
                format!("{kind} `{key_value}`"),
                format!("duplicate {kind} key"),
            ));
        }
    }
    Ok(map)
}

impl GuiProject {
    /// Applies one relative file (`theme.toml`, `sprites.toml` or `screens/<key>.toml`).
    pub fn set_file_text(&mut self, relative: &str, text: &str) -> Result<(), GuiError> {
        let fragment = parse_fragment(relative, text)?;
        let file = format!("{GUI_DIR}/{relative}");
        match fragment {
            Fragment::Theme(theme) => self.theme = Some(theme),
            Fragment::Sprites(items) => {
                self.sprites = Some(elements_to_map(items, |item| &item.key, &file, "sprite")?);
            }
            Fragment::Values(items) => {
                self.values = Some(elements_to_map(items, |item| &item.key, &file, "value")?);
            }
            Fragment::Actions(items) => {
                self.actions = Some(elements_to_map(items, |item| &item.key, &file, "action")?);
            }
            Fragment::Messages(messages) => self.messages = Some(messages),
            Fragment::Texts(items) => {
                self.texts = Some(elements_to_map(items, |item| &item.key, &file, "text")?);
            }
            Fragment::Sounds(items) => {
                self.sounds = Some(elements_to_map(items, |item| &item.key, &file, "sound")?);
            }
            Fragment::Parts(items) => {
                self.parts = Some(elements_to_map(items, |item| &item.key, &file, "part")?);
            }
            Fragment::Screen(screen) => {
                self.screens.insert(screen.key.clone(), screen);
            }
        }
        Ok(())
    }

    /// Removes an overlay file, falling back to the built-in file.
    pub fn clear_file(&mut self, relative: &str) -> bool {
        if relative == "theme.toml" {
            self.theme.take().is_some()
        } else if relative == "sprites.toml" {
            self.sprites.take().is_some()
        } else if relative == "values.toml" {
            self.values.take().is_some()
        } else if relative == "actions.toml" {
            self.actions.take().is_some()
        } else if relative == "messages.toml" {
            self.messages.take().is_some()
        } else if relative == "texts.toml" {
            self.texts.take().is_some()
        } else if relative == "sounds.toml" {
            self.sounds.take().is_some()
        } else if relative == "parts.toml" {
            self.parts.take().is_some()
        } else if let Some(stem) = relative
            .strip_prefix("screens/")
            .and_then(|rest| rest.strip_suffix(".toml"))
        {
            self.screens.remove(stem).is_some()
        } else {
            false
        }
    }

    /// Whether the overlay contains a project file at `relative` under `gui/`.
    pub fn contains_file(&self, relative: &str) -> bool {
        if relative == "theme.toml" {
            self.theme.is_some()
        } else if relative == "sprites.toml" {
            self.sprites.is_some()
        } else if relative == "values.toml" {
            self.values.is_some()
        } else if relative == "actions.toml" {
            self.actions.is_some()
        } else if relative == "messages.toml" {
            self.messages.is_some()
        } else if relative == "texts.toml" {
            self.texts.is_some()
        } else if relative == "sounds.toml" {
            self.sounds.is_some()
        } else if relative == "parts.toml" {
            self.parts.is_some()
        } else if let Some(stem) = relative
            .strip_prefix("screens/")
            .and_then(|rest| rest.strip_suffix(".toml"))
        {
            self.screens.contains_key(stem)
        } else {
            false
        }
    }

    /// Relative paths under `gui/` of every file the overlay currently holds.
    pub fn file_paths(&self) -> Vec<String> {
        let mut paths = Vec::new();
        if self.theme.is_some() {
            paths.push("theme.toml".to_owned());
        }
        if self.sprites.is_some() {
            paths.push("sprites.toml".to_owned());
        }
        if self.values.is_some() {
            paths.push("values.toml".to_owned());
        }
        if self.actions.is_some() {
            paths.push("actions.toml".to_owned());
        }
        if self.messages.is_some() {
            paths.push("messages.toml".to_owned());
        }
        if self.texts.is_some() {
            paths.push("texts.toml".to_owned());
        }
        if self.sounds.is_some() {
            paths.push("sounds.toml".to_owned());
        }
        if self.parts.is_some() {
            paths.push("parts.toml".to_owned());
        }
        for key in self.screens.keys() {
            paths.push(format!("screens/{key}.toml"));
        }
        paths
    }

    /// Canonical TOML of one overlay file, or `None` when not present.
    pub fn file_toml(&self, relative: &str) -> Option<String> {
        if relative == "theme.toml" {
            self.theme.as_ref().map(write_theme)
        } else if relative == "sprites.toml" {
            self.sprites
                .as_ref()
                .map(|map| write_sprites(&map.values().cloned().collect::<Vec<_>>()))
        } else if relative == "values.toml" {
            self.values
                .as_ref()
                .map(|map| write_values(&map.values().cloned().collect::<Vec<_>>()))
        } else if relative == "actions.toml" {
            self.actions
                .as_ref()
                .map(|map| write_actions(&map.values().cloned().collect::<Vec<_>>()))
        } else if relative == "messages.toml" {
            self.messages.as_ref().map(write_messages)
        } else if relative == "texts.toml" {
            self.texts
                .as_ref()
                .map(|map| write_texts(&map.values().cloned().collect::<Vec<_>>()))
        } else if relative == "sounds.toml" {
            self.sounds
                .as_ref()
                .map(|map| write_sounds(&map.values().cloned().collect::<Vec<_>>()))
        } else if relative == "parts.toml" {
            self.parts
                .as_ref()
                .map(|map| write_parts(&map.values().cloned().collect::<Vec<_>>()))
        } else if let Some(stem) = relative
            .strip_prefix("screens/")
            .and_then(|rest| rest.strip_suffix(".toml"))
        {
            self.screens.get(stem).map(write_screen)
        } else {
            None
        }
    }

    /// Merges the overlay over the built-in GUI data.
    pub fn merged(&self, builtin_data: &GuiData) -> GuiData {
        let mut data = builtin_data.clone();
        if let Some(theme) = &self.theme {
            data.theme = theme.clone();
        }
        if let Some(sprites) = &self.sprites {
            data.sprites = sprites.clone();
        }
        if let Some(values) = &self.values {
            data.values = values.clone();
        }
        if let Some(actions) = &self.actions {
            data.actions = actions.clone();
        }
        if let Some(messages) = &self.messages {
            data.messages = messages.clone();
        }
        if let Some(texts) = &self.texts {
            data.texts = texts.clone();
        }
        if let Some(sounds) = &self.sounds {
            data.sounds = sounds.clone();
        }
        if let Some(parts) = &self.parts {
            data.parts = parts.clone();
        }
        for (key, screen) in &self.screens {
            data.screens.insert(key.clone(), screen.clone());
        }
        data
    }

    /// Reads the project's `gui/` overlay through `fs`.
    pub fn load(fs: &dyn Fs, root: &str) -> GuiProjectLoad {
        let mut result = GuiProjectLoad::default();
        let gui_root = if root.is_empty() {
            GUI_DIR.to_owned()
        } else {
            format!("{root}/{GUI_DIR}")
        };
        if link_is_outside(fs, root, &gui_root) {
            result.broken.push((
                GUI_DIR.to_owned(),
                String::new(),
                OUTSIDE_LINK_MESSAGE.to_owned(),
            ));
            return result;
        }
        // Top-level files.
        for relative in TOP_FILES {
            let path = format!("{gui_root}/{relative}");
            if link_is_outside(fs, root, &path) {
                result.broken.push((
                    format!("{GUI_DIR}/{relative}"),
                    String::new(),
                    OUTSIDE_LINK_MESSAGE.to_owned(),
                ));
                continue;
            }
            match fs.read(&path) {
                Ok(bytes) => {
                    result.disk_files.push((relative.to_owned(), bytes.clone()));
                    let text = String::from_utf8_lossy(&bytes).into_owned();
                    match std::str::from_utf8(&bytes) {
                        Ok(text) => match result.project.set_file_text(relative, text) {
                            Ok(()) => {}
                            Err(error) => result.broken.push((
                                format!("{GUI_DIR}/{relative}"),
                                text.to_owned(),
                                error.to_string(),
                            )),
                        },
                        Err(error) => result.broken.push((
                            format!("{GUI_DIR}/{relative}"),
                            text,
                            format!("file is not UTF-8: {error}"),
                        )),
                    }
                }
                Err(FsError::NotFound { .. }) => {}
                Err(error) => result.broken.push((
                    format!("{GUI_DIR}/{relative}"),
                    String::new(),
                    error.to_string(),
                )),
            }
        }
        // Screen files under gui/screens/.
        let screens_dir = format!("{gui_root}/screens");
        if link_is_outside(fs, root, &screens_dir) {
            result.broken.push((
                format!("{GUI_DIR}/screens"),
                String::new(),
                OUTSIDE_LINK_MESSAGE.to_owned(),
            ));
            return result;
        }
        let entries: Vec<DirEntry> = match fs.list_dir(&screens_dir) {
            Ok(entries) => entries,
            Err(FsError::NotFound { .. }) => Vec::new(),
            Err(error) => {
                result.broken.push((
                    format!("{GUI_DIR}/screens"),
                    String::new(),
                    error.to_string(),
                ));
                Vec::new()
            }
        };
        let mut entries = entries;
        entries.sort_by(|left, right| left.name.cmp(&right.name));
        for entry in entries {
            let relative = format!("screens/{}", entry.name);
            let path = format!("{screens_dir}/{}", entry.name);
            if entry.is_link && link_is_outside(fs, root, &path) {
                result.broken.push((
                    format!("{GUI_DIR}/{relative}"),
                    String::new(),
                    OUTSIDE_LINK_MESSAGE.to_owned(),
                ));
                continue;
            }
            if entry.is_dir || crate::project::is_temp_file_name(&entry.name) {
                continue;
            }
            if !entry.name.ends_with(".toml") {
                continue;
            }
            match fs.read(&path) {
                Ok(bytes) => {
                    result.disk_files.push((relative.clone(), bytes.clone()));
                    let text = String::from_utf8_lossy(&bytes).into_owned();
                    match std::str::from_utf8(&bytes) {
                        Ok(text) => match result.project.set_file_text(&relative, text) {
                            Ok(()) => {}
                            Err(error) => result.broken.push((
                                format!("{GUI_DIR}/{relative}"),
                                text.to_owned(),
                                error.to_string(),
                            )),
                        },
                        Err(error) => result.broken.push((
                            format!("{GUI_DIR}/{relative}"),
                            text,
                            format!("file is not UTF-8: {error}"),
                        )),
                    }
                }
                Err(error) => result.broken.push((
                    format!("{GUI_DIR}/{relative}"),
                    String::new(),
                    error.to_string(),
                )),
            }
        }
        result
    }

    /// The merged data of the built-in files plus this overlay.
    pub fn data(&self) -> GuiData {
        self.merged(builtin())
    }

    /// Merges the overlay over the built-in GUI data of a preset.
    pub fn data_for_preset(&self, preset: &str) -> GuiData {
        self.merged(builtin_for_preset(preset))
    }
}

/// Parses one project GUI file text for reload.
pub fn parse_gui_file(relative: &str, text: &str) -> Result<(), GuiError> {
    parse_fragment(relative, text).map(|_| ())
}
