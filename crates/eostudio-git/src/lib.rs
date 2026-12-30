//! gix-based status/history/diff, shelling out to `git` for network operations; the id-lock
//! merge driver.
//!
//! Local repository operations use `gix` (status, index staging, commit, branches, history and
//! blob reads). Push, pull and fetch run the system `git` binary so the user's credential
//! helpers and SSH configuration apply (DESIGN.md §6.8, M10 shared decisions).

pub mod diff;
pub mod error;
pub mod lfs;
pub mod map_diff;
pub mod project;
pub mod repo;
pub mod safety;

pub use diff::{
    DiffSide, EditStatus, FieldChange, FileChange, RecordDiff, SemanticDiff, SemanticFileDiff,
    TextDiff, TextDiffLine, TextHunk, TextLineKind, semantic_file_diff,
};
pub use error::{GitError, Result};
pub use map_diff::{
    MapDiff, MapEntityChange, MapEntityKind, MapFieldChange, MapTileChange, diff_maps,
};
pub use project::{PathKind, ProjectPath, display_name, map_path, readable_name};
pub use repo::{
    BranchInfo, BranchList, CommitInfo, ConflictKind, ConflictSide, FileStatus, GitOutput, GitRepo,
    RepoOperation, StageOutcome, StatusKind, UnstageOutcome,
};

#[cfg(test)]
mod tests;
