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

/// A git repository opened with `gix`.
pub struct GitRepo {
    repo: gix::Repository,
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
        Ok(Self { repo, root })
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

        let mut iter = self
            .repo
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
        if let Some(index) = self.repo.try_index()? {
            for entry in index.entries() {
                if entry.stage() != Stage::Unconflicted {
                    let path = lossy(entry.path(&index));
                    update_status(&mut entries, &path, |status| {
                        status.conflicted = true;
                    });
                }
            }
        }

        Ok(entries.into_values().collect())
    }

    /// Stages one or more paths (files or directories) from the working tree.
    pub fn stage(&self, paths: &[&str]) -> Result<()> {
        if paths.is_empty() {
            return Ok(());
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

        let mut index = self.index_for_update()?;
        for path in files {
            let full = self.root.join(&path);
            let meta = match std::fs::symlink_metadata(&full) {
                Ok(meta) => Some(meta),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
                Err(error) => return Err(error.into()),
            };
            let path_bstr = BStr::new(path.as_bytes());
            index.remove_entries(|_, current, _| current == path_bstr);
            if let Some(meta) = meta {
                if meta.is_dir() {
                    continue;
                }
                let bytes = if meta.file_type().is_symlink() {
                    let target = std::fs::read_link(&full)?;
                    target.as_os_str().as_encoded_bytes().to_vec()
                } else {
                    std::fs::read(&full)?
                };
                let blob = self.repo.write_blob(&bytes)?.detach();
                let stat = git_stat(&full)?;
                let mode = file_mode(&meta);
                index.dangerously_push_entry(stat, blob, Flags::empty(), mode, path_bstr);
            }
            index.sort_entries();
        }
        write_index(&mut index)?;
        Ok(())
    }

    /// Unstages paths, resetting index entries to `HEAD` (or removing them for a new repo).
    pub fn unstage(&self, paths: &[&str]) -> Result<()> {
        if paths.is_empty() {
            return Ok(());
        }
        let mut matchers: Vec<String> =
            paths.iter().map(|path| normalize_repo_path(path)).collect();
        matchers.sort();
        let mut index = self.index_for_update()?;
        let head_tree = match self.repo.head()? {
            head if head.is_unborn() => None,
            head => {
                let commit_id = head.id().ok_or(GitError::NoHead)?.detach();
                let commit = self.repo.find_commit(commit_id)?;
                Some(commit.tree()?)
            }
        };

        let matches_path = |path: &str| {
            matchers
                .iter()
                .any(|matcher| path == matcher || path.starts_with(&format!("{matcher}/")))
        };
        let mut entries: Vec<String> = index
            .entries()
            .iter()
            .map(|entry| lossy(entry.path(&index)))
            .filter(|path| matches_path(path))
            .collect();
        if let Some(tree) = &head_tree {
            let mut head_blobs = BTreeMap::new();
            collect_tree_blobs(&self.repo, tree, "", &mut head_blobs)?;
            entries.extend(head_blobs.keys().filter(|path| matches_path(path)).cloned());
        }
        entries.sort();
        entries.dedup();

        for path in entries {
            let path_bstr = BStr::new(path.as_bytes());
            index.remove_entries(|_, current, _| current == path_bstr);
            if let Some(tree) = &head_tree
                && let Some(entry) = tree.lookup_entry_by_path(&path)?
            {
                let mode = index_mode(entry.mode().kind());
                index.dangerously_push_entry(
                    Stat::default(),
                    entry.object_id(),
                    Flags::empty(),
                    mode,
                    path_bstr,
                );
            }
            index.sort_entries();
        }
        write_index(&mut index)?;
        Ok(())
    }

    /// Creates a commit from the current index, using the author/committer from git config.
    pub fn commit(&self, message: &str) -> Result<CommitInfo> {
        if message.trim().is_empty() {
            return Err(GitError::InvalidInput(
                "commit message must not be empty".to_owned(),
            ));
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
        let parents: Vec<gix::ObjectId> = match self.repo.head()?.id() {
            Some(id) => vec![id.detach()],
            None => Vec::new(),
        };
        let commit_id = self
            .repo
            .commit("HEAD", message, tree_id, parents)?
            .detach();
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
        crate::diff::semantic_diff(self, from, to)
    }

    fn run_git(&self, operation: &'static str, args: &[&str]) -> Result<GitOutput> {
        let output = Command::new("git")
            .arg("-C")
            .arg(&self.root)
            .args(args)
            .output()?;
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

fn update_status(
    entries: &mut BTreeMap<String, FileStatus>,
    path: &str,
    update: impl FnOnce(&mut FileStatus),
) {
    let entry = entries
        .entry(path.to_owned())
        .or_insert_with(|| FileStatus {
            path: path.to_owned(),
            staged: None,
            unstaged: None,
            untracked: false,
            conflicted: false,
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
