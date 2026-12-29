//! Ignored pixel comparison against the real client recordings.
//!
//! `cargo test -p eostudio-cli --test gui_pixels -- --ignored --nocapture`
//! compares our painted screens with twelve captures from
//! `target/gui-reference/` and prints the share of different pixels outside
//! text and the map view. The recordings contain game data and are not in the
//! repository, so the test skips when they or the test data are missing.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use eostudio_core::gui::builtin;
use eostudio_core::gui::eval::{DrawItem, DrawKind, GuiState, evaluate};
use eostudio_egf::bitmap::{Rgba8Image, decode_dib};
use eostudio_egf::png::decode_png;
use eostudio_egf::read_egf;
use eostudio_formats::edf::decode_file;
use eostudio_render::gui::{GuiFonts, paint};
use eostudio_render::types::{BitmapRef, BitmapSource, Rgba8};
use serde_json::Value;

const SANS_FONT: &[u8] = include_bytes!("../../../../bevel/assets/fonts/wine-ms-sans-serif.bvf");
const ARIAL_FONT: &[u8] = include_bytes!("../../../../bevel/assets/fonts/bevel-ui-sans.bvf");

const CAPTURES: [(&str, &str, &str); 12] = [
    ("intro-logo.json", "intro", "logo"),
    ("main-menu-normal.json", "main menu", "normal"),
    ("create-account-filled.json", "create account", "filled"),
    ("login-plain-filled.json", "login", "plain-filled"),
    (
        "login-account-grid-filled.json",
        "login",
        "account-grid-filled",
    ),
    ("login-password-grid.json", "login", "password-grid"),
    (
        "password-reset-account.json",
        "password reset",
        "step-1-account",
    ),
    ("signup-code-entry.json", "sign-up code", "entry"),
    (
        "character-select-3.json",
        "character select",
        "3-characters",
    ),
    ("create-character.json", "create character", "default"),
    ("change-password.json", "change password", "default"),
    ("menu-message-plain.json", "menu message box", "plain"),
];

fn our_screen_for(reference_screen: &str, state: &str) -> Option<&'static str> {
    match reference_screen {
        "intro" => Some("intro"),
        "main menu" => Some("main-menu"),
        "credits" => Some("credits"),
        "create account" => Some("create-account"),
        "login" => {
            if state.starts_with("account-grid-") {
                Some("account-name-grid")
            } else if state.starts_with("password-grid") {
                Some("password-grid")
            } else {
                Some("login")
            }
        }
        "password reset" => Some("password-reset"),
        "sign-up code" => Some("signup-code"),
        "character select" => Some("character-select"),
        "create character" => Some("create-character"),
        "change password" => Some("change-password"),
        "menu message box" => Some("menu-message-box"),
        "menu text window" => Some("menu-text-window"),
        "loading" => Some("menu-loading"),
        "window shop" => Some("shop"),
        "window crafter" => Some("crafter"),
        "window learn" => Some("learn"),
        "window bank" => Some("bank"),
        "window chest" => Some("chest"),
        "window locker" => Some("locker"),
        "window trade" => Some("trade"),
        "window paperdoll" => Some("paperdoll"),
        "window barber" => Some("barber"),
        "window jukebox" => Some("jukebox"),
        "window musician" => Some("musician"),
        "window stat" => Some("stat"),
        "window hotkeys" => Some("hotkeys"),
        "player popup menu" => Some("player-menu"),
        "amount box" => Some("amount-box"),
        "input box" => Some("input-box"),
        "input form" => Some("input-form"),
        "message box small" => Some("message-box"),
        "message box large" => Some("large-message-box"),
        _ => None,
    }
}

struct GfxStore {
    dir: PathBuf,
    files: RefCell<HashMap<u32, Option<eostudio_egf::EgfContents>>>,
    bitmaps: RefCell<HashMap<BitmapRef, Option<Arc<Rgba8>>>>,
}

impl GfxStore {
    fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            files: RefCell::new(HashMap::new()),
            bitmaps: RefCell::new(HashMap::new()),
        }
    }

    fn load(&self, r: BitmapRef) -> Option<Arc<Rgba8>> {
        if let Some(found) = self.bitmaps.borrow().get(&r) {
            return found.clone();
        }
        let number = u32::from(r.gfx);
        let decoded = {
            let mut files = self.files.borrow_mut();
            let contents = files.entry(number).or_insert_with(|| {
                let path = self.dir.join(format!("gfx{number:03}.egf"));
                fs::read(path).ok().and_then(|bytes| read_egf(&bytes).ok())
            });
            contents
                .as_ref()
                .and_then(|contents| contents.bitmaps.iter().find(|(id, _)| *id == r.id))
                .and_then(|(_, dib)| decode_dib(dib).ok())
                .map(|(image, _)| {
                    Arc::new(Rgba8 {
                        width: image.width,
                        height: image.height,
                        pixels: image.pixels,
                    })
                })
        };
        self.bitmaps.borrow_mut().insert(r, decoded.clone());
        decoded
    }
}

impl BitmapSource for GfxStore {
    fn size(&self, r: BitmapRef) -> Option<(u32, u32)> {
        let image = self.load(r)?;
        Some((image.width, image.height))
    }

    fn pixels(&self, r: BitmapRef) -> Option<Arc<Rgba8>> {
        self.load(r)
    }
}

fn load_texts(gfx_dir: &Path, data: &eostudio_core::gui::GuiData) -> BTreeMap<String, String> {
    let Some(client_dir) = gfx_dir.parent() else {
        return BTreeMap::new();
    };
    let path = client_dir.join("data/dat006.edf");
    let Ok(bytes) = fs::read(&path) else {
        return BTreeMap::new();
    };
    let Ok(file) = decode_file("dat006.edf", &bytes) else {
        return BTreeMap::new();
    };
    let mut texts = BTreeMap::new();
    for text in data.texts.values() {
        if text.table == 6
            && text.line > 0
            && let Some(value) = file.lines.get((text.line - 1) as usize)
        {
            texts.insert(text.key.clone(), value.clone());
        }
    }
    texts
}

fn mark_rect(mask: &mut [bool], rect: [i32; 4], width: i32, height: i32) {
    let x0 = rect[0].max(0);
    let y0 = rect[1].max(0);
    let x1 = (rect[0] + rect[2]).min(width);
    let y1 = (rect[1] + rect[3]).min(height);
    for y in y0..y1 {
        for x in x0..x1 {
            mask[(y * width + x) as usize] = true;
        }
    }
}

fn mask_from_records(records: &[Value], width: i32, height: i32) -> Vec<bool> {
    let mut mask = vec![false; (width * height) as usize];
    for record in records {
        let kind = record.get("kind").and_then(Value::as_str).unwrap_or("");
        let map_scene = record
            .get("map_scene")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let masked = map_scene || kind == "text";
        if !masked {
            continue;
        }
        let x = record.get("x").and_then(Value::as_i64).unwrap_or(0) as i32;
        let y = record.get("y").and_then(Value::as_i64).unwrap_or(0) as i32;
        let w = record.get("w").and_then(Value::as_i64).unwrap_or(0) as i32;
        let h = record.get("h").and_then(Value::as_i64).unwrap_or(0) as i32;
        if w > 0 && h > 0 {
            mark_rect(&mut mask, [x, y, w, h], width, height);
        }
    }
    mask
}

fn mask_model_text(items: &[DrawItem], width: i32, height: i32, mask: &mut [bool]) {
    for item in items {
        if let DrawKind::Text(text) = &item.kind {
            // Mask a generous band around the text line so small font
            // metric differences do not count as drawing errors.
            let x = text.x - 2;
            let y = text.y - 1;
            mark_rect(
                mask,
                [
                    x,
                    y,
                    text.width.max(8) + 4,
                    text.height.max(text.size + 4) + 2,
                ],
                width,
                height,
            );
        }
    }
    let _ = height;
}

#[test]
#[ignore = "pixel comparison against the real client recordings"]
fn pixel_comparison_with_real_recordings_for_twelve_screens() {
    let Some(testdata) = eostudio_testdata::path() else {
        println!("skipping GUI pixel comparison: test data is missing");
        return;
    };
    let gfx_dir = testdata.join("client-0.3.29k/gfx");
    if !gfx_dir.is_dir() {
        println!("skipping GUI pixel comparison: client-0.3.29k gfx is missing");
        return;
    }
    let reference_dir = std::env::var_os("EOSTUDIO_GUI_REFERENCE")
        .map(PathBuf::from)
        .filter(|path| path.is_dir())
        .or_else(|| {
            testdata
                .parent()
                .map(|parent| parent.join("gui-reference"))
                .filter(|path| path.is_dir())
        });
    let Some(reference_dir) = reference_dir else {
        println!("skipping GUI pixel comparison: target/gui-reference is missing");
        return;
    };

    let data = builtin().clone();
    let texts = load_texts(&gfx_dir, &data);
    let fonts = GuiFonts::new(SANS_FONT, ARIAL_FONT).expect("fonts load");
    let source = GfxStore::new(gfx_dir);
    let mut shares = Vec::new();
    let mut failures = Vec::new();
    for (file, ref_screen, state_name) in CAPTURES {
        let Some(screen_key) = our_screen_for(ref_screen, state_name) else {
            failures.push(format!("{file}: no matching screen"));
            continue;
        };
        let Some(screen) = data.screens.get(screen_key) else {
            failures.push(format!("{file}: screen `{screen_key}` missing"));
            continue;
        };
        let Some(preview) = screen
            .previews
            .iter()
            .find(|preview| preview.name == state_name)
        else {
            failures.push(format!(
                "{file}: preview `{screen_key}/{state_name}` missing"
            ));
            continue;
        };
        let records_bytes = fs::read(reference_dir.join(file)).expect("read capture records");
        let records: Vec<Value> =
            serde_json::from_slice(&records_bytes).expect("parse capture records");
        let png_bytes = fs::read(reference_dir.join(file.replace(".json", ".png")))
            .expect("read capture image");
        let reference: Rgba8Image = decode_png(&png_bytes).expect("decode reference PNG");
        if reference.width != 640 || reference.height != 480 {
            failures.push(format!("{file}: unexpected reference size"));
            continue;
        }
        let mut state = GuiState::for_preview(&data, screen_key, preview);
        state.texts = texts.clone();
        let items = evaluate(&data, &state);
        let painted = paint(&items, 640, 480, &source, &fonts);
        let mut mask = mask_from_records(&records, 640, 480);
        mask_model_text(&items, 640, 480, &mut mask);
        let mut total = 0usize;
        let mut different = 0usize;
        for y in 0..480i32 {
            for x in 0..640i32 {
                if mask[(y * 640 + x) as usize] {
                    continue;
                }
                total += 1;
                let at = (y as usize * 640 + x as usize) * 4;
                let a = &reference.pixels[at..at + 3];
                let b = &painted.pixels[at..at + 3];
                if a != b {
                    different += 1;
                }
            }
        }
        let share = if total == 0 {
            0.0
        } else {
            different as f64 / total as f64
        };
        println!(
            "{file}: {different} of {total} unmasked pixels differ ({:.2}%)",
            share * 100.0
        );
        shares.push(share);
        if share > 0.08 {
            failures.push(format!(
                "{file}: {:.2}% of pixels outside text and the map view differ",
                share * 100.0
            ));
        }
    }
    assert_eq!(shares.len(), 12, "all twelve captures were compared");
    let average = shares.iter().sum::<f64>() / shares.len() as f64;
    println!(
        "average difference outside text and the map view: {:.2}%",
        average * 100.0
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
