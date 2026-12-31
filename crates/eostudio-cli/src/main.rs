//! Headless binary (DESIGN.md D22): import, export, validate, build and round-trip checks.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

mod gui_export_cmd;
mod gui_tools;
mod help;

use anyhow::{Context, Result, bail};
use eostudio_core::idlock::{self, IdLock, IdMapping};
use eostudio_core::index::RefIndex;
use eostudio_core::project::{
    Manifest, NativeFs, OutputFile, Project, ServerSchema, Target, check_project_output,
    create_project_files, write_output_files,
};
use eostudio_core::schema::presets;
use eostudio_core::validate::{self, Problem, Severity};
use eostudio_egf::bitmap::decode_dib;
use eostudio_egf::{EgfInfo, ResourceKey, read_egf};
use eostudio_formats::ConflictPolicy;
use eostudio_formats::build::{self, BuildOptions, BuildResult};
use eostudio_formats::client::{self, ClientFile, ClientImportReport};
use eostudio_formats::client_drawing::{self, ClientDrawingExportOptions, ClientDrawingFormat};
use eostudio_formats::deep::{self, DeepFile};
use eostudio_formats::edf::EdfEncoding;
use eostudio_formats::emf::normalize_name_padding;
use eostudio_formats::eoserv::{self, EoservFile};
use eostudio_formats::loss::LossReport;
use eostudio_formats::migrate;
use eostudio_formats::reoserv::{self, ReoservFile};
use eostudio_formats::survey::{
    AudioDirSurvey, ClientSurvey, EhfSurvey, FileSurvey, FirstDiff, InputFile, ServerSurvey,
    TextFileSummary, survey_client, survey_server,
};
use eostudio_formats::vanilla::{self, VanillaFile};

const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug)]
struct UsageError {
    message: String,
    command: Option<String>,
}

impl std::fmt::Display for UsageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for UsageError {}

/// Builds a usage error (exit code 2) with a hint to the command's help.
pub(crate) fn usage_error_value(command: &str, message: impl Into<String>) -> anyhow::Error {
    anyhow::Error::new(UsageError {
        message: message.into(),
        command: (!command.is_empty()).then(|| command.to_owned()),
    })
}

fn usage_error<T>(command: &str, message: impl Into<String>) -> Result<T> {
    Err(usage_error_value(command, message))
}

pub(crate) fn unknown_option<T>(command: &str, argument: &str) -> Result<T> {
    usage_error(command, format!("unknown option `{argument}`"))
}

pub(crate) fn reject_dash_argument(command: &str, argument: &str) -> Result<()> {
    if argument.starts_with('-') {
        unknown_option(command, argument)
    } else {
        Ok(())
    }
}

fn next_positional(
    args: &mut impl Iterator<Item = String>,
    command: &str,
    missing: &str,
) -> Result<String> {
    let value = args
        .next()
        .ok_or_else(|| usage_error_value(command, missing))?;
    reject_dash_argument(command, &value)?;
    Ok(value)
}

fn next_path_option(
    args: &mut impl Iterator<Item = String>,
    command: &str,
    missing: &str,
) -> Result<String> {
    let value = args
        .next()
        .ok_or_else(|| usage_error_value(command, missing))?;
    reject_dash_argument(command, &value)?;
    Ok(value)
}

fn next_value(
    args: &mut impl Iterator<Item = String>,
    command: &str,
    missing: &str,
) -> Result<String> {
    args.next()
        .ok_or_else(|| usage_error_value(command, missing))
}

fn main() {
    if let Err(error) = run() {
        eprintln!("error: {error:#}");
        if let Some(usage) = error
            .chain()
            .find_map(|cause| cause.downcast_ref::<UsageError>())
        {
            match &usage.command {
                Some(command) => {
                    eprintln!("hint: run `eostudio-cli {command} --help` for usage.");
                }
                None => {
                    eprintln!("hint: run `eostudio-cli --help` for the list of commands.");
                }
            }
            std::process::exit(2);
        }
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let cli_args: Vec<String> = std::env::args().skip(1).collect();
    if cli_args.is_empty() {
        print!("{}", help::overview());
        return Ok(());
    }
    if cli_args[0] == "-V" || cli_args[0] == "--version" {
        println!("eostudio-cli {VERSION}");
        return Ok(());
    }
    if cli_args[0] == "-h" || cli_args[0] == "--help" {
        print!("{}", help::overview());
        return Ok(());
    }
    if cli_args[0] == "help" {
        if cli_args.len() == 1 {
            print!("{}", help::overview());
            return Ok(());
        }
        let tokens: Vec<String> = cli_args[1..]
            .iter()
            .filter(|arg| arg.as_str() != "-h" && arg.as_str() != "--help")
            .cloned()
            .collect();
        if tokens.is_empty()
            && let Some(text) = help::render_topic(&["help".to_owned()])
        {
            print!("{text}");
            return Ok(());
        }
        match help::render_topic(&tokens) {
            Some(text) => {
                print!("{text}");
                return Ok(());
            }
            None => {
                return usage_error("", format!("unknown command `{}`", tokens.join(" ")));
            }
        }
    }
    if cli_args[1..]
        .iter()
        .any(|arg| arg == "-h" || arg == "--help")
    {
        let first = cli_args[0].as_str();
        let tokens = if help::is_group(first) {
            if let Some(second) = cli_args.get(1)
                && !second.starts_with('-')
                && help::find_command(&format!("{first} {second}")).is_some()
            {
                vec![first.to_owned(), second.clone()]
            } else {
                vec![first.to_owned()]
            }
        } else {
            vec![first.to_owned()]
        };
        match help::render_topic(&tokens) {
            Some(text) => {
                print!("{text}");
                return Ok(());
            }
            None if first.starts_with('-') => {
                return unknown_option("", first);
            }
            None => {
                return usage_error("", format!("unknown command `{first}`"));
            }
        }
    }

    let mut args = cli_args.into_iter();
    match args.next().as_deref() {
        Some("new") => {
            let dir = next_positional(&mut args, "new", "new needs <dir>")?;
            let mut preset = None;
            let mut name = None;
            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--preset" => {
                        preset = Some(next_value(&mut args, "new", "--preset needs a value")?);
                    }
                    "--name" => {
                        name = Some(next_value(&mut args, "new", "--name needs a value")?);
                    }
                    other => return unknown_option("new", other),
                }
            }
            let preset = preset.unwrap_or_else(|| presets::DEFAULT_PRESET.to_owned());
            if !presets::preset_names().contains(&preset.as_str()) {
                return usage_error("new", format!("unknown preset `{preset}`"));
            }
            new_project(Path::new(&dir), &preset, name.as_deref())
        }
        Some("import") => {
            let format = args
                .next()
                .ok_or_else(|| usage_error_value("import", "import needs a format"))?;
            if format.starts_with('-') {
                return unknown_option("import", &format);
            }
            if format != "vanilla"
                && format != "client"
                && format != "eoserv"
                && format != "deep"
                && format != "reoserv"
            {
                return usage_error("import", format!("unknown import format `{format}`"));
            }
            let command = format!("import {format}");
            let src = next_positional(&mut args, &command, &format!("{command} needs <src_dir>"))?;
            let project = next_positional(
                &mut args,
                &command,
                &format!("{command} needs <project_dir>"),
            )?;
            let mut preset = None;
            let mut detect = false;
            let mut builtin_arenas = false;
            let mut loss_json = None;
            let mut conflicts = ConflictPolicy::Skip;
            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--preset" => {
                        preset = Some(next_value(&mut args, &command, "--preset needs a value")?);
                    }
                    "--conflicts" => {
                        let value = next_value(&mut args, &command, "--conflicts needs a value")?;
                        conflicts = match ConflictPolicy::parse(&value) {
                            Some(policy) => policy,
                            None => {
                                return usage_error(
                                    &command,
                                    format!("unknown conflict policy `{value}`"),
                                );
                            }
                        };
                    }
                    "--detect" if format == "vanilla" || format == "deep" => detect = true,
                    "--builtin-arenas" if format == "vanilla" => builtin_arenas = true,
                    "--loss-json" => {
                        loss_json = Some(PathBuf::from(next_path_option(
                            &mut args,
                            &command,
                            "--loss-json needs a file",
                        )?));
                    }
                    other => return unknown_option(&command, other),
                }
            }
            if preset.is_some() && detect {
                return usage_error(&command, "--preset and --detect cannot be combined");
            }
            if let Some(preset) = &preset
                && !presets::preset_names().contains(&preset.as_str())
            {
                return usage_error(&command, format!("unknown preset `{preset}`"));
            }
            match ImportFormat::parse(&format) {
                Some(ImportFormat::Vanilla) => import_vanilla(
                    Path::new(&src),
                    Path::new(&project),
                    preset.as_deref(),
                    detect,
                    builtin_arenas,
                    conflicts,
                ),
                Some(ImportFormat::Client) => import_client(
                    Path::new(&src),
                    Path::new(&project),
                    preset.as_deref(),
                    conflicts,
                ),
                Some(ImportFormat::Eoserv) => import_eoserv(
                    Path::new(&src),
                    Path::new(&project),
                    preset.as_deref(),
                    loss_json.as_deref(),
                    conflicts,
                ),
                Some(ImportFormat::Deep) => import_deep(
                    Path::new(&src),
                    Path::new(&project),
                    preset.as_deref(),
                    detect,
                    loss_json.as_deref(),
                    conflicts,
                ),
                Some(ImportFormat::Reoserv) => import_reoserv(
                    Path::new(&src),
                    Path::new(&project),
                    preset.as_deref(),
                    loss_json.as_deref(),
                    conflicts,
                ),
                None => unreachable!(),
            }
        }
        Some("export") => {
            let format = args
                .next()
                .ok_or_else(|| usage_error_value("export", "export needs a format"))?;
            if format.starts_with('-') {
                return unknown_option("export", &format);
            }
            let drawing = matches!(
                format.as_str(),
                "client-drawing" | "client_drawing" | "drawing"
            );
            if format != "vanilla"
                && format != "client"
                && format != "eoserv"
                && format != "deep"
                && format != "reoserv"
                && !drawing
            {
                return usage_error("export", format!("unknown export format `{format}`"));
            }
            let command = if drawing {
                "export client-drawing".to_owned()
            } else {
                format!("export {format}")
            };
            let project = next_positional(
                &mut args,
                &command,
                &format!("{command} needs <project_dir>"),
            )?;
            let out = next_positional(&mut args, &command, &format!("{command} needs <out_dir>"))?;
            if drawing {
                let mut drawing_format = ClientDrawingFormat::Json;
                let mut all_formats = false;
                let mut options = ClientDrawingExportOptions::all();
                while let Some(arg) = args.next() {
                    match arg.as_str() {
                        "--format" => {
                            let value = next_value(&mut args, &command, "--format needs a value")?;
                            if value.eq_ignore_ascii_case("all") {
                                all_formats = true;
                            } else {
                                drawing_format = match ClientDrawingFormat::parse(&value) {
                                    Some(format) => format,
                                    None => {
                                        return usage_error(
                                            &command,
                                            format!("unknown client drawing format `{value}`"),
                                        );
                                    }
                                };
                            }
                        }
                        "--changed-only" => options.changed_only = true,
                        "--categories" => {
                            let value =
                                next_value(&mut args, &command, "--categories needs a value")?;
                            options.categories.clear();
                            for item in value.split(',') {
                                let category = match client_drawing::parse_category(item) {
                                    Some(category) => category,
                                    None => {
                                        return usage_error(
                                            &command,
                                            format!("unknown client drawing category `{item}`"),
                                        );
                                    }
                                };
                                options.categories.insert(category);
                            }
                        }
                        other => return unknown_option(&command, other),
                    }
                }
                let formats: Vec<ClientDrawingFormat> = if all_formats {
                    ClientDrawingFormat::ALL.to_vec()
                } else {
                    vec![drawing_format]
                };
                return export_client_drawing(
                    Path::new(&project),
                    Path::new(&out),
                    &formats,
                    &options,
                );
            }
            let mut loss_json = None;
            let mut allow_errors = false;
            let mut allow_outside = false;
            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--allow-outside" => allow_outside = true,
                    "--loss-json" => {
                        loss_json = Some(PathBuf::from(next_path_option(
                            &mut args,
                            &command,
                            "--loss-json needs a file",
                        )?));
                    }
                    "--allow-errors" => allow_errors = true,
                    other => return unknown_option(&command, other),
                }
            }
            let _ = allow_outside;
            match format.as_str() {
                "vanilla" => export_vanilla(
                    Path::new(&project),
                    Path::new(&out),
                    loss_json.as_deref(),
                    allow_errors,
                ),
                "client" => export_client(
                    Path::new(&project),
                    Path::new(&out),
                    loss_json.as_deref(),
                    allow_errors,
                ),
                "eoserv" => export_eoserv(
                    Path::new(&project),
                    Path::new(&out),
                    loss_json.as_deref(),
                    allow_errors,
                ),
                "deep" => export_deep(
                    Path::new(&project),
                    Path::new(&out),
                    loss_json.as_deref(),
                    allow_errors,
                ),
                "reoserv" => export_reoserv(
                    Path::new(&project),
                    Path::new(&out),
                    loss_json.as_deref(),
                    allow_errors,
                ),
                _ => unreachable!(),
            }
        }
        Some("roundtrip") => {
            let format = args
                .next()
                .ok_or_else(|| usage_error_value("roundtrip", "roundtrip needs a format"))?;
            if format.starts_with('-') {
                return unknown_option("roundtrip", &format);
            }
            if format != "vanilla"
                && format != "client"
                && format != "eoserv"
                && format != "deep"
                && format != "reoserv"
            {
                return usage_error("roundtrip", format!("unknown roundtrip format `{format}`"));
            }
            let command = format!("roundtrip {format}");
            let src = next_positional(&mut args, &command, &format!("{command} needs <src_dir>"))?;
            let mut loss_json = None;
            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--loss-json" => {
                        loss_json = Some(PathBuf::from(next_path_option(
                            &mut args,
                            &command,
                            "--loss-json needs a file",
                        )?));
                    }
                    other => return unknown_option(&command, other),
                }
            }
            match format.as_str() {
                "vanilla" => roundtrip_vanilla(Path::new(&src)),
                "client" => roundtrip_client(Path::new(&src)),
                "eoserv" => roundtrip_eoserv(Path::new(&src), loss_json.as_deref()),
                "deep" => roundtrip_deep(Path::new(&src), loss_json.as_deref()),
                "reoserv" => roundtrip_reoserv(Path::new(&src), loss_json.as_deref()),
                _ => unreachable!(),
            }
        }
        Some("schema-update") => {
            let project = next_positional(
                &mut args,
                "schema-update",
                "schema-update needs <project_dir>",
            )?;
            let mut preset = None;
            let mut dry_run = false;
            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--preset" => {
                        preset = Some(next_value(
                            &mut args,
                            "schema-update",
                            "--preset needs a value",
                        )?);
                    }
                    "--dry-run" => dry_run = true,
                    other => return unknown_option("schema-update", other),
                }
            }
            schema_update(Path::new(&project), preset.as_deref(), dry_run)
        }
        Some("validate") => {
            let project = next_positional(&mut args, "validate", "validate needs <project_dir>")?;
            let mut json = false;
            for arg in args.by_ref() {
                match arg.as_str() {
                    "--json" => json = true,
                    other => return unknown_option("validate", other),
                }
            }
            validate_project(Path::new(&project), json)
        }
        Some("build") => {
            let project = next_positional(&mut args, "build", "build needs <project_dir>")?;
            let mut target: Option<String> = None;
            let mut all = false;
            let mut allow_errors = false;
            let mut allow_outside = false;
            for arg in args.by_ref() {
                match arg.as_str() {
                    "--all" => all = true,
                    "--allow-errors" => allow_errors = true,
                    "--allow-outside" => allow_outside = true,
                    other if other.starts_with('-') => return unknown_option("build", other),
                    other => {
                        if target.is_some() {
                            return usage_error("build", "build takes one target name or --all");
                        }
                        target = Some(other.to_owned());
                    }
                }
            }
            if all && target.is_some() {
                return usage_error("build", "build takes either <target> or --all, not both");
            }
            if !all && target.is_none() {
                return usage_error("build", "build needs <target> or --all");
            }
            build_project(
                Path::new(&project),
                target.as_deref(),
                all,
                allow_errors,
                allow_outside,
            )
        }
        Some("migrate-db") => {
            let db = next_positional(&mut args, "migrate-db", "migrate-db needs <db>")?;
            let mapping =
                next_positional(&mut args, "migrate-db", "migrate-db needs <mapping.json>")?;
            if let Some(extra) = args.next() {
                if extra.starts_with('-') {
                    return unknown_option("migrate-db", &extra);
                }
                return usage_error("migrate-db", "migrate-db takes exactly <db> <mapping.json>");
            }
            migrate_db(Path::new(&db), Path::new(&mapping))
        }
        Some("survey") => {
            let server = next_positional(&mut args, "survey", "survey needs <server_dir>")?;
            let client = next_positional(&mut args, "survey", "survey needs <client_dir>")?;
            if let Some(extra) = args.next() {
                if extra.starts_with('-') {
                    return unknown_option("survey", &extra);
                }
                return usage_error("survey", "survey takes exactly two directories");
            }
            survey(Path::new(&server), Path::new(&client))
        }
        Some("gui-check") => {
            let rest: Vec<String> = args.collect();
            gui_tools::gui_check(&rest)
        }
        Some("gui-compare") => {
            let rest: Vec<String> = args.collect();
            gui_tools::gui_compare(&rest)
        }
        Some("gui-export") => {
            let rest: Vec<String> = args.collect();
            gui_export_cmd::gui_export(&rest)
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
        Some(other) if other.starts_with('-') => unknown_option("", other),
        Some(other) => usage_error("", format!("unknown command `{other}`")),
        None => {
            print!("{}", help::overview());
            Ok(())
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

fn git_available() -> bool {
    Command::new("git")
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success())
}

fn git_lfs_available() -> bool {
    Command::new("git")
        .args(["lfs", "version"])
        .output()
        .is_ok_and(|output| output.status.success())
}

fn run_git(dir: &Path, args: &[&str]) -> Result<()> {
    let status = Command::new("git")
        .args(args)
        .current_dir(dir)
        .status()
        .with_context(|| format!("running `git {}`", args.join(" ")))?;
    if !status.success() {
        bail!("`git {}` failed with {status}", args.join(" "));
    }
    Ok(())
}

fn init_git(dir: &Path) -> Result<()> {
    if !git_available() {
        eprintln!("warning: git is not on PATH; skipping git init and merge-driver configuration");
        return Ok(());
    }
    run_git(dir, &["init", "-q"])?;
    for (key, value) in idlock::git_config_entries() {
        run_git(dir, &["config", "--local", key, value])?;
    }
    Ok(())
}

fn directory_is_empty(path: &Path) -> Result<bool> {
    let mut entries =
        std::fs::read_dir(path).with_context(|| format!("reading directory {}", path.display()))?;
    Ok(entries.next().is_none())
}

fn new_project(dir: &Path, preset: &str, name: Option<&str>) -> Result<()> {
    if !presets::preset_names().contains(&preset) {
        bail!("unknown preset `{preset}`");
    }
    if dir.exists() {
        if !dir.is_dir() {
            bail!("{} is not a directory", dir.display());
        }
        if !directory_is_empty(dir)? {
            bail!("{} is not empty", dir.display());
        }
    }
    let name = name.map(str::to_owned).unwrap_or_else(|| {
        dir.file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "project".to_owned())
    });
    let manifest = Manifest::new(name, preset);
    let root = dir.to_string_lossy().into_owned();
    create_project_files(&NativeFs, &root, &manifest)
        .with_context(|| format!("writing new project in {}", dir.display()))?;
    init_git(dir)?;
    if !git_lfs_available() {
        eprintln!(
            "warning: git-lfs is not installed; graphics PNGs will be committed as ordinary files"
        );
    }
    println!(
        "created project `{}` in {} (preset {preset})",
        manifest.name,
        dir.display()
    );
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ImportFormat {
    Vanilla,
    Client,
    Eoserv,
    Deep,
    Reoserv,
}

const IMPORT_FORMATS: [ImportFormat; 5] = [
    ImportFormat::Vanilla,
    ImportFormat::Client,
    ImportFormat::Eoserv,
    ImportFormat::Deep,
    ImportFormat::Reoserv,
];

impl ImportFormat {
    fn parse(name: &str) -> Option<Self> {
        match name {
            "vanilla" => Some(Self::Vanilla),
            "client" => Some(Self::Client),
            "eoserv" => Some(Self::Eoserv),
            "deep" => Some(Self::Deep),
            "reoserv" => Some(Self::Reoserv),
            _ => None,
        }
    }

    fn cli_name(self) -> &'static str {
        match self {
            Self::Vanilla => "vanilla",
            Self::Client => "client",
            Self::Eoserv => "eoserv",
            Self::Deep => "deep",
            Self::Reoserv => "reoserv",
        }
    }

    fn data_name(self) -> &'static str {
        match self {
            Self::Vanilla => "Vanilla",
            Self::Client => "client",
            Self::Eoserv => "EOSERV",
            Self::Deep => "Deep",
            Self::Reoserv => "REOSERV",
        }
    }

    fn expected(self) -> &'static str {
        match self {
            Self::Vanilla => {
                "expected a server folder with pub/dat001.eif, maps/00001.emf or quests/00001.txt data"
            }
            Self::Client => {
                "expected a client folder with pub/dat001.eif, gfx/gfx001.egf, data/dat001.edf or help/*.ehf files"
            }
            Self::Eoserv => {
                "expected a data folder with pub/dat001.eif, maps/00001.emf, quests/00001.eqf or shops.ini"
            }
            Self::Deep => {
                "expected a data folder with pub/dat001.eif, maps/00001.emf, quests/00001.eqf or pub/serv_shops.epf"
            }
            Self::Reoserv => {
                "expected a REOSERV folder with data/pub, data/maps, data/quests or config/Arenas.ron, or Arenas.ron/arenas.toml"
            }
        }
    }

    fn looks_like(self) -> &'static str {
        match self {
            Self::Vanilla => "a Vanilla server folder",
            Self::Client => "a client folder",
            Self::Eoserv => "an EOSERV data folder",
            Self::Deep => "a Deep data folder",
            Self::Reoserv => "a REOSERV folder",
        }
    }

    fn recognizes(self, path: &str, project: Option<&Project>) -> bool {
        match self {
            Self::Vanilla => match project {
                Some(project) => vanilla::recognizes_data_in(project, path),
                None => vanilla::recognizes_data(path),
            },
            Self::Client => match project {
                Some(project) => client::recognizes_data_in(project, path),
                None => client::recognizes_data(path),
            },
            Self::Eoserv => match project {
                Some(project) => eoserv::recognizes_data_in(project, path),
                None => eoserv::recognizes_data(path),
            },
            Self::Deep => match project {
                Some(project) => deep::recognizes_data_in(project, path),
                None => deep::recognizes_data(path),
            },
            Self::Reoserv => match project {
                Some(project) => reoserv::recognizes_data_in(project, path),
                None => reoserv::recognizes_data(path),
            },
        }
    }
}

fn recognized_count(format: ImportFormat, paths: &[String], project: Option<&Project>) -> usize {
    paths
        .iter()
        .filter(|path| format.recognizes(path, project))
        .count()
}

fn find_data_subfolder(
    format: ImportFormat,
    paths: &[String],
    project: Option<&Project>,
) -> Option<String> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for path in paths {
        let parts: Vec<&str> = path.split('/').collect();
        for depth in 1..parts.len() {
            let rest = parts[depth..].join("/");
            if format.recognizes(&rest, project) {
                *counts.entry(parts[..depth].join("/")).or_insert(0) += 1;
            }
        }
    }
    let mut candidates: Vec<(String, usize)> =
        counts.into_iter().filter(|(_, count)| *count > 0).collect();
    candidates.sort_by(|left, right| {
        right
            .1
            .cmp(&left.1)
            .then_with(|| left.0.split('/').count().cmp(&right.0.split('/').count()))
            .then_with(|| left.0.cmp(&right.0))
    });
    candidates.into_iter().next().map(|(path, _)| path)
}

fn join_display(base: &Path, relative: &str) -> String {
    let joined = base.join(relative);
    let text = joined.to_string_lossy();
    text.strip_prefix("./").unwrap_or(&text).to_owned()
}

fn other_format_suggestion(
    requested: ImportFormat,
    paths: &[String],
    project: Option<&Project>,
) -> Option<(ImportFormat, Option<String>)> {
    let mut best: Option<(ImportFormat, usize)> = None;
    for format in IMPORT_FORMATS {
        if format == requested {
            continue;
        }
        let count = recognized_count(format, paths, project);
        if count > 0 && best.is_none_or(|(_, best_count)| count > best_count) {
            best = Some((format, count));
        }
    }
    if let Some((format, _)) = best {
        return Some((format, None));
    }
    let mut best: Option<(ImportFormat, String, usize)> = None;
    for format in IMPORT_FORMATS {
        if format == requested {
            continue;
        }
        if let Some(subfolder) = find_data_subfolder(format, paths, project) {
            let count = paths
                .iter()
                .filter(|path| {
                    path.strip_prefix(&format!("{subfolder}/"))
                        .is_some_and(|rest| format.recognizes(rest, project))
                })
                .count();
            if count > 0
                && best
                    .as_ref()
                    .is_none_or(|(_, _, best_count)| count > *best_count)
            {
                best = Some((format, subfolder, count));
            }
        }
    }
    best.map(|(format, subfolder, _)| (format, Some(subfolder)))
}

fn ensure_recognized(
    format: ImportFormat,
    paths: &[String],
    src_dir: &Path,
    project: Option<&Project>,
) -> Result<()> {
    if recognized_count(format, paths, project) > 0 {
        return Ok(());
    }
    let mut message = format!(
        "no {} data files found in {}\n{}",
        format.data_name(),
        src_dir.display(),
        format.expected()
    );
    if let Some(subfolder) = find_data_subfolder(format, paths, project) {
        message.push_str(&format!(
            "\nFound {} data in `{}`: import that folder instead",
            format.data_name(),
            join_display(src_dir, &subfolder)
        ));
    } else if let Some((other, subfolder)) = other_format_suggestion(format, paths, project) {
        match subfolder {
            Some(subfolder) => message.push_str(&format!(
                "\nThis looks like {} in `{}`: use `import {}`.",
                other.looks_like(),
                join_display(src_dir, &subfolder),
                other.cli_name()
            )),
            None => message.push_str(&format!(
                "\nThis looks like {}: use `import {}`.",
                other.looks_like(),
                other.cli_name()
            )),
        }
    }
    bail!("{message}")
}

struct ImportTarget {
    project: Project,
    fresh: bool,
}

fn prepare_import_target(project_dir: &Path, preset: &str) -> Result<ImportTarget> {
    if project_dir.join("eostudio.toml").exists() {
        let root = project_dir.to_string_lossy().into_owned();
        let project = Project::load(&NativeFs, &root)
            .with_context(|| format!("loading project {}", project_dir.display()))?;
        return Ok(ImportTarget {
            project,
            fresh: false,
        });
    }
    if project_dir.exists() {
        if !project_dir.is_dir() {
            bail!("{} is not a directory", project_dir.display());
        }
        if !directory_is_empty(project_dir)? {
            bail!(
                "{} is not empty and is not an EO Studio project",
                project_dir.display()
            );
        }
    }
    let name = project_dir
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "project".to_owned());
    let project = Project::from_preset(preset, &name)
        .with_context(|| format!("creating project for {}", project_dir.display()))?;
    Ok(ImportTarget {
        project,
        fresh: true,
    })
}

fn save_imported_project(
    target: &mut ImportTarget,
    project_dir: &Path,
    preset: &str,
) -> Result<()> {
    let root = project_dir.to_string_lossy().into_owned();
    if target.fresh {
        create_project_files(&NativeFs, &root, &target.project.manifest)
            .with_context(|| format!("writing new project in {}", project_dir.display()))?;
        target
            .project
            .save_bulk(&NativeFs, &root)
            .with_context(|| format!("saving project {}", project_dir.display()))?;
        init_git(project_dir)?;
        if !git_lfs_available() {
            eprintln!(
                "warning: git-lfs is not installed; graphics PNGs will be committed as ordinary files"
            );
        }
        println!(
            "created project `{}` in {} (preset {preset})",
            target.project.manifest.name,
            project_dir.display()
        );
    } else {
        target
            .project
            .save(&NativeFs, &root)
            .with_context(|| format!("saving project {}", project_dir.display()))?;
    }
    Ok(())
}

const MAX_NOT_IMPORTED_LISTED: usize = 20;

fn print_not_imported(paths: &[String]) {
    if paths.is_empty() {
        return;
    }
    let count = paths.len();
    let noun = if count == 1 { "file" } else { "files" };
    let verb = if count == 1 { "was" } else { "were" };
    println!("{count} {noun} {verb} not imported because EO Studio doesn't edit them.");
    for path in paths.iter().take(MAX_NOT_IMPORTED_LISTED) {
        println!("  {path}");
    }
    if paths.len() > MAX_NOT_IMPORTED_LISTED {
        println!("  and {} more", paths.len() - MAX_NOT_IMPORTED_LISTED);
    }
}

fn load_project_if_present(project_dir: &Path) -> Option<Project> {
    if !project_dir.join("eostudio.toml").exists() {
        return None;
    }
    let root = project_dir.to_string_lossy().into_owned();
    Project::load(&NativeFs, &root).ok()
}

fn detect_vanilla_preset(files: &[InputFile]) -> Result<String> {
    let all = presets::load_all();
    let mut common: Option<BTreeSet<String>> = None;
    let mut checked = 0usize;
    let mut failures = Vec::new();
    for file in files {
        let path = file.path.replace('\\', "/");
        let lower = path.to_ascii_lowercase();
        let Some(rest) = lower.strip_prefix("pub/") else {
            continue;
        };
        if rest.contains('/') {
            continue;
        }
        let Some(table) = vanilla::table_for_path(rest) else {
            continue;
        };
        checked += 1;
        let matched: BTreeSet<String> = eostudio_formats::codec::detect(&all, &file.bytes, &table)
            .into_iter()
            .filter(|(_, layout)| layout == vanilla::VANILLA_LAYOUT)
            .map(|(preset, _)| preset)
            .collect();
        if matched.is_empty() {
            failures.push(path);
        }
        common = Some(match common {
            None => matched,
            Some(previous) => previous.intersection(&matched).cloned().collect(),
        });
    }
    if checked == 0 {
        bail!("no Vanilla pub files found to detect a preset");
    }
    let candidates = common.unwrap_or_default();
    if candidates.is_empty() {
        let detail = if failures.is_empty() {
            String::new()
        } else {
            format!(" (failed to parse: {})", failures.join(", "))
        };
        bail!("no schema preset parses the Vanilla pub files cleanly{detail}");
    }
    if candidates.len() > 1 && candidates.contains(presets::DEFAULT_PRESET) {
        eprintln!(
            "note: presets {} all parse the pub files; using {}",
            candidates.iter().cloned().collect::<Vec<_>>().join(", "),
            presets::DEFAULT_PRESET
        );
        return Ok(presets::DEFAULT_PRESET.to_owned());
    }
    Ok(candidates
        .into_iter()
        .next()
        .expect("candidates is non-empty"))
}

fn print_import_report(report: &vanilla::ImportReport) {
    let counts = report
        .counts
        .iter()
        .map(|(table, count)| format!("{table}={count}"))
        .collect::<Vec<_>>()
        .join(", ");
    println!("counts: {counts}");
    if !report.link.is_empty() {
        println!("{}", report.link.summary());
    }
    println!("dangling refs: {}", report.dangling_refs.len());
    println!("warnings: {}", report.warnings.len());
    for warning in &report.warnings {
        println!("  warning: {warning}");
    }
}

fn import_vanilla(
    src_dir: &Path,
    project_dir: &Path,
    preset_option: Option<&str>,
    detect: bool,
    builtin_arenas: bool,
    policy: ConflictPolicy,
) -> Result<()> {
    let scan_project = load_project_if_present(project_dir);
    let ImportSource {
        files,
        all_paths,
        not_imported,
    } = read_import_source(src_dir, ImportFormat::Vanilla, scan_project.as_ref())?;
    let preset = if detect {
        detect_vanilla_preset(&files)?
    } else {
        preset_option.unwrap_or(presets::DEFAULT_PRESET).to_owned()
    };
    let mut target = prepare_import_target(project_dir, &preset)?;
    ensure_recognized(
        ImportFormat::Vanilla,
        &all_paths,
        src_dir,
        Some(&target.project),
    )?;
    let vanilla_files: Vec<VanillaFile> = files
        .iter()
        .map(|file| VanillaFile {
            path: file.path.clone(),
            bytes: file.bytes.clone(),
        })
        .collect();
    let start = Instant::now();
    let mut report = vanilla::import_with_policy(&vanilla_files, &mut target.project, policy)
        .with_context(|| format!("importing {}", src_dir.display()))?;
    if builtin_arenas {
        let mut losses = LossReport::new("import", "builtin arenas", "project");
        let count = eostudio_formats::arenas::import_builtin_arenas(
            &mut target.project,
            policy,
            &mut report.conflicts,
            &mut report.warnings,
            &mut losses,
        );
        report.counts.insert("arenas".to_owned(), count);
    }
    let import_time = start.elapsed();
    let save_start = Instant::now();
    save_imported_project(&mut target, project_dir, &preset)?;
    let save_time = save_start.elapsed();
    println!(
        "imported {} files from {} into {} (preset {preset})",
        files.len(),
        src_dir.display(),
        project_dir.display()
    );
    print_import_report(&report);
    print_not_imported(&not_imported);
    println!("{}", report.conflicts.note(policy));
    println!(
        "timings: import {:.1} ms, save {:.1} ms",
        import_time.as_secs_f64() * 1000.0,
        save_time.as_secs_f64() * 1000.0
    );
    Ok(())
}

fn print_client_import_report(report: &ClientImportReport) {
    print_import_link(&report.link);
    let counts = report
        .counts
        .iter()
        .map(|(name, count)| format!("{name}={count}"))
        .collect::<Vec<_>>()
        .join(", ");
    println!("counts: {counts}");
    println!("skipped files: {}", report.skipped.len());
    for skipped in &report.skipped {
        println!("  skipped {} ({})", skipped.path, skipped.reason);
    }
    println!(
        "gfx files: {} ({} bitmaps)",
        report.gfx.len(),
        report.gfx.iter().map(|gfx| gfx.bitmaps).sum::<usize>()
    );
    for gfx in &report.gfx {
        if gfx.dropped_items > 0 {
            println!(
                "  {}: {} bitmaps, dropped {} non-bitmap items on rebuild",
                gfx.file, gfx.bitmaps, gfx.dropped_items
            );
        }
    }
    for comparison in &report.pub_comparisons {
        if comparison.imported {
            println!(
                "pub {} ({}): imported {} records (project table was empty)",
                comparison.path, comparison.table, comparison.client_records
            );
        } else if comparison.differences() > 0 {
            println!(
                "pub {} ({}): differs from project: client {} records, project {} records, {} differences ({} missing, {} extra, {} changed); project unchanged",
                comparison.path,
                comparison.table,
                comparison.client_records,
                comparison.project_records,
                comparison.differences(),
                comparison.missing,
                comparison.extra,
                comparison.changed
            );
            for sample in &comparison.samples {
                println!("  {sample}");
            }
        } else {
            println!(
                "pub {} ({}): matches project ({} records)",
                comparison.path, comparison.table, comparison.project_records
            );
        }
    }
    println!("warnings: {}", report.warnings.len());
    for warning in &report.warnings {
        println!("  warning: {warning}");
    }
}

fn import_client(
    src_dir: &Path,
    project_dir: &Path,
    preset_option: Option<&str>,
    policy: ConflictPolicy,
) -> Result<()> {
    let scan_project = load_project_if_present(project_dir);
    let ImportSource {
        files,
        all_paths,
        not_imported,
    } = read_import_source(src_dir, ImportFormat::Client, scan_project.as_ref())?;
    let preset = preset_option.unwrap_or(presets::DEFAULT_PRESET).to_owned();
    let mut target = prepare_import_target(project_dir, &preset)?;
    ensure_recognized(
        ImportFormat::Client,
        &all_paths,
        src_dir,
        Some(&target.project),
    )?;
    let client_files: Vec<ClientFile> = files
        .iter()
        .map(|file| ClientFile {
            path: file.path.clone(),
            bytes: file.bytes.clone(),
        })
        .collect();
    let start = Instant::now();
    let report = client::import_with_policy(&client_files, &mut target.project, policy)
        .with_context(|| format!("importing client {}", src_dir.display()))?;
    let import_time = start.elapsed();
    let save_start = Instant::now();
    save_imported_project(&mut target, project_dir, &preset)?;
    let save_time = save_start.elapsed();
    println!(
        "imported {} files from {} into {} (preset {preset})",
        files.len(),
        src_dir.display(),
        project_dir.display()
    );
    print_client_import_report(&report);
    print_not_imported(&not_imported);
    println!("{}", report.conflicts.note(policy));
    println!(
        "timings: import {:.1} ms, save {:.1} ms",
        import_time.as_secs_f64() * 1000.0,
        save_time.as_secs_f64() * 1000.0
    );
    Ok(())
}

fn write_output_tree(root: &Path, items: &[(&str, &[u8])]) -> Result<()> {
    let outputs: Vec<OutputFile<'_>> = items
        .iter()
        .map(|(path, bytes)| OutputFile::new(path, bytes))
        .collect();
    let root_text = root.to_string_lossy();
    write_output_files(&NativeFs, &root_text, &outputs)
        .with_context(|| format!("writing output to {}", root.display()))?;
    Ok(())
}

pub(crate) fn check_export_folder(
    project: &Project,
    project_dir: &Path,
    out_dir: &Path,
) -> Result<()> {
    let root = project_dir.to_string_lossy();
    let out = out_dir.to_string_lossy();
    if let Err(refusal) = check_project_output(project, &root, &out) {
        bail!("{refusal}");
    }
    Ok(())
}

fn write_client_file_tree(root: &Path, files: &[ClientFile]) -> Result<()> {
    let items: Vec<(&str, &[u8])> = files
        .iter()
        .map(|file| (file.path.as_str(), file.bytes.as_slice()))
        .collect();
    write_output_tree(root, &items)
}

fn export_client(
    project_dir: &Path,
    out_dir: &Path,
    loss_json: Option<&Path>,
    allow_errors: bool,
) -> Result<()> {
    let root = project_dir.to_string_lossy().into_owned();
    let load_start = Instant::now();
    let mut project = Project::load(&NativeFs, &root)
        .with_context(|| format!("loading project {}", project_dir.display()))?;
    check_export_folder(&project, project_dir, out_dir)?;
    let load_time = load_start.elapsed();
    let export_start = Instant::now();
    let files = client::export(&mut project, &NativeFs, &root)
        .with_context(|| format!("exporting client from {}", project_dir.display()))?;
    let losses = vanilla::missing_file_losses(&project, eostudio_core::schema::BuildKind::Client);
    write_client_file_tree(out_dir, &files)?;
    let export_time = export_start.elapsed();
    println!(
        "exported {} files from {} into {}",
        files.len(),
        project_dir.display(),
        out_dir.display()
    );
    print_loss_report(&losses);
    if let Some(path) = loss_json {
        write_loss_json(path, &losses)?;
    }
    println!(
        "timings: load {:.1} ms, export {:.1} ms",
        load_time.as_secs_f64() * 1000.0,
        export_time.as_secs_f64() * 1000.0
    );
    report_left_out_records(&project, allow_errors)?;
    Ok(())
}

fn compare_egf(source: &[u8], exported: &[u8]) -> std::result::Result<usize, String> {
    let source_contents = read_egf(source).map_err(|error| format!("source read_egf: {error}"))?;
    let exported_contents =
        read_egf(exported).map_err(|error| format!("rebuilt read_egf: {error}"))?;
    if !exported_contents.dropped.is_empty() {
        return Err(format!(
            "rebuilt EGF is not clean: {} dropped item(s): {:?}",
            exported_contents.dropped.len(),
            exported_contents.dropped
        ));
    }
    let source_ids: Vec<u32> = source_contents.bitmaps.iter().map(|(id, _)| *id).collect();
    let exported_ids: Vec<u32> = exported_contents
        .bitmaps
        .iter()
        .map(|(id, _)| *id)
        .collect();
    if source_ids != exported_ids {
        return Err(format!(
            "resource ids differ (source {} ids, rebuilt {} ids)",
            source_ids.len(),
            exported_ids.len()
        ));
    }
    for ((id, source_dib), (_, exported_dib)) in source_contents
        .bitmaps
        .iter()
        .zip(exported_contents.bitmaps.iter())
    {
        let (source_image, source_format) = decode_dib(source_dib)
            .map_err(|error| format!("id {id}: decode source DIB: {error}"))?;
        let (exported_image, exported_format) = decode_dib(exported_dib)
            .map_err(|error| format!("id {id}: decode rebuilt DIB: {error}"))?;
        if source_image != exported_image {
            return Err(format!("id {id}: decoded pixels differ"));
        }
        if source_format.bit_depth != exported_format.bit_depth
            || source_format.compression != exported_format.compression
            || source_format.masks != exported_format.masks
            || source_format != exported_format
        {
            return Err(format!(
                "id {id}: format differs (source {}bpp compression {} masks {:?}, rebuilt {}bpp compression {} masks {:?})",
                source_format.bit_depth,
                source_format.compression,
                source_format.masks,
                exported_format.bit_depth,
                exported_format.compression,
                exported_format.masks
            ));
        }
    }
    Ok(source_ids.len())
}

fn roundtrip_client(src_dir: &Path) -> Result<()> {
    let ImportSource {
        files: source_files,
        all_paths,
        not_imported,
    } = read_import_source(src_dir, ImportFormat::Client, None)?;
    ensure_recognized(ImportFormat::Client, &all_paths, src_dir, None)?;
    let temp = TempRoot::new("roundtrip-client")?;
    let project_dir = temp.path.join("project");
    let out_dir = temp.path.join("out");
    let root = project_dir.to_string_lossy().into_owned();
    let preset = vanilla::DEFAULT_PRESET;
    let mut project = Project::from_preset(preset, "roundtrip").context("creating temp project")?;
    let client_files: Vec<ClientFile> = source_files
        .iter()
        .map(|file| ClientFile {
            path: file.path.clone(),
            bytes: file.bytes.clone(),
        })
        .collect();

    let start = Instant::now();
    let report = client::import(&client_files, &mut project)
        .with_context(|| format!("importing client {}", src_dir.display()))?;
    let import_time = start.elapsed();

    let start = Instant::now();
    project
        .save(&NativeFs, &root)
        .context("saving temp project")?;
    let save_time = start.elapsed();

    let start = Instant::now();
    let mut project = Project::load(&NativeFs, &root).context("loading temp project")?;
    let load_time = start.elapsed();

    let start = Instant::now();
    let exported =
        client::export(&mut project, &NativeFs, &root).context("exporting temp client project")?;
    write_client_file_tree(&out_dir, &exported)?;
    let export_time = start.elapsed();

    let exported_files = read_directory(&out_dir)?;
    let source_map: BTreeMap<String, Vec<u8>> = source_files
        .into_iter()
        .map(|file| (file.path, file.bytes))
        .collect();
    let exported_map: BTreeMap<String, Vec<u8>> = exported_files
        .into_iter()
        .map(|file| (file.path, file.bytes))
        .collect();
    let mut paths: BTreeSet<String> = source_map.keys().cloned().collect();
    paths.extend(exported_map.keys().cloned());

    println!("| File | Status |");
    println!("|---|---|");
    let mut identical = 0usize;
    let mut bad = 0usize;
    let mut egf_identical = 0usize;
    let mut egf_bitmaps = 0usize;
    for path in &paths {
        if path == "config/setup.ini" {
            println!("| {path} | skipped (not tracked) |");
            continue;
        }
        let is_egf = path.starts_with("gfx/") && path.ends_with(".egf");
        let status = match (source_map.get(path), exported_map.get(path)) {
            (Some(source), Some(exported)) if is_egf => match compare_egf(source, exported) {
                Ok(bitmaps) => {
                    identical += 1;
                    egf_identical += 1;
                    egf_bitmaps += bitmaps;
                    "identical".to_owned()
                }
                Err(message) => {
                    bad += 1;
                    format!("differs: {message}")
                }
            },
            (Some(source), Some(exported)) => match first_diff_offset(source, exported) {
                None => {
                    identical += 1;
                    "identical".to_owned()
                }
                Some(offset) => {
                    bad += 1;
                    format!("differs at 0x{offset:x}")
                }
            },
            (Some(_), None) => {
                bad += 1;
                "missing".to_owned()
            }
            (None, Some(_)) => {
                bad += 1;
                "extra".to_owned()
            }
            (None, None) => continue,
        };
        println!("| {path} | {status} |");
    }
    println!();
    println!(
        "files: {} total, {identical} identical, {bad} differing/missing/extra; egf: {egf_identical} files, {egf_bitmaps} bitmaps identical; imported counts: {}",
        paths.len(),
        report
            .counts
            .iter()
            .map(|(name, count)| format!("{name}={count}"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    print_not_imported(&not_imported);
    println!(
        "timings: import {:.1} ms, save {:.1} ms, load {:.1} ms, export {:.1} ms",
        import_time.as_secs_f64() * 1000.0,
        save_time.as_secs_f64() * 1000.0,
        load_time.as_secs_f64() * 1000.0,
        export_time.as_secs_f64() * 1000.0
    );
    if bad > 0 {
        bail!("roundtrip failed: {bad} file(s) differ, are missing or are extra");
    }
    Ok(())
}

fn write_file_tree(root: &Path, files: &[VanillaFile]) -> Result<()> {
    let items: Vec<(&str, &[u8])> = files
        .iter()
        .map(|file| (file.path.as_str(), file.bytes.as_slice()))
        .collect();
    write_output_tree(root, &items)
}

fn export_vanilla(
    project_dir: &Path,
    out_dir: &Path,
    loss_json: Option<&Path>,
    allow_errors: bool,
) -> Result<()> {
    let root = project_dir.to_string_lossy().into_owned();
    let load_start = Instant::now();
    let mut project = Project::load(&NativeFs, &root)
        .with_context(|| format!("loading project {}", project_dir.display()))?;
    check_export_folder(&project, project_dir, out_dir)?;
    let load_time = load_start.elapsed();
    let export_start = Instant::now();
    let export = vanilla::export_with_losses(&mut project)
        .with_context(|| format!("exporting project {}", project_dir.display()))?;
    write_file_tree(out_dir, &export.files)?;
    let export_time = export_start.elapsed();
    println!(
        "exported {} files from {} into {}",
        export.files.len(),
        project_dir.display(),
        out_dir.display()
    );
    print_loss_report(&export.losses);
    if let Some(path) = loss_json {
        write_loss_json(path, &export.losses)?;
    }
    println!(
        "timings: load {:.1} ms, export {:.1} ms",
        load_time.as_secs_f64() * 1000.0,
        export_time.as_secs_f64() * 1000.0
    );
    report_left_out_records(&project, allow_errors)?;
    Ok(())
}

fn export_client_drawing(
    project_dir: &Path,
    out_dir: &Path,
    formats: &[ClientDrawingFormat],
    options: &ClientDrawingExportOptions,
) -> Result<()> {
    let root = project_dir.to_string_lossy().into_owned();
    let project = Project::load(&NativeFs, &root)
        .with_context(|| format!("loading project {}", project_dir.display()))?;
    check_export_folder(&project, project_dir, out_dir)?;
    let rendered: Vec<_> = formats
        .iter()
        .map(|format| {
            client_drawing::render_client_drawing(&project.client_tables, *format, options)
                .with_context(|| format!("rendering client drawing as {format:?}"))
        })
        .collect::<Result<_>>()?;
    let outputs: Vec<OutputFile<'_>> = rendered
        .iter()
        .map(|rendered| OutputFile::new(&rendered.file_name, rendered.contents.as_bytes()))
        .collect();
    let out_text = out_dir.to_string_lossy();
    write_output_files(&NativeFs, &out_text, &outputs)
        .with_context(|| format!("writing output to {}", out_dir.display()))?;
    for rendered in &rendered {
        let path = out_dir.join(&rendered.file_name);
        println!(
            "exported {} ({} entries, {} fields) to {}",
            rendered.file_name,
            rendered.entries,
            rendered.fields,
            path.display()
        );
    }
    Ok(())
}

struct TempRoot {
    path: PathBuf,
}

impl TempRoot {
    fn new(label: &str) -> Result<Self> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |duration| duration.as_nanos());
        let counter = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "eostudio-cli-{label}-{}-{nanos}-{counter}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path)
            .with_context(|| format!("creating temp directory {}", path.display()))?;
        Ok(Self { path })
    }
}

impl Drop for TempRoot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

fn normalized_for_compare(path: &str, bytes: &[u8]) -> Vec<u8> {
    let mut out = bytes.to_vec();
    if path.ends_with(".emf") && (path.starts_with("maps/") || path.contains("/maps/")) {
        normalize_name_padding(&mut out);
    }
    out
}

fn first_diff_offset(left: &[u8], right: &[u8]) -> Option<usize> {
    let common = left.len().min(right.len());
    for index in 0..common {
        if left[index] != right[index] {
            return Some(index);
        }
    }
    (left.len() != right.len()).then_some(common)
}

fn roundtrip_vanilla(src_dir: &Path) -> Result<()> {
    let ImportSource {
        files: source_files,
        all_paths,
        not_imported,
    } = read_import_source(src_dir, ImportFormat::Vanilla, None)?;
    ensure_recognized(ImportFormat::Vanilla, &all_paths, src_dir, None)?;
    let temp = TempRoot::new("roundtrip")?;
    let project_dir = temp.path.join("project");
    let out_dir = temp.path.join("out");
    let root = project_dir.to_string_lossy().into_owned();
    let preset = vanilla::DEFAULT_PRESET;
    let mut project = Project::from_preset(preset, "roundtrip").context("creating temp project")?;
    let vanilla_files: Vec<VanillaFile> = source_files
        .iter()
        .map(|file| VanillaFile {
            path: file.path.clone(),
            bytes: file.bytes.clone(),
        })
        .collect();

    let start = Instant::now();
    let report = vanilla::import(&vanilla_files, &mut project)
        .with_context(|| format!("importing {}", src_dir.display()))?;
    let import_time = start.elapsed();

    let start = Instant::now();
    project
        .save(&NativeFs, &root)
        .context("saving temp project")?;
    let save_time = start.elapsed();

    let start = Instant::now();
    let mut project = Project::load(&NativeFs, &root).context("loading temp project")?;
    let load_time = start.elapsed();

    let start = Instant::now();
    let exported = vanilla::export(&mut project).context("exporting temp project")?;
    write_file_tree(&out_dir, &exported)?;
    let export_time = start.elapsed();

    let data_equal = false;
    let exported_files = read_directory(&out_dir)?;
    let source_map: BTreeMap<String, Vec<u8>> = source_files
        .into_iter()
        .map(|file| (file.path, file.bytes))
        .collect();
    let exported_map: BTreeMap<String, Vec<u8>> = exported_files
        .into_iter()
        .map(|file| (file.path, file.bytes))
        .collect();
    let mut paths: BTreeSet<String> = source_map.keys().cloned().collect();
    paths.extend(exported_map.keys().cloned());

    println!("| File | Status |");
    println!("|---|---|");
    let mut identical = 0usize;
    let mut bad = 0usize;
    for path in &paths {
        let status = match (source_map.get(path), exported_map.get(path)) {
            (Some(source), Some(exported)) => {
                if data_equal && is_config_file(path) {
                    identical += 1;
                    "identical".to_owned()
                } else {
                    let left = normalized_for_compare(path, source);
                    let right = normalized_for_compare(path, exported);
                    match first_diff_offset(&left, &right) {
                        None => {
                            identical += 1;
                            "identical".to_owned()
                        }
                        Some(offset) => {
                            bad += 1;
                            format!("differs at 0x{offset:x}")
                        }
                    }
                }
            }
            (Some(_), None) => {
                bad += 1;
                "missing".to_owned()
            }
            (None, Some(_)) => {
                bad += 1;
                "extra".to_owned()
            }
            (None, None) => continue,
        };
        println!("| {path} | {status} |");
    }
    println!();
    println!(
        "files: {} total, {identical} identical, {bad} differing/missing/extra; imported counts: {}",
        paths.len(),
        report
            .counts
            .iter()
            .map(|(table, count)| format!("{table}={count}"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    print_not_imported(&not_imported);
    println!(
        "timings: import {:.1} ms, save {:.1} ms, load {:.1} ms, export {:.1} ms",
        import_time.as_secs_f64() * 1000.0,
        save_time.as_secs_f64() * 1000.0,
        load_time.as_secs_f64() * 1000.0,
        export_time.as_secs_f64() * 1000.0
    );
    if bad > 0 {
        bail!("roundtrip failed: {bad} file(s) differ, are missing or are extra");
    }
    Ok(())
}

fn write_loss_json(path: &Path, report: &LossReport) -> Result<()> {
    let mut text = report.to_json();
    text.push('\n');
    std::fs::write(path, text)
        .with_context(|| format!("writing loss report {}", path.display()))?;
    Ok(())
}

fn is_unreadable_record_path(project: &Project, path: &str) -> bool {
    let Some((dir, rest)) = path.split_once('/') else {
        return false;
    };
    if rest.is_empty() || rest.contains('/') {
        return false;
    }
    if dir == "quests" {
        return matches!(
            rest.rsplit_once('.').map(|(_, ext)| ext),
            Some("toml" | "txt" | "eqf" | "oqf")
        );
    }
    project.schemas.contains_key(dir) && rest.ends_with(".toml")
}

fn report_left_out_records(project: &Project, allow_errors: bool) -> Result<()> {
    let left_out: Vec<&str> = project
        .broken_files
        .values()
        .filter(|file| is_unreadable_record_path(project, &file.path))
        .map(|file| file.path.as_str())
        .collect();
    if left_out.is_empty() {
        return Ok(());
    }
    let count = left_out.len();
    let noun = if count == 1 { "record" } else { "records" };
    println!("left out: {count} {noun} that couldn't be read:");
    for path in &left_out {
        println!("  {path}");
    }
    if !allow_errors {
        let verb = if count == 1 { "was" } else { "were" };
        bail!(
            "{count} {noun} couldn't be read and {verb} left out; pass --allow-errors to export without them"
        );
    }
    Ok(())
}

fn print_loss_report(report: &LossReport) {
    print!("{}", report.to_text());
}

fn write_eoserv_tree(root: &Path, files: &[EoservFile]) -> Result<()> {
    let items: Vec<(&str, &[u8])> = files
        .iter()
        .map(|file| (file.path.as_str(), file.bytes.as_slice()))
        .collect();
    write_output_tree(root, &items)
}

fn import_eoserv(
    src_dir: &Path,
    project_dir: &Path,
    preset_option: Option<&str>,
    loss_json: Option<&Path>,
    policy: ConflictPolicy,
) -> Result<()> {
    let scan_project = load_project_if_present(project_dir);
    let ImportSource {
        files,
        all_paths,
        not_imported,
    } = read_import_source(src_dir, ImportFormat::Eoserv, scan_project.as_ref())?;
    let eoserv_files: Vec<EoservFile> = files
        .iter()
        .map(|file| EoservFile {
            path: file.path.clone(),
            bytes: file.bytes.clone(),
        })
        .collect();
    let preset = preset_option.unwrap_or(presets::DEFAULT_PRESET).to_owned();
    let mut target = prepare_import_target(project_dir, &preset)?;
    ensure_recognized(
        ImportFormat::Eoserv,
        &all_paths,
        src_dir,
        Some(&target.project),
    )?;
    let start = Instant::now();
    let report = eoserv::import_with_policy(&eoserv_files, &mut target.project, policy)
        .with_context(|| format!("importing EOSERV {}", src_dir.display()))?;
    let import_time = start.elapsed();
    let save_start = Instant::now();
    save_imported_project(&mut target, project_dir, &preset)?;
    let save_time = save_start.elapsed();
    println!(
        "imported {} files from {} into {} (preset {preset})",
        files.len(),
        src_dir.display(),
        project_dir.display()
    );
    print_import_link(&report.link);
    print_import_counts(&report.counts);
    print_not_imported(&not_imported);
    println!("{}", report.conflicts.note(policy));
    println!("warnings: {}", report.warnings.len());
    for warning in &report.warnings {
        println!("  warning: {warning}");
    }
    print_loss_report(&report.losses);
    if let Some(path) = loss_json {
        write_loss_json(path, &report.losses)?;
    }
    println!(
        "timings: import {:.1} ms, save {:.1} ms",
        import_time.as_secs_f64() * 1000.0,
        save_time.as_secs_f64() * 1000.0
    );
    Ok(())
}

fn print_import_link(report: &eostudio_core::link::LinkReport) {
    if !report.is_empty() {
        println!("{}", report.summary());
    }
    if !report.dangling_refs.is_empty() {
        println!("dangling refs: {}", report.dangling_refs.len());
    }
}

fn print_import_counts(counts: &BTreeMap<String, usize>) {
    let counts = counts
        .iter()
        .map(|(table, count)| format!("{table}={count}"))
        .collect::<Vec<_>>()
        .join(", ");
    println!("counts: {counts}");
}

fn export_eoserv(
    project_dir: &Path,
    out_dir: &Path,
    loss_json: Option<&Path>,
    allow_errors: bool,
) -> Result<()> {
    let root = project_dir.to_string_lossy().into_owned();
    let load_start = Instant::now();
    let mut project = Project::load(&NativeFs, &root)
        .with_context(|| format!("loading project {}", project_dir.display()))?;
    check_export_folder(&project, project_dir, out_dir)?;
    let load_time = load_start.elapsed();
    let export_start = Instant::now();
    let export = eoserv::export(&mut project)
        .with_context(|| format!("exporting EOSERV from {}", project_dir.display()))?;
    write_eoserv_tree(out_dir, &export.files)?;
    let export_time = export_start.elapsed();
    println!(
        "exported {} files from {} into {}",
        export.files.len(),
        project_dir.display(),
        out_dir.display()
    );
    print_loss_report(&export.losses);
    if let Some(path) = loss_json {
        write_loss_json(path, &export.losses)?;
    }
    println!(
        "timings: load {:.1} ms, export {:.1} ms",
        load_time.as_secs_f64() * 1000.0,
        export_time.as_secs_f64() * 1000.0
    );
    report_left_out_records(&project, allow_errors)?;
    Ok(())
}

fn sample_formula_results(formulas: &eostudio_core::formulas::Formulas) -> Vec<(String, String)> {
    use eostudio_core::formula::{BorlandRng, Value, Vars, eval_str};
    let mut results = Vec::new();
    let mut vars = Vars::new();
    for (name, value) in [
        ("level", 35.0),
        ("base_hp", 100.0),
        ("base_tp", 80.0),
        ("base_sp", 60.0),
        ("equip_bonus_hp", 15.0),
        ("equip_bonus_tp", 10.0),
        ("equip_bonus_sp", 5.0),
        ("adj_str", 25.0),
        ("adj_int", 19.0),
        ("adj_wis", 17.0),
        ("adj_agi", 21.0),
        ("adj_con", 23.0),
        ("adj_cha", 15.0),
        ("str", 25.0),
        ("int", 19.0),
        ("wis", 17.0),
        ("agi", 21.0),
        ("con", 23.0),
        ("cha", 15.0),
        ("weight", 120.0),
    ] {
        vars.insert(name.to_owned(), Value::Number(value));
    }
    let eval = |expr: &str| {
        let mut rng = BorlandRng::seeded(42);
        match eval_str(expr, &vars, &mut rng) {
            Ok(value) => format!("{value:?}"),
            Err(error) => format!("error: {error}"),
        }
    };
    for (name, def) in &formulas.formulas {
        results.push((name.clone(), eval(&def.expr)));
    }
    for (id, group) in &formulas.stat_groups {
        for (label, expr) in [
            ("damage", &group.damage),
            ("accuracy", &group.accuracy),
            ("evade", &group.evade),
            ("armor", &group.armor),
        ] {
            results.push((format!("class.{id}.{label}"), eval(expr)));
        }
    }
    results
}

fn project_data_equal(left: &Project, right: &Project) -> bool {
    // Formula expressions may be normalised by the RPN conversion; their
    // evaluated results are the data that matters.
    left.tables == right.tables
        && left.attached == right.attached
        && left.map_documents == right.map_documents
        && left.quests == right.quests
        && left.lock == right.lock
        && left.client_files == right.client_files
        && left.formulas.max_level == right.formulas.max_level
        && left.formulas.formulas.len() == right.formulas.formulas.len()
        && left.formulas.stat_groups.len() == right.formulas.stat_groups.len()
        && sample_formula_results(&left.formulas) == sample_formula_results(&right.formulas)
}

fn is_config_file(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let base = lower.rsplit('/').next().unwrap_or(&lower);
    lower.ends_with(".ini")
        || base.starts_with("arenas") && (lower.ends_with(".ron") || lower.ends_with(".toml"))
}

fn roundtrip_eoserv(src_dir: &Path, loss_json: Option<&Path>) -> Result<()> {
    let ImportSource {
        files: source_files,
        all_paths,
        not_imported,
    } = read_import_source(src_dir, ImportFormat::Eoserv, None)?;
    ensure_recognized(ImportFormat::Eoserv, &all_paths, src_dir, None)?;
    let temp = TempRoot::new("roundtrip-eoserv")?;
    let project_dir = temp.path.join("project");
    let out_dir = temp.path.join("out");
    let root = project_dir.to_string_lossy().into_owned();
    let preset = presets::DEFAULT_PRESET;
    let mut project = Project::from_preset(preset, "roundtrip").context("creating temp project")?;
    let eoserv_files: Vec<EoservFile> = source_files
        .iter()
        .map(|file| EoservFile {
            path: file.path.clone(),
            bytes: file.bytes.clone(),
        })
        .collect();

    let start = Instant::now();
    let report = eoserv::import(&eoserv_files, &mut project)
        .with_context(|| format!("importing EOSERV {}", src_dir.display()))?;
    let imported_model = project.clone();
    let import_time = start.elapsed();

    let start = Instant::now();
    project
        .save(&NativeFs, &root)
        .context("saving temp project")?;
    let save_time = start.elapsed();

    let start = Instant::now();
    let mut project = Project::load(&NativeFs, &root).context("loading temp project")?;
    let load_time = start.elapsed();

    let start = Instant::now();
    let export = eoserv::export(&mut project).context("exporting temp EOSERV project")?;
    write_eoserv_tree(&out_dir, &export.files)?;
    let export_time = start.elapsed();
    let mut second_project =
        Project::from_preset(preset, "roundtrip").context("creating second temp project")?;
    eoserv::import(&export.files, &mut second_project).context("re-importing EOSERV export")?;
    let data_equal = project_data_equal(&imported_model, &second_project);

    let mut combined = report.losses.clone();
    combined.mode = "roundtrip".to_owned();
    combined.source = src_dir.display().to_string();
    combined.target = "eoserv".to_owned();
    combined.extend(export.losses);

    let exported_files = read_directory(&out_dir)?;
    let source_map: BTreeMap<String, Vec<u8>> = source_files
        .into_iter()
        .map(|file| (file.path, file.bytes))
        .collect();
    let exported_map: BTreeMap<String, Vec<u8>> = exported_files
        .into_iter()
        .map(|file| (file.path, file.bytes))
        .collect();
    let mut paths: BTreeSet<String> = source_map.keys().cloned().collect();
    paths.extend(exported_map.keys().cloned());

    println!("| File | Status |");
    println!("|---|---|");
    let mut identical = 0usize;
    let mut bad = 0usize;
    for path in &paths {
        let status = match (source_map.get(path), exported_map.get(path)) {
            (Some(source), Some(exported)) => {
                if data_equal && is_config_file(path) {
                    identical += 1;
                    "identical".to_owned()
                } else {
                    let left = normalized_for_compare(path, source);
                    let right = normalized_for_compare(path, exported);
                    match first_diff_offset(&left, &right) {
                        None => {
                            identical += 1;
                            "identical".to_owned()
                        }
                        Some(offset) => {
                            bad += 1;
                            format!("differs at 0x{offset:x}")
                        }
                    }
                }
            }
            (Some(_), None) => {
                bad += 1;
                "missing".to_owned()
            }
            (None, Some(_)) => {
                bad += 1;
                "extra".to_owned()
            }
            (None, None) => continue,
        };
        println!("| {path} | {status} |");
    }
    println!();
    println!(
        "files: {} total, {identical} identical, {bad} differing/missing/extra; imported counts: {}",
        paths.len(),
        report
            .counts
            .iter()
            .map(|(table, count)| format!("{table}={count}"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    println!(
        "timings: import {:.1} ms, save {:.1} ms, load {:.1} ms, export {:.1} ms",
        import_time.as_secs_f64() * 1000.0,
        save_time.as_secs_f64() * 1000.0,
        load_time.as_secs_f64() * 1000.0,
        export_time.as_secs_f64() * 1000.0
    );
    print_not_imported(&not_imported);
    print_loss_report(&combined);
    if let Some(path) = loss_json {
        write_loss_json(path, &combined)?;
    }
    if bad > 0 {
        bail!("roundtrip failed: {bad} file(s) differ, are missing or are extra");
    }
    Ok(())
}

fn write_deep_tree(root: &Path, files: &[DeepFile]) -> Result<()> {
    let items: Vec<(&str, &[u8])> = files
        .iter()
        .map(|file| (file.path.as_str(), file.bytes.as_slice()))
        .collect();
    write_output_tree(root, &items)
}

fn import_deep(
    src_dir: &Path,
    project_dir: &Path,
    preset_option: Option<&str>,
    detect: bool,
    loss_json: Option<&Path>,
    policy: ConflictPolicy,
) -> Result<()> {
    let scan_project = load_project_if_present(project_dir);
    let ImportSource {
        files,
        all_paths,
        not_imported,
    } = read_import_source(src_dir, ImportFormat::Deep, scan_project.as_ref())?;
    let deep_files: Vec<DeepFile> = files
        .iter()
        .map(|file| DeepFile {
            path: file.path.clone(),
            bytes: file.bytes.clone(),
        })
        .collect();
    let preset = if detect {
        let detection = deep::detect(&deep_files)
            .with_context(|| format!("detecting a schema preset for {}", src_dir.display()))?;
        for note in &detection.notes {
            eprintln!("note: {note}");
        }
        detection.preset
    } else {
        preset_option.unwrap_or(presets::DEFAULT_PRESET).to_owned()
    };
    let mut target = prepare_import_target(project_dir, &preset)?;
    ensure_recognized(
        ImportFormat::Deep,
        &all_paths,
        src_dir,
        Some(&target.project),
    )?;
    let start = Instant::now();
    let report = deep::import_with_policy(&deep_files, &mut target.project, policy)
        .with_context(|| format!("importing Deep data {}", src_dir.display()))?;
    let import_time = start.elapsed();
    let save_start = Instant::now();
    save_imported_project(&mut target, project_dir, &preset)?;
    let save_time = save_start.elapsed();
    println!(
        "imported {} files from {} into {} (preset {preset})",
        files.len(),
        src_dir.display(),
        project_dir.display()
    );
    print_import_link(&report.link);
    print_import_counts(&report.counts);
    print_not_imported(&not_imported);
    println!("{}", report.conflicts.note(policy));
    println!("warnings: {}", report.warnings.len());
    for warning in &report.warnings {
        println!("  warning: {warning}");
    }
    print_loss_report(&report.losses);
    if let Some(path) = loss_json {
        write_loss_json(path, &report.losses)?;
    }
    println!(
        "timings: import {:.1} ms, save {:.1} ms",
        import_time.as_secs_f64() * 1000.0,
        save_time.as_secs_f64() * 1000.0
    );
    Ok(())
}

fn export_deep(
    project_dir: &Path,
    out_dir: &Path,
    loss_json: Option<&Path>,
    allow_errors: bool,
) -> Result<()> {
    let root = project_dir.to_string_lossy().into_owned();
    let load_start = Instant::now();
    let mut project = Project::load(&NativeFs, &root)
        .with_context(|| format!("loading project {}", project_dir.display()))?;
    check_export_folder(&project, project_dir, out_dir)?;
    let load_time = load_start.elapsed();
    let export_start = Instant::now();
    let export = deep::export(&mut project)
        .with_context(|| format!("exporting Deep data from {}", project_dir.display()))?;
    write_deep_tree(out_dir, &export.files)?;
    let export_time = export_start.elapsed();
    println!(
        "exported {} files from {} into {}",
        export.files.len(),
        project_dir.display(),
        out_dir.display()
    );
    print_loss_report(&export.losses);
    if let Some(path) = loss_json {
        write_loss_json(path, &export.losses)?;
    }
    println!(
        "timings: load {:.1} ms, export {:.1} ms",
        load_time.as_secs_f64() * 1000.0,
        export_time.as_secs_f64() * 1000.0
    );
    report_left_out_records(&project, allow_errors)?;
    Ok(())
}

fn roundtrip_deep(src_dir: &Path, loss_json: Option<&Path>) -> Result<()> {
    let ImportSource {
        files: source_files,
        all_paths,
        not_imported,
    } = read_import_source(src_dir, ImportFormat::Deep, None)?;
    ensure_recognized(ImportFormat::Deep, &all_paths, src_dir, None)?;
    let temp = TempRoot::new("roundtrip-deep")?;
    let project_dir = temp.path.join("project");
    let out_dir = temp.path.join("out");
    let root = project_dir.to_string_lossy().into_owned();
    let preset = presets::DEFAULT_PRESET;
    let mut project = Project::from_preset(preset, "roundtrip").context("creating temp project")?;
    let deep_files: Vec<DeepFile> = source_files
        .iter()
        .map(|file| DeepFile {
            path: file.path.clone(),
            bytes: file.bytes.clone(),
        })
        .collect();

    let start = Instant::now();
    let report = deep::import(&deep_files, &mut project)
        .with_context(|| format!("importing Deep data {}", src_dir.display()))?;
    let import_time = start.elapsed();

    let start = Instant::now();
    project
        .save(&NativeFs, &root)
        .context("saving temp project")?;
    let save_time = start.elapsed();

    let start = Instant::now();
    let mut project = Project::load(&NativeFs, &root).context("loading temp project")?;
    let load_time = start.elapsed();

    let start = Instant::now();
    let export = deep::export(&mut project).context("exporting temp Deep project")?;
    write_deep_tree(&out_dir, &export.files)?;
    let export_time = start.elapsed();

    let mut combined = report.losses.clone();
    combined.mode = "roundtrip".to_owned();
    combined.source = src_dir.display().to_string();
    combined.target = "deep".to_owned();
    combined.extend(export.losses);

    let data_equal = false;
    let exported_files = read_directory(&out_dir)?;
    let source_map: BTreeMap<String, Vec<u8>> = source_files
        .into_iter()
        .map(|file| (file.path, file.bytes))
        .collect();
    let exported_map: BTreeMap<String, Vec<u8>> = exported_files
        .into_iter()
        .map(|file| (file.path, file.bytes))
        .collect();
    let mut paths: BTreeSet<String> = source_map.keys().cloned().collect();
    paths.extend(exported_map.keys().cloned());

    println!("| File | Status |");
    println!("|---|---|");
    let mut identical = 0usize;
    let mut bad = 0usize;
    for path in &paths {
        let status = match (source_map.get(path), exported_map.get(path)) {
            (Some(source), Some(exported)) => {
                if data_equal && is_config_file(path) {
                    identical += 1;
                    "identical".to_owned()
                } else {
                    let left = normalized_for_compare(path, source);
                    let right = normalized_for_compare(path, exported);
                    match first_diff_offset(&left, &right) {
                        None => {
                            identical += 1;
                            "identical".to_owned()
                        }
                        Some(offset) => {
                            bad += 1;
                            format!("differs at 0x{offset:x}")
                        }
                    }
                }
            }
            (Some(_), None) => {
                bad += 1;
                "missing".to_owned()
            }
            (None, Some(_)) => {
                bad += 1;
                "extra".to_owned()
            }
            (None, None) => continue,
        };
        println!("| {path} | {status} |");
    }
    println!();
    println!(
        "files: {} total, {identical} identical, {bad} differing/missing/extra; imported counts: {}",
        paths.len(),
        report
            .counts
            .iter()
            .map(|(table, count)| format!("{table}={count}"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    println!(
        "timings: import {:.1} ms, save {:.1} ms, load {:.1} ms, export {:.1} ms",
        import_time.as_secs_f64() * 1000.0,
        save_time.as_secs_f64() * 1000.0,
        load_time.as_secs_f64() * 1000.0,
        export_time.as_secs_f64() * 1000.0
    );
    print_not_imported(&not_imported);
    print_loss_report(&combined);
    if let Some(path) = loss_json {
        write_loss_json(path, &combined)?;
    }
    if bad > 0 {
        bail!("roundtrip failed: {bad} file(s) differ, are missing or are extra");
    }
    Ok(())
}

struct ImportSource {
    files: Vec<InputFile>,
    all_paths: Vec<String>,
    not_imported: Vec<String>,
}

fn read_import_source(
    root: &Path,
    format: ImportFormat,
    project: Option<&Project>,
) -> Result<ImportSource> {
    let mut files = Vec::new();
    let mut all_paths = Vec::new();
    let mut not_imported = Vec::new();
    if root.is_file() {
        let relative = root
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "file".to_owned());
        all_paths.push(relative.clone());
        if relative.starts_with('.') {
            not_imported.push(relative);
        } else if format == ImportFormat::Client
            && eostudio_formats::scan::is_known_skipped(&relative)
        {
            files.push(InputFile {
                path: relative,
                bytes: Vec::new(),
            });
        } else if format.recognizes(&relative, project) {
            let bytes =
                std::fs::read(root).with_context(|| format!("reading {}", root.display()))?;
            files.push(InputFile {
                path: relative,
                bytes,
            });
        } else {
            not_imported.push(relative);
        }
        return Ok(ImportSource {
            files,
            all_paths,
            not_imported,
        });
    }
    if !root.is_dir() {
        bail!("{} is not a directory", root.display());
    }
    fn walk(
        root: &Path,
        dir: &Path,
        format: ImportFormat,
        project: Option<&Project>,
        files: &mut Vec<InputFile>,
        all_paths: &mut Vec<String>,
        not_imported: &mut Vec<String>,
    ) -> Result<()> {
        let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
            .with_context(|| format!("reading directory {}", dir.display()))?
            .map(|entry| entry.map(|entry| entry.path()))
            .collect::<std::io::Result<Vec<_>>>()
            .with_context(|| format!("reading directory {}", dir.display()))?;
        entries.sort();
        let root_text = root.to_string_lossy();
        for path in entries {
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            if name.starts_with(".eostudio-tmp-") {
                continue;
            }
            let path_text = path.to_string_lossy();
            if matches!(
                <NativeFs as eostudio_core::project::Fs>::link_status(
                    &NativeFs, &root_text, &path_text
                ),
                Ok(eostudio_core::project::LinkStatus::Outside)
            ) {
                continue;
            }
            let metadata = std::fs::metadata(&path)
                .with_context(|| format!("reading metadata of {}", path.display()))?;
            if metadata.is_dir() {
                if name.starts_with('.') {
                    // Folders starting with a dot (such as .git) are never walked.
                    continue;
                }
                walk(root, &path, format, project, files, all_paths, not_imported)?;
            } else if metadata.is_file() {
                let relative = path.strip_prefix(root).with_context(|| {
                    format!("{} is not under {}", path.display(), root.display())
                })?;
                let relative = relative
                    .components()
                    .map(|part| part.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/");
                all_paths.push(relative.clone());
                if relative.split('/').any(|part| part.starts_with('.')) {
                    not_imported.push(relative);
                    continue;
                }
                if format == ImportFormat::Client
                    && eostudio_formats::scan::is_known_skipped(&relative)
                {
                    files.push(InputFile {
                        path: relative,
                        bytes: Vec::new(),
                    });
                    continue;
                }
                if format.recognizes(&relative, project) {
                    let bytes = std::fs::read(&path)
                        .with_context(|| format!("reading {}", path.display()))?;
                    files.push(InputFile {
                        path: relative,
                        bytes,
                    });
                } else {
                    not_imported.push(relative);
                }
            }
        }
        Ok(())
    }
    walk(
        root,
        root,
        format,
        project,
        &mut files,
        &mut all_paths,
        &mut not_imported,
    )?;
    files.sort_by(|left, right| left.path.cmp(&right.path));
    all_paths.sort();
    not_imported.sort();
    Ok(ImportSource {
        files,
        all_paths,
        not_imported,
    })
}

fn write_reoserv_tree(root: &Path, files: &[ReoservFile]) -> Result<()> {
    let items: Vec<(&str, &[u8])> = files
        .iter()
        .map(|file| (file.path.as_str(), file.bytes.as_slice()))
        .collect();
    write_output_tree(root, &items)
}

fn print_reoserv_import_report(report: &reoserv::ReoservImportReport) {
    print_import_link(&report.link);
    print_import_counts(&report.counts);
    println!("warnings: {}", report.warnings.len());
    for warning in &report.warnings {
        println!("  warning: {warning}");
    }
    print_loss_report(&report.losses);
}

fn import_reoserv(
    src_dir: &Path,
    project_dir: &Path,
    preset_option: Option<&str>,
    loss_json: Option<&Path>,
    policy: ConflictPolicy,
) -> Result<()> {
    let scan_project = load_project_if_present(project_dir);
    let ImportSource {
        files,
        all_paths,
        not_imported,
    } = read_import_source(src_dir, ImportFormat::Reoserv, scan_project.as_ref())?;
    let reoserv_files: Vec<ReoservFile> = files
        .iter()
        .map(|file| ReoservFile {
            path: file.path.clone(),
            bytes: file.bytes.clone(),
        })
        .collect();
    let preset = preset_option.unwrap_or(presets::DEFAULT_PRESET).to_owned();
    let mut target = prepare_import_target(project_dir, &preset)?;
    ensure_recognized(
        ImportFormat::Reoserv,
        &all_paths,
        src_dir,
        Some(&target.project),
    )?;
    let start = Instant::now();
    let report = reoserv::import_with_policy(&reoserv_files, &mut target.project, policy)
        .with_context(|| format!("importing REOSERV data {}", src_dir.display()))?;
    let import_time = start.elapsed();
    let save_start = Instant::now();
    save_imported_project(&mut target, project_dir, &preset)?;
    let save_time = save_start.elapsed();
    println!(
        "imported {} files from {} into {} (preset {preset})",
        files.len(),
        src_dir.display(),
        project_dir.display()
    );
    print_reoserv_import_report(&report);
    print_not_imported(&not_imported);
    if let Some(path) = loss_json {
        write_loss_json(path, &report.losses)?;
    }
    println!(
        "timings: import {:.1} ms, save {:.1} ms",
        import_time.as_secs_f64() * 1000.0,
        save_time.as_secs_f64() * 1000.0
    );
    Ok(())
}

fn export_reoserv(
    project_dir: &Path,
    out_dir: &Path,
    loss_json: Option<&Path>,
    allow_errors: bool,
) -> Result<()> {
    let root = project_dir.to_string_lossy().into_owned();
    let load_start = Instant::now();
    let mut project = Project::load(&NativeFs, &root)
        .with_context(|| format!("loading project {}", project_dir.display()))?;
    check_export_folder(&project, project_dir, out_dir)?;
    let load_time = load_start.elapsed();
    let export_start = Instant::now();
    let export = reoserv::export(&mut project)
        .with_context(|| format!("exporting REOSERV data from {}", project_dir.display()))?;
    write_reoserv_tree(out_dir, &export.files)?;
    let export_time = export_start.elapsed();
    println!(
        "exported {} files from {} into {}",
        export.files.len(),
        project_dir.display(),
        out_dir.display()
    );
    print_loss_report(&export.losses);
    if let Some(path) = loss_json {
        write_loss_json(path, &export.losses)?;
    }
    println!(
        "timings: load {:.1} ms, export {:.1} ms",
        load_time.as_secs_f64() * 1000.0,
        export_time.as_secs_f64() * 1000.0
    );
    report_left_out_records(&project, allow_errors)?;
    Ok(())
}

fn roundtrip_reoserv(src_dir: &Path, loss_json: Option<&Path>) -> Result<()> {
    let ImportSource {
        files: source_files,
        all_paths,
        not_imported,
    } = read_import_source(src_dir, ImportFormat::Reoserv, None)?;
    ensure_recognized(ImportFormat::Reoserv, &all_paths, src_dir, None)?;
    let temp = TempRoot::new("roundtrip-reoserv")?;
    let project_dir = temp.path.join("project");
    let out_dir = temp.path.join("out");
    let root = project_dir.to_string_lossy().into_owned();
    let preset = presets::DEFAULT_PRESET;
    let mut project = Project::from_preset(preset, "roundtrip").context("creating temp project")?;
    let reoserv_files: Vec<ReoservFile> = source_files
        .iter()
        .map(|file| ReoservFile {
            path: file.path.clone(),
            bytes: file.bytes.clone(),
        })
        .collect();
    let start = Instant::now();
    let report = reoserv::import(&reoserv_files, &mut project)
        .with_context(|| format!("importing REOSERV data {}", src_dir.display()))?;
    let imported_model = project.clone();
    let import_time = start.elapsed();
    let start = Instant::now();
    project
        .save(&NativeFs, &root)
        .context("saving temp project")?;
    let save_time = start.elapsed();
    let start = Instant::now();
    let mut project = Project::load(&NativeFs, &root).context("loading temp project")?;
    let load_time = start.elapsed();
    let start = Instant::now();
    let export = reoserv::export(&mut project).context("exporting temp REOSERV project")?;
    write_reoserv_tree(&out_dir, &export.files)?;
    let export_time = start.elapsed();
    let mut second_project =
        Project::from_preset(preset, "roundtrip").context("creating second temp project")?;
    reoserv::import(&export.files, &mut second_project).context("re-importing REOSERV export")?;
    let data_equal = project_data_equal(&imported_model, &second_project);

    let mut combined = report.losses.clone();
    combined.mode = "roundtrip".to_owned();
    combined.source = src_dir.display().to_string();
    combined.target = "reoserv".to_owned();
    combined.extend(export.losses);

    let exported_files = read_directory(&out_dir)?;
    let arena_file = |path: &str| {
        let lower = path.to_ascii_lowercase();
        let base = lower.rsplit('/').next().unwrap_or(&lower);
        base == "arenas.ron"
            || base == "arenas.local.ron"
            || base == "arenas.toml"
            || base == "arenas.local.toml"
    };
    let mut source_map: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut has_source_arena = false;
    for file in source_files {
        if arena_file(&file.path) {
            has_source_arena = true;
        } else {
            source_map.insert(file.path, file.bytes);
        }
    }
    let source_has_other = !source_map.is_empty();
    let mut exported_map: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for file in exported_files {
        if arena_file(&file.path) {
            if has_source_arena {
                source_map
                    .entry(eostudio_formats::arenas::REOSERV_FILE.to_owned())
                    .or_default();
                exported_map.insert(
                    eostudio_formats::arenas::REOSERV_FILE.to_owned(),
                    file.bytes,
                );
            }
        } else if source_has_other {
            exported_map.insert(file.path, file.bytes);
        }
    }
    if !source_has_other {
        exported_map.retain(|path, _| arena_file(path));
    }
    let mut paths: BTreeSet<String> = source_map.keys().cloned().collect();
    paths.extend(exported_map.keys().cloned());

    println!("| File | Status |");
    println!("|---|---|");
    let mut identical = 0usize;
    let mut bad = 0usize;
    for path in &paths {
        let status = match (source_map.get(path), exported_map.get(path)) {
            (Some(source), Some(exported)) => {
                if data_equal && is_config_file(path) {
                    identical += 1;
                    "identical".to_owned()
                } else {
                    let left = normalized_for_compare(path, source);
                    let right = normalized_for_compare(path, exported);
                    match first_diff_offset(&left, &right) {
                        None => {
                            identical += 1;
                            "identical".to_owned()
                        }
                        Some(offset) => {
                            bad += 1;
                            format!("differs at 0x{offset:x}")
                        }
                    }
                }
            }
            (Some(_), None) => {
                bad += 1;
                "missing".to_owned()
            }
            (None, Some(_)) => {
                bad += 1;
                "extra".to_owned()
            }
            (None, None) => continue,
        };
        println!("| {path} | {status} |");
    }
    println!();
    println!(
        "files: {} total, {identical} identical, {bad} differing/missing/extra; imported counts: {}",
        paths.len(),
        report
            .counts
            .iter()
            .map(|(table, count)| format!("{table}={count}"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    println!(
        "timings: import {:.1} ms, save {:.1} ms, load {:.1} ms, export {:.1} ms",
        import_time.as_secs_f64() * 1000.0,
        save_time.as_secs_f64() * 1000.0,
        load_time.as_secs_f64() * 1000.0,
        export_time.as_secs_f64() * 1000.0
    );
    print_not_imported(&not_imported);
    print_loss_report(&combined);
    if let Some(path) = loss_json {
        write_loss_json(path, &combined)?;
    }
    if bad > 0 {
        bail!("roundtrip failed: {bad} file(s) differ, are missing or are extra");
    }
    Ok(())
}

fn build_project(
    project_dir: &Path,
    target_name: Option<&str>,
    all: bool,
    allow_errors: bool,
    allow_outside: bool,
) -> Result<()> {
    let root = project_dir.to_string_lossy().into_owned();
    let mut project = Project::load(&NativeFs, &root)
        .with_context(|| format!("loading project {}", project_dir.display()))?;
    let names: Vec<String> = if all {
        project.manifest.targets.keys().cloned().collect()
    } else {
        let name = target_name
            .expect("target name checked by caller")
            .to_owned();
        if !project.manifest.targets.contains_key(&name) {
            let known: Vec<&str> = project
                .manifest
                .targets
                .keys()
                .map(String::as_str)
                .collect();
            bail!(
                "unknown build target `{name}` (known: {})",
                if known.is_empty() {
                    "none".to_owned()
                } else {
                    known.join(", ")
                }
            );
        }
        vec![name]
    };
    if names.is_empty() {
        bail!("project has no [targets.<name>] build targets");
    }
    let targets: Vec<(String, Target)> = names
        .iter()
        .map(|name| {
            let target = project
                .manifest
                .targets
                .get(name)
                .cloned()
                .expect("target checked");
            (name.clone(), target)
        })
        .collect();
    for (name, target) in &targets {
        if let Err(refusal) = check_project_output(&project, &root, &target.output) {
            bail!("target `{name}`: {refusal}");
        }
    }
    if !allow_outside {
        for (name, target) in &targets {
            if let Ok(Some(outside)) = check_project_output(&project, &root, &target.output) {
                bail!(
                    "target `{name}` builds into {}, which is outside the project folder; \
                     pass --allow-outside to build there",
                    outside.display
                );
            }
        }
    }
    for (name, target) in targets {
        let options = BuildOptions {
            fs: &NativeFs,
            project_root: &root,
            allow_errors,
            renumber: false,
        };
        let result = build::run(&mut project, &target, &options)
            .with_context(|| format!("building target `{name}`"))?;
        print_build_result(&name, &result);
    }
    Ok(())
}

fn print_build_result(name: &str, result: &BuildResult) {
    println!(
        "built target `{name}` ({}) into {} ({} file(s))",
        result.format,
        result.output_dir,
        result.files.len()
    );
    println!("validation: {}", result.validation);
    if !result.losses.is_empty() {
        print!("{}", result.losses.to_text());
    }
    if !result.id_mapping.is_empty() {
        println!(
            "id changes: {} table(s), {} changed id(s)",
            result.id_mapping.tables.len(),
            result.id_mapping.changed_count()
        );
    }
    for migration in &result.migrations {
        println!(
            "migration: {} ({}, {}, id {})",
            migration.path, migration.schema, migration.engine, migration.migration_id
        );
    }
    for note in &result.notes {
        println!("note: {note}");
    }
}

// ---------------------------------------------------------------------------
// `migrate-db`: SQLite Rust fallback for packed player-data id strings.
// ---------------------------------------------------------------------------

fn sqlite3_available() -> bool {
    Command::new("sqlite3")
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success())
}

fn sql_literal(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

fn sqlite_text_literal(text: &str) -> String {
    if text.is_empty() {
        return "''".to_owned();
    }
    let mut hex = String::with_capacity(text.len() * 2);
    for byte in text.as_bytes() {
        hex.push_str(&format!("{byte:02x}"));
    }
    format!("CAST(X'{hex}' AS TEXT)")
}

fn sqlite_value_literal(value: Option<&serde_json::Value>) -> Result<String> {
    match value {
        Some(serde_json::Value::String(text)) => Ok(sql_literal(text)),
        Some(serde_json::Value::Number(number)) => Ok(number.to_string()),
        None | Some(serde_json::Value::Null) => bail!("null primary key cannot be updated"),
        Some(other) => bail!("unsupported sqlite primary key value {other}"),
    }
}

fn run_sqlite(db: &Path, sql: &str) -> Result<String> {
    let mut child = Command::new("sqlite3")
        .arg("-bail")
        .arg(db)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .with_context(|| format!("running sqlite3 on {}", db.display()))?;
    {
        use std::io::Write;
        let mut stdin = child.stdin.take().context("sqlite3 stdin")?;
        stdin.write_all(sql.as_bytes())?;
    }
    let output = child.wait_with_output()?;
    if !output.status.success() {
        bail!(
            "sqlite3 failed on {}: {}",
            db.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn query_sqlite_json(db: &Path, sql: &str) -> Result<Vec<serde_json::Value>> {
    let child = Command::new("sqlite3")
        .args(["-json", "-bail"])
        .arg(db)
        .arg(sql)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .with_context(|| format!("running sqlite3 -json on {}", db.display()))?;
    if !child.status.success() {
        bail!(
            "sqlite3 query failed on {}: {}",
            db.display(),
            String::from_utf8_lossy(&child.stderr).trim()
        );
    }
    let text = String::from_utf8_lossy(&child.stdout);
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let value: serde_json::Value = serde_json::from_str(trimmed).with_context(|| {
        format!(
            "parsing sqlite3 JSON output: {}",
            &trimmed[..trimmed.len().min(200)]
        )
    })?;
    Ok(match value {
        serde_json::Value::Array(rows) => rows,
        other => vec![other],
    })
}

fn detect_sqlite_schema(db: &Path) -> Result<ServerSchema> {
    let rows = query_sqlite_json(
        db,
        "SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name;",
    )?;
    let tables: BTreeSet<String> = rows
        .into_iter()
        .filter_map(|row| {
            row.get("name")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
        })
        .collect();
    if tables.contains("endl_characters") {
        Ok(ServerSchema::EoVerity)
    } else if tables.contains("character_inventory")
        || tables.contains("character_quest_progress")
        || tables.contains("character_spells")
    {
        Ok(ServerSchema::Reoserv)
    } else if tables.contains("characters") {
        Ok(ServerSchema::Eoserv)
    } else {
        bail!(
            "{} is not a recognized eo-verity, EOSERV/etheos or REOSERV SQLite database",
            db.display()
        )
    }
}

fn json_string_field(row: &serde_json::Value, key: &str) -> String {
    match row.get(key) {
        Some(serde_json::Value::String(text)) => text.clone(),
        Some(serde_json::Value::Number(number)) => number.to_string(),
        _ => String::new(),
    }
}

fn json_int_field(row: &serde_json::Value, key: &str) -> Option<i64> {
    match row.get(key) {
        Some(serde_json::Value::Number(number)) => number.as_i64(),
        Some(serde_json::Value::String(text)) => text.parse().ok(),
        _ => None,
    }
}

fn where_pk(pk: &[&str], row: &serde_json::Value) -> Result<String> {
    let mut parts = Vec::with_capacity(pk.len());
    for col in pk {
        let literal = sqlite_value_literal(row.get(*col))?;
        parts.push(format!("\"{col}\" = {literal}"));
    }
    Ok(parts.join(" AND "))
}

fn requires_table(tables: &BTreeSet<String>, table: &str) -> bool {
    tables.contains(table)
}

fn migrate_db(db: &Path, mapping_path: &Path) -> Result<()> {
    if !db.is_file() {
        bail!("database {} does not exist", db.display());
    }
    let mapping_text = std::fs::read_to_string(mapping_path)
        .with_context(|| format!("reading mapping {}", mapping_path.display()))?;
    let mapping: IdMapping = serde_json::from_str(&mapping_text)
        .with_context(|| format!("parsing mapping {}", mapping_path.display()))?;
    if mapping.is_empty() {
        println!("mapping has no id changes; nothing to migrate");
        return Ok(());
    }
    if !sqlite3_available() {
        bail!(
            "sqlite3 binary is not on PATH; install sqlite3 or apply the generated SQL script instead"
        );
    }
    let schema = detect_sqlite_schema(db)?;
    let migration_id = migrate::migration_id(&mapping);
    run_sqlite(
        db,
        "CREATE TABLE IF NOT EXISTS eostudio_migrations (id TEXT NOT NULL PRIMARY KEY);\n",
    )?;
    let marker = query_sqlite_json(
        db,
        &format!(
            "SELECT COUNT(*) AS n FROM eostudio_migrations WHERE id = {};",
            sql_literal(&migration_id)
        ),
    )?;
    let already = marker
        .first()
        .and_then(|row| json_int_field(row, "n"))
        .unwrap_or(0);
    if already > 0 {
        println!(
            "migration {migration_id} already applied to {} (schema {schema})",
            db.display()
        );
        return Ok(());
    }

    let table_rows = query_sqlite_json(
        db,
        "SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name;",
    )?;
    let tables: BTreeSet<String> = table_rows
        .into_iter()
        .filter_map(|row| {
            row.get("name")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
        })
        .collect();

    let scalar_specs = migrate::scalar_columns(schema);
    let packed_specs = migrate::packed_columns(schema);
    let npc_kills = migrate::npc_kills_column(schema);
    let mut statements: Vec<String> = Vec::new();
    let mut changed_cells = 0usize;

    // Scalar integer columns.
    let mut scalar_tables: BTreeSet<&str> = BTreeSet::new();
    for spec in &scalar_specs {
        if mapping.table(spec.map_table).is_some() && requires_table(&tables, spec.table) {
            scalar_tables.insert(spec.table);
        }
    }
    for table in scalar_tables {
        let specs: Vec<_> = scalar_specs
            .iter()
            .filter(|spec| spec.table == table && mapping.table(spec.map_table).is_some())
            .collect();
        let mut cols: Vec<&str> = specs.iter().map(|spec| spec.column).collect();
        cols.sort();
        cols.dedup();
        let select_cols = ["\"rowid\" AS \"__eostudio_rowid__\""]
            .into_iter()
            .map(str::to_owned)
            .chain(cols.iter().map(|col| format!("\"{col}\"")))
            .collect::<Vec<_>>()
            .join(", ");
        let rows = query_sqlite_json(db, &format!("SELECT {select_cols} FROM \"{table}\";"))?;
        for row in &rows {
            let rowid = sqlite_value_literal(row.get("__eostudio_rowid__"))?;
            for spec in &specs {
                let Some(map) = mapping.table(spec.map_table) else {
                    continue;
                };
                let Some(old) = json_int_field(row, spec.column) else {
                    continue;
                };
                let new = migrate::apply_int_mapping(old, map);
                if new != old {
                    statements.push(format!(
                        "UPDATE \"{}\" SET \"{}\" = {} WHERE rowid = {};",
                        table, spec.column, new, rowid
                    ));
                    changed_cells += 1;
                }
            }
        }
    }

    // Packed text columns.
    for spec in &packed_specs {
        if !requires_table(&tables, spec.table) {
            continue;
        }
        let Some(map) = mapping.table(spec.map_table) else {
            continue;
        };
        let mut cols: Vec<&str> = spec.pk.to_vec();
        cols.extend(spec.source_cols.iter().copied());
        cols.sort();
        cols.dedup();
        let select_cols = ["\"rowid\" AS \"__eostudio_rowid__\""]
            .into_iter()
            .map(str::to_owned)
            .chain(spec.pk.iter().map(|col| format!("\"{col}\"")))
            .chain(spec.source_cols.iter().map(|col| format!("\"{col}\"")))
            .collect::<Vec<_>>()
            .join(", ");
        let rows = query_sqlite_json(
            db,
            &format!("SELECT {select_cols} FROM \"{}\";", spec.table),
        )?;
        for row in &rows {
            let mut joined = String::new();
            for col in spec.source_cols {
                joined.push_str(&json_string_field(row, col));
            }
            if joined.is_empty() {
                continue;
            }
            let rewritten = migrate::rewrite_packed(&joined, spec.delimiter, spec.transform, map);
            if rewritten == joined {
                continue;
            }
            let assignments = if spec.target_cols.len() == 1 {
                format!(
                    "\"{}\" = {}",
                    spec.target_cols[0],
                    sqlite_text_literal(&rewritten)
                )
            } else {
                let (first, second) = migrate::split_255(&rewritten);
                format!(
                    "\"{}\" = {}, \"{}\" = {}",
                    spec.target_cols[0],
                    sqlite_text_literal(&first),
                    spec.target_cols[1],
                    sqlite_text_literal(&second)
                )
            };
            let pk = where_pk(spec.pk, row)?;
            statements.push(format!(
                "UPDATE \"{}\" SET {assignments} WHERE {pk};",
                spec.table
            ));
            changed_cells += 1;
        }
    }

    // REOSERV npc_kills JSON object keys (NPC ids).
    if let Some(spec) = npc_kills
        && requires_table(&tables, spec.table)
        && let Some(map) = mapping.table("npcs")
    {
        let select_cols = spec
            .pk
            .iter()
            .chain(std::iter::once(&spec.column))
            .map(|col| format!("\"{col}\""))
            .collect::<Vec<_>>()
            .join(", ");
        let rows = query_sqlite_json(
            db,
            &format!(
                "SELECT \"rowid\" AS \"__eostudio_rowid__\", {select_cols} FROM \"{}\";",
                spec.table
            ),
        )?;
        for row in &rows {
            let rowid = sqlite_value_literal(row.get("__eostudio_rowid__"))?;
            let old = json_string_field(row, spec.column);
            if old.is_empty() {
                continue;
            }
            let rewritten = migrate::rewrite_npc_kills(&old, map);
            if rewritten == old {
                continue;
            }
            statements.push(format!(
                "UPDATE \"{}\" SET \"{}\" = {} WHERE rowid = {};",
                spec.table,
                spec.column,
                sqlite_text_literal(&rewritten),
                rowid
            ));
            changed_cells += 1;
        }
    }

    let mut script = String::from("BEGIN;\n");
    for statement in &statements {
        script.push_str(statement);
        script.push('\n');
    }
    script.push_str(&format!(
        "INSERT OR IGNORE INTO eostudio_migrations (id) VALUES ({});\nCOMMIT;\n",
        sql_literal(&migration_id)
    ));
    run_sqlite(db, &script)?;
    println!(
        "rewrote {changed_cells} cell(s) in {} (schema {schema}, migration {migration_id})",
        db.display()
    );
    Ok(())
}

fn schema_update(project_dir: &Path, preset_option: Option<&str>, dry_run: bool) -> Result<()> {
    let root = project_dir.to_string_lossy().into_owned();
    let mut project = Project::load(&NativeFs, &root)
        .with_context(|| format!("loading project {}", project_dir.display()))?;
    let preset = preset_option
        .map(str::to_owned)
        .unwrap_or_else(|| project.manifest.preset.clone());
    let plan = eostudio_core::schema_update::plan(&project, &preset)
        .map_err(|error| anyhow::anyhow!(error))?;
    if plan.is_empty() {
        println!(
            "schemas in {} are up to date with preset {preset}",
            project_dir.display()
        );
        return Ok(());
    }
    for (table, entries) in plan.grouped() {
        println!("schema/{table}.toml ({table}):");
        for (_, item) in entries {
            println!(
                "  [{}] {}: {}",
                if item.additive { "x" } else { " " },
                item.category,
                item.description
            );
            if let Some(warning) = &item.warning {
                println!("      {warning}");
            }
        }
    }
    let selected = plan.default_selection();
    let checked = selected.iter().filter(|checked| **checked).count();
    let unchecked = selected.len().saturating_sub(checked);
    if dry_run {
        println!(
            "dry run: {checked} additive change(s) selected, {unchecked} unchecked warning(s); project not modified"
        );
        return Ok(());
    }
    let mut refs = RefIndex::build(&project);
    let commands =
        eostudio_core::schema_update::apply_plan(&mut project, &mut refs, &plan, &selected)
            .map_err(|error| anyhow::anyhow!(error))?;
    project
        .save(&NativeFs, &root)
        .with_context(|| format!("saving project {}", project_dir.display()))?;
    println!(
        "applied {} schema command(s) across {} table(s) ({} additive change(s) applied, {} unchecked change(s) skipped)",
        commands.len(),
        plan.grouped().len(),
        checked,
        unchecked
    );
    Ok(())
}

fn validate_project(project_dir: &Path, json: bool) -> Result<()> {
    let root = project_dir.to_string_lossy().into_owned();
    let project = Project::load(&NativeFs, &root)
        .with_context(|| format!("loading project {}", project_dir.display()))?;
    let refs = RefIndex::build(&project);
    let mut problems = validate::validate(&project, &refs);
    problems.extend(validate::validate_client_drawing_pictures(
        &project,
        |file, id| {
            project
                .gfx_load_image(&NativeFs, &root, file, id)
                .ok()
                .map(|image| (image.width, image.height))
        },
    ));
    validate::sort_problems(&mut problems);

    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&problems).context("serializing validation problems")?
        );
    } else {
        for (severity, heading) in [
            (Severity::Error, "Errors"),
            (Severity::Warning, "Warnings"),
            (Severity::Info, "Info"),
        ] {
            let mut grouped: BTreeMap<&'static str, Vec<&Problem>> = BTreeMap::new();
            for problem in problems
                .iter()
                .filter(|problem| problem.severity == severity)
            {
                grouped.entry(problem.code).or_default().push(problem);
            }
            if grouped.is_empty() {
                continue;
            }
            println!("{heading}:");
            for (code, list) in grouped {
                println!("  {code} ({}):", list.len());
                for problem in list {
                    println!("    {}: {}", problem.location, problem.message);
                }
            }
        }
        let errors = problems
            .iter()
            .filter(|problem| problem.severity == Severity::Error)
            .count();
        let warnings = problems
            .iter()
            .filter(|problem| problem.severity == Severity::Warning)
            .count();
        let info = problems
            .iter()
            .filter(|problem| problem.severity == Severity::Info)
            .count();
        println!(
            "summary: {errors} error{}, {warnings} warning{}, {info} info",
            if errors == 1 { "" } else { "s" },
            if warnings == 1 { "" } else { "s" },
        );
    }

    if problems
        .iter()
        .any(|problem| problem.severity == Severity::Error)
    {
        std::process::exit(1);
    }
    Ok(())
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
        let root_text = root.to_string_lossy();
        for path in entries {
            let path_text = path.to_string_lossy();
            if matches!(
                <NativeFs as eostudio_core::project::Fs>::link_status(
                    &NativeFs, &root_text, &path_text
                ),
                Ok(eostudio_core::project::LinkStatus::Outside)
            ) {
                continue;
            }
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
    let total_entities: usize = report
        .maps
        .iter()
        .filter_map(|file| file.map.as_ref())
        .map(|map| map.entities.iter().map(|(_, count)| count).sum::<usize>())
        .sum();
    let total_grid_rows: usize = report
        .maps
        .iter()
        .filter_map(|file| file.map.as_ref())
        .map(|map| map.grid_rows)
        .sum();
    println!(
        "Numeric maps parsed: {parsed}; byte-identical: {identical}; differing: {differing}; parse errors: {parse_errors}; \
         non-numeric maps: {}. Totals: {total_entities} entity records across schema layers, {total_grid_rows} grid rows.",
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
            "| Map | Width x Height | Entities | Bytes | Byte-identical | First diff / cause |"
        );
        println!("|---|---|---|---:|---|---|");
        for file in bad {
            let (size, entities) = match &file.map {
                Some(map) => (
                    format!("{} x {}", map.width, map.height),
                    map.entities
                        .iter()
                        .map(|(label, count)| format!("{label}: {count}"))
                        .collect::<Vec<_>>()
                        .join(", "),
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
