//! The built-in 0.3.29K client GUI data embedded from `presets/gui/`.

use std::sync::OnceLock;

use super::model::*;
use super::parse::*;

struct BuiltinFile {
    path: &'static str,
    text: &'static str,
}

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
        path: "actions.windows-a.toml",
        text: include_str!("../../presets/gui/actions.windows-a.toml"),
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
        path: "screens/hotkeys.toml",
        text: include_str!("../../presets/gui/screens/hotkeys.toml"),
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
        path: "screens/jukebox.toml",
        text: include_str!("../../presets/gui/screens/jukebox.toml"),
    },
    BuiltinFile {
        path: "screens/large-message-box.toml",
        text: include_str!("../../presets/gui/screens/large-message-box.toml"),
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
        path: "screens/message-box.toml",
        text: include_str!("../../presets/gui/screens/message-box.toml"),
    },
    BuiltinFile {
        path: "screens/musician.toml",
        text: include_str!("../../presets/gui/screens/musician.toml"),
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
        path: "screens/shop.toml",
        text: include_str!("../../presets/gui/screens/shop.toml"),
    },
    BuiltinFile {
        path: "screens/signup-code.toml",
        text: include_str!("../../presets/gui/screens/signup-code.toml"),
    },
    BuiltinFile {
        path: "screens/stat.toml",
        text: include_str!("../../presets/gui/screens/stat.toml"),
    },
    BuiltinFile {
        path: "screens/trade.toml",
        text: include_str!("../../presets/gui/screens/trade.toml"),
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
        path: "sprites.windows-a.toml",
        text: include_str!("../../presets/gui/sprites.windows-a.toml"),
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
        path: "theme.toml",
        text: include_str!("../../presets/gui/theme.toml"),
    },
    BuiltinFile {
        path: "theme.windows-a.toml",
        text: include_str!("../../presets/gui/theme.windows-a.toml"),
    },
    BuiltinFile {
        path: "values.menu.toml",
        text: include_str!("../../presets/gui/values.menu.toml"),
    },
    BuiltinFile {
        path: "values.windows-a.toml",
        text: include_str!("../../presets/gui/values.windows-a.toml"),
    },
];

static BUILTIN: OnceLock<Result<GuiData, GuiError>> = OnceLock::new();

fn parse_builtin() -> Result<GuiData, GuiError> {
    let mut data = GuiData::default();
    let mut themes = Vec::new();
    let mut sprites = Vec::new();
    let mut values = Vec::new();
    let mut actions = Vec::new();
    let mut texts = Vec::new();
    let mut sounds = Vec::new();
    for file in FILES {
        let file_name = format!("gui/{}", file.path);
        if file.path.starts_with("screens/") {
            let screen = parse_screen(&file_name, file.text)?;
            let stem = file
                .path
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
        } else if file.path.starts_with("theme") && file.path.ends_with(".toml") {
            themes.push(parse_theme(&file_name, file.text)?);
        } else if file.path.starts_with("sprites") && file.path.ends_with(".toml") {
            sprites.extend(parse_sprites(&file_name, file.text)?);
        } else if file.path.starts_with("values") && file.path.ends_with(".toml") {
            values.extend(parse_values(&file_name, file.text)?);
        } else if file.path.starts_with("actions") && file.path.ends_with(".toml") {
            actions.extend(parse_actions(&file_name, file.text)?);
        } else if file.path == "messages.toml" {
            let parsed = parse_messages(&file_name, file.text)?;
            data.messages.categories.extend(parsed.categories);
            data.messages.messages.extend(parsed.messages);
        } else if file.path == "texts.toml" {
            texts.extend(parse_texts(&file_name, file.text)?);
        } else if file.path == "sounds.toml" {
            sounds.extend(parse_sounds(&file_name, file.text)?);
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
