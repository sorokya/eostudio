//! Deep (EoPub `serv_*.epf`) quest import and export.
//!
//! `../reoserv/src/utils/load_quests.rs:5-60` loads every
//! `data/quests/*.eqf`, takes the text before the first `.` as an `i32` id,
//! removes lines whose trimmed start is `//` and blank lines before parsing
//! with the `eoplus` EO+ parser (the stripped lines stay in the project's
//! source text). Export writes the EO+ `.eqf` file under the same
//! `quests/%05i.eqf` naming, translating original-dialect quests through the
//! shared EOSERV quest exporter and reporting translation losses.

use eostudio_core::project::Project;

use crate::eoserv::quests as shared;
use crate::loss::LossReport;

use super::DeepError;

/// Classifies a Deep quest path per the EoPub loader.
pub fn classify_path(path: &str) -> Option<u32> {
    shared::classify_deep_path(path)
}

pub(crate) fn classify_path_lower(lower: &str) -> Option<u32> {
    shared::classify_deep_path_lower(lower)
}

pub(crate) fn import(
    entries: &[(String, u32, Vec<u8>)],
    project: &mut Project,
    policy: crate::ConflictPolicy,
    conflicts: &mut crate::ConflictCounts,
) -> Result<usize, DeepError> {
    shared::import(entries, project, policy, conflicts).map_err(super::map_eoserv_error)
}

pub(crate) fn export(
    project: &Project,
    losses: &mut LossReport,
) -> Result<Vec<(String, Vec<u8>)>, DeepError> {
    shared::export(project, losses).map_err(super::map_eoserv_error)
}
