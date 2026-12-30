//! An unchanged working file whose index is an LFS pointer is clean without
//! starting any LFS filter program, and repository filter commands never run
//! automatically while the user's global filter setup is kept.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use eostudio_git::GitRepo;
use eostudio_git::diff::DiffSide;

static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |duration| duration.as_nanos());
        let counter = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "eostudio-git-lfs-{label}-{}-{nanos}-{counter}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("temp dir");
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn git_with_global(global: &Path, dir: &Path, args: &[&str]) -> bool {
    Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", global)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "Safety Test")
        .env("GIT_AUTHOR_EMAIL", "safety@example.test")
        .env("GIT_COMMITTER_NAME", "Safety Test")
        .env("GIT_COMMITTER_EMAIL", "safety@example.test")
        .status()
        .is_ok_and(|status| status.success())
}

fn git_ok(global: &Path, dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", global)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "Safety Test")
        .env("GIT_AUTHOR_EMAIL", "safety@example.test")
        .env("GIT_COMMITTER_NAME", "Safety Test")
        .env("GIT_COMMITTER_EMAIL", "safety@example.test")
        .output()
        .expect("run git");
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
fn lfs_pointer_with_changed_mtime_is_unchanged_without_starting_filters() {
    let temp = TempDir::new("lfs");
    let root = temp.path.join("project");
    fs::create_dir_all(&root).expect("project");
    let global = temp.path.join("global.gitconfig");
    fs::write(&global, "").expect("global config");

    if !git_with_global(&global, &root, &["init", "-q", "-b", "main"]) {
        eprintln!("skipping LFS filter test: git is not on PATH");
        return;
    }
    git_ok(&global, &root, &["config", "core.autocrlf", "false"]);

    let content = b"hello lfs content";
    let pointer = eostudio_git::lfs::pointer_bytes(content);
    let pointer_path = temp.path.join("pointer.bin");
    fs::write(&pointer_path, &pointer).expect("pointer file");
    let pointer_hash = git_ok(
        &global,
        &root,
        &["hash-object", "-w", pointer_path.to_str().expect("path")],
    );
    let pointer_hash = pointer_hash.trim();

    fs::write(
        root.join(".gitattributes"),
        "items/sword.toml filter=lfs -text\ndanger.txt filter=danger -text\ntrusted.txt filter=globalpass -text\n",
    )
    .expect("attributes");
    fs::write(root.join("danger.txt"), "one").expect("danger file");
    fs::write(root.join("trusted.txt"), "one").expect("trusted file");
    assert!(git_with_global(
        &global,
        &root,
        &["add", ".gitattributes", "danger.txt", "trusted.txt"]
    ));
    assert!(git_with_global(
        &global,
        &root,
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            &format!("100644,{pointer_hash},items/sword.toml"),
        ]
    ));
    assert!(git_with_global(
        &global,
        &root,
        &["commit", "-q", "-m", "base"]
    ));

    let script = temp.path.join("filter.sh");
    fs::write(&script, "tee \"$1\"\n").expect("filter script");
    let shell = gix::path::env::shell().to_string_lossy().replace('\\', "/");
    let shell_q = shell.replace('\'', "'\\''");
    let script_text = script
        .to_string_lossy()
        .replace('\\', "/")
        .replace('\'', "'\\''");
    let command = |marker: &Path| {
        let marker = marker
            .to_string_lossy()
            .replace('\\', "/")
            .replace('\'', "'\\''");
        format!("'{shell_q}' '{script_text}' '{marker}'")
    };
    let repo_marker = temp.path.join("repo-filter-ran.txt");
    let repo_lfs_marker = temp.path.join("repo-lfs-ran.txt");
    let global_lfs_marker = temp.path.join("global-lfs-ran.txt");
    let global_pass_marker = temp.path.join("global-filter-ran.txt");

    for (key, op, marker) in [
        ("filter.danger.clean", "danger", &repo_marker),
        ("filter.lfs.clean", "lfs-repo", &repo_lfs_marker),
    ] {
        let _ = op;
        assert!(git_with_global(
            &global,
            &root,
            &["config", key, &command(marker)]
        ));
    }
    assert!(git_with_global(
        &global,
        &root,
        &["config", "filter.danger.required", "true"]
    ));
    assert!(git_with_global(
        &global,
        &root,
        &["config", "filter.lfs.required", "true"]
    ));
    assert!(git_with_global(
        &global,
        &root,
        &[
            "config",
            "--file",
            global.to_str().expect("global path"),
            "filter.lfs.clean",
            &command(&global_lfs_marker)
        ]
    ));
    assert!(git_with_global(
        &global,
        &root,
        &[
            "config",
            "--file",
            global.to_str().expect("global path"),
            "filter.lfs.smudge",
            &command(&global_lfs_marker)
        ]
    ));
    assert!(git_with_global(
        &global,
        &root,
        &[
            "config",
            "--file",
            global.to_str().expect("global path"),
            "filter.globalpass.clean",
            &command(&global_pass_marker)
        ]
    ));
    assert!(git_with_global(
        &global,
        &root,
        &[
            "config",
            "--file",
            global.to_str().expect("global path"),
            "filter.globalpass.required",
            "true"
        ]
    ));

    std::thread::sleep(Duration::from_millis(1100));
    fs::create_dir_all(root.join("items")).expect("items dir");
    fs::write(root.join("items/sword.toml"), content).expect("worktree content");
    fs::write(root.join("danger.txt"), "two").expect("changed danger file");
    fs::write(root.join("trusted.txt"), "two").expect("changed trusted file");

    let _ = Command::new("true").status();
    let previous_global = std::env::var_os("GIT_CONFIG_GLOBAL");
    let previous_nosystem = std::env::var_os("GIT_CONFIG_NOSYSTEM");
    // SAFETY: this test binary has one test, so no other test reads the env.
    unsafe {
        std::env::set_var("GIT_CONFIG_GLOBAL", &global);
        std::env::set_var("GIT_CONFIG_NOSYSTEM", "1");
    }
    let repo = GitRepo::open(&root).expect("open repo");
    let statuses = repo.status().expect("status");
    let sword = statuses
        .iter()
        .find(|entry| entry.path == "items/sword.toml");
    assert!(
        sword.is_none(),
        "unchanged LFS content is clean despite a different mtime: {sword:?}"
    );
    assert!(
        !repo_marker.exists(),
        "a repository danger filter program must not run"
    );
    assert!(
        !repo_lfs_marker.exists(),
        "a repository LFS filter program must not run"
    );
    assert!(
        !global_lfs_marker.exists(),
        "LFS comparison must not start a program even from global config"
    );
    assert!(
        global_pass_marker.exists(),
        "a user's global non-LFS filter is kept and runs"
    );
    let diff = repo
        .semantic_diff(DiffSide::Revision("HEAD"), DiffSide::WorkingTree)
        .expect("semantic diff");
    assert!(
        diff.file("items/sword.toml").is_none(),
        "LFS pointer and unchanged content compare equal: {diff:?}"
    );
    drop(repo);

    // Without any git-lfs filter configuration at all, the pointer still
    // compares equal to its unchanged worktree content.
    assert!(git_with_global(
        &global,
        &root,
        &["config", "--unset-all", "filter.lfs.clean"]
    ));
    assert!(git_with_global(
        &global,
        &root,
        &["config", "--unset-all", "filter.lfs.required"]
    ));
    for key in [
        "filter.lfs.clean",
        "filter.lfs.smudge",
        "filter.lfs.required",
    ] {
        let _ = Command::new("git")
            .args([
                "config",
                "--file",
                global.to_str().expect("global"),
                "--unset-all",
                key,
            ])
            .output();
    }
    let repo = GitRepo::open(&root).expect("reopen repo without git-lfs config");
    let statuses = repo.status().expect("status without git-lfs config");
    assert!(
        statuses
            .iter()
            .all(|entry| entry.path != "items/sword.toml"),
        "unchanged LFS content is clean even without git-lfs: {statuses:?}"
    );
    let diff = repo
        .semantic_diff(DiffSide::Revision("HEAD"), DiffSide::WorkingTree)
        .expect("semantic diff without git-lfs config");
    assert!(
        diff.file("items/sword.toml").is_none(),
        "LFS pointer and unchanged content compare equal without git-lfs: {diff:?}"
    );
    assert!(!repo_marker.exists() && !repo_lfs_marker.exists());
    drop(repo);

    // SAFETY: one test in this binary.
    unsafe {
        match previous_global {
            Some(value) => std::env::set_var("GIT_CONFIG_GLOBAL", value),
            None => std::env::remove_var("GIT_CONFIG_GLOBAL"),
        }
        match previous_nosystem {
            Some(value) => std::env::set_var("GIT_CONFIG_NOSYSTEM", value),
            None => std::env::remove_var("GIT_CONFIG_NOSYSTEM"),
        }
    }
}
