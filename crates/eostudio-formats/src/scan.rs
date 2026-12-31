//! Path-only checks shared by the command line and the Import dialog to decide
//! whether a file is one EO Studio parses into the project.
//!
//! Unknown files are skipped before they are read, so these checks use only the
//! file's relative path (and the open project's schemas when there is one).

use eostudio_core::project::Project;

use crate::{client, deep, eoserv, reoserv, vanilla};

/// Whether any reader of EO Studio tries to parse `path` (forward-slash
/// relative path). `setup.ini` is handled separately as a known skipped file.
pub fn recognizes_data(path: &str, project: Option<&Project>) -> bool {
    let candidates = path_candidates(path);
    candidates.into_iter().any(|candidate| {
        let candidate = candidate.as_str();
        match project {
            Some(project) => {
                vanilla::recognizes_data_in(project, candidate)
                    || client::recognizes_data_in(project, candidate)
                    || eoserv::recognizes_data_in(project, candidate)
                    || deep::recognizes_data_in(project, candidate)
                    || reoserv::recognizes_data_in(project, candidate)
            }
            None => {
                vanilla::recognizes_data(candidate)
                    || client::recognizes_data(candidate)
                    || eoserv::recognizes_data(candidate)
                    || deep::recognizes_data(candidate)
                    || reoserv::recognizes_data(candidate)
            }
        }
    })
}

fn path_candidates(path: &str) -> Vec<String> {
    let normalized = path.replace('\\', "/");
    let lower = normalized.to_ascii_lowercase();
    let mut candidates = vec![normalized];
    if !lower.contains('/') {
        for prefix in ["pub/", "maps/", "quests/", "gfx/", "data/", "help/"] {
            candidates.push(format!("{prefix}{lower}"));
        }
    }
    candidates
}

/// Known files that are deliberately skipped (kept as a skipped row with a
/// reason rather than counted as unknown).
pub fn is_known_skipped(path: &str) -> bool {
    let name = path
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(path)
        .to_ascii_lowercase();
    name == "setup.ini"
}
