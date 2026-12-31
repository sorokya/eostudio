//! Application icon checks: About layout in every theme and review screenshots.

use super::harness::*;

use bevel::{FormId, ImageView, Rect};

fn settle(h: &mut Harness<App>) {
    h.paint();
    h.paint();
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
    {
        let __r = h.ui().form_rect(form).unwrap_or_default();
        h.ui()
            .set_form_bounds(form, __r.x, __r.y, width as i32 - 16, height as i32 - 16)
    };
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

fn le16(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn le32(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

#[test]
fn ico_holds_16_24_32_48_256_and_matches_the_pngs() {
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
    let ico = fs::read(assets.join("eostudio.ico")).expect("read eostudio.ico");
    assert!(ico.len() >= 6, "ICO directory header");
    assert_eq!(le16(&ico, 0), 0, "ICO reserved field");
    assert_eq!(le16(&ico, 2), 1, "ICO type is icon");
    assert_eq!(le16(&ico, 4), 5, "ICO holds five pictures");

    let expected = [16u32, 24, 32, 48, 256];
    for (index, size) in expected.into_iter().enumerate() {
        let entry = 6 + index * 16;
        let width = if ico[entry] == 0 {
            256
        } else {
            u32::from(ico[entry])
        };
        let height = if ico[entry + 1] == 0 {
            256
        } else {
            u32::from(ico[entry + 1])
        };
        assert_eq!(
            (width, height),
            (size, size),
            "ICO entry {index} is {size}px"
        );
        assert_eq!(ico[entry + 2], 0, "{size}px color count");
        assert_eq!(ico[entry + 3], 0, "{size}px reserved byte");
        assert_eq!(le16(&ico, entry + 4), 1, "{size}px planes");
        assert_eq!(le16(&ico, entry + 6), 32, "{size}px is 32 bpp");
        let length = le32(&ico, entry + 8) as usize;
        let image_at = le32(&ico, entry + 12) as usize;
        assert!(
            image_at
                .checked_add(length)
                .is_some_and(|end| end <= ico.len()),
            "{size}px picture lies inside the ICO"
        );
        let embedded = &ico[image_at..image_at + length];
        let png = fs::read(assets.join(format!("eostudio-{size}.png")))
            .unwrap_or_else(|error| panic!("read eostudio-{size}.png: {error}"));
        let image = bevel::Image::from_png(&png)
            .unwrap_or_else(|error| panic!("decode eostudio-{size}.png: {error}"));
        assert_eq!(
            (image.width(), image.height()),
            (size, size),
            "eostudio-{size}.png has the {size}px size"
        );

        if size == 256 {
            assert!(
                embedded.starts_with(b"\x89PNG\r\n\x1a\n"),
                "the 256px ICO entry is a PNG"
            );
            assert_eq!(embedded, png.as_slice(), "the 256px ICO entry is the PNG");
            continue;
        }

        assert!(length >= 40, "{size}px BMP header");
        assert_eq!(le32(embedded, 0), 40, "{size}px BITMAPINFOHEADER size");
        assert_eq!(le32(embedded, 4), size, "{size}px BMP width");
        assert_eq!(le32(embedded, 8), size * 2, "{size}px BMP height (XOR+AND)");
        assert_eq!(le16(embedded, 12), 1, "{size}px BMP planes");
        assert_eq!(le16(embedded, 14), 32, "{size}px BMP bit count");
        assert_eq!(le32(embedded, 16), 0, "{size}px BMP compression is BI_RGB");

        let stride = size.div_ceil(32) * 4;
        let pixels_at = 40usize;
        let mask_at = pixels_at + (size * size * 4) as usize;
        assert_eq!(
            length,
            mask_at + (stride * size) as usize,
            "{size}px BMP has color and AND-mask rows"
        );
        let rgba = image.rgba();
        for y in 0..size {
            let row = size - 1 - y;
            for x in 0..size {
                let pixel = (y * size + x) as usize * 4;
                let at = pixels_at + ((row * size + x) as usize) * 4;
                let bmp = [
                    embedded[at + 2],
                    embedded[at + 1],
                    embedded[at],
                    embedded[at + 3],
                ];
                assert_eq!(
                    bmp,
                    rgba[pixel..pixel + 4],
                    "{size}px pixel ({x}, {y}) matches the PNG"
                );
                let mask_byte = mask_at + (row * stride + x / 8) as usize;
                let transparent = (embedded[mask_byte] >> (7 - (x % 8))) & 1;
                assert_eq!(
                    transparent == 1,
                    rgba[pixel + 3] == 0,
                    "{size}px AND-mask pixel ({x}, {y}) follows transparency"
                );
            }
        }
    }
}

#[test]
fn dist_share_tree_matches_the_icon_assets() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let assets = root.join("assets");
    let share = root.join("share");
    let desktop = fs::read(share.join("applications/eostudio.desktop"))
        .expect("share/applications/eostudio.desktop is readable");
    let source = fs::read(assets.join("eostudio.desktop")).expect("assets/eostudio.desktop");
    assert_eq!(desktop, source, "the dist desktop entry matches the asset");
    for size in [16u32, 24, 32, 48, 64, 128, 256] {
        let copied = fs::read(
            share
                .join("icons/hicolor")
                .join(format!("{size}x{size}"))
                .join("apps/eostudio.png"),
        )
        .unwrap_or_else(|error| panic!("read {size}px share icon: {error}"));
        let source = fs::read(assets.join(format!("eostudio-{size}.png")))
            .unwrap_or_else(|error| panic!("read {size}px asset icon: {error}"));
        assert_eq!(copied, source, "{size}px share icon matches the asset");
    }
}
