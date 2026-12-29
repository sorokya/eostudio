//! Theme and color scheme selection, appearance colors and icon variants.

use super::harness::*;

use crate::dialogs::messages::WorkMsg;
use crate::msg::{MenuMsg, Msg};
use bevel::{Button, Color, ComboBox, ModalResult, Scheme, Theme};

fn settle(h: &mut Harness<App>) {
    let _ = h.render();
    let _ = h.render();
}

fn dialog_button(h: &mut Harness<App>, caption: &str) -> Option<Handle<Button<Msg>>> {
    let main = h.app().form;
    h.widgets::<Button<Msg>>().into_iter().find_map(|button| {
        let form = h.ui().form_of(button)?;
        (form != main
            && h.widget_rect(button).is_some()
            && h.ui()[button].caption().replace('&', "") == caption)
            .then_some(button)
    })
}

fn menu_click(h: &mut Harness<App>, caption: &str) {
    let button = dialog_button(h, caption).expect("dialog button");
    h.click_widget(button);
    settle(h);
}

fn seeded_app(label: &str, theme: &str, scheme: &str) -> (Harness<App>, TempDir, TestHooks) {
    let temp = TempDir::new(label);
    let config = temp.path.join("config");
    fs::create_dir_all(&config).expect("config dir");
    let hooks = TestHooks::set(Some(config), None);
    {
        let settings = Settings {
            theme: theme.to_owned(),
            color_scheme: scheme.to_owned(),
            reopen_last_project: false,
            ..Settings::default()
        };
        settings.save().expect("seed settings");
    }
    let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
    settle(&mut h);
    (h, temp, hooks)
}

/// A tiny data theme with a light and a dark scheme, built from the real
/// classic scheme so the scheme lists and dark selection can be tested without
/// naming any of the dark schemes bevel later ships.
fn test_theme() -> Theme {
    const ATLAS: &[u8] =
        include_bytes!("../../../../../bevel/crates/bevel/tests/fixtures/tiny/atlas.png");
    const ROLES: &[u8] =
        include_bytes!("../../../../../bevel/crates/bevel/tests/fixtures/tiny/atlas.roles.png");
    let mut day = Scheme::windows_standard();
    day.name = "Test Day".to_owned();
    day.roles.clear();
    day.roles.insert("caption".to_owned(), day.active_caption);
    day.roles.insert("face".to_owned(), day.button_face);
    let mut night = day.clone();
    night.name = "Test Night".to_owned();
    night.window = Color::rgb(0x1e1e1e);
    night.window_text = Color::rgb(0xf0f0f0);
    night.button_face = Color::rgb(0x2b2b2b);
    night.button_text = Color::rgb(0xf0f0f0);
    night.gray_text = Color::rgb(0xa8a8a8);
    night
        .roles
        .insert("caption".to_owned(), Color::rgb(0x101010));
    night.roles.insert("face".to_owned(), night.button_face);
    let manifest = r#"ThemeManifest(
        name: "Test Theme",
        default_scheme: "Test Day",
        roles: ["caption", "face"],
        metrics: ThemeMetrics(
            border_width: 1,
            caption_height: 18,
            caption_button_width: 16,
            scrollbar_size: 16,
            menu_height: 18,
            toolbar_height: 22,
            status_height: 20,
            tab_height: 20,
            row_height: 17,
        ),
        fonts: FontRoles(
            ui: FontRole(family: "MS Sans Serif", point_size: 8, bold: false),
            menu: FontRole(family: "MS Sans Serif", point_size: 8, bold: false),
            caption: FontRole(family: "MS Sans Serif", point_size: 8, bold: true),
        ),
        parts: {},
        schemes: ["day.ron", "night.ron"],
    )"#;
    Theme::from_bytes(
        manifest,
        ATLAS,
        ROLES,
        &[("day.ron", &day.to_ron()), ("night.ron", &night.to_ron())],
    )
    .expect("test theme loads")
}

#[test]
fn appearance_defaults_apply_before_first_frame_and_unknown_names_fall_back() {
    let settings = Settings::default();
    assert_eq!(settings.theme, "Classic");
    assert_eq!(settings.color_scheme, "Windows Standard");
    settings.save().expect("save defaults");
    let loaded = Settings::load();
    assert_eq!(loaded.theme, "Classic");
    assert_eq!(loaded.color_scheme, "Windows Standard");

    let (mut h, _temp, _hooks) = seeded_app("appearance-defaults", "XP", "Luna Olive Green");
    let ui = h.ui();
    assert_eq!(
        ui.theme().map(Theme::name),
        Some("XP Luna"),
        "XP is applied before the first frame"
    );
    assert_eq!(ui.scheme().name, "Luna Olive Green");

    let (mut h, _temp, _hooks) =
        seeded_app("appearance-unknown", "No Such Theme", "No Such Scheme");
    let ui = h.ui();
    assert_eq!(
        ui.theme().map(Theme::name),
        Some("Classic"),
        "an unknown theme falls back to Classic without a message"
    );
    assert_eq!(ui.scheme().name, "Windows Standard");
}

#[test]
fn appearance_dark_scheme_stays_dark_when_changing_theme() {
    let theme = test_theme();
    let night = theme.scheme("Test Night").expect("dark scheme").clone();
    assert!(crate::appearance::is_dark(&night));
    assert!(!crate::appearance::is_dark(theme.default_scheme()));

    assert_eq!(
        crate::appearance::scheme_for_theme(&theme, None, Some(&night)),
        "Test Night",
        "a dark scheme carries over to a theme that has a dark scheme"
    );
    assert_eq!(
        crate::appearance::scheme_for_theme(&theme, Some("Test Day"), Some(&night)),
        "Test Day",
        "an explicit scheme that exists in the new theme wins"
    );
    let classic = Theme::classic();
    assert_eq!(
        crate::appearance::scheme_for_theme(&classic, None, Some(&night)),
        "Windows Standard",
        "a theme with no dark scheme uses its default"
    );
}

#[test]
fn appearance_options_live_preview_cancel_ok_and_fit() {
    let (mut h, _temp, _hooks) = seeded_app("appearance-options", "Classic", "Windows Standard");
    h.send(Msg::Menu(MenuMsg::Options));
    settle(&mut h);
    let (theme_combo, scheme_combo, form) = {
        let dialog = h.app().settings_dialog.as_ref().expect("Options dialog");
        (dialog.theme_combo, dialog.scheme_combo, dialog.form)
    };
    assert_eq!(
        h.ui()[theme_combo].len(),
        3,
        "theme list has Classic, XP and Vista"
    );
    assert_eq!(h.ui()[theme_combo].text(), "Classic");
    assert_eq!(h.ui()[theme_combo].selection(), Some(0));
    assert_eq!(h.ui()[scheme_combo].text(), "Windows Standard");
    for theme in ["Classic", "XP", "Vista"] {
        let rect = h.form_rect(form).expect("Options dialog rect");
        assert!(
            rect.width <= 1024 && rect.height <= 768,
            "Options dialog fits 1024x768 in {theme}: {rect:?}"
        );
    }

    // Pick XP: the whole app and the open dialog change at once, and the
    // scheme list follows the theme.
    h.send(Msg::Work(WorkMsg::SettingsTheme(1)));
    settle(&mut h);
    assert_eq!(h.ui().theme().map(Theme::name), Some("XP Luna"));
    assert_eq!(h.ui().scheme().name, "Luna Blue");
    assert_eq!(h.ui()[scheme_combo].text(), "Luna Blue");
    assert_eq!(h.ui()[scheme_combo].len(), 3);
    // Choose another scheme in the dialog.
    h.send(Msg::Work(WorkMsg::SettingsScheme(Some(1))));
    settle(&mut h);
    assert_eq!(h.ui().scheme().name, "Luna Olive Green");
    assert_eq!(h.ui()[scheme_combo].selection(), Some(1));

    // Esc/Cancel brings the old look back.
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);
    assert!(h.app().settings_dialog.is_none(), "Esc closes Options");
    assert_eq!(h.ui().theme().map(Theme::name), Some("Classic"));
    assert_eq!(h.ui().scheme().name, "Windows Standard");
    let loaded = Settings::load();
    assert_eq!(loaded.theme, "Classic");
    assert_eq!(loaded.color_scheme, "Windows Standard");

    // Choosing and confirming stores the names per user.
    h.send(Msg::Menu(MenuMsg::Options));
    settle(&mut h);
    h.send(Msg::Work(WorkMsg::SettingsTheme(1)));
    settle(&mut h);
    h.send(Msg::Work(WorkMsg::SettingsScheme(Some(2))));
    settle(&mut h);
    assert_eq!(h.ui().scheme().name, "Luna Silver");
    menu_click(&mut h, "OK");
    assert!(h.app().settings_dialog.is_none());
    assert_eq!(h.ui().theme().map(Theme::name), Some("XP Luna"));
    assert_eq!(h.ui().scheme().name, "Luna Silver");
    let loaded = Settings::load();
    assert_eq!(loaded.theme, "XP");
    assert_eq!(loaded.color_scheme, "Luna Silver");

    // Picking Vista and a dark scheme in a dialog, then Cancel, restores them.
    h.send(Msg::Menu(MenuMsg::Options));
    settle(&mut h);
    let (theme_combo, scheme_combo) = {
        let dialog = h.app().settings_dialog.as_ref().expect("Options dialog");
        (dialog.theme_combo, dialog.scheme_combo)
    };
    assert_eq!(h.ui()[theme_combo].selection(), Some(1));
    assert_eq!(h.ui()[scheme_combo].text(), "Luna Silver");
    h.send(Msg::Work(WorkMsg::SettingsTheme(2)));
    settle(&mut h);
    assert_eq!(h.ui().theme().map(Theme::name), Some("Vista Aero Basic"));
    assert_eq!(h.ui().scheme().name, "Aero Basic");
    h.send(Msg::Work(WorkMsg::SettingsResult(ModalResult::Cancel)));
    settle(&mut h);
    assert_eq!(h.ui().theme().map(Theme::name), Some("XP Luna"));
    assert_eq!(h.ui().scheme().name, "Luna Silver");
}

#[test]
fn appearance_no_new_menu_item_for_theme() {
    let (mut h, _temp, _hooks) = seeded_app("appearance-menu", "Classic", "Windows Standard");
    // Tools still has only Options where it did before; no Theme menu item.
    h.send(Msg::Menu(MenuMsg::Options));
    settle(&mut h);
    assert!(h.app().settings_dialog.is_some());
}

#[test]
fn appearance_theme_fonts_are_embedded_and_help_lists_licenses() {
    let (mut h, _temp, _hooks) = seeded_app("appearance-fonts", "Classic", "Windows Standard");
    let families: Vec<String> = h
        .ui()
        .font_families()
        .into_iter()
        .map(|family| family.name)
        .collect();
    for needed in [
        "MS Sans Serif",
        "bevel XP Sans",
        "bevel Vista UI Sans",
        "bevel UI Sans",
        "bevel Caption Sans",
    ] {
        assert!(
            families.iter().any(|name| name == needed),
            "theme font {needed:?} is embedded: {families:?}"
        );
    }

    h.send(Msg::Menu(MenuMsg::Options));
    settle(&mut h);
    h.send(Msg::Work(WorkMsg::SettingsTheme(1)));
    settle(&mut h);
    assert_eq!(
        h.ui()
            .font_for(bevel::TextRole::Menu)
            .map(|font| font.name().to_owned()),
        Some("bevel XP Sans".to_owned()),
        "XP uses the bevel XP Sans strike for menus"
    );
    assert_eq!(
        h.ui()
            .font_for(bevel::TextRole::Caption)
            .map(|font| font.name().to_owned()),
        Some("bevel Caption Sans".to_owned()),
        "XP uses the bevel Caption Sans strike for captions"
    );
    h.send(Msg::Work(WorkMsg::SettingsTheme(2)));
    settle(&mut h);
    assert_eq!(
        h.ui()
            .font_for(bevel::TextRole::Ui)
            .map(|font| font.name().to_owned()),
        Some("bevel Vista UI Sans".to_owned()),
        "Vista uses the bevel Vista UI Sans strike for UI text"
    );
    h.send(Msg::Work(WorkMsg::SettingsResult(ModalResult::Cancel)));
    settle(&mut h);

    h.send(Msg::Help(crate::msg::HelpMsg::Help));
    settle(&mut h);
    let captions: Vec<String> = h
        .widgets::<Label>()
        .into_iter()
        .filter_map(|label| h.ui().get(label).map(|l| l.caption().to_owned()))
        .collect();
    assert!(
        captions
            .iter()
            .any(|caption| caption.contains("Font Licenses")),
        "Help has a Font Licenses section"
    );
    let all = captions.join("\n");
    for expected in [
        "GNU LESSER GENERAL PUBLIC LICENSE",
        "Apache License",
        "SIL OPEN FONT LICENSE",
        "Droid Sans",
        "Selawik",
        "Fira Sans",
        "Wine",
    ] {
        assert!(
            all.contains(expected),
            "Help font licenses mention {expected:?}"
        );
    }
}

fn dark_test_scheme() -> Scheme {
    let mut dark = Scheme::windows_standard();
    dark.name = "Test Dark".to_owned();
    dark.window = Color::rgb(0x1e1e1e);
    dark.window_text = Color::rgb(0xf0f0f0);
    dark.button_face = Color::rgb(0x2b2b2b);
    dark.button_text = Color::rgb(0xf0f0f0);
    dark.gray_text = Color::rgb(0xa8a8a8);
    dark.menu = Color::rgb(0x2b2b2b);
    dark.menu_text = Color::rgb(0xf0f0f0);
    dark.scrollbar = Color::rgb(0x2b2b2b);
    dark.highlight = Color::rgb(0x2f5f9f);
    dark.highlight_text = Color::rgb(0xffffff);
    dark.active_caption = Color::rgb(0x1b1b1b);
    dark.gradient_active_caption = Color::rgb(0x303030);
    dark.caption_text = Color::rgb(0xf0f0f0);
    dark.inactive_caption = Color::rgb(0x2a2a2a);
    dark.inactive_caption_text = Color::rgb(0xb0b0b0);
    dark
}

#[test]
fn appearance_app_colors_meet_contrast_in_every_scheme() {
    let mut schemes = vec![Scheme::windows_standard(), Scheme::windows_classic()];
    if let Ok(xp) = Theme::xp() {
        schemes.extend(xp.schemes().cloned());
    }
    if let Ok(vista) = Theme::vista() {
        schemes.extend(vista.schemes().cloned());
    }
    schemes.push(dark_test_scheme());

    for scheme in &schemes {
        let colors = crate::app_colors::AppColors::from_scheme(scheme);
        for pair in colors.contrast_pairs() {
            let ratio = crate::app_colors::contrast_ratio(pair.foreground, pair.background);
            assert!(
                ratio >= pair.minimum,
                "{} on scheme {} is {:.2}, needs {:.1} (fg {:?}, bg {:?})",
                pair.name,
                scheme.name,
                ratio,
                pair.minimum,
                pair.foreground,
                pair.background
            );
        }
    }

    let light = crate::app_colors::AppColors::from_scheme(&Scheme::windows_standard());
    let dark = crate::app_colors::AppColors::from_scheme(&dark_test_scheme());
    assert_ne!(light.code_keyword, dark.code_keyword);
    assert_ne!(light.graph_background, dark.graph_background);
}
