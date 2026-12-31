//! The filesystem abstraction used by project load/save (M1.7).
//!
//! Paths are slash-separated strings rooted at the project directory (or any
//! prefix the caller passes). The trait itself is wasm-clean: the native
//! implementation lives in [`super::native_fs`], and [`MemoryFs`] is an
//! in-memory implementation for tests.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use thiserror::Error;

/// One immediate child of a directory returned by [`Fs::list_dir`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirEntry {
    pub name: String,
    pub is_dir: bool,
    /// Whether the entry itself is a symbolic link or Windows junction.
    pub is_link: bool,
}

/// Metadata for one file or folder, used by import folder scanning.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileMetadata {
    pub is_file: bool,
    pub is_dir: bool,
    pub len: u64,
    /// Modification time in milliseconds since the Unix epoch, when known.
    pub modified_ms: Option<u64>,
}

/// Where a symbolic link or Windows junction points relative to a project.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkStatus {
    NotLink,
    Inside,
    Outside,
}

/// An error from an [`Fs`] operation.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum FsError {
    #[error("file not found: {path}")]
    NotFound { path: String },
    #[error("I/O error on {path}: {message}")]
    Other { path: String, message: String },
}

impl FsError {
    pub fn other(path: impl Into<String>, message: impl Into<String>) -> Self {
        Self::Other {
            path: path.into(),
            message: message.into(),
        }
    }

    pub fn not_found(path: impl Into<String>) -> Self {
        Self::NotFound { path: path.into() }
    }

    pub fn path(&self) -> &str {
        match self {
            Self::NotFound { path } | Self::Other { path, .. } => path,
        }
    }
}

/// Prefix of temporary files written next to a project file while it is being
/// replaced (crash-safe saving). Leftovers from a crash are removed at the next
/// project open and ignored by the watcher, Git and the importer.
pub const TEMP_FILE_PREFIX: &str = ".eostudio-tmp-";

/// Temporary save files younger than this are left alone at project open so
/// another open window writing the same project is never disturbed.
pub const STALE_TEMP_AGE: std::time::Duration = std::time::Duration::from_secs(600);

/// Whether a file name is one of the studio's temporary save files.
pub fn is_temp_file_name(name: &str) -> bool {
    name.starts_with(TEMP_FILE_PREFIX)
}

/// Whether any component of a path is a temporary save file.
pub fn is_temp_path(path: &str) -> bool {
    path.split(['/', '\\']).any(is_temp_file_name)
}

/// File operations needed to load and save a project.
///
/// Implementations used for real project files replace a file atomically
/// through a temporary file in the same folder (see `NativeFs`). `MemoryFs`
/// stores bytes directly for tests.
pub trait Fs: Send + Sync {
    fn read(&self, path: &str) -> Result<Vec<u8>, FsError>;
    fn write(&self, path: &str, bytes: &[u8]) -> Result<(), FsError>;
    /// Bulk write used for fresh imports and build output: implementations
    /// that can replace atomically without an expensive per-file sync may do
    /// so. The default keeps the same guarantee as [`Fs::write`].
    fn write_bulk(&self, path: &str, bytes: &[u8]) -> Result<(), FsError> {
        self.write(path, bytes)
    }
    /// Replace several files, returning one result per input in order.
    ///
    /// The default calls [`write`](Self::write) for each file. Implementations may
    /// batch temporary files and flush them in parallel, but every file keeps the
    /// same crash-safety guarantee as `write`: a crash leaves either the old file
    /// or the complete new one, never a partial file.
    fn write_many(&self, writes: &[(&str, &[u8])]) -> Vec<Result<(), FsError>> {
        writes
            .iter()
            .map(|(path, bytes)| self.write(path, bytes))
            .collect()
    }
    fn create_dir_all(&self, path: &str) -> Result<(), FsError>;
    fn list_dir(&self, path: &str) -> Result<Vec<DirEntry>, FsError>;
    /// Metadata for `path` without reading a file's contents. The default
    /// reports that metadata is unavailable; real and in-memory filesystems
    /// implement it.
    fn file_metadata(&self, path: &str) -> Result<FileMetadata, FsError> {
        Err(FsError::other(path, "file metadata is not available"))
    }
    fn exists(&self, path: &str) -> Result<bool, FsError>;
    fn remove_file(&self, path: &str) -> Result<(), FsError>;
    /// Removes a temporary save file only when it is old enough that no live
    /// window can still be writing it. The default (in-memory/test) removes it
    /// unconditionally; `NativeFs` checks the file's modification time.
    fn remove_temp_if_stale(
        &self,
        path: &str,
        _max_age: std::time::Duration,
    ) -> Result<bool, FsError> {
        if self.exists(path)? {
            self.remove_file(path)?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// Returns whether `path` is a link and whether it leads outside `root`.
    /// The default (in-memory) filesystem has no links.
    fn link_status(&self, root: &str, path: &str) -> Result<LinkStatus, FsError> {
        let _ = (root, path);
        Ok(LinkStatus::NotLink)
    }

    /// Whether `path`, including any link in its parent folders, leads outside
    /// `root`. The default (in-memory) filesystem has no links.
    fn path_outside_root(&self, root: &str, path: &str) -> Result<bool, FsError> {
        let _ = (root, path);
        Ok(false)
    }

    /// Checks the output folder itself (after resolving links) for a reserved
    /// folder part such as `.git`. The default has no links.
    fn check_output_root(&self, root: &str) -> Result<(), FsError> {
        let _ = root;
        Ok(())
    }

    /// Checks that writing `relative` below `root` does not follow a link
    /// leading outside `root`. The default (in-memory) filesystem has no links.
    fn check_output_path(&self, root: &str, relative: &str) -> Result<(), FsError> {
        let _ = (root, relative);
        Ok(())
    }

    /// Creates an output folder below `root` without following a link outside
    /// it. The default joins the paths and calls [`Self::create_dir_all`].
    fn create_output_dir_all(&self, root: &str, relative: &str) -> Result<(), FsError> {
        let path = join_output_path(root, relative);
        self.create_dir_all(&path)
    }

    /// Reads an existing output file for comparison. The default joins the
    /// paths and calls [`Self::read`].
    fn read_output(&self, root: &str, relative: &str) -> Result<Vec<u8>, FsError> {
        let path = join_output_path(root, relative);
        self.read(&path)
    }

    /// Writes one build/export output file below `root` without following a
    /// link outside it. The default joins the paths and calls
    /// [`Self::write_bulk`].
    fn write_output_bulk(&self, root: &str, relative: &str, bytes: &[u8]) -> Result<(), FsError> {
        let path = join_output_path(root, relative);
        self.write_bulk(&path, bytes)
    }
}

/// Joins a checked relative output path to its output folder using forward
/// slashes, matching the path style used by the project and formats.
pub(crate) fn join_output_path(root: &str, relative: &str) -> String {
    let root = root.trim();
    if relative.is_empty() {
        return if root.is_empty() {
            ".".to_owned()
        } else {
            root.to_owned()
        };
    }
    if root.is_empty() {
        relative.to_owned()
    } else if root.ends_with(['/', '\\']) {
        format!("{root}{relative}")
    } else {
        format!("{root}/{relative}")
    }
}

fn normalize(path: &str) -> String {
    let mut parts = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    parts.join("/")
}

fn parent(path: &str) -> &str {
    match path.rsplit_once('/') {
        Some((head, _)) => head,
        None => "",
    }
}

#[derive(Default)]
struct MemoryState {
    files: BTreeMap<String, Vec<u8>>,
    dirs: BTreeSet<String>,
    writes: u64,
    reads: u64,
    read_paths: Vec<String>,
}

/// An in-memory [`Fs`] with a write counter, used by tests.
///
/// Later writes to the same path overwrite earlier bytes and each call to
/// [`Fs::write`] increments the counter, even if the bytes are unchanged; the
/// project saver avoids calling `write` unless the bytes differ.
pub struct MemoryFs {
    state: Mutex<MemoryState>,
}

impl Default for MemoryFs {
    fn default() -> Self {
        Self::new()
    }
}

impl MemoryFs {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(MemoryState::default()),
        }
    }

    /// Total number of [`Fs::write`] calls made on this filesystem.
    pub fn write_count(&self) -> u64 {
        let state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        state.writes
    }

    /// Total number of [`Fs::read`] calls made on this filesystem.
    pub fn read_count(&self) -> u64 {
        let state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        state.reads
    }

    /// The normalised paths passed to [`Fs::read`], in call order.
    pub fn read_paths(&self) -> Vec<String> {
        let state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        state.read_paths.clone()
    }

    /// Returns a snapshot of all stored files, keyed by normalised path.
    pub fn snapshot(&self) -> BTreeMap<String, Vec<u8>> {
        let state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        state.files.clone()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, MemoryState> {
        self.state.lock().unwrap_or_else(|error| error.into_inner())
    }
}

fn is_dir_in(state: &MemoryState, path: &str) -> bool {
    if path.is_empty() {
        return true;
    }
    if state.dirs.contains(path) {
        return true;
    }
    if state.files.contains_key(path) {
        return false;
    }
    let prefix = format!("{path}/");
    state.files.keys().any(|key| key.starts_with(&prefix))
        || state.dirs.iter().any(|key| key.starts_with(&prefix))
}

impl Fs for MemoryFs {
    fn read(&self, path: &str) -> Result<Vec<u8>, FsError> {
        let key = normalize(path);
        let mut state = self.lock();
        state.reads += 1;
        state.read_paths.push(key.clone());
        state
            .files
            .get(&key)
            .cloned()
            .ok_or_else(|| FsError::not_found(path))
    }

    fn write(&self, path: &str, bytes: &[u8]) -> Result<(), FsError> {
        let key = normalize(path);
        if key.is_empty() {
            return Err(FsError::other(path, "cannot write to the root path"));
        }
        let mut state = self.lock();
        if is_dir_in(&state, &key) && !state.files.contains_key(&key) {
            return Err(FsError::other(path, "path is a directory"));
        }
        state.files.insert(key, bytes.to_vec());
        state.writes += 1;
        Ok(())
    }

    fn create_dir_all(&self, path: &str) -> Result<(), FsError> {
        let key = normalize(path);
        let mut state = self.lock();
        if !key.is_empty() {
            state.dirs.insert(key);
        }
        Ok(())
    }

    fn list_dir(&self, path: &str) -> Result<Vec<DirEntry>, FsError> {
        let dir = normalize(path);
        let state = self.lock();
        if !is_dir_in(&state, &dir) {
            return Err(FsError::not_found(path));
        }
        let prefix = if dir.is_empty() {
            String::new()
        } else {
            format!("{dir}/")
        };
        let mut children: BTreeMap<String, bool> = BTreeMap::new();
        for key in state.files.keys() {
            let Some(rest) = key.strip_prefix(&prefix) else {
                continue;
            };
            if rest.is_empty() {
                continue;
            }
            match rest.split_once('/') {
                Some((name, _)) => {
                    children.insert(name.to_owned(), true);
                }
                None => {
                    children.insert(rest.to_owned(), false);
                }
            }
        }
        for key in &state.dirs {
            let Some(rest) = key.strip_prefix(&prefix) else {
                continue;
            };
            if rest.is_empty() {
                continue;
            }
            let name = rest.split('/').next().unwrap_or(rest);
            children.insert(name.to_owned(), true);
        }
        Ok(children
            .into_iter()
            .map(|(name, is_dir)| DirEntry {
                name,
                is_dir,
                is_link: false,
            })
            .collect())
    }

    fn exists(&self, path: &str) -> Result<bool, FsError> {
        let key = normalize(path);
        let state = self.lock();
        Ok(state.files.contains_key(&key) || is_dir_in(&state, &key))
    }

    fn file_metadata(&self, path: &str) -> Result<FileMetadata, FsError> {
        let key = normalize(path);
        let state = self.lock();
        if let Some(bytes) = state.files.get(&key) {
            return Ok(FileMetadata {
                is_file: true,
                is_dir: false,
                len: bytes.len() as u64,
                modified_ms: None,
            });
        }
        if is_dir_in(&state, &key) {
            return Ok(FileMetadata {
                is_file: false,
                is_dir: true,
                len: 0,
                modified_ms: None,
            });
        }
        Err(FsError::not_found(path))
    }

    fn remove_file(&self, path: &str) -> Result<(), FsError> {
        let key = normalize(path);
        let mut state = self.lock();
        if state.files.remove(&key).is_some() {
            Ok(())
        } else {
            Err(FsError::not_found(path))
        }
    }
}

pub(crate) fn parent_dir(path: &str) -> Option<&str> {
    let parent = parent(path);
    (!parent.is_empty()).then_some(parent)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_fs_read_write_dirs_and_listing() {
        let fs = MemoryFs::new();
        assert!(!fs.exists("a").unwrap());
        fs.create_dir_all("a/b").unwrap();
        fs.write("a/b/file.txt", b"one").unwrap();
        fs.write("a/top.txt", b"two").unwrap();
        assert!(fs.exists("a").unwrap());
        assert!(fs.exists("a/b").unwrap());
        assert_eq!(fs.read("a/b/file.txt").unwrap(), b"one");
        assert_eq!(fs.write_count(), 2);

        let entries = fs.list_dir("a").unwrap();
        assert_eq!(
            entries,
            vec![
                DirEntry {
                    name: "b".to_owned(),
                    is_dir: true,
                    is_link: false,
                },
                DirEntry {
                    name: "top.txt".to_owned(),
                    is_dir: false,
                    is_link: false,
                },
            ]
        );
        assert_eq!(
            fs.list_dir("a/b").unwrap(),
            vec![DirEntry {
                name: "file.txt".to_owned(),
                is_dir: false,
                is_link: false,
            }]
        );

        fs.write("a/b/file.txt", b"changed").unwrap();
        assert_eq!(fs.read("a/b/file.txt").unwrap(), b"changed");
        assert_eq!(fs.write_count(), 3);
        fs.remove_file("a/b/file.txt").unwrap();
        assert!(!fs.exists("a/b/file.txt").unwrap());
        assert!(matches!(
            fs.remove_file("a/b/file.txt"),
            Err(FsError::NotFound { .. })
        ));
        assert!(matches!(fs.read("missing"), Err(FsError::NotFound { .. })));
    }
}
