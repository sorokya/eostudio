//! Native `std::fs` implementation of [`Fs`].
//!
//! Compiled only for non-wasm targets so the wasm-clean crates keep no direct
//! filesystem access.
//!
//! Writes are crash-safe: bytes go to a temporary file in the target's own
//! folder, are flushed and synced, and then atomically replace the target. A
//! crash at any moment leaves either the old file or the new one, never a
//! partial file. On Windows a virus scanner or editor can briefly hold the
//! target, so the replace retries a few times before failing with a clear
//! message.

use std::collections::VecDeque;
use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use super::fs::{DirEntry, FileMetadata, Fs, FsError, LinkStatus, TEMP_FILE_PREFIX};

/// A filesystem backed by `std::fs`.
#[derive(Debug, Clone, Copy, Default)]
pub struct NativeFs;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Tests enabled by the app's dev-dependency skip the per-file fsync; release
/// builds never enable the feature.
fn sync_enabled() -> bool {
    !cfg!(feature = "test-no-sync")
}

fn map_error(path: &str, error: std::io::Error) -> FsError {
    match error.kind() {
        std::io::ErrorKind::NotFound => FsError::not_found(path),
        _ => FsError::other(path, error.to_string()),
    }
}

fn temp_path(target: &Path) -> PathBuf {
    let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let name = format!("{TEMP_FILE_PREFIX}{}-{counter}", std::process::id());
    match target.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.join(name),
        _ => PathBuf::from(name),
    }
}

fn replace_with_retries(temp: &Path, target: &Path, target_label: &str) -> Result<(), FsError> {
    // Windows can transiently refuse to replace a file another process has
    // open (a virus scanner, an editor or a Git tool). Retry briefly.
    let delays = [
        Duration::from_millis(10),
        Duration::from_millis(20),
        Duration::from_millis(40),
        Duration::from_millis(80),
        Duration::from_millis(120),
    ];
    let mut last_error = None;
    let attempts = if cfg!(windows) { delays.len() + 1 } else { 2 };
    for attempt in 0..attempts {
        match std::fs::rename(temp, target) {
            Ok(()) => return Ok(()),
            Err(error) => {
                let retryable = cfg!(windows)
                    && matches!(
                        error.kind(),
                        std::io::ErrorKind::PermissionDenied
                            | std::io::ErrorKind::Other
                            | std::io::ErrorKind::Interrupted
                    );
                last_error = Some(error);
                if !retryable || attempt + 1 >= attempts {
                    break;
                }
                std::thread::sleep(delays[attempt.min(delays.len() - 1)]);
            }
        }
    }
    let error = last_error.unwrap_or_else(|| std::io::Error::other("could not replace the file"));
    let message = if cfg!(windows)
        && matches!(
            error.kind(),
            std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::Other
        ) {
        format!("the file is locked by another program; close it and try again ({error})")
    } else {
        error.to_string()
    };
    Err(FsError::other(target_label, message))
}

/// Resolves a symbolic link to the file it points at, so replacing a linked
/// project file updates the target and keeps the link.
fn resolve_write_target(path: &Path) -> PathBuf {
    let Ok(metadata) = std::fs::symlink_metadata(path) else {
        return path.to_path_buf();
    };
    if !metadata.file_type().is_symlink() {
        return path.to_path_buf();
    }
    if let Ok(resolved) = std::fs::canonicalize(path) {
        return resolved;
    }
    match std::fs::read_link(path) {
        Ok(link) if link.is_absolute() => link,
        Ok(link) => path
            .parent()
            .map_or(link.clone(), |parent| parent.join(&link)),
        Err(_) => path.to_path_buf(),
    }
}

fn write_atomic(path: &str, bytes: &[u8], sync: bool) -> Result<(), FsError> {
    let resolved = resolve_write_target(Path::new(path));
    let target = resolved.as_path();
    let temp = temp_path(target);
    let write_result = (|| -> std::io::Result<()> {
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        let mut file: File = options.open(&temp)?;
        file.write_all(bytes)?;
        file.flush()?;
        // Normal saves ask the OS to commit the bytes before the rename makes
        // the new file visible. Bulk writes and test builds skip the per-file
        // fsync.
        if sync && sync_enabled() {
            file.sync_all()?;
        }
        Ok(())
    })();
    if let Err(error) = write_result {
        let _ = std::fs::remove_file(&temp);
        return Err(map_error(
            path,
            std::io::Error::new(error.kind(), format!("writing a temporary file: {error}")),
        ));
    }
    // Keep an existing file's permissions on Unix (umask-created temp files
    // would otherwise change a private project file to 0644 or 0600).
    #[cfg(unix)]
    if let Ok(metadata) = std::fs::metadata(target) {
        let _ = std::fs::set_permissions(&temp, metadata.permissions());
    }
    if let Err(error) = replace_with_retries(&temp, target, path) {
        let _ = std::fs::remove_file(&temp);
        return Err(error);
    }
    Ok(())
}

fn write_error(path: &str, error: std::io::Error) -> FsError {
    map_error(
        path,
        std::io::Error::new(error.kind(), format!("writing a temporary file: {error}")),
    )
}

fn sync_file(path: &Path) -> std::io::Result<()> {
    OpenOptions::new().write(true).open(path)?.sync_all()
}

fn is_reparse_point(metadata: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        metadata.file_type().is_symlink()
            || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    {
        metadata.file_type().is_symlink()
    }
}

fn lexical_normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => out.push(prefix.as_os_str()),
            Component::RootDir => out.push(component.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                let _ = out.pop();
            }
            Component::Normal(part) => out.push(part),
        }
    }
    if out.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        out
    }
}

/// Resolves an output folder path. The output folder itself may be a link the
/// user chose, so existing ancestors (including the folder) are followed.
pub(crate) fn canonicalize_or_normalize(path: &Path) -> PathBuf {
    if let Ok(resolved) = std::fs::canonicalize(path) {
        return resolved;
    }
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    };
    let normalized = lexical_normalize(&absolute);
    let mut existing = normalized.clone();
    let mut suffix: Vec<OsString> = Vec::new();
    while !existing.exists() {
        let Some(name) = existing.file_name().map(OsString::from) else {
            break;
        };
        suffix.push(name);
        if !existing.pop() {
            break;
        }
    }
    let mut out = std::fs::canonicalize(&existing).unwrap_or(existing);
    for part in suffix.iter().rev() {
        out.push(part);
    }
    out
}

fn path_is_within(root: &Path, path: &Path) -> bool {
    #[cfg(windows)]
    {
        let root = root.to_string_lossy().replace('/', "\\").to_lowercase();
        let path = path.to_string_lossy().replace('/', "\\").to_lowercase();
        let root = root.trim_end_matches('\\');
        path == root
            || path
                .strip_prefix(root)
                .is_some_and(|rest| rest.starts_with('\\'))
    }
    #[cfg(not(windows))]
    {
        path.starts_with(root)
    }
}

fn resolve_reparse_target(path: &Path) -> Option<PathBuf> {
    if let Ok(resolved) = std::fs::canonicalize(path) {
        return Some(resolved);
    }
    let link = std::fs::read_link(path).ok()?;
    let joined = if link.is_absolute() {
        link
    } else {
        path.parent()
            .map_or(link.clone(), |parent| parent.join(&link))
    };
    Some(canonicalize_or_normalize(&joined))
}

fn output_link_error(label: &str) -> FsError {
    FsError::other(
        label,
        "the link in the output folder leads outside it and was not followed",
    )
}

fn resolve_output_path(root: &str, relative: &str) -> Result<PathBuf, FsError> {
    let canonical_root = canonicalize_or_normalize(Path::new(root));
    if relative.is_empty() {
        return Ok(canonical_root);
    }
    let parts: Vec<&str> = relative.split('/').collect();
    let mut current = canonical_root.clone();
    for (index, part) in parts.iter().enumerate() {
        let next = current.join(part);
        match std::fs::symlink_metadata(&next) {
            Ok(metadata) => {
                if is_reparse_point(&metadata) {
                    let target = match std::fs::canonicalize(&next) {
                        Ok(resolved) => resolved,
                        Err(_) => match std::fs::read_link(&next) {
                            Ok(link) => {
                                let joined = if link.is_absolute() {
                                    link
                                } else {
                                    next.parent()
                                        .map_or(link.clone(), |parent| parent.join(&link))
                                };
                                canonicalize_or_normalize(&joined)
                            }
                            Err(error) => return Err(map_error(relative, error)),
                        },
                    };
                    if !path_is_within(&canonical_root, &target) {
                        return Err(output_link_error(relative));
                    }
                    current = target;
                } else {
                    current = next;
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                for rest in &parts[index..] {
                    current.push(rest);
                }
                return Ok(current);
            }
            Err(error) => return Err(map_error(relative, error)),
        }
    }
    Ok(current)
}

fn write_bulk_path(target: &Path, label: &str, bytes: &[u8]) -> Result<(), FsError> {
    match OpenOptions::new().write(true).create_new(true).open(target) {
        Ok(mut file) => file
            .write_all(bytes)
            .and_then(|()| file.flush())
            .map_err(|error| map_error(label, error)),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            write_atomic_path(target, label, bytes, false)
        }
        Err(error) => Err(map_error(label, error)),
    }
}

fn write_atomic_path(target: &Path, label: &str, bytes: &[u8], sync: bool) -> Result<(), FsError> {
    let temp = temp_path(target);
    let write_result = (|| -> std::io::Result<()> {
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        let mut file: File = options.open(&temp)?;
        file.write_all(bytes)?;
        file.flush()?;
        if sync && sync_enabled() {
            file.sync_all()?;
        }
        Ok(())
    })();
    if let Err(error) = write_result {
        let _ = std::fs::remove_file(&temp);
        return Err(map_error(
            label,
            std::io::Error::new(error.kind(), format!("writing a temporary file: {error}")),
        ));
    }
    #[cfg(unix)]
    if let Ok(metadata) = std::fs::metadata(target) {
        let _ = std::fs::set_permissions(&temp, metadata.permissions());
    }
    if let Err(error) = replace_with_retries(&temp, target, label) {
        let _ = std::fs::remove_file(&temp);
        return Err(error);
    }
    Ok(())
}

impl Fs for NativeFs {
    fn read(&self, path: &str) -> Result<Vec<u8>, FsError> {
        std::fs::read(Path::new(path)).map_err(|error| map_error(path, error))
    }

    fn write(&self, path: &str, bytes: &[u8]) -> Result<(), FsError> {
        write_atomic(path, bytes, true)
    }

    fn write_bulk(&self, path: &str, bytes: &[u8]) -> Result<(), FsError> {
        // Fresh imports and build output mostly create brand-new files. Write
        // those directly (create_new, no per-file sync): a crash can leave a
        // partial new file, but the new project or build output is incomplete
        // and is thrown away and redone. Existing files still take the atomic
        // temp-file replace path.
        write_bulk_path(Path::new(path), path, bytes)
    }

    fn write_many(&self, writes: &[(&str, &[u8])]) -> Vec<Result<(), FsError>> {
        struct Pending {
            index: usize,
            path: String,
            target: PathBuf,
            temp: PathBuf,
        }

        let mut results: Vec<Result<(), FsError>> = vec![Ok(()); writes.len()];
        let mut pending = Vec::new();
        // Create every temporary file first. No target is touched until its
        // complete temporary file has been flushed and synced.
        for (index, (path, bytes)) in writes.iter().enumerate() {
            let target = resolve_write_target(Path::new(path));
            let temp = temp_path(&target);
            let written = (|| -> std::io::Result<()> {
                let mut options = OpenOptions::new();
                options.write(true).create_new(true);
                let mut file: File = options.open(&temp)?;
                file.write_all(bytes)?;
                file.flush()?;
                Ok(())
            })();
            if let Err(error) = written {
                let _ = std::fs::remove_file(&temp);
                results[index] = Err(write_error(path, error));
                continue;
            }
            pending.push(Pending {
                index,
                path: (*path).to_owned(),
                target,
                temp,
            });
        }

        // Flush the temporary files in parallel. Each target is then replaced
        // atomically in input order, so every file keeps the old-or-new
        // guarantee while the per-file fsync latency is overlapped.
        if !pending.is_empty() && sync_enabled() {
            let mut queue: VecDeque<(usize, PathBuf)> = pending
                .iter()
                .enumerate()
                .map(|(slot, item)| (slot, item.temp.clone()))
                .collect();
            let errors: Vec<Mutex<Option<std::io::Error>>> =
                pending.iter().map(|_| Mutex::new(None)).collect();
            if queue.len() == 1 {
                let (_, temp) = queue.pop_front().expect("one file");
                if let Err(error) = sync_file(&temp) {
                    *errors[0].lock().expect("sync error slot") = Some(error);
                }
            } else {
                let queue = Mutex::new(queue);
                let workers = std::thread::available_parallelism()
                    .map(|count| count.get())
                    .unwrap_or(1)
                    .clamp(2, 8)
                    .min(pending.len());
                std::thread::scope(|scope| {
                    for _ in 0..workers {
                        scope.spawn(|| {
                            loop {
                                let next = {
                                    let mut queue = queue
                                        .lock()
                                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                                    queue.pop_front()
                                };
                                let Some((slot, temp)) = next else {
                                    break;
                                };
                                if let Err(error) = sync_file(&temp) {
                                    *errors[slot]
                                        .lock()
                                        .unwrap_or_else(|poisoned| poisoned.into_inner()) =
                                        Some(error);
                                }
                            }
                        });
                    }
                });
            }
            let sync_errors: Vec<Option<std::io::Error>> = errors
                .into_iter()
                .map(|slot| {
                    slot.into_inner()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                })
                .collect();
            for (item, error) in pending.iter().zip(sync_errors) {
                if let Some(error) = error {
                    let _ = std::fs::remove_file(&item.temp);
                    results[item.index] = Err(write_error(
                        &item.path,
                        std::io::Error::new(
                            error.kind(),
                            format!("writing a temporary file: {error}"),
                        ),
                    ));
                }
            }
        }

        for item in pending {
            if results[item.index].is_err() {
                continue;
            }
            // Keep an existing file's permissions on Unix (umask-created temp
            // files would otherwise change a private project file to 0644 or
            // 0600).
            #[cfg(unix)]
            if let Ok(metadata) = std::fs::metadata(&item.target) {
                let _ = std::fs::set_permissions(&item.temp, metadata.permissions());
            }
            if let Err(error) = replace_with_retries(&item.temp, &item.target, &item.path) {
                let _ = std::fs::remove_file(&item.temp);
                results[item.index] = Err(error);
            }
        }
        results
    }

    fn create_dir_all(&self, path: &str) -> Result<(), FsError> {
        if path.is_empty() {
            return Ok(());
        }
        std::fs::create_dir_all(Path::new(path)).map_err(|error| map_error(path, error))
    }

    fn list_dir(&self, path: &str) -> Result<Vec<DirEntry>, FsError> {
        let dir = if path.is_empty() {
            Path::new(".")
        } else {
            Path::new(path)
        };
        let entries = std::fs::read_dir(dir).map_err(|error| map_error(path, error))?;
        let mut out = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|error| map_error(path, error))?;
            let name = entry.file_name().to_string_lossy().into_owned();
            #[cfg(unix)]
            let (is_link, is_dir) = {
                let file_type = entry.file_type().map_err(|error| map_error(path, error))?;
                let is_link = file_type.is_symlink();
                let is_dir = if is_link {
                    entry
                        .metadata()
                        .map(|metadata| metadata.is_dir())
                        .unwrap_or(false)
                } else {
                    file_type.is_dir()
                };
                (is_link, is_dir)
            };
            #[cfg(not(unix))]
            let (is_link, is_dir) = {
                let link_metadata = std::fs::symlink_metadata(entry.path())
                    .map_err(|error| map_error(path, error))?;
                let is_link = is_reparse_point(&link_metadata);
                let is_dir = if is_link {
                    entry
                        .metadata()
                        .map(|metadata| metadata.is_dir())
                        .unwrap_or(false)
                } else {
                    link_metadata.is_dir()
                };
                (is_link, is_dir)
            };
            out.push(DirEntry {
                name,
                is_dir,
                is_link,
            });
        }
        out.sort_by(|left, right| left.name.cmp(&right.name));
        Ok(out)
    }

    fn exists(&self, path: &str) -> Result<bool, FsError> {
        Ok(Path::new(path).exists())
    }

    fn file_metadata(&self, path: &str) -> Result<FileMetadata, FsError> {
        let metadata =
            std::fs::metadata(Path::new(path)).map_err(|error| map_error(path, error))?;
        let modified_ms = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|duration| duration.as_millis().min(u128::from(u64::MAX)) as u64);
        Ok(FileMetadata {
            is_file: metadata.is_file(),
            is_dir: metadata.is_dir(),
            len: metadata.len(),
            modified_ms,
        })
    }

    fn remove_file(&self, path: &str) -> Result<(), FsError> {
        std::fs::remove_file(Path::new(path)).map_err(|error| map_error(path, error))
    }

    fn link_status(&self, root: &str, path: &str) -> Result<LinkStatus, FsError> {
        let metadata = match std::fs::symlink_metadata(Path::new(path)) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(LinkStatus::NotLink);
            }
            Err(error) => return Err(map_error(path, error)),
        };
        if !is_reparse_point(&metadata) {
            return Ok(LinkStatus::NotLink);
        }
        if self.path_outside_root(root, path)? {
            Ok(LinkStatus::Outside)
        } else {
            Ok(LinkStatus::Inside)
        }
    }

    fn path_outside_root(&self, root: &str, path: &str) -> Result<bool, FsError> {
        let canonical_root = canonicalize_or_normalize(Path::new(root));
        let candidate = Path::new(path);
        let resolved = match std::fs::symlink_metadata(candidate) {
            Ok(metadata) if is_reparse_point(&metadata) => resolve_reparse_target(candidate)
                .unwrap_or_else(|| canonicalize_or_normalize(candidate)),
            Ok(_) => canonicalize_or_normalize(candidate),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                canonicalize_or_normalize(candidate)
            }
            Err(error) => return Err(map_error(path, error)),
        };
        Ok(!path_is_within(&canonical_root, &resolved))
    }

    fn check_output_root(&self, root: &str) -> Result<(), FsError> {
        let canonical = canonicalize_or_normalize(Path::new(root));
        if super::output::contains_git_part(&canonical.to_string_lossy()) {
            return Err(FsError::other(
                root,
                "The output folder cannot be inside a .git folder. Choose another folder, for example build/vanilla.",
            ));
        }
        Ok(())
    }

    fn check_output_path(&self, root: &str, relative: &str) -> Result<(), FsError> {
        resolve_output_path(root, relative).map(|_| ())
    }

    fn create_output_dir_all(&self, root: &str, relative: &str) -> Result<(), FsError> {
        if relative.is_empty() {
            std::fs::create_dir_all(Path::new(root)).map_err(|error| map_error(root, error))
        } else {
            let target = resolve_output_path(root, relative)?;
            std::fs::create_dir_all(&target).map_err(|error| map_error(relative, error))
        }
    }

    fn read_output(&self, root: &str, relative: &str) -> Result<Vec<u8>, FsError> {
        let target = resolve_output_path(root, relative)?;
        std::fs::read(&target).map_err(|error| map_error(relative, error))
    }

    fn write_output_bulk(&self, root: &str, relative: &str, bytes: &[u8]) -> Result<(), FsError> {
        let target = resolve_output_path(root, relative)?;
        write_bulk_path(&target, relative, bytes)
    }

    fn remove_temp_if_stale(
        &self,
        path: &str,
        max_age: std::time::Duration,
    ) -> Result<bool, FsError> {
        let target = Path::new(path);
        let Ok(metadata) = std::fs::metadata(target) else {
            return Ok(false);
        };
        let Ok(modified) = metadata.modified() else {
            return Ok(false);
        };
        let stale = std::time::SystemTime::now()
            .duration_since(modified)
            .is_ok_and(|age| age > max_age);
        if stale {
            match std::fs::remove_file(target) {
                Ok(()) => Ok(true),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
                Err(error) => Err(map_error(path, error)),
            }
        } else {
            Ok(false)
        }
    }
}
