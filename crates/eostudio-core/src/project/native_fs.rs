//! Native `std::fs` implementation of [`Fs`].
//!
//! Compiled only for non-wasm targets so the wasm-clean crates keep no direct
//! filesystem access.

use std::path::Path;

use super::fs::{DirEntry, Fs, FsError};

/// A filesystem backed by `std::fs`.
#[derive(Debug, Clone, Copy, Default)]
pub struct NativeFs;

fn map_error(path: &str, error: std::io::Error) -> FsError {
    match error.kind() {
        std::io::ErrorKind::NotFound => FsError::not_found(path),
        _ => FsError::other(path, error.to_string()),
    }
}

impl Fs for NativeFs {
    fn read(&self, path: &str) -> Result<Vec<u8>, FsError> {
        std::fs::read(Path::new(path)).map_err(|error| map_error(path, error))
    }

    fn write(&self, path: &str, bytes: &[u8]) -> Result<(), FsError> {
        std::fs::write(Path::new(path), bytes).map_err(|error| map_error(path, error))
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
