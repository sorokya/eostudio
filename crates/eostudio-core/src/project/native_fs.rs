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

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use super::fs::{DirEntry, Fs, FsError, TEMP_FILE_PREFIX};

/// A filesystem backed by `std::fs`.
#[derive(Debug, Clone, Copy, Default)]
pub struct NativeFs;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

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

fn write_atomic(path: &str, bytes: &[u8]) -> Result<(), FsError> {
    let target = Path::new(path);
    let temp = temp_path(target);
    let write_result = (|| -> std::io::Result<()> {
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        let mut file: File = options.open(&temp)?;
        file.write_all(bytes)?;
        // Flush user-space buffers and ask the OS to commit the bytes before
        // the rename makes the new file visible.
        file.flush()?;
        file.sync_all()?;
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

impl Fs for NativeFs {
    fn read(&self, path: &str) -> Result<Vec<u8>, FsError> {
        std::fs::read(Path::new(path)).map_err(|error| map_error(path, error))
    }

    fn write(&self, path: &str, bytes: &[u8]) -> Result<(), FsError> {
        write_atomic(path, bytes)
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
            let metadata = entry.metadata().map_err(|error| map_error(path, error))?;
            out.push(DirEntry {
                name,
                is_dir: metadata.is_dir(),
            });
        }
        out.sort_by(|left, right| left.name.cmp(&right.name));
        Ok(out)
    }

    fn exists(&self, path: &str) -> Result<bool, FsError> {
        Ok(Path::new(path).exists())
    }

    fn remove_file(&self, path: &str) -> Result<(), FsError> {
        std::fs::remove_file(Path::new(path)).map_err(|error| map_error(path, error))
    }
}
