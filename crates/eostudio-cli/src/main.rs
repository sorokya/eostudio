//! Headless binary (DESIGN.md D22): import, export, validate, build and round-trip checks.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use eostudio_core::idlock::{self, IdLock};
use eostudio_egf::{EgfInfo, ResourceKey};
use eostudio_formats::edf::EdfEncoding;
use eostudio_formats::survey::{
    AudioDirSurvey, ClientSurvey, EhfSurvey, FileSurvey, FirstDiff, InputFile, ServerSurvey,
    TextFileSummary, survey_client, survey_server,
};

const VERSION: &str = env!("CARGO_PKG_VERSION");

const USAGE: &str = "\
usage: eostudio-cli <command> [options]

commands:
  survey <server_dir> <client_dir>  print the M0.4/M0.5 markdown survey tables
  merge-ids <base> <ours> <theirs> [<marker-size> <path>]
                                    git merge driver for ids.lock.toml

options:
  -V, --version  print the version
  -h, --help     print this help";

fn main() {
    if let Err(error) = run() {
        eprintln!("error: {error:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("-V" | "--version") => {
            println!("eostudio-cli {VERSION}");
            Ok(())
        }
        Some("-h" | "--help") | None => {
            println!("{USAGE}");
            Ok(())
        }
        Some("survey") => {
            let server = args.next().context("survey needs <server_dir>")?;
            let client = args.next().context("survey needs <client_dir>")?;
            if args.next().is_some() {
                bail!("survey takes exactly two directories");
            }
            survey(Path::new(&server), Path::new(&client))
        }
        Some("merge-ids") => {
            let base = args
                .next()
                .context("merge-ids needs <base> <ours> <theirs>")?;
            let ours = args
                .next()
                .context("merge-ids needs <base> <ours> <theirs>")?;
            let theirs = args
                .next()
                .context("merge-ids needs <base> <ours> <theirs>")?;
            match (args.next(), args.next()) {
                (None, None) | (Some(_), Some(_)) => {}
                _ => bail!(
                    "merge-ids takes optional <marker-size> <path> as a pair: \
                     merge-ids <base> <ours> <theirs> [<marker-size> <path>]"
                ),
            }
            if args.next().is_some() {
                bail!("merge-ids takes <base> <ours> <theirs> and optional <marker-size> <path>");
            }
            merge_ids(Path::new(&base), Path::new(&ours), Path::new(&theirs))
        }
        Some(other) => {
            eprintln!("error: unknown argument `{other}`\n\n{USAGE}");
            std::process::exit(2);
        }
    }
}

fn merge_ids(base_path: &Path, ours_path: &Path, theirs_path: &Path) -> Result<()> {
    // Read and parse every input before touching <ours>, so a parse failure leaves it untouched
    // and git reports a conflict.
    let base = read_lock(base_path, "base")?;
    let ours = read_lock(ours_path, "ours")?;
    let theirs = read_lock(theirs_path, "theirs")?;

    let (merged, notes) = idlock::merge(&base, &ours, &theirs);
    for note in &notes {
        eprintln!("{note}");
    }

    let text = merged.to_toml();
    std::fs::write(ours_path, text)
        .with_context(|| format!("writing merged lock {}", ours_path.display()))?;
    Ok(())
}

fn read_lock(path: &Path, side: &str) -> Result<IdLock> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("reading {side} lock {}", path.display()))?;
    IdLock::from_toml(&text).with_context(|| format!("parsing {side} lock {}", path.display()))
}

fn survey(server_dir: &Path, client_dir: &Path) -> Result<()> {
    let server_files = read_directory(server_dir)
        .with_context(|| format!("reading server directory {}", server_dir.display()))?;
    let client_files = read_directory(client_dir)
        .with_context(|| format!("reading client directory {}", client_dir.display()))?;
    let server_survey = survey_server(&server_files);
    let client_survey = survey_client(&client_files, &server_files);

    print_server_survey(&server_survey);
    print_client_survey(&client_survey);
    print_egf_survey(&client_files);
    Ok(())
}

/// Recursively reads every file under `root`, returning relative forward-slash
/// paths sorted for deterministic output.
fn read_directory(root: &Path) -> Result<Vec<InputFile>> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<InputFile>) -> Result<()> {
        let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
            .with_context(|| format!("reading directory {}", dir.display()))?
            .map(|entry| entry.map(|entry| entry.path()))
            .collect::<std::io::Result<Vec<_>>>()
            .with_context(|| format!("reading directory {}", dir.display()))?;
        entries.sort();
        for path in entries {
            let metadata = std::fs::metadata(&path)
                .with_context(|| format!("reading metadata of {}", path.display()))?;
            if metadata.is_dir() {
                walk(root, &path, out)?;
            } else if metadata.is_file() {
                let relative = path.strip_prefix(root).with_context(|| {
                    format!("{} is not under {}", path.display(), root.display())
                })?;
                let relative = relative
                    .components()
                    .map(|part| part.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/");
                let bytes =
                    std::fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
                out.push(InputFile {
                    path: relative,
                    bytes,
                });
            }
        }
        Ok(())
    }
    let mut files = Vec::new();
    if !root.is_dir() {
        bail!("{} is not a directory", root.display());
    }
    walk(root, root, &mut files)?;
    files.sort_by(|left, right| left.path.cmp(&right.path));
    Ok(files)
}

fn escape(text: &str) -> String {
    text.replace('|', "\\|")
        .replace('\n', " ")
        .replace('\r', "")
}

fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn diff_text(diff: &Option<FirstDiff>) -> String {
    match diff {
        None => "identical".to_owned(),
        Some(diff) => format!(
            "first diff at 0x{:x} (window 0x{:x}): orig [{}] -> reserialized [{}]",
            diff.offset,
            diff.window_start,
            hex(&diff.original),
            hex(&diff.roundtrip),
        ),
    }
}

fn print_file_table(files: &[FileSurvey]) {
    println!(
        "| File | Format | Records | Header count | Bytes | Byte-identical | First diff / cause |"
    );
    println!("|---|---|---:|---:|---:|---|---|");
    for file in files {
        let records = file
            .record_count
            .map_or_else(|| "—".to_owned(), |count| count.to_string());
        let header = file
            .header_count
            .map_or_else(|| "—".to_owned(), |count| count.to_string());
        let identical = match (
            &file.parse_error,
            &file.serialize_error,
            file.byte_identical,
        ) {
            (Some(error), _, _) => format!("parse error: {}", escape(error)),
            (_, Some(error), _) => format!("serialize error: {}", escape(error)),
            (_, _, Some(true)) => "yes".to_owned(),
            (_, _, Some(false)) => "no".to_owned(),
            (_, _, None) => "—".to_owned(),
        };
        let detail = if let Some(diff) = &file.diff {
            match &file.note {
                Some(note) => format!("0x{:x}: {}", diff.offset, escape(note)),
                None => format!("0x{:x}", diff.offset),
            }
        } else {
            "—".to_owned()
        };
        println!(
            "| {} | {} | {} | {} | {} | {} | {} |",
            escape(&file.path),
            escape(&file.format),
            records,
            header,
            file.original_len,
            identical,
            detail
        );
    }
}

fn print_diff_details(files: &[FileSurvey]) {
    let differing: Vec<&FileSurvey> = files
        .iter()
        .filter(|file| file.byte_identical == Some(false) || file.diff.is_some())
        .collect();
    if differing.is_empty() {
        return;
    }
    println!();
    println!("| File | First differing offset and 16-byte-each-side context |");
    println!("|---|---|");
    for file in differing {
        println!(
            "| {} | {} |",
            escape(&file.path),
            escape(&diff_text(&file.diff))
        );
    }
}

fn print_server_survey(report: &ServerSurvey) {
    println!("## Server pubs (client-shared)");
    println!();
    print_file_table(&report.pubs);
    print_diff_details(&report.pubs);

    println!();
    println!("## Server-side pubs");
    println!();
    print_file_table(&report.server_pubs);
    print_diff_details(&report.server_pubs);

    println!();
    println!("## Maps");
    println!();
    let parsed = report.maps.len();
    let identical = report
        .maps
        .iter()
        .filter(|file| file.byte_identical == Some(true))
        .count();
    let parse_errors = report
        .maps
        .iter()
        .filter(|file| file.parse_error.is_some())
        .count();
    let differing = parsed - identical - parse_errors;
    let total_npcs: usize = report
        .maps
        .iter()
        .filter_map(|file| file.map.as_ref())
        .map(|map| map.npcs)
        .sum();
    let total_items: usize = report
        .maps
        .iter()
        .filter_map(|file| file.map.as_ref())
        .map(|map| map.items)
        .sum();
    let total_warps: usize = report
        .maps
        .iter()
        .filter_map(|file| file.map.as_ref())
        .map(|map| map.warp_rows)
        .sum();
    let total_signs: usize = report
        .maps
        .iter()
        .filter_map(|file| file.map.as_ref())
        .map(|map| map.signs)
        .sum();
    let total_door_keys: usize = report
        .maps
        .iter()
        .filter_map(|file| file.map.as_ref())
        .map(|map| map.door_keys)
        .sum();
    let total_tile_spec_rows: usize = report
        .maps
        .iter()
        .filter_map(|file| file.map.as_ref())
        .map(|map| map.tile_spec_rows)
        .sum();
    println!(
        "Numeric maps parsed: {parsed}; byte-identical: {identical}; differing: {differing}; parse errors: {parse_errors}; \
         non-numeric maps: {}. Totals: {total_npcs} NPC spawns, {total_items} item spawns, {total_warps} warp rows, \
         {total_signs} signs, {total_door_keys} legacy door keys, {total_tile_spec_rows} tilespec rows.",
        report.non_numeric_maps.len()
    );
    println!();
    if differing > 0 || parse_errors > 0 {
        let bad: Vec<&FileSurvey> = report
            .maps
            .iter()
            .filter(|file| file.byte_identical != Some(true))
            .collect();
        println!(
            "| Map | Width x Height | Entities (npcs/items/warps/signs) | Bytes | Byte-identical | First diff / cause |"
        );
        println!("|---|---|---|---:|---|---|");
        for file in bad {
            let (size, entities) = match &file.map {
                Some(map) => (
                    format!("{} x {}", map.width, map.height),
                    format!("{}/{}/{}/{}", map.npcs, map.items, map.warp_rows, map.signs),
                ),
                None => ("—".to_owned(), "—".to_owned()),
            };
            let identical = match (&file.parse_error, file.byte_identical) {
                (Some(error), _) => format!("parse error: {}", escape(error)),
                (_, Some(true)) => "yes".to_owned(),
                (_, Some(false)) => "no".to_owned(),
                (_, None) => "—".to_owned(),
            };
            let detail = if let Some(diff) = &file.diff {
                match &file.note {
                    Some(note) => format!("0x{:x}: {}", diff.offset, escape(note)),
                    None => format!("0x{:x}", diff.offset),
                }
            } else {
                "—".to_owned()
            };
            println!(
                "| {} | {} | {} | {} | {} | {} |",
                escape(&file.path),
                size,
                entities,
                file.original_len,
                identical,
                detail
            );
        }
        print_diff_details(&report.maps);
    }
    println!();
    println!(
        "Non-numeric map names (reported separately, not parsed): {}",
        if report.non_numeric_maps.is_empty() {
            "none".to_owned()
        } else {
            report
                .non_numeric_maps
                .iter()
                .map(|path| format!("`{path}`"))
                .collect::<Vec<_>>()
                .join(", ")
        }
    );

    println!();
    println!("## Unhandled server files");
    println!();
    println!("Count: {}", report.unhandled.len());
    println!();
    if !report.unhandled.is_empty() {
        for path in &report.unhandled {
            println!("- `{path}`");
        }
    }
}

fn print_client_survey(report: &ClientSurvey) {
    println!();
    println!("## Client pubs");
    println!();
    print_file_table(&report.pubs);
    print_diff_details(&report.pubs);
    println!();
    println!("| Client pub | Client bytes | Server bytes | Byte-identical to server | Diff |");
    println!("|---|---:|---:|---|---|");
    for comparison in &report.pub_comparisons {
        let server_len = comparison
            .server_len
            .map_or_else(|| "missing".to_owned(), |len| len.to_string());
        let identical = match comparison.identical {
            Some(true) => "yes",
            Some(false) => "no",
            None => "—",
        };
        let detail = match &comparison.diff {
            Some(diff) => format!("0x{:x}", diff.offset),
            None if comparison.identical == Some(true) => "—".to_owned(),
            None => "—".to_owned(),
        };
        println!(
            "| {} | {} | {} | {} | {} |",
            escape(&comparison.path),
            comparison.client_len,
            server_len,
            identical,
            detail
        );
    }

    println!();
    println!("## EDF");
    println!();
    println!("| File | Encoding | Lines | Trailing CRLF | Byte-identical | Sample | Diff |");
    println!("|---|---|---:|---|---|---|---|");
    for file in &report.edfs {
        let encoding = match file.encoding {
            EdfEncoding::Plain => "plain".to_owned(),
            EdfEncoding::LineScramble(divisor) => format!("line scramble /{divisor}"),
            EdfEncoding::WholeFileScramble(divisor) => format!("whole-file scramble /{divisor}"),
        };
        let exact = match &file.error {
            Some(error) => format!("error: {}", escape(error)),
            None if file.byte_identical => "yes".to_owned(),
            None => "no".to_owned(),
        };
        let diff = if file.diff.is_some() {
            diff_text(&file.diff)
        } else {
            "—".to_owned()
        };
        println!(
            "| {} | {} | {} | {} | {} | {} | {} |",
            escape(&file.path),
            encoding,
            file.lines,
            if file.trailing_newline { "yes" } else { "no" },
            exact,
            escape(file.sample.as_deref().unwrap_or("—")),
            escape(&diff)
        );
    }

    println!();
    println!("## EHF");
    println!();
    println!(
        "| File | Lines | Tags | Untagged lines | Trailing CRLF | Byte-identical | Sample | Diff |"
    );
    println!("|---|---:|---|---:|---|---|---|---|");
    for file in &report.ehfs {
        println!(
            "| {} | {} | {} | {} | {} | {} | {} | {} |",
            escape(&file.path),
            file.lines,
            escape(&tag_summary(file)),
            file.untagged_lines,
            if file.trailing_newline { "yes" } else { "no" },
            match &file.error {
                Some(error) => format!("error: {}", escape(error)),
                None if file.byte_identical => "yes".to_owned(),
                None => "no".to_owned(),
            },
            escape(file.sample.as_deref().unwrap_or("—")),
            escape(&if file.diff.is_some() {
                diff_text(&file.diff)
            } else {
                "—".to_owned()
            })
        );
    }

    println!();
    println!("## setup.ini");
    println!();
    if let Some(setup) = &report.setup_ini {
        print_setup_summary(setup);
    } else {
        println!("config/setup.ini not present.");
    }

    println!();
    println!("## Audio");
    println!();
    if report.audio.is_empty() {
        println!("No audio folders found.");
    } else {
        print_audio_table(&report.audio);
    }

    println!();
    println!("## Other client files");
    println!();
    for path in &report.other {
        println!("- `{path}`");
    }
}

fn tag_summary(file: &EhfSurvey) -> String {
    file.tags
        .iter()
        .map(|(tag, count)| format!("{tag}:{count}"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn print_setup_summary(setup: &TextFileSummary) {
    println!(
        "`{}`: {} bytes, {} lines, trailing CRLF: {}, non-ASCII bytes: {}, Windows-1252 text with `#` comments and INI sections: {}.",
        escape(&setup.path),
        setup.bytes,
        setup.lines,
        if setup.trailing_newline { "yes" } else { "no" },
        setup.non_ascii_bytes,
        if setup.sections.is_empty() {
            "none".to_owned()
        } else {
            setup.sections.join(", ")
        }
    );
    if let Some(error) = &setup.error {
        println!();
        println!("Format warning: {}", escape(error));
    }
}

fn print_audio_table(dirs: &[AudioDirSurvey]) {
    println!("| Folder | Files | Extensions | Formats |");
    println!("|---|---:|---|---|");
    for dir in dirs {
        let extensions = dir
            .extensions
            .iter()
            .map(|(ext, count)| format!("{ext} ({count})"))
            .collect::<Vec<_>>()
            .join(", ");
        let formats = dir
            .formats
            .iter()
            .map(|(format, count)| format!("{format} ({count})"))
            .collect::<Vec<_>>()
            .join(", ");
        println!(
            "| {} | {} | {} | {} |",
            escape(&dir.dir),
            dir.files,
            escape(&extensions),
            escape(&formats)
        );
    }
}

fn print_egf_survey(client_files: &[InputFile]) {
    println!();
    println!("## EGF");
    println!();
    let mut gfx_files: Vec<&InputFile> = client_files
        .iter()
        .filter(|file| {
            file.path.starts_with("gfx/") && file.path.to_ascii_lowercase().ends_with(".egf")
        })
        .collect();
    gfx_files.sort_by(|left, right| left.path.cmp(&right.path));
    if gfx_files.is_empty() {
        println!("No EGF files found.");
        return;
    }
    println!(
        "| File | Bytes | Bitmaps | ID range | Depth histogram | Compression | Palette sizes | Other resource types | Non-resource content | Error |"
    );
    println!("|---|---:|---:|---|---|---|---|---|---|---|");
    for file in gfx_files {
        match eostudio_egf::inspect(&file.bytes) {
            Ok(info) => {
                println!(
                    "| {} | {} | {} | {} | {} | {} | {} | {} | {} | — |",
                    escape(&file.path),
                    file.bytes.len(),
                    info.bitmaps.len() + info.named_bitmaps.len(),
                    escape(&id_range(&info)),
                    escape(&depth_histogram(&info)),
                    escape(&compression_histogram(&info)),
                    escape(&palette_histogram(&info)),
                    escape(&other_types(&info)),
                    escape(&non_resource_content(&info)),
                );
            }
            Err(error) => {
                println!(
                    "| {} | {} | — | — | — | — | — | — | — | {} |",
                    escape(&file.path),
                    file.bytes.len(),
                    escape(&error.to_string())
                );
            }
        }
    }
}

fn id_range(info: &EgfInfo) -> String {
    let mut ids: Vec<u32> = info.bitmaps.iter().map(|bitmap| bitmap.id).collect();
    ids.sort_unstable();
    match (ids.first(), ids.last()) {
        (Some(first), Some(last)) => format!("{first}..={last} ({} ids)", ids.len()),
        _ => "none".to_owned(),
    }
}

fn histogram(values: impl Iterator<Item = String>) -> String {
    let mut counts = BTreeMap::new();
    for value in values {
        *counts.entry(value).or_insert(0usize) += 1;
    }
    if counts.is_empty() {
        return "none".to_owned();
    }
    counts
        .into_iter()
        .map(|(key, count)| format!("{key}×{count}"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn depth_histogram(info: &EgfInfo) -> String {
    histogram(
        info.bitmaps
            .iter()
            .map(|bitmap| format!("{}bpp", bitmap.bit_depth)),
    )
}

fn compression_histogram(info: &EgfInfo) -> String {
    histogram(info.bitmaps.iter().map(|bitmap| {
        let name = match bitmap.compression {
            0 => "BI_RGB",
            1 => "BI_RLE8",
            2 => "BI_RLE4",
            3 => "BI_BITFIELDS",
            _ => "other",
        };
        format!("{name}({})", bitmap.compression)
    }))
}

fn palette_histogram(info: &EgfInfo) -> String {
    histogram(info.bitmaps.iter().map(|bitmap| {
        format!(
            "{} entries/{} B",
            bitmap.palette_entries, bitmap.palette_bytes
        )
    }))
}

fn other_types(info: &EgfInfo) -> String {
    if info.other_resource_types.is_empty() && info.named_bitmaps.is_empty() {
        return "none".to_owned();
    }
    let mut parts = Vec::new();
    for other in &info.other_resource_types {
        parts.push(format!(
            "{} ({} items)",
            resource_key_label(&other.key),
            other.item_count
        ));
    }
    if !info.named_bitmaps.is_empty() {
        parts.push(format!(
            "{} named RT_BITMAP entries",
            info.named_bitmaps.len()
        ));
    }
    parts.join("; ")
}

fn resource_key_label(key: &ResourceKey) -> String {
    key.label()
}

fn non_resource_content(info: &EgfInfo) -> String {
    let mut parts = Vec::new();
    let non_rsrc: Vec<_> = info
        .sections
        .iter()
        .filter(|section| section.name != ".rsrc")
        .map(|section| {
            format!(
                "section {:?} (raw {} @ 0x{:x}, vaddr 0x{:x}, vsize {})",
                section.name,
                section.raw_size,
                section.raw_offset,
                section.virtual_address,
                section.virtual_size
            )
        })
        .collect();
    if non_rsrc.is_empty() {
        parts.push("only .rsrc".to_owned());
    } else {
        parts.push(non_rsrc.join("; "));
    }
    if info.entry_point != 0 {
        parts.push(format!("entry point 0x{:x}", info.entry_point));
    }
    if let Some((rva, size)) = info.import_directory {
        parts.push(format!("imports rva 0x{rva:x} size 0x{size:x}"));
    } else {
        parts.push("no imports".to_owned());
    }
    if info.overlay_bytes != 0 {
        parts.push(format!("overlay {} bytes", info.overlay_bytes));
    } else {
        parts.push("no overlay".to_owned());
    }
    let other_dirs: Vec<_> = info
        .nonzero_directories
        .iter()
        .filter(|(index, _, _)| *index != 1 && *index != 2)
        .map(|(index, rva, size)| format!("dir[{index}]=0x{rva:x}/0x{size:x}"))
        .collect();
    if !other_dirs.is_empty() {
        parts.push(format!("other data dirs: {}", other_dirs.join(", ")));
    }
    parts.join("; ")
}
