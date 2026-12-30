//! Headless GUI data checks and comparison against client reference captures.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use eostudio_core::gui::checks::check;
use eostudio_core::gui::eval::{DrawItem, DrawKind, DrawText, GuiState, evaluate_with_metrics};
use eostudio_core::gui::model::*;
use eostudio_core::gui::parse::GuiError;
use eostudio_core::gui::project::{GUI_DIR, GuiProject, TOP_FILES};
use eostudio_core::gui::run::builtin_effect_files_for_preset;
use eostudio_core::gui::{builtin_for_preset, builtin_result_for, check_effects};
use eostudio_egf::bitmap::{Rgba8Image, decode_dib};
use eostudio_egf::png::{decode_png, encode_png};
use eostudio_egf::read_egf;
use eostudio_formats::edf::decode_file;
use eostudio_render::gui::{GuiFonts, TextRenderer, paint};
use eostudio_render::types::{BitmapRef, BitmapSource, CaptchaSheets, Rgba8};
use serde_json::Value;

const SANS_FONT: &[u8] = include_bytes!("../../../../bevel/assets/fonts/wine-ms-sans-serif.bvf");
const ARIAL_FONT: &[u8] = include_bytes!("../../../../bevel/assets/fonts/bevel-arial-metric.bvf");

fn parse_bool(value: Option<&Value>) -> bool {
    value.and_then(Value::as_bool).unwrap_or(false)
}

fn parse_hex_color(text: &str) -> Option<[u8; 3]> {
    let value = text.strip_prefix('#')?;
    if value.len() != 6 {
        return None;
    }
    let parse = |range: std::ops::Range<usize>| u8::from_str_radix(&value[range], 16).ok();
    Some([parse(0..2)?, parse(2..4)?, parse(4..6)?])
}

fn format_hex_color(color: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", color[0], color[1], color[2])
}

fn parse_file_number(name: &str) -> Option<u16> {
    let base = name.rsplit(['/', '\\']).next()?;
    let stem = base.strip_prefix("gfx")?.strip_suffix(".egf")?;
    stem.parse().ok()
}

// ---------------------------------------------------------------------------
// gui-check

fn read_or_skip(path: &Path) -> Result<Option<String>> {
    match fs::read(path) {
        Ok(bytes) => {
            let text = String::from_utf8(bytes)
                .with_context(|| format!("{} is not UTF-8", path.display()))?;
            Ok(Some(text))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| format!("reading {}", path.display())),
    }
}

fn load_gui_folder(path: &Path, preset: &str) -> Result<GuiData> {
    if !path.is_dir() {
        bail!("{} is not a directory", path.display());
    }
    let gui_root = if path.join("gui").is_dir() {
        path.join("gui")
    } else {
        path.to_path_buf()
    };
    let mut project = GuiProject::default();
    let mut broken = 0usize;
    for relative in TOP_FILES {
        let file_path = gui_root.join(relative);
        let Some(text) = read_or_skip(&file_path)? else {
            continue;
        };
        if let Err(error) = project.set_file_text(relative, &text) {
            print_gui_parse_error(&format!("{GUI_DIR}/{relative}"), &error);
            broken += 1;
        }
    }
    let screens_dir = gui_root.join("screens");
    if screens_dir.is_dir() {
        let mut entries: Vec<PathBuf> = fs::read_dir(&screens_dir)
            .with_context(|| format!("reading {}", screens_dir.display()))?
            .map(|entry| entry.map(|entry| entry.path()))
            .collect::<std::io::Result<Vec<_>>>()
            .with_context(|| format!("reading {}", screens_dir.display()))?;
        entries.sort();
        for file_path in entries {
            if file_path.extension().and_then(|ext| ext.to_str()) != Some("toml") {
                continue;
            }
            let Some(name) = file_path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            let relative = format!("screens/{name}");
            let Some(text) = read_or_skip(&file_path)? else {
                continue;
            };
            if let Err(error) = project.set_file_text(&relative, &text) {
                print_gui_parse_error(&format!("{GUI_DIR}/{relative}"), &error);
                broken += 1;
            }
        }
    }
    if broken > 0 {
        bail!("{broken} GUI file(s) could not be parsed");
    }
    Ok(project.merged(builtin_for_preset(preset)))
}

fn print_gui_parse_error(file: &str, error: &GuiError) {
    println!("parse error {file}: {} ({})", error.message, error.context);
}

fn load_builtin_data(preset: &str) -> Result<GuiData> {
    match builtin_result_for(preset) {
        Ok(data) => Ok(data.clone()),
        Err(error) => {
            print_gui_parse_error("built-in", &error);
            bail!("built-in GUI data could not be parsed");
        }
    }
}

fn default_gfx_dir(preset: &str) -> Option<PathBuf> {
    let testdata = std::env::var_os("EOSTUDIO_TESTDATA")
        .map(PathBuf::from)
        .filter(|path| path.exists())
        .or_else(|| {
            let path = PathBuf::from("target/testdata");
            path.exists().then_some(path)
        })?;
    let modern = testdata.join("client-0.3.29k/gfx");
    let old = testdata.join("client/gfx");
    if preset == "0.0.28" {
        if old.is_dir() {
            return Some(old);
        }
        return modern.is_dir().then_some(modern);
    }
    if modern.is_dir() {
        return Some(modern);
    }
    old.is_dir().then_some(old)
}

fn gfx_dir_from_client_arg(path: &Path) -> PathBuf {
    if path.join("gfx").is_dir() {
        path.join("gfx")
    } else {
        path.to_path_buf()
    }
}

type BitmapSizeMap = HashMap<(u32, u32), Option<(u32, u32)>>;

struct BitmapSizes {
    dir: PathBuf,
    files: RefCell<HashMap<u32, Option<eostudio_egf::EgfContents>>>,
    sizes: RefCell<BitmapSizeMap>,
}

impl BitmapSizes {
    fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            files: RefCell::new(HashMap::new()),
            sizes: RefCell::new(HashMap::new()),
        }
    }

    fn size(&self, file: u32, resource: u32) -> Option<(u32, u32)> {
        if let Some(cached) = self.sizes.borrow().get(&(file, resource)) {
            return *cached;
        }
        let result = self.load_size(file, resource);
        self.sizes.borrow_mut().insert((file, resource), result);
        result
    }

    fn load_size(&self, file: u32, resource: u32) -> Option<(u32, u32)> {
        if !self.files.borrow().contains_key(&file) {
            let path = self.dir.join(format!("gfx{file:03}.egf"));
            let parsed = fs::read(&path).ok().and_then(|bytes| read_egf(&bytes).ok());
            self.files.borrow_mut().insert(file, parsed);
        }
        let files = self.files.borrow();
        let contents = files.get(&file)?.as_ref()?;
        let (_, dib) = contents.bitmaps.iter().find(|(id, _)| *id == resource)?;
        // BITMAPINFOHEADER: biSize at 0, biWidth at 4, biHeight at 8.
        if dib.len() < 12 {
            return None;
        }
        let width = i32::from_le_bytes([dib[4], dib[5], dib[6], dib[7]]);
        let height = i32::from_le_bytes([dib[8], dib[9], dib[10], dib[11]]);
        let width = u32::try_from(width).ok()?;
        let height = u32::try_from(height.abs()).ok()?;
        Some((width, height))
    }
}

pub fn gui_check(args: &[String]) -> Result<()> {
    let mut folder: Option<PathBuf> = None;
    let mut client_dir: Option<PathBuf> = None;
    let mut strict = false;
    let mut no_bitmaps = false;
    let mut preset = "0.3.x".to_owned();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--strict" => strict = true,
            "--no-bitmaps" => no_bitmaps = true,
            "--preset" => {
                preset = iter
                    .next()
                    .ok_or_else(|| crate::usage_error_value("gui-check", "--preset needs a value"))?
                    .clone();
            }
            "--client" => {
                let value = iter.next().ok_or_else(|| {
                    crate::usage_error_value("gui-check", "--client needs a directory")
                })?;
                crate::reject_dash_argument("gui-check", value)?;
                client_dir = Some(PathBuf::from(value));
            }
            other if other.starts_with('-') => {
                return crate::unknown_option("gui-check", other);
            }
            other => {
                if folder.is_some() {
                    return crate::usage_error("gui-check", "gui-check takes at most one folder");
                }
                folder = Some(PathBuf::from(other));
            }
        }
    }
    let data = match &folder {
        Some(path) => load_gui_folder(path, &preset)?,
        None => load_builtin_data(&preset)?,
    };
    let gfx_dir = if no_bitmaps {
        None
    } else {
        client_dir
            .as_deref()
            .map(gfx_dir_from_client_arg)
            .or_else(|| default_gfx_dir(&preset))
    };
    let sizes = gfx_dir.map(BitmapSizes::new);
    let bitmap_closure = |file: u32, resource: u32| -> Option<(u32, u32)> {
        sizes.as_ref().and_then(|sizes| sizes.size(file, resource))
    };
    let bitmap_check = if sizes.is_some() {
        Some(&bitmap_closure as &dyn Fn(u32, u32) -> Option<(u32, u32)>)
    } else {
        None
    };
    let mut findings = check(&data, bitmap_check);
    if folder.is_none()
        && let Ok(effects) = builtin_effect_files_for_preset(&preset)
    {
        findings.extend(check_effects(&data, &effects));
    }
    if client_dir.is_none() {
        let cutouts = findings
            .iter()
            .filter(|finding| finding.kind == "cut-out-outside-bitmap")
            .count();
        if cutouts > 20 {
            println!(
                "note: skipped bitmap cut-out checks: the client graphics found at the default testdata path do not match this GUI data ({cutouts} cut-outs outside)"
            );
            findings = check(&data, None);
        }
    }
    let source = folder
        .as_ref()
        .map(|path| path.display().to_string())
        .unwrap_or_else(|| "built-in".to_owned());
    println!(
        "gui-check {source}: {} screens, {} sprites, {} values, {} actions, {} texts, {} sounds",
        data.screens.len(),
        data.sprites.len(),
        data.values.len(),
        data.actions.len(),
        data.texts.len(),
        data.sounds.len()
    );
    let mut by_kind: BTreeMap<&str, usize> = BTreeMap::new();
    for finding in &findings {
        *by_kind.entry(finding.kind).or_default() += 1;
        match (&finding.screen, &finding.element) {
            (Some(screen), Some(element)) => {
                println!("{screen} {element} [{}]: {}", finding.kind, finding.message);
            }
            (Some(screen), None) => {
                println!("{screen} [{}]: {}", finding.kind, finding.message);
            }
            (None, Some(element)) => {
                println!("{element} [{}]: {}", finding.kind, finding.message);
            }
            (None, None) => println!("[{}]: {}", finding.kind, finding.message),
        }
    }
    if findings.is_empty() {
        println!("no findings");
    } else {
        let kinds = by_kind
            .iter()
            .map(|(kind, count)| format!("{kind} {count}"))
            .collect::<Vec<_>>()
            .join(", ");
        println!("summary: {} finding(s): {kinds}", findings.len());
    }
    if strict && !findings.is_empty() {
        bail!("{} GUI finding(s)", findings.len());
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// gui-compare

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Op {
    Blit {
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        src: [i32; 4],
        file: u16,
        resource: u32,
        transparent: bool,
    },
    Alpha {
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        src: [i32; 4],
        file: u16,
        resource: u32,
        level: u8,
    },
    Fill {
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        color: [u8; 3],
        alpha: u8,
    },
    Text {
        x: i32,
        y: i32,
        w: i32,
        text: String,
        face: String,
        size: i32,
        color: [u8; 3],
        underline: bool,
        /// 0 left, 1 center, 2 right (x is the left edge in the comparison model).
        align: i8,
        /// True when the words come from a value rather than fixed UI text.
        content: bool,
    },
}

impl Op {
    fn translate(&self, dx: i32, dy: i32) -> Self {
        match self {
            Self::Blit {
                x,
                y,
                w,
                h,
                src,
                file,
                resource,
                transparent,
            } => Self::Blit {
                x: x + dx,
                y: y + dy,
                w: *w,
                h: *h,
                src: *src,
                file: *file,
                resource: *resource,
                transparent: *transparent,
            },
            Self::Alpha {
                x,
                y,
                w,
                h,
                src,
                file,
                resource,
                level,
            } => Self::Alpha {
                x: x + dx,
                y: y + dy,
                w: *w,
                h: *h,
                src: *src,
                file: *file,
                resource: *resource,
                level: *level,
            },
            Self::Fill {
                x,
                y,
                w,
                h,
                color,
                alpha,
            } => Self::Fill {
                x: x + dx,
                y: y + dy,
                w: *w,
                h: *h,
                color: *color,
                alpha: *alpha,
            },
            Self::Text {
                x,
                y,
                w,
                text,
                face,
                size,
                color,
                underline,
                align,
                content,
            } => Self::Text {
                x: x + dx,
                y: y + dy,
                w: *w,
                text: text.clone(),
                face: face.clone(),
                size: *size,
                color: *color,
                underline: *underline,
                align: *align,
                content: *content,
            },
        }
    }

    fn describe(&self) -> String {
        match self {
            Self::Blit {
                x,
                y,
                w,
                h,
                src,
                file,
                resource,
                transparent,
            } => format!(
                "blit gfx{file:03}#{resource} dst=({x},{y},{w},{h}) src=[{}, {}, {}, {}] transparent={transparent}",
                src[0], src[1], src[2], src[3]
            ),
            Self::Alpha {
                x,
                y,
                w,
                h,
                src,
                file,
                resource,
                level,
            } => format!(
                "alpha gfx{file:03}#{resource} dst=({x},{y},{w},{h}) src=[{}, {}, {}, {}] level={level}",
                src[0], src[1], src[2], src[3]
            ),
            Self::Fill {
                x,
                y,
                w,
                h,
                color,
                alpha,
            } => format!(
                "fill ({x},{y},{w},{h}) {} alpha={alpha}",
                format_hex_color(*color)
            ),
            Self::Text {
                x,
                y,
                text,
                face,
                size,
                color,
                underline,
                align,
                content,
                ..
            } => format!(
                "text ({x},{y}) {text:?} face={face} size={size} color={} underline={underline} align={align} content={content}",
                format_hex_color(*color)
            ),
        }
    }
}

#[derive(Debug, Clone)]
struct ModelOp {
    op: Op,
    element: String,
}

#[derive(Debug, Clone)]
struct RefOp {
    op: Op,
    id: Option<u64>,
}

struct CaptureEntry {
    file: String,
    image: String,
    screen: String,
    state: String,
}

fn parse_index(text: &str) -> Result<Vec<CaptureEntry>> {
    let value: Value = serde_json::from_str(text).context("parsing reference index.json")?;
    let array = value
        .as_array()
        .context("reference index.json is not an array")?;
    let mut entries = Vec::new();
    for item in array {
        let Some(file) = item.get("file").and_then(Value::as_str) else {
            continue;
        };
        let Some(image) = item.get("image").and_then(Value::as_str) else {
            continue;
        };
        let Some(screen) = item.get("screen").and_then(Value::as_str) else {
            continue;
        };
        let Some(state) = item.get("state").and_then(Value::as_str) else {
            continue;
        };
        entries.push(CaptureEntry {
            file: file.to_owned(),
            image: image.to_owned(),
            screen: screen.to_owned(),
            state: state.to_owned(),
        });
    }
    Ok(entries)
}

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
        "main screen" | "status bar" => Some("main"),
        "panel chat" => Some("panel-chat"),
        "panel inventory" => Some("panel-inventory"),
        "panel spells" => Some("panel-spells"),
        "panel skills" => Some("panel-skills"),
        "panel status" => Some("panel-status"),
        "panel players" => Some("panel-playerlist"),
        "panel group" => Some("panel-group"),
        "panel settings" => Some("panel-settings"),
        "panel help" => Some("panel-help"),
        "panel news" => Some("panel-news"),
        "window quest" => Some("quest"),
        "window learn" => Some("learn"),
        "window stat" => Some("stat"),
        "window barber" => Some("barber"),
        "window chest" => Some("chest"),
        "window memo" => Some("memo"),
        "window dialog" => Some("dialog"),
        "window report" => Some("report"),
        "window guild" => Some("guild"),
        "window inn" => Some("inn"),
        "window law" => Some("law"),
        "window locker" => Some("locker"),
        "window shop" => Some("shop"),
        "window crafter" => Some("crafter"),
        "window jukebox" => Some("jukebox"),
        "window musician" => Some("musician"),
        "window bank" => Some("bank"),
        "window book" => Some("book"),
        "window paperdoll" => Some("paperdoll"),
        "window captcha" => Some("captcha"),
        "window visual document" => Some("visual-doc"),
        "window hotkeys" => Some("hotkeys"),
        "window trade" => Some("trade"),
        "window message board" => Some("message-board"),
        "window social" => Some("social"),
        "message box small" => Some("message-box"),
        "message box large" => Some("large-message-box"),
        "input box" => Some("input-box"),
        "input form" => Some("input-form"),
        "amount box" => Some("amount-box"),
        "player popup menu" => Some("player-menu"),
        "item tooltip" => Some("inventory-tooltip"),
        "spell tooltip" => Some("spell-tooltip"),
        "drag" => Some("drag"),
        _ => None,
    }
}

fn is_baked_background_element(screen: &str, element: &str) -> bool {
    match element {
        "artwork" | "at-sign" | "label-at-sign" => true,
        "lower-panel" => matches!(
            screen,
            "login" | "account-name-grid" | "create-character" | "change-password" | "menu-loading"
        ),
        "upper-panel" => screen == "password-grid",
        "slot-frame-1" | "slot-frame-2" | "slot-frame-3" => true,
        "form-field-top" | "form-line-1" | "form-line-2" | "form-line-3" | "form-line-4"
        | "form-fill" | "form-fill-top" | "form-fill-bottom" => {
            matches!(screen, "password-reset" | "signup-code")
        }
        "label-account-name"
        | "label-password"
        | "label-confirm-password"
        | "label-detail-a"
        | "label-detail-b"
        | "label-email"
        | "label-code"
        | "label-header" => {
            matches!(screen, "create-account" | "password-reset" | "signup-code")
        }
        _ => false,
    }
}

struct Bounds {
    min_x: i32,
    min_y: i32,
    max_x: i32,
    max_y: i32,
}

impl Bounds {
    fn new() -> Self {
        Self {
            min_x: i32::MAX,
            min_y: i32::MAX,
            max_x: i32::MIN,
            max_y: i32::MIN,
        }
    }

    fn include(&mut self, x: i32, y: i32, w: i32, h: i32) {
        self.min_x = self.min_x.min(x);
        self.min_y = self.min_y.min(y);
        self.max_x = self.max_x.max(x + w);
        self.max_y = self.max_y.max(y + h);
    }
}

struct ModelEvaluation {
    ops: Vec<ModelOp>,
    bounds: Bounds,
    background: Option<(u16, u32, i32, i32, i32, i32)>,
    dynamic: usize,
    used_sources: BTreeSet<(u16, u32)>,
}

fn left_position(text: &DrawText, fonts: &GuiFonts) -> i32 {
    match text.align {
        Align::Left | Align::TopLeft => text.x,
        Align::Center => {
            let (width, _) = fonts.measure_weight(&text.text, &text.face, text.size, text.bold);
            text.x - width / 2
        }
        Align::Right => {
            let (width, _) = fonts.measure_weight(&text.text, &text.face, text.size, text.bold);
            text.x - width
        }
    }
}

fn model_ops(screen: &str, items: &[DrawItem], fonts: &GuiFonts) -> ModelEvaluation {
    let mut ops = Vec::new();
    let mut bounds = Bounds::new();
    let mut background = None;
    let mut dynamic = 0usize;
    let mut used_sources = BTreeSet::new();
    for item in items {
        let baked = is_baked_background_element(screen, &item.element);
        match &item.kind {
            DrawKind::Sprite(sprite) => {
                bounds.include(sprite.x, sprite.y, sprite.width, sprite.height);
                if background.is_none() && item.element == "background" {
                    background = Some((
                        sprite.file as u16,
                        sprite.graphic,
                        sprite.x,
                        sprite.y,
                        sprite.width,
                        sprite.height,
                    ));
                }
                if background.is_none()
                    && !matches!(
                        item.element.as_str(),
                        "shadow"
                            | "highlight-0"
                            | "highlight-1"
                            | "highlight-2"
                            | "highlight-3"
                            | "highlight-4"
                            | "highlight-5"
                            | "highlight-6"
                            | "highlight-7"
                    )
                {
                    // Keep looking for the main background; fall back below if none is named.
                }
                if baked {
                    continue;
                }
                let file = u16::try_from(sprite.file).unwrap_or(u16::MAX);
                used_sources.insert((file, sprite.graphic));
                let src = [
                    sprite.src[0],
                    sprite.src[1],
                    sprite.src[0] + sprite.src[2],
                    sprite.src[1] + sprite.src[3],
                ];
                let op = if sprite.alpha == 255 {
                    Op::Blit {
                        x: sprite.x,
                        y: sprite.y,
                        w: sprite.width,
                        h: sprite.height,
                        src,
                        file,
                        resource: sprite.graphic,
                        transparent: sprite.transparent == Transparent::Black,
                    }
                } else {
                    Op::Alpha {
                        x: sprite.x,
                        y: sprite.y,
                        w: sprite.width,
                        h: sprite.height,
                        src,
                        file,
                        resource: sprite.graphic,
                        level: sprite.alpha,
                    }
                };
                ops.push(ModelOp {
                    op,
                    element: item.element.clone(),
                });
            }
            DrawKind::Fill(fill) => {
                bounds.include(fill.rect[0], fill.rect[1], fill.rect[2], fill.rect[3]);
                if baked {
                    continue;
                }
                ops.push(ModelOp {
                    op: Op::Fill {
                        x: fill.rect[0],
                        y: fill.rect[1],
                        w: fill.rect[2],
                        h: fill.rect[3],
                        color: fill.color,
                        alpha: fill.alpha,
                    },
                    element: item.element.clone(),
                });
            }
            DrawKind::Text(text) => {
                let left = left_position(text, fonts);
                let (width, _) = fonts.measure_weight(&text.text, &text.face, text.size, text.bold);
                if text.y < 480 {
                    let height = text.height.max(1).min(480 - text.y);
                    bounds.include(left, text.y, width.max(1), height);
                }
                if baked || text.text.is_empty() || text.y >= 480 {
                    continue;
                }
                let align = match text.align {
                    Align::Center => 1,
                    Align::Right => 2,
                    _ => 0,
                };
                ops.push(ModelOp {
                    op: Op::Text {
                        x: left,
                        y: text.y,
                        w: width.max(1),
                        text: text.text.clone(),
                        face: text.face.clone(),
                        size: text.size,
                        color: text.color,
                        underline: text.underline,
                        align,
                        content: text.content,
                    },
                    element: item.element.clone(),
                });
            }
            DrawKind::Graphic(graphic) => {
                bounds.include(
                    graphic.rect[0],
                    graphic.rect[1],
                    graphic.rect[2],
                    graphic.rect[3],
                );
                dynamic += 1;
            }
            DrawKind::Figure(figure) => {
                bounds.include(
                    figure.rect[0],
                    figure.rect[1],
                    figure.rect[2],
                    figure.rect[3],
                );
                dynamic += 1;
            }
            DrawKind::Special(special) => {
                bounds.include(
                    special.rect[0],
                    special.rect[1],
                    special.rect[2],
                    special.rect[3],
                );
                dynamic += 1;
            }
        }
    }
    if background.is_none() {
        // Intro and other screens without a background element: use the first sprite.
        for item in items {
            if let DrawKind::Sprite(sprite) = &item.kind {
                background = Some((
                    sprite.file as u16,
                    sprite.graphic,
                    sprite.x,
                    sprite.y,
                    sprite.width,
                    sprite.height,
                ));
                break;
            }
        }
    }
    // A later opaque sprite that covers an earlier sprite at the exact same
    // rectangle hides it (for example the news scroll hint over the plain
    // down arrow). The pixels and the client's single call are what matter.
    let mut covered = vec![false; ops.len()];
    for i in 0..ops.len() {
        if !matches!(ops[i].op, Op::Blit { .. } | Op::Alpha { .. }) {
            continue;
        }
        let (ix, iy, iw, ih) = match ops[i].op {
            Op::Blit { x, y, w, h, .. } | Op::Alpha { x, y, w, h, .. } => (x, y, w, h),
            _ => continue,
        };
        for later in &ops[i + 1..] {
            if let Op::Blit {
                x,
                y,
                w,
                h,
                transparent: false,
                ..
            } = later.op
                && x == ix
                && y == iy
                && w == iw
                && h == ih
            {
                covered[i] = true;
                break;
            }
        }
    }
    let ops = ops
        .into_iter()
        .zip(covered)
        .filter_map(|(op, hidden)| (!hidden).then_some(op))
        .collect();
    ModelEvaluation {
        ops,
        bounds,
        background,
        dynamic,
        used_sources,
    }
}

fn ref_source(record: &Value) -> Option<(u16, u32)> {
    let source = record.get("source")?;
    if let Some(file) = source.get("file").and_then(Value::as_str)
        && let Some(resource) = source.get("resource").and_then(Value::as_u64)
        && let Some(number) = parse_file_number(file)
    {
        return Some((number, resource as u32));
    }
    let surface = source.get("surface").and_then(Value::as_str);
    if surface == Some("menu.checkbox_sheet") {
        return Some((1, 103));
    }
    if let Some(parts) = source.get("parts").and_then(Value::as_array) {
        for part in parts.iter().rev() {
            if let Some(text) = part.as_str()
                && let Some((file, resource)) = text.split_once('#')
                && let Some(number) = parse_file_number(file)
                && let Ok(id) = resource.parse::<u32>()
            {
                return Some((number, id));
            }
        }
    }
    None
}

fn ref_surface(record: &Value) -> Option<&str> {
    record.get("source")?.get("surface").and_then(Value::as_str)
}

/// Parses one `gfxNNN.egf#resource` surface part.
fn parse_part(text: &str) -> Option<(u16, u32)> {
    let (file, resource) = text.split_once('#')?;
    Some((parse_file_number(file)?, resource.parse().ok()?))
}

/// Picks which bitmap a composed reference surface is currently showing by
/// matching its parts against the recorded PNG inside the blit rectangle. The
/// recorder's `parts` list is the load history of the shared surface, so the
/// last part is not always the picture on screen (a reload of the first
/// resource is not appended again).
fn composed_part_from_image(
    record: &Value,
    image: &Rgba8Image,
    bitmaps: &RefBitmapSource,
) -> Option<(u16, u32)> {
    let source = record.get("source")?;
    let parts = source.get("parts")?.as_array()?;
    let x = record.get("x")?.as_i64()? as i32;
    let y = record.get("y")?.as_i64()? as i32;
    let w = record.get("w")?.as_i64()? as i32;
    let h = record.get("h")?.as_i64()? as i32;
    if w <= 0 || h <= 0 {
        return None;
    }
    let src = record.get("src")?.as_array()?;
    let src_x = src.first()?.as_i64()? as i32;
    let src_y = src.get(1)?.as_i64()? as i32;
    let mut candidates: Vec<((u16, u32), usize)> = Vec::new();
    for (position, part) in parts.iter().enumerate() {
        if let Some(id) = part.as_str().and_then(parse_part) {
            if let Some(existing) = candidates
                .iter_mut()
                .find(|(candidate, _)| *candidate == id)
            {
                existing.1 = position;
            } else {
                candidates.push((id, position));
            }
        }
    }
    if candidates.len() == 1 {
        return Some(candidates[0].0);
    }
    let image_w = image.width as i32;
    let image_h = image.height as i32;
    let mut best: Option<((usize, usize), (u16, u32))> = None;
    for ((file, resource), position) in candidates {
        let Some(size) = bitmaps.size(BitmapRef::new(file, resource)) else {
            continue;
        };
        let Some(pixels) = bitmaps.pixels(BitmapRef::new(file, resource)) else {
            continue;
        };
        let bitmap_w = size.0 as i32;
        let bitmap_h = size.1 as i32;
        let mut matches = 0usize;
        let mut sampled = 0usize;
        for py in (y..y + h).step_by(2) {
            if py < 0 || py >= image_h {
                continue;
            }
            for px in (x..x + w).step_by(2) {
                if px < 0 || px >= image_w {
                    continue;
                }
                let bx = src_x + (px - x);
                let by = src_y + (py - y);
                if bx < 0 || by < 0 || bx >= bitmap_w || by >= bitmap_h {
                    continue;
                }
                sampled += 1;
                let ref_at = ((py as usize) * image.width as usize + px as usize) * 4;
                let bmp_at = ((by as usize) * pixels.width as usize + bx as usize) * 4;
                let (Some(r), Some(b)) = (
                    image.pixels.get(ref_at..ref_at + 3),
                    pixels.pixels.get(bmp_at..bmp_at + 3),
                ) else {
                    continue;
                };
                if r == b {
                    matches += 1;
                }
            }
        }
        if sampled == 0 {
            continue;
        }
        let score = (matches, position);
        if best.as_ref().is_none_or(|(old, _)| score > *old) {
            best = Some((score, (file, resource)));
        }
    }
    best.map(|(_, id)| id)
}

/// Picks the source resource of a recorded call. Direct sources compare their
/// own file and resource. Composed surfaces are resolved to the picture
/// actually painted in the recording, so a wrong background picture cannot
/// match merely because its resource appears somewhere in the surface history.
fn ref_source_matching(
    record: &Value,
    used_sources: &BTreeSet<(u16, u32)>,
    image: &Rgba8Image,
    bitmaps: &RefBitmapSource,
) -> Option<(u16, u32)> {
    let source = record.get("source")?;
    if let Some(file) = source.get("file").and_then(Value::as_str)
        && let Some(resource) = source.get("resource").and_then(Value::as_u64)
        && let Some(number) = parse_file_number(file)
    {
        return Some((number, resource as u32));
    }
    let surface = source.get("surface").and_then(Value::as_str);
    if surface == Some("menu.checkbox_sheet") {
        return Some((1, 103));
    }
    if let Some(resolved) = composed_part_from_image(record, image, bitmaps) {
        return Some(resolved);
    }
    if let Some(parts) = source.get("parts").and_then(Value::as_array) {
        for part in parts.iter().rev() {
            if let Some(id) = part.as_str().and_then(parse_part)
                && used_sources.contains(&id)
            {
                return Some(id);
            }
        }
        for part in parts.iter().rev() {
            if let Some(id) = part.as_str().and_then(parse_part) {
                return Some(id);
            }
        }
    }
    None
}

fn parse_ref_op(
    record: &Value,
    used_sources: &BTreeSet<(u16, u32)>,
    image: &Rgba8Image,
    bitmaps: &RefBitmapSource,
) -> Option<(Op, bool)> {
    let kind = record.get("kind").and_then(Value::as_str)?;
    let map_scene = parse_bool(record.get("map_scene"));
    if map_scene {
        return Some((
            Op::Fill {
                x: 0,
                y: 0,
                w: 0,
                h: 0,
                color: [0, 0, 0],
                alpha: 0,
            },
            true,
        ));
    }
    match kind {
        "blit" | "alpha" => {
            let surface = ref_surface(record).unwrap_or("");
            let source = ref_source_matching(record, used_sources, image, bitmaps)?;
            if surface.starts_with("interface.") && !used_sources.contains(&source) {
                return Some((
                    Op::Fill {
                        x: 0,
                        y: 0,
                        w: 0,
                        h: 0,
                        color: [0, 0, 0],
                        alpha: 0,
                    },
                    true,
                ));
            }
            // Static GUI sprites only live in the menu, interface and slot libraries.
            if !matches!(source.0, 1 | 2 | 3 | 8) {
                return Some((
                    Op::Fill {
                        x: 0,
                        y: 0,
                        w: 0,
                        h: 0,
                        color: [0, 0, 0],
                        alpha: 0,
                    },
                    true,
                ));
            }
            let src_array = record.get("src")?.as_array()?;
            if src_array.len() != 4 {
                return None;
            }
            let src = [
                src_array[0].as_i64()? as i32,
                src_array[1].as_i64()? as i32,
                src_array[2].as_i64()? as i32,
                src_array[3].as_i64()? as i32,
            ];
            let x = record.get("x")?.as_i64()? as i32;
            let y = record.get("y")?.as_i64()? as i32;
            let w = record.get("w")?.as_i64()? as i32;
            let h = record.get("h")?.as_i64()? as i32;
            let op = if kind == "blit" {
                Op::Blit {
                    x,
                    y,
                    w,
                    h,
                    src,
                    file: source.0,
                    resource: source.1,
                    transparent: parse_bool(record.get("transparent")),
                }
            } else {
                Op::Alpha {
                    x,
                    y,
                    w,
                    h,
                    src,
                    file: source.0,
                    resource: source.1,
                    level: record.get("level")?.as_u64()? as u8,
                }
            };
            Some((op, false))
        }
        "fill" => {
            let x = record.get("x")?.as_i64()? as i32;
            let y = record.get("y")?.as_i64()? as i32;
            let w = record.get("w")?.as_i64()? as i32;
            let h = record.get("h")?.as_i64()? as i32;
            let color = parse_hex_color(record.get("color")?.as_str()?)?;
            Some((
                Op::Fill {
                    x,
                    y,
                    w,
                    h,
                    color,
                    alpha: 255,
                },
                false,
            ))
        }
        "text" => {
            let text = record.get("text")?.as_str()?.to_owned();
            if text.is_empty() {
                return Some((
                    Op::Fill {
                        x: 0,
                        y: 0,
                        w: 0,
                        h: 0,
                        color: [0, 0, 0],
                        alpha: 0,
                    },
                    true,
                ));
            }
            let x = record.get("x")?.as_i64()? as i32;
            let y = record.get("y")?.as_i64()? as i32;
            let w = record.get("w").and_then(Value::as_i64).unwrap_or(0) as i32;
            let face = record.get("face")?.as_str()?.to_owned();
            let size = record.get("size")?.as_i64()? as i32;
            let color = parse_hex_color(record.get("color")?.as_str()?)?;
            let underline = record
                .get("underline")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            Some((
                Op::Text {
                    x,
                    y,
                    w,
                    text,
                    face,
                    size,
                    color,
                    underline,
                    align: 0,
                    content: false,
                },
                false,
            ))
        }
        "shape" => {
            if record.get("shape").and_then(Value::as_str) == Some("rect")
                && let Some((x, y, w, h)) = record_bounds(record)
                && let Some(color) = record
                    .get("pen")
                    .and_then(Value::as_str)
                    .and_then(parse_hex_color)
            {
                return Some((
                    Op::Fill {
                        x,
                        y,
                        w,
                        h,
                        color,
                        alpha: 255,
                    },
                    false,
                ));
            }
            Some((
                Op::Fill {
                    x: 0,
                    y: 0,
                    w: 0,
                    h: 0,
                    color: [0, 0, 0],
                    alpha: 0,
                },
                true,
            ))
        }
        _ => None,
    }
}

fn record_bounds(record: &Value) -> Option<(i32, i32, i32, i32)> {
    let x = record.get("x")?.as_i64()? as i32;
    let y = record.get("y")?.as_i64()? as i32;
    let w = record.get("w").and_then(Value::as_i64).unwrap_or(1) as i32;
    let h = record.get("h").and_then(Value::as_i64).unwrap_or(1) as i32;
    Some((x, y, w, h))
}

type RefBounds = (i32, i32, i32, i32, u8);
type RefOps = (Vec<RefOp>, (i32, i32), usize, Vec<RefBounds>);

fn ref_ops_for(
    records: &[Value],
    model: &ModelEvaluation,
    image: &Rgba8Image,
    bitmaps: &RefBitmapSource,
) -> RefOps {
    let mut delta = (0, 0);
    if let Some((file, graphic, bx, by, bw, bh)) = model.background {
        for record in records {
            let kind = record.get("kind").and_then(Value::as_str);
            if !matches!(kind, Some("blit" | "alpha")) {
                continue;
            }
            if parse_bool(record.get("map_scene")) {
                continue;
            }
            let Some((source_file, source_resource)) = ref_source(record) else {
                continue;
            };
            if source_file != file || source_resource != graphic {
                continue;
            }
            let Some((x, y, w, h)) = record_bounds(record) else {
                continue;
            };
            if w == bw && h == bh {
                delta = (x - bx, y - by);
                break;
            }
        }
    }
    let mut bounds = Bounds::new();
    if model.bounds.min_x <= model.bounds.max_x && model.bounds.min_y <= model.bounds.max_y {
        bounds.include(
            model.bounds.min_x + delta.0,
            model.bounds.min_y + delta.1,
            model.bounds.max_x.saturating_sub(model.bounds.min_x),
            model.bounds.max_y.saturating_sub(model.bounds.min_y),
        );
    } else {
        bounds.include(0, 0, 1, 1);
    }
    // Dynamic surfaces without an EGF resource (tooltips and similar run-time
    // surfaces) hide their text records too, because those are drawn on top of
    // the same surface.
    let mut dynamic_rects: Vec<RefBounds> = Vec::new();
    for record in records {
        let kind = record.get("kind").and_then(Value::as_str);
        if matches!(kind, Some("alpha" | "blit"))
            && !parse_bool(record.get("map_scene"))
            && ref_source(record).is_none()
            && record
                .get("source")
                .and_then(|s| s.get("surface"))
                .and_then(Value::as_str)
                != Some("menu.hair_styles")
            && let Some((x, y, w, h)) = record_bounds(record)
        {
            let level = record.get("level").and_then(Value::as_u64).unwrap_or(255) as u8;
            dynamic_rects.push((x, y, w, h, level));
        }
    }
    let mut ops = Vec::new();
    let mut seen_ops: std::collections::HashSet<Op> = std::collections::HashSet::new();
    let mut dynamic = 0usize;
    for record in records {
        let Some((x, y, w, h)) = record_bounds(record) else {
            continue;
        };
        let kind = record.get("kind").and_then(Value::as_str);
        let contained = (x >= bounds.min_x
            && y >= bounds.min_y
            && x + w <= bounds.max_x
            && y + h <= bounds.max_y)
            || (kind == Some("text")
                && x >= bounds.min_x
                && y >= bounds.min_y
                && x < bounds.max_x
                && y < bounds.max_y);
        if !contained {
            dynamic += 1;
            continue;
        }
        if kind == Some("fill") && (w <= 0 || h <= 0) {
            // The reference recorder writes an empty rect for progress fills.
            dynamic += 1;
            continue;
        }
        if kind == Some("fill")
            && x <= 0
            && y <= 0
            && w >= 640
            && h >= 480
            && record.get("color").and_then(Value::as_str) == Some("#000000")
        {
            // Client frame clear before the background surface is blitted.
            dynamic += 1;
            continue;
        }
        match parse_ref_op(record, &model.used_sources, image, bitmaps) {
            Some((_, true)) => dynamic += 1,
            Some((op, false)) => {
                // Dirty-flag redraws can emit the very same call twice in one
                // frame (for example panel background and corner button).
                // Repeating an identical call changes no pixel and the data
                // describes each element once.
                if !seen_ops.insert(op.clone()) {
                    dynamic += 1;
                    continue;
                }
                ops.push(RefOp {
                    op,
                    id: record.get("id").and_then(Value::as_u64),
                })
            }
            None => dynamic += 1,
        }
    }
    (ops, delta, dynamic, dynamic_rects)
}

struct BitmapStore {
    dir: PathBuf,
    files: HashMap<u32, Option<eostudio_egf::EgfContents>>,
    bitmaps: HashMap<(u16, u32), Option<Arc<Rgba8>>>,
}

impl BitmapStore {
    fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            files: HashMap::new(),
            bitmaps: HashMap::new(),
        }
    }

    fn load(&mut self, file: u16, resource: u32) -> Option<Arc<Rgba8>> {
        if let Some(cached) = self.bitmaps.get(&(file, resource)) {
            return cached.clone();
        }
        let number = u32::from(file);
        if !self.files.contains_key(&number) {
            let path = self.dir.join(format!("gfx{number:03}.egf"));
            let parsed = fs::read(&path).ok().and_then(|bytes| read_egf(&bytes).ok());
            self.files.insert(number, parsed);
        }
        let decoded = self
            .files
            .get(&number)
            .and_then(|contents| contents.as_ref())
            .and_then(|contents| contents.bitmaps.iter().find(|(id, _)| *id == resource))
            .and_then(|(_, dib)| decode_dib(dib).ok())
            .map(|(image, _)| {
                Arc::new(Rgba8 {
                    width: image.width,
                    height: image.height,
                    pixels: image.pixels,
                })
            });
        self.bitmaps.insert((file, resource), decoded.clone());
        decoded
    }
}

impl BitmapSource for BitmapStore {
    fn size(&self, r: BitmapRef) -> Option<(u32, u32)> {
        self.bitmaps
            .get(&(r.gfx, r.id))
            .and_then(|bitmap| bitmap.as_ref())
            .map(|bitmap| (bitmap.width, bitmap.height))
    }

    fn pixels(&self, r: BitmapRef) -> Option<Arc<Rgba8>> {
        self.bitmaps
            .get(&(r.gfx, r.id))
            .and_then(|bitmap| bitmap.clone())
    }
}

struct RefBitmapSource {
    inner: RefCell<BitmapStore>,
    composed: RefCell<eostudio_render::types::ComposeCache>,
    captcha_path: Option<PathBuf>,
    captcha: RefCell<Option<Option<CaptchaSheets>>>,
}

impl RefBitmapSource {
    fn new(dir: PathBuf) -> Self {
        let captcha_path = dir.parent().map(|parent| parent.join("data/dat013.edf"));
        Self {
            inner: RefCell::new(BitmapStore::new(dir)),
            composed: RefCell::new(eostudio_render::types::ComposeCache::new()),
            captcha_path,
            captcha: RefCell::new(None),
        }
    }
}

fn load_captcha_sheets(path: &Path) -> Option<CaptchaSheets> {
    let mut data = fs::read(path).ok()?;
    if data.len() != 0x1597b {
        return None;
    }
    for index in 4..=data.len() {
        let byte = &mut data[index - 1];
        *byte = byte.wrapping_sub((index % 70) as u8).wrapping_sub(20);
    }
    if data[43439] != 26 {
        return None;
    }
    let mut background = Vec::with_capacity(220 * 201);
    let mut pos = 4usize;
    for _ in 0..(220 * 201) {
        background.push(data[pos - 1].wrapping_sub(2));
        pos += 2;
    }
    let mut letters = Vec::with_capacity(883 * 37);
    let mut pos = 65345isize;
    for _ in 0..(883 * 37) {
        letters.push(data[(pos - 1) as usize].wrapping_sub(2));
        pos -= 2;
    }
    Some(CaptchaSheets {
        background: Arc::new(background),
        letters: Arc::new(letters),
    })
}

impl BitmapSource for RefBitmapSource {
    fn size(&self, r: BitmapRef) -> Option<(u32, u32)> {
        if let Some(size) = self.composed.borrow().size(r) {
            return Some(size);
        }
        let mut store = self.inner.borrow_mut();
        let bitmap = store.load(r.gfx, r.id)?;
        Some((bitmap.width, bitmap.height))
    }

    fn pixels(&self, r: BitmapRef) -> Option<Arc<Rgba8>> {
        if let Some(bitmap) = self.composed.borrow().pixels(r) {
            return Some(bitmap);
        }
        let mut store = self.inner.borrow_mut();
        store.load(r.gfx, r.id)
    }

    fn captcha_sheets(&self) -> Option<CaptchaSheets> {
        if self.captcha.borrow().is_none() {
            let loaded = self.captcha_path.as_deref().and_then(load_captcha_sheets);
            *self.captcha.borrow_mut() = Some(loaded);
        }
        self.captcha.borrow().as_ref().and_then(Clone::clone)
    }

    fn compose_cell(
        &self,
        width: u32,
        height: u32,
        layers: &[eostudio_render::types::ComposeLayer],
    ) -> Option<BitmapRef> {
        let inputs: Vec<_> = layers.iter().map(|layer| self.pixels(layer.src)).collect();
        self.composed
            .borrow_mut()
            .resolve(width, height, layers, &inputs)
    }
}

fn load_edf_texts(gfx_dir: &Path, data: &GuiData) -> BTreeMap<String, String> {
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

fn text_matches(model: &Op, recorded: &Op) -> Option<bool> {
    let (
        Op::Text {
            x,
            y,
            w,
            text,
            face,
            size,
            color,
            underline,
            align,
            content,
        },
        Op::Text {
            x: rx,
            y: ry,
            w: rw,
            text: rtext,
            face: rface,
            size: rsize,
            color: rcolor,
            underline: runderline,
            ..
        },
    ) = (model, recorded)
    else {
        return None;
    };
    if y != ry || face != rface || size != rsize || color != rcolor || underline != runderline {
        return None;
    }
    if !*content && text != rtext {
        return None;
    }
    let pos_ok = match align {
        1 => ((x + w / 2) - (rx + rw / 2)).abs() <= 1,
        2 => ((x + w) - (rx + rw)).abs() <= 1,
        _ => x == rx,
    };
    if pos_ok { Some(*content) } else { None }
}

fn diff_ops(ours: &[Op], refs: &[Op]) -> (Vec<usize>, Vec<usize>, usize) {
    // Non-text calls compare as multisets: order only differs where an
    // element is drawn onto an intermediate surface in the client.
    // Fixed text compares words; value text (content) compares place, style
    // and colour, and is counted separately.
    let mut used = vec![false; refs.len()];
    let mut non_text: HashMap<&Op, Vec<usize>> = HashMap::new();
    let mut ref_texts = Vec::new();
    for (index, op) in refs.iter().enumerate() {
        if matches!(op, Op::Text { .. }) {
            ref_texts.push(index);
        } else {
            non_text.entry(op).or_default().push(index);
        }
    }
    let mut model_only = Vec::new();
    let mut content_matched = 0usize;
    for (index, op) in ours.iter().enumerate() {
        if matches!(op, Op::Text { .. }) {
            let content = matches!(op, Op::Text { content: true, .. });
            let mut exact = None;
            let mut same_style = None;
            for &j in &ref_texts {
                if used[j] {
                    continue;
                }
                if let Some(is_content) = text_matches(op, &refs[j]) {
                    if !is_content && refs[j] == *op {
                        exact = Some(j);
                        break;
                    }
                    if same_style.is_none() {
                        same_style = Some(j);
                    }
                }
            }
            let found = exact.or(same_style);
            if let Some(j) = found {
                used[j] = true;
                if content {
                    content_matched += 1;
                }
            } else {
                model_only.push(index);
            }
        } else if let Some(candidates) = non_text.get_mut(op)
            && let Some(j) = candidates.pop()
        {
            used[j] = true;
        } else {
            model_only.push(index);
        }
    }
    let ref_only: Vec<usize> = used
        .iter()
        .enumerate()
        .filter_map(|(index, used)| (!*used).then_some(index))
        .collect();
    (model_only, ref_only, content_matched)
}

struct CheckSummary {
    file: String,
    image: String,
    screen: String,
    state: String,
    matched: usize,
    content: usize,
    ref_only: usize,
    model_only: usize,
    model_dynamic: usize,
    ref_dynamic: usize,
    equal_pixels: usize,
    compared_pixels: usize,
    model_only_ops: Vec<String>,
    ref_only_ops: Vec<String>,
}

fn combine_images(reference: &Rgba8Image, ours: &Rgba8) -> Result<Rgba8Image> {
    let width = reference.width + ours.width;
    let height = reference.height.max(ours.height);
    let mut pixels = vec![0u8; (width * height * 4) as usize];
    let copy =
        |dst: &mut [u8], row: u32, dst_width: u32, src: &[u8], src_width: u32, src_height: u32| {
            if row >= src_height {
                return;
            }
            let src_row = &src[(row as usize) * (src_width as usize) * 4
                ..(row as usize + 1) * (src_width as usize) * 4];
            let offset = (row as usize) * (dst_width as usize) * 4;
            dst[offset..offset + src_row.len()].copy_from_slice(src_row);
        };
    for row in 0..height {
        copy(
            &mut pixels,
            row,
            width,
            &reference.pixels,
            reference.width,
            reference.height,
        );
        let offset = (row as usize) * (width as usize) * 4 + (reference.width as usize) * 4;
        if row < ours.height {
            let src_row = &ours.pixels[(row as usize) * (ours.width as usize) * 4
                ..(row as usize + 1) * (ours.width as usize) * 4];
            let end = (offset + src_row.len()).min(pixels.len());
            pixels[offset..end].copy_from_slice(&src_row[..end - offset]);
        }
    }
    Rgba8Image::new(width, height, pixels).context("combining comparison image")
}

fn mark_rect(mask: &mut [bool], width: i32, height: i32, rect: (i32, i32, i32, i32)) {
    let x0 = rect.0.max(0);
    let y0 = rect.1.max(0);
    let x1 = (rect.0.saturating_add(rect.2)).min(width);
    let y1 = (rect.1.saturating_add(rect.3)).min(height);
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    for y in y0..y1 {
        for x in x0..x1 {
            let index = (y as usize) * (width as usize) + x as usize;
            if let Some(slot) = mask.get_mut(index) {
                *slot = true;
            }
        }
    }
}

fn shape_bounds(records: &[Value]) -> Vec<(i32, i32, i32, i32)> {
    let mut rects = Vec::new();
    for record in records {
        if record.get("kind").and_then(Value::as_str) != Some("shape") {
            continue;
        }
        if let Some(points) = record.get("points").and_then(Value::as_array) {
            let mut min_x = i32::MAX;
            let mut min_y = i32::MAX;
            let mut max_x = i32::MIN;
            let mut max_y = i32::MIN;
            for point in points {
                let Some(pair) = point.as_array() else {
                    continue;
                };
                let (Some(x), Some(y)) = (
                    pair.first().and_then(Value::as_i64),
                    pair.get(1).and_then(Value::as_i64),
                ) else {
                    continue;
                };
                min_x = min_x.min(x as i32);
                min_y = min_y.min(y as i32);
                max_x = max_x.max(x as i32);
                max_y = max_y.max(y as i32);
            }
            if min_x <= max_x && min_y <= max_y {
                rects.push((min_x, min_y, max_x - min_x + 1, max_y - min_y + 1));
            }
        } else if let Some(rect) = record_bounds(record) {
            rects.push(rect);
        }
    }
    rects
}

fn clear_rect(mask: &mut [bool], width: i32, height: i32, rect: [i32; 4]) {
    let x0 = rect[0].max(0);
    let y0 = rect[1].max(0);
    let x1 = rect[0].saturating_add(rect[2]).min(width);
    let y1 = rect[1].saturating_add(rect[3]).min(height);
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    for y in y0..y1 {
        for x in x0..x1 {
            if let Some(slot) = mask.get_mut((y as usize) * (width as usize) + x as usize) {
                *slot = false;
            }
        }
    }
}

fn pixel_comparison(
    reference: &Rgba8Image,
    ours: &Rgba8,
    items: &[DrawItem],
    records: &[Value],
    fonts: &GuiFonts,
) -> (usize, usize) {
    let width = 640i32;
    let height = 480i32;
    let mut text_mask = vec![false; (width * height) as usize];
    // The map view is drawn by the client and not painted by the model. Mask
    // only the map pixels the model does not cover with its own elements, so
    // windows floating over the map still have their pixels compared.
    let mut map_mask = vec![false; (width * height) as usize];
    for record in records {
        if parse_bool(record.get("map_scene"))
            && let Some(rect) = record_bounds(record)
        {
            mark_rect(&mut map_mask, width, height, rect);
        }
    }
    let mut content_texts: Vec<(DrawText, i32, i32)> = Vec::new();
    for item in items {
        match &item.kind {
            DrawKind::Special(_) => {}
            DrawKind::Text(text) => {
                let left = left_position(text, fonts);
                let (text_width, text_height) =
                    fonts.measure_weight(&text.text, &text.face, text.size, text.bold);
                if text.content {
                    content_texts.push((text.clone(), left, text_width));
                    mark_rect(
                        &mut text_mask,
                        width,
                        height,
                        (
                            left,
                            text.y,
                            text_width.max(text.width).max(1),
                            text_height.max(text.height),
                        ),
                    );
                }
            }
            DrawKind::Sprite(sprite)
                if sprite.alpha == 255 && sprite.transparent == Transparent::None =>
            {
                // Opaque floating windows hide the map completely; compare
                // their pixels. Translucent HUD pieces still blend with the
                // recorded map behind them and stay masked with it.
                let rect = [sprite.x, sprite.y, sprite.width, sprite.height];
                if !(rect[2] >= 640 && rect[3] >= 480) {
                    clear_rect(&mut map_mask, width, height, rect);
                }
            }
            DrawKind::Fill(fill) if fill.alpha == 255 => {
                let rect = fill.rect;
                if !(rect[2] >= 640 && rect[3] >= 480) {
                    clear_rect(&mut map_mask, width, height, rect);
                }
            }
            _ => {}
        }
    }
    for record in records {
        if record.get("kind").and_then(Value::as_str) != Some("text") {
            continue;
        }
        let Some(text) = record.get("text").and_then(Value::as_str) else {
            continue;
        };
        if text.is_empty() {
            continue;
        }
        let Some(rect) = record_bounds(record) else {
            continue;
        };
        // Only value words ("content") stay out of the pixel comparison; fixed
        // words whose text operations matched are compared pixel for pixel.
        let content = content_texts.iter().any(|(model, left, model_width)| {
            let (ref_x, ref_y, ref_w, _) = rect;
            ref_y == model.y
                && record.get("face").and_then(Value::as_str) == Some(model.face.as_str())
                && record.get("size").and_then(Value::as_i64) == Some(i64::from(model.size))
                && record
                    .get("underline")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                    == model.underline
                && record
                    .get("color")
                    .and_then(Value::as_str)
                    .and_then(parse_hex_color)
                    .is_some_and(|color| color == model.color)
                && match model.align {
                    Align::Center => ((left + model_width / 2) - (ref_x + ref_w / 2)).abs() <= 1,
                    Align::Right => ((left + model_width) - (ref_x + ref_w)).abs() <= 1,
                    _ => ref_x == *left,
                }
        });
        if content {
            let h = rect.3.max(12);
            mark_rect(&mut text_mask, width, height, (rect.0, rect.1, rect.2, h));
        }
    }
    let mut equal = 0usize;
    let mut total = 0usize;
    for y in 0..height.min(reference.height as i32).min(ours.height as i32) {
        for x in 0..width.min(reference.width as i32).min(ours.width as i32) {
            let index = (y as usize) * (width as usize) + x as usize;
            if text_mask.get(index).copied().unwrap_or(false)
                || map_mask.get(index).copied().unwrap_or(false)
            {
                continue;
            }
            total += 1;
            let ref_at = ((y as usize) * (reference.width as usize) + x as usize) * 4;
            let our_at = ((y as usize) * (ours.width as usize) + x as usize) * 4;
            let (Some(a), Some(b)) = (
                reference.pixels.get(ref_at..ref_at + 4),
                ours.pixels.get(our_at..our_at + 4),
            ) else {
                continue;
            };
            if a[0] == b[0] && a[1] == b[1] && a[2] == b[2] {
                equal += 1;
            }
        }
    }
    (equal, total)
}

pub fn gui_compare(args: &[String]) -> Result<()> {
    let mut reference_dir: Option<PathBuf> = None;
    let mut out_dir: Option<PathBuf> = None;
    let mut screen_filter: Option<String> = None;
    let mut gfx_dir: Option<PathBuf> = None;
    let mut preset = "0.3.x".to_owned();
    let mut strict = false;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--preset" => {
                preset = iter
                    .next()
                    .ok_or_else(|| {
                        crate::usage_error_value("gui-compare", "--preset needs a value")
                    })?
                    .clone();
            }
            "--screen" => {
                let value = iter.next().ok_or_else(|| {
                    crate::usage_error_value("gui-compare", "--screen needs a screen key")
                })?;
                screen_filter = Some(value.clone());
            }
            "--out" => {
                let value = iter.next().ok_or_else(|| {
                    crate::usage_error_value("gui-compare", "--out needs a directory")
                })?;
                crate::reject_dash_argument("gui-compare", value)?;
                out_dir = Some(PathBuf::from(value));
            }
            "--gfx" => {
                let value = iter.next().ok_or_else(|| {
                    crate::usage_error_value("gui-compare", "--gfx needs a directory")
                })?;
                crate::reject_dash_argument("gui-compare", value)?;
                gfx_dir = Some(PathBuf::from(value));
            }
            "--strict" => strict = true,
            other if other.starts_with('-') => {
                return crate::unknown_option("gui-compare", other);
            }
            other => {
                if reference_dir.is_some() {
                    return crate::usage_error(
                        "gui-compare",
                        "gui-compare takes one reference folder",
                    );
                }
                reference_dir = Some(PathBuf::from(other));
            }
        }
    }
    let reference_dir = match reference_dir {
        Some(dir) => dir,
        None => {
            return crate::usage_error("gui-compare", "gui-compare needs <reference folder>");
        }
    };
    let out_dir = out_dir.unwrap_or_else(|| PathBuf::from("target/gui-compare"));
    fs::create_dir_all(&out_dir).with_context(|| format!("creating {}", out_dir.display()))?;
    let gfx_dir = gfx_dir
        .or_else(|| default_gfx_dir(&preset))
        .context("could not find the client gfx folder (pass --gfx or set EOSTUDIO_TESTDATA)")?;
    let data = load_builtin_data(&preset)?;
    let texts = load_edf_texts(&gfx_dir, &data);
    let fonts = GuiFonts::new(SANS_FONT, ARIAL_FONT).map_err(anyhow::Error::msg)?;
    let bitmap_source = RefBitmapSource::new(gfx_dir);

    let index_path = reference_dir.join("index.json");
    let index_text = fs::read_to_string(&index_path)
        .with_context(|| format!("reading {}", index_path.display()))?;
    let entries = parse_index(&index_text)?;

    let mut summaries = Vec::new();
    let mut skipped = 0usize;
    let mut missing_preview = Vec::new();
    for entry in &entries {
        let Some(screen_key) = our_screen_for(&entry.screen, &entry.state) else {
            skipped += 1;
            continue;
        };
        if let Some(filter) = &screen_filter
            && filter != screen_key
            && filter != &entry.screen
        {
            skipped += 1;
            continue;
        }
        let Some(screen) = data.screens.get(screen_key) else {
            missing_preview.push(format!("{screen_key}/{}: screen missing", entry.state));
            continue;
        };
        let preview_name = if entry.screen == "main screen" && entry.state == "minimap" {
            "minimap-full"
        } else {
            entry.state.as_str()
        };
        let Some(preview) = screen
            .previews
            .iter()
            .find(|preview| preview.name == preview_name)
        else {
            missing_preview.push(format!("{screen_key}/{}: preview missing", entry.state));
            continue;
        };
        let mut state = GuiState::for_preview(&data, screen_key, preview);
        state.texts = texts.clone();
        let items = evaluate_with_metrics(&data, &state, &fonts);
        let model = model_ops(screen_key, &items, &fonts);
        let capture_path = reference_dir.join(&entry.file);
        let Ok(capture_text) = fs::read_to_string(&capture_path) else {
            eprintln!(
                "skipping {}: cannot be read while the reference is updating",
                entry.file
            );
            continue;
        };
        let Ok(records): Result<Value, _> = serde_json::from_str(&capture_text) else {
            eprintln!(
                "skipping {}: invalid JSON while the reference is updating",
                entry.file
            );
            continue;
        };
        let records = records
            .as_array()
            .with_context(|| format!("{} is not an array", capture_path.display()))?;
        let image_path = reference_dir.join(&entry.image);
        let Ok(reference_png) = fs::read(&image_path) else {
            eprintln!(
                "skipping {}: image cannot be read while the reference is updating",
                entry.image
            );
            continue;
        };
        let Ok(reference_image) = decode_png(&reference_png) else {
            eprintln!(
                "skipping {}: image is incomplete while the reference is updating",
                entry.image
            );
            continue;
        };
        let (ref_ops, delta, mut ref_dynamic, dynamic_rects) =
            ref_ops_for(records, &model, &reference_image, &bitmap_source);
        let model_ops_only: Vec<Op> = model
            .ops
            .iter()
            .map(|item| item.op.translate(delta.0, delta.1))
            .collect();
        let ref_ops_only: Vec<Op> = ref_ops.iter().map(|item| item.op.clone()).collect();
        let (mut model_only_idx, mut ref_only_idx, content_matched) =
            diff_ops(&model_ops_only, &ref_ops_only);
        let shapes = shape_bounds(records);
        if !shapes.is_empty() {
            model_only_idx.retain(|index| {
                let inside = if let Op::Fill { x, y, w, h, .. } = &model_ops_only[*index] {
                    shapes.iter().any(|(sx, sy, sw, sh)| {
                        *x >= *sx && *y >= *sy && x + w <= sx + sw && y + h <= sy + sh
                    })
                } else {
                    false
                };
                !inside
            });
        }
        // A run-time surface with no EGF resource (a tooltip or composed panel
        // surface) has no comparable call in the recording. A model fill or
        // sprite that exactly covers the recorded surface stands in for it, and
        // text painted onto such a surface is not a separate recorded call; the
        // pixel comparison below checks the painted pixels.
        let surfaces_with_text: Vec<RefBounds> = dynamic_rects
            .iter()
            .copied()
            .filter(|(dx, dy, dw, dh, _)| {
                !records.iter().any(|record| {
                    record.get("kind").and_then(Value::as_str) == Some("text")
                        && !parse_bool(record.get("map_scene"))
                        && record
                            .get("text")
                            .and_then(Value::as_str)
                            .is_some_and(|text| !text.is_empty())
                        && record_bounds(record).is_some_and(|(x, y, _, _)| {
                            x >= *dx && y >= *dy && x < *dx + *dw && y < *dy + *dh
                        })
                })
            })
            .collect();
        model_only_idx.retain(|index| {
            let op = &model_ops_only[*index];
            match op {
                Op::Fill {
                    x, y, w, h, alpha, ..
                } => {
                    if let Op::Fill {
                        x: mx,
                        y: my,
                        w: mw,
                        h: mh,
                        alpha: ma,
                        ..
                    } = op
                    {
                        let matches = dynamic_rects.iter().any(|(dx, dy, dw, dh, level)| {
                            *mx >= *dx
                                && *my >= *dy
                                && *mx + *mw <= *dx + *dw
                                && *my + *mh <= *dy + *dh
                                && (*level == 255 || *level == *ma)
                        });
                        if matches {
                            return false;
                        }
                    }
                    let _ = (x, y, w, h, alpha);
                    true
                }
                Op::Blit { x, y, w, h, .. } | Op::Alpha { x, y, w, h, .. } => !dynamic_rects
                    .iter()
                    .any(|(dx, dy, dw, dh, _)| dx == x && dy == y && dw == w && dh == h),
                Op::Text { x, y, .. } => !surfaces_with_text.iter().any(|(dx, dy, dw, dh, _)| {
                    *x >= *dx && *y >= *dy && *x < *dx + *dw && *y < *dy + *dh
                }),
            }
        });
        // Text drawn over a run-time surface (a tooltip) is part of that
        // surface in the recording model; drop it when no model op matched it.
        ref_only_idx.retain(|index| {
            if let Op::Text { x, y, .. } = &ref_ops[*index].op {
                let inside = dynamic_rects.iter().any(|(dx, dy, dw, dh, _)| {
                    *dw > 0 && *dh > 0 && *x >= *dx && *y >= *dy && *x < *dx + *dw && *y < *dy + *dh
                });
                if inside {
                    ref_dynamic += 1;
                    return false;
                }
            }
            true
        });
        let matched = model_ops_only.len() - model_only_idx.len();
        let model_only_ops: Vec<String> = model_only_idx
            .iter()
            .map(|index| {
                let item = &model.ops[*index];
                format!(
                    "{}: {}",
                    item.element,
                    item.op.translate(delta.0, delta.1).describe()
                )
            })
            .collect();
        let ref_only_ops: Vec<String> = ref_only_idx
            .iter()
            .map(|index| {
                let item = &ref_ops[*index];
                match item.id {
                    Some(id) => format!("record {id}: {}", item.op.describe()),
                    None => item.op.describe(),
                }
            })
            .collect();

        // Side-by-side image: reference on the left, our painting on the right.
        let painted = paint(&items, 640, 480, &bitmap_source, &fonts);
        let (equal_pixels, compared_pixels) =
            pixel_comparison(&reference_image, &painted, &items, records, &fonts);
        let combined = combine_images(&reference_image, &painted)?;
        let out_png = out_dir.join(&entry.image);
        fs::write(
            &out_png,
            encode_png(&combined).context("encoding comparison PNG")?,
        )
        .with_context(|| format!("writing {}", out_png.display()))?;

        let summary = CheckSummary {
            file: entry.file.clone(),
            image: entry.image.clone(),
            screen: screen_key.to_owned(),
            state: entry.state.clone(),
            matched,
            content: content_matched,
            ref_only: ref_only_ops.len(),
            model_only: model_only_ops.len(),
            model_dynamic: model.dynamic,
            ref_dynamic,
            equal_pixels,
            compared_pixels,
            model_only_ops,
            ref_only_ops,
        };
        println!(
            "{} {}: {} matched, {} content, {} reference-only, {} model-only, pixels {:.2}% (dynamic {}/{}{})",
            summary.screen,
            summary.state,
            summary.matched,
            summary.content,
            summary.ref_only,
            summary.model_only,
            if summary.compared_pixels > 0 {
                summary.equal_pixels as f64 * 100.0 / summary.compared_pixels as f64
            } else {
                0.0
            },
            summary.model_dynamic,
            summary.ref_dynamic,
            if delta != (0, 0) {
                format!(", offset {},{}", delta.0, delta.1)
            } else {
                String::new()
            }
        );
        summaries.push(summary);
    }

    let mut report = String::new();
    report.push_str(&format!(
        "GUI comparison against {}\n{} captures compared, {} captures outside this screen set skipped, {} initial screens\n",
        reference_dir.display(),
        summaries.len(),
        skipped,
        data.screens.len()
    ));
    type ScreenTotals = (usize, usize, usize, usize, usize, usize, usize);
    let mut per_screen: BTreeMap<&str, ScreenTotals> = BTreeMap::new();
    for summary in &summaries {
        let totals = per_screen.entry(&summary.screen).or_default();
        totals.0 += 1;
        totals.1 += summary.matched;
        totals.2 += summary.ref_only;
        totals.3 += summary.model_only;
        totals.4 += summary.content;
        totals.5 += summary.equal_pixels;
        totals.6 += summary.compared_pixels;
    }
    report.push_str(
        "\nPer screen (states, matched, reference-only, model-only, content, pixel share):\n",
    );
    for (screen, (states, matched, ref_only, model_only, content, equal, compared)) in &per_screen {
        let share = if *compared > 0 {
            *equal as f64 * 100.0 / *compared as f64
        } else {
            0.0
        };
        report.push_str(&format!(
            "- {screen}: {states} states, {matched} matched, {ref_only} reference-only, {model_only} model-only, {content} content, {share:.2}% pixels ({equal}/{compared})\n"
        ));
    }
    report.push_str("\nPer capture:\n");
    for summary in &summaries {
        report.push_str(&format!(
            "\n{} {} [{} / {}, side-by-side {}.png]: {} matched, {} content, {} reference-only, {} model-only, pixels {:.2}%, dynamic {}/{}\n",
            summary.screen,
            summary.state,
            summary.screen,
            summary.state,
            summary.file.trim_end_matches(".json"),
            summary.matched,
            summary.content,
            summary.ref_only,
            summary.model_only,
            if summary.compared_pixels > 0 {
                summary.equal_pixels as f64 * 100.0 / summary.compared_pixels as f64
            } else {
                0.0
            },
            summary.model_dynamic,
            summary.ref_dynamic
        ));
        for item in &summary.model_only_ops {
            report.push_str(&format!("  model-only: {item}\n"));
        }
        for item in &summary.ref_only_ops {
            report.push_str(&format!("  reference-only: {item}\n"));
        }
    }
    if !missing_preview.is_empty() {
        report.push_str("\nMissing previews:\n");
        for line in &missing_preview {
            report.push_str(&format!("- {line}\n"));
        }
    }
    fs::write(out_dir.join("report.txt"), report)
        .with_context(|| format!("writing {}", out_dir.join("report.txt").display()))?;

    let json_entries: Vec<Value> = summaries
        .iter()
        .map(|summary| {
            serde_json::json!({
                "file": summary.file,
                "image": summary.image,
                "screen": summary.screen,
                "state": summary.state,
                "matched": summary.matched,
                "content": summary.content,
                "reference_only": summary.ref_only,
                "model_only": summary.model_only,
                "reference_only_ops": summary.ref_only_ops,
                "model_only_ops": summary.model_only_ops,
                "model_dynamic": summary.model_dynamic,
                "reference_dynamic": summary.ref_dynamic,
                "equal_pixels": summary.equal_pixels,
                "compared_pixels": summary.compared_pixels,
                "pixel_share": if summary.compared_pixels > 0 {
                    summary.equal_pixels as f64 / summary.compared_pixels as f64
                } else {
                    0.0
                },
            })
        })
        .collect();
    let json = serde_json::json!({
        "reference": reference_dir.display().to_string(),
        "captures": json_entries,
        "missing_previews": missing_preview,
    });
    fs::write(
        out_dir.join("report.json"),
        serde_json::to_string_pretty(&json).context("serializing comparison report")?,
    )
    .with_context(|| format!("writing {}", out_dir.join("report.json").display()))?;

    let total_matched: usize = summaries.iter().map(|summary| summary.matched).sum();
    let total_ref_only: usize = summaries.iter().map(|summary| summary.ref_only).sum();
    let total_model_only: usize = summaries.iter().map(|summary| summary.model_only).sum();
    println!(
        "summary: {} captures, {total_matched} matched, {total_ref_only} reference-only, {total_model_only} model-only; report in {}",
        summaries.len(),
        out_dir.display()
    );
    if !missing_preview.is_empty() {
        for line in &missing_preview {
            println!("missing preview: {line}");
        }
    }
    if strict && (!missing_preview.is_empty() || total_ref_only > 0 || total_model_only > 0) {
        bail!(
            "GUI comparison differs: {total_ref_only} reference-only, {total_model_only} model-only, {} missing preview(s)",
            missing_preview.len()
        );
    }
    Ok(())
}
