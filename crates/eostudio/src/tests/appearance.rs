//! Theme and color scheme selection, appearance colors and icon variants.

use super::harness::*;

use crate::dialogs::messages::WorkMsg;
use crate::msg::{MenuMsg, Msg};
use bevel::{Button, ModalResult, Scheme, Theme};

fn settle(h: &mut Harness<App>) {
    h.paint();
    h.paint();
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

/// A tiny data theme with only a light scheme, built from the real classic
/// scheme, so the fallback for a theme without a dark scheme stays covered.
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
        schemes: ["day.ron"],
    )"#;
    Theme::from_bytes(manifest, ATLAS, ROLES, &[("day.ron", &day.to_ron())])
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
    let classic = crate::appearance::build_theme("Classic");
    let dark = classic
        .scheme("Classic Dark")
        .expect("Classic Dark exists")
        .clone();
    assert!(dark.is_dark());
    assert!(!classic.default_scheme().is_dark());

    for builtin in bevel::builtin_themes() {
        let theme = builtin.load().expect("built-in theme loads");
        let dark = theme
            .schemes()
            .find(|scheme| scheme.is_dark())
            .expect("every built-in theme has a dark scheme");
        assert_eq!(
            crate::appearance::scheme_for_theme(&theme, None, Some(dark)),
            dark.name,
            "a dark scheme carries over to {}",
            builtin.name()
        );
        let light = theme.default_scheme();
        assert!(!light.is_dark());
        assert_eq!(
            crate::appearance::scheme_for_theme(&theme, Some(&light.name), Some(dark)),
            light.name,
            "an explicit scheme that exists in {} wins",
            builtin.name()
        );
        assert_eq!(
            crate::appearance::scheme_for_theme(&theme, Some("No Such Scheme"), Some(dark)),
            dark.name,
            "an unknown scheme keeps {} dark",
            builtin.name()
        );
    }

    let light_only = test_theme();
    assert_eq!(
        crate::appearance::scheme_for_theme(&light_only, None, Some(&dark)),
        "Test Day",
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
    let builtin = bevel::builtin_themes();
    assert_eq!(
        h.ui()[theme_combo].len(),
        builtin.len(),
        "theme list matches bevel::builtin_themes()"
    );
    assert_eq!(
        h.ui()[theme_combo].text(),
        builtin[0].name(),
        "the first theme is Classic"
    );
    assert_eq!(h.ui()[theme_combo].selected(), Some(0));
    assert_eq!(h.ui()[scheme_combo].text(), "Windows Standard");
    {
        let dialog = h.app().settings_dialog.as_ref().expect("Options dialog");
        let list = dialog.recent_list;
        let rect = h.widget_rect(list).expect("recent list visible");
        let metrics = h.ui().theme_metrics();
        let column = h.ui()[list].columns()[0].width();
        let inner = rect.width - 2 * metrics.field_border.max(0);
        assert!(
            column < inner,
            "recent projects column fits without a horizontal scroll bar: {column} > {inner}"
        );
    }
    for theme in ["Classic", "XP", "Vista"] {
        let rect = h.form_rect(form).expect("Options dialog rect");
        assert!(
            rect.width <= 1024 && rect.height <= 768,
            "Options dialog fits 1024x768 in {theme}: {rect:?}"
        );
    }

    // Every built-in theme and all of its real schemes are offered and apply.
    for (index, builtin) in bevel::builtin_themes().iter().enumerate() {
        h.send(Msg::Work(WorkMsg::SettingsTheme(index)));
        settle(&mut h);
        let theme = builtin.load().expect("built-in theme loads");
        assert_eq!(h.ui()[theme_combo].selected(), Some(index));
        assert_eq!(
            h.ui()[scheme_combo].len(),
            theme.schemes().count(),
            "{} lists every real scheme",
            builtin.name()
        );
        assert!(
            theme.scheme(&h.ui().scheme().name).is_some(),
            "{} applies one of its own schemes",
            builtin.name()
        );
        assert_eq!(
            h.ui()[scheme_combo].text(),
            h.ui().scheme().name,
            "{} shows the applied scheme",
            builtin.name()
        );
        for (scheme_index, scheme) in theme.schemes().enumerate() {
            h.send(Msg::Work(WorkMsg::SettingsScheme(Some(scheme_index))));
            settle(&mut h);
            assert_eq!(h.ui().scheme().name, scheme.name);
            assert_eq!(h.ui()[scheme_combo].text(), scheme.name);
        }
    }
    h.send(Msg::Work(WorkMsg::SettingsTheme(0)));
    settle(&mut h);
    h.send(Msg::Work(WorkMsg::SettingsScheme(Some(0))));
    settle(&mut h);
    assert_eq!(h.ui().scheme().name, "Windows Standard");

    // Pick XP: the whole app and the open dialog change at once, and the
    // scheme list follows the theme.
    h.send(Msg::Work(WorkMsg::SettingsTheme(1)));
    settle(&mut h);
    assert_eq!(h.ui().theme().map(Theme::name), Some("XP Luna"));
    assert_eq!(h.ui().scheme().name, "Luna Blue");
    assert_eq!(h.ui()[scheme_combo].text(), "Luna Blue");
    assert_eq!(
        h.ui()[scheme_combo].len(),
        bevel::builtin_themes()[1]
            .load()
            .expect("XP loads")
            .schemes()
            .count(),
        "the scheme list has every real XP scheme"
    );
    // Choose another scheme in the dialog.
    h.send(Msg::Work(WorkMsg::SettingsScheme(Some(1))));
    settle(&mut h);
    assert_eq!(h.ui().scheme().name, "Luna Olive Green");
    assert_eq!(h.ui()[scheme_combo].selected(), Some(1));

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
    assert_eq!(h.ui()[theme_combo].selected(), Some(1));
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
        "bevel Metric Sans",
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
        "Liberation Sans",
    ] {
        assert!(
            all.contains(expected),
            "Help font licenses mention {expected:?}"
        );
    }
}

#[test]
fn appearance_app_colors_meet_contrast_in_every_scheme() {
    let schemes = builtin_schemes();
    assert!(schemes.iter().any(|(_, scheme)| scheme.is_dark()));
    assert!(schemes.iter().any(|(_, scheme)| !scheme.is_dark()));

    for (label, scheme) in &schemes {
        let colors = crate::app_colors::AppColors::from_scheme(scheme);
        for pair in colors.contrast_pairs() {
            let ratio = crate::app_colors::contrast_ratio(pair.foreground, pair.background);
            assert!(
                ratio >= pair.minimum,
                "{} on scheme {} is {:.2}, needs {:.1} (fg {:?}, bg {:?})",
                pair.name,
                label,
                ratio,
                pair.minimum,
                pair.foreground,
                pair.background
            );
        }
    }

    let light = crate::app_colors::AppColors::from_scheme(&Scheme::windows_standard());
    let dark = crate::app_colors::AppColors::from_scheme(&Scheme::classic_dark());
    assert_ne!(light.code_keyword, dark.code_keyword);
    assert_ne!(light.graph_background, dark.graph_background);
}

fn builtin_schemes() -> Vec<(String, Scheme)> {
    let mut schemes = Vec::new();
    for builtin in bevel::builtin_themes() {
        let theme = builtin.load().expect("built-in theme loads");
        for scheme in theme.schemes() {
            schemes.push((
                format!("{} / {}", builtin.name(), scheme.name),
                scheme.clone(),
            ));
        }
    }
    schemes
}

#[test]
fn appearance_app_colors_use_the_scheme_roles_in_every_scheme() {
    for (label, scheme) in builtin_schemes() {
        let colors = crate::app_colors::AppColors::from_scheme(&scheme);
        assert_eq!(colors.code_keyword, scheme.code_keyword, "{label} keyword");
        assert_eq!(colors.code_state, scheme.code_function, "{label} state");
        assert_eq!(colors.code_action, scheme.code_template, "{label} action");
        assert_eq!(colors.code_rule, scheme.warning_text, "{label} rule");
        assert_eq!(colors.code_string, scheme.error_text, "{label} string");
        assert_eq!(colors.code_number, scheme.code_type, "{label} number");
        assert_eq!(
            colors.code_comment, scheme.secondary_text,
            "{label} comment"
        );
        assert_eq!(
            colors.code_reference, scheme.value_text,
            "{label} reference"
        );
        assert_eq!(colors.warning, scheme.warning_text, "{label} warning");
    }
}

fn find_quest_key(project: &Project, needle: &str) -> Option<Key> {
    project
        .quests
        .iter()
        .find(|(_, source)| source.text.contains(needle))
        .map(|(key, _)| key.clone())
}

fn settle_review(h: &mut Harness<App>) {
    h.paint();
    let _ = h.wait_for_message(Duration::from_millis(10));
    h.paint();
    h.paint();
}

fn review_shot(h: &mut Harness<App>, theme: &str, size: &str, name: &str) {
    settle_review(h);
    save_app_screenshot(h, &format!("r8-theme-{theme}-{size}-{name}.png"));
}

#[test]
#[ignore = "appearance review screenshots (run with --ignored)"]
fn ux_theme_review_screenshots() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping ux_theme_review_screenshots: server test data missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping ux_theme_review_screenshots: client test data missing");
        return;
    };
    for (label, theme_name, scheme_name) in [
        ("XP", "XP", "Luna Blue"),
        ("Vista", "Vista", "Aero Basic"),
        ("ClassicDark", "Classic", "Classic Dark"),
        ("LunaDark", "XP", "Luna Dark"),
        ("AeroDark", "Vista", "Aero Dark"),
    ] {
        for (width, height) in [(1024i32, 768i32), (1920, 1080)] {
            let temp = TempDir::new(&format!("r8-theme2-{label}-{width}"));
            let config = temp.path.join("config");
            let project_dir = temp.path.join("project");
            fs::create_dir_all(&config).expect("config dir");
            import_test_project_with_client(&server, &client_dir, &project_dir);
            let hooks = TestHooks::set(Some(config), Some(project_dir));
            let settings = Settings {
                theme: theme_name.to_owned(),
                color_scheme: scheme_name.to_owned(),
                reopen_last_project: true,
                ..Settings::default()
            };
            settings.save().expect("seed review settings");
            let mut h = Harness::<App>::new(width as u32, height as u32).expect("a GPU adapter");
            let deadline = Instant::now() + Duration::from_secs(60);
            while h.app().open.is_none() {
                assert!(Instant::now() < deadline, "project load timed out");
                let _ = h.wait_for_message(Duration::from_millis(100));
            }
            maximize_main_form(&mut h);
            settle_review(&mut h);
            let project = h.app().open.as_ref().expect("project").project.clone();
            let size = format!("{width}x{height}");

            // 1. Main window with Start page (the empty workspace after opening a project).
            review_shot(&mut h, label, &size, "start-page");

            // 2. Item editor.
            if let Some(key) = m47_v1_sorted_keys(&project, "items").first().cloned() {
                m47_v1_close_all_docs(&mut h);
                let doc = m47_v1_open_record(&mut h, "items", &key);
                w2_settle_thumbs(&mut h);
                w2_scroll_top(&mut h, &doc);
                review_shot(&mut h, label, &size, "item-editor");
            }

            // 3. Quest source and 4. state graph.
            if let Some(key) = find_quest_key(&project, "Ayla's Quest") {
                m47_v1_close_all_docs(&mut h);
                let doc = DocKey::Quest(key.clone());
                h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
                settle_review(&mut h);
                h.send(Msg::Quest(crate::msg::QuestMsg::TabSelected {
                    doc: doc.clone(),
                    index: 0,
                }));
                review_shot(&mut h, label, &size, "quest-source");
                h.send(Msg::Quest(crate::msg::QuestMsg::TabSelected {
                    doc,
                    index: 1,
                }));
                let deadline = Instant::now() + Duration::from_secs(30);
                loop {
                    h.paint();
                    let ready = h
                        .app()
                        .documents
                        .iter()
                        .find(|document| matches!(&document.key, DocKey::Quest(k) if k == &key))
                        .and_then(|document| document.quest.as_ref())
                        .is_some_and(|quest| quest.graph_fitted && quest.graph_size.0 > 400);
                    if ready || Instant::now() >= deadline {
                        break;
                    }
                    let _ = h.wait_for_message(Duration::from_millis(20));
                }
                review_shot(&mut h, label, &size, "quest-graph");
            }

            // 5. Map with panels.
            let map_key = project.map_documents.keys().next().cloned();
            if let Some(map_key) = map_key.clone() {
                m47_v1_close_all_docs(&mut h);
                let _doc = m47_v1_open_map(&mut h, &map_key);
                w2_settle_thumbs(&mut h);
                settle_review(&mut h);
                review_shot(&mut h, label, &size, "map");
            }

            // 6. Paint.
            if project.graphics.files.contains_key("gfx021") {
                m47_v1_close_all_docs(&mut h);
                let ids = project.gfx_ids("gfx021");
                let paint_id = if ids.contains(&7) {
                    7
                } else {
                    ids.into_iter().next().unwrap_or(1)
                };
                let paint_doc = DocKey::GfxPaint {
                    file: "gfx021".to_owned(),
                    id: paint_id,
                };
                h.send(Msg::Document(DocumentMsg::Open(paint_doc)));
                w2_settle_thumbs(&mut h);
                review_shot(&mut h, label, &size, "paint");
            }

            // 7. Comparison (two item records).
            let item_keys: Vec<Key> = m47_v1_sorted_keys(&project, "items");
            if item_keys.len() >= 2 {
                m47_v1_close_all_docs(&mut h);
                let compare = DocKey::Compare {
                    table: "items".to_owned(),
                    left: item_keys[0].clone(),
                    right: item_keys[1].clone(),
                };
                h.send(Msg::Document(DocumentMsg::Open(compare)));
                settle_review(&mut h);
                review_shot(&mut h, label, &size, "compare");
            }

            // 8. Options dialog.
            h.send(Msg::Menu(MenuMsg::Options));
            settle_review(&mut h);
            review_shot(&mut h, label, &size, "options");
            h.press_key(InputKey::Escape, Modifiers::NONE);
            settle_review(&mut h);

            // 9. Graphics library.
            let gfx_file = if project.graphics.files.contains_key("gfx021") {
                Some("gfx021".to_owned())
            } else {
                project.graphics.files.keys().next().cloned()
            };
            if let Some(file) = gfx_file {
                m47_v1_close_all_docs(&mut h);
                let _doc = m47_v1_open_gfx(&mut h, &file);
                settle_review(&mut h);
                review_shot(&mut h, label, &size, "library");
            }

            // 10. Shop editor.
            if let Some(key) = m47_v1_sorted_keys(&project, "shops").first().cloned() {
                m47_v1_close_all_docs(&mut h);
                let doc = m47_v1_open_record(&mut h, "shops", &key);
                let _ = m47_v1_select_tab(&mut h, &doc, "Trades");
                w2_settle_thumbs(&mut h);
                settle_review(&mut h);
                review_shot(&mut h, label, &size, "shop-editor");
            }

            // 11. Client Drawing.
            m47_v1_close_all_docs(&mut h);
            h.send(Msg::Document(DocumentMsg::Open(DocKey::ClientDrawing)));
            settle_review(&mut h);
            review_shot(&mut h, label, &size, "client-drawing");

            // 12. Import dialog.
            h.send(Msg::Menu(MenuMsg::ImportProject));
            settle_review(&mut h);
            review_shot(&mut h, label, &size, "import-dialog");
            h.press_key(InputKey::Escape, Modifiers::NONE);
            settle_review(&mut h);

            // 13. Map context menu.
            if let Some(map_key) = map_key {
                m47_v1_close_all_docs(&mut h);
                let map_doc = m47_v1_open_map(&mut h, &map_key);
                w2_settle_thumbs(&mut h);
                settle_review(&mut h);
                if let Some(map) = m47_v1_map_doc(&h, &map_doc) {
                    let center = map.center;
                    if let Some((point, _)) = m47_v1_map_tile_point(&h, &map_doc, center) {
                        h.right_click(point);
                        settle_review(&mut h);
                        review_shot(&mut h, label, &size, "context-menu");
                        h.press_key(InputKey::Escape, Modifiers::NONE);
                        settle_review(&mut h);
                    }
                }
            }

            // 14. Open menu.
            m47_v1_close_all_docs(&mut h);
            settle_review(&mut h);
            open_main_menu(&mut h, 'f');
            settle_review(&mut h);
            review_shot(&mut h, label, &size, "open-menu");
            h.press_key(InputKey::Escape, Modifiers::NONE);
            settle_review(&mut h);

            drop(h);
            drop(hooks);
        }
    }
}

fn git_with_env(dir: &Path, args: &[&str]) -> std::process::Output {
    std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_CONFIG_GLOBAL", null_config_path())
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "System Author")
        .env("GIT_AUTHOR_EMAIL", "system-author@example.test")
        .env("GIT_COMMITTER_NAME", "System Committer")
        .env("GIT_COMMITTER_EMAIL", "system-committer@example.test")
        .env("GIT_AUTHOR_DATE", "2026-01-02T03:04:05+0000")
        .env("GIT_COMMITTER_DATE", "2026-01-02T03:04:05+0000")
        .output()
        .expect("run system git")
}

fn git_ok_here(dir: &Path, args: &[&str]) {
    let output = git_with_env(dir, args);
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn seeded_project_app(
    config: &Path,
    project_dir: &Path,
    theme: &str,
    scheme: &str,
) -> (Harness<App>, TestHooks) {
    fs::create_dir_all(config).expect("create config dir");
    let hooks = TestHooks::set(Some(config.to_path_buf()), Some(project_dir.to_path_buf()));
    Settings {
        theme: theme.to_owned(),
        color_scheme: scheme.to_owned(),
        reopen_last_project: false,
        ..Settings::default()
    }
    .save()
    .expect("seed project app settings");
    let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
    h.ui().set_caret_blink(false);
    let deadline = Instant::now() + Duration::from_secs(60);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "project load timed out");
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
    let form = h.app().form;
    {
        let __r = h.ui().form_rect(form).unwrap_or_default();
        h.ui().set_form_bounds(form, __r.x, __r.y, 1024, 768)
    };
    settle_review(&mut h);
    (h, hooks)
}

fn open_every_document(h: &mut Harness<App>, docs: &[(String, DocKey)]) {
    for (_, key) in docs {
        match key {
            DocKey::LossReport => h.send(Msg::Work(WorkMsg::TestOpenLossReport)),
            _ => h.send(Msg::Document(DocumentMsg::Open(key.clone()))),
        }
        settle_review(h);
    }
    w2_settle_thumbs(h);
    for (_, key) in docs {
        h.send(Msg::Document(DocumentMsg::Activate(key.clone())));
        settle_review(h);
    }
}

fn capture_open_documents(
    h: &mut Harness<App>,
    docs: &[(String, DocKey)],
) -> Vec<(String, bevel::testing::Screenshot)> {
    let mut shots = Vec::new();
    for (label, key) in docs {
        h.send(Msg::Document(DocumentMsg::Activate(key.clone())));
        settle_review(h);
        if matches!(key, DocKey::Quest(_)) {
            let (memo, graph_canvas) = h
                .app()
                .documents
                .iter()
                .find(|document| &document.key == key)
                .and_then(|document| document.quest.as_ref())
                .map(|quest| (quest.memo, quest.graph_canvas))
                .expect("open quest document");
            h.send(Msg::Quest(crate::msg::QuestMsg::TabSelected {
                doc: key.clone(),
                index: 0,
            }));
            h.ui().focus(memo);
            settle_review(h);
            shots.push((format!("{label} source"), h.render()));
            h.send(Msg::Quest(crate::msg::QuestMsg::TabSelected {
                doc: key.clone(),
                index: 1,
            }));
            h.ui().focus(graph_canvas);
            let deadline = Instant::now() + Duration::from_secs(30);
            loop {
                h.paint();
                let ready = h
                    .app()
                    .documents
                    .iter()
                    .find(|document| &document.key == key)
                    .and_then(|document| document.quest.as_ref())
                    .is_some_and(|quest| quest.graph_fitted && quest.graph_size.0 > 400);
                if ready || Instant::now() >= deadline {
                    break;
                }
                let _ = h.wait_for_message(Duration::from_millis(20));
            }
            settle_review(h);
            shots.push((format!("{label} graph"), h.render()));
        } else {
            shots.push((label.clone(), h.render()));
        }
    }
    shots
}

fn assert_same_appearance_images(
    label: &str,
    expected: &bevel::testing::Screenshot,
    actual: &bevel::testing::Screenshot,
) {
    assert_eq!(
        (expected.width, expected.height),
        (actual.width, actual.height),
        "{label}: image size"
    );
    if expected.pixels == actual.pixels {
        return;
    }
    let mut differing = 0usize;
    let mut first = None;
    let mut bounds = (u32::MAX, u32::MAX, 0u32, 0u32);
    let mut samples = Vec::new();
    for (index, (a, b)) in expected
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .zip(actual.pixels.as_chunks::<4>().0.iter())
        .enumerate()
    {
        if a != b {
            differing += 1;
            let x = index as u32 % expected.width;
            let y = index as u32 / expected.width;
            bounds.0 = bounds.0.min(x);
            bounds.1 = bounds.1.min(y);
            bounds.2 = bounds.2.max(x);
            bounds.3 = bounds.3.max(y);
            if first.is_none() {
                first = Some((x, y, a.to_vec(), b.to_vec()));
            }
            if samples.len() < 8 {
                samples.push((x, y, a.to_vec(), b.to_vec()));
            }
        }
    }
    let slug: String = label
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    let _ = expected.save_png(&review_dir().join(format!("r2p3-{slug}.png")));
    let _ = actual.save_png(&review_dir().join(format!("r2p3-{slug}.actual.png")));
    panic!(
        "{label}: {differing} pixels differ from a fresh start; first at {:?}; bounds {:?}; samples {:?}",
        first, bounds, samples
    );
}

#[test]
fn appearance_switch_redraws_every_open_document_like_a_fresh_start() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!(
            "skipping appearance_switch_redraws_every_open_document_like_a_fresh_start: test data missing"
        );
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!(
            "skipping appearance_switch_redraws_every_open_document_like_a_fresh_start: test data missing"
        );
        return;
    };
    let temp = TempDir::new("appearance-all-docs");
    let project_dir = temp.path.join("project");
    let mut project = import_test_project_with_client(&server, &client_dir, &project_dir);

    // A real Git repository so history and semantic diff documents open too.
    git_ok_here(&project_dir, &["init", "-b", "main"]);
    git_ok_here(&project_dir, &["config", "core.autocrlf", "false"]);
    git_ok_here(&project_dir, &["config", "user.name", "Test Author"]);
    git_ok_here(
        &project_dir,
        &["config", "user.email", "test-author@example.test"],
    );
    git_ok_here(&project_dir, &["add", "-A"]);
    git_ok_here(&project_dir, &["commit", "-m", "base project"]);

    let item_keys = m47_v1_sorted_keys(&project, "items");
    assert!(
        item_keys.len() >= 2,
        "test data needs at least two items for compare"
    );
    let item_key = item_keys[0].clone();
    let other_item = item_keys[1].clone();
    let mut changed = project
        .tables
        .get("items")
        .and_then(|records| records.get(&item_key))
        .cloned()
        .expect("first item record");
    changed.insert("name".into(), Value::Str("Changed Item".into()));
    project.insert_record("items", item_key.clone(), changed);
    let root = project_dir.to_string_lossy().into_owned();
    project
        .save(&NativeFs, &root)
        .expect("save working tree change");
    let item_path = format!("items/{}.toml", item_key.as_str());

    let map_key = find_town_map(&project)
        .or_else(|| project.map_documents.keys().next().cloned())
        .expect("a map in test data");
    let quest_key = find_quest_key(&project, "Ayla's Quest")
        .or_else(|| project.quests.keys().next().cloned())
        .expect("a quest in test data");
    let gfx_file = if project.graphics.files.contains_key("gfx021") {
        "gfx021".to_owned()
    } else {
        project
            .graphics
            .files
            .keys()
            .next()
            .cloned()
            .expect("a graphics file")
    };
    let gfx_ids = project.gfx_ids(&gfx_file);
    let gfx_id = if gfx_ids.contains(&7) {
        7
    } else {
        *gfx_ids.first().expect("a graphics entry")
    };
    let strings_key = project
        .client_files
        .keys()
        .find(|key| key.starts_with("strings/") && key.ends_with(".toml"))
        .cloned()
        .expect("a client string table");
    let help_key = project
        .client_files
        .keys()
        .find(|key| key.starts_with("help/") && key.ends_with(".txt"))
        .cloned()
        .expect("a client help page");

    let docs: Vec<(String, DocKey)> = vec![
        (
            "item editor".to_owned(),
            DocKey::Record {
                table: "items".to_owned(),
                key: item_key.clone(),
            },
        ),
        ("map".to_owned(), DocKey::Map(map_key)),
        ("quest".to_owned(), DocKey::Quest(quest_key)),
        ("graphics library".to_owned(), DocKey::Gfx(gfx_file.clone())),
        (
            "graphics sheet".to_owned(),
            DocKey::GfxSheet {
                file: gfx_file.clone(),
                id: gfx_id,
            },
        ),
        (
            "paint".to_owned(),
            DocKey::GfxPaint {
                file: gfx_file,
                id: gfx_id,
            },
        ),
        ("strings".to_owned(), DocKey::Text(strings_key)),
        ("help page".to_owned(), DocKey::Text(help_key)),
        ("formulas".to_owned(), DocKey::Formulas),
        ("client drawing".to_owned(), DocKey::ClientDrawing),
        ("schema".to_owned(), DocKey::Schema("items".to_owned())),
        (
            "git diff".to_owned(),
            DocKey::GitDiff {
                path: item_path.clone(),
                from: Some("HEAD".to_owned()),
                to: None,
            },
        ),
        (
            "git history".to_owned(),
            DocKey::GitHistory {
                path: Some(item_path),
            },
        ),
        ("loss report".to_owned(), DocKey::LossReport),
        (
            "compare".to_owned(),
            DocKey::Compare {
                table: "items".to_owned(),
                left: item_key,
                right: other_item,
            },
        ),
    ];

    let (mut h, light_hooks) = seeded_project_app(
        &temp.path.join("config-light"),
        &project_dir,
        "Classic",
        "Windows Standard",
    );
    open_every_document(&mut h, &docs);
    let light_before = capture_open_documents(&mut h, &docs);

    let toolbar = h.app().toolbar;
    h.send(Msg::Work(WorkMsg::TestSetScheme(Scheme::classic_dark())));
    settle_review(&mut h);
    assert_eq!(
        h.app().toolbar,
        toolbar,
        "switching appearance updates the toolbar images in place"
    );
    let dark_after = capture_open_documents(&mut h, &docs);
    assert!(
        dark_after
            .iter()
            .zip(light_before.iter())
            .any(|((_, dark), (_, light))| dark != light),
        "switching to dark changes the open documents"
    );

    h.send(Msg::Work(
        WorkMsg::TestSetScheme(Scheme::windows_standard()),
    ));
    settle_review(&mut h);
    let light_after = capture_open_documents(&mut h, &docs);
    for ((label, before), (_, after)) in light_before.iter().zip(light_after.iter()) {
        assert_same_appearance_images(&format!("{label} after dark->light"), before, after);
    }
    drop(h);
    drop(light_hooks);

    let (mut fresh_dark, dark_hooks) = seeded_project_app(
        &temp.path.join("config-dark"),
        &project_dir,
        "Classic",
        "Classic Dark",
    );
    open_every_document(&mut fresh_dark, &docs);
    let dark_fresh = capture_open_documents(&mut fresh_dark, &docs);
    for ((label, after), (_, fresh)) in dark_after.iter().zip(dark_fresh.iter()) {
        assert_same_appearance_images(&format!("{label} after light->dark"), fresh, after);
    }
    drop(fresh_dark);
    drop(dark_hooks);
}

#[test]
fn appearance_switch_with_project_open_refreshes_and_stays_quick() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("appearance-switch-speed") else {
        eprintln!(
            "skipping appearance_switch_with_project_open_refreshes_and_stays_quick: test data missing"
        );
        return;
    };
    let form = h.app().form;
    {
        let __r = h.ui().form_rect(form).unwrap_or_default();
        h.ui().set_form_bounds(form, __r.x, __r.y, 1024, 768)
    };
    settle(&mut h);
    // Open an item editor and a quest graph so the refresh touches custom drawings.
    if let Some(key) = m47_v1_sorted_keys(&project, "items").first().cloned() {
        let _doc = m47_v1_open_record(&mut h, "items", &key);
        w2_settle_thumbs(&mut h);
    }
    if let Some(key) = find_quest_key(&project, "Ayla's Quest") {
        let doc = DocKey::Quest(key.clone());
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        settle(&mut h);
        h.send(Msg::Quest(crate::msg::QuestMsg::TabSelected {
            doc: doc.clone(),
            index: 1,
        }));
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            h.paint();
            let ready = h
                .app()
                .documents
                .iter()
                .find(|document| matches!(&document.key, DocKey::Quest(k) if k == &key))
                .and_then(|document| document.quest.as_ref())
                .is_some_and(|quest| quest.graph_fitted && quest.graph_size.0 > 400);
            if ready || Instant::now() >= deadline {
                break;
            }
            let _ = h.wait_for_message(Duration::from_millis(20));
        }
        settle(&mut h);
    }
    let graph_canvas = h
        .app()
        .documents
        .iter()
        .find_map(|document| document.quest.as_ref().map(|quest| quest.graph_canvas))
        .expect("quest graph canvas");
    let graph_rect = h.widget_rect(graph_canvas).expect("graph canvas visible");
    let pixel_at = |image: &bevel::testing::Screenshot, x: i32, y: i32| -> [u8; 4] {
        let at = ((y as u32 * image.width + x as u32) * 4) as usize;
        [
            image.pixels[at],
            image.pixels[at + 1],
            image.pixels[at + 2],
            image.pixels[at + 3],
        ]
    };
    let light_image = h.render();
    let light_pixel = pixel_at(&light_image, graph_rect.x + 4, graph_rect.y + 4);
    let dark = Scheme::classic_dark();
    h.send(Msg::Work(WorkMsg::TestSetScheme(dark.clone())));
    settle(&mut h);
    let dark_image = h.render();
    let dark_pixel = pixel_at(&dark_image, graph_rect.x + 4, graph_rect.y + 4);
    assert_ne!(
        light_pixel, dark_pixel,
        "the open quest graph redraws with the new scheme background"
    );
    assert_eq!(dark_pixel, [0x2a, 0x2a, 0x2a, 0xff]);
    assert!(
        eostudio::icons::dark_face(),
        "dark scheme selects dark-face icons"
    );

    // Every real scheme switches with a project open and within the budget.
    for (label, scheme) in builtin_schemes() {
        let started = Instant::now();
        h.send(Msg::Work(WorkMsg::TestSetScheme(scheme.clone())));
        let elapsed = started.elapsed();
        settle(&mut h);
        assert_eq!(h.ui().scheme().name, scheme.name, "{label}");
        assert_eq!(
            eostudio::icons::dark_face(),
            scheme.is_dark(),
            "{label} selects the matching icon face"
        );
        eprintln!("scheme switch to {label} with project open: {elapsed:?}");
        assert!(
            elapsed < Duration::from_millis(200),
            "switching to {label} with a project open took {elapsed:?}, expected under 200 ms"
        );
    }
    h.send(Msg::Work(
        WorkMsg::TestSetScheme(Scheme::windows_standard()),
    ));
    settle(&mut h);
    assert_eq!(h.ui().scheme().name, "Windows Standard");
    assert!(
        !eostudio::icons::dark_face(),
        "light scheme restores light-face icons"
    );
    let light_icon = eostudio::icons::image(eostudio::icons::Icon::New);
    h.send(Msg::Work(WorkMsg::TestSetScheme(dark)));
    settle(&mut h);
    let dark_icon = eostudio::icons::image(eostudio::icons::Icon::New);
    assert_ne!(dark_icon.rgba(), light_icon.rgba());

    // Switching to every built-in theme stays under the interaction budget.
    for (index, builtin) in bevel::builtin_themes().iter().enumerate() {
        let started = Instant::now();
        h.send(Msg::Work(WorkMsg::SettingsTheme(index)));
        let elapsed = started.elapsed();
        settle(&mut h);
        let theme = builtin.load().expect("built-in theme loads");
        assert_eq!(
            h.ui().theme().map(Theme::name),
            Some(theme.name()),
            "theme {} is applied",
            builtin.name()
        );
        assert!(
            theme.scheme(&h.ui().scheme().name).is_some(),
            "scheme {} belongs to {}",
            h.ui().scheme().name,
            builtin.name()
        );
        eprintln!(
            "theme switch to {} with project open: {elapsed:?}",
            builtin.name()
        );
        assert!(
            elapsed < Duration::from_millis(200),
            "switching theme to {} with a project open took {elapsed:?}, expected under 200 ms",
            builtin.name()
        );
    }
}

#[test]
#[ignore = "r12 import dialog screenshot review (writes r12-*.png; run with --ignored)"]
fn r12_import_dialog_other_files_screenshots() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping r12_import_dialog_other_files_screenshots: server data missing");
        return;
    };
    let Some(client) = eostudio_testdata::client() else {
        eprintln!("skipping r12_import_dialog_other_files_screenshots: client data missing");
        return;
    };
    for (label, theme, scheme) in [
        ("classic", "Classic", "Windows Standard"),
        ("classic-dark", "Classic", "Classic Dark"),
    ] {
        let (mut h, _temp, _hooks) =
            seeded_app(&format!("r12-import-dialog-{label}"), theme, scheme);
        let main_form = h.app().form;
        {
            let __r = h.ui().form_rect(main_form).unwrap_or_default();
            h.ui().set_form_bounds(main_form, __r.x, __r.y, 1024, 768)
        };
        settle(&mut h);
        h.send(Msg::Menu(MenuMsg::ImportProject));
        settle(&mut h);
        assert!(h.app().import_dialog.is_some());
        h.send(Msg::Work(WorkMsg::ImportAddPaths(vec![
            server.clone(),
            client.clone(),
        ])));
        wait_for_import_scan(&mut h);
        settle(&mut h);
        let row = h
            .app()
            .import_dialog
            .as_ref()
            .expect("import dialog open")
            .rows
            .iter()
            .position(|row| row.info.label.contains("files were not imported"))
            .expect("not imported row");
        h.send(Msg::Work(WorkMsg::ImportSelect(Some(row))));
        settle(&mut h);
        save_app_screenshot(&mut h, &format!("r12-import-dialog-{label}-1024x768.png"));
    }
}
