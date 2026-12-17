//! Errors returned by the git core crate.

use std::path::PathBuf;

use thiserror::Error;

/// An error from a local git operation, semantic diff or network command.
#[derive(Debug, Error)]
pub enum GitError {
    #[error("git error: {0}")]
    Gix(#[from] gix::Error),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("repository has no working tree: {0}")]
    NoWorktree(PathBuf),
    #[error("path `{0}` is not valid UTF-8")]
    NonUtf8Path(PathBuf),
    #[error("invalid input: {0}")]
    InvalidInput(String),
    #[error("project parse failed for `{path}`: {message}")]
    Parse { path: String, message: String },
    #[error("uncommitted changes prevent switching branches:\n{}", .paths.join("\n"))]
    Dirty { paths: Vec<String> },
    #[error("branch `{name}` already exists")]
    BranchExists { name: String },
    #[error("branch `{name}` does not exist")]
    BranchNotFound { name: String },
    #[error("there is no commit at HEAD")]
    NoHead,
    #[error("git {operation} failed ({code:?}): {stderr}")]
    GitCommand {
        operation: &'static str,
        code: Option<i32>,
        stdout: String,
        stderr: String,
    },
}

pub type Result<T> = std::result::Result<T, GitError>;
