//! Website captures: stills and recordings made by driving the real app headlessly.
//!
//! The xtask `site capture` command runs the ignored `site_capture` test in release with
//! `EOSTUDIO_SITE_SCENES` and `EOSTUDIO_SITE_OUT`. Scenes only use widget handles,
//! accessible names, tiles and document coordinates, never fixed screen pixels.

use super::harness::*;

use std::collections::BTreeSet;
use std::io::Write;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use crate::gui_doc::try_it::TryItMsg;
use bevel::testing::Screenshot as FrameImage;
use bevel::{ComboBox, Cursor, FormId, Rect};
use eostudio_core::project::Project;
use eostudio_render::{Camera, Clock};
use png::{BitDepth, ColorType, Compression, Encoder, Filter};

use crate::map_edit::{MapEditMsg, layers::LayerId};
use crate::msg::{
    DocumentMsg, EditorMsg, GfxMsg, GuiMsg, MapMsg, Msg, PaintMsg, PaintTool, QuestMsg,
};

// ---------------------------------------------------------------------------
// Scene list and output names
// ---------------------------------------------------------------------------

const SCENES: &[&str] = &[
    "icon",
    "icon-32",
    "icons/arena",
    "icons/back",
    "icons/build",
    "icons/git-commit",
    "icons/graphics",
    "icons/help-pages",
    "icons/items",
    "icons/maps",
    "icons/open",
    "icons/options",
    "icons/quests",
    "icons/schemas",
    "icons/screen",
    "banner",
    "map-paint",
    "map-warps",
    "arena-move",
    "shop-witch",
    "schema-field",
    "schema-layers",
    "quest-graph",
    "npc-library",
    "git-map-diff",
    "quest-typing",
    "paint-hat",
    "gui-try",
    "theme-classic",
    "theme-classic-dark",
    "theme-xp",
    "theme-xp-dark",
    "theme-vista",
    "theme-vista-dark",
];

const ICONS: &[(&str, eostudio::icons::Icon)] = &[
    ("arena", eostudio::icons::Icon::Arena),
    ("back", eostudio::icons::Icon::Back),
    ("build", eostudio::icons::Icon::Build),
    ("git-commit", eostudio::icons::Icon::GitCommit),
    ("graphics", eostudio::icons::Icon::Graphics),
    ("help-pages", eostudio::icons::Icon::HelpPages),
    ("items", eostudio::icons::Icon::Items),
    ("maps", eostudio::icons::Icon::Maps),
    ("open", eostudio::icons::Icon::Open),
    ("options", eostudio::icons::Icon::Options),
    ("quests", eostudio::icons::Icon::Quests),
    ("schemas", eostudio::icons::Icon::Schemas),
    ("screen", eostudio::icons::Icon::Interface),
];

const RECORDINGS: &[&str] = &[
    "map-paint",
    "map-warps",
    "arena-move",
    "quest-typing",
    "paint-hat",
    "gui-try",
    "schema-field",
];

fn is_recording(name: &str) -> bool {
    RECORDINGS.contains(&name)
}

fn out_dir() -> Option<PathBuf> {
    std::env::var_os("EOSTUDIO_SITE_OUT").map(PathBuf::from)
}

#[test]
fn site_list() {
    if std::env::var_os("EOSTUDIO_SITE_LIST").is_none() {
        return;
    }
    for name in SCENES {
        println!("{name}");
    }
}

#[test]
#[ignore = "writes website captures"]
fn site_capture() {
    if std::env::var_os("EOSTUDIO_SITE_SCENES").is_none() {
        return;
    }
    let out = out_dir().unwrap_or_else(|| {
        std::env::current_dir()
            .expect("working directory")
            .join("site/media")
    });
    let requested = std::env::var("EOSTUDIO_SITE_SCENES").unwrap_or_else(|_| "all".to_owned());
    let all = requested.trim().is_empty() || requested == "all";
    let mut names: Vec<String> = if all {
        SCENES.iter().map(|name| (*name).to_owned()).collect()
    } else {
        requested
            .split(',')
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
            .collect()
    };
    for name in &names {
        if !SCENES.contains(&name.as_str()) {
            panic!(
                "unknown site capture `{name}`; names: {}",
                SCENES.join(", ")
            );
        }
    }
    if eostudio_testdata::server().is_none() || eostudio_testdata::client().is_none() {
        panic!(
            "site capture needs the Endless Online test data; run `cargo xtask testdata` \
             or set EOSTUDIO_TESTDATA to a folder with server/ and client/"
        );
    }
    let ffmpeg = Command::new("ffmpeg")
        .arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    if !ffmpeg.is_ok_and(|status| status.success()) {
        panic!("site capture needs ffmpeg on PATH");
    }
    fs::create_dir_all(&out).expect("create site/media output folder");
    if all {
        for entry in fs::read_dir(&out).expect("list site/media") {
            let entry = entry.expect("site/media entry");
            let path = entry.path();
            if path.is_dir() {
                fs::remove_dir_all(&path).expect("clear old site media folder");
            } else {
                fs::remove_file(&path).expect("clear old site media file");
            }
        }
    } else {
        for name in &names {
            remove_scene_outputs(&out, name);
        }
    }
    names.sort();
    names.dedup();
    let started = Instant::now();
    for name in &names {
        eprintln!("site capture: {name}");
        capture_scene(&out, name);
    }
    eprintln!(
        "site capture: {} capture(s) in {:.1} s",
        names.len(),
        started.elapsed().as_secs_f64()
    );
}

fn remove_scene_outputs(out: &Path, name: &str) {
    if let Some(icon) = name.strip_prefix("icons/") {
        let _ = fs::remove_file(out.join("icons").join(format!("{icon}.png")));
        return;
    }
    let _ = fs::remove_file(out.join(format!("{name}.png")));
    if is_recording(name) {
        let _ = fs::remove_file(out.join(format!("{name}.webm")));
        let _ = fs::remove_file(out.join(format!("{name}.mp4")));
    }
}

fn capture_scene(out: &Path, name: &str) {
    match name {
        "icon" => capture_icon(out),
        "icon-32" => capture_icon_32(out),
        "banner" => capture_banner(out),
        "theme-classic" => capture_theme(out, name, "Classic", "Windows Standard"),
        "theme-classic-dark" => capture_theme(out, name, "Classic", "Classic Dark"),
        "theme-xp" => capture_theme(out, name, "XP", "Luna Blue"),
        "theme-xp-dark" => capture_theme(out, name, "XP", "Luna Dark"),
        "theme-vista" => capture_theme(out, name, "Vista", "Aero Basic"),
        "theme-vista-dark" => capture_theme(out, name, "Vista", "Aero Dark"),
        _ if name.starts_with("icons/") => {
            let stem = &name["icons/".len()..];
            let (_, icon) = ICONS
                .iter()
                .find(|(file, _)| *file == stem)
                .unwrap_or_else(|| panic!("no icon mapping for {name}"));
            let image = eostudio::icons::image_for(*icon, false);
            write_png(
                &out.join("icons").join(format!("{stem}.png")),
                image.width(),
                image.height(),
                image.rgba(),
            );
        }
        "map-paint" => capture_map_paint(out),
        "map-warps" => capture_map_warps(out),
        "arena-move" => capture_arena_move(out),
        "shop-witch" => capture_shop_witch(out),
        "schema-field" => capture_schema_field(out),
        "schema-layers" => capture_schema_layers(out),
        "quest-graph" => capture_quest_graph(out),
        "npc-library" => capture_npc_library(out),
        "git-map-diff" => capture_git_map_diff(out),
        "quest-typing" => capture_quest_typing(out),
        "paint-hat" => capture_paint_hat(out),
        "gui-try" => capture_gui_try(out),
        _ => panic!("unknown site capture `{name}`"),
    }
}

fn capture_icon(out: &Path) {
    let source = crate::art::app_icon_64();
    write_png(
        &out.join("icon.png"),
        source.width(),
        source.height(),
        source.rgba(),
    );
}

fn capture_icon_32(out: &Path) {
    let source = crate::art::app_icon_32();
    write_png(
        &out.join("icon-32.png"),
        source.width(),
        source.height(),
        source.rgba(),
    );
}

// ---------------------------------------------------------------------------
// PNG and video output
// ---------------------------------------------------------------------------

fn encode_png(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut encoder = Encoder::new(&mut out, width, height);
        encoder.set_color(ColorType::Rgba);
        encoder.set_depth(BitDepth::Eight);
        encoder.set_compression(Compression::High);
        encoder.set_filter(Filter::MinEntropy);
        let mut writer = encoder.write_header().expect("PNG header");
        writer.write_image_data(rgba).expect("PNG image data");
        writer.finish().expect("PNG finish");
    }
    out
}

fn write_png(path: &Path, width: u32, height: u32, rgba: &[u8]) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create PNG folder");
    }
    fs::write(path, encode_png(width, height, rgba))
        .unwrap_or_else(|error| panic!("write {}: {error}", path.display()));
}

fn crop_frame(frame: &FrameImage, region: Option<Rect>) -> (u32, u32, Vec<u8>) {
    let Some(region) = region else {
        return (frame.width, frame.height, frame.pixels.clone());
    };
    let x = region.x.max(0) as u32;
    let y = region.y.max(0) as u32;
    let width = region.width.max(1) as u32;
    let height = region.height.max(1) as u32;
    assert!(
        x + width <= frame.width && y + height <= frame.height,
        "capture region {region:?} is outside the {}x{} frame",
        frame.width,
        frame.height
    );
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for row in 0..height {
        let start = (((y + row) * frame.width + x) * 4) as usize;
        let end = start + (width * 4) as usize;
        pixels.extend_from_slice(&frame.pixels[start..end]);
    }
    (width, height, pixels)
}

fn usable_rect(rect: Rect) -> Rect {
    Rect::new(rect.x, rect.y, rect.width & !1, rect.height & !1)
}

// ---------------------------------------------------------------------------
// Cursor pixel art, click mark and recording sink
// ---------------------------------------------------------------------------

const ARROW_ART: &[&str] = &[
    "#           ",
    "##          ",
    "#.#         ",
    "#..#        ",
    "#...#       ",
    "#....#      ",
    "#.....#     ",
    "#......#    ",
    "#.......#   ",
    "#........#  ",
    "#.....##### ",
    "#..#..#     ",
    "#.#.#.#     ",
    "##..#.#     ",
    "#   #.#     ",
    "    #.#     ",
    "    #.#     ",
    "    ###     ",
];

const HAND_ART: &[&str] = &[
    "     ##      ",
    "    #..#     ",
    "    #..#     ",
    "    #..#     ",
    "    #..#     ",
    "    #..#     ",
    " ## #..#     ",
    "#..# #..# ## ",
    "#..# #..# #.#",
    "#..# #..# #.#",
    "#..# #..# #.#",
    "#..# #..# #.#",
    "#..##..##..# ",
    " #.........# ",
    "  #........# ",
    "  #.......#  ",
    "   #.....#   ",
    "    #####    ",
];

const IBEAM_ART: &[&str] = &[
    " ##### ", "  #.#  ", "  #.#  ", "  #.#  ", "  #.#  ", "  #.#  ", "  #.#  ", "  #.#  ",
    "  #.#  ", "  #.#  ", "  #.#  ", "  #.#  ", "  #.#  ", "  #.#  ", "  #.#  ", "  #.#  ",
    " ##### ",
];

fn draw_pixel_art(
    pixels: &mut [u8],
    width: u32,
    height: u32,
    art: &[&str],
    hotspot: (i32, i32),
    at: Point,
) {
    let origin_x = at.x - hotspot.0;
    let origin_y = at.y - hotspot.1;
    for (dy, row) in art.iter().enumerate() {
        for (dx, ch) in row.bytes().enumerate() {
            let color = match ch {
                b'#' => [0, 0, 0, 255],
                b'.' => [255, 255, 255, 255],
                b'X' => [24, 24, 24, 255],
                _ => continue,
            };
            let x = origin_x + dx as i32;
            let y = origin_y + dy as i32;
            if x < 0 || y < 0 || x >= width as i32 || y >= height as i32 {
                continue;
            }
            let at = ((y as u32 * width + x as u32) * 4) as usize;
            pixels[at..at + 4].copy_from_slice(&color);
        }
    }
}

fn draw_crosshair(pixels: &mut [u8], width: u32, height: u32, at: Point) {
    for dy in -2..=2 {
        for dx in -7..=7 {
            draw_cursor_pixel(pixels, width, height, at.x + dx, at.y + dy, [0, 0, 0, 255]);
        }
    }
    for dx in -2..=2 {
        for dy in -7..=7 {
            draw_cursor_pixel(pixels, width, height, at.x + dx, at.y + dy, [0, 0, 0, 255]);
        }
    }
    for dy in -1..=1 {
        for dx in -6..=6 {
            draw_cursor_pixel(
                pixels,
                width,
                height,
                at.x + dx,
                at.y + dy,
                [255, 255, 255, 255],
            );
        }
    }
    for dx in -1..=1 {
        for dy in -6..=6 {
            draw_cursor_pixel(
                pixels,
                width,
                height,
                at.x + dx,
                at.y + dy,
                [255, 255, 255, 255],
            );
        }
    }
}

fn draw_cursor_pixel(pixels: &mut [u8], width: u32, height: u32, x: i32, y: i32, color: [u8; 4]) {
    if x < 0 || y < 0 || x >= width as i32 || y >= height as i32 {
        return;
    }
    let at = ((y as u32 * width + x as u32) * 4) as usize;
    pixels[at..at + 4].copy_from_slice(&color);
}

fn draw_cursor(pixels: &mut [u8], width: u32, height: u32, cursor: Cursor, at: Point) {
    match cursor {
        Cursor::Text => draw_pixel_art(pixels, width, height, IBEAM_ART, (3, 8), at),
        Cursor::Hand | Cursor::Grab | Cursor::Grabbing => {
            draw_pixel_art(pixels, width, height, HAND_ART, (6, 0), at)
        }
        Cursor::Crosshair => draw_crosshair(pixels, width, height, at),
        _ => draw_pixel_art(pixels, width, height, ARROW_ART, (0, 0), at),
    }
}

fn draw_click_mark(pixels: &mut [u8], width: u32, height: u32, at: Point) {
    let radius = 6i32;
    for dy in -radius - 1..=radius + 1 {
        for dx in -radius - 1..=radius + 1 {
            let dist2 = dx * dx + dy * dy;
            if dist2 < (radius - 1) * (radius - 1) || dist2 > radius * radius {
                continue;
            }
            let x = at.x + dx;
            let y = at.y + dy;
            if x < 0 || y < 0 || x >= width as i32 || y >= height as i32 {
                continue;
            }
            let offset = ((y as u32 * width + x as u32) * 4) as usize;
            let luma = (u32::from(pixels[offset]) * 3
                + u32::from(pixels[offset + 1]) * 5
                + u32::from(pixels[offset + 2]) * 2)
                / 10;
            let color = if luma > 140 {
                [0, 0, 0, 255]
            } else {
                [255, 255, 255, 255]
            };
            pixels[offset..offset + 4].copy_from_slice(&color);
        }
    }
}

#[derive(Clone, Copy)]
enum RecordingStill {
    First,
    Last,
}

struct RecordingSink {
    width: u32,
    height: u32,
    name: String,
    png_path: PathBuf,
    first_frame: Option<Vec<u8>>,
    last_frame: Option<Vec<u8>>,
    webm_in: Option<ChildStdin>,
    mp4_in: Option<ChildStdin>,
    webm_child: Option<Child>,
    mp4_child: Option<Child>,
    frames: u64,
}

impl RecordingSink {
    fn start(out: &Path, name: &str, width: u32, height: u32) -> Self {
        let webm_path = out.join(format!("{name}.webm"));
        let mp4_path = out.join(format!("{name}.mp4"));
        let webm = spawn_ffmpeg(&webm_args(width, height, &webm_path))
            .unwrap_or_else(|error| panic!("start webm encoder for {name}: {error}"));
        let mp4 = spawn_ffmpeg(&mp4_args(width, height, &mp4_path))
            .unwrap_or_else(|error| panic!("start mp4 encoder for {name}: {error}"));
        Self {
            width,
            height,
            name: name.to_owned(),
            png_path: out.join(format!("{name}.png")),
            first_frame: None,
            last_frame: None,
            webm_in: Some(webm.0),
            mp4_in: Some(mp4.0),
            webm_child: Some(webm.1),
            mp4_child: Some(mp4.1),
            frames: 0,
        }
    }

    fn write_frame(&mut self, pixels: Vec<u8>) {
        if self.first_frame.is_none() {
            self.first_frame = Some(pixels.clone());
        }
        self.webm_in
            .as_mut()
            .expect("webm encoder input open")
            .write_all(&pixels)
            .expect("write webm frame");
        self.mp4_in
            .as_mut()
            .expect("mp4 encoder input open")
            .write_all(&pixels)
            .expect("write mp4 frame");
        self.last_frame = Some(pixels);
        self.frames += 1;
    }

    fn finish(mut self, still: RecordingStill) {
        drop(self.webm_in.take());
        drop(self.mp4_in.take());
        for (label, child) in [
            ("webm", self.webm_child.take()),
            ("mp4", self.mp4_child.take()),
        ] {
            if let Some(mut child) = child {
                let status = child.wait().expect("wait for ffmpeg");
                assert!(
                    status.success(),
                    "{} {label} encode failed with {status}",
                    self.name
                );
            }
        }
        let frame = match still {
            RecordingStill::First => self.first_frame.take(),
            RecordingStill::Last => self.last_frame.take(),
        }
        .expect("recording has a frame");
        write_png(&self.png_path, self.width, self.height, &frame);
    }
}

fn spawn_ffmpeg(args: &[String]) -> std::io::Result<(ChildStdin, Child)> {
    let mut child = Command::new("ffmpeg")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .spawn()?;
    let stdin = child.stdin.take().expect("ffmpeg stdin");
    Ok((stdin, child))
}

fn raw_input_args(width: u32, height: u32) -> Vec<String> {
    vec![
        "-y".into(),
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-f".into(),
        "rawvideo".into(),
        "-pix_fmt".into(),
        "rgba".into(),
        "-s".into(),
        format!("{width}x{height}"),
        "-r".into(),
        "30".into(),
        "-i".into(),
        "-".into(),
    ]
}

fn webm_args(width: u32, height: u32, path: &Path) -> Vec<String> {
    let mut args = raw_input_args(width, height);
    args.extend(
        [
            "-an",
            "-c:v",
            "libvpx-vp9",
            "-pix_fmt",
            "yuv444p",
            "-profile:v",
            "1",
            "-b:v",
            "0",
            "-crf",
            "30",
            "-deadline",
            "good",
            "-cpu-used",
            "2",
            "-row-mt",
            "0",
            "-threads",
            "1",
            "-fflags",
            "+bitexact",
            "-flags:v",
            "+bitexact",
            "-map_metadata",
            "-1",
            "-f",
            "webm",
        ]
        .iter()
        .map(|arg| (*arg).to_owned()),
    );
    args.push(path.to_string_lossy().into_owned());
    args
}

fn mp4_args(width: u32, height: u32, path: &Path) -> Vec<String> {
    let mut args = raw_input_args(width, height);
    args.extend(
        [
            "-an",
            "-c:v",
            "libx264",
            "-preset",
            "medium",
            "-crf",
            "22",
            "-pix_fmt",
            "yuv420p",
            "-profile:v",
            "high",
            "-threads",
            "1",
            "-x264-params",
            "threads=1:lookahead_threads=1",
            "-movflags",
            "+faststart",
            "-fflags",
            "+bitexact",
            "-flags:v",
            "+bitexact",
            "-map_metadata",
            "-1",
            "-f",
            "mp4",
        ]
        .iter()
        .map(|arg| (*arg).to_owned()),
    );
    args.push(path.to_string_lossy().into_owned());
    args
}

// ---------------------------------------------------------------------------
// Director
// ---------------------------------------------------------------------------

const FPS: u32 = 30;
const FRAME_NANOS: u64 = 1_000_000_000 / FPS as u64;

fn frames_for(ms: u64) -> u32 {
    if ms == 0 {
        return 0;
    }
    ((ms as f64) / (1000.0 / FPS as f64)).round().max(1.0) as u32
}

fn point_on_polyline(points: &[Point], t: f32) -> Point {
    if points.len() == 1 {
        return points[0];
    }
    let mut lengths = Vec::with_capacity(points.len() - 1);
    let mut total = 0.0f64;
    for pair in points.windows(2) {
        let dx = f64::from(pair[1].x - pair[0].x);
        let dy = f64::from(pair[1].y - pair[0].y);
        let length = (dx * dx + dy * dy).sqrt();
        lengths.push(length);
        total += length;
    }
    if total <= 0.0 {
        return points[points.len() - 1];
    }
    let mut remaining = f64::from(t.clamp(0.0, 1.0)) * total;
    for (index, length) in lengths.iter().enumerate() {
        if remaining <= *length || index + 1 == lengths.len() {
            let local = if *length > 0.0 {
                (remaining / *length).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let a = points[index];
            let b = points[index + 1];
            return Point::new(
                a.x + ((b.x - a.x) as f64 * local).round() as i32,
                a.y + ((b.y - a.y) as f64 * local).round() as i32,
            );
        }
        remaining -= *length;
    }
    points[points.len() - 1]
}

fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

enum Sink {
    Still,
    Recording(Box<RecordingSink>),
    Memory(Vec<(u32, u32, Vec<u8>)>),
}

struct Director {
    h: Harness<App>,
    sink: Sink,
    region: Option<Rect>,
    time: Duration,
    pos: Point,
    pointer_visible: bool,
    click_mark: Option<Point>,
    name: String,
}

impl Director {
    fn new(mut h: Harness<App>, name: &str, out: Option<&Path>, region: Option<Rect>) -> Self {
        let sink = if let Some(out) = out {
            if is_recording(name) {
                let (width, height) = match region {
                    Some(region) => (region.width as u32, region.height as u32),
                    None => {
                        let frame = h.render();
                        (frame.width, frame.height)
                    }
                };
                Sink::Recording(Box::new(RecordingSink::start(out, name, width, height)))
            } else {
                Sink::Still
            }
        } else {
            Sink::Memory(Vec::new())
        };
        let initial = match region {
            Some(region) => Point::new(region.x + region.width / 2, region.y + region.height / 2),
            None => {
                let outer = h
                    .form_rect(h.app().form)
                    .unwrap_or(Rect::new(0, 0, 1024, 768));
                Point::new(outer.x + outer.width / 2, outer.y + outer.height / 2)
            }
        };
        let mut director = Self {
            h,
            sink,
            region,
            time: Duration::ZERO,
            pos: initial,
            pointer_visible: false,
            click_mark: None,
            name: name.to_owned(),
        };
        director.h.set_elapsed(Duration::ZERO);
        director.h.run_due_timers();
        director
    }

    fn frame(&mut self) -> (u32, u32, Vec<u8>) {
        let rendered = self.h.render();
        let cursor = self.h.cursor();
        let region = self.region;
        let pos = self.pos;
        let pointer_visible = self.pointer_visible;
        let click_mark = self.click_mark.take();
        if std::env::var_os("EOSTUDIO_SITE_DEBUG").is_some() {
            eprintln!(
                "site frame: pos={pos:?} visible={pointer_visible} cursor={cursor:?} region={region:?}"
            );
        }
        let (width, height, mut pixels) = crop_frame(&rendered, region);
        if let Some(region) = region {
            let local = Point::new(pos.x - region.x, pos.y - region.y - 2);
            let local = Point::new(local.x, local.y + 2);
            if click_mark.is_some() {
                draw_click_mark(&mut pixels, width, height, local);
            }
            if pointer_visible {
                draw_cursor(&mut pixels, width, height, cursor, local);
            }
        } else {
            if click_mark.is_some() {
                draw_click_mark(&mut pixels, width, height, pos);
            }
            if pointer_visible {
                draw_cursor(&mut pixels, width, height, cursor, pos);
            }
        }
        (width, height, pixels)
    }

    fn emit(&mut self) {
        let (width, height, pixels) = self.frame();
        match &mut self.sink {
            Sink::Still => {
                // Stills render on demand in finish_still.
            }
            Sink::Recording(sink) => sink.write_frame(pixels),
            Sink::Memory(frames) => frames.push((width, height, pixels)),
        }
    }

    fn begin(&mut self) {
        if matches!(self.sink, Sink::Recording(_)) {
            self.emit();
        }
    }

    fn step_with(&mut self, mut before: impl FnMut(&mut Self)) {
        self.time += Duration::from_nanos(FRAME_NANOS);
        self.h.set_elapsed(self.time);
        while self.h.wait_for_message(Duration::ZERO) {}
        self.h.run_due_timers();
        before(self);
        self.emit();
    }

    fn step(&mut self) {
        self.step_with(|_| {});
    }

    fn move_to(&mut self, target: Point, duration: Duration) {
        self.pointer_visible = true;
        let start = self.pos;
        let frames = frames_for(duration.as_millis() as u64);
        if frames == 0 || start == target {
            self.pos = target;
            self.h.pointer_move(target);
            self.step();
            return;
        }
        for index in 1..=frames {
            let t = ease(index as f32 / frames as f32);
            let x = start.x + ((target.x - start.x) as f32 * t).round() as i32;
            let y = start.y + ((target.y - start.y) as f32 * t).round() as i32;
            self.step_with(|this| {
                this.pos = Point::new(x, y);
                this.h.pointer_move(this.pos);
            });
        }
        self.pos = target;
    }

    fn click(&mut self) {
        self.pointer_visible = true;
        self.h.pointer_move(self.pos);
        self.h.pointer_down();
        self.h.pointer_up();
        self.click_mark = Some(self.pos);
        self.step();
    }

    /// Opens a drop-down list with a real click and picks `row` with another.
    fn choose_combo_option(
        &mut self,
        combo: bevel::Handle<ComboBox<Msg>>,
        form: FormId,
        row: usize,
        expected: &str,
    ) {
        let rect = self.h.widget_rect(combo).expect("combo visible");
        let point = Point::new(rect.x + rect.width / 2, rect.y + rect.height / 2);
        self.move_to(point, Duration::from_millis(260));
        self.wait(Duration::from_millis(80));
        self.click();
        self.wait(Duration::from_millis(130));
        assert!(
            self.h.ui()[combo].is_dropped_down(),
            "clicking the combo opens its list"
        );
        let option = combo_popup_row_point(&mut self.h, combo, form, row);
        self.move_to(option, Duration::from_millis(180));
        self.wait(Duration::from_millis(80));
        self.click();
        self.wait(Duration::from_millis(160));
        assert!(
            !self.h.ui()[combo].is_dropped_down(),
            "picking a row closes the list"
        );
        assert_eq!(self.h.ui()[combo].text(), expected, "chosen combo row");
    }

    fn pointer_down(&mut self) {
        self.h.pointer_move(self.pos);
        self.h.pointer_down();
        self.step();
    }

    fn pointer_up(&mut self) {
        self.h.pointer_move(self.pos);
        self.h.pointer_up();
        self.step();
    }

    fn drag(&mut self, from: Point, to: Point, duration: Duration) {
        self.move_to(from, Duration::from_millis(140));
        self.pointer_down();
        let frames = frames_for(duration.as_millis() as u64).max(1);
        let start = from;
        for index in 1..=frames {
            let t = ease(index as f32 / frames as f32);
            let x = start.x + ((to.x - start.x) as f32 * t).round() as i32;
            let y = start.y + ((to.y - start.y) as f32 * t).round() as i32;
            self.step_with(|this| {
                this.pos = Point::new(x, y);
                this.h.pointer_move(this.pos);
            });
        }
        self.pos = to;
        self.pointer_up();
    }

    fn wait(&mut self, duration: Duration) {
        for _ in 0..frames_for(duration.as_millis() as u64) {
            self.step();
        }
    }

    fn wait_frames(&mut self, frames: u32) {
        for _ in 0..frames {
            self.step();
        }
    }

    fn type_text(&mut self, text: &str, cps: f32) {
        let per = Duration::from_secs_f64(1.0 / f64::from(cps.max(0.1)));
        for ch in text.chars() {
            let target = self.time + per;
            loop {
                self.time += Duration::from_nanos(FRAME_NANOS);
                self.h.set_elapsed(self.time);
                self.h.run_due_timers();
                if self.time >= target {
                    match ch {
                        '\n' => self.h.press_key(InputKey::Enter, Modifiers::NONE),
                        '\t' => self.h.press_key(InputKey::Tab, Modifiers::NONE),
                        other => self.h.type_text(&other.to_string()),
                    }
                    self.emit();
                    break;
                }
                self.emit();
            }
        }
    }

    fn ctrl_down(&mut self) {
        self.h.hold(command_modifiers());
        self.h.key_down(command_key(), command_modifiers());
    }

    fn ctrl_up(&mut self) {
        self.h.key_up(command_key(), command_modifiers());
        self.h.hold(Modifiers::NONE);
    }

    fn press_key(&mut self, key: bevel::Key, modifiers: Modifiers) {
        self.step_with(|this| {
            this.h.press_key(key, modifiers);
        });
    }

    fn hold_end(&mut self, duration: Duration) {
        self.wait(duration);
    }

    fn pan_drag(&mut self, from: Point, to: Point, duration: Duration) {
        self.move_to(from, Duration::from_millis(120));
        self.h.pointer_move(from);
        self.h.mouse_button(bevel::MouseButton::Right, true);
        let frames = frames_for(duration.as_millis() as u64).max(1);
        for index in 1..=frames {
            let t = ease(index as f32 / frames as f32);
            let x = from.x + ((to.x - from.x) as f32 * t).round() as i32;
            let y = from.y + ((to.y - from.y) as f32 * t).round() as i32;
            let point = Point::new(x, y);
            self.step_with(|this| {
                this.pos = point;
                this.h.pointer_move(point);
            });
        }
        self.pos = to;
        self.h.pointer_move(to);
        self.h.mouse_button(bevel::MouseButton::Right, false);
        self.step();
    }

    fn drag_path(&mut self, points: &[Point], duration: Duration) {
        assert!(!points.is_empty(), "drag path needs a point");
        if self.pos != points[0] {
            self.move_to(points[0], Duration::from_millis(140));
        }
        self.pointer_down();
        let frames = frames_for(duration.as_millis() as u64).max(1);
        for index in 1..=frames {
            let t = ease(index as f32 / frames as f32);
            let point = point_on_polyline(points, t);
            self.step_with(|this| {
                this.pos = point;
                this.h.pointer_move(point);
            });
        }
        self.pos = *points.last().expect("drag path has an end");
        self.pointer_up();
    }

    fn wheel_notches(&mut self, notches: i32, step_ms: u64) {
        let count = notches.unsigned_abs();
        let sign = if notches < 0 { -1 } else { 1 };
        let hold = frames_for(step_ms.max(1));
        for notch in 0..count {
            let at = self.pos;
            self.step_with(|this| {
                this.h.wheel(at, sign);
            });
            if notch + 1 < count {
                self.wait_frames(hold);
            }
        }
    }

    fn finish_recording(self) {
        self.finish_recording_with_still(RecordingStill::First);
    }

    /// Finishes a recording whose page still is the held final frame rather than
    /// the first frame.
    fn finish_recording_on_last_frame(self) {
        self.finish_recording_with_still(RecordingStill::Last);
    }

    fn finish_recording_with_still(self, still: RecordingStill) {
        if let Sink::Recording(sink) = self.sink {
            let seconds = sink.frames as f64 / f64::from(FPS);
            eprintln!(
                "site capture: {} recorded {} frames ({:.1} s)",
                self.name, sink.frames, seconds
            );
            sink.finish(still);
        }
    }

    fn finish_still(mut self, out: &Path) {
        let (width, height, pixels) = self.frame();
        write_png(
            &out.join(format!("{}.png", self.name)),
            width,
            height,
            &pixels,
        );
        self.sink = Sink::Still;
    }

    fn finish_memory(mut self) -> Vec<(u32, u32, Vec<u8>)> {
        match std::mem::replace(&mut self.sink, Sink::Still) {
            Sink::Memory(frames) => frames,
            _ => panic!("director was not recording into memory"),
        }
    }
}

// ---------------------------------------------------------------------------
// Project and widget helpers
// ---------------------------------------------------------------------------

/// Repairs the temporary sample project used by the website captures so the
/// status bar shows no errors and only a handful of warnings. Everything is
/// done on the project model by code; validation and the problems panel stay
/// fully enabled.
fn repair_site_project(project: &mut Project) {
    use eostudio_core::keys::Key;
    use eostudio_core::record::RefValue;

    // Help pages: fix the tag argument typo, the wrong-case tag and the link
    // to a page the 0.3.29 client never shipped.
    for (relative, bytes) in &mut project.client_files {
        if !relative.starts_with("help/") || !relative.ends_with(".txt") {
            continue;
        }
        let Ok(text) = std::str::from_utf8(bytes) else {
            continue;
        };
        let fixed = text
            .replace("<normal noicom>", "<normal noicon>")
            .replace("<Bold>", "<bold>")
            .replace("<link parties>", "");
        if fixed != text {
            *bytes = fixed.into_bytes();
        }
    }

    // Quests: point the Maze Master reset rule at its Reset state, and drop
    // the orphan Baru Supplies daily quest whose numeric NPC behaviour id has
    // no NPC record in this client export.
    if let Ok(key) = Key::new("quest_0017")
        && let Some(quest) = project.quests.get_mut(&key)
    {
        quest.text = quest.text.replace("goto Reset", "goto GoReset");
    }
    if let Ok(key) = Key::new("quest_0056") {
        project.remove_quest(&key);
        project.quest_meta.shift_remove(&key);
    }

    let Some(schema) = project.map_schema().cloned() else {
        return;
    };
    let map_keys: Vec<Key> = project.map_documents.keys().cloned().collect();

    // Drop entity records outside their map or without the required floor
    // spec under them (original-server data places chest items on bare tiles
    // where the server ignores them).
    let layers = schema
        .map
        .as_ref()
        .map(|map| map.entity_layers.clone())
        .unwrap_or_default();
    for map_key in &map_keys {
        let Some(map) = project.map_documents.get_mut(map_key) else {
            continue;
        };
        let width = eostudio_core::map_model::map_width(map, &schema);
        let height = eostudio_core::map_model::map_height(map, &schema);
        for layer in &layers {
            let records = map
                .entity_layers
                .get(&layer.key)
                .cloned()
                .unwrap_or_default();
            let keep: Vec<bool> = records
                .iter()
                .map(|record| {
                    let Some((x, y)) =
                        eostudio_core::map_model::entity_coord(&layer.fields, record)
                    else {
                        return true;
                    };
                    if x < 0 || y < 0 || x > width || y > height {
                        return false;
                    }
                    let Some(req) = &layer.requires else {
                        return true;
                    };
                    let Some(grid_def) = schema
                        .map
                        .as_ref()
                        .and_then(|map| map.grid_layers.iter().find(|grid| grid.key == req.grid))
                    else {
                        return false;
                    };
                    let Some(enum_def) = schema.enum_def(&grid_def.enum_name) else {
                        return false;
                    };
                    let Some(value) = eostudio_core::map_model::grid_cell(map, &grid_def.key, x, y)
                    else {
                        return false;
                    };
                    match value {
                        Value::Enum(label) => enum_def.has_flag(&label, &req.flag),
                        Value::Int(number) => enum_def
                            .variant(number)
                            .is_some_and(|label| enum_def.has_flag(label, &req.flag)),
                        _ => false,
                    }
                })
                .collect();
            if let Some(records) = map.entity_layers.get_mut(&layer.key) {
                let mut index = 0;
                records.retain(|_| {
                    let keep_one = keep.get(index).copied().unwrap_or(true);
                    index += 1;
                    keep_one
                });
            }
        }
    }

    // Move warps whose destination is off the destination map or lands on a
    // blocked tile to the nearest open tile, so no map has broken targets.
    let Some(warp_layer) = eostudio_core::map_model::entity_layer_by_role(&schema, "warp").cloned()
    else {
        return;
    };
    let mut fixes: Vec<(Key, usize, i32, i32)> = Vec::new();
    for source_key in &map_keys {
        let Some(source_map) = project.map_documents.get(source_key) else {
            continue;
        };
        let records = eostudio_core::map_model::entity_layer_records(source_map, &warp_layer.key);
        for (index, record) in records.iter().enumerate() {
            for triple in eostudio_core::map_model::entity_coord_triples(&warp_layer, record) {
                if triple.table.as_deref() != Some("maps") {
                    continue;
                }
                let RefValue::Key(destination_key) = &triple.map else {
                    continue;
                };
                let Some(destination) = project.map_documents.get(destination_key) else {
                    continue;
                };
                let dest_width = eostudio_core::map_model::map_width(destination, &schema);
                let dest_height = eostudio_core::map_model::map_height(destination, &schema);
                let clamped_x = triple.x.clamp(0, dest_width.max(0));
                let clamped_y = triple.y.clamp(0, dest_height.max(0));
                let (x, y) = if warp_landing_blocked(&schema, destination, clamped_x, clamped_y) {
                    nearest_open_tile(&schema, destination, clamped_x, clamped_y)
                } else {
                    (clamped_x, clamped_y)
                };
                if (x, y) != (triple.x, triple.y) {
                    fixes.push((source_key.clone(), index, x, y));
                }
            }
        }
    }
    for (source_key, index, x, y) in fixes {
        let Some(source_map) = project.map_documents.get_mut(&source_key) else {
            continue;
        };
        let Some(record) = source_map
            .entity_layers
            .get_mut(&warp_layer.key)
            .and_then(|records| records.get_mut(index))
        else {
            continue;
        };
        set_warp_target(record, &warp_layer, x, y);
    }
}

fn warp_landing_blocked(
    schema: &eostudio_core::schema::Schema,
    map: &eostudio_core::map_model::MapDocument,
    x: i32,
    y: i32,
) -> bool {
    use eostudio_core::map_model;
    let width = map_model::map_width(map, schema);
    let height = map_model::map_height(map, schema);
    if x < 0 || y < 0 || x > width || y > height {
        return true;
    }
    if let Some(layer) = map_model::entity_layer_by_role(schema, "warp")
        && map_model::entity_layer_records(map, &layer.key)
            .iter()
            .filter_map(|record| map_model::entity_coord(&layer.fields, record))
            .any(|coord| coord == (x, y))
    {
        // Landing on another warp is allowed by the game and the validator.
        return false;
    }
    let Some(grid_def) = map_model::spec_grid_def(schema) else {
        return false;
    };
    let Some(value) = map_model::grid_cell(map, &grid_def.key, x, y) else {
        return false;
    };
    let stored = map_model::enum_value_i32(schema, &grid_def.enum_name, &value);
    stored == 0
        || stored == 18
        || ((1..=16).contains(&stored) && stored != 10 && stored != 12)
        || (20..=28).contains(&stored)
}

fn nearest_open_tile(
    schema: &eostudio_core::schema::Schema,
    map: &eostudio_core::map_model::MapDocument,
    x: i32,
    y: i32,
) -> (i32, i32) {
    use eostudio_core::map_model;
    let width = map_model::map_width(map, schema);
    let height = map_model::map_height(map, schema);
    let max_radius = width.max(height).max(1);
    for radius in 0..=max_radius {
        let mut candidates = Vec::new();
        for dy in -radius..=radius {
            for dx in -radius..=radius {
                if dx.abs() != radius && dy.abs() != radius {
                    continue;
                }
                let cx = x + dx;
                let cy = y + dy;
                if cx < 0 || cy < 0 || cx > width || cy > height {
                    continue;
                }
                if !warp_landing_blocked(schema, map, cx, cy) {
                    candidates.push((cx, cy));
                }
            }
        }
        candidates.sort();
        if let Some(tile) = candidates.into_iter().next() {
            return tile;
        }
    }
    (x, y)
}

fn set_warp_target(
    record: &mut eostudio_core::record::Record,
    layer: &eostudio_core::schema::EntityLayerDef,
    x: i32,
    y: i32,
) {
    use eostudio_core::record::Value;
    let Some(triple) = eostudio_core::map_model::entity_coord_triples(layer, record)
        .into_iter()
        .find(|triple| triple.table.as_deref() == Some("maps"))
    else {
        return;
    };
    let parts: Vec<&str> = triple.path.split('.').collect();
    let mut current = record;
    for part in &parts[..parts.len().saturating_sub(1)] {
        let Some(Value::Struct(next)) = current.get_mut(*part) else {
            return;
        };
        current = next;
    }
    current.insert("x".to_owned(), Value::Int(i64::from(x)));
    current.insert("y".to_owned(), Value::Int(i64::from(y)));
}

fn open_demo(
    label: &str,
    width: u32,
    height: u32,
    theme: &str,
    scheme: &str,
) -> (Harness<App>, TempDir, TestHooks, Arc<Project>) {
    open_demo_prepared(label, width, height, theme, scheme, |_| {}, |_| {})
}

fn open_demo_with(
    label: &str,
    width: u32,
    height: u32,
    theme: &str,
    scheme: &str,
    prepare: impl FnOnce(&Path),
) -> (Harness<App>, TempDir, TestHooks, Arc<Project>) {
    open_demo_prepared(label, width, height, theme, scheme, prepare, |_| {})
}

fn open_demo_with_project(
    label: &str,
    width: u32,
    height: u32,
    theme: &str,
    scheme: &str,
    prepare: impl FnOnce(&mut Project),
) -> (Harness<App>, TempDir, TestHooks, Arc<Project>) {
    open_demo_prepared(label, width, height, theme, scheme, |_| {}, prepare)
}

fn open_demo_prepared(
    label: &str,
    width: u32,
    height: u32,
    theme: &str,
    scheme: &str,
    prepare_dir: impl FnOnce(&Path),
    prepare_project: impl FnOnce(&mut Project),
) -> (Harness<App>, TempDir, TestHooks, Arc<Project>) {
    let server = eostudio_testdata::server()
        .unwrap_or_else(|| panic!("site capture: server test data is missing"));
    let client_dir = eostudio_testdata::client()
        .unwrap_or_else(|| panic!("site capture: client test data is missing"));
    let temp = TempDir::new(label);
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config dir");
    super::fixture::prepare_client_project(
        &server,
        &client_dir,
        &project_dir,
        "My World",
        |project| {
            repair_site_project(project);
            prepare_project(project);
        },
    );
    prepare_dir(&project_dir);
    let hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    Settings {
        theme: theme.to_owned(),
        color_scheme: scheme.to_owned(),
        reopen_last_project: true,
        show_start_page_on_open: false,
        ..Settings::default()
    }
    .save()
    .expect("save demo settings");
    let mut h = Harness::<App>::new(width, height).expect("a GPU adapter");
    h.use_virtual_clock();
    let deadline = Instant::now() + Duration::from_secs(60);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "project load timed out");
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
    let form = h.app().form;
    {
        let __r = h.ui().form_rect(form).unwrap_or_default();
        h.ui()
            .set_form_bounds(form, __r.x, __r.y, width as i32, height as i32)
    };
    maximize_main_form(&mut h);
    dismiss_link_prompt(&mut h);
    h.paint();
    h.paint();
    let project = h
        .app()
        .open
        .as_ref()
        .expect("demo project loaded")
        .project
        .clone();
    (h, temp, hooks, project)
}

fn dismiss_link_prompt(h: &mut Harness<App>) {
    let mut guard = 0;
    while guard < 4 {
        let has_prompt = h.widgets::<bevel::Button<Msg>>().into_iter().any(|button| {
            h.ui().form_of(button).is_some_and(|form| {
                form != h.app().form && h.ui().form_caption(form) == Some("Link Records")
            })
        });
        if !has_prompt {
            break;
        }
        h.press_key(InputKey::Escape, Modifiers::NONE);
        h.paint();
        guard += 1;
    }
}

fn close_bottom_docks(h: &mut Harness<App>) {
    let panels = [
        h.app().problems_panel,
        h.app().output_panel,
        h.app().find_panel,
        h.app().git_panel,
    ];
    for panel in panels {
        h.ui().close_panel(panel);
    }
    h.paint();
}

fn close_bottom_except_git(h: &mut Harness<App>) {
    let panels = [
        h.app().problems_panel,
        h.app().output_panel,
        h.app().find_panel,
    ];
    for panel in panels {
        h.ui().close_panel(panel);
    }
    let git = h.app().git_panel;
    h.ui().show_panel(git);
    h.ui().activate_panel(git);
    h.paint();
}

fn open_doc(h: &mut Harness<App>, doc: DocKey) {
    h.send(Msg::Document(DocumentMsg::Open(doc)));
    h.paint();
    h.paint();
}

fn doc_rect(h: &Harness<App>, doc: &DocKey) -> Rect {
    let panel = h
        .app()
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .map(|document| document.panel)
        .unwrap_or_else(|| panic!("document {:?} is open", doc));
    h.widget_rect(panel)
        .unwrap_or_else(|| panic!("document {:?} panel is laid out", doc))
}

fn doc_tab_point(h: &mut Harness<App>, doc: &DocKey) -> Point {
    let dock = h.app().dock;
    let dock_rect = h.widget_rect(dock).expect("dock host visible");
    let tab = h.ui()[dock]
        .tab_rect(&doc.panel_id())
        .unwrap_or_else(|| panic!("document tab for {:?} is visible", doc));
    Point::new(
        dock_rect.x + tab.x + tab.width / 2,
        dock_rect.y + tab.y + tab.height / 2,
    )
}

/// The document panel plus its dock tab strip, so tab clicks are in frame.
fn doc_region_with_tabs(h: &mut Harness<App>, doc: &DocKey) -> Rect {
    let doc_rect = usable_rect(doc_rect(h, doc));
    let dock = h.app().dock;
    let dock_rect = h.widget_rect(dock).expect("dock host visible");
    let tab = h.ui()[dock]
        .tab_rect(&doc.panel_id())
        .unwrap_or_else(|| panic!("document tab for {:?} is visible", doc));
    let top = (dock_rect.y + tab.y).min(doc_rect.y);
    let height = doc_rect.bottom() - top;
    usable_rect(Rect::new(doc_rect.x, top, doc_rect.width, height))
}

fn widget_center(rect: Rect) -> Point {
    Point::new(rect.x + rect.width / 2, rect.y + rect.height / 2)
}

fn combo_popup_row_point(
    h: &mut Harness<App>,
    combo: bevel::Handle<ComboBox<Msg>>,
    form: FormId,
    row: usize,
) -> Point {
    let popup = h.ui().popup_rect(0).expect("combo list popup is open");
    let count = h.ui()[combo].len();
    assert!(row < count, "combo has row {row} of {count}");
    let shown = count.clamp(1, 8) as i32;
    let row_height = (popup.height - 2) / shown;
    assert!(row_height > 0, "combo rows have a positive height");
    let client = h.form_client_rect(form).expect("dialog form client rect");
    Point::new(
        client.x + popup.x + popup.width / 2,
        client.y + popup.y + 1 + row as i32 * row_height + row_height / 2,
    )
}

fn schema_doc_state<'a>(h: &'a Harness<App>, doc: &DocKey) -> &'a crate::schema_doc::SchemaDoc {
    h.app()
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .and_then(|document| document.schema_doc.as_ref())
        .expect("schema document open")
}

fn option_row(options: &[(String, String)], label: &str) -> usize {
    options
        .iter()
        .position(|(_, text)| text == label)
        .unwrap_or_else(|| panic!("option {label:?} in {options:?}"))
}

fn find_record(project: &Project, table: &str, name: &str) -> Key {
    let records = project
        .tables
        .get(table)
        .unwrap_or_else(|| panic!("project has table {table}"));
    let mut keys: Vec<&Key> = records.keys().collect();
    keys.sort_by(|a, b| a.as_str().cmp(b.as_str()));
    keys.into_iter()
        .find(|key| crate::display::record_name(project, table, key).eq_ignore_ascii_case(name))
        .cloned()
        .unwrap_or_else(|| panic!("{table} record named {name:?} was not found"))
}

fn map_key_by_id(project: &Project, id: u32) -> Key {
    project
        .lock
        .table("maps")
        .and_then(|table| table.key_of(id))
        .cloned()
        .unwrap_or_else(|| panic!("map id {id} is not in the project's id lock"))
}

fn map_doc<'a>(h: &'a Harness<App>, doc: &DocKey) -> &'a crate::map_doc::MapDocument {
    h.app()
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .and_then(|document| document.map.as_ref())
        .unwrap_or_else(|| panic!("map document {:?} is open", doc))
}

fn map_tile_point(h: &Harness<App>, doc: &DocKey, tile: (i32, i32)) -> Point {
    let map = map_doc(h, doc);
    let rect = h.widget_rect(map.viewport).expect("map viewport visible");
    let (sx, sy) = map.tile_screen_point(tile);
    Point::new(rect.x + sx, rect.y + sy)
}

fn center_map(h: &mut Harness<App>, doc: &DocKey, tile: (i32, i32)) {
    h.send(Msg::Map(MapMsg::CenterOn {
        doc: doc.clone(),
        tile: Some(tile),
    }));
    h.paint();
}

// ---------------------------------------------------------------------------
// First scenes: banner, themes
// ---------------------------------------------------------------------------

fn capture_banner(out: &Path) {
    let (mut h, _temp, _hooks, project) =
        open_demo("site-banner", 1024, 768, "Classic", "Windows Standard");
    let map_key = find_town_map(&project)
        .or_else(|| find_map_with_ground(&project))
        .expect("a town map for the banner");
    let schema = project.map_schema().expect("map schema").clone();
    let map = project
        .map_documents
        .get(&map_key)
        .expect("banner map")
        .clone();
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let map_schema = schema.map.as_ref().expect("map schema");
    let center = map_doc_default_center(&map_key, &project);
    let (width, height) = (1286u32, 150u32);
    let camera = eostudio_render::map::default_view_center(&schema, &map);
    let _ = camera;
    let center = if let Some(option) = banner_center(&project, &map) {
        option
    } else {
        center
    };
    let options = eostudio_render::MapRenderOptions::default()
        .with_center(center.0, center.1)
        .with_editor_overlays(false)
        .with_specs(false)
        .with_iso_grid(false)
        .with_animation(false);
    let options = eostudio_render::MapRenderOptions {
        show_npcs: false,
        show_items: false,
        warp_visible: false,
        hidden_entity_layers: map_schema
            .entity_layers
            .iter()
            .map(|layer| layer.key.clone())
            .collect(),
        ..options
    };
    let (scene, cam) = crate::map_doc::build_scene_for_map(
        &map,
        &project,
        &source,
        &options,
        &Clock::from_ticks(0),
        false,
        false,
        false,
        None,
        (width as i32, height as i32),
        100,
    );
    let _ = cam;
    let cam = Camera::at(cam.x, cam.y, 100);
    let image = eostudio_render::rasterise(&scene, &source, width, height, cam);
    write_png(&out.join("banner.png"), width, height, &image.pixels);
    h.paint();
}

fn map_doc_default_center(key: &Key, project: &Project) -> (i32, i32) {
    let schema = project.map_schema().expect("map schema");
    let map = &project.map_documents[key];
    eostudio_render::map::default_view_center(schema, map)
}

fn banner_center(
    _project: &Project,
    _map: &eostudio_core::map_model::MapDocument,
) -> Option<(i32, i32)> {
    None
}

fn capture_theme(out: &Path, name: &str, theme: &str, scheme: &str) {
    let (mut h, _temp, _hooks, project) =
        open_demo(&format!("site-{name}"), 1024, 768, theme, scheme);
    let map_key = find_town_map(&project)
        .or_else(|| find_map_with_ground(&project))
        .expect("Aeven map");
    let doc = DocKey::Map(map_key.clone());
    open_doc(&mut h, doc.clone());
    w2_settle_thumbs(&mut h);
    close_bottom_docks(&mut h);
    center_map(&mut h, &doc, (57, 53));
    wait_for_minimap(&mut h);
    h.paint();
    let d = Director::new(h, name, Some(out), None);
    d.finish_still(out);
}

// ---------------------------------------------------------------------------
// Map, record and graphics scenes
// ---------------------------------------------------------------------------

fn palette_point(h: &mut Harness<App>, value: i32) -> Option<Point> {
    let palette = h.app().palette_dock.as_ref()?;
    let cell = palette.cell_center(value)?;
    let canvas = palette.canvas?;
    let rect = h.widget_rect(canvas)?;
    Some(Point::new(rect.x + cell.x, rect.y + cell.y))
}

fn layer_row_point(h: &Harness<App>, doc: &DocKey, layer: &LayerId) -> Point {
    let map = map_doc(h, doc);
    let index = map
        .layer_entries
        .iter()
        .position(|entry| &entry.id == layer)
        .unwrap_or_else(|| panic!("layer {layer:?} in the layer list"));
    let list = map.layers_ui.as_ref().expect("layer list");
    let rect = h.widget_rect(list.canvas).expect("layer list visible");
    Point::new(
        rect.x + rect.width / 2,
        rect.y
            + crate::map_edit::layers::HEADER_HEIGHT
            + index as i32 * crate::map_edit::layers::ROW_HEIGHT
            + crate::map_edit::layers::ROW_HEIGHT / 2,
    )
}

fn capture_map_paint(out: &Path) {
    let (mut h, _temp, _hooks, project) =
        open_demo("site-map-paint", 1024, 768, "Classic", "Windows Standard");
    let map_key = find_town_map(&project)
        .or_else(|| find_map_with_ground(&project))
        .expect("Aeven map");
    let doc = DocKey::Map(map_key.clone());
    open_doc(&mut h, doc.clone());
    w2_settle_thumbs(&mut h);
    close_bottom_docks(&mut h);
    // Auto-hide (unpin) the Project tree so only its edge tab strip remains
    // and the map canvas takes the freed width. Using the dock's auto-hide
    // state keeps its real pin button unpinned without opening a fly-out.
    let project_panel = h.app().project_panel;
    let dock_host = h.app().dock;
    assert!(
        h.ui().set_panel_auto_hidden(project_panel, true),
        "Project tree collapses to its auto-hide strip"
    );
    h.paint();
    h.paint();
    assert_eq!(
        h.ui()[dock_host].is_panel_pinned("project"),
        Some(false),
        "Project tree pin button reads unpinned"
    );
    assert!(
        h.ui()[dock_host].auto_hide_rect("project").is_some(),
        "Project tab strip sits on the left edge"
    );
    let schema = project.map_schema().expect("maps schema").clone();
    let map_schema = schema.map.as_ref().expect("map schema");
    let ground = map_schema.graphic_layers[0].key.clone();
    let objects = map_schema
        .graphic_layers
        .iter()
        .find(|layer| layer.key == "objects")
        .map(|layer| layer.key.clone())
        .unwrap_or_else(|| "objects".to_owned());
    h.send(Msg::Map(MapMsg::Edit {
        doc: doc.clone(),
        edit: MapEditMsg::SetActiveLayer(LayerId::Graphic(ground.clone())),
    }));
    // A 2-tile-wide brush makes the painted path a proper two-tile lane.
    h.send(Msg::View(crate::msg::ViewMsg::SetBrushShapePreset(2)));
    h.paint();
    w2_settle_thumbs(&mut h);
    // A park corner just south of Aeven's main street: the street runs along
    // y=48 and open grass fills the block below it.
    let scene_center = (57, 53);
    center_map(&mut h, &doc, scene_center);
    wait_for_minimap(&mut h);
    h.paint();
    let viewport_width = h
        .widget_rect(map_doc(&h, &doc).viewport)
        .expect("map viewport")
        .width;
    assert!(
        viewport_width > 480,
        "auto-hidden Project tree frees canvas width (got {viewport_width})"
    );

    let path_tile = 23;
    let palette_select = palette_point(&mut h, path_tile)
        .unwrap_or_else(|| panic!("palette cell for tile {path_tile}"));
    // Cursor path for the 2x2 brush: down from the street, then curve east.
    let curve_tiles = [
        (52, 48),
        (52, 49),
        (52, 50),
        (53, 51),
        (54, 52),
        (56, 52),
        (57, 52),
    ];
    let curve: Vec<Point> = curve_tiles
        .iter()
        .map(|&tile| map_tile_point(&h, &doc, tile))
        .collect();
    let line_target = map_tile_point(&h, &doc, (62, 52));
    let objects_row = layer_row_point(&h, &doc, &LayerId::Graphic(objects.clone()));
    let viewport = {
        let map = map_doc(&h, &doc);
        h.widget_rect(map.viewport).expect("map viewport")
    };
    let pan_from = Point::new(
        viewport.x + viewport.width / 2,
        viewport.y + viewport.height / 2,
    );
    let pan_to = Point::new(pan_from.x - 38, pan_from.y - 18);
    // Plants for the finished corner: the tree sits on the grass above the
    // path's far end, two bushes line the fence, and two flower pots stand in
    // a row along the path. All are in the first page of the Objects palette
    // (visible without scrolling) and none touches the crates.
    let planting = [
        (1, (60, 51)),
        (4, (55, 51)),
        (5, (57, 51)),
        (38, (60, 54)),
        (39, (61, 54)),
    ];

    let mut d = Director::new(h, "map-paint", Some(out), None);
    d.begin();
    // Pick the path tile.
    d.move_to(palette_select, Duration::from_millis(360));
    d.click();
    d.wait(Duration::from_millis(180));
    // Paint the curved path with a live stroke preview.
    d.move_to(curve[0], Duration::from_millis(320));
    d.wait(Duration::from_millis(120));
    d.drag_path(&curve, Duration::from_millis(820));
    d.wait(Duration::from_millis(160));
    // One Shift+click extends it in a straight line.
    d.h.hold_shift(true);
    d.move_to(line_target, Duration::from_millis(380));
    d.click();
    d.h.hold_shift(false);
    d.wait(Duration::from_millis(200));
    // Choose Objects and place the plants.
    d.move_to(objects_row, Duration::from_millis(360));
    d.click();
    d.wait(Duration::from_millis(320));
    for _ in 0..3 {
        d.h.paint();
        while d.h.wait_for_message(Duration::from_millis(10)) {}
    }
    for (value, tile) in planting {
        let palette = palette_point(&mut d.h, value)
            .unwrap_or_else(|| panic!("object palette cell for {value}"));
        d.move_to(palette, Duration::from_millis(300));
        d.click();
        d.wait(Duration::from_millis(160));
        let point = map_tile_point(&d.h, &doc, tile);
        d.move_to(point, Duration::from_millis(300));
        d.click();
        d.wait(Duration::from_millis(200));
    }
    // Pan a little so that the minimap follows, then park the pointer off the
    // map so the last frame has no object ghost under it.
    let neutral = layer_row_point(&d.h, &doc, &LayerId::Graphic(ground));
    d.move_to(pan_from, Duration::from_millis(260));
    d.pan_drag(pan_from, pan_to, Duration::from_millis(520));
    d.wait(Duration::from_millis(320));
    d.move_to(neutral, Duration::from_millis(320));
    d.wait(Duration::from_millis(420));
    d.hold_end(Duration::from_millis(1500));
    let host = d.h.app().dock;
    assert_eq!(
        d.h.ui()[host].is_panel_pinned("project"),
        Some(false),
        "the Project tab stays unpinned through the recording"
    );
    assert!(
        !d.h.ui()[host].is_flyout_open("project"),
        "no Project fly-out opens during the recording"
    );
    d.finish_recording();
}

fn wait_for_minimap(h: &mut Harness<App>) {
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let pending = h
            .app()
            .minimap_dock
            .as_ref()
            .is_some_and(|dock| dock.pending_colors);
        let drawn = h
            .app()
            .minimap_dock
            .as_ref()
            .is_some_and(|dock| dock.draw_count > 0);
        if !pending && drawn {
            break;
        }
        assert!(Instant::now() < deadline, "minimap did not draw");
        source.wait_idle();
        while h.wait_for_message(Duration::from_millis(10)) {}
        h.run_timers_after(crate::map_edit::minimap::COLOR_RETRY_INTERVAL);
        h.paint();
    }
}

fn warm_warp_picture(h: &mut Harness<App>, doc: &DocKey, tile: (i32, i32)) {
    center_map(h, doc, tile);
    let point = map_tile_point(h, doc, tile);
    h.pointer_move(point);
    let mut time = Duration::ZERO;
    for _ in 0..30 {
        time += Duration::from_millis(40);
        h.set_elapsed(time);
        h.run_due_timers();
        h.paint();
        while h.wait_for_message(Duration::from_millis(10)) {}
        if map_doc(h, doc).warp_picture_image_ready() {
            break;
        }
    }
    let deadline = Instant::now() + Duration::from_secs(15);
    while !map_doc(h, doc).warp_picture_image_ready() {
        assert!(
            Instant::now() < deadline,
            "warp destination picture timed out"
        );
        while h.wait_for_message(Duration::from_millis(20)) {}
        time += Duration::from_millis(40);
        h.set_elapsed(time);
        h.run_due_timers();
        h.paint();
    }
    h.pointer_leave();
    h.set_elapsed(Duration::ZERO);
    h.run_due_timers();
}

fn capture_map_warps(out: &Path) {
    let (mut h, _temp, _hooks, project) =
        open_demo("site-map-warps", 1800, 820, "Classic", "Windows Standard");
    let map_key = map_key_by_id(&project, 136);
    let doc = DocKey::Map(map_key.clone());
    open_doc(&mut h, doc.clone());
    w2_settle_thumbs(&mut h);
    close_bottom_docks(&mut h);
    let schema = project.map_schema().expect("maps schema").clone();
    let map = project.map_documents[&map_key].clone();
    let groups = crate::map_edit::warps::map_warp_groups(&project, &schema, &map_key, &map);
    let grocery_warp = (88, 34);
    // Stay in the top-right corner of the maze: show a multi-warp group near
    // the cross-map warp, then pan only a little to reach it.
    let dist2 = |a: (i32, i32), b: (i32, i32)| {
        let dx = i64::from(a.0 - b.0);
        let dy = i64::from(a.1 - b.1);
        dx * dx + dy * dy
    };
    let group_a = groups
        .groups()
        .iter()
        .filter(|group| group.local && group.warps.len() >= 2)
        .min_by_key(|group| {
            group
                .landing_tiles
                .iter()
                .map(|&tile| dist2(tile, grocery_warp))
                .min()
                .unwrap_or(i64::MAX)
        })
        .expect("local warp group near the cross-map warp")
        .clone();
    let warp_a = group_a
        .source_tiles
        .iter()
        .copied()
        .min_by_key(|&tile| {
            group_a
                .landing_tiles
                .iter()
                .map(|&landing| dist2(tile, landing))
                .min()
                .unwrap_or(i64::MAX)
        })
        .expect("warp source tile");
    let center_start = (
        (warp_a.0 + group_a.landing_tiles[0].0) / 2,
        (warp_a.1 + group_a.landing_tiles[0].1) / 2,
    );
    let group_b = groups
        .groups()
        .iter()
        .filter(|group| group.local && group.id != group_a.id)
        .min_by_key(|group| {
            let landing = group.landing_tiles.first().copied().unwrap_or(center_start);
            dist2(landing, center_start)
        })
        .expect("second local warp group")
        .clone();
    let warp_b = *group_b.source_tiles.first().expect("second warp source");
    center_map(&mut h, &doc, center_start);
    h.paint();
    // Warm the destination picture cache during setup so the recording stays deterministic.
    warm_warp_picture(&mut h, &doc, grocery_warp);
    center_map(&mut h, &doc, center_start);
    h.paint();

    let viewport = h
        .widget_rect(map_doc(&h, &doc).viewport)
        .expect("map viewport");
    let width = 1024i32;
    let height = 560i32;
    assert!(
        viewport.width >= width && viewport.height >= height,
        "map viewport {}x{} is too small for {width}x{height}",
        viewport.width,
        viewport.height
    );
    let region = Rect::new(
        viewport.x + (viewport.width - width) / 2,
        viewport.y + (viewport.height - height) / 2,
        width,
        height,
    );
    let point_a = map_tile_point(&h, &doc, warp_a);
    let point_b = map_tile_point(&h, &doc, warp_b);
    let mut d = Director::new(h, "map-warps", Some(out), Some(region));
    d.begin();
    d.move_to(point_a, Duration::from_millis(520));
    d.wait(Duration::from_millis(800));
    d.move_to(point_b, Duration::from_millis(520));
    d.wait(Duration::from_millis(800));
    // Pan across the maze to the one warp leading to another map, keeping
    // the drag inside the recorded picture and stopping as soon as the warp
    // sits comfortably inside it.
    let center = (region.x + region.width / 2, region.y + region.height / 2);
    for _ in 0..24 {
        let target_point = map_tile_point(&d.h, &doc, grocery_warp);
        let margin_x = 200;
        let margin_y = 120;
        if target_point.x >= region.x + margin_x
            && target_point.x <= region.x + region.width - margin_x
            && target_point.y >= region.y + margin_y
            && target_point.y <= region.y + region.height - margin_y
        {
            break;
        }
        let dx = target_point.x - center.0;
        let dy = target_point.y - center.1;
        let drag_x = dx.clamp(-700, 700);
        let drag_y = dy.clamp(-300, 300);
        let from = Point::new(center.0 + drag_x / 2, center.1 + drag_y / 2);
        let to = Point::new(center.0 - drag_x / 2, center.1 - drag_y / 2);
        d.pan_drag(from, to, Duration::from_millis(220));
        d.wait(Duration::from_millis(20));
    }
    let grocery_point = map_tile_point(&d.h, &doc, grocery_warp);
    d.move_to(grocery_point, Duration::from_millis(420));
    d.wait(Duration::from_millis(1500));
    d.hold_end(Duration::from_millis(1500));
    d.finish_recording();
}

fn capture_shop_witch(out: &Path) {
    let (mut h, _temp, _hooks, project) =
        open_demo("site-shop-witch", 1280, 768, "Classic", "Windows Standard");
    let shop = find_record(&project, "shops", "Witch");
    let doc = DocKey::Record {
        table: "shops".to_owned(),
        key: shop,
    };
    open_doc(&mut h, doc.clone());
    w2_settle_thumbs(&mut h);
    close_bottom_docks(&mut h);
    h.send(Msg::Editor(EditorMsg::SectionTab {
        doc: doc.clone(),
        tab: 0,
        section: 1,
    }));
    h.paint();
    h.paint();
    let help_height = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .map(|editor| editor.help_height.get())
        .unwrap_or(0);
    let region = usable_rect(doc_rect(&h, &doc));
    // Leave out the bottom help strip, whose small toggle button looks like a
    // cut-off scroll button in a cropped still.
    let region = Rect::new(
        region.x,
        region.y,
        region.width,
        (region.height - help_height).max(1) & !1,
    );
    let d = Director::new(h, "shop-witch", Some(out), Some(region));
    d.finish_still(out);
}

fn capture_schema_field(out: &Path) {
    let (mut h, _temp, _hooks, project) = open_demo(
        "site-schema-field",
        1280,
        768,
        "Classic",
        "Windows Standard",
    );
    let item_key = find_record(&project, "items", "Normal Sword");
    let item_doc = DocKey::Record {
        table: "items".to_owned(),
        key: item_key.clone(),
    };
    open_doc(&mut h, item_doc.clone());
    select_doc_tab(&mut h, &item_doc, "Stats");
    w2_settle_thumbs(&mut h);
    let schema_doc = DocKey::Schema("items".to_owned());
    open_doc(&mut h, schema_doc.clone());
    w2_settle_thumbs(&mut h);
    close_bottom_docks(&mut h);
    h.send(Msg::Schema(crate::msg::SchemaMsg::TabSelected {
        doc: schema_doc.clone(),
        index: crate::schema_doc::TAB_FIELDS,
    }));
    h.paint();
    h.paint();
    assert_eq!(
        schema_doc_state(&h, &schema_doc).active_tab,
        crate::schema_doc::TAB_FIELDS
    );
    assert_eq!(w2_editor(&h, &item_doc).active_tab_caption(), "Stats");

    let add_field_btn = schema_doc_state(&h, &schema_doc).add_field_btn;
    let add_field_point = widget_center(h.widget_rect(add_field_btn).expect("Add Field visible"));
    let region = doc_region_with_tabs(&mut h, &schema_doc);

    let mut d = Director::new(h, "schema-field", Some(out), Some(region));
    d.begin();
    d.wait(Duration::from_millis(450));
    d.move_to(add_field_point, Duration::from_millis(360));
    d.wait(Duration::from_millis(80));
    d.click();
    d.wait(Duration::from_millis(190));

    let (
        form,
        label_edit,
        name_edit,
        type_combo,
        group_combo,
        store_combo,
        ok,
        type_row,
        group_row,
        store_row,
    ) = {
        let dialog = schema_doc_state(&d.h, &schema_doc)
            .add_field_dialog
            .as_ref()
            .expect("Add Field dialog opens");
        let type_row = option_row(&dialog.type_options, "Whole number (0 to 252)");
        let group_row = option_row(&dialog.group_options, "Stats");
        let store_row = option_row(&dialog.store_options, "Vanilla");
        (
            dialog.form,
            dialog.label_edit,
            dialog.name_edit,
            dialog.type_combo,
            dialog.group_combo,
            dialog.store_combo,
            dialog.ok,
            type_row,
            group_row,
            store_row,
        )
    };
    let label_point = widget_center(d.h.widget_rect(label_edit).expect("Label edit visible"));
    d.move_to(label_point, Duration::from_millis(360));
    d.wait(Duration::from_millis(100));
    d.click();
    d.wait(Duration::from_millis(120));
    assert!(d.h.has_focus(label_edit), "Label edit takes focus");
    d.type_text("Mana Regen", 14.0);
    d.wait(Duration::from_millis(300));
    assert_eq!(d.h.ui()[label_edit].text(), "Mana Regen");
    assert_eq!(d.h.ui()[name_edit].text(), "mana_regen", "Name fills in");

    d.choose_combo_option(type_combo, form, type_row, "Whole number (0 to 252)");
    d.choose_combo_option(group_combo, form, group_row, "Stats");
    d.choose_combo_option(store_combo, form, store_row, "Vanilla");
    d.wait(Duration::from_millis(300));

    let ok_point = widget_center(d.h.widget_rect(ok).expect("Add Field button visible"));
    d.move_to(ok_point, Duration::from_millis(300));
    d.wait(Duration::from_millis(80));
    d.click();
    d.wait(Duration::from_millis(360));
    assert!(
        schema_doc_state(&d.h, &schema_doc)
            .add_field_dialog
            .is_none(),
        "Add Field closes and adds the field"
    );

    let fields_grid = schema_doc_state(&d.h, &schema_doc).fields_grid;
    let new_row = schema_doc_state(&d.h, &schema_doc)
        .field_rows
        .iter()
        .position(|meta| meta.path.to_string() == "mana_regen")
        .expect("new Mana Regen row");
    assert!(
        d.h.ui()[fields_grid]
            .cell(new_row, crate::schema_doc::FIELD_COL_STORED)
            .contains("Vanilla"),
        "the new row shows Vanilla in Store in File"
    );
    let grid_rect = d.h.widget_rect(fields_grid).expect("Fields grid visible");
    let row_cell = d.h.ui()[fields_grid]
        .cell_bounds(new_row, crate::schema_doc::FIELD_COL_NAME)
        .expect("new row visible");
    assert!(
        row_cell.y >= 0 && row_cell.y + row_cell.height <= grid_rect.height,
        "new row {new_row} scrolled into view: {row_cell:?} in {grid_rect:?}"
    );
    let row_point = Point::new(
        grid_rect.x + row_cell.x + row_cell.width / 2,
        grid_rect.y + row_cell.y + row_cell.height / 2,
    );
    d.move_to(row_point, Duration::from_millis(260));
    d.wait(Duration::from_millis(620));

    // Adding the field rebuilt the item document, which moved its dock tab.
    let item_tab_point = doc_tab_point(&mut d.h, &item_doc);
    d.move_to(item_tab_point, Duration::from_millis(340));
    d.wait(Duration::from_millis(100));
    d.click();
    d.wait(Duration::from_millis(420));
    let dock = d.h.app().dock;
    let active_document = d.h.ui()[dock].active_document_id();
    assert_eq!(
        active_document,
        Some(item_doc.panel_id().as_str()),
        "clicking the item tab activates the item"
    );
    assert_eq!(w2_editor(&d.h, &item_doc).active_tab_caption(), "Stats");

    let editor = w2_editor(&d.h, &item_doc);
    let field_path = eostudio_core::edit::FieldPath::new("mana_regen");
    let binding = editor
        .fields
        .get(&field_path)
        .expect("item form has Mana Regen");
    let field_rect_now = |h: &Harness<App>| -> Option<Rect> {
        match binding {
            crate::editor::record::FieldBinding::IntSpin { widget } => h.widget_rect(*widget),
            crate::editor::record::FieldBinding::IntEdit { widget } => h.widget_rect(*widget),
            other => panic!("Mana Regen field widget: {other:?}"),
        }
    };
    let scroll = editor.scroll;
    let scroll_rect =
        d.h.widget_rect(scroll)
            .expect("item tab scroll box visible");
    let visible = |h: &Harness<App>| {
        field_rect_now(h)
            .is_some_and(|rect| rect.y >= scroll_rect.y && rect.bottom() <= scroll_rect.bottom())
    };
    if !visible(&d.h) {
        let scroll_point = widget_center(scroll_rect);
        d.move_to(scroll_point, Duration::from_millis(200));
        for _ in 0..8 {
            if visible(&d.h) {
                break;
            }
            d.wheel_notches(-1, 80);
        }
    }
    let field_rect = match binding {
        crate::editor::record::FieldBinding::IntSpin { widget } => {
            d.h.widget_rect(*widget).expect("Mana Regen spin visible")
        }
        crate::editor::record::FieldBinding::IntEdit { widget } => {
            d.h.widget_rect(*widget).expect("Mana Regen edit visible")
        }
        other => panic!("Mana Regen field widget: {other:?}"),
    };
    let field_point = widget_center(field_rect);
    d.move_to(field_point, Duration::from_millis(340));
    d.wait(Duration::from_millis(120));
    d.click();
    d.wait(Duration::from_millis(120));
    d.press_key(bevel::Key::Char('a'), command_modifiers());
    d.wait(Duration::from_millis(80));
    d.type_text("12", 11.0);
    d.wait(Duration::from_millis(100));
    d.press_key(bevel::Key::Enter, Modifiers::NONE);
    d.press_key(bevel::Key::Right, Modifiers::NONE);
    d.wait(Duration::from_millis(200));
    {
        let open = d.h.app().open.as_ref().expect("project open");
        assert_eq!(
            open.project.tables["items"][&item_key].get("mana_regen"),
            Some(&eostudio_core::record::Value::Int(12)),
            "Mana Regen stores 12"
        );
    }
    d.hold_end(Duration::from_millis(2000));
    d.finish_recording_on_last_frame();
}

fn arena_doc_state<'a>(h: &'a Harness<App>, doc: &DocKey) -> &'a crate::arena_doc::ArenaUi {
    h.app()
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .and_then(|editor| editor.arena.as_deref())
        .expect("arena page open")
}

fn arena_screen_point(h: &Harness<App>, doc: &DocKey, tile: (i32, i32)) -> Point {
    let arena = arena_doc_state(h, doc);
    let overlay = h
        .widget_rect(arena.overlay)
        .expect("arena map overlay visible");
    let (sx, sy) = arena.tile_screen_point(tile);
    Point::new(overlay.x + sx, overlay.y + sy)
}

fn arena_list_row_point(h: &mut Harness<App>, doc: &DocKey, row: usize) -> Point {
    let list = arena_doc_state(h, doc).list;
    let rect = h.widget_rect(list).expect("arena places list visible");
    let row_height = h.ui()[list]
        .fixed_row_height()
        .unwrap_or(crate::list_style::TEXT_ROW_HEIGHT);
    let metrics = h.ui().theme_metrics();
    let border = metrics.field_border.max(0);
    let header = metrics.header_height;
    Point::new(
        rect.x + rect.width / 2,
        rect.y + border + header + row as i32 * row_height + row_height / 2,
    )
}

fn arena_tile_is_wall(project: &Project, map_key: &Key, tile: (i32, i32)) -> bool {
    let Some(schema) = project.map_schema() else {
        return false;
    };
    let Some(map) = project.map_documents.get(map_key) else {
        return false;
    };
    let Some(value) = eostudio_core::map_model::spec_i32_at(map, schema, tile.0, tile.1) else {
        return false;
    };
    let variant = eostudio_core::map_model::spec_variant(schema, value).unwrap_or("");
    let glyph = eostudio_core::map_model::spec_attr_str(schema, value, "glyph").unwrap_or("");
    variant.eq_ignore_ascii_case("wall") || glyph.eq_ignore_ascii_case("wall")
}

fn arena_tile_in_map(project: &Project, map_key: &Key, tile: (i32, i32)) -> bool {
    let Some(schema) = project.map_schema() else {
        return false;
    };
    let Some(map) = project.map_documents.get(map_key) else {
        return false;
    };
    tile.0 >= 0
        && tile.1 >= 0
        && tile.0 <= eostudio_core::map_model::map_width(map, schema)
        && tile.1 <= eostudio_core::map_model::map_height(map, schema)
}

fn capture_arena_move(out: &Path) {
    let (mut h, _temp, _hooks, project) = open_demo_with_project(
        "site-arena-move",
        1024,
        768,
        "Classic",
        "Windows Standard",
        |project| {
            let mut conflicts = eostudio_formats::ConflictCounts::default();
            let mut warnings = Vec::new();
            let mut losses =
                eostudio_formats::loss::LossReport::new("site", "builtin arenas", "project");
            let count = eostudio_formats::arenas::import_builtin_arenas(
                project,
                eostudio_formats::ConflictPolicy::Skip,
                &mut conflicts,
                &mut warnings,
                &mut losses,
            );
            assert_eq!(count, 5, "the five original arenas are imported");
        },
    );
    let arena_key = find_record(&project, "arenas", "PVP Main Arena");
    let doc = DocKey::Record {
        table: "arenas".to_owned(),
        key: arena_key.clone(),
    };
    open_doc(&mut h, doc.clone());
    w2_settle_thumbs(&mut h);
    close_bottom_docks(&mut h);
    let project_panel = h.app().project_panel;
    assert!(
        h.ui().set_panel_auto_hidden(project_panel, true),
        "Project tree collapses to its auto-hide strip"
    );
    h.paint();
    h.paint();

    let schema = project.schema("arenas").expect("arenas schema").clone();
    let record = project.tables["arenas"][&arena_key].clone();
    let places = eostudio_formats::arenas::extract(&schema, &record, 0).places;
    let row = 1usize;
    let place = places.get(row).copied().expect("second arena place");
    let from_tile = (place.from_x as i32, place.from_y as i32);
    let to_tile = (place.to_x as i32, place.to_y as i32);
    let map_key = project
        .lock
        .table("maps")
        .and_then(|lock| lock.key_of(46))
        .cloned()
        .or_else(|| arena_doc_state(&h, &doc).map_key.clone())
        .expect("arena map");

    // A nearby open tile, clear of every other marker and well inside the view.
    let endpoints: Vec<(i32, i32)> = places
        .iter()
        .flat_map(|place| {
            [
                (place.from_x as i32, place.from_y as i32),
                (place.to_x as i32, place.to_y as i32),
            ]
        })
        .collect();
    let overlay = h
        .widget_rect(arena_doc_state(&h, &doc).overlay)
        .expect("arena map overlay");
    let mut target_tile = None;
    for (dx, dy) in [
        (2, 0),
        (-2, 0),
        (0, -2),
        (0, 2),
        (2, -2),
        (-2, 2),
        (3, 0),
        (-3, 0),
        (1, 0),
        (-1, 0),
        (0, -1),
        (0, 1),
    ] {
        let candidate = (to_tile.0 + dx, to_tile.1 + dy);
        if !arena_tile_in_map(&project, &map_key, candidate)
            || arena_tile_is_wall(&project, &map_key, candidate)
            || endpoints.contains(&candidate)
        {
            continue;
        }
        let point = arena_screen_point(&h, &doc, candidate);
        if point.x > overlay.x + 24
            && point.x < overlay.right() - 24
            && point.y > overlay.y + 24
            && point.y < overlay.bottom() - 24
        {
            target_tile = Some(candidate);
            break;
        }
    }
    let target_tile = target_tile.expect("an open, visible tile to drag the arena tile to");
    let start_point = arena_screen_point(&h, &doc, to_tile);
    assert!(
        start_point.x > overlay.x
            && start_point.x < overlay.right()
            && start_point.y > overlay.y
            && start_point.y < overlay.bottom(),
        "blue arena tile {to_tile:?} is visible at {start_point:?} in {overlay:?}"
    );
    let target_point = arena_screen_point(&h, &doc, target_tile);
    let list_point = arena_list_row_point(&mut h, &doc, row);
    {
        let list = arena_doc_state(&h, &doc).list;
        assert_eq!(
            h.ui()[list].selected(),
            Some(0),
            "the first place starts selected"
        );
    }

    let mut d = Director::new(h, "arena-move", Some(out), None);
    d.begin();
    d.wait(Duration::from_millis(300));
    // Select the second place in the list.
    d.move_to(list_point, Duration::from_millis(620));
    d.wait(Duration::from_millis(180));
    d.click();
    d.wait(Duration::from_millis(420));
    {
        let list = arena_doc_state(&d.h, &doc).list;
        assert_eq!(
            d.h.ui()[list].selected(),
            Some(row),
            "clicking the list selects its place"
        );
    }
    // Pick up its blue arena tile and drag it to the open tile.
    d.move_to(start_point, Duration::from_millis(760));
    d.wait(Duration::from_millis(320));
    d.drag(start_point, target_point, Duration::from_millis(1100));
    d.wait(Duration::from_millis(650));
    {
        let open = d.h.app().open.as_ref().expect("project open");
        let record = open.project.tables["arenas"][&arena_key].clone();
        let schema = open.project.schema("arenas").expect("schema").clone();
        let moved = eostudio_formats::arenas::extract(&schema, &record, 0).places[row];
        assert_eq!(
            (moved.from_x as i32, moved.from_y as i32),
            from_tile,
            "dragging the arena tile leaves the waiting tile alone"
        );
        assert_eq!(
            (moved.to_x as i32, moved.to_y as i32),
            target_tile,
            "the arena tile moves to the dropped tile"
        );
    }
    let list = arena_doc_state(&d.h, &doc).list;
    assert_eq!(
        d.h.ui()[list].item(row).text(2),
        format!("{}, {}", target_tile.0, target_tile.1),
        "the places list follows the drag"
    );
    // Rest on the updated list row, then hold the finished state.
    d.move_to(list_point, Duration::from_millis(700));
    d.wait(Duration::from_millis(500));
    d.hold_end(Duration::from_millis(1500));
    let dock = d.h.app().dock;
    assert_eq!(
        d.h.ui()[dock].is_panel_pinned("project"),
        Some(false),
        "the Project tab stays unpinned through the recording"
    );
    assert!(
        !d.h.ui()[dock].is_flyout_open("project"),
        "no Project fly-out opens during the recording"
    );
    d.finish_recording();
}

fn capture_schema_layers(out: &Path) {
    let (mut h, _temp, _hooks, _project) = open_demo(
        "site-schema-layers",
        1280,
        768,
        "Classic",
        "Windows Standard",
    );
    let schema_doc = DocKey::Schema("maps".to_owned());
    open_doc(&mut h, schema_doc.clone());
    w2_settle_thumbs(&mut h);
    close_bottom_docks(&mut h);
    let layers_tab = schema_doc_state(&h, &schema_doc)
        .tab_captions
        .iter()
        .position(|caption| *caption == "Layers")
        .expect("Maps schema has a Layers page");
    h.send(Msg::Schema(crate::msg::SchemaMsg::TabSelected {
        doc: schema_doc.clone(),
        index: layers_tab,
    }));
    h.paint();
    h.paint();
    let add_objects = schema_doc_state(&h, &schema_doc)
        .layers
        .as_ref()
        .expect("layers page")
        .add_objects_btn;
    h.click_widget(add_objects);
    h.paint();
    h.paint();
    let ok = schema_doc_state(&h, &schema_doc)
        .layers
        .as_ref()
        .expect("layers page")
        .dialog
        .as_ref()
        .expect("Add Objects dialog")
        .ok;
    h.type_text("Lights");
    h.paint();
    h.paint();
    h.click_widget(ok);
    h.paint();
    h.paint();
    h.paint();
    {
        let open = h.app().open.as_ref().expect("project open");
        let schema = open.project.schema("maps").expect("maps schema");
        let layer = schema.entity_layer("lights").expect("Lights layers added");
        assert_eq!(layer.label, "Lights");
        let layers = schema_doc_state(&h, &schema_doc)
            .layers
            .as_ref()
            .expect("layers page");
        let selected = layers.selected.as_ref().expect("new layer selected");
        assert_eq!(
            (selected.kind, selected.key.as_str()),
            (crate::schema_doc::layers::LayerKind::Objects, "lights"),
            "the new Lights object layer is selected"
        );
    }
    let region = doc_region_with_tabs(&mut h, &schema_doc);
    let d = Director::new(h, "schema-layers", Some(out), Some(region));
    d.finish_still(out);
}

fn quest_named(project: &Project, name: &str) -> Key {
    project
        .quests
        .iter()
        .find(|(_, source)| {
            source
                .text
                .to_ascii_lowercase()
                .contains(&name.to_ascii_lowercase())
        })
        .map(|(key, _)| key.clone())
        .unwrap_or_else(|| panic!("quest containing {name:?} was not found"))
}

fn wait_graph_ready(h: &mut Harness<App>, doc: &DocKey) {
    for _ in 0..80 {
        h.paint();
        let ready = h
            .app()
            .documents
            .iter()
            .find(|document| &document.key == doc)
            .and_then(|document| document.quest.as_ref())
            .is_some_and(|quest| quest.graph_fitted && quest.graph_size.0 > 700);
        if ready {
            h.paint();
            return;
        }
        let _ = h.wait_for_message(Duration::from_millis(10));
    }
    panic!("state graph did not lay out");
}

fn capture_quest_graph(out: &Path) {
    let (mut h, _temp, _hooks, project) =
        open_demo("site-quest-graph", 1280, 768, "Classic", "Windows Standard");
    let key = quest_named(&project, "Pirate Quest");
    let doc = DocKey::Quest(key);
    open_doc(&mut h, doc.clone());
    w2_settle_thumbs(&mut h);
    close_bottom_docks(&mut h);
    h.send(Msg::Quest(QuestMsg::TabSelected {
        doc: doc.clone(),
        index: 1,
    }));
    wait_graph_ready(&mut h, &doc);
    close_bottom_docks(&mut h);
    h.paint();
    let region = usable_rect(doc_rect(&h, &doc));
    let d = Director::new(h, "quest-graph", Some(out), Some(region));
    d.finish_still(out);
}

fn capture_npc_library(out: &Path) {
    let (mut h, _temp, _hooks, project) =
        open_demo("site-npc-library", 1280, 768, "Classic", "Windows Standard");
    let doc = DocKey::Gfx("gfx021".to_owned());
    open_doc(&mut h, doc.clone());
    w2_settle_thumbs(&mut h);
    let entries = project.gfx_ids("gfx021").into_iter().collect::<Vec<_>>();
    let grouped = gfx_lib::group_entries("gfx021", &entries);
    let preferred = ["Witch", "Ayla", "Adventurer", "Fairy"];
    let chosen = preferred
        .iter()
        .find_map(|name| {
            grouped.iter().position(|entry| {
                crate::display::gfx_subject_title(Some(&project), "gfx021", entry.id)
                    .eq_ignore_ascii_case(name)
            })
        })
        .or_else(|| {
            grouped.iter().position(|entry| {
                !crate::display::gfx_subject_title(Some(&project), "gfx021", entry.id)
                    .starts_with("NPC graphic")
            })
        })
        .unwrap_or(0);
    h.send(Msg::Gfx(GfxMsg::DocSelect {
        doc: doc.clone(),
        row: chosen,
    }));
    h.paint();
    h.paint();
    close_bottom_docks(&mut h);
    w2_settle_thumbs(&mut h);
    let region = usable_rect(doc_rect(&h, &doc));
    let d = Director::new(h, "npc-library", Some(out), Some(region));
    d.finish_still(out);
}

fn find_map_named(project: &Project, name: &str) -> Option<Key> {
    let schema = project.map_schema()?;
    project
        .map_documents
        .iter()
        .find(|(_, map)| {
            map_model::map_name(map, schema)
                .trim()
                .eq_ignore_ascii_case(name)
        })
        .map(|(key, _)| key.clone())
}

fn git_command_with(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_CONFIG_GLOBAL", null_config_path())
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "Mapper")
        .env("GIT_AUTHOR_EMAIL", "mapper@example.invalid")
        .env("GIT_COMMITTER_NAME", "Mapper")
        .env("GIT_COMMITTER_EMAIL", "mapper@example.invalid")
        .env("GIT_AUTHOR_DATE", "2026-01-05T12:00:00+0000")
        .env("GIT_COMMITTER_DATE", "2026-01-05T12:00:00+0000")
        .output()
        .unwrap_or_else(|error| panic!("run git {}: {error}", args.join(" ")));
    assert!(
        output.status.success(),
        "git {} failed: {}",
        args.join(" "),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn init_capture_repo(repo: &Path) {
    fs::create_dir_all(repo).expect("create repo folder");
    git_command_with(repo, &["init", "-b", "main"]);
    git_command_with(repo, &["config", "core.autocrlf", "false"]);
    git_command_with(repo, &["config", "user.name", "Mapper"]);
    git_command_with(repo, &["config", "user.email", "mapper@example.invalid"]);
}

fn wait_app_project(h: &mut Harness<App>, path: &Path) {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        while h.wait_for_message(Duration::ZERO) {}
        if h.app().open.as_ref().is_some_and(|open| open.path == path) {
            return;
        }
        assert!(Instant::now() < deadline, "project load timed out");
        let _ = h.wait_for_message(Duration::from_millis(30));
    }
}

fn wait_git_ready(h: &mut Harness<App>) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        while h.wait_for_message(Duration::ZERO) {}
        let git = &h.app().git;
        if git.checked && git.status_task.is_none() && git.network_task.is_none() {
            break;
        }
        assert!(Instant::now() < deadline, "git status timed out");
        let _ = h.wait_for_message(Duration::from_millis(30));
    }
}

fn capture_git_map_diff(out: &Path) {
    let server = eostudio_testdata::server().expect("site capture: server test data missing");
    let client_dir = eostudio_testdata::client().expect("site capture: client test data missing");
    let temp = TempDir::new("site-git-map-diff");
    let config = temp.path.join("config");
    let repo = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config dir");
    super::fixture::materialize_client_full(&server, &client_dir, &repo);
    {
        let manifest = repo.join("eostudio.toml");
        let text = fs::read_to_string(&manifest).expect("read demo manifest");
        assert!(text.contains("A4 Test Project"), "fixture manifest name");
        fs::write(&manifest, text.replace("A4 Test Project", "My World"))
            .expect("rename demo project");
    }
    init_capture_repo(&repo);
    git_command_with(&repo, &["add", "-A"]);
    git_command_with(&repo, &["commit", "-m", "World data"]);

    let root = repo.to_string_lossy().into_owned();
    let mut project = Project::load(&NativeFs, &root).expect("load demo project for git scene");
    let map_key = find_map_named(&project, "Aeven")
        .or_else(|| find_town_map(&project))
        .expect("Aeven map");
    let schema = project.map_schema().expect("maps schema").clone();
    let center = {
        let map = &project.map_documents[&map_key];
        eostudio_render::map::default_view_center(&schema, map)
    };
    let spawn_fields = schema
        .map
        .as_ref()
        .and_then(|map| map.entity_layers.iter().find(|layer| layer.key == "spawns"))
        .map(|layer| layer.fields.clone())
        .expect("spawns layer fields");
    let map = project
        .map_document_mut(&map_key)
        .expect("Aeven map mutable");
    let mut changed_tiles = 0;
    if let Some(ground) = map.graphic_layers.get_mut("ground") {
        let mut best: Option<(i32, (i32, i32), i32)> = None;
        for row in &ground.rows {
            for tile in &row.tiles {
                if tile.graphic == 0 {
                    continue;
                }
                let dist = (tile.x - center.0).abs() + (row.y - center.1).abs();
                if dist <= 2 && best.is_none_or(|(old, _, _)| dist < old) {
                    best = Some((dist, (tile.x, row.y), tile.graphic));
                }
            }
        }
        if let Some((_, (tx, ty), graphic)) = best
            && let Some(tile) = ground
                .rows
                .iter_mut()
                .find(|row| row.y == ty)
                .and_then(|row| row.tiles.iter_mut().find(|tile| tile.x == tx))
        {
            tile.graphic = if graphic == 295 { 23 } else { 295 };
            changed_tiles += 1;
        }
    }
    assert_eq!(changed_tiles, 1, "one changed ground tile for the diff");
    if let Some(spawns) = map.entity_layers.get_mut("spawns") {
        let mut best: Option<(i32, usize)> = None;
        for (index, spawn) in spawns.iter().enumerate() {
            let Some((x, y)) = map_model::entity_coord(&spawn_fields, spawn) else {
                continue;
            };
            let dist = (x - center.0).abs() + (y - center.1).abs();
            if dist <= 8 && best.is_none_or(|(old, _)| dist < old) {
                best = Some((dist, index));
            }
        }
        let (_, index) = best.expect("a spawn near the map center");
        let spawn = &mut spawns[index];
        let (x, y) = map_model::entity_coord(&spawn_fields, spawn).expect("spawn coords");
        let x_name = spawn_fields
            .iter()
            .find(|field| {
                field
                    .roles
                    .iter()
                    .any(|role| matches!(role, Role::CoordX(_)))
            })
            .map(|field| field.name.clone())
            .unwrap_or_else(|| "x".to_owned());
        let y_name = spawn_fields
            .iter()
            .find(|field| {
                field
                    .roles
                    .iter()
                    .any(|role| matches!(role, Role::CoordY(_)))
            })
            .map(|field| field.name.clone())
            .unwrap_or_else(|| "y".to_owned());
        spawn.insert(x_name, Value::Int(i64::from(x + 1)));
        spawn.insert(y_name, Value::Int(i64::from(y)));
    }
    project
        .save(&NativeFs, &root)
        .expect("save one changed map");

    let hooks = TestHooks::set(Some(config), Some(repo.clone()));
    Settings {
        theme: "Classic".to_owned(),
        color_scheme: "Windows Standard".to_owned(),
        reopen_last_project: false,
        show_start_page_on_open: false,
        ..Settings::default()
    }
    .save()
    .expect("save git scene settings");
    let mut h = Harness::<App>::new(1280, 768).expect("a GPU adapter");
    h.use_virtual_clock();
    wait_app_project(&mut h, &repo);
    let form = h.app().form;
    {
        let __r = h.ui().form_rect(form).unwrap_or_default();
        h.ui().set_form_bounds(form, __r.x, __r.y, 1280, 768)
    };
    maximize_main_form(&mut h);
    dismiss_link_prompt(&mut h);
    wait_git_ready(&mut h);
    h.paint();
    let map_path = format!("maps/{}.toml", map_key.as_str());
    let diff_doc = DocKey::GitDiff {
        path: map_path,
        from: Some("HEAD".to_owned()),
        to: None,
    };
    open_doc(&mut h, diff_doc.clone());
    w2_settle_thumbs(&mut h);
    close_bottom_except_git(&mut h);
    wait_git_ready(&mut h);
    h.paint();
    let doc = doc_rect(&h, &diff_doc);
    let git = h.app().git_panel;
    let git_rect = h.widget_rect(git).expect("Git panel visible");
    let region = usable_rect(Rect::new(
        doc.x,
        doc.y,
        doc.width,
        git_rect.bottom().max(doc.bottom()) - doc.y,
    ));
    let d = Director::new(h, "git-map-diff", Some(out), Some(region));
    d.finish_still(out);
    let _hooks = hooks;
}

fn quest_memo_handle(h: &Harness<App>, doc: &DocKey) -> bevel::Handle<bevel::Memo<Msg>> {
    h.app()
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .and_then(|document| document.quest.as_ref())
        .map(|quest| quest.memo)
        .expect("quest document open")
}

fn memo_point(
    h: &mut Harness<App>,
    memo: bevel::Handle<bevel::Memo<Msg>>,
    text: &str,
    token: &str,
) -> Point {
    let byte = text
        .find(token)
        .unwrap_or_else(|| panic!("text {token:?} in quest source"));
    let start_char = text[..byte].chars().count();
    let end_char = start_char + token.chars().count();
    let widget = h.widget_rect(memo).expect("quest memo visible");
    let start = h.ui()[memo]
        .caret_rect_at(start_char)
        .expect("caret at token start");
    let end = h.ui()[memo]
        .caret_rect_at(end_char)
        .expect("caret at token end");
    Point::new(
        widget.x + (start.x + end.x) / 2,
        widget.y + start.y + start.height / 2,
    )
}

fn capture_quest_typing(out: &Path) {
    let source = r#"// The Lantern Festival
main
{
	questname "The Lantern Festival"
	version 2
}

state begin
{
	desc "Talk to the Adventurer"
	action AddNpcText(@npc:adventurer, "Good evening! Could you help light the lanterns?")
	action GiveItem(@item:small_health_potion, 2)
	rule InputNpc(1) goto lanterns
}

state lanterns
{
	desc "Bring oil to the town square"
	action AddNpcText(@npc:adventurer, "The wicks are dry. Bring some oil and we can begin.")
	action GiveItem(@item:gold, 1)
	rule InputNpc(1) goto finish
	rule InputNpc(2) goto gate
}

state gate
{
	desc "Light the east gate"
	action ShowHint("East gate lit")
	action AddNpcChat(@npc:adventurer, "That is one.")
	rule InputNpc(1) goto square
}

state square
{
	desc "Light the market square"
	action ShowHint("Market square lit")
	action AddNpcChat(@npc:adventurer, "Two. Keep going.")
	rule InputNpc(1) goto docks
}

state docks
{
	desc "Light the docks"
	action ShowHint("Docks lit")
	action AddNpcChat(@npc:adventurer, "Three. Almost there.")
	rule InputNpc(1) goto tower
}

state tower
{
	desc "Light the tower window"
	action ShowHint("Tower lit")
	action AddNpcChat(@npc:adventurer, "Four. One more.")
	rule InputNpc(1) goto finish
}

state finish
{
	desc "All lanterns lit"
	action AddNpcText(@npc:adventurer, "Thank you! The whole town is glowing.")
	action GiveItem(@item:gold, 20)
	action End()
}
"#;
    let source_for_setup = source.to_owned();
    let (mut h, _temp, _hooks, _project) = open_demo_with(
        "site-quest-typing",
        1280,
        768,
        "Classic",
        "Windows Standard",
        move |project_dir| {
            let quests = project_dir.join("quests");
            fs::create_dir_all(&quests).expect("create quests folder");
            fs::write(quests.join("festival.eqf"), source_for_setup).expect("write quest");
        },
    );
    let key = Key::new("festival").expect("quest key");
    let doc = DocKey::Quest(key);
    open_doc(&mut h, doc.clone());
    w2_settle_thumbs(&mut h);
    close_bottom_docks(&mut h);
    let memo = quest_memo_handle(&h, &doc);
    h.paint();
    let source_now = h.ui()[memo].text().to_owned();
    let previous_line = "action GiveItem(@item:small_health_potion, 2)";
    let rule_line = "rule InputNpc(1) goto lanterns";
    assert!(source_now.contains(rule_line), "custom quest source loaded");
    assert!(
        source_now.contains(previous_line),
        "line before rule exists"
    );
    let previous_point = memo_point(&mut h, memo, &source_now, previous_line);
    let region = usable_rect(doc_rect(&h, &doc));
    // Park the pointer on the header's right margin while typing so it never
    // sits over the script text or a control.
    let park = Point::new(region.x + region.width - 6, region.y + 15);
    let mut d = Director::new(h, "quest-typing", Some(out), Some(region));
    d.begin();
    d.move_to(previous_point, Duration::from_millis(380));
    d.click();
    d.wait(Duration::from_millis(140));
    // Put the caret at the very end of the line before the rule.
    d.press_key(bevel::Key::End, Modifiers::NONE);
    d.wait(Duration::from_millis(140));
    d.move_to(park, Duration::from_millis(280));
    d.wait(Duration::from_millis(160));
    d.press_key(bevel::Key::Enter, Modifiers::NONE);
    d.wait(Duration::from_millis(180));
    d.type_text("action GiveItem(", 18.0);
    d.wait(Duration::from_millis(450));
    assert!(
        d.h.ui()[memo].completion_open(),
        "typing GiveItem( opens item completion"
    );
    d.type_text("gol", 11.0);
    d.wait(Duration::from_millis(300));
    d.press_key(bevel::Key::Enter, Modifiers::NONE);
    d.wait(Duration::from_millis(380));
    d.type_text(", 5)", 13.0);
    d.wait(Duration::from_millis(450));
    let after = d.h.ui()[memo].text().to_owned();
    let expected_line = "\taction GiveItem(@item:gold, 5)";
    assert!(
        after.contains(&format!("{expected_line}\n\t{rule_line}")),
        "typed action line sits tidy above the rule: {after}"
    );
    let finish_point = memo_point(&mut d.h, memo, &after, "finish");
    d.ctrl_down();
    d.move_to(finish_point, Duration::from_millis(480));
    d.wait(Duration::from_millis(420));
    d.click();
    d.wait(Duration::from_millis(320));
    d.ctrl_up();
    d.wait(Duration::from_millis(650));
    d.hold_end(Duration::from_millis(1500));
    d.finish_recording();
}

fn paint_doc_handle<'a>(
    h: &'a Harness<App>,
    doc: &DocKey,
) -> &'a crate::gfx_paint_doc::GfxPaintDocument {
    h.app()
        .documents
        .iter()
        .find(|document| document.key == *doc)
        .and_then(|document| document.paint.as_ref())
        .expect("paint document open")
}

fn find_paint_pixel(
    image: &eostudio_egf::bitmap::Rgba8Image,
    predicate: impl Fn([u8; 4]) -> bool,
) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    for y in 0..image.height {
        for x in 0..image.width {
            let at = ((y * image.width + x) * 4) as usize;
            let Some(pixel) = image.pixels.get(at..at + 4) else {
                continue;
            };
            let rgba = [pixel[0], pixel[1], pixel[2], pixel[3]];
            if predicate(rgba) {
                out.push((x, y));
            }
        }
    }
    out
}

fn paint_canvas_point(h: &Harness<App>, doc: &DocKey, x: u32, y: u32) -> Point {
    let paint = paint_doc_handle(h, doc);
    let local = paint.canvas_point_for_pixel(x, y);
    let rect = h.widget_rect(paint.canvas).expect("paint canvas");
    Point::new(rect.x + local.x, rect.y + local.y)
}

fn paint_swatch_point(h: &Harness<App>, doc: &DocKey, color: [u8; 3]) -> Point {
    let paint = paint_doc_handle(h, doc);
    let local = paint
        .palette_swatch_point(color)
        .unwrap_or_else(|| panic!("palette swatch {color:?}"));
    let rect = h.widget_rect(paint.palette_canvas).expect("palette canvas");
    Point::new(rect.x + local.x, rect.y + local.y)
}

fn paint_tool_point(h: &Harness<App>, doc: &DocKey, tool: PaintTool) -> Point {
    let paint = paint_doc_handle(h, doc);
    let button = paint
        .buttons
        .tools
        .iter()
        .find(|(candidate, _)| *candidate == tool)
        .map(|(_, button)| *button)
        .unwrap_or_else(|| panic!("paint tool {tool:?} button"));
    let rect = h.widget_rect(button).expect("paint tool button");
    Point::new(rect.x + rect.width / 2, rect.y + rect.height / 2)
}

fn capture_paint_hat(out: &Path) {
    let (mut h, _temp, _hooks, project) =
        open_demo("site-paint-hat", 1024, 768, "Classic", "Windows Standard");
    let hat_item = find_record(&project, "items", "Blue Magical Hat");
    let schema = project.schema("items").expect("items schema");
    let record = &project.tables["items"][&hat_item];
    let doll = eostudio_render::doll_from_item(record, schema, eostudio_render::EquipSlot::Hat)
        .expect("Blue Magical Hat doll graphic");
    let doc = DocKey::GfxPaint {
        file: "gfx015".to_owned(),
        id: doll.value as u32,
    };
    open_doc(&mut h, doc.clone());
    w2_settle_thumbs(&mut h);
    close_bottom_docks(&mut h);
    // The project tree is not needed here: unpin/hide it so the canvas and
    // the live game view get the whole window width.
    let project_panel = h.app().project_panel;
    h.ui().hide_panel(project_panel);
    h.paint();
    h.paint();
    {
        let paint = paint_doc_handle(&h, &doc);
        assert!(!paint.frames.is_empty(), "hat sheet has frames");
        if let Some(frame) = paint
            .frames
            .iter()
            .position(|frame| frame.caption.eq_ignore_ascii_case("Front"))
            && paint.current_frame != frame
            && let Some(center) = paint.frame_cell_center(frame)
        {
            let canvas = paint.frame_canvas;
            let rect = h.widget_rect(canvas).expect("frame grid");
            let point = Point::new(rect.x + center.x, rect.y + center.y);
            h.click(point);
            h.paint();
            h.paint();
        }
    }
    if !paint_doc_handle(&h, &doc).client_view_visible {
        h.send(Msg::Paint(PaintMsg::ClientView { visible: true }));
    }
    if !paint_doc_handle(&h, &doc).body_show {
        h.send(Msg::Paint(PaintMsg::BodyShow {
            doc: doc.clone(),
            checked: true,
        }));
    }
    h.send(Msg::Paint(PaintMsg::BrushSize {
        doc: doc.clone(),
        size: 1,
    }));
    h.paint();
    h.paint();
    let paint = paint_doc_handle(&h, &doc);
    let layer = &paint.layers[paint.selected].image;
    let blue_pixels = find_paint_pixel(layer, |pixel| {
        pixel[3] > 0 && i32::from(pixel[2]) > i32::from(pixel[0]) + 25 && pixel[2] > 70
    });
    let blue_set: BTreeSet<(u32, u32)> = blue_pixels.iter().copied().collect();
    let top_y = blue_pixels
        .iter()
        .map(|(_, y)| *y)
        .min()
        .expect("blue cone");
    let star_y = top_y + 5;
    let row_xs: Vec<u32> = blue_pixels
        .iter()
        .filter(|(_, y)| *y == star_y)
        .map(|(x, _)| *x)
        .collect();
    let cone_center_x =
        (row_xs.iter().min().copied().unwrap_or(0) + row_xs.iter().max().copied().unwrap_or(0)) / 2;
    let star_x = cone_center_x.saturating_sub(3);
    // 7x7 five-point star pixel list.
    let star_mask: &[(u32, u32)] = &[
        (3, 0),
        (2, 1),
        (3, 1),
        (4, 1),
        (0, 2),
        (1, 2),
        (2, 2),
        (3, 2),
        (4, 2),
        (5, 2),
        (6, 2),
        (1, 3),
        (2, 3),
        (3, 3),
        (4, 3),
        (5, 3),
        (2, 4),
        (3, 4),
        (4, 4),
        (1, 5),
        (2, 5),
        (4, 5),
        (5, 5),
        (1, 6),
        (5, 6),
    ];
    let star_pixels: Vec<(u32, u32)> = star_mask
        .iter()
        .map(|(dx, dy)| (star_x + dx, star_y + dy))
        .collect();
    for pixel in &star_pixels {
        assert!(
            blue_set.contains(pixel),
            "star pixel {pixel:?} lies on the blue cone"
        );
    }
    let orange_pixels = find_paint_pixel(layer, |pixel| {
        pixel[3] > 0 && pixel[0] > 180 && (50..170).contains(&pixel[1]) && pixel[2] < 70
    });
    assert!(
        !orange_pixels.is_empty(),
        "the hat has orange buckle pixels to turn yellow"
    );
    let mut orange_pixels = orange_pixels;
    orange_pixels.sort();
    let yellow = [0xff, 0xff, 0x00];
    // Star rows drawn as tidy pencil strokes, from the top point down.
    type StarStroke = ((u32, u32), Option<(u32, u32)>);
    let star_strokes: Vec<StarStroke> = vec![
        ((star_x + 3, star_y), None),
        ((star_x + 2, star_y + 1), Some((star_x + 4, star_y + 1))),
        ((star_x, star_y + 2), Some((star_x + 6, star_y + 2))),
        ((star_x + 1, star_y + 3), Some((star_x + 5, star_y + 3))),
        ((star_x + 2, star_y + 4), Some((star_x + 4, star_y + 4))),
        ((star_x + 1, star_y + 5), Some((star_x + 2, star_y + 5))),
        ((star_x + 4, star_y + 5), Some((star_x + 5, star_y + 5))),
        ((star_x + 1, star_y + 6), None),
        ((star_x + 5, star_y + 6), None),
    ];

    let mut d = Director::new(h, "paint-hat", Some(out), None);
    d.begin();
    // Pick the same pure yellow for the star and the buckle.
    let swatch = paint_swatch_point(&d.h, &doc, yellow);
    d.move_to(swatch, Duration::from_millis(320));
    d.click();
    d.wait(Duration::from_millis(220));
    let pencil = paint_tool_point(&d.h, &doc, PaintTool::Pencil);
    d.move_to(pencil, Duration::from_millis(280));
    d.click();
    d.wait(Duration::from_millis(180));
    for (start, end) in star_strokes {
        let from = paint_canvas_point(&d.h, &doc, start.0, start.1);
        match end {
            Some(end) => {
                let to = paint_canvas_point(&d.h, &doc, end.0, end.1);
                d.drag(from, to, Duration::from_millis(150));
            }
            None => {
                d.move_to(from, Duration::from_millis(180));
                d.click();
            }
        }
        d.wait(Duration::from_millis(80));
    }
    // Turn each orange buckle pixel into the same yellow.
    if let Some((first, second)) = orange_pixels
        .first()
        .zip(orange_pixels.get(1))
        .filter(|((_, ay), (_, by))| ay == by)
    {
        let from = paint_canvas_point(&d.h, &doc, first.0, first.1);
        let to = paint_canvas_point(&d.h, &doc, second.0, second.1);
        d.drag(from, to, Duration::from_millis(140));
        for pixel in orange_pixels.iter().skip(2) {
            let point = paint_canvas_point(&d.h, &doc, pixel.0, pixel.1);
            d.move_to(point, Duration::from_millis(180));
            d.click();
        }
    } else {
        for pixel in &orange_pixels {
            let point = paint_canvas_point(&d.h, &doc, pixel.0, pixel.1);
            d.move_to(point, Duration::from_millis(180));
            d.click();
        }
    }
    d.wait(Duration::from_millis(220));
    {
        let paint = paint_doc_handle(&d.h, &doc);
        let layer = &paint.layers[paint.selected].image;
        let pixel_at = |x: u32, y: u32| -> [u8; 4] {
            let at = ((y * layer.width + x) * 4) as usize;
            let slice = &layer.pixels[at..at + 4];
            [slice[0], slice[1], slice[2], slice[3]]
        };
        for &(x, y) in &star_pixels {
            assert_eq!(
                &pixel_at(x, y)[..3],
                &yellow,
                "star pixel ({x},{y}) is yellow"
            );
        }
        for &(x, y) in &orange_pixels {
            assert_eq!(
                &pixel_at(x, y)[..3],
                &yellow,
                "buckle pixel ({x},{y}) is yellow"
            );
        }
    }
    let client_view = {
        let paint = paint_doc_handle(&d.h, &doc);
        d.h.widget_rect(paint.client_view).expect("client view")
    };
    d.move_to(
        Point::new(
            client_view.x + client_view.width / 2,
            client_view.y + client_view.height * 3 / 4,
        ),
        Duration::from_millis(420),
    );
    d.wait(Duration::from_millis(800));
    d.hold_end(Duration::from_millis(1500));
    d.finish_recording();
}

fn try_it_doc_handle<'a>(
    h: &'a Harness<App>,
    doc: &DocKey,
) -> &'a crate::gui_doc::try_it::TryItDoc {
    h.app()
        .documents
        .iter()
        .find(|document| document.key == *doc)
        .and_then(|document| document.gui_try_it.as_ref())
        .expect("Try It document open")
}

fn try_it_point(h: &mut Harness<App>, doc: &DocKey, client_x: i32, client_y: i32) -> Point {
    let canvas = try_it_doc_handle(h, doc).canvas;
    let rect = h.widget_rect(canvas).expect("Try It canvas");
    let local = try_it_doc_handle(h, doc)
        .state
        .canvas_point(client_x, client_y);
    Point::new(rect.x + local.x, rect.y + local.y)
}

fn gui_element_rect(project: &Project, screen: &str, element: &str) -> [i32; 4] {
    let data = project.gui_data();
    let screen_data = data
        .screens
        .get(screen)
        .unwrap_or_else(|| panic!("GUI screen {screen}"));
    screen_data
        .elements
        .iter()
        .find(|entry| entry.id == element)
        .map(|entry| entry.rect)
        .unwrap_or_else(|| panic!("GUI element {element} in screen {screen}"))
}

fn gui_client_point(project: &Project, screen: &str, element: &str) -> (i32, i32) {
    let data = project.gui_data();
    let screen_data = data.screens.get(screen).expect("GUI screen");
    let [sx, sy, _, _] = screen_data.rect;
    let [rx, ry, rw, rh] = gui_element_rect(project, screen, element);
    (sx + rx + rw / 2, sy + ry + rh / 2)
}

fn import_0329_demo(root: &Path) -> Project {
    let server = eostudio_testdata::server().expect("site capture: server test data missing");
    let testdata = eostudio_testdata::path().expect("site capture: test data missing");
    let client_dir = testdata.join("client-0.3.29k");
    assert!(
        client_dir.exists(),
        "site gui-try capture needs the 0.3.29K client test data"
    );
    let files = read_tree(&server);
    let mut project = Project::from_preset("0.3.x", "My World").expect("preset");
    eostudio_formats::vanilla::import(&files, &mut project).expect("server import");
    let client_files: Vec<_> = read_client_tree(&client_dir)
        .into_iter()
        .filter(|file| {
            file.path.starts_with("gfx/")
                || file.path.starts_with("data/")
                || file.path.starts_with("pub/")
        })
        .collect();
    eostudio_formats::client::import(&client_files, &mut project).expect("client import");
    project
        .save_bulk(&NativeFs, root.to_string_lossy().as_ref())
        .expect("save 0.3.29 demo project");
    project
}

fn capture_gui_try(out: &Path) {
    let temp = TempDir::new("site-gui-try");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config");
    import_0329_demo(&project_dir);
    let hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    Settings {
        theme: "Classic".to_owned(),
        color_scheme: "Windows Standard".to_owned(),
        reopen_last_project: false,
        show_start_page_on_open: false,
        ..Settings::default()
    }
    .save()
    .expect("save settings");
    let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
    h.use_virtual_clock();
    wait_app_project(&mut h, &project_dir);
    let form = h.app().form;
    {
        let __r = h.ui().form_rect(form).unwrap_or_default();
        h.ui().set_form_bounds(form, __r.x, __r.y, 1024, 768)
    };
    maximize_main_form(&mut h);
    dismiss_link_prompt(&mut h);
    h.paint();
    let project = h.app().open.as_ref().expect("project open").project.clone();
    let project_panel = h.app().project_panel;
    h.ui().hide_panel(project_panel);
    h.paint();
    let doc = DocKey::GuiTryIt("shop".to_owned());
    open_doc(&mut h, doc.clone());
    let _ = h.wait_for_message(Duration::from_millis(100));
    h.paint();
    close_bottom_docks(&mut h);
    // Pick the shop's real host NPC in Contents so Try It shows a fitting
    // shop keeper instead of falling back to the first NPC in the project.
    let sorted_shops: Vec<Key> = {
        let mut keys: Vec<Key> = project
            .tables
            .get("shops")
            .expect("shops")
            .keys()
            .cloned()
            .collect();
        keys.sort_by(|left, right| {
            let lock = project.lock.table("shops");
            let lid = lock.as_ref().and_then(|lock| lock.id_of(left));
            let rid = lock.as_ref().and_then(|lock| lock.id_of(right));
            lid.cmp(&rid)
                .then_with(|| left.as_str().cmp(right.as_str()))
        });
        keys
    };
    let shop_key = sorted_shops.first().expect("shop").clone();
    let sorted_npcs: Vec<Key> = {
        let mut keys: Vec<Key> = project
            .tables
            .get("npcs")
            .expect("npcs")
            .keys()
            .cloned()
            .collect();
        keys.sort_by(|left, right| {
            let lock = project.lock.table("npcs");
            let lid = lock.as_ref().and_then(|lock| lock.id_of(left));
            let rid = lock.as_ref().and_then(|lock| lock.id_of(right));
            lid.cmp(&rid)
                .then_with(|| left.as_str().cmp(right.as_str()))
        });
        keys
    };
    let keeper_key = sorted_npcs
        .iter()
        .find(|key| {
            let npc = &project.tables["npcs"][*key];
            let is_shop = matches!(npc.get("type"), Some(Value::Enum(kind)) if kind == "Shop");
            let hosts_shop = match npc.get("behavior_id") {
                Some(Value::Ref(RefValue::Key(target))) => target == &shop_key,
                Some(Value::Str(target)) => target == shop_key.as_str(),
                _ => false,
            };
            is_shop && hosts_shop
        })
        .cloned()
        .expect("shop keeper NPC for the first shop");
    let keeper_row = 1 + sorted_npcs
        .iter()
        .position(|key| key == &keeper_key)
        .expect("keeper row");
    h.send(Msg::Gui(GuiMsg::TryIt(TryItMsg::ContentsActivate {
        doc: doc.clone(),
        id: bevel::PropertyId::new(2),
    })));
    let _ = h.wait_for_message(Duration::from_millis(50));
    h.paint();
    h.send(Msg::Gui(GuiMsg::TryIt(TryItMsg::Picked {
        doc: doc.clone(),
        row: keeper_row,
    })));
    let _ = h.wait_for_message(Duration::from_millis(50));
    h.paint();
    let npc_name = try_it_doc_handle(&h, &doc)
        .state
        .run
        .value("shop.npc_name")
        .and_then(|value| value.as_text())
        .unwrap_or("");
    assert_eq!(npc_name, "Shop Bob", "shop keeper fits the weapon shop");
    h.paint();
    let buy_row = gui_client_point(&project, "shop", "menu-buy-row");
    let sell_row = gui_client_point(&project, "shop", "menu-sell-row");
    let buy_point = try_it_point(&mut h, &doc, buy_row.0, buy_row.1);
    let sell_point = try_it_point(&mut h, &doc, sell_row.0, sell_row.1);
    let data = project.gui_data();
    let screen = &data.screens["shop"];
    let [sx, sy, _, _] = screen.rect;
    let items_rect = gui_element_rect(&project, "shop", "items");
    let cell = screen
        .elements
        .iter()
        .find(|element| element.id == "items")
        .and_then(|element| element.cell)
        .unwrap_or([234, 37]);
    let items_center = (
        sx + items_rect[0] + items_rect[2] / 2,
        sy + items_rect[1] + items_rect[3] / 2,
    );
    let hover_row = 2;
    let item_point_client = (
        sx + items_rect[0] + 32,
        sy + items_rect[1] + hover_row * cell[1] + cell[1] / 2,
    );
    let item_point = try_it_point(&mut h, &doc, item_point_client.0, item_point_client.1);
    let items_center_point = try_it_point(&mut h, &doc, items_center.0, items_center.1);
    let mut d = Director::new(h, "gui-try", Some(out), None);
    d.begin();
    d.move_to(buy_point, Duration::from_millis(520));
    d.wait(Duration::from_millis(550));
    d.move_to(sell_point, Duration::from_millis(380));
    d.wait(Duration::from_millis(550));
    d.move_to(buy_point, Duration::from_millis(380));
    d.click();
    d.wait(Duration::from_millis(650));
    assert_eq!(
        try_it_doc_handle(&d.h, &doc)
            .state
            .run
            .page("shop")
            .as_deref(),
        Some("buy"),
        "Buy opens the shop buy page"
    );
    d.move_to(items_center_point, Duration::from_millis(420));
    d.wheel_notches(3, 160);
    d.wait(Duration::from_millis(450));
    d.move_to(item_point, Duration::from_millis(440));
    d.wait(Duration::from_millis(150));
    {
        let state = &try_it_doc_handle(&d.h, &doc).state.run;
        let status = state
            .status_message()
            .unwrap_or_else(|| panic!("hovering a shop item shows a status message"));
        assert_eq!(status.key.as_deref(), Some("shop.row-hover"));
        assert!(
            state.active_tooltip().is_some(),
            "hovering a shop item shows its tooltip"
        );
        let lines = state
            .value("tooltip.lines")
            .and_then(|value| match value {
                eostudio_core::gui::GuiValue::List(rows) => rows.first(),
                _ => None,
            })
            .and_then(|row| match row {
                eostudio_core::gui::GuiValue::Map(map) => map.get("item.text"),
                _ => None,
            })
            .and_then(|value| value.as_text())
            .unwrap_or("");
        assert_eq!(
            lines, "Lance",
            "the scrolled row under the pointer is the Lance"
        );
        assert!(
            status.text.contains("Lance"),
            "status names the Lance: {status:?}"
        );
    }
    // Hold the Lance tip for a second and a half and end on the shop list.
    d.hold_end(Duration::from_millis(1500));
    assert_eq!(
        try_it_doc_handle(&d.h, &doc)
            .state
            .run
            .page("shop")
            .as_deref(),
        Some("buy"),
        "the recording ends on the shop list, not the menu"
    );
    assert!(
        try_it_doc_handle(&d.h, &doc)
            .state
            .run
            .active_tooltip()
            .is_some(),
        "the Lance tooltip stays up to the end"
    );
    d.finish_recording();
    let _hooks = hooks;
}

// ---------------------------------------------------------------------------
// Determinism test
// ---------------------------------------------------------------------------

fn determinism_frames() -> Vec<(u32, u32, Vec<u8>)> {
    let (mut h, _temp, _hooks, project) =
        open_demo("site-determinism", 800, 600, "Classic", "Windows Standard");
    let map_key = map_key_by_id(&project, 136);
    let doc = DocKey::Map(map_key);
    open_doc(&mut h, doc.clone());
    w2_settle_thumbs(&mut h);
    close_bottom_docks(&mut h);
    let grocery_warp = (88, 34);
    warm_warp_picture(&mut h, &doc, grocery_warp);
    center_map(&mut h, &doc, grocery_warp);
    h.paint();
    let mut d = Director::new(h, "determinism", None, None);
    d.begin();
    let point = map_tile_point(&d.h, &doc, grocery_warp);
    d.move_to(point, Duration::from_millis(160));
    d.wait(Duration::from_millis(900));
    d.hold_end(Duration::from_millis(200));
    d.finish_memory()
}

#[test]
fn site_frames_are_deterministic() {
    if eostudio_testdata::server().is_none() || eostudio_testdata::client().is_none() {
        eprintln!("skipping site determinism test: test data is missing");
        return;
    }
    let first = determinism_frames();
    let second = determinism_frames();
    assert!(first.len() > 10, "the short scene should record frames");
    assert_eq!(
        first, second,
        "two runs of the same scene must produce identical pixels"
    );
    assert_ne!(
        first.first().map(|frame| &frame.2),
        first.last().map(|frame| &frame.2),
        "the hover timer should change the final frame"
    );
}

// ---------------------------------------------------------------------------
// Parity test
// ---------------------------------------------------------------------------

#[test]
fn site_scene_names_match_index_html() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("site");
    let html = fs::read_to_string(root.join("index.html")).expect("read site/index.html");
    let css = fs::read_to_string(root.join("style.css")).expect("read site/style.css");
    let mut referenced: BTreeSet<String> = BTreeSet::new();
    for marker in ["data-shot=\"", "data-video=\""] {
        let mut rest = html.as_str();
        while let Some(at) = rest.find(marker) {
            rest = &rest[at + marker.len()..];
            let end = rest.find('"').unwrap_or(rest.len());
            referenced.insert(rest[..end].to_owned());
            rest = &rest[end..];
        }
    }
    let mut rest = html.as_str();
    while let Some(at) = rest.find("media/") {
        rest = &rest[at..];
        let end = rest
            .find(['"', '\'', ')', '?', '#', ' ', '<', '>'])
            .unwrap_or(rest.len());
        let mut path = &rest[..end];
        for prefix in ["media/", "./media/"] {
            if let Some(stripped) = path.strip_prefix(prefix) {
                path = stripped;
            }
        }
        for ext in [".webm", ".mp4", ".png"] {
            if let Some(stem) = path.strip_suffix(ext) {
                path = stem;
            }
        }
        referenced.insert(path.to_owned());
        rest = &rest[end..];
    }
    let mut rest = css.as_str();
    while let Some(at) = rest.find("media/") {
        rest = &rest[at..];
        let end = rest
            .find(['"', '\'', ')', '?', '#', ' '])
            .unwrap_or(rest.len());
        let path = rest[..end].strip_prefix("media/").unwrap_or(&rest[..end]);
        if let Some(stem) = path.strip_suffix(".png") {
            referenced.insert(stem.to_owned());
        }
        rest = &rest[end..];
    }
    let expected: BTreeSet<String> = SCENES.iter().map(|name| (*name).to_owned()).collect();
    let mut missing = Vec::new();
    let mut extra = Vec::new();
    for name in &expected {
        if !referenced.contains(name) {
            missing.push(name.clone());
        }
    }
    for name in &referenced {
        if !expected.contains(name) {
            extra.push(name.clone());
        }
    }
    assert!(
        missing.is_empty() && extra.is_empty(),
        "site scenes and page media differ; only in scenes: {missing:?}; only in page: {extra:?}"
    );
}

#[test]
fn site_demo_project_has_no_errors_and_few_warnings() {
    if eostudio_testdata::server().is_none() || eostudio_testdata::client().is_none() {
        eprintln!("skipping site demo validation test: test data is missing");
        return;
    }
    let (_h, _temp, _hooks, project) =
        open_demo("site-validation", 1024, 768, "Classic", "Windows Standard");
    let refs = eostudio_core::index::RefIndex::build(&project);
    let problems = eostudio_core::validate::validate(&project, &refs);
    let (errors, warnings, infos) = crate::shell::problems::counts(&problems);
    assert_eq!(errors, 0, "site demo project errors: {problems:#?}");
    assert!(
        warnings <= 5,
        "site demo project has {warnings} warnings (expected a handful), {infos} info: {problems:#?}"
    );
}
