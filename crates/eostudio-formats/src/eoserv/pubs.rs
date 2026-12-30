//! EOSERV/etheos public tables (`pub/dat001.eif`, ...): single-file public
//! tables with the Vanilla record layouts.
//!
//! The old hard-coded four-table list is gone: a table is an EOSERV pub when
//! its schema layout belongs to the `eoserv` build. Built-in layouts keep
//! their historical `pub/` files; custom tables use their own `file` paths.
//!
//! Citations:
//! - eo-verity `docs/server/EOSERV_IMPORT.md` §4.1-4.2: EIF/ENF/ESF/ECF
//!   records are byte-for-byte the original layouts; EOSERV keeps one file
//!   per kind (`../etheos/config/files.ini:9-12`,
//!   `../etheos/src/eoserv_config.cpp:71-74`).
//! - `../etheos/src/eodata.cpp:25-130, 151-218, 239-329, 344-405`: the reader
//!   and its trailing `eof` record pop.
//! - The record codec and header checksum reuse are the same as
//!   `crate::vanilla` (DESIGN.md §4.6).

use eostudio_core::project::Project;
use eostudio_core::schema::{BuildKind, FileMap, FileMatch};

use crate::ConflictPolicy;
use crate::loss::LossReport;
use crate::vanilla::{self, VanillaFile};

use super::{EoservError, EoservFile, EoservImportReport};

/// Classifies `path` as an EOSERV pub file of `project`.
pub(crate) fn classify_path(project: &Project, path: &str) -> Option<FileMatch> {
    FileMap::for_project(project).classify_for_build(path, BuildKind::Eoserv)
}

/// Whether `path` is one of the built-in EOSERV pub files (no project open).
pub fn recognizes_data(path: &str) -> bool {
    FileMap::for_preset(eostudio_core::schema::presets::DEFAULT_PRESET)
        .classify_for_build(path, BuildKind::Eoserv)
        .is_some()
}

/// Whether `path` is an EOSERV pub file of `project`.
pub fn recognizes_data_in(project: &Project, path: &str) -> bool {
    classify_path(project, path).is_some()
}

fn map_error(error: vanilla::VanillaError) -> EoservError {
    match error {
        vanilla::VanillaError::Codec { path, source } => EoservError::Codec { path, source },
        vanilla::VanillaError::Ref { path, source } => EoservError::Ref { path, source },
        vanilla::VanillaError::Emf { path, source } => EoservError::Emf {
            path,
            source: source.into(),
        },
        vanilla::VanillaError::Invalid { path, message } => EoservError::Invalid { path, message },
        vanilla::VanillaError::MissingSchema { table } => EoservError::MissingSchema { table },
        vanilla::VanillaError::MissingName { table } => EoservError::MissingSchema { table },
        vanilla::VanillaError::DuplicateId { table, id } => EoservError::Invalid {
            path: table,
            message: format!("duplicate id {id}"),
        },
    }
}

/// Imports EOSERV pub files into the project, using the `eoserv` build.
pub(crate) fn import(
    files: &[EoservFile],
    project: &mut Project,
    report: &mut EoservImportReport,
    policy: ConflictPolicy,
) -> Result<(), EoservError> {
    import_for_build(files, project, report, policy, BuildKind::Eoserv)
}

/// Imports pub files belonging to `build` (EOSERV's own pubs or Deep's
/// vanilla-layout client pubs).
pub(crate) fn import_for_build(
    files: &[EoservFile],
    project: &mut Project,
    report: &mut EoservImportReport,
    policy: ConflictPolicy,
    build: BuildKind,
) -> Result<(), EoservError> {
    if files.is_empty() {
        return Ok(());
    }
    let vanilla_files: Vec<VanillaFile> = files
        .iter()
        .map(|file| VanillaFile {
            path: file.path.clone(),
            bytes: file.bytes.clone(),
        })
        .collect();
    let imported =
        vanilla::import_pubs_with_policy_mode(&vanilla_files, project, policy, false, build)
            .map_err(map_error)?;
    for (table, count) in imported.counts {
        report.counts.insert(table, count);
    }
    report.warnings.extend(imported.warnings);
    report.passthrough.extend(imported.passthrough);
    report.conflicts.merge(imported.conflicts);
    report.link.merge_linked(&imported.link);
    Ok(())
}

/// Exports the EOSERV pub tables.
pub(crate) fn export(
    project: &mut Project,
    _ids: &super::ExportIds,
    losses: &mut LossReport,
) -> Result<Vec<EoservFile>, EoservError> {
    export_for_build(project, losses, BuildKind::Eoserv)
}

/// Exports the pub tables belonging to `build`.
pub(crate) fn export_for_build(
    project: &mut Project,
    losses: &mut LossReport,
    build: BuildKind,
) -> Result<Vec<EoservFile>, EoservError> {
    let exported = vanilla::export_pubs_for_build(project, build).map_err(map_error)?;
    losses.extend(exported.losses);
    Ok(exported
        .files
        .into_iter()
        .map(|file| EoservFile {
            path: file.path,
            bytes: file.bytes,
        })
        .collect())
}
