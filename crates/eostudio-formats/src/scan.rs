//! Path-only checks and the background-safe folder walk shared by the command
//! line and the Import dialog.
//!
//! Unknown files are skipped before they are read, so these checks use only the
//! file's relative path (and the open project's schemas when there is one).

use std::sync::atomic::{AtomicBool, Ordering};

use eostudio_core::project::{FileMetadata, Fs, LinkStatus, Project};

use crate::{client, deep, eoserv, reoserv, vanilla};

/// The most folder entries an import scan may look at.
pub const MAX_IMPORT_ENTRIES: usize = 200_000;
/// The message shown when an import folder has more entries than that.
pub const TOO_MANY_FILES_MESSAGE: &str =
    "This folder holds too many files. Choose the server or client folder itself.";
/// Largest file any reader accepts (the EGF reader caps files at 64 MiB).
pub const MAX_IMPORT_FILE_BYTES: u64 = eostudio_egf::MAX_EGF_FILE_SIZE as u64;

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

/// Why an import folder scan stopped before finishing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportScanStop {
    Cancelled,
    TooManyFiles,
}

/// Options for [`scan_import_paths`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImportScanOptions {
    pub max_entries: usize,
    pub max_file_bytes: u64,
    /// Treat `setup.ini` as a known skipped client file (the Import dialog
    /// checks all formats together; the CLI turns this on for client imports).
    pub client_skipped: bool,
    /// Report links that leave the chosen folder as errors instead of quietly
    /// skipping them.
    pub report_outside_links: bool,
}

impl Default for ImportScanOptions {
    fn default() -> Self {
        Self {
            max_entries: MAX_IMPORT_ENTRIES,
            max_file_bytes: MAX_IMPORT_FILE_BYTES,
            client_skipped: true,
            report_outside_links: true,
        }
    }
}

/// One file found by an import scan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScannedFile {
    /// The file's actual path on disk.
    pub path: String,
    /// The root chosen by the user that contains this file.
    pub origin: String,
    /// Path inside `origin`, using forward slashes.
    pub relative: String,
    /// Whether the root is a folder (a single added file has `relative` as its
    /// own file name without a folder prefix).
    pub in_folder: bool,
    pub modified_ms: Option<u64>,
}

/// A recognized file with its bytes read, or a known skipped file with none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScannedInput {
    pub file: ScannedFile,
    pub bytes: Vec<u8>,
    pub known_skipped: bool,
}

/// Everything one background scan collected.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportScan {
    pub files: Vec<ScannedInput>,
    pub not_imported: Vec<ScannedFile>,
    /// Every file path encountered, relative to its root. Used for format
    /// recognition and for "no data files found" guidance.
    pub all_paths: Vec<String>,
    pub errors: Vec<String>,
    pub stop: Option<ImportScanStop>,
}

/// Walks `roots` using `fs`, collecting file names and reading only recognized
/// files within the size limit. `recognizes` receives each forward-slash path
/// relative to its root. `progress` is called with the root's display name and
/// the number of files seen so far.
pub fn scan_import_paths<F>(
    fs: &dyn Fs,
    roots: &[String],
    options: &ImportScanOptions,
    cancel: &AtomicBool,
    recognizes: F,
    progress: &mut dyn FnMut(&str, usize),
) -> ImportScan
where
    F: Fn(&str) -> bool,
{
    let mut scanner = Scanner {
        fs,
        options,
        cancel,
        recognizes: &recognizes,
        progress,
        result: ImportScan::default(),
        entries: 0,
        files_seen: 0,
    };
    for root in roots {
        if scanner.stopped() {
            break;
        }
        scanner.scan_root(root);
    }
    scanner.result
}

struct Scanner<'a, F: Fn(&str) -> bool> {
    fs: &'a dyn Fs,
    options: &'a ImportScanOptions,
    cancel: &'a AtomicBool,
    recognizes: &'a F,
    progress: &'a mut dyn FnMut(&str, usize),
    result: ImportScan,
    entries: usize,
    files_seen: usize,
}

impl<F: Fn(&str) -> bool> Scanner<'_, F> {
    fn stopped(&self) -> bool {
        self.result.stop.is_some()
    }

    fn stop(&mut self, stop: ImportScanStop) {
        if self.result.stop.is_none() {
            self.result.stop = Some(stop);
        }
    }

    fn cancelled(&mut self) -> bool {
        if self.stopped() {
            return true;
        }
        if self.cancel.load(Ordering::Relaxed) {
            self.stop(ImportScanStop::Cancelled);
            return true;
        }
        false
    }

    fn scan_root(&mut self, root: &str) {
        if self.cancelled() {
            return;
        }
        let label = path_basename(root);
        if label.starts_with(".eostudio-tmp-") {
            return;
        }
        (self.progress)(&label, 0);
        let metadata = match self.fs.file_metadata(root) {
            Ok(metadata) => metadata,
            Err(error) => {
                self.result
                    .errors
                    .push(format!("Could not read {root}: {error}"));
                return;
            }
        };
        if metadata.is_dir {
            if is_hidden_folder_name(&label) {
                // Hidden folders (including .git) are never walked.
                return;
            }
            self.scan_dir(root, root, "", &label);
            if !self.stopped() {
                (self.progress)(&label, self.files_seen);
            }
        } else if metadata.is_file {
            self.scan_file(root, root, &label, false, metadata, &label);
            if !self.stopped() {
                (self.progress)(&label, self.files_seen);
            }
        } else {
            self.result
                .errors
                .push(format!("{root} is not a file or folder."));
        }
    }

    fn scan_dir(&mut self, root: &str, dir: &str, prefix: &str, label: &str) {
        if self.cancelled() {
            return;
        }
        let mut entries = match self.fs.list_dir(dir) {
            Ok(entries) => entries,
            Err(error) => {
                self.result
                    .errors
                    .push(format!("Could not read folder {dir}: {error}"));
                return;
            }
        };
        entries.sort_by(|left, right| left.name.cmp(&right.name));
        for entry in entries {
            if self.cancelled() {
                return;
            }
            let name = entry.name;
            if name.starts_with(".eostudio-tmp-") {
                continue;
            }
            self.entries = self.entries.saturating_add(1);
            if self.entries > self.options.max_entries {
                self.stop(ImportScanStop::TooManyFiles);
                return;
            }
            let child = join_path(dir, &name);
            if matches!(self.fs.link_status(root, &child), Ok(LinkStatus::Outside)) {
                if self.options.report_outside_links {
                    self.result.errors.push(format!(
                        "{child} leads outside the chosen folder and was not read."
                    ));
                }
                continue;
            }
            let relative = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };
            if entry.is_dir {
                if is_hidden_folder_name(&name) {
                    // Hidden folders (including .git) are never walked.
                    continue;
                }
                self.scan_dir(root, &child, &relative, label);
                if self.stopped() {
                    return;
                }
                continue;
            }
            let metadata = match self.fs.file_metadata(&child) {
                Ok(metadata) => metadata,
                Err(error) => {
                    self.result
                        .errors
                        .push(format!("Could not read {child}: {error}"));
                    continue;
                }
            };
            if metadata.is_dir {
                if is_hidden_folder_name(&name) {
                    continue;
                }
                self.scan_dir(root, &child, &relative, label);
                if self.stopped() {
                    return;
                }
            } else if metadata.is_file {
                self.scan_file(&child, root, &relative, true, metadata, label);
            } else {
                self.result
                    .errors
                    .push(format!("{child} is not a file or folder."));
            }
        }
    }

    fn scan_file(
        &mut self,
        path: &str,
        origin: &str,
        relative: &str,
        in_folder: bool,
        metadata: FileMetadata,
        label: &str,
    ) {
        if self.cancelled() {
            return;
        }
        self.result.all_paths.push(relative.to_owned());
        self.files_seen = self.files_seen.saturating_add(1);
        let file = ScannedFile {
            path: path.to_owned(),
            origin: origin.to_owned(),
            relative: relative.to_owned(),
            in_folder,
            modified_ms: metadata.modified_ms,
        };
        if relative.split('/').any(|part| part.starts_with('.')) {
            self.result.not_imported.push(file);
            self.report_file(label);
            return;
        }
        if self.options.client_skipped && is_known_skipped(relative) {
            self.result.files.push(ScannedInput {
                file,
                bytes: Vec::new(),
                known_skipped: true,
            });
            self.report_file(label);
            return;
        }
        if !(self.recognizes)(relative) {
            self.result.not_imported.push(file);
            self.report_file(label);
            return;
        }
        if metadata.len > self.options.max_file_bytes {
            self.result.errors.push(format!(
                "Could not read {path}: file is {} bytes, over the {} byte import size limit.",
                metadata.len, self.options.max_file_bytes
            ));
            self.report_file(label);
            return;
        }
        match self.fs.read(path) {
            Ok(bytes) => self.result.files.push(ScannedInput {
                file,
                bytes,
                known_skipped: false,
            }),
            Err(error) => self
                .result
                .errors
                .push(format!("Could not read {path}: {error}")),
        }
        self.report_file(label);
    }

    fn report_file(&mut self, label: &str) {
        if self.files_seen <= 4 || self.files_seen.is_multiple_of(64) {
            (self.progress)(label, self.files_seen);
        }
    }
}

fn is_hidden_folder_name(name: &str) -> bool {
    name.starts_with('.') && name != "." && name != ".."
}

fn path_basename(path: &str) -> String {
    let trimmed = path.trim_end_matches(['/', '\\']);
    trimmed
        .rsplit(['/', '\\'])
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or("folder")
        .to_owned()
}

fn join_path(parent: &str, name: &str) -> String {
    if parent.is_empty() {
        name.to_owned()
    } else if parent.ends_with(['/', '\\']) {
        format!("{parent}{name}")
    } else {
        format!("{parent}/{name}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eostudio_core::project::MemoryFs;

    fn scan_with_limit(
        fs: &MemoryFs,
        max_entries: usize,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(&str, usize),
    ) -> ImportScan {
        let options = ImportScanOptions {
            max_entries,
            max_file_bytes: 1024,
            client_skipped: true,
            report_outside_links: false,
        };
        scan_import_paths(
            fs,
            &["root".to_owned()],
            &options,
            cancel,
            |path| recognizes_data(path, None),
            progress,
        )
    }

    #[test]
    fn scan_reads_only_recognized_files_and_skips_hidden_folders() {
        let fs = MemoryFs::new();
        let root = "root";
        fs.create_dir_all(&format!("{root}/pub")).unwrap();
        fs.create_dir_all(&format!("{root}/.git")).unwrap();
        fs.write(&format!("{root}/pub/dat001.eif"), b"EIF").unwrap();
        fs.write(&format!("{root}/notes.bin"), b"secret").unwrap();
        fs.write(&format!("{root}/.env"), b"TOKEN=secret").unwrap();
        fs.write(&format!("{root}/.git/config"), b"secret").unwrap();
        let cancel = AtomicBool::new(false);
        let mut progress = |_label: &str, _files: usize| {};
        let scan = scan_with_limit(&fs, 100, &cancel, &mut progress);
        assert_eq!(scan.stop, None);
        assert_eq!(scan.files.len(), 1);
        assert_eq!(scan.files[0].file.relative, "pub/dat001.eif");
        assert_eq!(scan.files[0].bytes, b"EIF");
        assert_eq!(
            fs.read_paths(),
            vec!["root/pub/dat001.eif"],
            "unknown files are never read"
        );
        let names: Vec<&str> = scan
            .not_imported
            .iter()
            .map(|file| file.relative.as_str())
            .collect();
        assert_eq!(names, vec![".env", "notes.bin"]);
        assert!(
            !scan.all_paths.iter().any(|path| path.contains(".git")),
            "hidden folders are not walked: {:?}",
            scan.all_paths
        );
    }

    #[test]
    fn scan_stops_at_the_entry_limit() {
        let fs = MemoryFs::new();
        let root = "root";
        fs.create_dir_all(root).unwrap();
        for index in 0..4 {
            fs.write(&format!("{root}/file{index}.bin"), b"x").unwrap();
        }
        let cancel = AtomicBool::new(false);
        let mut progress = |_label: &str, _files: usize| {};
        let scan = scan_with_limit(&fs, 3, &cancel, &mut progress);
        assert_eq!(scan.stop, Some(ImportScanStop::TooManyFiles));
        assert_eq!(
            scan.all_paths.len(),
            3,
            "nothing after the limit is scanned"
        );
        assert_eq!(
            TOO_MANY_FILES_MESSAGE,
            "This folder holds too many files. Choose the server or client folder itself."
        );
    }

    #[test]
    fn scan_can_be_cancelled_from_progress() {
        let fs = MemoryFs::new();
        let root = "root";
        fs.create_dir_all(root).unwrap();
        fs.write(&format!("{root}/a.bin"), b"a").unwrap();
        fs.write(&format!("{root}/b.bin"), b"b").unwrap();
        let cancel = AtomicBool::new(false);
        let mut calls = Vec::new();
        let mut progress = |label: &str, files: usize| {
            calls.push((label.to_owned(), files));
            if files > 0 {
                cancel.store(true, Ordering::Relaxed);
            }
        };
        let scan = scan_with_limit(&fs, 100, &cancel, &mut progress);
        assert_eq!(scan.stop, Some(ImportScanStop::Cancelled));
        assert_eq!(scan.all_paths, vec!["a.bin"]);
        assert_eq!(calls.first(), Some(&("root".to_owned(), 0)));
        assert!(calls.contains(&("root".to_owned(), 1)));
    }

    #[test]
    fn scan_does_not_read_files_over_the_size_limit() {
        let fs = MemoryFs::new();
        let root = "root";
        fs.create_dir_all(&format!("{root}/pub")).unwrap();
        fs.write(&format!("{root}/pub/dat001.eif"), b"12345")
            .unwrap();
        let options = ImportScanOptions {
            max_entries: 100,
            max_file_bytes: 4,
            client_skipped: true,
            report_outside_links: false,
        };
        let cancel = AtomicBool::new(false);
        let mut progress = |_label: &str, _files: usize| {};
        let scan = scan_import_paths(
            &fs,
            &[root.to_owned()],
            &options,
            &cancel,
            |path| recognizes_data(path, None),
            &mut progress,
        );
        assert_eq!(scan.stop, None);
        assert!(scan.files.is_empty());
        assert!(scan.all_paths.contains(&"pub/dat001.eif".to_owned()));
        assert!(
            scan.errors
                .iter()
                .any(|error| error.contains("4 byte import size limit")),
            "{:?}",
            scan.errors
        );
        assert!(
            fs.read_paths().is_empty(),
            "an over-limit file is not read: {:?}",
            fs.read_paths()
        );
    }
}
