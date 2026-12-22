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
    #[error("merge conflict markers are still present in:\n{}", .paths.join("\n"))]
    ConflictMarkers { paths: Vec<String> },
    #[error("conflicts need an explicit choice (Use Mine, Use Theirs or Mark as Resolved):\n{}", .paths.join("\n"))]
    ConflictNeedsChoice { paths: Vec<String> },
    #[error("Git LFS is needed to restore `{path}`; install Git LFS and try again")]
    LfsNeeded { path: String },
    #[error("a {operation} is in progress; finish it in another Git tool before committing")]
    OperationInProgress { operation: String },
    #[error("cannot abort the merge because local changes would be lost in:\n{}", .paths.join("\n"))]
    AbortWouldLoseChanges { paths: Vec<String> },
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
