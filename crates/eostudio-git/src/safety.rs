//! Helpers that keep Git views and worktree changes inside the project folder.

use std::path::Path;

use eostudio_core::project::{NativeFs, path_is_outside};

/// Whether `path` or a link in its parent folders leads outside `root`.
pub fn path_is_outside_project(root: &Path, path: &Path) -> bool {
    let root_text = root.to_string_lossy();
    let path_text = path.to_string_lossy();
    path_is_outside(&NativeFs, &root_text, &path_text)
}

/// Reads a working-tree file for a diff, treating a link that leaves the
/// project as absent instead of following it.
pub fn read_worktree_file(root: &Path, relative: &str) -> std::io::Result<Option<Vec<u8>>> {
    let full = root.join(relative);
    if path_is_outside_project(root, &full) {
        return Ok(None);
    }
    match std::fs::read(&full) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}
