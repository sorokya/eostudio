//! Theme and color scheme selection, stored by name in the user's settings.
//!
//! The theme list is the three built-in themes (Classic, XP, Vista); the scheme
//! list always comes from the active theme's `schemes()`, so themes that add
//! dark or extra schemes show them without the app naming any of them.

use bevel::{Color, Scheme, Theme, Ui};

use crate::msg::Msg;

/// Display names of the themes the app offers, in picker order.
pub const THEME_NAMES: [&str; 3] = ["Classic", "XP", "Vista"];
/// The theme used when none (or an unknown one) is stored.
pub const DEFAULT_THEME: &str = "Classic";
/// The color scheme used when none (or an unknown one) is stored.
pub const DEFAULT_SCHEME: &str = "Windows Standard";

/// The theme and color scheme currently applied to the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Appearance {
    pub theme: String,
    pub scheme: String,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: DEFAULT_THEME.to_owned(),
            scheme: DEFAULT_SCHEME.to_owned(),
        }
    }
}

/// Relative lightness of a color, 0 (black) to 1000 (white).
pub fn lightness(color: Color) -> u32 {
    (299 * u32::from(color.r) + 587 * u32::from(color.g) + 114 * u32::from(color.b)) / 255
}

/// Whether a scheme is dark, judged by the lightness of its window background.
pub fn is_dark(scheme: &Scheme) -> bool {
    lightness(scheme.window) < 500
}

/// Picks the light or dark-face icon variant for the active scheme.
pub fn sync_icons(scheme: &Scheme) {
    eostudio::icons::set_dark_face(is_dark(scheme));
}

/// The app's theme choice normalized to its stored name.
pub fn theme_name(name: &str) -> &'static str {
    THEME_NAMES
        .iter()
        .copied()
        .find(|known| *known == name)
        .unwrap_or(DEFAULT_THEME)
}

/// Builds a built-in theme by stored name; unknown names fall back to Classic.
pub fn build_theme(name: &str) -> Theme {
    match theme_name(name) {
        "XP" => Theme::xp().unwrap_or_else(|_| Theme::classic()),
        "Vista" => Theme::vista().unwrap_or_else(|_| Theme::classic()),
        _ => Theme::classic(),
    }
}

/// The scheme names a theme offers, in manifest order.
pub fn scheme_names(theme: &Theme) -> Vec<String> {
    theme.schemes().map(|scheme| scheme.name.clone()).collect()
}

/// The scheme to select in `theme`: `wanted` when that theme has it, else a
/// dark scheme when the previous scheme was dark and the theme has one, else
/// the theme's default. Schemes are never named here; only examined by name
/// and lightness.
pub fn scheme_for_theme(theme: &Theme, wanted: Option<&str>, previous: Option<&Scheme>) -> String {
    if let Some(name) = wanted
        && theme.scheme(name).is_some()
    {
        return name.to_owned();
    }
    if previous.is_some_and(is_dark)
        && let Some(dark) = theme.schemes().find(|scheme| is_dark(scheme))
    {
        return dark.name.clone();
    }
    theme.default_scheme().name.clone()
}

fn apply_scheme(ui: &mut Ui<Msg>, theme: &Theme, name: &str) -> String {
    let scheme = theme
        .scheme(name)
        .cloned()
        .unwrap_or_else(|| theme.default_scheme().clone());
    let actual = scheme.name.clone();
    if ui.scheme() != &scheme {
        ui.set_scheme(scheme);
    }
    actual
}

/// Applies stored theme and scheme names. Unknown names fall back to the
/// defaults without a message. `previous_theme` lets a scheme-only change keep
/// the active theme value without rebuilding the theme.
pub fn apply(
    ui: &mut Ui<Msg>,
    theme: &str,
    scheme: &str,
    previous_theme: Option<&str>,
) -> Appearance {
    let theme = theme_name(theme);
    if previous_theme != Some(theme) {
        ui.set_theme(build_theme(theme));
    }
    let active_theme = ui.theme().cloned().unwrap_or_else(Theme::classic);
    let scheme = apply_scheme(ui, &active_theme, scheme);
    Appearance {
        theme: theme.to_owned(),
        scheme,
    }
}

/// Switches to `theme`, keeping a dark scheme dark when the new theme has one
/// and otherwise taking the theme's default or a scheme with the same name.
pub fn switch_theme(ui: &mut Ui<Msg>, theme: &str, previous: &Scheme) -> Appearance {
    let theme_name = theme_name(theme);
    let next = build_theme(theme_name);
    let chosen = scheme_for_theme(&next, Some(&previous.name), Some(previous));
    ui.set_theme(next);
    let active_theme = ui.theme().cloned().unwrap_or_else(Theme::classic);
    let scheme = apply_scheme(ui, &active_theme, &chosen);
    Appearance {
        theme: theme_name.to_owned(),
        scheme,
    }
}

/// Selects one of the active theme's schemes by name. Unknown names keep the
/// current scheme.
pub fn select_scheme(ui: &mut Ui<Msg>, name: &str) -> Option<String> {
    let theme = ui.theme().cloned().unwrap_or_else(Theme::classic);
    if theme.scheme(name).is_none() {
        return None;
    }
    Some(apply_scheme(ui, &theme, name))
}
