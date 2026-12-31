//! Deep (EoPub `serv_*.epf`) map import and export.
//!
//! Deep uses the same EMF container as Vanilla and EOSERV; the loader is
//! `../reoserv/src/world/load_maps.rs:26-101`: it globs `data/maps/*.emf`,
//! takes the file name before the first `.` when every character is an
//! ASCII digit as the map id, and deserialises the full file with eolib's
//! `Emf` (`eo-protocol/xml/map/protocol.xml:162-...`). `reload_map.rs:27`
//! writes/reloads the canonical `data/maps/{:0>5}.emf` name. The schema EMF
//! layout holds every field, so import/export shares the EOSERV map code.

use eostudio_core::project::Project;

use crate::eoserv::maps as shared;

use super::DeepError;

/// Classifies a Deep map path exactly as the EoPub loader does.
pub fn classify_path(path: &str) -> Option<u32> {
    classify_path_lower(&crate::paths::lower_path(path))
}

pub(crate) fn classify_path_lower(lower: &str) -> Option<u32> {
    let rest = lower.strip_prefix("maps/")?;
    if rest.contains('/') || !rest.ends_with(".emf") {
        return None;
    }
    let head = rest.split('.').next()?;
    if head.is_empty() || !head.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let id = head.parse::<i32>().ok()?;
    u32::try_from(id).ok()
}

pub(crate) fn import(
    entries: &[(String, u32, Vec<u8>)],
    project: &mut Project,
    warnings: &mut Vec<String>,
    policy: crate::ConflictPolicy,
    conflicts: &mut crate::ConflictCounts,
) -> Result<usize, DeepError> {
    shared::import(entries, project, warnings, policy, conflicts).map_err(super::map_eoserv_error)
}

pub(crate) fn export(
    project: &Project,
    losses: &mut crate::loss::LossReport,
) -> Result<Vec<(String, Vec<u8>)>, DeepError> {
    shared::export(project, losses).map_err(super::map_eoserv_error)
}
