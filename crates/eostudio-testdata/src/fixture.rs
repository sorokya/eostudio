//! Shared test-project fixture helpers (r2-tests).
//!
//! A fixture is a saved EO Studio project directory that is imported once per test run.
//! Tests copy it with hard links (falling back to ordinary copies across volumes) and
//! leave the fixture itself untouched. Manifests record a content hash so the test run
//! (and `cargo xtask`) can prove the fixture did not change.

use std::collections::BTreeSet;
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

fn root_has_leases(root: &Path) -> bool {
    fs::read_dir(root).is_ok_and(|entries| {
        entries
            .flatten()
            .any(|entry| is_lease_file(&entry.path()) && entry.path().is_file())
    })
}

/// Removes old fixture roots under `parent` whose name starts with `prefix` and whose
/// leases are all free. A short age guard avoids racing a process that has just created
/// its root directory but not yet written its lease file; a root that already has stale
/// lease files is removed immediately.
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
        let leases = root_has_leases(&path);
        let recently_created = entry
            .metadata()
            .and_then(|metadata| metadata.modified())
            .ok()
            .and_then(|modified| SystemTime::now().duration_since(modified).ok())
            .is_some_and(|age| age < Duration::from_secs(5));
        if recently_created && !leases && !root_is_active(&path) {
            continue;
        }
        if !root_is_active(&path) {
            let _ = fs::remove_dir_all(&path);
        }
    }
}

fn fnv_add(mut hash: u64, bytes: &[u8]) -> u64 {
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn hash_dir(dir: &Path, relative: &str, hash: &mut u64, files: &mut usize) -> io::Result<()> {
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
            hash_dir(&entry.path(), &child_relative, hash, files)?;
        } else if file_type.is_file() {
            let bytes = fs::read(entry.path())?;
            *hash = fnv_add(*hash, &(child_relative.len() as u64).to_le_bytes());
            *hash = fnv_add(*hash, child_relative.as_bytes());
            *hash = fnv_add(*hash, &(bytes.len() as u64).to_le_bytes());
            *hash = fnv_add(*hash, &bytes);
            *files += 1;
        }
    }
    Ok(())
}

/// Content hash of every file under `root`, independent of directory iteration order.
///
/// Returns lowercase 16-digit hex and the file count.
pub fn tree_hash(root: &Path) -> io::Result<(String, usize)> {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    let mut files = 0usize;
    hash_dir(root, "", &mut hash, &mut files)?;
    Ok((format!("{hash:016x}"), files))
}

/// Writes `<hash> <files>` to `manifest`, replacing it if needed.
pub fn write_manifest(dir: &Path, manifest: &Path) -> io::Result<(String, usize)> {
    let (hash, files) = tree_hash(dir)?;
    let name = manifest.file_name().map_or_else(
        || "manifest".into(),
        |name| name.to_string_lossy().into_owned(),
    );
    let temp = manifest.with_file_name(format!(".{name}.tmp-{}", unique_suffix()));
    fs::write(&temp, format!("{hash} {files}\n"))?;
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
    Ok((hash, files))
}

fn read_manifest(manifest: &Path) -> Result<(String, usize), String> {
    let text = fs::read_to_string(manifest)
        .map_err(|error| format!("could not read {}: {error}", manifest.display()))?;
    let mut parts = text.split_whitespace();
    let (Some(hash), Some(count), None) = (parts.next(), parts.next(), parts.next()) else {
        return Err(format!(
            "fixture manifest {} is malformed: {text:?}",
            manifest.display()
        ));
    };
    let count = count.parse::<usize>().map_err(|error| {
        format!(
            "fixture manifest {} has invalid file count {count:?}: {error}",
            manifest.display()
        )
    })?;
    Ok((hash.to_owned(), count))
}

/// Checks that `dir` still has the content hash recorded in `manifest`.
pub fn verify_manifest(dir: &Path, manifest: &Path) -> Result<(), String> {
    let (expected_hash, expected_files) = read_manifest(manifest)?;
    let (actual_hash, actual_files) = tree_hash(dir)
        .map_err(|error| format!("could not hash fixture {}: {error}", dir.display()))?;
    if actual_hash != expected_hash || actual_files != expected_files {
        return Err(format!(
            "shared test fixture {} changed: expected {expected_hash} ({} files), found {actual_hash} ({} files); fixture is never modified in place",
            dir.display(),
            expected_files,
            actual_files
        ));
    }
    Ok(())
}

/// Verifies every fixture variant directory under an xtask run root.
pub fn verify_all_manifests(root: &Path) -> Result<(), String> {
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
    for directory in &directories {
        if !manifests.contains(directory) {
            return Err(format!(
                "fixture {} has no manifest",
                root.join(directory).display()
            ));
        }
        verify_manifest(
            &root.join(directory),
            &root.join(format!("{directory}{MANIFEST_SUFFIX}")),
        )?;
    }
    for manifest in &manifests {
        if !directories.contains(manifest) {
            return Err(format!(
                "fixture manifest {} has no matching directory",
                root.join(format!("{manifest}{MANIFEST_SUFFIX}")).display()
            ));
        }
    }
    Ok(())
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
        assert!(verify_manifest(&project, &manifest).is_err());
        let _ = fs::remove_dir_all(root);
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
