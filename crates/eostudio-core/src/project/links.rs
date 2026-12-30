//! Helpers for links in a project that lead outside the project folder.

use super::fs::{Fs, FsError, LinkStatus};

/// Plain message used when a project link leads outside the project folder.
pub const OUTSIDE_LINK_MESSAGE: &str = "leads outside the project and was not read";

/// Whether `path` itself is a link that leads outside `root`.
pub fn link_is_outside(fs: &dyn Fs, root: &str, path: &str) -> bool {
    matches!(fs.link_status(root, path), Ok(LinkStatus::Outside))
}

/// Whether `path` or any link in its parent folders leads outside `root`.
pub fn path_is_outside(fs: &dyn Fs, root: &str, path: &str) -> bool {
    fs.path_outside_root(root, path).unwrap_or(true)
}

/// Reads a project file through `fs`, refusing links that lead outside the
/// project folder without reading them.
pub fn read_project_file(fs: &dyn Fs, root: &str, path: &str) -> Result<Vec<u8>, FsError> {
    if link_is_outside(fs, root, path) {
        return Err(FsError::other(path, OUTSIDE_LINK_MESSAGE));
    }
    fs.read(path)
}

/// Checks a project file before reading it through `fs` when the caller wants
/// a specific handler for an outside link.
pub fn outside_link_error(path: &str) -> FsError {
    FsError::other(path, OUTSIDE_LINK_MESSAGE)
}
