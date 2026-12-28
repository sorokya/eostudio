//! EHF help page documents.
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
    Align, Anchors, Bevel, Button, Canvas, CompletionContext, CompletionItem, CompletionKind,
    CompletionStyle, DockPanel, GroupBox, Handle, Image, Label, Memo, MouseButton, MouseKind,
    Panel, PickList, PickRow, Point, ScrollBars, ScrollBox, Splitter, Ui,
};
use eostudio_core::edit::Command;
use eostudio_core::project::Project;
use eostudio_core::text::decode_cp1252;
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
    /// Zero-based source line this preview row came from.
    pub source_line: usize,
}

fn wrap_help_text(text: &str, max_width: i32, measure: &impl Fn(&str) -> i32) -> Vec<String> {
    let max_width = max_width.max(80);
    if measure(text) < max_width {
        return vec![text.to_owned()];
    }
    let mut pieces = Vec::new();
    let mut start = 0usize;
    while start < text.len() && pieces.len() < 13 {
        let remaining = &text[start..];
        if measure(remaining) < max_width {
            pieces.push(remaining.to_owned());
            break;
        }
        let mut end = start;
        let mut last_space = None;
        for (offset, ch) in remaining.char_indices() {
            let next = start + offset + ch.len_utf8();
            if measure(&text[start..next]) >= max_width {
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
#[allow(dead_code)] // used by tests; the document uses the width-aware variant
pub fn render_help_preview(
    source: &str,
    title: Option<&str>,
    measure: impl Fn(&str) -> i32,
) -> Vec<PreviewLine> {
    render_help_preview_width(source, title, 420, measure)
}

/// Like [`render_help_preview`], wrapping text to `max_width` pixels so the
/// preview follows its pane width.
pub fn render_help_preview_width(
    source: &str,
    title: Option<&str>,
    max_width: i32,
    measure: impl Fn(&str) -> i32,
) -> Vec<PreviewLine> {
    let (lines, _) = help_text_lines(source);
    let mut out = Vec::new();
    for (source_line, raw) in lines.into_iter().enumerate() {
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
                source_line,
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
        for (index, piece) in wrap_help_text(&text, max_width, &measure)
            .into_iter()
            .enumerate()
        {
            out.push(PreviewLine {
                text: piece,
                underline,
                bold,
                link: (!link_target.is_empty()).then(|| link_target.clone()),
                icon: index == 0 && link_target.is_empty() && !hide_icon,
                source_line,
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
    pub title_label: Handle<Label>,
    pub preview_width: i32,
    pub preview_height: i32,
    pub preview: Vec<PreviewLine>,
    /// Text of the link that opened this page, shown on `<title>` lines.
    pub title_text: Option<String>,
    pub icon: Option<Image>,
    #[allow(dead_code)] // buttons are read by tests and keyboard focus checks
    pub link_button: Handle<Button<Msg>>,
    #[allow(dead_code)]
    pub title_button: Handle<Button<Msg>>,
    #[allow(dead_code)]
    pub bold_button: Handle<Button<Msg>>,
    pub link_picker: Handle<PickList<Msg>>,
    /// Pages offered by the link picker: `(stem, display title)`.
    pub link_pages: Vec<(String, String)>,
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

const HELP_TAGS: &[(&str, &str)] = &[
    ("title", "Page title line"),
    ("bold", "Bold heading line"),
    ("newline", "Blank line"),
    ("normal", "Normal line with small icon"),
    ("normal noicon", "Normal line without small icon"),
    ("link", "Link to another help page"),
];

fn help_completion_source(
    pages: Vec<(String, String)>,
) -> impl Fn(&CompletionContext<'_>) -> Vec<CompletionItem> + Send + Sync + 'static {
    move |context: &CompletionContext<'_>| {
        let chars: Vec<char> = context.text.chars().take(context.caret).collect();
        let line_start = chars
            .iter()
            .rposition(|ch| *ch == '\n')
            .map_or(0, |index| index + 1);
        let last_gt = chars
            .iter()
            .rposition(|ch| *ch == '>')
            .map_or(0, |index| index + 1);
        let start = line_start.max(last_gt);
        let Some(open) = (start..chars.len())
            .rev()
            .find(|index| chars[*index] == '<')
        else {
            return Vec::new();
        };
        let typed: String = chars[open + 1..].iter().collect();
        let replace = (open, context.caret);
        if let Some(page_prefix) = typed.strip_prefix("link ") {
            let needle = page_prefix.to_lowercase();
            return pages
                .iter()
                .filter(|(stem, title)| {
                    needle.is_empty()
                        || title.to_lowercase().contains(&needle)
                        || stem.to_lowercase().contains(&needle)
                })
                .map(|(stem, title)| {
                    CompletionItem::new(title.clone(), CompletionKind::Property)
                        .detail("Help page link")
                        .insert(format!("<link {stem}>{title}"))
                        .match_text(format!("{title} {stem}"))
                        .replace_range(replace.0, replace.1)
                })
                .collect::<Vec<_>>();
        }
        let trimmed = typed.trim_start();
        if trimmed.starts_with("link ") || trimmed == "link" {
            return vec![
                CompletionItem::new("link page", CompletionKind::Property)
                    .detail("Link line: pick a page or type its name")
                    .insert("<link ")
                    .caret(6)
                    .replace_range(replace.0, replace.1),
            ];
        }
        let needle = trimmed.to_lowercase();
        HELP_TAGS
            .iter()
            .filter(|(name, _)| needle.is_empty() || name.starts_with(&needle))
            .map(|(name, detail)| {
                let text = format!("<{name}>");
                let caret = if *name == "link" { Some(6) } else { None };
                let mut item = CompletionItem::new(text.clone(), CompletionKind::Keyword)
                    .detail(*detail)
                    .insert(if *name == "link" {
                        "<link ".to_owned()
                    } else {
                        text
                    })
                    .match_text((*name).to_owned())
                    .replace_range(replace.0, replace.1);
                if let Some(caret) = caret {
                    item = item.caret(caret);
                }
                item
            })
            .collect()
    }
}

/// Scrolls the rendered preview so `line` of the source is visible.
fn scroll_preview_to_line(ui: &mut Ui<Msg>, doc: &HelpDoc, line: usize) {
    let row = doc
        .preview
        .iter()
        .position(|line_info| line_info.source_line >= line)
        .or_else(|| doc.preview.len().checked_sub(1));
    let Some(row) = row else {
        return;
    };
    let target = (row as i32 * HELP_LINE_HEIGHT - HELP_LINE_HEIGHT).max(0);
    ui[doc.scroll].scroll_to(Point::new(0, target));
}

/// Scrolls the rendered preview so the source line at the caret is visible.
fn scroll_preview_to_caret(ui: &mut Ui<Msg>, doc: &HelpDoc) {
    let caret = ui[doc.memo].caret();
    let line = ui[doc.memo]
        .text()
        .chars()
        .take(caret)
        .filter(|ch| *ch == '\n')
        .count();
    scroll_preview_to_line(ui, doc, line);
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
    let display_title = title_text
        .clone()
        .unwrap_or_else(|| crate::display::help_page_title(&stem));
    let header = crate::shell::doc_header::build_default(
        ui,
        root,
        display_title,
        crate::display::help_detail(source_text.lines().count()),
    );
    let hint = format!("client/{file}");
    ui[header.title].set_hint(hint.clone());
    ui[header.detail].set_hint(hint);
    let info = header.detail;
    let title_label = header.title;
    let body = ui.add(
        root,
        Panel::new()
            .bevel_outer(Bevel::None)
            .align(Align::Client)
            .bounds(0, 0, 0, 0),
    );
    let source_group = ui.add(
        body,
        GroupBox::new("Help Page Source")
            .align(Align::Left)
            .bounds(0, 0, 360, 0),
    );
    let doc_key = key.clone();
    let link_button = ui.add(
        source_group,
        Button::new("Insert &Link")
            .hint("Insert a link to another help page")
            .anchors(Anchors::LEFT | Anchors::TOP)
            .bounds(8, 16, 88, 23)
            .on_click(Msg::HelpDoc(HelpDocMsg::OpenLinkPicker {
                doc: doc_key.clone(),
            })),
    );
    let title_button = ui.add(
        source_group,
        Button::new("&Title")
            .hint("Make this line the page title")
            .anchors(Anchors::LEFT | Anchors::TOP)
            .bounds(100, 16, 62, 23)
            .on_click(Msg::HelpDoc(HelpDocMsg::InsertTag {
                doc: doc_key.clone(),
                tag: "title".to_owned(),
            })),
    );
    let bold_button = ui.add(
        source_group,
        Button::new("&Bold")
            .hint("Make this line a bold heading")
            .anchors(Anchors::LEFT | Anchors::TOP)
            .bounds(166, 16, 62, 23)
            .on_click(Msg::HelpDoc(HelpDocMsg::InsertTag {
                doc: doc_key.clone(),
                tag: "bold".to_owned(),
            })),
    );
    let mut link_pages: Vec<(String, String)> = help_pages(project)
        .into_iter()
        .map(|(_file, stem)| {
            let title = crate::display::help_page_title(&stem);
            (stem, title)
        })
        .collect();
    link_pages.sort_by(|left, right| {
        left.1
            .to_lowercase()
            .cmp(&right.1.to_lowercase())
            .then_with(|| left.0.cmp(&right.0))
    });
    let completion_pages = link_pages.clone();
    let memo = ui.add(
        source_group,
        Memo::new(source_text)
            .accessible_name("Help page source")
            .word_wrap(false)
            .line_numbers(true)
            .scroll_bars(ScrollBars::Both)
            .completion_style(CompletionStyle::IntelliSense)
            .completion_source(help_completion_source(completion_pages))
            .auto_completion(true)
            .auto_completion_triggers("<")
            .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP | Anchors::BOTTOM)
            .bounds(8, 44, 338, 260)
            .on_caret({
                let doc = doc_key.clone();
                move |caret| {
                    Msg::HelpDoc(HelpDocMsg::CaretMoved {
                        doc: doc.clone(),
                        caret,
                    })
                }
            })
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
        GroupBox::new("Preview (Game Help Window)")
            .align(Align::Client)
            .bounds(0, 0, 0, 0),
    );
    let probe_doc = key.clone();
    ui.add(
        preview_group,
        Canvas::new()
            .visible(false)
            .align(Align::Client)
            .bounds(0, 0, 1, 1)
            .on_resize(move |size| {
                Msg::HelpDoc(HelpDocMsg::PreviewResize {
                    doc: probe_doc.clone(),
                    width: size.width,
                    height: size.height,
                })
            }),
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
    let picker_doc = key.clone();
    let link_picker = ui.add(
        root,
        PickList::new()
            .accessible_name("Choose help page")
            .placeholder("Filter pages\u{2026}")
            .visible_rows(10)
            .width(320)
            .on_pick(move |row| {
                Msg::HelpDoc(HelpDocMsg::LinkPicked {
                    doc: picker_doc.clone(),
                    row,
                })
            })
            .on_cancel(Msg::HelpDoc(HelpDocMsg::LinkPickCancel)),
    );
    let mut doc = HelpDoc {
        file: file.clone(),
        stem,
        memo,
        canvas,
        scroll,
        info,
        title_label,
        preview_width: HELP_PREVIEW_WIDTH,
        preview_height: 200,
        preview: Vec::new(),
        title_text,
        icon: load_help_icon(source),
        link_button,
        title_button,
        bold_button,
        link_picker,
        link_pages,
    };
    refresh_help_preview(ui, &mut doc);
    doc
}

/// Redraws the rendered preview from the source memo text.
pub fn refresh_help_preview(ui: &mut Ui<Msg>, doc: &mut HelpDoc) {
    let source = ui[doc.memo].text().to_owned();
    let title = doc
        .title_text
        .clone()
        .unwrap_or_else(|| crate::display::help_page_title(&doc.stem));
    let canvas_width = (doc.preview_width - 24).max(200);
    let wrap_width = (canvas_width - 32).max(120);
    let lines = {
        let ui_ref = &*ui;
        render_help_preview_width(&source, Some(&title), wrap_width, |text| {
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
    ui[doc.canvas].set_bounds(0, 0, canvas_width, height);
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
        .unwrap_or_else(|| crate::display::help_page_title(&doc.stem));
    if ui[doc.title_label].caption() != display {
        ui[doc.title_label].set_caption(display);
    }
    let line_count = ui[doc.memo].text().lines().count();
    ui[doc.info].set_caption(crate::display::help_detail(line_count));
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

/// Refreshes one open client document after undo/redo or a project effect.
pub fn refresh_document(ui: &mut Ui<Msg>, document: &mut Document, project: &Project) {
    if let Some(strings) = document.strings.as_mut() {
        crate::strings_doc::refresh_strings_doc(ui, strings, project);
    } else if let Some(help) = document.help.as_mut() {
        refresh_help_doc(ui, help, project);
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
    if help_stem(file).is_none() || !project.client_files.contains_key(file) {
        return;
    }
    let title = crate::documents::document_title(Some(&project), key);
    let id = key.panel_id();
    let content = Panel::new().bevel_outer(Bevel::None);
    let (panel, root) = ui.dock_document(app.dock, DockPanel::new(title.as_str()).id(id), content);
    let title_text = app.pending_help_title.take();
    let help = build_help_document(ui, root, key, &project, app.bitmaps.as_ref(), title_text);
    let mut document = Document::new(key.clone(), panel, None, None, None);
    document.text = Some(help.memo);
    document.help = Some(help);
    app.documents.push(document);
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

fn show_create_help_page_dialog(
    ui: &mut Ui<Msg>,
    owner: bevel::FormId,
    doc: DocKey,
    target: String,
) {
    let width = 440;
    let height = 174;
    let doc_for_result = doc.clone();
    let target_for_result = target.clone();
    let mut form = ui
        .form()
        .caption("Missing Help Page")
        .size(width, height)
        .border(bevel::BorderStyle::Dialog)
        .modal(owner)
        .centered()
        .on_result(move |result| {
            Msg::HelpDoc(HelpDocMsg::CreateLinkPageResult {
                doc: doc_for_result.clone(),
                target: target_for_result.clone(),
                result,
            })
        });
    let title = crate::display::help_page_title(&target);
    form.add(
        Label::new(format!(
            "The linked help page \"{title}\" does not exist yet."
        ))
        .show_accel_char(false)
        .word_wrap(true)
        .bounds(14, 16, width - 28, 36),
    );
    form.add(
        Label::new("Create it and add it to the project?")
            .show_accel_char(false)
            .bounds(14, 58, width - 28, 18),
    );
    form.add(
        Button::new("Create This Page")
            .default(true)
            .modal_result(bevel::ModalResult::Ok)
            .bounds(width - 14 - 132 - 8 - 78, height - 30 - 23, 132, 23),
    );
    form.add(
        Button::new("Cancel")
            .cancel(true)
            .modal_result(bevel::ModalResult::Cancel)
            .bounds(width - 14 - 78, height - 30 - 23, 78, 23),
    );
}

fn line_bounds_chars(text: &str, caret: usize) -> (usize, usize, usize) {
    let chars: Vec<char> = text.chars().collect();
    let caret = caret.min(chars.len());
    let mut start = caret;
    while start > 0 && chars[start - 1] != '\n' {
        start -= 1;
    }
    let mut end = caret;
    while end < chars.len() && chars[end] != '\n' {
        end += 1;
    }
    (start, end, caret)
}

fn leading_tag_end(text: &str, line_start: usize, line_end: usize) -> Option<usize> {
    let chars: Vec<char> = text.chars().collect();
    if chars.get(line_start) != Some(&'<') {
        return None;
    }
    (line_start + 1..line_end)
        .find(|index| chars[*index] == '>')
        .map(|index| index + 1)
}

fn replace_tag_at_line(text: &str, caret: usize, tag: &str) -> (String, usize) {
    let (start, end, caret) = line_bounds_chars(text, caret);
    let chars: Vec<char> = text.chars().collect();
    let tag_text = format!("<{tag}>");
    let lead = leading_tag_end(text, start, end);
    let (remove_start, remove_end) = match lead {
        Some(lead_end) => (start, lead_end),
        None => (start, start),
    };
    let mut out: String = chars[..remove_start].iter().collect();
    out.push_str(&tag_text);
    out.extend(chars[remove_end..].iter());
    let inserted_len = tag_text.chars().count();
    let new_caret = if remove_start == remove_end {
        if caret >= start {
            caret + inserted_len
        } else {
            caret
        }
    } else {
        start + inserted_len
    };
    (out, new_caret)
}

fn insert_link_at_line(text: &str, caret: usize, stem: &str, title: &str) -> (String, usize) {
    let (start, end, caret) = line_bounds_chars(text, caret);
    let chars: Vec<char> = text.chars().collect();
    let line: String = chars[start..end].iter().collect();
    let tag = format!("<link {stem}>");
    let lead = leading_tag_end(text, start, end);
    let existing_text_empty = if let Some(lead_end) = lead {
        chars[lead_end..end]
            .iter()
            .collect::<String>()
            .trim()
            .is_empty()
    } else {
        line.trim().is_empty()
    };
    let (remove_start, remove_end, insert) = if existing_text_empty {
        (start, lead.unwrap_or(end), format!("{tag}{title}"))
    } else if let Some(lead_end) = lead {
        (start, lead_end, tag.clone())
    } else {
        (start, start, tag.clone())
    };
    let mut out: String = chars[..remove_start].iter().collect();
    out.push_str(&insert);
    out.extend(chars[remove_end..].iter());
    let inserted_len = insert.chars().count();
    let new_caret = if remove_start == remove_end {
        if caret >= start {
            caret + inserted_len
        } else {
            caret
        }
    } else {
        start + inserted_len
    };
    (out, new_caret)
}

impl App {
    pub(crate) fn handle_help_doc_message(&mut self, ui: &mut Ui<Msg>, message: HelpDocMsg) {
        match message {
            HelpDocMsg::TextChanged { doc, text } => {
                self.apply_help_source(ui, &doc, text, true, None);
            }
            HelpDocMsg::CaretMoved { doc, caret } => {
                if let Some(help) = self
                    .documents
                    .iter()
                    .find(|d| d.key == doc)
                    .and_then(|document| document.help.as_ref())
                {
                    let line = ui[help.memo]
                        .text()
                        .chars()
                        .take(caret)
                        .filter(|ch| *ch == '\n')
                        .count();
                    scroll_preview_to_line(ui, help, line);
                }
            }
            HelpDocMsg::OpenLinkPicker { doc } => {
                let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
                    return;
                };
                let mut pages: Vec<(String, String)> = help_pages(&project)
                    .into_iter()
                    .map(|(_file, stem)| {
                        let title = crate::display::help_page_title(&stem);
                        (stem, title)
                    })
                    .collect();
                pages.sort_by(|left, right| {
                    left.1
                        .to_lowercase()
                        .cmp(&right.1.to_lowercase())
                        .then_with(|| left.0.cmp(&right.0))
                });
                let rows: Vec<PickRow> = pages
                    .iter()
                    .map(|(stem, title)| PickRow::new(title.clone()).detail(stem.clone()))
                    .collect();
                if rows.is_empty() {
                    status::set_message(ui, self.status, "There are no help pages to link to");
                    return;
                }
                let Some(help) = self
                    .documents
                    .iter_mut()
                    .find(|d| d.key == doc)
                    .and_then(|document| document.help.as_mut())
                else {
                    return;
                };
                help.link_pages = pages;
                let pick = help.link_picker;
                let button = help.link_button;
                ui[pick].set_filter("");
                ui[pick].set_rows(rows);
                ui.open_pick_list_below(pick, button);
            }
            HelpDocMsg::LinkPicked { doc, row } => {
                let picked = self
                    .documents
                    .iter()
                    .find(|d| d.key == doc)
                    .and_then(|document| document.help.as_ref())
                    .and_then(|help| Some((help.memo, help.link_pages.get(row).cloned()?)));
                let Some((memo, (stem, title))) = picked else {
                    return;
                };
                let text = ui[memo].text().to_owned();
                let caret = ui[memo].caret();
                let (new_text, new_caret) = insert_link_at_line(&text, caret, &stem, &title);
                self.apply_help_source(ui, &doc, new_text, false, Some(new_caret));
            }
            HelpDocMsg::LinkPickCancel => {}
            HelpDocMsg::InsertTag { doc, tag } => {
                let Some(memo) = self
                    .documents
                    .iter()
                    .find(|d| d.key == doc)
                    .and_then(|document| document.help.as_ref())
                    .map(|help| help.memo)
                else {
                    return;
                };
                let text = ui[memo].text().to_owned();
                let caret = ui[memo].caret();
                let (new_text, new_caret) = replace_tag_at_line(&text, caret, &tag);
                self.apply_help_source(ui, &doc, new_text, false, Some(new_caret));
            }
            HelpDocMsg::CreateLinkPageResult {
                doc,
                target,
                result,
            } => {
                let _ = doc;
                if result != bevel::ModalResult::Ok {
                    return;
                }
                let built = {
                    let Some(open) = self.open.as_ref() else {
                        return;
                    };
                    new_help_page_command(&open.project, &target)
                };
                let (command, file) = match built {
                    Ok(built) => built,
                    Err(error) => {
                        status::set_message(
                            ui,
                            self.status,
                            format!("Could not create the help page: {error}"),
                        );
                        return;
                    }
                };
                match self.execute_project_command(ui, command) {
                    Ok(notice) => {
                        self.open_document(DocKey::Text(file.clone()), ui);
                        let stem = help_stem(&file).unwrap_or(&file);
                        let message = notice.unwrap_or_else(|| {
                            format!(
                                "Created help page {}",
                                crate::display::help_page_title(stem)
                            )
                        });
                        status::set_message(ui, self.status, message.clone());
                        self.log_output(ui, message);
                    }
                    Err(error) => status::set_message(ui, self.status, error),
                }
            }
            HelpDocMsg::PreviewResize { doc, width, height } => {
                if let Some(document) = self.documents.iter_mut().find(|d| d.key == doc)
                    && let Some(help) = document.help.as_mut()
                    && width > 0
                    && (help.preview_width != width || help.preview_height != height)
                {
                    help.preview_width = width;
                    help.preview_height = height;
                    refresh_help_preview(ui, help);
                    scroll_preview_to_caret(ui, help);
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
                    show_create_help_page_dialog(ui, self.form, doc, target);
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
                self.open_document_preview(key, ui);
            }
        }
    }

    fn apply_help_source(
        &mut self,
        ui: &mut Ui<Msg>,
        doc: &DocKey,
        text: String,
        typing: bool,
        caret: Option<usize>,
    ) {
        let kind = self
            .documents
            .iter()
            .find(|d| &d.key == doc)
            .and_then(|document| {
                document
                    .help
                    .as_ref()
                    .map(|help| (help.file.clone(), help.stem.clone()))
            });
        let Some((file, stem)) = kind else {
            return;
        };
        let prepared = {
            let Some(open) = self.open.as_ref() else {
                return;
            };
            let project = &open.project;
            let old_text = project.client_files.get(&file).cloned();
            let old_source = old_text
                .as_deref()
                .and_then(|bytes| std::str::from_utf8(bytes).ok())
                .unwrap_or("")
                .to_owned();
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
                let key = meta_key_for_stem(&meta, &stem).unwrap_or_else(|| format!("{stem}.ehf"));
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
            (command, coalesce, old_source)
        };
        let (command, coalesce, old_source) = prepared;
        if let Some(document) = self.documents.iter_mut().find(|d| &d.key == doc) {
            if typing {
                let continues = document.text_edit_continues(&old_source, &text);
                if !continues {
                    document.undo.seal();
                }
            } else {
                document.reset_text_edit();
                document.undo.seal();
            }
        }
        if let Err(error) = self.execute_command(
            ui,
            doc,
            command,
            if typing && coalesce { coalesce } else { false },
        ) {
            status::set_message(ui, self.status, error);
            return;
        }
        let memo = self
            .documents
            .iter()
            .find(|d| &d.key == doc)
            .and_then(|document| document.help.as_ref())
            .map(|help| help.memo);
        if let Some(memo) = memo
            && ui[memo].text() != text
        {
            ui[memo].set_text(text);
            if let Some(caret) = caret {
                ui[memo].set_caret(caret);
            }
        } else if let Some(memo) = memo
            && let Some(caret) = caret
        {
            ui[memo].set_caret(caret);
        }
        if let Some(document) = self.documents.iter_mut().find(|d| &d.key == doc)
            && let Some(help) = document.help.as_mut()
        {
            refresh_help_preview(ui, help);
            scroll_preview_to_caret(ui, help);
        }
        self.schedule_validation(ui, None, false);
    }
}
