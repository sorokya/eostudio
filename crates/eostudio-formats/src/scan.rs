//! Path-only checks and the background-safe folder walk shared by the command
//! line and the Import dialog.
//!
//! Unknown files are skipped before they are read, so these checks use only the
//! file's relative path (and the open project's schemas when there is one).

use std::sync::atomic::{AtomicBool, Ordering};

use eostudio_core::project::{FileMetadata, Fs, LinkStatus, Project};
use eostudio_core::schema::{BuildKind, FileMap, presets};

use crate::{client, deep, eoserv, reoserv, vanilla};

/// The most folder entries an import scan may look at.
pub const MAX_IMPORT_ENTRIES: usize = 200_000;
/// The message shown when an import folder has more entries than that.
pub const TOO_MANY_FILES_MESSAGE: &str =
    "This folder holds too many files. Choose the server or client folder itself.";
/// Largest file any reader accepts (the EGF reader caps files at 64 MiB).
pub const MAX_IMPORT_FILE_BYTES: u64 = eostudio_egf::MAX_EGF_FILE_SIZE as u64;

/// Bit flags returned by [`Recognizer::format_bits`].
pub const FORMAT_VANILLA: u8 = 1 << 0;
pub const FORMAT_CLIENT: u8 = 1 << 1;
pub const FORMAT_EOSERV: u8 = 1 << 2;
pub const FORMAT_DEEP: u8 = 1 << 3;
pub const FORMAT_REOSERV: u8 = 1 << 4;

/// Path-only format recognition with the schema file maps built once.
///
/// Build one from the open project (or `None` for the built-in preset) and
/// reuse it for every path in a scan; building the maps per path is slow.
pub struct Recognizer {
    file_map: FileMap,
    /// Folder prefixes of the file map's entries, for a quick reject before
    /// matching every entry.
    map_dirs: Vec<String>,
}

impl Recognizer {
    pub fn new(project: Option<&Project>) -> Self {
        let file_map = match project {
            Some(project) => FileMap::for_project(project),
            None => FileMap::for_preset(presets::DEFAULT_PRESET),
        };
        let mut map_dirs: Vec<String> = file_map
            .entries()
            .iter()
            .map(|entry| {
                let file = entry.file.replace('\\', "/").to_ascii_lowercase();
                file.rsplit_once('/')
                    .map(|(dir, _)| dir.to_owned())
                    .unwrap_or_default()
            })
            .collect();
        map_dirs.sort();
        map_dirs.dedup();
        Self { file_map, map_dirs }
    }

    /// The underlying schema file map, shared with detection.
    pub fn file_map(&self) -> &FileMap {
        &self.file_map
    }

    fn map_build_mask_lower(&self, lower: &str) -> u8 {
        let dir = lower.rsplit_once('/').map(|(dir, _)| dir).unwrap_or("");
        if !self.map_dirs.iter().any(|candidate| candidate == dir) {
            return 0;
        }
        let mut mask = 0u8;
        for entry in self.file_map.entries() {
            if entry.matches_path_lower(lower).is_some() {
                for build in &entry.builds {
                    mask |= match build {
                        BuildKind::Server => 1 << 0,
                        BuildKind::Client => 1 << 1,
                        BuildKind::Eoserv => 1 << 2,
                        BuildKind::Deep => 1 << 3,
                        BuildKind::Reoserv => 1 << 4,
                    };
                }
            }
        }
        mask
    }

    /// Bits of [`FORMAT_VANILLA`] ... [`FORMAT_REOSERV`] that recognize `path`.
    /// The path is normalised and checked against the file map once.
    pub fn format_bits(&self, path: &str) -> u8 {
        let lower = crate::paths::lower_path(path);
        let mask = self.map_build_mask_lower(&lower);
        let root_mask = if lower.contains('/') {
            0
        } else {
            self.map_build_mask_lower(&format!("pub/{lower}"))
        };
        let map_or_root = mask | root_mask;
        let mut bits = 0u8;
        if mask & (1 << 0) != 0 || vanilla::recognizes_path_only_lower(&lower) {
            bits |= FORMAT_VANILLA;
        }
        if mask & (1 << 1) != 0 || client::recognizes_client_file_lower(&lower) {
            bits |= FORMAT_CLIENT;
        }
        if map_or_root & (1 << 2) != 0 || eoserv::recognizes_path_only_lower(&lower) {
            bits |= FORMAT_EOSERV;
        }
        if map_or_root & ((1 << 3) | (1 << 2)) != 0 || deep::recognizes_path_only_lower(&lower) {
            bits |= FORMAT_DEEP;
        }
        if reoserv::recognizes_data_lower(&lower, |stripped| {
            self.map_build_mask_lower(stripped) & (1 << 4) != 0
        }) {
            bits |= FORMAT_REOSERV;
        }
        bits
    }

    /// Whether `path` belongs to a Vanilla server data file.
    pub fn vanilla(&self, path: &str) -> bool {
        self.format_bits(path) & FORMAT_VANILLA != 0
    }

    /// Whether `path` belongs to a client data file.
    pub fn client(&self, path: &str) -> bool {
        self.format_bits(path) & FORMAT_CLIENT != 0
    }

    /// Whether `path` belongs to an EOSERV data file.
    pub fn eoserv(&self, path: &str) -> bool {
        self.format_bits(path) & FORMAT_EOSERV != 0
    }

    /// Whether `path` belongs to a Deep data file.
    pub fn deep(&self, path: &str) -> bool {
        self.format_bits(path) & FORMAT_DEEP != 0
    }

    /// Whether `path` belongs to a REOSERV data file.
    pub fn reoserv(&self, path: &str) -> bool {
        self.format_bits(path) & FORMAT_REOSERV != 0
    }

    /// Whether any reader of EO Studio tries to parse `path` (forward-slash
    /// relative path, or a bare file name with a known data folder).
    /// `setup.ini` is handled separately as a known skipped file.
    pub fn recognizes(&self, path: &str) -> bool {
        path_candidates(path)
            .iter()
            .any(|candidate| self.format_bits(candidate) != 0)
    }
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
            self.scan_file(root, root, &label, false, Some(metadata), &label);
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
            if entry.is_link && matches!(self.fs.link_status(root, &child), Ok(LinkStatus::Outside))
            {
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
            self.scan_file(&child, root, &relative, true, None, label);
        }
    }

    fn scan_file(
        &mut self,
        path: &str,
        origin: &str,
        relative: &str,
        in_folder: bool,
        metadata: Option<FileMetadata>,
        label: &str,
    ) {
        if self.cancelled() {
            return;
        }
        self.result.all_paths.push(relative.to_owned());
        self.files_seen = self.files_seen.saturating_add(1);
        let mut file = ScannedFile {
            path: path.to_owned(),
            origin: origin.to_owned(),
            relative: relative.to_owned(),
            in_folder,
            modified_ms: metadata.as_ref().and_then(|meta| meta.modified_ms),
        };
        if relative.split('/').any(|part| part.starts_with('.')) {
            self.result.not_imported.push(file);
            self.report_file(label);
            return;
        }
        let known_skipped = self.options.client_skipped && is_known_skipped(relative);
        if !known_skipped && !(self.recognizes)(relative) {
            self.result.not_imported.push(file);
            self.report_file(label);
            return;
        }
        let metadata = match metadata {
            Some(metadata) => metadata,
            None => match self.fs.file_metadata(path) {
                Ok(metadata) => metadata,
                Err(error) => {
                    self.result
                        .errors
                        .push(format!("Could not read {path}: {error}"));
                    return;
                }
            },
        };
        if !metadata.is_file {
            self.result
                .errors
                .push(format!("{path} is not a file or folder."));
            return;
        }
        file.modified_ms = metadata.modified_ms;
        if known_skipped {
            self.result.files.push(ScannedInput {
                file,
                bytes: Vec::new(),
                known_skipped: true,
            });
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

/// The status line shown while looking through a large folder.
pub fn scan_status_text(folder: &str, files: usize) -> String {
    let noun = if files == 1 { "file" } else { "files" };
    let digits = files.to_string();
    let mut count = String::new();
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            count.push(',');
        }
        count.push(ch);
    }
    format!("Looking through {folder}\u{2026} {count} {noun}")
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
        let recognizer = Recognizer::new(None);
        scan_import_paths(
            fs,
            &["root".to_owned()],
            &options,
            cancel,
            |path| recognizer.recognizes(path),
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
        let recognizer = Recognizer::new(None);
        let scan = scan_import_paths(
            &fs,
            &[root.to_owned()],
            &options,
            &cancel,
            |path| recognizer.recognizes(path),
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

    const PETS: &str = r#"
table = "pets"
label = "Pets"
singular = "Pet"
icon = "npcs"

[[fields]]
name = "name"
type = "string"
max_length = 32
default = ""
roles = ["name"]

[[fields]]
name = "graphic_id"
type = "int"
min = 0
max = 64008
default = 0

[layouts.vanilla]
file = "pub/dpt001.epf"
split = 2
builds = ["server", "client", "eoserv", "deep", "reoserv"]

[layouts.vanilla.header]
magic = "EPT"

[[layouts.vanilla.header.items]]
name = "checksum_1"
role = "checksum"
encoding = "short"

[[layouts.vanilla.header.items]]
name = "checksum_2"
role = "checksum"
encoding = "short"

[[layouts.vanilla.header.items]]
name = "record_count"
role = "record_count"
encoding = "short"

[[layouts.vanilla.header.items]]
name = "version"
role = "version"
encoding = "char"

[[layouts.vanilla.items]]
length = "name_length"
encoding = "char"

[[layouts.vanilla.items]]
field = "name"
encoding = "string"
length = "name_length"

[[layouts.vanilla.items]]
field = "graphic_id"
encoding = "short"
"#;

    fn custom_project() -> Project {
        let mut project = Project::from_preset("0.3.x", "Recognizer Test").expect("preset");
        let mut known: Vec<String> = project.schemas.keys().cloned().collect();
        known.push("pets".to_owned());
        let known_refs: Vec<&str> = known.iter().map(String::as_str).collect();
        let schema = eostudio_core::schema::Schema::parse("schema/pets.toml", PETS, &known_refs)
            .expect("pets schema");
        project.set_schema("pets", schema, PETS.as_bytes().to_vec());
        project
    }

    #[test]
    fn recognizer_matches_every_format_with_and_without_a_custom_project() {
        // (path, vanilla, client, eoserv, deep, reoserv)
        let cases: &[(&str, [bool; 5])] = &[
            ("pub/dat001.eif", [true, true, true, true, false]),
            ("data/pub/dat001.eif", [false, false, false, false, true]),
            ("pub/serv_shops.epf", [false, false, false, true, false]),
            ("shops.ini", [false, false, true, false, false]),
            ("gfx/gfx001.egf", [false, true, false, false, false]),
            ("data/dat001.edf", [false, true, false, false, false]),
            ("help/intro.ehf", [false, true, false, false, false]),
            ("maps/00001.emf", [true, false, true, true, false]),
            ("data/maps/00001.emf", [false, false, false, false, true]),
            ("quests/00001.txt", [true, false, false, false, false]),
            ("quests/00001.eqf", [false, false, true, true, false]),
            ("data/quests/00001.eqf", [false, false, false, false, true]),
            ("config/Arenas.ron", [false, false, false, false, true]),
            ("Arenas.ron", [false, false, false, false, true]),
            ("notes.txt", [false, false, false, false, false]),
        ];
        let built_in = Recognizer::new(None);
        for (path, expected) in cases {
            let actual = [
                built_in.vanilla(path),
                built_in.client(path),
                built_in.eoserv(path),
                built_in.deep(path),
                built_in.reoserv(path),
            ];
            assert_eq!(actual, *expected, "built-in recognition for {path}");
        }
        // Bare names only get the folder prefixes in the combined `recognizes`.
        assert!(!built_in.vanilla("dat001.eif"));
        assert!(built_in.recognizes("dat001.eif"));
        assert!(built_in.recognizes("gfx001.egf"));
        assert!(built_in.recognizes("dat001.edf"));

        let project = custom_project();
        let custom = Recognizer::new(Some(&project));
        for (path, expected) in cases {
            let actual = [
                custom.vanilla(path),
                custom.client(path),
                custom.eoserv(path),
                custom.deep(path),
                custom.reoserv(path),
            ];
            assert_eq!(
                actual, *expected,
                "built-in paths stay the same with a project open: {path}"
            );
        }
        assert_eq!(
            [
                custom.vanilla("pub/dpt001.epf"),
                custom.client("pub/dpt001.epf"),
                custom.eoserv("pub/dpt001.epf"),
                custom.deep("pub/dpt001.epf"),
                custom.reoserv("pub/dpt001.epf"),
            ],
            [true, true, true, true, false],
            "custom record type is recognized for the builds in its layout"
        );
        assert!(custom.reoserv("data/pub/dpt001.epf"));
        assert!(custom.recognizes("pub/dpt001.epf"));
        assert!(
            !built_in.vanilla("pub/dpt001.epf")
                && !built_in.client("pub/dpt001.epf")
                && !built_in.eoserv("pub/dpt001.epf")
                && !built_in.deep("pub/dpt001.epf"),
            "the custom path is unknown without its project"
        );
    }

    #[test]
    fn scanning_fifty_thousand_names_stays_fast() {
        let fs = MemoryFs::new();
        let root = "root";
        fs.create_dir_all(&format!("{root}/sub")).unwrap();
        for index in 0..50_000 {
            fs.write(&format!("{root}/sub/file{index:05}.tmp"), b"x")
                .unwrap();
        }
        let options = ImportScanOptions {
            max_entries: 60_000,
            ..ImportScanOptions::default()
        };
        let cancel = AtomicBool::new(false);
        let mut progress = |_label: &str, _files: usize| {};
        let recognizer = Recognizer::new(None);
        let start = std::time::Instant::now();
        let scan = scan_import_paths(
            &fs,
            &[root.to_owned()],
            &options,
            &cancel,
            |path| recognizer.recognizes(path),
            &mut progress,
        );
        let elapsed = start.elapsed();
        eprintln!("scan of 50,000 names took {elapsed:?}");
        assert_eq!(scan.not_imported.len(), 50_000);
        assert!(scan.files.is_empty());
        assert!(
            elapsed < std::time::Duration::from_secs(5),
            "scanning 50,000 names took {elapsed:?} in a debug build"
        );
    }
}
