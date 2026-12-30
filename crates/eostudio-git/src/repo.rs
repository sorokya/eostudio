//! Local repository operations backed by `gix`, and network operations via system `git`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

use gix::bstr::{BStr, BString, ByteSlice};
use gix::index::entry::{Flags, Mode, Stage, Stat};
use gix::objs::tree::EntryKind;
use gix::refs::transaction::{PreviousValue, RefEdit};
use gix::refs::{FullName, Target};

use crate::diff::{DiffSide, SemanticDiff};
use crate::error::{GitError, Result};

/// A commit summary used by history lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitInfo {
    pub id: String,
    pub short_id: String,
    pub summary: String,
    pub message: String,
    pub author_name: String,
    pub author_email: String,
    pub time: i64,
}

/// A local branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchInfo {
    pub name: String,
    pub is_current: bool,
    pub commit: Option<String>,
}

/// Local branches and the current branch (if HEAD is attached).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchList {
    pub current: Option<String>,
    pub branches: Vec<BranchInfo>,
}

/// The kind of a staged or unstaged change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusKind {
    Added,
    Modified,
    Deleted,
    TypeChanged,
}

#[cfg(test)]
thread_local! {
    static INDEX_SORTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn reset_index_sorts_for_test() {
    INDEX_SORTS.with(|sorts| sorts.set(0));
}

#[cfg(test)]
pub(crate) fn index_sorts_for_test() -> usize {
    INDEX_SORTS.with(|sorts| sorts.get())
}

fn sort_index_once(index: &mut gix::index::File) {
    index.sort_entries();
    #[cfg(test)]
    INDEX_SORTS.with(|sorts| sorts.set(sorts.get() + 1));
}

/// The kind of merge conflict recorded in the index stages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictKind {
    BothModified,
    BothAdded,
    DeletedByUs,
    DeletedByThem,
    BothDeleted,
    AddedByUs,
    AddedByThem,
    Other,
}

/// Which side of a conflicted file to keep.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictSide {
    Mine,
    Theirs,
}

/// What a staging operation did, including conflicted files it refused because
/// they still contain conflict markers or need an explicit choice.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StageOutcome {
    pub staged: Vec<String>,
    pub refused_conflict_markers: Vec<String>,
    pub refused_conflicts: Vec<String>,
}

impl StageOutcome {
    pub fn is_empty(&self) -> bool {
        self.staged.is_empty()
            && self.refused_conflict_markers.is_empty()
            && self.refused_conflicts.is_empty()
    }
}

/// What an unstage operation did, including conflicted paths it skipped.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UnstageOutcome {
    pub unstaged: Vec<String>,
    pub skipped_conflicted: Vec<String>,
}

/// An operation in progress in the repository, read from its state files.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum RepoOperation {
    #[default]
    None,
    Merge {
        heads: Vec<String>,
        message: String,
    },
    Rebase,
    CherryPick,
    Revert,
}

impl RepoOperation {
    pub fn merge_in_progress(&self) -> bool {
        matches!(self, Self::Merge { .. })
    }

    pub fn in_progress(&self) -> bool {
        !matches!(self, Self::None)
    }

    /// Plain name for a commit-blocking operation, if any.
    pub fn blocking_name(&self) -> Option<&'static str> {
        match self {
            Self::None | Self::Merge { .. } => None,
            Self::Rebase => Some("rebase"),
            Self::CherryPick => Some("cherry-pick"),
            Self::Revert => Some("revert"),
        }
    }

    pub fn merge_heads(&self) -> &[String] {
        match self {
            Self::Merge { heads, .. } => heads,
            _ => &[],
        }
    }

    pub fn merge_message(&self) -> Option<&str> {
        match self {
            Self::Merge { message, .. } if !message.is_empty() => Some(message),
            _ => None,
        }
    }
}

/// A single path's git status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileStatus {
    pub path: String,
    /// Change in `HEAD` vs the index (`git status` column 1).
    pub staged: Option<StatusKind>,
    /// Change in the index vs the working tree (`git status` column 2).
    pub unstaged: Option<StatusKind>,
    /// The path is untracked.
    pub untracked: bool,
    /// The path has unresolved conflict stages in the index.
    pub conflicted: bool,
    /// What kind of conflict the index stages describe, when conflicted.
    pub conflict_kind: Option<ConflictKind>,
    /// Whether a conflicted blob looks binary (contains NUL in its first bytes).
    pub binary: bool,
}

impl FileStatus {
    pub fn is_staged(&self) -> bool {
        self.staged.is_some()
    }

    pub fn is_unstaged(&self) -> bool {
        self.unstaged.is_some()
    }

    pub fn is_dirty(&self) -> bool {
        self.staged.is_some() || self.unstaged.is_some() || self.conflicted || self.untracked
    }
}

/// Output and progress lines from a system `git` network operation.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GitOutput {
    pub stdout: String,
    pub stderr: String,
    /// Non-empty lines from stdout and stderr, in order, for the Output pane.
    pub lines: Vec<String>,
}

impl GitOutput {
    /// All captured output as a single readable block.
    pub fn text(&self) -> String {
        let mut out = String::new();
        if !self.stdout.is_empty() {
            out.push_str(&self.stdout);
        }
        if !self.stderr.is_empty() {
            if !out.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
            out.push_str(&self.stderr);
        }
        out
    }
}

type PendingIndexEntry = Option<(gix::ObjectId, Stat, Mode)>;
type ResolvedBlob = Option<(gix::ObjectId, Mode, Vec<u8>)>;
type RestoredBlob = Option<(Mode, Vec<u8>)>;

/// Removes `[filter "<name>"]` sections that come from the repository itself
/// (local and worktree config, and files included from them), so gix's
/// automatic status and diff reads cannot start repository-configured filter
/// programs. The user's own global filters stay. The `lfs` filter is handled
/// without starting a program by comparing the pointer's sha256 and size.
fn remove_filter_driver_sections(repo: &mut gix::Repository) -> Result<()> {
    use gix::config::Source;
    let mut snapshot = repo.config_snapshot_mut();
    let ids: Vec<gix::config::file::SectionId> = snapshot
        .sections_and_ids()
        .filter(|(section, _)| {
            section.header().name() == b"filter".as_bstr()
                && matches!(section.meta().source, Source::Local | Source::Worktree)
        })
        .map(|(_, id)| id)
        .collect();
    for id in ids {
        snapshot.remove_section_by_id(id);
    }
    let lfs_ids: Vec<gix::config::file::SectionId> = snapshot
        .sections_and_ids()
        .filter(|(section, _)| {
            section.header().name() == b"filter".as_bstr()
                && section.header().subsection_name() == Some(b"lfs".as_bstr())
        })
        .map(|(_, id)| id)
        .collect();
    for id in lfs_ids {
        if let Some(mut section) = snapshot.section_mut_by_id(id) {
            section.remove("clean");
            section.remove("smudge");
            section.remove("process");
        }
    }
    snapshot.commit()?;
    Ok(())
}

/// A git repository opened with `gix`.
pub struct GitRepo {
    repo: gix::Repository,
    /// A second view of the same repository with filter driver commands
    /// removed, used for automatic status and diff reads so repository config
    /// cannot start programs merely by opening a view.
    read_repo: gix::Repository,
    root: PathBuf,
}

impl GitRepo {
    /// Opens the repository whose working tree or git directory is `path`.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let repo = gix::open(path.as_ref().to_path_buf())?;
        Self::from_gix(repo, path.as_ref())
    }

    /// Discovers the repository containing `path`, searching parent directories.
    pub fn discover(path: impl AsRef<Path>) -> Result<Self> {
        let repo = gix::discover(&path)?;
        Self::from_gix(repo, path.as_ref())
    }

    fn from_gix(repo: gix::Repository, requested: &Path) -> Result<Self> {
        let root = repo
            .workdir()
            .map(Path::to_path_buf)
            .ok_or_else(|| GitError::NoWorktree(requested.to_path_buf()))?;
        let mut read_repo = gix::open(&root)?;
        remove_filter_driver_sections(&mut read_repo)?;
        Ok(Self {
            repo,
            read_repo,
            root,
        })
    }

    /// The repository working tree root.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The `.git` directory (or git directory for a linked worktree).
    pub fn git_dir(&self) -> &Path {
        self.repo.git_dir()
    }

    /// Access the underlying `gix` repository for advanced callers.
    pub fn gix(&self) -> &gix::Repository {
        &self.repo
    }

    /// Configured remote names, sorted. Empty when the repository has no remote.
    pub fn remotes(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .repo
            .remote_names()
            .into_iter()
            .map(|name| name.to_string())
            .collect();
        names.sort();
        names
    }

    /// Returns whether any tracked/untracked change is present, ignoring untracked files.
    pub fn is_dirty(&self) -> Result<bool> {
        Ok(self
            .status()?
            .iter()
            .any(|entry| entry.staged.is_some() || entry.unstaged.is_some() || entry.conflicted))
    }

    /// Returns all changed, untracked and conflicted paths, sorted by path.
    pub fn status(&self) -> Result<Vec<FileStatus>> {
        let mut entries: BTreeMap<String, FileStatus> = BTreeMap::new();
        let read_repo = &self.read_repo;

        let mut iter = read_repo
            .status(gix::progress::Discard)?
            .untracked_files(gix::status::UntrackedFiles::Files)
            .index_worktree_rewrites(None)
            .tree_index_track_renames(gix::status::tree_index::TrackRenames::Disabled)
            .into_iter(Vec::new())?;

        for item in &mut iter {
            let item = item?;
            match item {
                gix::status::Item::TreeIndex(change) => {
                    use gix::diff::index::ChangeRef;
                    match change {
                        ChangeRef::Addition { location, .. } => {
                            update_status(&mut entries, &lossy(location.as_ref()), |status| {
                                status.staged = Some(StatusKind::Added);
                            });
                        }
                        ChangeRef::Deletion { location, .. } => {
                            update_status(&mut entries, &lossy(location.as_ref()), |status| {
                                status.staged = Some(StatusKind::Deleted);
                            });
                        }
                        ChangeRef::Modification {
                            location,
                            previous_entry_mode,
                            entry_mode,
                            ..
                        } => {
                            let kind = if index_mode_kind(previous_entry_mode)
                                != index_mode_kind(entry_mode)
                            {
                                StatusKind::TypeChanged
                            } else {
                                StatusKind::Modified
                            };
                            update_status(&mut entries, &lossy(location.as_ref()), |status| {
                                status.staged = Some(kind);
                            });
                        }
                        ChangeRef::Rewrite { location, copy, .. } => {
                            // Rename tracking is disabled for status; treat as add if it appears.
                            let _ = copy;
                            update_status(&mut entries, &lossy(location.as_ref()), |status| {
                                status.staged = Some(StatusKind::Added);
                            });
                        }
                    }
                }
                gix::status::Item::IndexWorktree(item) => {
                    use gix::status::index_worktree::Item as Iw;
                    use gix::status::plumbing::index_as_worktree::{Change, EntryStatus};
                    match item {
                        Iw::Modification {
                            rela_path, status, ..
                        } => {
                            let path = lossy_b(&rela_path);
                            match status {
                                EntryStatus::Conflict { .. } => {
                                    update_status(&mut entries, &path, |entry| {
                                        entry.conflicted = true;
                                        entry.unstaged = None;
                                    });
                                }
                                EntryStatus::Change(change) => {
                                    let kind = match change {
                                        Change::Removed => StatusKind::Deleted,
                                        Change::Type { .. } => StatusKind::TypeChanged,
                                        Change::Modification { .. }
                                        | Change::SubmoduleModification(_) => StatusKind::Modified,
                                    };
                                    update_status(&mut entries, &path, |entry| {
                                        entry.unstaged = Some(kind);
                                    });
                                }
                                EntryStatus::NeedsUpdate(_) | EntryStatus::IntentToAdd => {}
                            }
                        }
                        Iw::DirectoryContents { entry, .. } => {
                            if matches!(entry.status, gix::dir::entry::Status::Untracked) {
                                let path = lossy_b(&entry.rela_path);
                                update_status(&mut entries, &path, |entry| {
                                    entry.untracked = true;
                                });
                            }
                        }
                        Iw::Rewrite {
                            dirwalk_entry,
                            source,
                            ..
                        } => {
                            // Index-worktree rewrite tracking is disabled, but handle it defensively.
                            let source_path = lossy(source.rela_path());
                            update_status(&mut entries, &source_path, |entry| {
                                entry.unstaged = Some(StatusKind::Deleted);
                            });
                            let dest_path = lossy_b(&dirwalk_entry.rela_path);
                            update_status(&mut entries, &dest_path, |entry| {
                                entry.untracked = true;
                            });
                        }
                    }
                }
            }
        }

        // Make sure conflicted index stages are reported even if the status walker did not
        // emit them (for example a merge with no worktree change on our side).
        let mut conflicts: BTreeMap<String, ConflictStages> = BTreeMap::new();
        if let Some(index) = read_repo.try_index()? {
            for entry in index.entries() {
                if entry.stage() != Stage::Unconflicted {
                    let path = lossy(entry.path(&index));
                    let stages = conflicts.entry(path).or_default();
                    match entry.stage() {
                        Stage::Base => stages.base = Some(entry.id),
                        Stage::Ours => stages.ours = Some(entry.id),
                        Stage::Theirs => stages.theirs = Some(entry.id),
                        Stage::Unconflicted => {}
                    }
                }
            }
        }
        for (path, stages) in conflicts {
            let kind = stages.kind();
            let binary = stages.ids().into_iter().any(|id| self.blob_is_binary(id));
            update_status(&mut entries, &path, |status| {
                status.conflicted = true;
                // A conflicted path is tracked in the index even when the
                // status walker also saw its worktree file as untracked.
                status.untracked = false;
                status.conflict_kind = Some(kind);
                status.binary = binary;
                status.unstaged = None;
            });
        }

        // gix's fast status path marks a file modified on a size mismatch without
        // running the clean filter. A CRLF checkout under core.autocrlf (or an
        // LFS/attribute filter) can change the size while the repository blob is
        // identical. Re-check those paths through the clean filter.
        let modified_paths: Vec<String> = entries
            .values()
            .filter(|status| status.unstaged == Some(StatusKind::Modified) && !status.conflicted)
            .map(|status| status.path.clone())
            .collect();
        if !modified_paths.is_empty() {
            let index = self.open_index()?;
            let state: &gix::index::State = &index;
            let auto_crlf = auto_crlf_enabled(read_repo);
            let has_attributes =
                repo_has_attribute_rules(read_repo, &self.root, state, &modified_paths);
            if auto_crlf || has_attributes {
                let mut index_entries: BTreeMap<String, (gix::ObjectId, Mode)> = BTreeMap::new();
                for entry in state
                    .entries()
                    .iter()
                    .filter(|entry| entry.stage() == Stage::Unconflicted)
                {
                    index_entries.insert(lossy(entry.path(state)), (entry.id, entry.mode));
                }
                let (mut pipeline, filter_index) = read_repo.filter_pipeline(None)?;
                let filter_state: &gix::index::State = &filter_index;
                let mut attributes = if has_attributes {
                    Some(read_repo.attributes_only(
                        &index,
                        gix::worktree::stack::state::attributes::Source::WorktreeThenIdMapping,
                    )?)
                } else {
                    None
                };
                let mut attr_outcome = gix::attrs::search::Outcome::default();
                attr_outcome.initialize_with_selection(
                    &Default::default(),
                    [
                        "crlf",
                        "ident",
                        "filter",
                        "eol",
                        "text",
                        "working-tree-encoding",
                    ],
                );
                for path in modified_paths {
                    let Some(&(id, mode)) = index_entries.get(&path) else {
                        continue;
                    };
                    if mode.contains(Mode::SYMLINK) {
                        continue;
                    }
                    let filter = if let Some(attributes) = attributes.as_mut() {
                        clean_filter_check(attributes, &mut attr_outcome, &path, mode, auto_crlf)
                    } else if auto_crlf {
                        FilterCheck::Convert
                    } else {
                        FilterCheck::NoConversion
                    };
                    let full = self.root.join(&path);
                    if crate::safety::path_is_outside_project(&self.root, &full) {
                        continue;
                    }
                    match filter {
                        FilterCheck::NoConversion | FilterCheck::ExternalFilter => continue,
                        FilterCheck::Lfs => {
                            let Ok(raw) = std::fs::read(&full) else {
                                continue;
                            };
                            let Ok(blob) = read_repo.find_blob(id) else {
                                continue;
                            };
                            if (raw == blob.data || crate::lfs::matches(&blob.data, &raw))
                                && let Some(entry) = entries.get_mut(&path)
                            {
                                entry.unstaged = None;
                            }
                            continue;
                        }
                        FilterCheck::Convert => {}
                    }
                    let Ok(raw) = std::fs::read(&full) else {
                        continue;
                    };
                    let Ok(cleaned) =
                        clean_through_pipeline(&mut pipeline, filter_state, &path, &raw)
                    else {
                        continue;
                    };
                    let Ok(blob) = read_repo.find_blob(id) else {
                        continue;
                    };
                    if cleaned.as_slice() == blob.data.as_slice()
                        && let Some(entry) = entries.get_mut(&path)
                    {
                        entry.unstaged = None;
                    }
                }
                entries.retain(|_, status| {
                    status.staged.is_some()
                        || status.unstaged.is_some()
                        || status.conflicted
                        || status.untracked
                });
            }
        }

        Ok(entries.into_values().collect())
    }

    fn blob_is_binary(&self, id: gix::ObjectId) -> bool {
        self.read_repo
            .find_blob(id)
            .map(|blob| looks_binary(&blob.data) || is_lfs_pointer(&blob.data))
            .unwrap_or(false)
    }

    /// Reads the repository state files to detect a merge, rebase, cherry-pick or revert.
    pub fn operation_state(&self) -> Result<RepoOperation> {
        let git_dir = self.git_dir();
        if git_dir.join("rebase-merge").is_dir() || git_dir.join("rebase-apply").is_dir() {
            return Ok(RepoOperation::Rebase);
        }
        if git_dir.join("CHERRY_PICK_HEAD").is_file() {
            return Ok(RepoOperation::CherryPick);
        }
        if git_dir.join("REVERT_HEAD").is_file() {
            return Ok(RepoOperation::Revert);
        }
        let merge_head = git_dir.join("MERGE_HEAD");
        if merge_head.is_file() {
            let text = std::fs::read_to_string(&merge_head)?;
            let heads: Vec<String> = text
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .map(str::to_owned)
                .collect();
            let message = std::fs::read_to_string(git_dir.join("MERGE_MSG"))
                .unwrap_or_default()
                .trim_end()
                .to_owned();
            return Ok(RepoOperation::Merge { heads, message });
        }
        Ok(RepoOperation::None)
    }

    /// Stages one or more paths (files or directories) from the working tree.
    ///
    /// Conflicted files that still contain conflict markers, or conflicts that
    /// need an explicit choice (binary or delete/modify), are refused after any
    /// other paths in the batch have been staged. Call [`Self::stage_checked`]
    /// to inspect a partial outcome.
    pub fn stage(&self, paths: &[&str]) -> Result<()> {
        let outcome = self.stage_checked(paths)?;
        if !outcome.refused_conflict_markers.is_empty() {
            return Err(GitError::ConflictMarkers {
                paths: outcome.refused_conflict_markers,
            });
        }
        if !outcome.refused_conflicts.is_empty() {
            return Err(GitError::ConflictNeedsChoice {
                paths: outcome.refused_conflicts,
            });
        }
        Ok(())
    }

    /// Stages one or more paths, returning which paths were staged and which
    /// conflicts were refused. Only text conflicts whose markers were removed
    /// may be staged implicitly; binary and delete/modify conflicts need
    /// [`Self::mark_resolved`].
    pub fn stage_checked(&self, paths: &[&str]) -> Result<StageOutcome> {
        self.stage_impl(paths, false)
    }

    /// Explicitly marks a conflicted path as resolved, staging whatever is on
    /// disk (including a deleted file or binary image). Text files that still
    /// contain conflict markers are still refused.
    pub fn mark_resolved(&self, path: &str) -> Result<StageOutcome> {
        self.stage_impl(&[path], true)
    }

    fn stage_impl(&self, paths: &[&str], mark_resolved: bool) -> Result<StageOutcome> {
        let mut outcome = StageOutcome::default();
        if paths.is_empty() {
            return Ok(outcome);
        }
        let mut files = BTreeSet::new();
        for path in paths {
            let relative = normalize_repo_path(path);
            let full = self.root.join(&relative);
            match std::fs::symlink_metadata(&full) {
                Ok(meta) if meta.is_dir() => {
                    collect_worktree_files(&self.root, &relative, &mut files)?;
                }
                Ok(_) => {
                    files.insert(relative);
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    // Staging a deleted path removes it from the index.
                    files.insert(relative);
                }
                Err(error) => return Err(error.into()),
            }
        }

        let index = self.index_for_update()?;
        let conflicts = conflict_stages_from_index(&index);
        let mut refused_markers = BTreeSet::new();
        let mut refused_conflicts = BTreeSet::new();
        let mut pending: Vec<(String, PendingIndexEntry)> = Vec::new();
        {
            let (mut pipeline, filter_index) = self.repo.filter_pipeline(None)?;
            let filter_state: &gix::index::State = &filter_index;
            for path in files {
                let full = self.root.join(&path);
                let meta = match std::fs::symlink_metadata(&full) {
                    Ok(meta) => Some(meta),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
                    Err(error) => return Err(error.into()),
                };
                if let Some(stages) = conflicts.get(&path) {
                    let kind = stages.kind();
                    let binary = stages.ids().into_iter().any(|id| self.blob_is_binary(id));
                    let text_conflict = matches!(
                        kind,
                        ConflictKind::BothModified
                            | ConflictKind::BothAdded
                            | ConflictKind::AddedByUs
                            | ConflictKind::AddedByThem
                    );
                    if !mark_resolved && (!text_conflict || binary) {
                        refused_conflicts.insert(path);
                        continue;
                    }
                    if let Some(meta) = &meta
                        && meta.is_file()
                    {
                        let raw = std::fs::read(&full)?;
                        if has_conflict_markers(&raw) {
                            refused_markers.insert(path);
                            continue;
                        }
                    } else if !mark_resolved {
                        // A missing working file needs an explicit choice even for a
                        // text conflict, rather than silently staging a deletion.
                        refused_conflicts.insert(path);
                        continue;
                    }
                }
                let converted = match meta {
                    Some(meta) if meta.is_dir() => continue,
                    Some(meta) => {
                        if !meta.file_type().is_symlink()
                            && crate::safety::path_is_outside_project(&self.root, &full)
                        {
                            return Err(GitError::InvalidInput(format!(
                                "`{path}` leads outside the project and was not read"
                            )));
                        }
                        let mode = file_mode(&meta);
                        let bytes = if meta.file_type().is_symlink() {
                            let target = std::fs::read_link(&full)?;
                            target.as_os_str().as_encoded_bytes().to_vec()
                        } else {
                            let raw = std::fs::read(&full)?;
                            clean_through_pipeline(&mut pipeline, filter_state, &path, &raw)?
                        };
                        let blob = self.repo.write_blob(&bytes)?.detach();
                        let stat = git_stat(&full)?;
                        Some((blob, stat, mode))
                    }
                    None => None,
                };
                pending.push((path, converted));
            }
        }
        outcome.refused_conflict_markers = refused_markers.into_iter().collect();
        outcome.refused_conflicts = refused_conflicts.into_iter().collect();
        if pending.is_empty() {
            return Ok(outcome);
        }

        // All conversions succeeded: update the index once, in one pass.
        let mut index = index;
        let pending_paths: BTreeSet<String> =
            pending.iter().map(|(path, _)| path.clone()).collect();
        index.remove_entries(|_, current, _| {
            std::str::from_utf8(current).is_ok_and(|path| pending_paths.contains(path))
        });
        for (path, entry) in pending {
            if let Some((blob, stat, mode)) = entry {
                let path_bstr = BStr::new(path.as_bytes());
                index.dangerously_push_entry(stat, blob, Flags::empty(), mode, path_bstr);
            }
            outcome.staged.push(path);
        }
        sort_index_once(&mut index);
        write_index(&mut index)?;
        Ok(outcome)
    }

    /// Unstages paths, resetting index entries to `HEAD` (or removing them for a new repo).
    /// Conflicted paths are skipped, including when a parent folder is named.
    pub fn unstage(&self, paths: &[&str]) -> Result<UnstageOutcome> {
        let mut outcome = UnstageOutcome::default();
        if paths.is_empty() {
            return Ok(outcome);
        }
        let mut matchers: Vec<String> =
            paths.iter().map(|path| normalize_repo_path(path)).collect();
        matchers.sort();
        let mut index = self.index_for_update()?;
        let matches_path = |path: &str| {
            matchers
                .iter()
                .any(|matcher| path == matcher || path.starts_with(&format!("{matcher}/")))
        };
        let skipped: BTreeSet<String> = index
            .entries()
            .iter()
            .filter(|entry| entry.stage() != Stage::Unconflicted)
            .map(|entry| lossy(entry.path(&index)))
            .filter(|path| matches_path(path))
            .collect();
        let mut to_unstage: BTreeSet<String> = index
            .entries()
            .iter()
            .map(|entry| lossy(entry.path(&index)))
            .filter(|path| matches_path(path) && !skipped.contains(path))
            .collect();
        let head_tree = match self.repo.head()? {
            head if head.is_unborn() => None,
            head => {
                let commit_id = head.id().ok_or(GitError::NoHead)?.detach();
                let commit = self.repo.find_commit(commit_id)?;
                Some(commit.tree()?)
            }
        };
        if let Some(tree) = &head_tree {
            let mut head_blobs = BTreeMap::new();
            collect_tree_blobs(&self.repo, tree, "", &mut head_blobs)?;
            for path in head_blobs.keys() {
                if matches_path(path) && !skipped.contains(path) {
                    to_unstage.insert(path.clone());
                }
            }
        }
        outcome.skipped_conflicted = skipped.into_iter().collect();
        if to_unstage.is_empty() {
            return Ok(outcome);
        }
        index.remove_entries(|_, current, _| {
            std::str::from_utf8(current).is_ok_and(|path| to_unstage.contains(path))
        });
        if let Some(tree) = &head_tree {
            for path in &to_unstage {
                let Some(entry) = tree.lookup_entry_by_path(path)? else {
                    continue;
                };
                let mode = index_mode(entry.mode().kind());
                let path_bstr = BStr::new(path.as_bytes());
                index.dangerously_push_entry(
                    Stat::default(),
                    entry.object_id(),
                    Flags::empty(),
                    mode,
                    path_bstr,
                );
            }
        }
        outcome.unstaged = to_unstage.into_iter().collect();
        sort_index_once(&mut index);
        write_index(&mut index)?;
        Ok(outcome)
    }

    /// Resolves one conflicted path by keeping `side`, writing that version to the
    /// working tree (or deleting the file when that side deleted it) and staging it.
    pub fn resolve_conflict(&self, path: &str, side: ConflictSide) -> Result<()> {
        let path = normalize_repo_path(path);
        self.resolve_conflicts(&[(path, side)])
    }

    /// Resolves every conflicted path by keeping `side`. Returns the resolved paths.
    pub fn resolve_all_conflicts(&self, side: ConflictSide) -> Result<Vec<String>> {
        let index = self.open_index()?;
        let paths: Vec<String> = conflicted_paths(&index);
        let choices: Vec<(String, ConflictSide)> =
            paths.iter().map(|path| (path.clone(), side)).collect();
        self.resolve_conflicts(&choices)?;
        Ok(paths)
    }

    fn resolve_conflicts(&self, choices: &[(String, ConflictSide)]) -> Result<()> {
        if choices.is_empty() {
            return Ok(());
        }
        let mut index = self.index_for_update()?;
        let mut selected: Vec<(String, Option<(gix::ObjectId, Mode)>)> = Vec::new();
        for (path, side) in choices {
            let path = normalize_repo_path(path);
            let path_bstr = BStr::new(path.as_bytes());
            let wanted_stage = match side {
                ConflictSide::Mine => Stage::Ours,
                ConflictSide::Theirs => Stage::Theirs,
            };
            let mut chosen = None;
            let mut conflicted = false;
            for entry in index.entries() {
                if entry.path(&index) != path_bstr {
                    continue;
                }
                if entry.stage() != Stage::Unconflicted {
                    conflicted = true;
                }
                if entry.stage() == wanted_stage {
                    chosen = Some((entry.id, entry.mode));
                }
            }
            if !conflicted {
                return Err(GitError::InvalidInput(format!(
                    "path `{path}` is not in conflict"
                )));
            }
            selected.push((path, chosen));
        }
        // Convert every chosen blob before writing any file or changing the index.
        let mut resolved: Vec<(String, ResolvedBlob)> = Vec::new();
        {
            let (mut pipeline, _) = self.repo.filter_pipeline(None)?;
            for (path, chosen) in selected {
                let plan = match chosen {
                    Some((id, mode)) => {
                        let blob = self.repo.find_blob(id)?;
                        let bytes = smudge_through_pipeline(&mut pipeline, &path, &blob.data)?;
                        self.guard_lfs_pointer(&path, &bytes)?;
                        Some((id, mode, bytes))
                    }
                    None => None,
                };
                resolved.push((path, plan));
            }
        }
        let paths: BTreeSet<String> = resolved.iter().map(|(path, _)| path.clone()).collect();
        index.remove_entries(|_, current, _| {
            std::str::from_utf8(current).is_ok_and(|path| paths.contains(path))
        });
        for (path, plan) in resolved {
            let full = self.root.join(&path);
            match plan {
                Some((id, mode, bytes)) => {
                    write_worktree_file(&self.root, &full, &bytes, mode)?;
                    let stat = git_stat(&full)?;
                    let path_bstr = BStr::new(path.as_bytes());
                    index.dangerously_push_entry(stat, id, Flags::empty(), mode, path_bstr);
                }
                None => match std::fs::remove_file(&full) {
                    Ok(()) => prune_empty_parents(&self.root, &full),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => return Err(error.into()),
                },
            }
        }
        sort_index_once(&mut index);
        write_index(&mut index)?;
        Ok(())
    }

    /// Puts paths back to their state in the last commit, deleting untracked files.
    pub fn discard(&self, paths: &[&str]) -> Result<()> {
        if paths.is_empty() {
            return Ok(());
        }
        let head_tree = match self.repo.head()? {
            head if head.is_unborn() => None,
            head => {
                let commit_id = head.id().ok_or(GitError::NoHead)?.detach();
                let commit = self.repo.find_commit(commit_id)?;
                Some(commit.tree()?)
            }
        };
        let paths: BTreeSet<String> = paths.iter().map(|path| normalize_repo_path(path)).collect();
        // Convert every replacement before writing any file or changing the index.
        let mut plans: Vec<(String, ResolvedBlob)> = Vec::new();
        {
            let (mut pipeline, _) = self.repo.filter_pipeline(None)?;
            for path in &paths {
                let head_entry = match &head_tree {
                    Some(tree) => tree.lookup_entry_by_path(path)?,
                    None => None,
                };
                let plan = match head_entry {
                    Some(entry) if entry.mode().is_blob() => {
                        let blob = self.repo.find_blob(entry.object_id())?;
                        let mode = index_mode(entry.mode().kind());
                        let bytes = smudge_through_pipeline(&mut pipeline, path, &blob.data)?;
                        self.guard_lfs_pointer(path, &bytes)?;
                        Some((entry.object_id(), mode, bytes))
                    }
                    _ => None,
                };
                plans.push((path.clone(), plan));
            }
        }
        let mut index = self.index_for_update()?;
        index.remove_entries(|_, current, _| {
            std::str::from_utf8(current).is_ok_and(|path| paths.contains(path))
        });
        for (path, plan) in plans {
            let full = self.root.join(&path);
            match plan {
                Some((id, mode, bytes)) => {
                    write_worktree_file(&self.root, &full, &bytes, mode)?;
                    let stat = git_stat(&full)?;
                    let path_bstr = BStr::new(path.as_bytes());
                    index.dangerously_push_entry(stat, id, Flags::empty(), mode, path_bstr);
                }
                None => {
                    remove_worktree_path(&self.root, &full)?;
                }
            }
        }
        sort_index_once(&mut index);
        write_index(&mut index)?;
        Ok(())
    }

    /// Restores the repository to the state before a conflicted merge started.
    ///
    /// Untracked files and unrelated local edits are left alone. If a file that
    /// the merge touched has local edits that aborting would destroy, the abort is
    /// refused before anything is changed.
    pub fn abort_merge(&self) -> Result<()> {
        let operation = self.operation_state()?;
        let RepoOperation::Merge { .. } = operation else {
            return Err(GitError::InvalidInput("no merge is in progress".to_owned()));
        };
        let head_commit_id = self.repo.head()?.id().ok_or(GitError::NoHead)?.detach();
        let head_commit = self.repo.find_commit(head_commit_id)?;
        let head_tree = head_commit.tree()?;
        let head_tree_id = head_commit.tree_id()?.detach();
        let mut head_blobs = BTreeMap::new();
        collect_tree_blobs(&self.repo, &head_tree, "", &mut head_blobs)?;

        let index = self.open_index()?;
        let mut conflict_stages: BTreeMap<String, ConflictStages> = BTreeMap::new();
        let mut index_ids: BTreeMap<String, gix::ObjectId> = BTreeMap::new();
        for entry in index.entries() {
            let path = lossy(entry.path(&index));
            match entry.stage() {
                Stage::Unconflicted => {
                    index_ids.insert(path, entry.id);
                }
                Stage::Base => conflict_stages.entry(path).or_default().base = Some(entry.id),
                Stage::Ours => conflict_stages.entry(path).or_default().ours = Some(entry.id),
                Stage::Theirs => conflict_stages.entry(path).or_default().theirs = Some(entry.id),
            }
        }
        let mut affected = BTreeSet::new();
        for (path, id) in &index_ids {
            if head_blobs.get(path) != Some(id) {
                affected.insert(path.clone());
            }
        }
        for path in head_blobs.keys() {
            if !index_ids.contains_key(path) {
                affected.insert(path.clone());
            }
        }
        for path in conflict_stages.keys() {
            affected.insert(path.clone());
        }

        let statuses = self.status()?;
        let untracked: BTreeSet<String> = statuses
            .iter()
            .filter(|entry| entry.untracked && !entry.conflicted)
            .map(|entry| entry.path.clone())
            .collect();
        let merge_head_time = std::fs::metadata(self.git_dir().join("MERGE_HEAD"))
            .and_then(|meta| meta.modified())
            .ok();
        let mut refused = Vec::new();
        {
            let (mut pipeline, filter_index) = self.repo.filter_pipeline(None)?;
            let filter_state: &gix::index::State = &filter_index;
            for path in &affected {
                if untracked.contains(path) {
                    continue;
                }
                let full = self.root.join(path);
                if crate::safety::path_is_outside_project(&self.root, &full) {
                    return Err(GitError::InvalidInput(format!(
                        "`{path}` leads outside the project and was not read"
                    )));
                }
                let disk = match std::fs::read(&full) {
                    Ok(bytes) => Some(bytes),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
                    Err(error) if error.kind() == std::io::ErrorKind::IsADirectory => None,
                    Err(error) => return Err(error.into()),
                };
                // Compare the cleaned (repository-form) working bytes, as git does.
                let cleaned_disk = match &disk {
                    Some(bytes) => Some(clean_through_pipeline(
                        &mut pipeline,
                        filter_state,
                        path,
                        bytes,
                    )?),
                    None => None,
                };
                let head_bytes = match head_blobs.get(path) {
                    Some(id) => Some(self.repo.find_blob(*id)?.data.clone()),
                    None => None,
                };
                if conflict_stages.contains_key(path) {
                    if cleaned_disk == head_bytes {
                        continue;
                    }
                    let stages = &conflict_stages[path];
                    let mut matches_stage = false;
                    if let Some(disk) = &cleaned_disk {
                        for id in stages.ids() {
                            if self.repo.find_blob(id).is_ok_and(|blob| &blob.data == disk) {
                                matches_stage = true;
                                break;
                            }
                        }
                    }
                    let has_markers = disk
                        .as_ref()
                        .is_some_and(|bytes| has_conflict_markers(bytes));
                    let edited_after_merge = merge_head_time.is_some_and(|merge_time| {
                        std::fs::metadata(&full)
                            .and_then(|meta| meta.modified())
                            .is_ok_and(|worktree_time| worktree_time > merge_time)
                    });
                    let expected_deletion =
                        disk.is_none() && stages.ours.is_none() && stages.theirs.is_none();
                    if (!matches_stage && !has_markers && !expected_deletion)
                        || (has_markers && !matches_stage && edited_after_merge)
                    {
                        refused.push(path.clone());
                    }
                } else {
                    // A non-conflicted path the merge changed or added. Its working
                    // copy must still equal the staged merge result.
                    let expected = match index_ids.get(path) {
                        Some(id) => Some(self.repo.find_blob(*id)?.data.clone()),
                        None => None,
                    };
                    if cleaned_disk != expected {
                        refused.push(path.clone());
                    }
                }
            }
        }
        if !refused.is_empty() {
            return Err(GitError::AbortWouldLoseChanges { paths: refused });
        }

        // Convert every restored blob before touching the worktree or the index.
        let mut restores: Vec<(String, RestoredBlob)> = Vec::new();
        {
            let (mut pipeline, _) = self.repo.filter_pipeline(None)?;
            for path in &affected {
                if untracked.contains(path) {
                    continue;
                }
                let plan = match head_blobs.get(path) {
                    Some(id) => {
                        let blob = self.repo.find_blob(*id)?;
                        let mode = head_tree
                            .lookup_entry_by_path(path)?
                            .map(|entry| index_mode(entry.mode().kind()))
                            .unwrap_or(Mode::FILE);
                        let bytes = smudge_through_pipeline(&mut pipeline, path, &blob.data)?;
                        self.guard_lfs_pointer(path, &bytes)?;
                        Some((mode, bytes))
                    }
                    None => None,
                };
                restores.push((path.clone(), plan));
            }
        }
        for (path, plan) in restores {
            let full = self.root.join(&path);
            match plan {
                Some((mode, bytes)) => write_worktree_file(&self.root, &full, &bytes, mode)?,
                None => remove_worktree_path(&self.root, &full)?,
            }
        }
        let mut restored_index = self.repo.index_from_tree(&head_tree_id)?;
        sort_index_once(&mut restored_index);
        write_index(&mut restored_index)?;
        self.clear_merge_state()?;
        Ok(())
    }

    fn guard_lfs_pointer(&self, path: &str, output: &[u8]) -> Result<()> {
        if !is_lfs_pointer(output) {
            return Ok(());
        }
        let existing = crate::safety::read_worktree_file(&self.root, path)
            .ok()
            .flatten();
        if existing.as_deref() != Some(output) {
            return Err(GitError::LfsNeeded {
                path: path.to_owned(),
            });
        }
        Ok(())
    }

    fn clear_merge_state(&self) -> Result<()> {
        for name in [
            "MERGE_HEAD",
            "MERGE_MSG",
            "MERGE_MODE",
            "MERGE_RR",
            "AUTO_MERGE",
            "SQUASH_MSG",
        ] {
            match std::fs::remove_file(self.git_dir().join(name)) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
        }
        Ok(())
    }

    /// Creates a commit from the current index, using the author/committer from git config.
    pub fn commit(&self, message: &str) -> Result<CommitInfo> {
        if message.trim().is_empty() {
            return Err(GitError::InvalidInput(
                "commit message must not be empty".to_owned(),
            ));
        }
        let operation = self.operation_state()?;
        if let Some(name) = operation.blocking_name() {
            return Err(GitError::OperationInProgress {
                operation: name.to_owned(),
            });
        }
        let index = self.open_index()?;
        if index
            .entries()
            .iter()
            .any(|entry| entry.stage() != Stage::Unconflicted)
        {
            return Err(GitError::InvalidInput(
                "cannot commit while the index has unresolved conflicts".to_owned(),
            ));
        }
        let tree_id = self.write_tree_from_index(&index)?;
        let mut parents: Vec<gix::ObjectId> = match self.repo.head()?.id() {
            Some(id) => vec![id.detach()],
            None => Vec::new(),
        };
        let merging = operation.merge_in_progress();
        if merging {
            for head in operation.merge_heads() {
                let id = self.repo.rev_parse_single(head.as_str())?.detach();
                if !parents.contains(&id) {
                    parents.push(id);
                }
            }
        }
        let commit_id = self
            .repo
            .commit("HEAD", message, tree_id, parents)?
            .detach();
        if merging {
            self.clear_merge_state()?;
        }
        let commit = self.repo.find_commit(commit_id)?;
        commit_info(&commit)
    }

    /// Lists local branches and the current branch.
    pub fn branches(&self) -> Result<BranchList> {
        let current = self
            .repo
            .head()?
            .referent_name()
            .map(|name| lossy(name.shorten()));
        let mut branches = Vec::new();
        for reference in self.repo.references()?.local_branches()? {
            let mut reference = reference?;
            let name = lossy(reference.name().shorten());
            let commit = reference
                .peel_to_id()
                .ok()
                .map(|id| id.detach().to_string());
            branches.push(BranchInfo {
                is_current: current.as_deref() == Some(name.as_str()),
                name,
                commit,
            });
        }
        branches.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(BranchList { current, branches })
    }

    /// Creates a branch at the current `HEAD` commit without switching to it.
    pub fn create_branch(&self, name: &str) -> Result<BranchInfo> {
        validate_branch_name(name)?;
        let full = format!("refs/heads/{name}");
        if self.repo.try_find_reference(full.as_str())?.is_some() {
            return Err(GitError::BranchExists {
                name: name.to_owned(),
            });
        }
        let head_id = self.repo.head()?.id().ok_or(GitError::NoHead)?.detach();
        self.repo.reference(
            full,
            head_id,
            PreviousValue::MustNotExist,
            "branch: created",
        )?;
        Ok(BranchInfo {
            name: name.to_owned(),
            is_current: false,
            commit: Some(head_id.to_string()),
        })
    }

    /// Switches to an existing local branch.
    ///
    /// Refuses with [`GitError::Dirty`] when tracked changes, conflicts, or untracked
    /// files that the target branch would overwrite are present.
    pub fn switch_branch(&self, name: &str) -> Result<()> {
        validate_branch_name(name)?;
        let full = format!("refs/heads/{name}");
        let mut target = self
            .repo
            .try_find_reference(full.as_str())?
            .ok_or_else(|| GitError::BranchNotFound {
                name: name.to_owned(),
            })?;
        let current = self
            .repo
            .head()?
            .referent_name()
            .map(|referent| lossy(referent.shorten()));
        if current.as_deref() == Some(name) {
            return Ok(());
        }
        let status = self.status()?;
        let dirty: Vec<String> = status
            .iter()
            .filter(|entry| entry.staged.is_some() || entry.unstaged.is_some() || entry.conflicted)
            .map(|entry| entry.path.clone())
            .collect();
        if !dirty.is_empty() {
            return Err(GitError::Dirty { paths: dirty });
        }

        let target_commit = self.repo.find_commit(target.peel_to_id()?.detach())?;
        let target_tree_id = target_commit.tree_id()?.detach();
        let target_tree = self.repo.find_tree(target_tree_id)?;
        let mut target_blobs = BTreeMap::new();
        collect_tree_blobs(&self.repo, &target_tree, "", &mut target_blobs)?;

        let untracked_overwritten: Vec<String> = status
            .iter()
            .filter(|entry| entry.untracked && target_blobs.contains_key(&entry.path))
            .map(|entry| entry.path.clone())
            .collect();
        if !untracked_overwritten.is_empty() {
            return Err(GitError::Dirty {
                paths: untracked_overwritten,
            });
        }

        let mut old_blobs = BTreeMap::new();
        if let Some(head_id) = self.repo.head()?.id() {
            let head_commit = self.repo.find_commit(head_id.detach())?;
            let head_tree = head_commit.tree()?;
            collect_tree_blobs(&self.repo, &head_tree, "", &mut old_blobs)?;
        }

        // Remove files that exist in the old tree but not the target tree.
        for path in old_blobs.keys() {
            if !target_blobs.contains_key(path) {
                let full = self.root.join(path);
                match std::fs::remove_file(&full) {
                    Ok(()) => {}
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => return Err(error.into()),
                }
                prune_empty_parents(&self.root, &full);
            }
        }

        let mut index = self.repo.index_from_tree(&target_tree_id)?;
        let workdir = self
            .repo
            .workdir()
            .ok_or_else(|| GitError::NoWorktree(self.root.clone()))?
            .to_path_buf();
        let objects = self
            .repo
            .objects
            .clone()
            .into_arc()
            .map_err(|error| GitError::InvalidInput(error.to_string()))?;
        let mut options = self
            .repo
            .checkout_options(gix::worktree::stack::state::attributes::Source::IdMapping)?;
        options.overwrite_existing = true;
        let should_interrupt = std::sync::atomic::AtomicBool::new(false);
        let outcome = gix::worktree::state::checkout(
            &mut index,
            workdir,
            objects,
            &gix::progress::Discard,
            &gix::progress::Discard,
            &should_interrupt,
            options,
        )?;
        if !outcome.errors.is_empty() {
            return Err(GitError::InvalidInput(format!(
                "checkout failed for {} path(s)",
                outcome.errors.len()
            )));
        }
        write_index(&mut index)?;

        let head_name = FullName::try_from("HEAD")
            .map_err(|error| GitError::InvalidInput(error.to_string()))?;
        let branch_name =
            FullName::try_from(full).map_err(|error| GitError::InvalidInput(error.to_string()))?;
        let message = format!(
            "checkout: moving from {} to {name}",
            current.as_deref().unwrap_or("HEAD")
        );
        self.repo.edit_reference(RefEdit::update(
            head_name,
            Target::Symbolic(branch_name),
            PreviousValue::Any,
            message,
        ))?;
        Ok(())
    }

    /// Repository history reachable from `HEAD`, newest first.
    pub fn history(&self, limit: Option<usize>) -> Result<Vec<CommitInfo>> {
        let Some(head_id) = self.repo.head()?.id() else {
            return Ok(Vec::new());
        };
        let mut out = Vec::new();
        let walk = self.repo.rev_walk([head_id.detach()]).all()?;
        for info in walk {
            let info = info?;
            let commit = info.object()?;
            out.push(commit_info(&commit)?);
            if limit.is_some_and(|limit| out.len() >= limit) {
                break;
            }
        }
        Ok(out)
    }

    /// History of one repository-relative path, following exact-content renames where cheap.
    pub fn history_path(&self, path: &str, limit: Option<usize>) -> Result<Vec<CommitInfo>> {
        let Some(head_id) = self.repo.head()?.id() else {
            return Ok(Vec::new());
        };
        let mut current_path = normalize_repo_path(path);
        let mut out = Vec::new();
        let walk = self
            .repo
            .rev_walk([head_id.detach()])
            .first_parent_only()
            .all()?;
        for info in walk {
            let info = info?;
            let commit = info.object()?;
            let tree = commit.tree()?;
            let commit_blob = tree
                .lookup_entry_by_path(&current_path)?
                .filter(|entry| entry.mode().is_blob())
                .map(|entry| entry.object_id());
            let parent_id = commit.parent_ids().next();
            let (parent_blob, renamed_from) = match parent_id {
                Some(parent_id) => {
                    let parent = self.repo.find_commit(parent_id.detach())?;
                    let parent_tree = parent.tree()?;
                    let parent_blob = parent_tree
                        .lookup_entry_by_path(&current_path)?
                        .filter(|entry| entry.mode().is_blob())
                        .map(|entry| entry.object_id());
                    let renamed_from = match (commit_blob, parent_blob) {
                        (Some(wanted), None) => {
                            let mut parent_blobs = BTreeMap::new();
                            collect_tree_blobs(&self.repo, &parent_tree, "", &mut parent_blobs)?;
                            parent_blobs
                                .iter()
                                .find_map(|(path, id)| (*id == wanted).then(|| path.clone()))
                        }
                        _ => None,
                    };
                    (parent_blob, renamed_from)
                }
                None => (None, None),
            };
            let changed = match parent_id {
                None => commit_blob.is_some(),
                Some(_) => commit_blob != parent_blob,
            };
            if changed {
                out.push(commit_info(&commit)?);
                if let Some(previous) = renamed_from {
                    current_path = previous;
                }
                if limit.is_some_and(|limit| out.len() >= limit) {
                    break;
                }
            }
        }
        Ok(out)
    }

    /// Returns raw file bytes at a revision (a commit-ish, branch or tag), or `None` if absent.
    pub fn bytes_at(&self, revision: &str, path: &str) -> Result<Option<Vec<u8>>> {
        let id = self.repo.rev_parse_single(revision)?;
        let commit = id.object()?.peel_to_commit()?;
        let tree = commit.tree()?;
        let path = normalize_repo_path(path);
        let Some(entry) = tree.lookup_entry_by_path(&path)? else {
            return Ok(None);
        };
        if !entry.mode().is_blob() {
            return Ok(None);
        }
        let blob = self.repo.find_blob(entry.object_id())?;
        Ok(Some(blob.data.clone()))
    }

    /// Returns a file's text at a revision (UTF-8 lossy).
    pub fn text_at(&self, revision: &str, path: &str) -> Result<Option<String>> {
        Ok(self
            .bytes_at(revision, path)?
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned()))
    }

    /// Fetches from a remote through the system `git` binary.
    pub fn fetch(&self, remote: Option<&str>) -> Result<GitOutput> {
        let mut args = vec!["fetch", "--progress"];
        if let Some(remote) = remote {
            args.push(remote);
        }
        self.run_git("fetch", &args)
    }

    /// Pulls from a remote through the system `git` binary.
    pub fn pull(&self, remote: Option<&str>, branch: Option<&str>) -> Result<GitOutput> {
        let mut args = vec!["pull", "--progress"];
        if let Some(branch) = branch {
            args.push(remote.unwrap_or("origin"));
            args.push(branch);
        } else if let Some(remote) = remote {
            args.push(remote);
        }
        self.run_git("pull", &args)
    }

    /// Pushes to a remote through the system `git` binary.
    pub fn push(&self, remote: Option<&str>, branch: Option<&str>) -> Result<GitOutput> {
        let mut args = vec!["push", "--progress"];
        if let Some(branch) = branch {
            args.push(remote.unwrap_or("origin"));
            args.push(branch);
        } else if let Some(remote) = remote {
            args.push(remote);
        }
        self.run_git("push", &args)
    }

    /// Semantic diff between two revisions or a revision and the working tree.
    pub fn semantic_diff(&self, from: DiffSide<'_>, to: DiffSide<'_>) -> Result<SemanticDiff> {
        crate::diff::semantic_diff(&self.read_repo, &self.root, from, to)
    }

    fn run_git(&self, operation: &'static str, args: &[&str]) -> Result<GitOutput> {
        #[allow(unused_mut)]
        let mut command = Command::new("git");
        // The GUI app spawns git without a console window on Windows.
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let output = command.arg("-C").arg(&self.root).args(args).output()?;
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        let mut lines = Vec::new();
        for line in stdout.lines().chain(stderr.lines()) {
            let trimmed = line.trim_end();
            if !trimmed.is_empty() {
                lines.push(trimmed.to_owned());
            }
        }
        if !output.status.success() {
            return Err(GitError::GitCommand {
                operation,
                code: output.status.code(),
                stdout,
                stderr,
            });
        }
        Ok(GitOutput {
            stdout,
            stderr,
            lines,
        })
    }

    fn index_for_update(&self) -> Result<gix::index::File> {
        let path = self.repo.index_path();
        if path.exists() {
            Ok(self.repo.open_index()?)
        } else {
            Ok(gix::index::File::from_state(
                gix::index::State::new(self.repo.object_hash()),
                path,
            ))
        }
    }

    fn open_index(&self) -> Result<gix::index::File> {
        if self.repo.index_path().exists() {
            Ok(self.repo.open_index()?)
        } else {
            Ok(gix::index::File::from_state(
                gix::index::State::new(self.repo.object_hash()),
                self.repo.index_path(),
            ))
        }
    }

    fn write_tree_from_index(&self, index: &gix::index::State) -> Result<gix::ObjectId> {
        let empty_tree = self.repo.object_hash().empty_tree();
        let mut editor = self.repo.edit_tree(empty_tree)?;
        for entry in index.entries() {
            if entry.stage() != Stage::Unconflicted || entry.flags.contains(Flags::REMOVE) {
                continue;
            }
            let path: BString = entry.path(index).into();
            let kind = match entry.mode {
                Mode::FILE => EntryKind::Blob,
                Mode::FILE_EXECUTABLE => EntryKind::BlobExecutable,
                Mode::SYMLINK => EntryKind::Link,
                Mode::COMMIT => EntryKind::Commit,
                _ => continue,
            };
            editor.upsert(path, kind, entry.id)?;
        }
        Ok(editor.write()?.detach())
    }
}

#[derive(Debug, Default)]
struct ConflictStages {
    base: Option<gix::ObjectId>,
    ours: Option<gix::ObjectId>,
    theirs: Option<gix::ObjectId>,
}

impl ConflictStages {
    fn ids(&self) -> Vec<gix::ObjectId> {
        [self.base, self.ours, self.theirs]
            .into_iter()
            .flatten()
            .collect()
    }

    fn kind(&self) -> ConflictKind {
        match (self.ours.is_some(), self.theirs.is_some()) {
            (true, true) => {
                if self.base.is_some() {
                    ConflictKind::BothModified
                } else {
                    ConflictKind::BothAdded
                }
            }
            (false, true) => ConflictKind::DeletedByUs,
            (true, false) => ConflictKind::DeletedByThem,
            (false, false) => ConflictKind::BothDeleted,
        }
    }
}

fn conflicted_paths(index: &gix::index::State) -> Vec<String> {
    let mut paths: BTreeSet<String> = BTreeSet::new();
    for entry in index.entries() {
        if entry.stage() != Stage::Unconflicted {
            paths.insert(lossy(entry.path(index)));
        }
    }
    paths.into_iter().collect()
}

fn looks_binary(bytes: &[u8]) -> bool {
    bytes.iter().take(8000).any(|&byte| byte == 0)
}

fn is_lfs_pointer(bytes: &[u8]) -> bool {
    bytes.starts_with(b"version https://git-lfs.github.com/spec/v1")
}

/// Whether any attribute rules can apply to the modified paths: `.gitattributes`
/// anywhere in the repository or index, `.git/info/attributes`, configured or
/// user-global attributes. The built-in `binary` macro alone has no path rules.
fn repo_has_attribute_rules(
    repo: &gix::Repository,
    root: &Path,
    index: &gix::index::State,
    modified_paths: &[String],
) -> bool {
    if repo.common_dir().join("info").join("attributes").is_file() {
        return true;
    }
    if repo
        .config_snapshot()
        .string("core.attributesFile")
        .is_some()
    {
        return true;
    }
    // Git for Windows takes HOME from USERPROFILE when the environment has no
    // HOME, so its default user-global attributes live there.
    #[cfg(windows)]
    let home = std::env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .or_else(|| std::env::var_os("USERPROFILE").filter(|value| !value.is_empty()));
    #[cfg(not(windows))]
    let home = std::env::var_os("HOME").filter(|value| !value.is_empty());
    let xdg_config = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|value| !value.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| home.map(|home| std::path::PathBuf::from(home).join(".config")));
    if xdg_config.is_some_and(|dir| dir.join("git").join("attributes").is_file()) {
        return true;
    }
    if index.entries().iter().any(|entry| {
        entry.stage() == Stage::Unconflicted && {
            let path = lossy(entry.path(index));
            path == ".gitattributes" || path.ends_with("/.gitattributes")
        }
    }) {
        return true;
    }
    let mut dirs = BTreeSet::new();
    dirs.insert(String::new());
    for path in modified_paths {
        let mut dir = path.as_str();
        while let Some((head, _)) = dir.rsplit_once('/') {
            dirs.insert(head.to_owned());
            dir = head;
        }
    }
    dirs.iter()
        .any(|dir| root.join(dir).join(".gitattributes").is_file())
}

fn auto_crlf_enabled(repo: &gix::Repository) -> bool {
    repo.config_snapshot()
        .string("core.autocrlf")
        .is_some_and(|value| {
            let lower = value.to_string().to_ascii_lowercase();
            !matches!(lower.as_str(), "" | "0" | "false" | "no" | "off")
        })
}

enum FilterCheck {
    NoConversion,
    Convert,
    ExternalFilter,
    Lfs,
}

/// What the clean filter for `path` would do: a built-in text/eol/ident/
/// encoding conversion, nothing, or an external filter driver program.
fn clean_filter_check(
    attributes: &mut gix::AttributeStack<'_>,
    outcome: &mut gix::attrs::search::Outcome,
    path: &str,
    mode: Mode,
    auto_crlf: bool,
) -> FilterCheck {
    use gix::attrs::StateRef;
    let Ok(platform) = attributes.at_entry(path, Some(mode)) else {
        return FilterCheck::ExternalFilter;
    };
    platform.matching_attributes(outcome);
    let mut text_mode: Option<bool> = None;
    let mut could_convert = auto_crlf;
    for attr in outcome.iter_selected() {
        match attr.assignment.name.as_str() {
            "filter" => match attr.assignment.state {
                StateRef::Value(value) if value.as_bstr() == b"lfs".as_bstr() => {
                    return FilterCheck::Lfs;
                }
                StateRef::Set | StateRef::Value(_) => return FilterCheck::ExternalFilter,
                StateRef::Unset | StateRef::Unspecified => {}
            },
            "ident" => {
                if matches!(attr.assignment.state, StateRef::Set) {
                    return FilterCheck::Convert;
                }
            }
            "working-tree-encoding" => {
                if matches!(attr.assignment.state, StateRef::Value(_)) {
                    return FilterCheck::Convert;
                }
            }
            "text" | "crlf" => match attr.assignment.state {
                StateRef::Set | StateRef::Value(_) => text_mode = Some(true),
                StateRef::Unset => text_mode = Some(false),
                StateRef::Unspecified => {}
            },
            "eol" => {
                if matches!(attr.assignment.state, StateRef::Value(_)) {
                    could_convert = true;
                }
            }
            _ => {}
        }
    }
    if text_mode == Some(false) {
        return FilterCheck::NoConversion;
    }
    if text_mode == Some(true) || could_convert {
        FilterCheck::Convert
    } else {
        FilterCheck::NoConversion
    }
}

pub(crate) enum DiffFilter {
    BuiltIn,
    Lfs,
    Skip,
}

/// How the diff should treat `path` without starting an external filter
/// program: with the built-in text pipeline, as an LFS pointer compare, or
/// unchanged raw bytes.
pub(crate) fn diff_filter_mode(
    attributes: &mut Option<gix::AttributeStack<'_>>,
    outcome: &mut gix::attrs::search::Outcome,
    path: &str,
    mode: Mode,
) -> DiffFilter {
    use gix::attrs::StateRef;
    let Some(attributes) = attributes.as_mut() else {
        return DiffFilter::BuiltIn;
    };
    let Ok(platform) = attributes.at_entry(path, Some(mode)) else {
        return DiffFilter::Skip;
    };
    platform.matching_attributes(outcome);
    let mut lfs = false;
    for attr in outcome.iter_selected() {
        if attr.assignment.name.as_str() == "filter" {
            match attr.assignment.state {
                StateRef::Value(value) if value.as_bstr() == b"lfs".as_bstr() => lfs = true,
                StateRef::Set | StateRef::Value(_) => return DiffFilter::Skip,
                StateRef::Unset | StateRef::Unspecified => {}
            }
        }
    }
    if lfs {
        DiffFilter::Lfs
    } else {
        DiffFilter::BuiltIn
    }
}

pub(crate) fn clean_through_pipeline(
    pipeline: &mut gix::filter::Pipeline<'_>,
    index: &gix::index::State,
    path: &str,
    bytes: &[u8],
) -> Result<Vec<u8>> {
    use std::io::Read;
    let mut outcome =
        pipeline.convert_to_git(std::io::Cursor::new(bytes), Path::new(path), index)?;
    let mut output = Vec::new();
    outcome.read_to_end(&mut output)?;
    Ok(output)
}

fn smudge_through_pipeline(
    pipeline: &mut gix::filter::Pipeline<'_>,
    path: &str,
    bytes: &[u8],
) -> Result<Vec<u8>> {
    use std::io::Read;
    let options = gix::filter::plumbing::pipeline::convert::to_worktree::Options {
        can_delay: gix::filter::plumbing::driver::apply::Delay::Forbid,
        unknown_encoding:
            gix::filter::plumbing::pipeline::convert::to_worktree::UnknownEncoding::Fail,
    };
    let mut outcome = pipeline.convert_to_worktree(bytes, BStr::new(path.as_bytes()), options)?;
    let mut output = Vec::new();
    outcome.read_to_end(&mut output)?;
    Ok(output)
}

fn conflict_stages_from_index(index: &gix::index::State) -> BTreeMap<String, ConflictStages> {
    let mut conflicts: BTreeMap<String, ConflictStages> = BTreeMap::new();
    for entry in index.entries() {
        if entry.stage() == Stage::Unconflicted {
            continue;
        }
        let path = lossy(entry.path(index));
        let stages = conflicts.entry(path).or_default();
        match entry.stage() {
            Stage::Base => stages.base = Some(entry.id),
            Stage::Ours => stages.ours = Some(entry.id),
            Stage::Theirs => stages.theirs = Some(entry.id),
            Stage::Unconflicted => {}
        }
    }
    conflicts
}

/// True when a file's bytes still carry Git conflict markers. Only the opening
/// and closing markers count; a lone `=======` line can be valid help text.
fn has_conflict_markers(bytes: &[u8]) -> bool {
    if looks_binary(bytes) {
        return false;
    }
    for line in bytes.split(|&byte| byte == b'\n') {
        let line = std::str::from_utf8(line)
            .ok()
            .map(|line| line.strip_suffix('\r').unwrap_or(line))
            .unwrap_or("");
        for marker in ["<<<<<<<", ">>>>>>>"] {
            if let Some(rest) = line.strip_prefix(marker)
                && (rest.is_empty() || rest.starts_with([' ', '\t']))
            {
                return true;
            }
        }
    }
    false
}

pub(crate) fn write_worktree_file(
    root: &Path,
    path: &Path,
    bytes: &[u8],
    mode: Mode,
) -> Result<()> {
    if crate::safety::path_is_outside_project(root, path) {
        return Err(GitError::InvalidInput(format!(
            "`{}` leads outside the project and was not written",
            path.display()
        )));
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    if mode.contains(Mode::SYMLINK) {
        let _ = std::fs::remove_file(path);
        #[cfg(unix)]
        {
            let target = std::str::from_utf8(bytes).map_err(|_| {
                GitError::InvalidInput("symlink target is not valid UTF-8".to_owned())
            })?;
            std::os::unix::fs::symlink(target, path)?;
        }
        #[cfg(not(unix))]
        {
            std::fs::write(path, bytes)?;
        }
        return Ok(());
    }
    // Replace a symlink with a regular file (never write through it), but
    // overwrite an existing regular file in place so another program holding
    // it open on Windows does not turn this into a delete/create failure.
    let existing_is_symlink =
        std::fs::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_symlink());
    if existing_is_symlink {
        match std::fs::remove_file(path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    std::fs::write(path, bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let executable = mode.contains(Mode::FILE_EXECUTABLE);
        let permissions = if executable { 0o755 } else { 0o644 };
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(permissions));
    }
    Ok(())
}

fn remove_worktree_path(root: &Path, full: &Path) -> Result<()> {
    if crate::safety::path_is_outside_project(root, full) {
        return Err(GitError::InvalidInput(format!(
            "`{}` leads outside the project and was not written",
            full.display()
        )));
    }
    match std::fs::remove_file(full) {
        Ok(()) => prune_empty_parents(root, full),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    Ok(())
}

fn update_status(
    entries: &mut BTreeMap<String, FileStatus>,
    path: &str,
    update: impl FnOnce(&mut FileStatus),
) {
    // Crash-safe save temporary files are studio internals, never Git changes.
    if eostudio_core::project::is_temp_path(path) {
        return;
    }
    let entry = entries
        .entry(path.to_owned())
        .or_insert_with(|| FileStatus {
            path: path.to_owned(),
            staged: None,
            unstaged: None,
            untracked: false,
            conflicted: false,
            conflict_kind: None,
            binary: false,
        });
    update(entry);
}

fn write_index(index: &mut gix::index::File) -> Result<()> {
    index.remove_tree();
    index.write(gix::index::write::Options {
        extensions: gix::index::write::Extensions::None,
        skip_hash: false,
    })?;
    Ok(())
}

fn lossy(value: &BStr) -> String {
    value.to_str_lossy().into_owned()
}

fn lossy_b(value: &BString) -> String {
    value.to_str_lossy().into_owned()
}

fn normalize_repo_path(path: &str) -> String {
    let path = path.replace('\\', "/");
    path.trim_start_matches("./")
        .trim_end_matches('/')
        .to_owned()
}

fn validate_branch_name(name: &str) -> Result<()> {
    if name.is_empty() {
        return Err(GitError::InvalidInput(
            "branch name must not be empty".to_owned(),
        ));
    }
    let full = format!("refs/heads/{name}");
    gix::validate::reference::branch_name(BStr::new(full.as_bytes())).map_err(|error| {
        GitError::InvalidInput(format!("invalid branch name `{name}`: {error}"))
    })?;
    Ok(())
}

fn collect_worktree_files(root: &Path, relative: &str, out: &mut BTreeSet<String>) -> Result<()> {
    let dir = root.join(relative);
    for entry in std::fs::read_dir(&dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if name == ".git" {
            continue;
        }
        let child = if relative.is_empty() {
            name.to_owned()
        } else {
            format!("{relative}/{name}")
        };
        let file_type = entry.file_type()?;
        if file_type.is_dir() {
            collect_worktree_files(root, &child, out)?;
        } else if file_type.is_file() || file_type.is_symlink() {
            out.insert(child);
        }
    }
    Ok(())
}

fn git_stat(path: &Path) -> Result<Stat> {
    let metadata = gix::index::fs::Metadata::from_path_no_follow(path)?;
    Stat::from_fs(&metadata).map_err(|error| GitError::InvalidInput(error.to_string()))
}

fn file_mode(meta: &std::fs::Metadata) -> Mode {
    if meta.file_type().is_symlink() {
        return Mode::SYMLINK;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o111 != 0 {
            return Mode::FILE_EXECUTABLE;
        }
    }
    let _ = meta;
    Mode::FILE
}

fn index_mode_kind(mode: Mode) -> EntryKind {
    if mode.contains(Mode::SYMLINK) {
        EntryKind::Link
    } else if mode.contains(Mode::COMMIT) {
        EntryKind::Commit
    } else if mode.contains(Mode::DIR) {
        EntryKind::Tree
    } else if mode.contains(Mode::FILE_EXECUTABLE) {
        EntryKind::BlobExecutable
    } else {
        EntryKind::Blob
    }
}

fn index_mode(kind: EntryKind) -> Mode {
    match kind {
        EntryKind::Tree => Mode::DIR,
        EntryKind::Blob => Mode::FILE,
        EntryKind::BlobExecutable => Mode::FILE_EXECUTABLE,
        EntryKind::Link => Mode::SYMLINK,
        EntryKind::Commit => Mode::COMMIT,
    }
}

fn commit_info(commit: &gix::Commit<'_>) -> Result<CommitInfo> {
    let id = commit.id.to_string();
    let message = lossy(commit.message_raw()?);
    let summary = message.lines().next().unwrap_or("").trim().to_owned();
    let author = commit.author()?;
    let author_name = lossy(author.name).trim().to_owned();
    let author_email = lossy(author.email).trim().to_owned();
    let time = commit.time()?.seconds;
    Ok(CommitInfo {
        short_id: id.chars().take(7).collect(),
        id,
        summary,
        message: message.trim_end_matches('\n').to_owned(),
        author_name,
        author_email,
        time,
    })
}

fn collect_tree_blobs(
    repo: &gix::Repository,
    tree: &gix::Tree<'_>,
    prefix: &str,
    out: &mut BTreeMap<String, gix::ObjectId>,
) -> Result<()> {
    for entry in tree.iter() {
        let entry = entry?;
        let name = lossy(entry.filename());
        let path = if prefix.is_empty() {
            name
        } else {
            format!("{prefix}/{name}")
        };
        if entry.mode().is_tree() {
            let subtree = repo.find_tree(entry.object_id())?;
            collect_tree_blobs(repo, &subtree, &path, out)?;
        } else if entry.mode().is_blob() {
            out.insert(path, entry.object_id());
        }
    }
    Ok(())
}

fn prune_empty_parents(root: &Path, removed: &Path) {
    let mut current = removed.parent();
    while let Some(dir) = current {
        if dir == root || !dir.starts_with(root) {
            break;
        }
        match std::fs::remove_dir(dir) {
            Ok(()) => current = dir.parent(),
            Err(_) => break,
        }
    }
}
