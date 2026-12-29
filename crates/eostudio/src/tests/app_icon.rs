//! Application icon checks: About layout in every theme and review screenshots.

use super::harness::*;

use bevel::{FormId, ImageView, Rect};

fn settle(h: &mut Harness<App>) {
    let _ = h.render();
    let _ = h.render();
}

/// The open About dialog, found by its own form caption.
fn about_form(h: &mut Harness<App>) -> Option<FormId> {
    let main = h.app().form;
    h.widgets::<Button<Msg>>().into_iter().find_map(|button| {
        let form = h.ui().form_of(button)?;
        (form != main && h.ui().form_caption(form) == Some("About EO Studio")).then_some(form)
    })
}

fn start_app(label: &str, width: u32, height: u32) -> (Harness<App>, TempDir, TestHooks) {
    let temp = TempDir::new(label);
    let config = temp.path.join("config");
    fs::create_dir_all(&config).expect("create config directory");
    let hooks = TestHooks::set(Some(config), None);
    let mut h = Harness::<App>::new(width, height).expect("a GPU adapter");
    let form = h.app().form;
    h.ui()
        .set_form_size(form, width as i32 - 16, height as i32 - 16);
    settle(&mut h);
    (h, temp, hooks)
}

fn apply_theme(h: &mut Harness<App>, theme: &str, scheme: &str) {
    let applied = crate::appearance::apply(h.ui(), theme, scheme, None);
    assert_eq!(applied.theme, theme, "theme {theme} is available");
    assert_eq!(applied.scheme, scheme, "scheme {scheme} is available");
    crate::appearance::sync_icons(h.ui().scheme());
    settle(h);
}

#[test]
fn app_id_matches_desktop_entry_and_icon() {
    assert_eq!(
        <App as bevel::Application>::app_id(),
        Some("eostudio"),
        "the window's desktop id stays eostudio"
    );
    let desktop =
        fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/eostudio.desktop"))
            .expect("the packaged desktop entry is readable");
    for line in ["Exec=eostudio", "Icon=eostudio", "StartupWMClass=eostudio"] {
        assert!(
            desktop.lines().any(|candidate| candidate.trim() == line),
            "assets/eostudio.desktop has {line}: {desktop}"
        );
    }
}

/// About shows the 64 px picture and keeps every child inside the client area, without
/// overlaps, in every built-in theme and color scheme.
#[test]
fn about_dialog_shows_64px_icon_and_fits_every_theme() {
    let (mut h, _temp, _hooks) = start_app("app-icon-about-layout", 1024, 768);
    let expected_icon = crate::art::app_icon_64();
    let mut checked = 0;
    for builtin in bevel::builtin_themes() {
        let theme = builtin.load().expect("a built-in theme loads");
        let schemes: Vec<String> = theme.schemes().map(|scheme| scheme.name.clone()).collect();
        for scheme in schemes {
            apply_theme(&mut h, builtin.name(), &scheme);
            h.send(Msg::Help(HelpMsg::About));
            settle(&mut h);
            let form = about_form(&mut h)
                .unwrap_or_else(|| panic!("{}/{}: About opens", builtin.name(), scheme));
            let label = format!("{}/{}", builtin.name(), scheme);
            let client = h
                .form_client_rect(form)
                .unwrap_or_else(|| panic!("{label}: About has a client rect"));
            let children = h.ui().form_child_rects(form);
            assert!(!children.is_empty(), "{label}: About has visible children");
            for (name, rect) in &children {
                assert!(
                    rect.x >= 0
                        && rect.y >= 0
                        && rect.right() <= client.width
                        && rect.bottom() <= client.height,
                    "{label}: {name:?} {rect:?} is outside the {}x{} client",
                    client.width,
                    client.height
                );
            }
            for (index, (name, rect)) in children.iter().enumerate() {
                for (other_name, other) in children.iter().skip(index + 1) {
                    let overlap_w = rect.right().min(other.right()) - rect.x.max(other.x);
                    let overlap_h = rect.bottom().min(other.bottom()) - rect.y.max(other.y);
                    assert!(
                        overlap_w <= 0 || overlap_h <= 0,
                        "{label}: {name:?} {rect:?} overlaps {other_name:?} {other:?}"
                    );
                }
            }
            let lowest = children
                .iter()
                .map(|(_, rect)| rect.bottom())
                .max()
                .unwrap_or(0);
            let gap = client.height - lowest;
            assert!(
                (8..=16).contains(&gap),
                "{label}: the lowest About control has {gap} px below it, expected 8..=16"
            );

            let views: Vec<_> = h
                .widgets::<ImageView>()
                .into_iter()
                .filter(|view| h.ui().form_of(*view) == Some(form))
                .collect();
            assert_eq!(views.len(), 1, "{label}: About has one picture view");
            let image = h.ui()[views[0]]
                .image()
                .unwrap_or_else(|| panic!("{label}: About shows a picture"));
            assert_eq!(
                (image.width(), image.height()),
                (64, 64),
                "{label}: About shows the 64 px application picture"
            );
            assert_eq!(
                image.rgba(),
                expected_icon.rgba(),
                "{label}: About shows the 64 px application icon unchanged"
            );
            let rect = h.widget_rect(views[0]).expect("About icon visible");
            let client_rect = h.form_client_rect(form).expect("About client");
            let local = Rect::new(
                rect.x - client_rect.x,
                rect.y - client_rect.y,
                rect.width,
                rect.height,
            );
            assert_eq!(
                (local.width, local.height),
                (64, 64),
                "{label}: the About picture is drawn at its own size, not stretched"
            );

            h.press_key(InputKey::Escape, Modifiers::NONE);
            settle(&mut h);
            assert!(about_form(&mut h).is_none(), "{label}: Escape closes About");
            checked += 1;
        }
    }
    assert!(
        checked >= 4,
        "checked every built-in theme/scheme combination ({checked})"
    );
}

#[test]
#[ignore = "app icon review screenshots (run with --ignored)"]
fn app_icon_review_screenshots() {
    for (name, theme, scheme) in [
        ("classic", "Classic", "Windows Standard"),
        ("xp", "XP", "Luna Blue"),
        ("vista", "Vista", "Aero Basic"),
        ("luna-dark", "XP", "Luna Dark"),
    ] {
        let (mut h, _temp, _hooks) = start_app(&format!("app-icon-titlebar-{name}"), 1024, 768);
        apply_theme(&mut h, theme, scheme);
        save_app_screenshot(&mut h, &format!("app-icon-main-{name}.png"));
    }
    for (name, theme, scheme) in [
        ("classic", "Classic", "Windows Standard"),
        ("luna-dark", "XP", "Luna Dark"),
    ] {
        let (mut h, _temp, _hooks) = start_app(&format!("app-icon-about-{name}"), 1024, 768);
        apply_theme(&mut h, theme, scheme);
        maximize_main_form(&mut h);
        settle(&mut h);
        h.send(Msg::Help(HelpMsg::About));
        settle(&mut h);
        save_app_screenshot(&mut h, &format!("app-icon-about-{name}-1024x768.png"));
    }
}
