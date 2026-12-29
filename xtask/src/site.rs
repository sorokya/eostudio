//! Website captures and publishing for the static page under `site/`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};

const SITE_DIR: &str = "site";
const MEDIA_DIR: &str = "site/media";
const STAGE_DIR: &str = "target/site";

pub(crate) fn run(args: &mut impl Iterator<Item = String>, root: &Path) -> Result<()> {
    let action = args.next().unwrap_or_default();
    match action.as_str() {
        "capture" => capture(args, root),
        "check" => {
            let report = inspect_site(root)?;
            print_report(&report);
            if report.errors.is_empty() {
                Ok(())
            } else {
                bail!("site check failed:\n{}", report.errors.join("\n"))
            }
        }
        "build" => build(root),
        "publish" => publish(root),
        "" => bail!("site needs a command: capture, check, build or publish"),
        other => bail!("unknown site command `{other}`"),
    }
}

fn capture(args: &mut impl Iterator<Item = String>, root: &Path) -> Result<()> {
    let mut names = Vec::new();
    let mut list = false;
    for arg in args {
        match arg.as_str() {
            "--list" => list = true,
            other if other.starts_with('-') => bail!("unknown site capture option `{other}`"),
            other => names.push(other.to_owned()),
        }
    }
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    if list {
        let status = Command::new(&cargo)
            .current_dir(root)
            .args([
                "test",
                "--release",
                "-q",
                "-p",
                "eostudio",
                "site::site_list",
                "--",
                "--nocapture",
            ])
            .env("EOSTUDIO_SITE_LIST", "1")
            .status()
            .context("cannot run cargo test for the site scene list")?;
        if !status.success() {
            bail!("could not list the site captures (status {status})");
        }
        return Ok(());
    }
    let out = root.join(MEDIA_DIR);
    fs::create_dir_all(&out).context("create site/media")?;
    let out = out
        .canonicalize()
        .context("resolve site/media output folder")?;
    let scenes = if names.is_empty() {
        "all".to_owned()
    } else {
        names.join(",")
    };
    let status = Command::new(&cargo)
        .current_dir(root)
        .args([
            "test",
            "--release",
            "-q",
            "-p",
            "eostudio",
            "site::site_capture",
            "--",
            "--ignored",
            "--nocapture",
        ])
        .env("EOSTUDIO_SITE_OUT", &out)
        .env("EOSTUDIO_SITE_SCENES", &scenes)
        .status()
        .context("cannot run cargo test for the site captures")?;
    if !status.success() {
        bail!(
            "site capture failed (status {status}); check that the test data are unpacked \
             (`cargo xtask testdata` or EOSTUDIO_TESTDATA) and ffmpeg is installed"
        );
    }
    Ok(())
}

fn build(root: &Path) -> Result<()> {
    let report = inspect_site(root)?;
    print_report(&report);
    if !report.errors.is_empty() {
        bail!("site check failed:\n{}", report.errors.join("\n"));
    }
    let site = root.join(SITE_DIR);
    let stage = root.join(STAGE_DIR);
    if stage.exists() {
        fs::remove_dir_all(&stage).context("clear target/site")?;
    }
    fs::create_dir_all(&stage).context("create target/site")?;
    let mut files: Vec<String> = report.referenced.iter().cloned().collect();
    files.push("index.html".to_owned());
    files.sort();
    files.dedup();
    let mut bytes = 0u64;
    for relative in &files {
        let source = site.join(relative);
        let dest = stage.join(relative);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).with_context(|| format!("create {}", parent.display()))?;
        }
        fs::copy(&source, &dest)
            .with_context(|| format!("copy {} to {}", source.display(), dest.display()))?;
        bytes += fs::metadata(&source).map(|m| m.len()).unwrap_or(0);
    }
    fs::write(stage.join(".nojekyll"), b"").context("write target/site/.nojekyll")?;
    println!(
        "built target/site: {} files, {}",
        files.len() + 1,
        human_size(bytes)
    );
    Ok(())
}

fn publish(root: &Path) -> Result<()> {
    build(root)?;
    let stage = root.join(STAGE_DIR);
    if !stage.is_dir() {
        bail!("target/site was not created");
    }
    let git_dir = git_output(root, &["rev-parse", "--absolute-git-dir"])?;
    let index = root.join(format!("target/.site-publish-index-{}", std::process::id()));
    if index.exists() {
        let _ = fs::remove_file(&index);
    }
    let add = git_command(root, &git_dir, &stage, &index)
        .args(["add", "-f", "-A", "."])
        .status()
        .context("run git add for gh-pages")?;
    if !add.success() {
        let _ = fs::remove_file(&index);
        bail!("git add for the website failed with {add}");
    }
    let tree = match git_output_env(root, &git_dir, &stage, &index, &["write-tree"]) {
        Ok(tree) => tree,
        Err(error) => {
            let _ = fs::remove_file(&index);
            return Err(error);
        }
    };
    let author_name = git_config(root, "user.name").unwrap_or_else(|| "EO Studio".to_owned());
    let author_email =
        git_config(root, "user.email").unwrap_or_else(|| "eostudio@localhost".to_owned());
    let mut commit = git_command(root, &git_dir, &stage, &index);
    commit
        .args(["commit-tree", &tree, "-m", "Website"])
        .env("GIT_AUTHOR_NAME", &author_name)
        .env("GIT_AUTHOR_EMAIL", &author_email)
        .env("GIT_COMMITTER_NAME", &author_name)
        .env("GIT_COMMITTER_EMAIL", &author_email)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let output = commit
        .output()
        .context("run git commit-tree for gh-pages")?;
    let _ = fs::remove_file(&index);
    if !output.status.success() {
        bail!(
            "git commit-tree failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    let commit_id = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if commit_id.is_empty() {
        bail!("git commit-tree returned no commit id");
    }
    let update = Command::new("git")
        .current_dir(root)
        .args(["update-ref", "refs/heads/gh-pages", &commit_id])
        .status()
        .context("run git update-ref for gh-pages")?;
    if !update.success() {
        bail!("git update-ref refs/heads/gh-pages failed with {update}");
    }
    println!(
        "wrote branch gh-pages at {}",
        &commit_id[..commit_id.len().min(12)]
    );
    println!("push it with: git push origin gh-pages");
    Ok(())
}

fn git_command(root: &Path, git_dir: &str, work_tree: &Path, index: &Path) -> Command {
    let mut command = Command::new("git");
    command
        .current_dir(root)
        .arg("--git-dir")
        .arg(git_dir)
        .arg("--work-tree")
        .arg(work_tree)
        .env("GIT_INDEX_FILE", index);
    command
}

fn git_output(root: &Path, args: &[&str]) -> Result<String> {
    let output = Command::new("git")
        .current_dir(root)
        .args(args)
        .output()
        .with_context(|| format!("run git {}", args.join(" ")))?;
    if !output.status.success() {
        bail!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn git_output_env(
    root: &Path,
    git_dir: &str,
    work_tree: &Path,
    index: &Path,
    args: &[&str],
) -> Result<String> {
    let output = git_command(root, git_dir, work_tree, index)
        .args(args)
        .output()
        .with_context(|| format!("run git {}", args.join(" ")))?;
    if !output.status.success() {
        bail!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn git_config(root: &Path, key: &str) -> Option<String> {
    let output = Command::new("git")
        .current_dir(root)
        .args(["config", "--get", key])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let value = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    (!value.is_empty()).then_some(value)
}

#[derive(Default)]
struct Report {
    referenced: BTreeSet<String>,
    media: Vec<(String, u64)>,
    errors: Vec<String>,
}

fn inspect_site(root: &Path) -> Result<Report> {
    let site = root.join(SITE_DIR);
    let mut report = Report::default();
    let html = fs::read_to_string(site.join("index.html"))
        .with_context(|| format!("read {}", site.join("index.html").display()))?;
    let css = fs::read_to_string(site.join("style.css")).ok();
    let js = fs::read_to_string(site.join("site.js")).ok();

    let tags = parse_tags(&html);
    let ids: BTreeSet<String> = tags
        .iter()
        .filter_map(|tag| tag.attr("id").map(str::to_owned))
        .collect();
    let mut local_refs: Vec<String> = Vec::new();
    let mut images: Vec<(String, Option<i32>, Option<i32>)> = Vec::new();
    let mut favicons: Vec<(String, Option<(u32, u32)>)> = Vec::new();
    let mut videos: Vec<String> = Vec::new();
    let mut shots: Vec<String> = Vec::new();

    for tag in &tags {
        for (name, value) in &tag.attrs {
            match name.as_str() {
                "href" => {
                    if let Some(id) = value.strip_prefix('#') {
                        if !ids.contains(id) {
                            report
                                .errors
                                .push(format!("link to #{id} has no matching id"));
                        }
                    } else if is_local(value) {
                        local_refs.push(value.clone());
                    }
                }
                "src" => {
                    if is_local(value) {
                        local_refs.push(value.clone());
                    }
                }
                "content" if value.starts_with("media/") => {
                    local_refs.push(value.clone());
                }
                _ => {}
            }
        }
        if tag.name == "img" {
            let Some(src) = tag.attr("src") else {
                report.errors.push("an img has no src".to_owned());
                continue;
            };
            let width = tag.attr("width").and_then(|w| w.parse().ok());
            let height = tag.attr("height").and_then(|h| h.parse().ok());
            if tag.attr("width").is_some() && width.is_none()
                || tag.attr("height").is_some() && height.is_none()
            {
                report
                    .errors
                    .push(format!("{src}: width/height must be whole numbers"));
            }
            if width.is_none() || height.is_none() {
                report
                    .errors
                    .push(format!("{src}: img needs width and height attributes"));
            }
            images.push((src.to_owned(), width, height));
        }
        if tag.name == "figure"
            && let Some(video) = tag.attr("data-video")
        {
            videos.push(video.to_owned());
        }
        if let Some(shot) = tag.attr("data-shot") {
            shots.push(shot.to_owned());
        }
        if tag.name == "link"
            && tag.attr("rel").is_some_and(|rel| {
                rel.split_whitespace()
                    .any(|part| part.eq_ignore_ascii_case("icon"))
            })
            && let Some(href) = tag.attr("href")
            && is_local(href)
        {
            let sizes = tag.attr("sizes").map(parse_icon_sizes);
            if tag.attr("sizes").is_some() && sizes == Some(None) {
                report
                    .errors
                    .push(format!("{href}: sizes must be WIDTHxHEIGHT, like 32x32"));
            }
            favicons.push((href.to_owned(), sizes.flatten()));
        }
    }

    let mut expected_media: BTreeSet<String> = BTreeSet::new();
    if let Some(css) = &css {
        for url in css_urls(css) {
            if is_local(&url) {
                if let Some(clean) = clean_relative(&url)
                    && clean.starts_with("media/")
                {
                    expected_media.insert(clean);
                }
                local_refs.push(url);
            }
        }
    }
    if let Some(js) = &js {
        // The script only builds media paths from data attributes, but keep an eye on
        // literal local references too so a newly added file cannot go unchecked.
        for literal in string_literals(js) {
            if (literal.starts_with("media/")
                || literal.starts_with("fonts/")
                || literal.ends_with(".css")
                || literal.ends_with(".js"))
                && !literal.contains("${")
                && !literal.ends_with('/')
            {
                local_refs.push(literal);
            }
        }
    }

    for video in &videos {
        for ext in ["webm", "mp4", "png"] {
            let relative = format!("media/{video}.{ext}");
            expected_media.insert(relative.clone());
            local_refs.push(relative);
        }
    }
    for shot in &shots {
        let relative = format!("media/{shot}.png");
        expected_media.insert(relative.clone());
        local_refs.push(relative);
    }
    for (src, _, _) in &images {
        if src.starts_with("media/") {
            expected_media.insert(src.clone());
        }
    }
    for (href, _) in &favicons {
        if let Some(clean) = clean_relative(href)
            && clean.starts_with("media/")
        {
            expected_media.insert(clean);
        }
    }

    let mut seen: BTreeSet<String> = BTreeSet::new();
    for reference in &local_refs {
        let Some(clean) = clean_relative(reference) else {
            report
                .errors
                .push(format!("path escapes the site folder: {reference}"));
            continue;
        };
        if !seen.insert(clean.clone()) {
            continue;
        }
        let path = site.join(&clean);
        if !path.is_file() {
            report.errors.push(format!("missing file: {clean}"));
            continue;
        }
        report.referenced.insert(clean);
    }

    // Every picture's declared size is the PNG's real size.
    for (src, width, height) in &images {
        let clean = clean_relative(src).unwrap_or_else(|| src.clone());
        let path = site.join(&clean);
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            report.errors.push(format!("{src}: not a PNG picture"));
            continue;
        }
        if let Some((real_w, real_h)) = png_size(&bytes) {
            if let (Some(w), Some(h)) = (width, height)
                && (*w != real_w as i32 || *h != real_h as i32)
            {
                report.errors.push(format!(
                    "{src}: width/height say {w}x{h}, picture is {real_w}x{real_h}"
                ));
            }
        } else {
            report.errors.push(format!("{src}: unreadable PNG header"));
        }
    }

    // Favicons are PNGs at the size their link declares.
    for (href, declared) in &favicons {
        let clean = clean_relative(href).unwrap_or_else(|| href.clone());
        let path = site.join(&clean);
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            report.errors.push(format!("{href}: not a PNG picture"));
            continue;
        }
        let Some((real_w, real_h)) = png_size(&bytes) else {
            report.errors.push(format!("{href}: unreadable PNG header"));
            continue;
        };
        match declared {
            Some((w, h)) if (*w, *h) != (real_w, real_h) => report.errors.push(format!(
                "{href}: sizes say {w}x{h}, picture is {real_w}x{real_h}"
            )),
            None => report
                .errors
                .push(format!("{href}: link rel=icon needs a sizes attribute")),
            _ => {}
        }
    }

    // Each recording exists in all three formats and has the stated size.
    for video in &videos {
        let png = site.join(format!("media/{video}.png"));
        let webm = site.join(format!("media/{video}.webm"));
        let mp4 = site.join(format!("media/{video}.mp4"));
        for (label, path) in [("png", &png), ("webm", &webm), ("mp4", &mp4)] {
            if !path.is_file() {
                report
                    .errors
                    .push(format!("data-video={video} has no {label}"));
            }
        }
        let declared = images.iter().find(|(src, _, _)| {
            src == &format!("media/{video}.png") || src == &format!("./media/{video}.png")
        });
        let Some((_, Some(w), Some(h))) = declared else {
            report.errors.push(format!(
                "data-video={video} has no poster with width/height"
            ));
            continue;
        };
        if webm.is_file() {
            match probe_video(&webm) {
                Ok((vw, vh)) if vw == *w as u32 && vh == *h as u32 => {}
                Ok((vw, vh)) => report.errors.push(format!(
                    "media/{video}.webm is {vw}x{vh}, poster says {w}x{h}"
                )),
                Err(error) => report.errors.push(format!("media/{video}.webm: {error}")),
            }
        }
        if mp4.is_file() {
            match probe_video(&mp4) {
                Ok((vw, vh)) if vw == *w as u32 && vh == *h as u32 => {}
                Ok((vw, vh)) => report.errors.push(format!(
                    "media/{video}.mp4 is {vw}x{vh}, poster says {w}x{h}"
                )),
                Err(error) => report.errors.push(format!("media/{video}.mp4: {error}")),
            }
        }
    }

    // No unused media, and no stray files that the page does not use.
    let media_root = root.join(MEDIA_DIR);
    let mut actual: BTreeMap<String, u64> = BTreeMap::new();
    if media_root.is_dir() {
        walk_files(&media_root, &media_root, &mut actual)?;
    }
    for relative in actual.keys() {
        if !expected_media.contains(relative) {
            report.errors.push(format!("unused media: {relative}"));
        }
    }
    for relative in &expected_media {
        if !actual.contains_key(relative) {
            report.errors.push(format!("missing media: {relative}"));
        }
    }
    let mut ordered: Vec<(String, u64)> = actual.into_iter().collect();
    ordered.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    report.media = ordered;
    Ok(report)
}

fn print_report(report: &Report) {
    for error in &report.errors {
        println!("problem: {error}");
    }
    let total: u64 = report.media.iter().map(|(_, size)| size).sum();
    println!(
        "site media: {} files, {} total",
        report.media.len(),
        human_size(total)
    );
    println!("5 largest files:");
    for (path, size) in report.media.iter().take(5) {
        println!("  {:>9}  {}", human_size(*size), path);
    }
}

fn human_size(bytes: u64) -> String {
    if bytes >= 1_000_000 {
        format!("{:.2} MB", bytes as f64 / 1_000_000.0)
    } else if bytes >= 1_000 {
        format!("{:.1} KB", bytes as f64 / 1_000.0)
    } else {
        format!("{bytes} B")
    }
}

fn parse_icon_sizes(value: &str) -> Option<(u32, u32)> {
    let (width, height) = value.trim().split_once(['x', 'X'])?;
    Some((width.trim().parse().ok()?, height.trim().parse().ok()?))
}

fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 24 || &bytes[..8] != b"\x89PNG\r\n\x1a\n" {
        return None;
    }
    let width = u32::from_be_bytes(bytes[16..20].try_into().ok()?);
    let height = u32::from_be_bytes(bytes[20..24].try_into().ok()?);
    Some((width, height))
}

fn probe_video(path: &Path) -> Result<(u32, u32), String> {
    let output = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height",
            "-of",
            "csv=p=0",
        ])
        .arg(path)
        .output()
        .map_err(|error| format!("cannot run ffprobe: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "ffprobe failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let numbers: Vec<u32> = text
        .split(|ch: char| !ch.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .filter_map(|part| part.parse().ok())
        .collect();
    if numbers.len() < 2 {
        return Err(format!("cannot read picture size from `{}`", text.trim()));
    }
    Ok((numbers[0], numbers[1]))
}

fn walk_files(root: &Path, dir: &Path, out: &mut BTreeMap<String, u64>) -> Result<()> {
    for entry in fs::read_dir(dir).with_context(|| format!("read {}", dir.display()))? {
        let entry = entry.context("read media directory entry")?;
        let path = entry.path();
        if path.is_dir() {
            walk_files(root, &path, out)?;
        } else if path.is_file() {
            let relative = path
                .strip_prefix(root)
                .expect("walked path is under media")
                .components()
                .map(|part| part.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
            out.insert(format!("media/{relative}"), size);
        }
    }
    Ok(())
}

struct Tag {
    name: String,
    attrs: Vec<(String, String)>,
}

impl Tag {
    fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

fn parse_tags(html: &str) -> Vec<Tag> {
    let mut tags = Vec::new();
    let bytes = html.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        i += 1;
        if i >= bytes.len() || matches!(bytes[i], b'!' | b'/' | b'?') {
            while i < bytes.len() && bytes[i] != b'>' {
                i += 1;
            }
            i += 1;
            continue;
        }
        let start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'>' {
            i += 1;
        }
        let name = html[start..i].to_ascii_lowercase();
        let mut attrs = Vec::new();
        loop {
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i >= bytes.len() || bytes[i] == b'>' || bytes[i] == b'/' {
                break;
            }
            let key_start = i;
            while i < bytes.len()
                && !bytes[i].is_ascii_whitespace()
                && !matches!(bytes[i], b'=' | b'>' | b'/')
            {
                i += 1;
            }
            let key = html[key_start..i].to_ascii_lowercase();
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            let mut value = String::new();
            if i < bytes.len() && bytes[i] == b'=' {
                i += 1;
                while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                if i < bytes.len() && matches!(bytes[i], b'"' | b'\'') {
                    let quote = bytes[i];
                    i += 1;
                    let value_start = i;
                    while i < bytes.len() && bytes[i] != quote {
                        i += 1;
                    }
                    value = html[value_start..i].to_owned();
                    i += usize::from(i < bytes.len());
                } else {
                    let value_start = i;
                    while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'>' {
                        i += 1;
                    }
                    value = html[value_start..i].to_owned();
                }
            }
            if !key.is_empty() {
                attrs.push((key, value));
            }
        }
        if i < bytes.len() && bytes[i] == b'>' {
            i += 1;
        }
        tags.push(Tag { name, attrs });
    }
    tags
}

fn css_urls(css: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = css;
    while let Some(at) = rest.find("url(") {
        rest = &rest[at + 4..];
        let Some(end) = rest.find(')') else {
            break;
        };
        let value = rest[..end].trim().trim_matches(['"', '\'']).to_owned();
        if !value.is_empty() {
            out.push(value);
        }
        rest = &rest[end + 1..];
    }
    out
}

fn string_literals(js: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = js.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if matches!(bytes[i], b'"' | b'\'' | b'`') {
            let quote = bytes[i];
            i += 1;
            let start = i;
            while i < bytes.len() && bytes[i] != quote {
                if bytes[i] == b'\\' {
                    i += 1;
                }
                i += 1;
            }
            let end = i.min(bytes.len());
            out.push(js[start..end].to_owned());
            i = (i + 1).min(bytes.len());
            continue;
        }
        i += 1;
    }
    out
}

fn is_local(value: &str) -> bool {
    if value.is_empty()
        || value.starts_with('#')
        || value.starts_with("http://")
        || value.starts_with("https://")
        || value.starts_with("//")
        || value.starts_with("mailto:")
        || value.starts_with("data:")
    {
        return false;
    }
    !value.contains(':')
}

fn clean_relative(value: &str) -> Option<String> {
    let value = value.split(['?', '#']).next().unwrap_or(value);
    let value = value.trim_start_matches("./");
    if value.is_empty() || value.starts_with('/') || value.contains('\\') {
        return None;
    }
    let mut parts = Vec::new();
    for part in value.split('/') {
        match part {
            "" | "." => {}
            ".." => return None,
            other => parts.push(other),
        }
    }
    Some(parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png_header(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
        bytes.extend_from_slice(&13u32.to_be_bytes());
        bytes.extend_from_slice(b"IHDR");
        bytes.extend_from_slice(&width.to_be_bytes());
        bytes.extend_from_slice(&height.to_be_bytes());
        bytes
    }

    fn temp_root(tag: &str) -> std::path::PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |duration| duration.as_nanos());
        let root = std::env::temp_dir().join(format!(
            "eostudio-site-{tag}-{}-{nanos}",
            std::process::id()
        ));
        let site = root.join("site");
        fs::create_dir_all(site.join("media")).expect("create temp site");
        fs::write(
            site.join("index.html"),
            "<!DOCTYPE html><html><head><link rel=\"icon\" type=\"image/png\" sizes=\"32x32\" href=\"media/icon-32.png\"></head><body></body></html>",
        )
        .expect("write index");
        fs::write(site.join("media/icon-32.png"), png_header(32, 32)).expect("write favicon");
        root
    }

    #[test]
    fn site_check_reads_the_favicon_size() {
        let root = temp_root("favicon-ok");
        let report = inspect_site(&root).expect("inspect temp site");
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        assert!(report.referenced.contains("media/icon-32.png"));
        let _ = fs::remove_dir_all(&root);

        let root = temp_root("favicon-bad");
        fs::write(
            root.join("site/index.html"),
            "<!DOCTYPE html><html><head><link rel=\"icon\" type=\"image/png\" sizes=\"16x16\" href=\"media/icon-32.png\"></head><body></body></html>",
        )
        .expect("write mismatched index");
        let report = inspect_site(&root).expect("inspect temp site");
        assert!(
            report
                .errors
                .iter()
                .any(|error| error.contains("sizes say 16x16, picture is 32x32")),
            "{:?}",
            report.errors
        );
        let _ = fs::remove_dir_all(&root);
    }
}
