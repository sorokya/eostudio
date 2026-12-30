//! Build engine: runs one named export target, applies its id policy, writes
//! output through the project `Fs`, and produces loss reports, a validation
//! summary and player-data id migrations (DESIGN.md D14, §4.3, §6.9, M11).

use std::collections::BTreeSet;
use std::fmt;

use eostudio_core::idlock::{IdMapping, IdPolicy};
use eostudio_core::index::RefIndex;
use eostudio_core::keys::Key;
use eostudio_core::project::{
    Fs, FsError, OutputError, OutputFile, Project, ProjectError, Target, TargetFormat,
    write_output_files,
};
use eostudio_core::validate::{self, Problem, Severity};
use thiserror::Error;

use crate::client::{self, ClientError};
use crate::deep::{self, DeepError};
use crate::eoserv::{self, EoservError};
use crate::loss::LossReport;
use crate::migrate::{self, MigrationScript};
use crate::reoserv::{self, ReoservError};
use crate::vanilla::{self, VanillaError};

/// Relative path of the mapping JSON written beside migration scripts.
pub const ID_MAPPING_FILE: &str = "migrations/id-mapping.json";

/// Validation counts and full findings for a build.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ValidationSummary {
    pub errors: usize,
    pub warnings: usize,
    pub info: usize,
    pub problems: Vec<Problem>,
}

impl ValidationSummary {
    pub fn from_problems(problems: Vec<Problem>) -> Self {
        let mut summary = Self {
            problems,
            ..Self::default()
        };
        for problem in &summary.problems {
            match problem.severity {
                Severity::Error => summary.errors += 1,
                Severity::Warning => summary.warnings += 1,
                Severity::Info => summary.info += 1,
            }
        }
        summary
    }

    pub fn has_errors(&self) -> bool {
        self.errors > 0
    }
}

impl fmt::Display for ValidationSummary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} error(s), {} warning(s), {} info",
            self.errors, self.warnings, self.info
        )?;
        for problem in self
            .problems
            .iter()
            .filter(|problem| problem.severity == Severity::Error)
        {
            write!(f, "\n  [error] {}: {}", problem.location, problem.message)?;
        }
        Ok(())
    }
}

/// One file written by a build, with its path relative to the output folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildFile {
    pub path: String,
    pub bytes: Vec<u8>,
}

/// Options for one build. Output and project saves go through `fs`.
pub struct BuildOptions<'a> {
    pub fs: &'a dyn Fs,
    /// Root path of the project (the same root passed to `Project::load/save`).
    pub project_root: &'a str,
    /// Export even when validation reports errors.
    pub allow_errors: bool,
    /// Explicitly renumber ids densely, like the `compact` policy.
    pub renumber: bool,
}

impl<'a> BuildOptions<'a> {
    pub fn new(fs: &'a dyn Fs, project_root: &'a str) -> Self {
        Self {
            fs,
            project_root,
            allow_errors: false,
            renumber: false,
        }
    }
}

/// Result of a successful build.
#[derive(Debug, Clone)]
pub struct BuildResult {
    pub format: TargetFormat,
    pub output_dir: String,
    /// Exported files plus migration scripts / mapping JSON, relative to the
    /// output folder, in canonical path order.
    pub files: Vec<BuildFile>,
    /// How many files were new or had different bytes from what was on disk.
    pub changed_files: usize,
    pub losses: LossReport,
    pub validation: ValidationSummary,
    pub migrations: Vec<MigrationScript>,
    pub id_mapping: IdMapping,
    pub notes: Vec<String>,
}

#[derive(Debug, Error)]
pub enum BuildError {
    #[error("{0}")]
    Fs(#[from] FsError),
    #[error("build blocked: {0}")]
    Validation(ValidationSummary),
    #[error("build blocked: {}", .0.join("; "))]
    BrokenFiles(Vec<String>),
    #[error("vanilla export failed: {0}")]
    Vanilla(#[from] Box<VanillaError>),
    #[error("client export failed: {0}")]
    Client(#[from] Box<ClientError>),
    #[error("EOSERV export failed: {0}")]
    Eoserv(#[from] Box<EoservError>),
    #[error("Deep export failed: {0}")]
    Deep(#[from] Box<DeepError>),
    #[error("REOSERV export failed: {0}")]
    Reoserv(#[from] Box<ReoservError>),
    #[error("saving project after build failed: {0}")]
    Project(#[from] Box<ProjectError>),
    #[error("{0}")]
    Output(#[from] OutputError),
}

fn trim_trailing_separators(path: &str) -> &str {
    let bytes = path.as_bytes();
    let mut end = path.len();
    while end > 0 && matches!(bytes[end - 1], b'/' | b'\\') {
        if end == 1 {
            break;
        }
        if end == 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
            break;
        }
        end -= 1;
    }
    &path[..end]
}

fn join_path(base: &str, relative: &str) -> String {
    let base = trim_trailing_separators(base);
    let relative = relative.trim_start_matches(['/', '\\']);
    if base.is_empty() {
        relative.to_owned()
    } else if relative.is_empty() {
        base.to_owned()
    } else {
        format!("{base}/{relative}")
    }
}

fn is_absolute(path: &str) -> bool {
    path.starts_with('/')
        || path.starts_with(r"\\")
        || (path.len() >= 2
            && path.as_bytes()[0].is_ascii_alphabetic()
            && path.as_bytes()[1] == b':'
            && (path.len() == 2 || path.as_bytes()[2] == b'\\' || path.as_bytes()[2] == b'/'))
}

fn resolve_output_dir(project_root: &str, output: &str) -> String {
    let output = trim_trailing_separators(output.trim());
    if is_absolute(output) {
        output.to_owned()
    } else {
        join_path(project_root, output)
    }
}

/// Apply the compact policy to every id-locked project table, maps and quests.
fn assign_compact(project: &mut Project) {
    let mut tables: Vec<String> = project
        .schemas
        .values()
        .filter(|schema| schema.attach_to.is_none() && schema.table != "maps")
        .map(|schema| schema.table.clone())
        .collect();
    tables.sort();
    for table in tables {
        let keys: Vec<Key> = project
            .tables
            .get(&table)
            .map(|records| records.keys().cloned().collect())
            .unwrap_or_default();
        project
            .lock
            .assign_with_policy(&table, &keys, IdPolicy::Compact);
    }
    let map_keys: Vec<Key> = project.map_documents.keys().cloned().collect();
    project
        .lock
        .assign_with_policy("maps", &map_keys, IdPolicy::Compact);
    let quest_keys: Vec<Key> = project.quests.keys().cloned().collect();
    project
        .lock
        .assign_with_policy("quests", &quest_keys, IdPolicy::Compact);
    project.mark_lock_dirty();
}

/// Run `target`, writing its exported files (and any generated migration SQL
/// and mapping JSON) to the target output folder through `options.fs`.
///
/// Validation errors block the build unless `options.allow_errors` is set.
/// On success the project's updated id lock and manifest metadata are saved to
/// `options.project_root` so the new mapping becomes the committed lock.
pub fn run(
    project: &mut Project,
    target: &Target,
    options: &BuildOptions<'_>,
) -> Result<BuildResult, BuildError> {
    let result = run_export(project, target, options)?;
    // The new lock and manifest hashes are the next build's previous mapping.
    project
        .save(options.fs, options.project_root)
        .map_err(Box::new)?;
    Ok(result)
}

/// Runs `target` and writes only its output files, leaving the project's own
/// files untouched. The caller merges the project's id-lock/manifest changes
/// back into the live project itself (used by the app's background builds so
/// they never overwrite edits saved while the build ran).
pub fn run_export(
    project: &mut Project,
    target: &Target,
    options: &BuildOptions<'_>,
) -> Result<BuildResult, BuildError> {
    let broken = project.broken_files_needed_for(target.format);
    if !broken.is_empty() {
        return Err(BuildError::BrokenFiles(
            broken
                .iter()
                .map(|file| format!("{}: {}", file.path, file.reason()))
                .collect(),
        ));
    }
    let refs = RefIndex::build(project);
    let mut problems = validate::validate(project, &refs);
    // Broken files that this target does not need must not block it through
    // their Problems rows (for example a broken graphics folder when building
    // a server target).
    let needed_paths: BTreeSet<String> = broken.iter().map(|file| file.path.clone()).collect();
    if !project.broken_files.is_empty() {
        let broken_gfx = project
            .broken_files
            .keys()
            .any(|path| path.starts_with("gfx/"));
        let ignore_missing_graphics = broken_gfx && target.format != TargetFormat::Client;
        problems.retain(|problem| {
            if ignore_missing_graphics && problem.code == validate::MISSING_GRAPHIC {
                return false;
            }
            if !matches!(
                problem.code,
                validate::BROKEN_FILE | validate::MERGE_CONFLICT
            ) {
                return true;
            }
            let validate::Location::File { path } = &problem.location else {
                return true;
            };
            let base = path
                .rsplit_once(':')
                .filter(|(_, line)| line.chars().all(|ch| ch.is_ascii_digit()))
                .map_or(path.as_str(), |(file, _)| file);
            !project.broken_files.contains_key(base) || needed_paths.contains(base)
        });
    }
    let validation = ValidationSummary::from_problems(problems);
    if validation.has_errors() && !options.allow_errors {
        return Err(BuildError::Validation(validation));
    }

    let previous_lock = project.lock.clone();
    let policy = if options.renumber {
        IdPolicy::Compact
    } else {
        target.id_policy
    };
    if policy == IdPolicy::Compact {
        assign_compact(project);
    }

    let mut files: Vec<BuildFile> = Vec::new();
    let losses: LossReport;
    match target.format {
        TargetFormat::Vanilla => {
            let export = vanilla::export_with_losses(project).map_err(Box::new)?;
            losses = export.losses;
            files.extend(export.files.into_iter().map(|file| BuildFile {
                path: file.path,
                bytes: file.bytes,
            }));
        }
        TargetFormat::Client => {
            let exported =
                client::export(project, options.fs, options.project_root).map_err(Box::new)?;
            losses =
                vanilla::missing_file_losses(project, eostudio_core::schema::BuildKind::Client);
            files.extend(exported.into_iter().map(|file| BuildFile {
                path: file.path,
                bytes: file.bytes,
            }));
        }
        TargetFormat::Eoserv => {
            let export = eoserv::export(project).map_err(Box::new)?;
            losses = export.losses;
            files.extend(export.files.into_iter().map(|file| BuildFile {
                path: file.path,
                bytes: file.bytes,
            }));
        }
        TargetFormat::Deep => {
            let export = deep::export(project).map_err(Box::new)?;
            losses = export.losses;
            files.extend(export.files.into_iter().map(|file| BuildFile {
                path: file.path,
                bytes: file.bytes,
            }));
        }
        TargetFormat::Reoserv => {
            let export = reoserv::export(project).map_err(Box::new)?;
            losses = export.losses;
            files.extend(export.files.into_iter().map(|file| BuildFile {
                path: file.path,
                bytes: file.bytes,
            }));
        }
    }

    let id_mapping = IdMapping::between(&previous_lock, &project.lock);
    let mut migrations: Vec<MigrationScript> = Vec::new();
    let mut notes: Vec<String> = Vec::new();
    if !id_mapping.is_empty() {
        let mapping_bytes = format!("{}\n", migrate::mapping_json(&id_mapping)).into_bytes();
        files.push(BuildFile {
            path: ID_MAPPING_FILE.to_owned(),
            bytes: mapping_bytes,
        });
        match target.server_schema {
            None => {
                notes.push(
                    "ids changed but the target has no server_schema; no SQL migrations were generated"
                        .to_owned(),
                );
            }
            Some(schema) => {
                for engine in &target.engines {
                    if let Some(script) = migrate::generate(schema, *engine, &id_mapping) {
                        for note in &script.notes {
                            if !notes.contains(note) {
                                notes.push(note.clone());
                            }
                        }
                        files.push(BuildFile {
                            path: script.path.clone(),
                            bytes: script.sql.clone().into_bytes(),
                        });
                        migrations.push(script);
                    }
                }
                if target.engines.is_empty() {
                    notes.push("ids changed but the target lists no migration engines".to_owned());
                }
            }
        }
    }

    files.sort_by(|left, right| left.path.cmp(&right.path));

    let output_dir = resolve_output_dir(options.project_root, &target.output);
    let scope = match target.format {
        TargetFormat::Vanilla => "server",
        TargetFormat::Client => "client",
        TargetFormat::Eoserv => "eoserv",
        TargetFormat::Deep => "deep",
        TargetFormat::Reoserv => "reoserv",
    };
    let sources: Vec<Option<String>> = files
        .iter()
        .map(|file| {
            let key = format!("{scope}/{}", file.path);
            project
                .passthrough
                .contains_key(&key)
                .then(|| format!("passthrough/{key}"))
        })
        .collect();
    let outputs: Vec<OutputFile<'_>> = files
        .iter()
        .zip(&sources)
        .map(|(file, source)| OutputFile {
            path: &file.path,
            bytes: &file.bytes,
            source: source.as_deref(),
        })
        .collect();
    let changed_files = write_output_files(options.fs, &output_dir, &outputs)?;

    Ok(BuildResult {
        format: target.format,
        output_dir,
        files,
        changed_files,
        losses,
        validation,
        migrations,
        id_mapping,
        notes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_output_paths_keep_unc_absolute_and_trim_trailing_separators() {
        assert_eq!(resolve_output_dir("proj", "build/out/"), "proj/build/out");
        assert_eq!(resolve_output_dir("proj", r"D:\out\"), r"D:\out");
        assert_eq!(
            resolve_output_dir("proj", r"\\server\share\out\"),
            r"\\server\share\out"
        );
        assert_eq!(
            join_path(r"D:\out\", "pub/dat001.eif"),
            r"D:\out/pub/dat001.eif"
        );
        assert_eq!(resolve_output_dir("proj", r"C:\"), r"C:\");
    }
}
