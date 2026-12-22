//! Shared test-project fixture helpers (r2-tests).
//!
//! A fixture is a saved EO Studio project directory that is imported once per test run.
//! Tests copy it with hard links (falling back to ordinary copies across volumes) and
//! leave the fixture itself untouched. Manifests record a hash per file; the test run
//! (and `cargo xtask verify-fixtures`) can prove the fixture did not change and name
//! changed, missing or added files.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Prefix of the per-run/per-process lease files kept inside a fixture root.
pub const LEASE_PREFIX: &str = ".lease-";
/// Prefix of temporary directories created while a fixture is being imported.
pub const STAGING_PREFIX: &str = ".staging-";
/// Suffix of a fixture's hash manifest next to its directory.
pub const MANIFEST_SUFFIX: &str = ".manifest";

static NEXT_UNIQUE: AtomicU64 = AtomicU64::new(0);

fn unique_suffix() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    let counter = NEXT_UNIQUE.fetch_add(1, Ordering::Relaxed);
    format!("{}-{nanos}-{counter}", std::process::id())
}

/// A lease held for the lifetime of a process (or an xtask run) using a fixture root.
///
/// The lock is released by the OS when the process exits, even after a crash; the stale
/// file itself is swept by the next root acquisition.
pub struct RootLease {
    root: PathBuf,
    lease_path: PathBuf,
    file: Option<File>,
}

impl RootLease {
    /// Creates `root` if needed, holds a lock on a fresh lease file, and sweeps stale
    /// lease files left by crashed processes in the same root.
    pub fn acquire(root: &Path) -> io::Result<Self> {
        fs::create_dir_all(root)?;
        sweep_stale_leases(root);
        let lease_path = root.join(format!("{LEASE_PREFIX}{}", unique_suffix()));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&lease_path)?;
        #[allow(clippy::incompatible_msrv)]
        if let Err(error) = file.try_lock() {
            return Err(io::Error::other(format!(
                "could not lock fixture lease {}: {error}",
                lease_path.display()
            )));
        }
        let _ = writeln!(file, "{}", std::process::id());
        let _ = file.flush();
        Ok(Self {
            root: root.to_path_buf(),
            lease_path,
            file: Some(file),
        })
    }

    pub fn path(&self) -> &Path {
        &self.root
    }
}

impl Drop for RootLease {
    fn drop(&mut self) {
        // Close (and thus unlock) the lease before deleting its file, which matters on
        // Windows where open files cannot always be removed.
        drop(self.file.take());
        let _ = fs::remove_file(&self.lease_path);
    }
}

fn lock_file_is_free(path: &Path) -> bool {
    let Ok(file) = OpenOptions::new().read(true).write(true).open(path) else {
        return false;
    };
    #[allow(clippy::incompatible_msrv)]
    match file.try_lock() {
        Ok(()) => true,
        Err(_) => false,
    }
}

fn is_lease_file(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| name.to_string_lossy().starts_with(LEASE_PREFIX))
}

fn recently_modified(path: &Path, age: Duration) -> bool {
    fs::metadata(path)
        .and_then(|metadata| metadata.modified())
        .ok()
        .and_then(|modified| SystemTime::now().duration_since(modified).ok())
        .is_some_and(|modified_age| modified_age < age)
}

fn sweep_stale_leases(root: &Path) {
    // Fresh lease files are skipped for a few seconds because a process creates the file
    // just before locking it; only older unlocked leases are crash leftovers.
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if is_lease_file(&path)
            && path.is_file()
            // Another process creates its lease file just before locking it.
            && !recently_modified(&path, Duration::from_secs(5))
            && lock_file_is_free(&path)
            && let Err(error) = fs::remove_file(&path)
            && error.kind() != io::ErrorKind::NotFound
        {
            // Another process may remove stale files concurrently; leave active errors.
        }
    }
}

/// Whether any process still holds a lease in `root`.
pub fn root_is_active(root: &Path) -> bool {
    let Ok(entries) = fs::read_dir(root) else {
        return false;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if is_lease_file(&path) && path.is_file() && !lock_file_is_free(&path) {
            return true;
        }
    }
    false
}

/// How long a newly created fixture root or lease is left alone so a process that has
/// created the file but not yet acquired its lock cannot be raced.
const FRESH_ROOT_AGE: Duration = Duration::from_secs(5);

/// Removes old fixture roots under `parent` whose name starts with `prefix` and whose
/// leases are all free. Roots younger than [`FRESH_ROOT_AGE`] are always skipped, whether
/// or not they already contain lease files, and the active check is repeated immediately
/// before deletion.
pub fn sweep_stale_roots(parent: &Path, prefix: &str, keep: &Path) {
    let Ok(entries) = fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path == keep || !path.is_dir() {
            continue;
        }
        let name = entry.file_name();
        if !name.to_string_lossy().starts_with(prefix) {
            continue;
        }
        if recently_modified(&path, FRESH_ROOT_AGE) {
            continue;
        }
        if root_is_active(&path) {
            continue;
        }
        // Re-check immediately before deletion: another process may be starting here.
        if recently_modified(&path, FRESH_ROOT_AGE) || root_is_active(&path) {
            continue;
        }
        let _ = fs::remove_dir_all(&path);
    }
}

fn fnv_add(mut hash: u64, bytes: &[u8]) -> u64 {
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;

fn file_content_hash(bytes: &[u8]) -> String {
    let hash = fnv_add(FNV_OFFSET, &(bytes.len() as u64).to_le_bytes());
    let hash = fnv_add(hash, bytes);
    format!("{hash:016x}")
}

fn combined_hashes(files: &BTreeMap<String, String>) -> String {
    let mut hash = FNV_OFFSET;
    for (path, content_hash) in files {
        hash = fnv_add(hash, &(path.len() as u64).to_le_bytes());
        hash = fnv_add(hash, path.as_bytes());
        hash = fnv_add(hash, content_hash.as_bytes());
    }
    format!("{hash:016x}")
}

fn collect_file_hashes(dir: &Path) -> io::Result<BTreeMap<String, String>> {
    fn walk(dir: &Path, relative: &str, out: &mut BTreeMap<String, String>) -> io::Result<()> {
        let mut entries: Vec<fs::DirEntry> = fs::read_dir(dir)?.collect::<io::Result<_>>()?;
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let child_relative = if relative.is_empty() {
                name.into_owned()
            } else {
                format!("{relative}/{name}")
            };
            let file_type = entry.file_type()?;
            if file_type.is_dir() {
                walk(&entry.path(), &child_relative, out)?;
            } else if file_type.is_file() {
                let bytes = fs::read(entry.path())?;
                out.insert(child_relative, file_content_hash(&bytes));
            }
        }
        Ok(())
    }
    let mut files = BTreeMap::new();
    walk(dir, "", &mut files)?;
    Ok(files)
}

/// Combined content hash of every file under `root`, independent of directory iteration
/// order, plus the file count.
pub fn tree_hash(root: &Path) -> io::Result<(String, usize)> {
    let files = collect_file_hashes(root)?;
    Ok((combined_hashes(&files), files.len()))
}

/// Writes one line per file (`<content hash>\t<relative path>`) plus a combined header
/// hash and file count to `manifest`, replacing it if needed.
pub fn write_manifest(dir: &Path, manifest: &Path) -> io::Result<(String, usize)> {
    let files = collect_file_hashes(dir)?;
    let hash = combined_hashes(&files);
    let count = files.len();
    let mut text = format!("v2 {hash} {count}\n");
    for (path, content_hash) in &files {
        text.push_str(content_hash);
        text.push('\t');
        text.push_str(path);
        text.push('\n');
    }
    let name = manifest.file_name().map_or_else(
        || "manifest".into(),
        |name| name.to_string_lossy().into_owned(),
    );
    let temp = manifest.with_file_name(format!(".{name}.tmp-{}", unique_suffix()));
    fs::write(&temp, text)?;
    if let Err(error) = fs::rename(&temp, manifest) {
        let _ = fs::remove_file(manifest);
        if let Err(retry) = fs::rename(&temp, manifest) {
            let _ = fs::remove_file(&temp);
            return Err(io::Error::new(
                retry.kind(),
                format!("could not replace {}: {error}; {retry}", manifest.display()),
            ));
        }
    }
    Ok((hash, count))
}

struct Manifest {
    hash: String,
    files: BTreeMap<String, String>,
}

fn read_manifest(manifest: &Path) -> Result<Manifest, String> {
    let text = fs::read_to_string(manifest)
        .map_err(|error| format!("could not read {}: {error}", manifest.display()))?;
    let mut lines = text.lines();
    let header = lines
        .next()
        .ok_or_else(|| format!("fixture manifest {} is empty", manifest.display()))?;
    let mut parts = header.split_whitespace();
    let (Some("v2"), Some(hash), Some(count), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(format!(
            "fixture manifest {} has an unknown header: {header:?}",
            manifest.display()
        ));
    };
    let count = count.parse::<usize>().map_err(|error| {
        format!(
            "fixture manifest {} has invalid file count {count:?}: {error}",
            manifest.display()
        )
    })?;
    let mut files = BTreeMap::new();
    for (index, line) in lines.enumerate() {
        let Some((content_hash, path)) = line.split_once('\t') else {
            return Err(format!(
                "fixture manifest {} line {} is malformed: {line:?}",
                manifest.display(),
                index + 2
            ));
        };
        if path.is_empty() || content_hash.len() != 16 {
            return Err(format!(
                "fixture manifest {} line {} is malformed: {line:?}",
                manifest.display(),
                index + 2
            ));
        }
        if files
            .insert(path.to_owned(), content_hash.to_owned())
            .is_some()
        {
            return Err(format!(
                "fixture manifest {} lists {path} twice",
                manifest.display()
            ));
        }
    }
    if files.len() != count {
        return Err(format!(
            "fixture manifest {} says {count} files but lists {}",
            manifest.display(),
            files.len()
        ));
    }
    let expected = combined_hashes(&files);
    if expected != hash {
        return Err(format!(
            "fixture manifest {} header hash {hash} does not match its file list {expected}",
            manifest.display()
        ));
    }
    Ok(Manifest {
        hash: hash.to_owned(),
        files,
    })
}

fn verify_manifest_data(dir: &Path, manifest: &Path) -> Result<Manifest, String> {
    let expected = read_manifest(manifest)?;
    let actual = collect_file_hashes(dir)
        .map_err(|error| format!("could not hash fixture {}: {error}", dir.display()))?;
    if actual == expected.files {
        return Ok(expected);
    }
    let mut changed = Vec::new();
    let mut missing = Vec::new();
    let mut added = Vec::new();
    for (path, expected_hash) in &expected.files {
        match actual.get(path) {
            Some(actual_hash) if actual_hash != expected_hash => changed.push(path.clone()),
            None => missing.push(path.clone()),
            _ => {}
        }
    }
    for path in actual.keys() {
        if !expected.files.contains_key(path) {
            added.push(path.clone());
        }
    }
    let total = changed.len() + missing.len() + added.len();
    let mut listed = Vec::new();
    for (kind, paths) in [
        ("changed", &changed),
        ("missing", &missing),
        ("added", &added),
    ] {
        for path in paths {
            if listed.len() >= 20 {
                break;
            }
            listed.push(format!("{kind} {path}"));
        }
    }
    let more = if total > listed.len() {
        format!("; and {} more", total - listed.len())
    } else {
        String::new()
    };
    Err(format!(
        "shared test fixture {} changed ({} files: {} changed, {} missing, {} added); first {}: {}{}; fixture is never modified in place",
        dir.display(),
        total,
        changed.len(),
        missing.len(),
        added.len(),
        listed.len(),
        listed.join(", "),
        more
    ))
}

/// Checks that `dir` still has the per-file hashes recorded in `manifest`.
pub fn verify_manifest(dir: &Path, manifest: &Path) -> Result<(), String> {
    verify_manifest_data(dir, manifest).map(|_| ())
}

/// Summary of one verified fixture variant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedFixture {
    pub name: String,
    pub hash: String,
    pub files: usize,
}

/// Verifies every fixture variant directory under a fixture root and returns its name,
/// combined hash and file count. Does not modify or delete anything.
pub fn verify_all_manifests(root: &Path) -> Result<Vec<VerifiedFixture>, String> {
    let entries = fs::read_dir(root)
        .map_err(|error| format!("could not read fixture root {}: {error}", root.display()))?;
    let mut directories = Vec::new();
    let mut manifests: BTreeSet<String> = BTreeSet::new();
    for entry in entries {
        let entry = entry.map_err(|error| format!("could not read fixture root: {error}"))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || name.ends_with(".lock") {
            continue;
        }
        let file_type = entry
            .file_type()
            .map_err(|error| format!("could not inspect fixture root entry {name}: {error}"))?;
        if file_type.is_dir() {
            directories.push(name);
        } else if let Some(stem) = name.strip_suffix(MANIFEST_SUFFIX) {
            manifests.insert(stem.to_owned());
        }
    }
    let mut verified = Vec::new();
    for directory in &directories {
        if !manifests.contains(directory) {
            return Err(format!(
                "fixture {} has no manifest",
                root.join(directory).display()
            ));
        }
        let manifest = root.join(format!("{directory}{MANIFEST_SUFFIX}"));
        let data = verify_manifest_data(&root.join(directory), &manifest)?;
        verified.push(VerifiedFixture {
            name: directory.clone(),
            hash: data.hash,
            files: data.files.len(),
        });
    }
    for manifest in &manifests {
        if !directories.contains(manifest) {
            return Err(format!(
                "fixture manifest {} has no matching directory",
                root.join(format!("{manifest}{MANIFEST_SUFFIX}")).display()
            ));
        }
    }
    Ok(verified)
}

/// How a fixture tree was copied to a test directory.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct CopyReport {
    pub files: usize,
    pub linked: usize,
    pub copied: usize,
}

fn copy_dir(src: &Path, dst: &Path, full_copy: bool, report: &mut CopyReport) -> io::Result<()> {
    fs::create_dir_all(dst)?;
    let mut entries: Vec<fs::DirEntry> = fs::read_dir(src)?.collect::<io::Result<_>>()?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&from, &to, full_copy, report)?;
        } else if entry.file_type()?.is_file() {
            report.files += 1;
            if !full_copy && fs::hard_link(&from, &to).is_ok() {
                report.linked += 1;
            } else {
                let bytes = fs::read(&from)?;
                fs::write(&to, bytes)?;
                report.copied += 1;
            }
        }
    }
    Ok(())
}

/// Copies `src` to `dst` using hard links where possible, falling back per file to a
/// real copy (for example when the two paths are on different volumes).
pub fn copy_tree_links(src: &Path, dst: &Path) -> io::Result<CopyReport> {
    let mut report = CopyReport::default();
    copy_dir(src, dst, false, &mut report)?;
    Ok(report)
}

/// Copies `src` to `dst` with independent files for tests that let Git or other tools
/// rewrite files in place.
pub fn copy_tree_full(src: &Path, dst: &Path) -> io::Result<CopyReport> {
    let mut report = CopyReport::default();
    copy_dir(src, dst, true, &mut report)?;
    Ok(report)
}

/// Replaces `path` with an independent copy of its current bytes, breaking a shared
/// hard link before a test edits a file in place. Does nothing when `path` is absent.
pub fn unshare_file(path: &Path) -> io::Result<()> {
    if !path.exists() {
        return Ok(());
    }
    let bytes = fs::read(path)?;
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let temp = parent.join(format!(".eostudio-unshare-{}", unique_suffix()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)?;
    file.write_all(&bytes)?;
    file.flush()?;
    drop(file);
    if let Err(error) = fs::rename(&temp, path) {
        let _ = fs::remove_file(&temp);
        return Err(io::Error::new(
            error.kind(),
            format!("could not replace {}: {error}", path.display()),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(label: &str) -> PathBuf {
        let path =
            std::env::temp_dir().join(format!("eostudio-testdata-{label}-{}", unique_suffix()));
        fs::create_dir_all(&path).expect("temp dir");
        path
    }

    #[test]
    fn tree_hash_detects_changed_bytes_and_missing_files() {
        let root = temp_dir("hash");
        let project = root.join("fixture");
        fs::create_dir_all(project.join("items")).expect("dirs");
        fs::write(project.join("items/sword.toml"), b"name = \"Sword\"\n").expect("write");
        let manifest = root.join("fixture.manifest");
        write_manifest(&project, &manifest).expect("manifest");
        verify_manifest(&project, &manifest).expect("unchanged");

        fs::write(project.join("items/sword.toml"), b"name = \"Axe\"\n").expect("edit");
        let error = verify_manifest(&project, &manifest).expect_err("changed");
        assert!(error.contains("changed items/sword.toml"), "{error}");
        assert!(error.contains("1 changed"), "{error}");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn verify_manifest_names_changed_missing_and_added_files() {
        let root = temp_dir("manifest-diff");
        let project = root.join("fixture");
        fs::create_dir_all(&project).expect("dirs");
        fs::write(project.join("a.toml"), b"one").expect("write");
        fs::write(project.join("b.toml"), b"two").expect("write");
        let manifest = root.join("fixture.manifest");
        write_manifest(&project, &manifest).expect("manifest");
        fs::write(project.join("a.toml"), b"changed").expect("change");
        fs::remove_file(project.join("b.toml")).expect("remove");
        for index in 0..22 {
            fs::write(project.join(format!("c{index:02}.toml")), b"new").expect("add");
        }
        let error = verify_manifest(&project, &manifest).expect_err("changed");
        assert!(
            error.contains("24 files: 1 changed, 1 missing, 22 added"),
            "{error}"
        );
        assert!(error.contains("first 20"), "{error}");
        assert!(error.contains("changed a.toml"), "{error}");
        assert!(error.contains("missing b.toml"), "{error}");
        assert!(error.contains("added c00.toml"), "{error}");
        assert!(error.contains("and 4 more"), "{error}");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn fresh_root_with_unlocked_lease_survives_sweep() {
        let parent = temp_dir("sweep-root");
        let root = parent.join("eostudio-test-fixture-run-fresh");
        fs::create_dir_all(&root).expect("fresh root");
        let lease = root.join(format!("{LEASE_PREFIX}fresh"));
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&lease)
            .expect("create unlocked lease");
        sweep_stale_roots(&parent, "eostudio-test-fixture-run-", &parent.join("keep"));
        assert!(
            root.exists(),
            "fresh root with unlocked lease survives sweep"
        );
        assert!(lease.exists(), "fresh lease file survives sweep");
        let _ = fs::remove_dir_all(parent);
    }

    #[test]
    fn links_are_independent_after_unshare() {
        let root = temp_dir("link");
        let source = root.join("source");
        let copy = root.join("copy");
        fs::create_dir_all(&source).expect("source");
        fs::write(source.join("file.toml"), b"original").expect("write");
        let report = copy_tree_links(&source, &copy).expect("copy");
        assert_eq!(report.linked, 1);
        unshare_file(&copy.join("file.toml")).expect("unshare");
        fs::write(copy.join("file.toml"), b"changed!").expect("edit copy");
        assert_eq!(
            fs::read(source.join("file.toml")).expect("read"),
            b"original"
        );
        let _ = fs::remove_dir_all(root);
    }
}
