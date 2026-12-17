//! EHF help page documents and editable passthrough client text documents.
//!
//! An EHF page is stored as UTF-8 LF text (`client/help/<name>.txt`) plus
//! `client/help/_meta.toml`; the source memo edits the line text and the
//! preview renders the tags the 0.3.29K help window draws
//! (`eo-verity/client/game-0.3.29k/Ctrl_help.cpp:112-173`,
//! `Gfx_interface.cpp:2077-2119`). Links in the preview open the target page.
//! New, Rename and Delete are project commands on the project undo stack;
//! Rename rewrites `<link target>` lines in every other page without cascading
//! deletes.

use std::collections::BTreeMap;

use bevel::{
    Align, Bevel, Canvas, DockPanel, GroupBox, Handle, Image, Label, Memo, MouseButton, MouseKind,
    Panel, Point, ScrollBars, ScrollBox, Splitter, Ui,
};
use eostudio_core::edit::Command;
use eostudio_core::project::Project;
use eostudio_core::text::{decode_cp1252, encode_cp1252};
use eostudio_formats::ehf::parse_line;
use eostudio_render::{BitmapRef, BitmapSource};
use serde::{Deserialize, Serialize};

use crate::app::App;
use crate::bitmap_source::AppBitmapSource;
use crate::documents::{DocKey, Document};
use crate::msg::{HelpDocMsg, Msg};
use crate::shell::status;

const HELP_META_FILE: &str = "help/_meta.toml";
const HELP_LINE_HEIGHT: i32 = 14;
const HELP_PREVIEW_WIDTH: i32 = 460;
const HELP_ICON_SIZE: u32 = 13;

// ---------------------------------------------------------------------------
// Help page project files (_meta.toml and link helpers)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct HelpMetaFile {
    #[serde(default)]
    files: BTreeMap<String, HelpTextMeta>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct HelpTextMeta {
    encoding: String,
    line_ending: String,
    trailing_newline: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    odd_lines: Vec<u32>,
}

fn parse_help_meta(project: &Project) -> Option<HelpMetaFile> {
    let bytes = project.client_files.get(HELP_META_FILE)?;
    toml::from_str(std::str::from_utf8(bytes).ok()?).ok()
}

fn serialize_help_meta(meta: &HelpMetaFile) -> Result<Vec<u8>, String> {
    toml::to_string(meta)
        .map(String::into_bytes)
        .map_err(|error| format!("serialising help/_meta.toml: {error}"))
}

fn meta_key_for_stem(meta: &HelpMetaFile, stem: &str) -> Option<String> {
    meta.files
        .keys()
        .find(|key| key.trim_end_matches(".ehf") == stem)
        .cloned()
}

fn default_help_meta(trailing_newline: bool) -> HelpTextMeta {
    HelpTextMeta {
        encoding: "cp1252".to_owned(),
        line_ending: "crlf".to_owned(),
        trailing_newline,
        odd_lines: Vec::new(),
    }
}

/// Splits a stored project help page text (UTF-8 LF) into lines and whether
/// it ends with a newline, matching `eostudio-formats/src/client.rs`.
pub fn help_text_lines(text: &str) -> (Vec<String>, bool) {
    let (body, trailing) = match text.strip_suffix('\n') {
        Some(body) => (body, true),
        None => (text, false),
    };
    let lines = body
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line).to_owned())
        .collect();
    (lines, trailing)
}

fn help_text_from_lines(lines: &[String], trailing_newline: bool) -> String {
    let mut out = lines.join("\n");
    if trailing_newline {
        out.push('\n');
    }
    out
}

/// Loads the stored UTF-8 source text of one help page.
pub fn load_help_source(project: &Project, file: &str) -> Option<String> {
    let bytes = project.client_files.get(file)?;
    match std::str::from_utf8(bytes) {
        Ok(text) => Some(text.to_owned()),
        Err(_) => Some(decode_cp1252(bytes)),
    }
}

/// The stem (`index`) of a `help/index.txt` project key.
pub fn help_stem(file: &str) -> Option<&str> {
    file.strip_prefix("help/")?.strip_suffix(".txt")
}

/// Every stored help page key and stem, sorted by key.
pub fn help_pages(project: &Project) -> Vec<(String, String)> {
    let mut pages: Vec<(String, String)> = project
        .client_files
        .keys()
        .filter_map(|relative| {
            let stem = help_stem(relative)?;
            Some((relative.clone(), stem.to_owned()))
        })
        .collect();
    pages.sort();
    pages
}

/// One `<link target>` line in a help page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HelpLink {
    /// Project client file key, e.g. `help/index.txt`.
    pub file: String,
    /// 1-based line number.
    pub line: u32,
    /// Visible text of the linking line.
    pub text: String,
}

/// Lists every help page line that links to `target_stem` (D17 references).
pub fn help_links_to(project: &Project, target_stem: &str) -> Vec<HelpLink> {
    let mut links = Vec::new();
    for (file, _) in help_pages(project) {
        let Some(source) = load_help_source(project, &file) else {
            continue;
        };
        let (lines, _) = help_text_lines(&source);
        for (index, raw) in lines.iter().enumerate() {
            let line = parse_line(raw);
            if line.link_target() == Some(target_stem) {
                let visible = format!("{}{}", line.prefix, line.text);
                let text = if visible.trim().is_empty() {
                    line.encode()
                } else {
                    visible
                };
                links.push(HelpLink {
                    file: file.clone(),
                    line: (index as u32) + 1,
                    text,
                });
            }
        }
    }
    links.sort_by(|left, right| {
        left.file
            .cmp(&right.file)
            .then_with(|| left.line.cmp(&right.line))
    });
    links
}

fn rewrite_help_link_line(raw: &str, old_stem: &str, new_stem: &str) -> Option<String> {
    let line = parse_line(raw);
    let (name, argument) = line.tag_parts()?;
    if name != "link" || argument != Some(old_stem) {
        return None;
    }
    let mut changed = line.clone();
    changed.tag = Some(format!("link {new_stem}"));
    Some(changed.encode())
}

fn rewrite_help_source(source: &str, old_stem: &str, new_stem: &str) -> Option<String> {
    let (lines, trailing) = help_text_lines(source);
    let mut changed = false;
    let rewritten: Vec<String> = lines
        .into_iter()
        .map(|line| {
            if let Some(next) = rewrite_help_link_line(&line, old_stem, new_stem) {
                changed = true;
                next
            } else {
                line
            }
        })
        .collect();
    changed.then(|| help_text_from_lines(&rewritten, trailing))
}

/// Validates a help page name for New/Rename. Returns the trimmed name.
pub fn validate_help_page_name(
    project: &Project,
    old_file: Option<&str>,
    text: &str,
) -> Result<String, String> {
    let name = text.trim();
    if name.is_empty() {
        return Err("Help page name cannot be empty".to_owned());
    }
    if name.chars().count() > 64 {
        return Err("Help page name must be at most 64 characters".to_owned());
    }
    if name == "." || name == ".." || name.eq_ignore_ascii_case("_meta") {
        return Err("That name is reserved".to_owned());
    }
    if name.chars().any(|ch| {
        ch.is_control() || matches!(ch, '/' | '\\' | '<' | '>' | ':' | '"' | '|' | '?' | '*')
    }) {
        return Err("Only file-name characters are allowed (no / \\ : < > \" | ? *)".to_owned());
    }
    for (file, stem) in help_pages(project) {
        if Some(file.as_str()) == old_file {
            continue;
        }
        if stem.eq_ignore_ascii_case(name) {
            return Err(format!("A help page named `{name}` already exists"));
        }
    }
    Ok(name.to_owned())
}

/// Builds the command that creates a new help page and its `_meta.toml` entry.
pub fn new_help_page_command(
    project: &Project,
    name_text: &str,
) -> Result<(Command, String), String> {
    let name = validate_help_page_name(project, None, name_text)?;
    let file = format!("help/{name}.txt");
    let source = "<title>\n<newline>\n<normal noicon>New help page\n";
    let txt_after = source.as_bytes().to_vec();
    let mut meta = parse_help_meta(project).unwrap_or_default();
    meta.files
        .insert(format!("{name}.ehf"), default_help_meta(true));
    let meta_before = project.client_files.get(HELP_META_FILE).cloned();
    let meta_after = serialize_help_meta(&meta)?;
    let commands = vec![
        Command::SetClientFile {
            path: format!("client/{file}"),
            before: None,
            after: Some(txt_after),
        },
        Command::SetClientFile {
            path: format!("client/{HELP_META_FILE}"),
            before: meta_before,
            after: Some(meta_after),
        },
    ];
    Ok((Command::Composite(commands), file))
}

/// Builds the command that deletes a help page and removes its meta entry.
/// Links to it are left dangling and reported by validation (D17).
pub fn delete_help_page_command(project: &Project, file: &str) -> Result<Command, String> {
    let before = project
        .client_files
        .get(file)
        .cloned()
        .ok_or_else(|| format!("Help page {file} does not exist"))?;
    let stem = help_stem(file).ok_or_else(|| format!("{file} is not a help page"))?;
    let mut commands = vec![Command::SetClientFile {
        path: format!("client/{file}"),
        before: Some(before),
        after: None,
    }];
    if let Some(mut meta) = parse_help_meta(project) {
        let old_meta = project.client_files.get(HELP_META_FILE).cloned();
        if let Some(key) = meta_key_for_stem(&meta, stem) {
            meta.files.remove(&key);
        }
        let after = if meta.files.is_empty() {
            None
        } else {
            Some(serialize_help_meta(&meta)?)
        };
        commands.push(Command::SetClientFile {
            path: format!("client/{HELP_META_FILE}"),
            before: old_meta,
            after,
        });
    }
    Ok(Command::Composite(commands))
}

/// Builds the command that renames a help page and rewrites every
/// `<link old>` in all help pages to `<link new>` as one undoable command.
pub fn rename_help_page_command(
    project: &Project,
    file: &str,
    new_name_text: &str,
) -> Result<(Command, String), String> {
    let old_stem = help_stem(file)
        .ok_or_else(|| format!("{file} is not a help page"))?
        .to_owned();
    let new_name = validate_help_page_name(project, Some(file), new_name_text)?;
    if new_name == old_stem {
        return Err("The help page name is unchanged".to_owned());
    }
    let old_source = load_help_source(project, file)
        .ok_or_else(|| format!("Help page {file} does not exist"))?;
    let old_page_bytes = project.client_files.get(file).cloned();
    let new_file = format!("help/{new_name}.txt");
    let mut commands = Vec::new();
    for (other_file, _) in help_pages(project) {
        if other_file == file {
            continue;
        }
        let Some(source) = load_help_source(project, &other_file) else {
            continue;
        };
        let Some(rewritten) = rewrite_help_source(&source, &old_stem, &new_name) else {
            continue;
        };
        let before = project.client_files.get(&other_file).cloned();
        if before.as_deref() == Some(rewritten.as_bytes()) {
            continue;
        }
        commands.push(Command::SetClientFile {
            path: format!("client/{other_file}"),
            before,
            after: Some(rewritten.into_bytes()),
        });
    }
    let new_page_source =
        rewrite_help_source(&old_source, &old_stem, &new_name).unwrap_or(old_source);
    let new_page_bytes = new_page_source.into_bytes();
    commands.push(Command::SetClientFile {
        path: format!("client/{file}"),
        before: old_page_bytes,
        after: None,
    });
    commands.push(Command::SetClientFile {
        path: format!("client/{new_file}"),
        before: None,
        after: Some(new_page_bytes),
    });
    if let Some(mut meta) = parse_help_meta(project) {
        let old_meta = project.client_files.get(HELP_META_FILE).cloned();
        let old_key = meta_key_for_stem(&meta, &old_stem);
        let entry = old_key
            .as_ref()
            .and_then(|key| meta.files.remove(key))
            .unwrap_or_else(|| default_help_meta(true));
        meta.files.insert(format!("{new_name}.ehf"), entry);
        let after = serialize_help_meta(&meta)?;
        if old_meta.as_deref() != Some(after.as_slice()) {
            commands.push(Command::SetClientFile {
                path: format!("client/{HELP_META_FILE}"),
                before: old_meta,
                after: Some(after),
            });
        }
    }
    Ok((Command::Composite(commands), new_file))
}

// ---------------------------------------------------------------------------
// EHF preview rendering
// ---------------------------------------------------------------------------

/// One rendered line of the help preview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewLine {
    pub text: String,
    pub underline: bool,
    pub bold: bool,
    pub link: Option<String>,
    pub icon: bool,
}

fn wrap_help_text(text: &str, measure: &impl Fn(&str) -> i32) -> Vec<String> {
    const MAX_WIDTH: i32 = 420;
    if measure(text) < MAX_WIDTH {
        return vec![text.to_owned()];
    }
    let mut pieces = Vec::new();
    let mut start = 0usize;
    while start < text.len() && pieces.len() < 13 {
        let remaining = &text[start..];
        if measure(remaining) < MAX_WIDTH {
            pieces.push(remaining.to_owned());
            break;
        }
        let mut end = start;
        let mut last_space = None;
        for (offset, ch) in remaining.char_indices() {
            let next = start + offset + ch.len_utf8();
            if measure(&text[start..next]) >= MAX_WIDTH {
                break;
            }
            end = next;
            if ch == ' ' {
                last_space = Some(next);
            }
        }
        if end <= start {
            let ch = remaining.chars().next().unwrap_or(' ');
            end = start + ch.len_utf8();
        } else if let Some(space) = last_space
            && space > start
            && space < end
        {
            end = space;
        }
        pieces.push(text[start..end].trim_end().to_owned());
        start = end;
        while text[start..].starts_with(' ') {
            start += 1;
        }
    }
    pieces
}

/// Renders an EHF source into preview lines with the 0.3.29K help window's
/// tag semantics: `<title>` shows the clicked link text, `<bold>`/title and
/// link lines are underlined, `<newline>` adds a blank row, plain lines get
/// the small icon unless `<... noicon>` hides it, and lines without a tag or
/// shorter than two characters are ignored (`Ctrl_help.cpp:120-164,236-248`).
pub fn render_help_preview(
    source: &str,
    title: Option<&str>,
    measure: impl Fn(&str) -> i32,
) -> Vec<PreviewLine> {
    let (lines, _) = help_text_lines(source);
    let mut out = Vec::new();
    for raw in lines {
        if raw.chars().count() <= 1 {
            continue;
        }
        let Some(open) = raw.find('<') else {
            continue;
        };
        let Some(close_relative) = raw[open..].find('>') else {
            continue;
        };
        let close = open + close_relative;
        let tag = &raw[open + 1..close];
        let mut text = format!("{}{}", &raw[..open], &raw[close + 1..]);
        let mut link_target = String::new();
        let mut line_flag = false;
        let mut hide_icon = false;
        if tag == "bold" {
            line_flag = true;
        }
        let mut tag_name = tag;
        if let Some((name, value)) = tag.split_once(' ') {
            tag_name = name;
            if name == "link" {
                link_target = value.to_owned();
            }
            if value == "noicon" {
                hide_icon = true;
            }
        }
        if tag_name == "newline" {
            out.push(PreviewLine {
                text: String::new(),
                underline: false,
                bold: false,
                link: None,
                icon: false,
            });
            continue;
        }
        if tag_name == "title" {
            text = title.unwrap_or("").to_owned();
            link_target.clear();
            line_flag = true;
        }
        if text.chars().count() <= 1 {
            continue;
        }
        let underline = line_flag || !link_target.is_empty();
        let bold = line_flag;
        for (index, piece) in wrap_help_text(&text, &measure).into_iter().enumerate() {
            out.push(PreviewLine {
                text: piece,
                underline,
                bold,
                link: (!link_target.is_empty()).then(|| link_target.clone()),
                icon: index == 0 && link_target.is_empty() && !hide_icon,
            });
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Document state and widgets
// ---------------------------------------------------------------------------

/// Widgets and state of one open EHF help page document.
#[derive(Debug)]
pub struct HelpDoc {
    /// Project client file key, e.g. `help/index.txt`.
    pub file: String,
    pub stem: String,
    pub memo: Handle<Memo<Msg>>,
    pub canvas: Handle<Canvas<Msg>>,
    #[allow(dead_code)] // kept for scrolling the preview in tests/scripted use
    pub scroll: Handle<ScrollBox>,
    pub info: Handle<Label>,
    pub preview: Vec<PreviewLine>,
    /// Text of the link that opened this page, shown on `<title>` lines.
    pub title_text: Option<String>,
    pub icon: Option<Image>,
}

/// Widgets and state of one editable passthrough client text document.
#[derive(Debug)]
pub struct ClientTextDoc {
    /// Project passthrough key, e.g. `client/config/setup.ini`.
    pub file: String,
    pub memo: Handle<Memo<Msg>>,
    pub info: Handle<Label>,
    pub encoding: TextEncoding,
    pub line_ending: LineEnding,
    pub synced_text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextEncoding {
    Utf8,
    Cp1252,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineEnding {
    Lf,
    Crlf,
}

/// Whether a passthrough client file is text that the plain text editor edits.
/// Binary passthrough stays read-only.
pub fn is_text_client_file(key: &str, bytes: &[u8]) -> bool {
    if bytes.contains(&0) {
        return false;
    }
    let extension = key.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    matches!(
        extension.as_str(),
        "ini" | "txt" | "cfg" | "url" | "toml" | "log" | "json" | "xml" | "csv" | "md" | "lst"
    )
}

fn decode_client_text(bytes: &[u8]) -> (String, TextEncoding) {
    match std::str::from_utf8(bytes) {
        Ok(text) => (text.replace("\r\n", "\n"), TextEncoding::Utf8),
        Err(_) => (
            decode_cp1252(bytes).replace("\r\n", "\n"),
            TextEncoding::Cp1252,
        ),
    }
}

fn detect_line_ending(bytes: &[u8]) -> LineEnding {
    if bytes.windows(2).any(|pair| pair == b"\r\n") {
        LineEnding::Crlf
    } else {
        LineEnding::Lf
    }
}

fn encode_client_text(
    text: &str,
    encoding: TextEncoding,
    line_ending: LineEnding,
) -> Result<Vec<u8>, String> {
    let normalized = text.replace("\r\n", "\n");
    let converted = match line_ending {
        LineEnding::Crlf => normalized.replace('\n', "\r\n"),
        LineEnding::Lf => normalized,
    };
    match encoding {
        TextEncoding::Utf8 => Ok(converted.into_bytes()),
        TextEncoding::Cp1252 => encode_cp1252(&converted).map_err(|error| error.to_string()),
    }
}

fn encoding_label(encoding: TextEncoding) -> &'static str {
    match encoding {
        TextEncoding::Utf8 => "UTF-8",
        TextEncoding::Cp1252 => "Windows-1252",
    }
}

fn line_ending_label(line_ending: LineEnding) -> &'static str {
    match line_ending {
        LineEnding::Lf => "LF",
        LineEnding::Crlf => "CRLF",
    }
}

fn load_help_icon(source: Option<&AppBitmapSource>) -> Option<Image> {
    if let Some(source) = source
        && let Some(raw) = source.pixels(BitmapRef::new(2, 132))
    {
        // InterfaceBitmap_SmallIcons = 132 (Gfxprotection.h:48), icon 1 is
        // the 13x13 rect at (0,13) (Gfx_interface.cpp:434-442), black is the
        // colour key (Gfx_interface.cpp:63-65,920-924).
        let mut pixels = vec![0u8; (HELP_ICON_SIZE * HELP_ICON_SIZE * 4) as usize];
        let mut any = false;
        for y in 0..HELP_ICON_SIZE {
            for x in 0..HELP_ICON_SIZE {
                let sx = x;
                let sy = y + HELP_ICON_SIZE;
                if sx >= raw.width || sy >= raw.height {
                    continue;
                }
                let at = ((sy * raw.width + sx) * 4) as usize;
                let Some(pixel) = raw.pixels.get(at..at + 4) else {
                    continue;
                };
                if pixel[0] == 0 && pixel[1] == 0 && pixel[2] == 0 {
                    continue;
                }
                let dst = ((y * HELP_ICON_SIZE + x) * 4) as usize;
                pixels[dst..dst + 4].copy_from_slice(&[pixel[0], pixel[1], pixel[2], 0xff]);
                any = true;
            }
        }
        if any && let Ok(image) = Image::from_rgba(HELP_ICON_SIZE, HELP_ICON_SIZE, pixels) {
            return Some(image);
        }
    }
    // Original fallback icon: a small document page, 13x13.
    let rows = [
        ".............",
        "..#########..",
        "..#wwwwwww#..",
        "..#wbbbbbw#..",
        "..#wwwwwww#..",
        "..#wbbbbbw#..",
        "..#wwwwwww#..",
        "..#wbbbbbw#..",
        "..#wwwwwww#..",
        "..#wbbbbbw#..",
        "..#wwwwwww#..",
        "..#########..",
        ".............",
    ];
    let mut pixels = vec![0u8; (HELP_ICON_SIZE * HELP_ICON_SIZE * 4) as usize];
    for (y, row) in rows.iter().enumerate() {
        for (x, ch) in row.bytes().enumerate() {
            let color = match ch {
                b'#' => [0x20, 0x38, 0x78, 0xff],
                b'w' => [0xf4, 0xf4, 0xe8, 0xff],
                b'b' => [0x50, 0x78, 0xc0, 0xff],
                _ => continue,
            };
            let at = (y * HELP_ICON_SIZE as usize + x) * 4;
            pixels[at..at + 4].copy_from_slice(&color);
        }
    }
    Image::from_rgba(HELP_ICON_SIZE, HELP_ICON_SIZE, pixels).ok()
}

/// Builds the EHF document widgets inside `root`.
pub fn build_help_document(
    ui: &mut Ui<Msg>,
    root: Handle<Panel>,
    key: &DocKey,
    project: &Project,
    source: Option<&AppBitmapSource>,
    title_text: Option<String>,
) -> HelpDoc {
    let DocKey::Text(file) = key else {
        unreachable!("help_doc::build_help_document expects DocKey::Text");
    };
    let stem = help_stem(file).unwrap_or(file).to_owned();
    let source_text = load_help_source(project, file).unwrap_or_default();
    let info = ui.add(
        root,
        Label::new(format!(
            "{file} \u{00b7} EHF source and 0.3.29K help window preview \u{00b7} links open the target page"
        ))
        .auto_size(false)
        .show_accel_char(false)
        .align(Align::Top)
        .bounds(0, 0, 0, 22),
    );
    let body = ui.add(
        root,
        Panel::new()
            .bevel_outer(Bevel::None)
            .align(Align::Client)
            .bounds(0, 0, 0, 0),
    );
    let source_group = ui.add(
        body,
        GroupBox::new("EHF source")
            .align(Align::Left)
            .bounds(0, 0, 360, 0),
    );
    let doc_key = key.clone();
    let memo = ui.add(
        source_group,
        Memo::new(source_text)
            .align(Align::Client)
            .word_wrap(false)
            .line_numbers(true)
            .scroll_bars(ScrollBars::Both)
            .bounds(0, 0, 0, 0)
            .on_change({
                let doc = doc_key.clone();
                move |text| {
                    Msg::HelpDoc(HelpDocMsg::TextChanged {
                        doc: doc.clone(),
                        text,
                    })
                }
            }),
    );
    ui.add(body, Splitter::new().align(Align::Left).min_size(160));
    let preview_group = ui.add(
        body,
        GroupBox::new("Preview (0.3.29K help window)")
            .align(Align::Client)
            .bounds(0, 0, 0, 0),
    );
    let scroll = ui.add(
        preview_group,
        ScrollBox::new().align(Align::Client).bounds(0, 0, 0, 0),
    );
    let window_color = ui.scheme().window;
    let preview_key = key.clone();
    let canvas = ui.add(
        scroll,
        Canvas::new()
            .color(window_color)
            .bounds(0, 0, HELP_PREVIEW_WIDTH, 200)
            .on_mouse(move |event| {
                if matches!(event.kind, MouseKind::Down(MouseButton::Left)) {
                    Some(Msg::HelpDoc(HelpDocMsg::PreviewClick {
                        doc: preview_key.clone(),
                        x: event.position.x,
                        y: event.position.y,
                    }))
                } else {
                    None
                }
            }),
    );
    let mut doc = HelpDoc {
        file: file.clone(),
        stem,
        memo,
        canvas,
        scroll,
        info,
        preview: Vec::new(),
        title_text,
        icon: load_help_icon(source),
    };
    refresh_help_preview(ui, &mut doc);
    doc
}

/// Redraws the rendered preview from the source memo text.
pub fn refresh_help_preview(ui: &mut Ui<Msg>, doc: &mut HelpDoc) {
    let source = ui[doc.memo].text().to_owned();
    let title = doc.title_text.clone().unwrap_or_else(|| doc.stem.clone());
    let lines = {
        let ui_ref = &*ui;
        render_help_preview(&source, Some(&title), |text| {
            ui_ref.text_size(text, false).width
        })
    };
    let widths: Vec<i32> = lines
        .iter()
        .map(|line| {
            if line.text.is_empty() {
                0
            } else {
                ui.text_size(&line.text, line.bold).width
            }
        })
        .collect();
    let height = ((lines.len() as i32) * HELP_LINE_HEIGHT + 8).max(80);
    ui[doc.canvas].set_bounds(0, 0, HELP_PREVIEW_WIDTH, height);
    let scheme = ui.scheme().clone();
    let text_color = scheme.window_text;
    let link_color = scheme.link;
    let icon = doc.icon.clone();
    let draw_lines = lines.clone();
    ui[doc.canvas].draw(move |d| {
        for (index, line) in draw_lines.iter().enumerate() {
            let y = 4 + index as i32 * HELP_LINE_HEIGHT;
            if line.icon
                && let Some(icon) = icon.as_ref()
            {
                d.image(Point::new(8, y), icon);
            }
            if !line.text.is_empty() {
                let color = if line.link.is_some() {
                    link_color
                } else {
                    text_color
                };
                if line.bold {
                    d.bold_text(Point::new(24, y), line.text.clone(), color);
                } else {
                    d.text(Point::new(24, y), line.text.clone(), color);
                }
                if line.underline {
                    let width = widths.get(index).copied().unwrap_or(0).max(1);
                    d.line(
                        Point::new(24, y + HELP_LINE_HEIGHT - 2),
                        Point::new(24 + width, y + HELP_LINE_HEIGHT - 2),
                        color,
                    );
                }
            }
        }
    });
    doc.preview = lines;
    let display = doc
        .title_text
        .clone()
        .unwrap_or_else(|| format!("{} ({})", doc.stem, doc.file));
    ui[doc.info].set_caption(format!(
        "{display} \u{00b7} EHF source and 0.3.29K help window preview \u{00b7} links open the target page"
    ));
}

/// Reloads the help page source and preview from the project (undo/redo or
/// external project changes).
pub fn refresh_help_doc(ui: &mut Ui<Msg>, doc: &mut HelpDoc, project: &Project) {
    let source = load_help_source(project, &doc.file).unwrap_or_default();
    if ui[doc.memo].text() != source {
        ui[doc.memo].set_text(source);
    }
    refresh_help_preview(ui, doc);
}

/// Builds the widgets of an editable passthrough client text document.
pub fn build_client_text_document(
    ui: &mut Ui<Msg>,
    root: Handle<Panel>,
    key: &DocKey,
    project: &Project,
    file: &str,
    bytes: &[u8],
) -> ClientTextDoc {
    let (text, encoding) = decode_client_text(bytes);
    let line_ending = detect_line_ending(bytes);
    let info = ui.add(
        root,
        Label::new(format!(
            "{file} \u{00b7} {} \u{00b7} {} \u{00b7} passthrough text",
            encoding_label(encoding),
            line_ending_label(line_ending)
        ))
        .auto_size(false)
        .show_accel_char(false)
        .align(Align::Top)
        .bounds(0, 0, 0, 22),
    );
    let doc_key = key.clone();
    let memo = ui.add(
        root,
        Memo::new(text.clone())
            .align(Align::Client)
            .word_wrap(false)
            .line_numbers(true)
            .scroll_bars(ScrollBars::Both)
            .bounds(0, 0, 0, 0)
            .on_change(move |next| {
                Msg::HelpDoc(HelpDocMsg::TextChanged {
                    doc: doc_key.clone(),
                    text: next,
                })
            }),
    );
    let mut doc = ClientTextDoc {
        file: file.to_owned(),
        memo,
        info,
        encoding,
        line_ending,
        synced_text: text,
    };
    refresh_client_text_doc(ui, &mut doc, project);
    doc
}

/// Builds a read-only summary memo for a binary passthrough client file.
pub fn build_binary_client_document(
    ui: &mut Ui<Msg>,
    root: Handle<Panel>,
    file: &str,
    bytes: &[u8],
) -> Handle<Memo<Msg>> {
    let name = file.strip_prefix("passthrough/client/").unwrap_or(file);
    ui.add(
        root,
        Label::new(format!(
            "{name} \u{00b7} binary passthrough ({}) \u{00b7} read-only",
            bytes.len()
        ))
        .auto_size(false)
        .show_accel_char(false)
        .align(Align::Top)
        .bounds(0, 0, 0, 22),
    );
    let summary = format!(
        "Binary client file: {name}\n\n{} bytes kept verbatim under passthrough/client/.\nBinary passthrough files are read-only in EO Studio.",
        bytes.len()
    );
    ui.add(
        root,
        Memo::new(summary)
            .align(Align::Client)
            .read_only(true)
            .word_wrap(true)
            .scroll_bars(ScrollBars::Both)
            .bounds(0, 0, 0, 0),
    )
}

/// Reloads an editable passthrough text document from the project.
pub fn refresh_client_text_doc(ui: &mut Ui<Msg>, doc: &mut ClientTextDoc, project: &Project) {
    let Some(bytes) = project.passthrough.get(&doc.file) else {
        return;
    };
    let (text, encoding) = decode_client_text(bytes);
    let line_ending = detect_line_ending(bytes);
    doc.encoding = encoding;
    doc.line_ending = line_ending;
    if ui[doc.memo].text() != text {
        ui[doc.memo].set_text(text.clone());
    }
    doc.synced_text = text;
    ui[doc.info].set_caption(format!(
        "{} \u{00b7} {} \u{00b7} {} \u{00b7} passthrough text",
        doc.file,
        encoding_label(doc.encoding),
        line_ending_label(doc.line_ending)
    ));
}

/// Refreshes one open client document after undo/redo or a project effect.
pub fn refresh_document(ui: &mut Ui<Msg>, document: &mut Document, project: &Project) {
    if let Some(strings) = document.strings.as_mut() {
        crate::strings_doc::refresh_strings_doc(ui, strings, project);
    } else if let Some(help) = document.help.as_mut() {
        refresh_help_doc(ui, help, project);
    } else if let Some(text) = document.client_text.as_mut() {
        refresh_client_text_doc(ui, text, project);
    }
}

/// Refreshes every open client document from the project.
pub fn refresh_all_client_documents(
    ui: &mut Ui<Msg>,
    documents: &mut [Document],
    project: &Project,
) {
    for document in documents {
        if matches!(document.key, DocKey::Text(_)) {
            refresh_document(ui, document, project);
        }
    }
}

/// Opens a client data document (`DocKey::Text`) panel.
pub fn open_text_document(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey) {
    let DocKey::Text(file) = key else {
        return;
    };
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    if file.starts_with("strings/") && file.ends_with(".toml") {
        crate::strings_doc::open_strings_document(app, ui, key);
        return;
    }
    let title = crate::documents::document_title(Some(&project), key);
    let id = key.panel_id();
    if let Some(stem) = help_stem(file) {
        let _ = stem;
        if !project.client_files.contains_key(file) {
            return;
        }
        let content = Panel::new().bevel_outer(Bevel::None);
        let (panel, root) =
            ui.dock_document(app.dock, DockPanel::new(title.as_str()).id(id), content);
        let title_text = app.pending_help_title.take();
        let help = build_help_document(ui, root, key, &project, app.bitmaps.as_ref(), title_text);
        let mut document = Document::new(key.clone(), panel, None, None, None);
        document.text = Some(help.memo);
        document.help = Some(help);
        app.documents.push(document);
    } else if let Some(rest) = file.strip_prefix("passthrough/")
        && let Some(bytes) = project.passthrough.get(rest)
    {
        let content = Panel::new().bevel_outer(Bevel::None);
        let (panel, root) =
            ui.dock_document(app.dock, DockPanel::new(title.as_str()).id(id), content);
        let mut document = Document::new(key.clone(), panel, None, None, None);
        if is_text_client_file(rest, bytes) {
            let text_doc = build_client_text_document(ui, root, key, &project, rest, bytes);
            document.text = Some(text_doc.memo);
            document.client_text = Some(text_doc);
        } else {
            let memo = build_binary_client_document(ui, root, file, bytes);
            document.text = Some(memo);
        }
        app.documents.push(document);
    } else {
        return;
    }
    let panel = app.documents.last().map(|document| document.panel);
    if let Some(panel) = panel {
        ui.activate_panel(panel);
    }
    app.focus_document(ui, key);
    app.refresh_window_menu(ui);
    app.refresh_commands(ui);
    app.sync_caption(ui);
    let message = format!("Opened {title}");
    app.log_output(ui, message.clone());
    status::set_message(ui, app.status, message);
}

impl App {
    pub(crate) fn handle_help_doc_message(&mut self, ui: &mut Ui<Msg>, message: HelpDocMsg) {
        match message {
            HelpDocMsg::TextChanged { doc, text } => {
                let kind = self
                    .documents
                    .iter()
                    .find(|d| d.key == doc)
                    .and_then(|document| {
                        document
                            .help
                            .as_ref()
                            .map(|help| (true, help.file.clone(), help.stem.clone()))
                            .or_else(|| {
                                document
                                    .client_text
                                    .as_ref()
                                    .map(|client| (false, client.file.clone(), String::new()))
                            })
                    });
                let Some((is_help, file, stem)) = kind else {
                    return;
                };
                if is_help {
                    let prepared = {
                        let Some(open) = self.open.as_ref() else {
                            return;
                        };
                        let project = &open.project;
                        let old_text = project.client_files.get(&file).cloned();
                        let new_text = text.clone().into_bytes();
                        let mut commands = Vec::new();
                        if old_text.as_deref() != Some(new_text.as_slice()) {
                            commands.push(Command::SetClientFile {
                                path: format!("client/{file}"),
                                before: old_text,
                                after: Some(new_text),
                            });
                        }
                        if let Some(mut meta) = parse_help_meta(project) {
                            let old_meta = project.client_files.get(HELP_META_FILE).cloned();
                            let trailing = text.ends_with('\n');
                            let key = meta_key_for_stem(&meta, &stem)
                                .unwrap_or_else(|| format!("{stem}.ehf"));
                            let entry = meta
                                .files
                                .entry(key)
                                .or_insert_with(|| default_help_meta(trailing));
                            entry.trailing_newline = trailing;
                            if let Ok(after) = serialize_help_meta(&meta)
                                && old_meta.as_deref() != Some(after.as_slice())
                            {
                                commands.push(Command::SetClientFile {
                                    path: format!("client/{HELP_META_FILE}"),
                                    before: old_meta,
                                    after: Some(after),
                                });
                            }
                        }
                        if commands.is_empty() {
                            return;
                        }
                        let coalesce = commands.len() == 1;
                        let command = if commands.len() == 1 {
                            commands.pop().unwrap_or(Command::Composite(Vec::new()))
                        } else {
                            Command::Composite(commands)
                        };
                        (command, coalesce)
                    };
                    let (command, coalesce) = prepared;
                    if let Err(error) = self.execute_command(ui, &doc, command, coalesce) {
                        status::set_message(ui, self.status, error);
                        return;
                    }
                    if let Some(document) = self.documents.iter_mut().find(|d| d.key == doc)
                        && let Some(help) = document.help.as_mut()
                    {
                        if ui[help.memo].text() != text {
                            ui[help.memo].set_text(text);
                        }
                        refresh_help_preview(ui, help);
                    }
                    self.log_output(ui, format!("Edited {file}"));
                    self.schedule_validation(ui, None, false);
                } else {
                    let prepared = {
                        let Some(open) = self.open.as_ref() else {
                            return;
                        };
                        let Some(document) = self.documents.iter().find(|d| d.key == doc) else {
                            return;
                        };
                        let Some(client) = document.client_text.as_ref() else {
                            return;
                        };
                        let old_bytes = open.project.passthrough.get(&file).cloned();
                        match encode_client_text(&text, client.encoding, client.line_ending) {
                            Ok(new_bytes) => Some((old_bytes, new_bytes)),
                            Err(error) => {
                                status::set_message(
                                    ui,
                                    self.status,
                                    format!(
                                        "Cannot save {file} as {}: {error}",
                                        encoding_label(client.encoding)
                                    ),
                                );
                                None
                            }
                        }
                    };
                    let Some((old_bytes, new_bytes)) = prepared else {
                        if let Some(project) = self.open.as_ref().map(|open| open.project.clone())
                            && let Some(document) = self.documents.iter_mut().find(|d| d.key == doc)
                            && let Some(client) = document.client_text.as_mut()
                        {
                            refresh_client_text_doc(ui, client, &project);
                        }
                        return;
                    };
                    if old_bytes.as_deref() == Some(new_bytes.as_slice()) {
                        return;
                    }
                    let command = Command::SetClientFile {
                        path: format!("passthrough/{file}"),
                        before: old_bytes,
                        after: Some(new_bytes),
                    };
                    if let Err(error) = self.execute_command(ui, &doc, command, true) {
                        status::set_message(ui, self.status, error);
                        return;
                    }
                    if let Some(document) = self.documents.iter_mut().find(|d| d.key == doc)
                        && let Some(client) = document.client_text.as_mut()
                    {
                        if ui[client.memo].text() != text {
                            ui[client.memo].set_text(text.clone());
                        }
                        client.synced_text = text;
                    }
                }
            }
            HelpDocMsg::PreviewClick { doc, x, y } => {
                if x < 20 || y < 4 {
                    return;
                }
                let row = ((y - 4) / HELP_LINE_HEIGHT) as usize;
                let Some((target, clicked_text)) = self
                    .documents
                    .iter()
                    .find(|d| d.key == doc)
                    .and_then(|d| d.help.as_ref())
                    .and_then(|help| help.preview.get(row))
                    .and_then(|line| {
                        line.link
                            .as_ref()
                            .map(|target| (target.clone(), line.text.clone()))
                    })
                else {
                    return;
                };
                let target_file = format!("help/{target}.txt");
                let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
                    return;
                };
                if !project.client_files.contains_key(&target_file) {
                    status::set_message(
                        ui,
                        self.status,
                        format!("Help page `{target}` does not exist"),
                    );
                    return;
                }
                if let Some(document) = self
                    .documents
                    .iter_mut()
                    .find(|d| d.key == DocKey::Text(target_file.clone()))
                {
                    if let Some(help) = document.help.as_mut() {
                        help.title_text = Some(clicked_text);
                        refresh_help_preview(ui, help);
                    }
                    let panel = document.panel;
                    ui.activate_panel(panel);
                    return;
                }
                self.pending_help_title = Some(clicked_text);
                let key = DocKey::Text(target_file);
                self.open_document(key, ui);
            }
        }
    }
}
