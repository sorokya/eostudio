//! The built-in 0.3.29K client GUI data embedded from `presets/gui/`.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use toml::Value;

use super::model::*;
use super::parse::*;

struct BuiltinFile {
    path: &'static str,
    text: &'static str,
}

include!(concat!(env!("OUT_DIR"), "/gui_overlays.rs"));

/// Every embedded built-in source file (path relative to `gui/`, text).
pub fn builtin_sources() -> impl Iterator<Item = (&'static str, &'static str)> {
    FILES.iter().map(|file| (file.path, file.text))
}

static FILES: &[BuiltinFile] = &[
    BuiltinFile {
        path: "actions.menu.toml",
        text: include_str!("../../presets/gui/actions.menu.toml"),
    },
    BuiltinFile {
        path: "actions.panels.toml",
        text: include_str!("../../presets/gui/actions.panels.toml"),
    },
    BuiltinFile {
        path: "actions.windows-a.toml",
        text: include_str!("../../presets/gui/actions.windows-a.toml"),
    },
    BuiltinFile {
        path: "actions.windows-b.toml",
        text: include_str!("../../presets/gui/actions.windows-b.toml"),
    },
    BuiltinFile {
        path: "messages.toml",
        text: include_str!("../../presets/gui/messages.toml"),
    },
    BuiltinFile {
        path: "screens/account-name-grid.toml",
        text: include_str!("../../presets/gui/screens/account-name-grid.toml"),
    },
    BuiltinFile {
        path: "screens/actor-overlays.toml",
        text: include_str!("../../presets/gui/screens/actor-overlays.toml"),
    },
    BuiltinFile {
        path: "screens/amount-box.toml",
        text: include_str!("../../presets/gui/screens/amount-box.toml"),
    },
    BuiltinFile {
        path: "screens/bank.toml",
        text: include_str!("../../presets/gui/screens/bank.toml"),
    },
    BuiltinFile {
        path: "screens/barber.toml",
        text: include_str!("../../presets/gui/screens/barber.toml"),
    },
    BuiltinFile {
        path: "screens/book.toml",
        text: include_str!("../../presets/gui/screens/book.toml"),
    },
    BuiltinFile {
        path: "screens/boss-bars.toml",
        text: include_str!("../../presets/gui/screens/boss-bars.toml"),
    },
    BuiltinFile {
        path: "screens/bottom-hud.toml",
        text: include_str!("../../presets/gui/screens/bottom-hud.toml"),
    },
    BuiltinFile {
        path: "screens/captcha.toml",
        text: include_str!("../../presets/gui/screens/captcha.toml"),
    },
    BuiltinFile {
        path: "screens/change-password.toml",
        text: include_str!("../../presets/gui/screens/change-password.toml"),
    },
    BuiltinFile {
        path: "screens/character-select.toml",
        text: include_str!("../../presets/gui/screens/character-select.toml"),
    },
    BuiltinFile {
        path: "screens/chest.toml",
        text: include_str!("../../presets/gui/screens/chest.toml"),
    },
    BuiltinFile {
        path: "screens/crafter.toml",
        text: include_str!("../../presets/gui/screens/crafter.toml"),
    },
    BuiltinFile {
        path: "screens/create-account.toml",
        text: include_str!("../../presets/gui/screens/create-account.toml"),
    },
    BuiltinFile {
        path: "screens/create-character.toml",
        text: include_str!("../../presets/gui/screens/create-character.toml"),
    },
    BuiltinFile {
        path: "screens/credits.toml",
        text: include_str!("../../presets/gui/screens/credits.toml"),
    },
    BuiltinFile {
        path: "screens/dialog.toml",
        text: include_str!("../../presets/gui/screens/dialog.toml"),
    },
    BuiltinFile {
        path: "screens/drag.toml",
        text: include_str!("../../presets/gui/screens/drag.toml"),
    },
    BuiltinFile {
        path: "screens/fps.toml",
        text: include_str!("../../presets/gui/screens/fps.toml"),
    },
    BuiltinFile {
        path: "screens/guild.toml",
        text: include_str!("../../presets/gui/screens/guild.toml"),
    },
    BuiltinFile {
        path: "screens/hotkeys.toml",
        text: include_str!("../../presets/gui/screens/hotkeys.toml"),
    },
    BuiltinFile {
        path: "screens/hud.toml",
        text: include_str!("../../presets/gui/screens/hud.toml"),
    },
    BuiltinFile {
        path: "screens/inn.toml",
        text: include_str!("../../presets/gui/screens/inn.toml"),
    },
    BuiltinFile {
        path: "screens/input-box.toml",
        text: include_str!("../../presets/gui/screens/input-box.toml"),
    },
    BuiltinFile {
        path: "screens/input-form.toml",
        text: include_str!("../../presets/gui/screens/input-form.toml"),
    },
    BuiltinFile {
        path: "screens/intro.toml",
        text: include_str!("../../presets/gui/screens/intro.toml"),
    },
    BuiltinFile {
        path: "screens/inventory-tooltip.toml",
        text: include_str!("../../presets/gui/screens/inventory-tooltip.toml"),
    },
    BuiltinFile {
        path: "screens/jukebox.toml",
        text: include_str!("../../presets/gui/screens/jukebox.toml"),
    },
    BuiltinFile {
        path: "screens/large-message-box.toml",
        text: include_str!("../../presets/gui/screens/large-message-box.toml"),
    },
    BuiltinFile {
        path: "screens/law.toml",
        text: include_str!("../../presets/gui/screens/law.toml"),
    },
    BuiltinFile {
        path: "screens/learn.toml",
        text: include_str!("../../presets/gui/screens/learn.toml"),
    },
    BuiltinFile {
        path: "screens/locker.toml",
        text: include_str!("../../presets/gui/screens/locker.toml"),
    },
    BuiltinFile {
        path: "screens/login.toml",
        text: include_str!("../../presets/gui/screens/login.toml"),
    },
    BuiltinFile {
        path: "screens/main-menu.toml",
        text: include_str!("../../presets/gui/screens/main-menu.toml"),
    },
    BuiltinFile {
        path: "screens/main.toml",
        text: include_str!("../../presets/gui/screens/main.toml"),
    },
    BuiltinFile {
        path: "screens/memo.toml",
        text: include_str!("../../presets/gui/screens/memo.toml"),
    },
    BuiltinFile {
        path: "screens/menu-loading.toml",
        text: include_str!("../../presets/gui/screens/menu-loading.toml"),
    },
    BuiltinFile {
        path: "screens/menu-message-box.toml",
        text: include_str!("../../presets/gui/screens/menu-message-box.toml"),
    },
    BuiltinFile {
        path: "screens/menu-text-window.toml",
        text: include_str!("../../presets/gui/screens/menu-text-window.toml"),
    },
    BuiltinFile {
        path: "screens/message-board.toml",
        text: include_str!("../../presets/gui/screens/message-board.toml"),
    },
    BuiltinFile {
        path: "screens/message-box.toml",
        text: include_str!("../../presets/gui/screens/message-box.toml"),
    },
    BuiltinFile {
        path: "screens/minimap.toml",
        text: include_str!("../../presets/gui/screens/minimap.toml"),
    },
    BuiltinFile {
        path: "screens/musician.toml",
        text: include_str!("../../presets/gui/screens/musician.toml"),
    },
    BuiltinFile {
        path: "screens/notification.toml",
        text: include_str!("../../presets/gui/screens/notification.toml"),
    },
    BuiltinFile {
        path: "screens/panel-chat.toml",
        text: include_str!("../../presets/gui/screens/panel-chat.toml"),
    },
    BuiltinFile {
        path: "screens/panel-group.toml",
        text: include_str!("../../presets/gui/screens/panel-group.toml"),
    },
    BuiltinFile {
        path: "screens/panel-help.toml",
        text: include_str!("../../presets/gui/screens/panel-help.toml"),
    },
    BuiltinFile {
        path: "screens/panel-inventory.toml",
        text: include_str!("../../presets/gui/screens/panel-inventory.toml"),
    },
    BuiltinFile {
        path: "screens/panel-news.toml",
        text: include_str!("../../presets/gui/screens/panel-news.toml"),
    },
    BuiltinFile {
        path: "screens/panel-playerlist.toml",
        text: include_str!("../../presets/gui/screens/panel-playerlist.toml"),
    },
    BuiltinFile {
        path: "screens/panel-settings.toml",
        text: include_str!("../../presets/gui/screens/panel-settings.toml"),
    },
    BuiltinFile {
        path: "screens/panel-skills.toml",
        text: include_str!("../../presets/gui/screens/panel-skills.toml"),
    },
    BuiltinFile {
        path: "screens/panel-spells.toml",
        text: include_str!("../../presets/gui/screens/panel-spells.toml"),
    },
    BuiltinFile {
        path: "screens/panel-status.toml",
        text: include_str!("../../presets/gui/screens/panel-status.toml"),
    },
    BuiltinFile {
        path: "screens/paperdoll.toml",
        text: include_str!("../../presets/gui/screens/paperdoll.toml"),
    },
    BuiltinFile {
        path: "screens/password-grid.toml",
        text: include_str!("../../presets/gui/screens/password-grid.toml"),
    },
    BuiltinFile {
        path: "screens/password-reset.toml",
        text: include_str!("../../presets/gui/screens/password-reset.toml"),
    },
    BuiltinFile {
        path: "screens/player-menu.toml",
        text: include_str!("../../presets/gui/screens/player-menu.toml"),
    },
    BuiltinFile {
        path: "screens/quest.toml",
        text: include_str!("../../presets/gui/screens/quest.toml"),
    },
    BuiltinFile {
        path: "screens/report.toml",
        text: include_str!("../../presets/gui/screens/report.toml"),
    },
    BuiltinFile {
        path: "screens/shop.toml",
        text: include_str!("../../presets/gui/screens/shop.toml"),
    },
    BuiltinFile {
        path: "screens/signup-code.toml",
        text: include_str!("../../presets/gui/screens/signup-code.toml"),
    },
    BuiltinFile {
        path: "screens/social.toml",
        text: include_str!("../../presets/gui/screens/social.toml"),
    },
    BuiltinFile {
        path: "screens/spell-tooltip.toml",
        text: include_str!("../../presets/gui/screens/spell-tooltip.toml"),
    },
    BuiltinFile {
        path: "screens/stat.toml",
        text: include_str!("../../presets/gui/screens/stat.toml"),
    },
    BuiltinFile {
        path: "screens/status-icons.toml",
        text: include_str!("../../presets/gui/screens/status-icons.toml"),
    },
    BuiltinFile {
        path: "screens/trade.toml",
        text: include_str!("../../presets/gui/screens/trade.toml"),
    },
    BuiltinFile {
        path: "screens/visual-doc.toml",
        text: include_str!("../../presets/gui/screens/visual-doc.toml"),
    },
    BuiltinFile {
        path: "screens/weakness-popup.toml",
        text: include_str!("../../presets/gui/screens/weakness-popup.toml"),
    },
    BuiltinFile {
        path: "sounds.toml",
        text: include_str!("../../presets/gui/sounds.toml"),
    },
    BuiltinFile {
        path: "sprites.common.toml",
        text: include_str!("../../presets/gui/sprites.common.toml"),
    },
    BuiltinFile {
        path: "sprites.menu.toml",
        text: include_str!("../../presets/gui/sprites.menu.toml"),
    },
    BuiltinFile {
        path: "sprites.panels.toml",
        text: include_str!("../../presets/gui/sprites.panels.toml"),
    },
    BuiltinFile {
        path: "sprites.windows-a.toml",
        text: include_str!("../../presets/gui/sprites.windows-a.toml"),
    },
    BuiltinFile {
        path: "sprites.windows-b.toml",
        text: include_str!("../../presets/gui/sprites.windows-b.toml"),
    },
    BuiltinFile {
        path: "texts.toml",
        text: include_str!("../../presets/gui/texts.toml"),
    },
    BuiltinFile {
        path: "theme.menu.toml",
        text: include_str!("../../presets/gui/theme.menu.toml"),
    },
    BuiltinFile {
        path: "theme.panels.toml",
        text: include_str!("../../presets/gui/theme.panels.toml"),
    },
    BuiltinFile {
        path: "theme.toml",
        text: include_str!("../../presets/gui/theme.toml"),
    },
    BuiltinFile {
        path: "theme.windows-a.toml",
        text: include_str!("../../presets/gui/theme.windows-a.toml"),
    },
    BuiltinFile {
        path: "theme.windows-b.toml",
        text: include_str!("../../presets/gui/theme.windows-b.toml"),
    },
    BuiltinFile {
        path: "values.menu.toml",
        text: include_str!("../../presets/gui/values.menu.toml"),
    },
    BuiltinFile {
        path: "values.messages.toml",
        text: include_str!("../../presets/gui/values.messages.toml"),
    },
    BuiltinFile {
        path: "values.panels.toml",
        text: include_str!("../../presets/gui/values.panels.toml"),
    },
    BuiltinFile {
        path: "values.windows-a.toml",
        text: include_str!("../../presets/gui/values.windows-a.toml"),
    },
    BuiltinFile {
        path: "values.windows-b.toml",
        text: include_str!("../../presets/gui/values.windows-b.toml"),
    },
];

static BUILTIN: OnceLock<Result<GuiData, GuiError>> = OnceLock::new();
static BUILTIN_0028: OnceLock<Result<GuiData, GuiError>> = OnceLock::new();

fn parse_files(files: &[(&'static str, &'static str)]) -> Result<GuiData, GuiError> {
    let mut data = GuiData::default();
    let mut themes = Vec::new();
    let mut sprites = Vec::new();
    let mut values = Vec::new();
    let mut actions = Vec::new();
    let mut texts = Vec::new();
    let mut sounds = Vec::new();
    for (path, text) in files {
        let file_name = format!("gui/{path}");
        if path.starts_with("screens/") {
            let screen = parse_screen(&file_name, text)?;
            let stem = path
                .trim_start_matches("screens/")
                .trim_end_matches(".toml");
            if screen.key != stem {
                return Err(GuiError::new(
                    &file_name,
                    "screen",
                    format!(
                        "`key` is `{}` but the file name is `{stem}.toml`",
                        screen.key
                    ),
                ));
            }
            if data.screens.insert(screen.key.clone(), screen).is_some() {
                return Err(GuiError::new(&file_name, "screen", "duplicate screen key"));
            }
        } else if path.starts_with("theme") && path.ends_with(".toml") {
            themes.push(parse_theme(&file_name, text)?);
        } else if path.starts_with("sprites") && path.ends_with(".toml") {
            sprites.extend(parse_sprites(&file_name, text)?);
        } else if path.starts_with("values") && path.ends_with(".toml") {
            values.extend(parse_values(&file_name, text)?);
        } else if path.starts_with("actions") && path.ends_with(".toml") {
            actions.extend(parse_actions(&file_name, text)?);
        } else if *path == "messages.toml" {
            let parsed = parse_messages(&file_name, text)?;
            data.messages.categories.extend(parsed.categories);
            data.messages.messages.extend(parsed.messages);
        } else if *path == "texts.toml" {
            texts.extend(parse_texts(&file_name, text)?);
        } else if *path == "sounds.toml" {
            sounds.extend(parse_sounds(&file_name, text)?);
        }
    }
    for theme in themes {
        merge_theme(&mut data.theme, theme);
    }
    for sprite in sprites {
        if data
            .sprites
            .insert(sprite.key.clone(), sprite.clone())
            .is_some()
        {
            return Err(GuiError::new(
                "gui/sprites.toml",
                format!("sprite `{}`", sprite.key),
                "duplicate sprite key",
            ));
        }
    }
    for value in values {
        if data
            .values
            .insert(value.key.clone(), value.clone())
            .is_some()
        {
            return Err(GuiError::new(
                "gui/values.toml",
                format!("value `{}`", value.key),
                "duplicate value key",
            ));
        }
    }
    for action in actions {
        if data
            .actions
            .insert(action.key.clone(), action.clone())
            .is_some()
        {
            return Err(GuiError::new(
                "gui/actions.toml",
                format!("action `{}`", action.key),
                "duplicate action key",
            ));
        }
    }
    for text in texts {
        if data.texts.insert(text.key.clone(), text.clone()).is_some() {
            return Err(GuiError::new(
                "gui/texts.toml",
                format!("text `{}`", text.key),
                "duplicate text key",
            ));
        }
    }
    for sound in sounds {
        if data
            .sounds
            .insert(sound.key.clone(), sound.clone())
            .is_some()
        {
            return Err(GuiError::new(
                "gui/sounds.toml",
                format!("sound `{}`", sound.key),
                "duplicate sound key",
            ));
        }
    }
    Ok(data)
}

fn parse_builtin() -> Result<GuiData, GuiError> {
    let files: Vec<(&'static str, &'static str)> =
        FILES.iter().map(|file| (file.path, file.text)).collect();
    parse_files(&files)
}

#[derive(Default)]
struct RemovedKeys {
    screens: Vec<String>,
    sprites: Vec<String>,
    values: Vec<String>,
    actions: Vec<String>,
    messages: Vec<String>,
}

/// `removed.toml` names what the 0.0.28 client lacks: either the old flat
/// `removed = ["path", ..]` list or the grouped screen/sprite/value/action/
/// message lists.
fn parse_removed_keys(file: &str, text: &str) -> Result<RemovedKeys, GuiError> {
    let document = parse_table(file, text)?;
    if document.contains_key("removed") || document.contains_key("files") {
        let mut keys = RemovedKeys::default();
        for path in parse_removed(file, text)? {
            if let Some(screen) = path
                .strip_prefix("gui/screens/")
                .and_then(|rest| rest.strip_suffix(".toml"))
            {
                keys.screens.push(screen.to_owned());
            }
        }
        return Ok(keys);
    }
    let list = |section: &str| -> Result<Vec<String>, GuiError> {
        let Some(value) = document.get(section) else {
            return Ok(Vec::new());
        };
        let array = value.as_array().ok_or_else(|| {
            GuiError::new(
                file,
                "removed",
                format!("`{section}` must be a list of keys"),
            )
        })?;
        let mut out = Vec::with_capacity(array.len());
        for item in array {
            match item {
                Value::String(key) => out.push(key.clone()),
                _ => {
                    return Err(GuiError::new(
                        file,
                        "removed",
                        format!("`{section}` entries must be strings"),
                    ));
                }
            }
        }
        Ok(out)
    };
    Ok(RemovedKeys {
        screens: list("screens")?,
        sprites: list("sprites")?,
        values: list("values")?,
        actions: list("actions")?,
        messages: list("messages")?,
    })
}

fn apply_removed_keys(mut data: GuiData, keys: &RemovedKeys) -> GuiData {
    for key in &keys.screens {
        data.screens.remove(key);
    }
    for key in &keys.sprites {
        data.sprites.remove(key);
    }
    for key in &keys.values {
        data.values.remove(key);
    }
    for key in &keys.actions {
        data.actions.remove(key);
    }
    for key in &keys.messages {
        data.messages.messages.remove(key);
    }
    data
}

fn parse_builtin_0028() -> Result<GuiData, GuiError> {
    if OVERLAY_FILES.is_empty() && REMOVED_TEXT.is_none() {
        return parse_builtin();
    }
    let mut files: BTreeMap<&'static str, &'static str> =
        FILES.iter().map(|file| (file.path, file.text)).collect();
    for file in OVERLAY_FILES {
        files.insert(file.path, file.text);
    }
    let removed = match REMOVED_TEXT {
        Some(text) => parse_removed_keys("gui-0.0.28/removed.toml", text)?,
        None => RemovedKeys::default(),
    };
    for key in &removed.screens {
        let path = format!("screens/{key}.toml");
        if let Some(found) = files.keys().copied().find(|candidate| *candidate == path) {
            files.remove(found);
        }
    }
    let list: Vec<(&'static str, &'static str)> = files.into_iter().collect();
    let data = parse_files(&list)?;
    Ok(apply_removed_keys(data, &removed))
}

/// Every embedded built-in source file of a preset (path relative to `gui/`, text).
pub fn builtin_sources_for_preset(preset: &str) -> Vec<(&'static str, &'static str)> {
    if preset == "0.0.28" && !(OVERLAY_FILES.is_empty() && REMOVED_TEXT.is_none()) {
        let mut files: BTreeMap<&'static str, &'static str> =
            FILES.iter().map(|file| (file.path, file.text)).collect();
        for file in OVERLAY_FILES {
            files.insert(file.path, file.text);
        }
        if let Some(text) = REMOVED_TEXT
            && let Ok(removed) = parse_removed_keys("gui-0.0.28/removed.toml", text)
        {
            for screen in removed.screens {
                let path = format!("screens/{screen}.toml");
                if let Some(key) = files.keys().copied().find(|key| *key == path) {
                    files.remove(key);
                }
            }
        }
        files.into_iter().collect()
    } else {
        FILES.iter().map(|file| (file.path, file.text)).collect()
    }
}

/// The built-in client GUI data for a preset, parsed once and shared.
pub fn builtin_result_for(preset: &str) -> Result<&'static GuiData, GuiError> {
    if preset == "0.0.28" {
        match BUILTIN_0028.get_or_init(parse_builtin_0028) {
            Ok(data) => Ok(data),
            Err(error) => Err(error.clone()),
        }
    } else {
        builtin_result()
    }
}

/// The built-in client GUI data for a preset, parsed once and shared.
pub fn builtin_for_preset(preset: &str) -> &'static GuiData {
    match builtin_result_for(preset) {
        Ok(data) => data,
        Err(error) => panic!("built-in GUI data for preset `{preset}` is invalid: {error}"),
    }
}

/// The built-in client GUI data, parsed once and shared.
pub fn builtin_result() -> Result<&'static GuiData, GuiError> {
    match BUILTIN.get_or_init(parse_builtin) {
        Ok(data) => Ok(data),
        Err(error) => Err(error.clone()),
    }
}

/// The built-in client GUI data, parsed once and shared.
pub fn builtin() -> &'static GuiData {
    match builtin_result() {
        Ok(data) => data,
        Err(error) => panic!("built-in GUI data is invalid: {error}"),
    }
}
