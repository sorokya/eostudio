//! Git views must not read links that lead outside the project folder.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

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
            "eostudio-git-safety-{label}-{}-{nanos}-{counter}",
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

fn try_symlink_file(target: &Path, link: &Path) -> bool {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link).is_ok()
    }
    #[cfg(windows)]
    {
        std::os::windows::fs::symlink_file(target, link).is_ok()
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (target, link);
        false
    }
}

fn git(dir: &Path, args: &[&str]) -> bool {
    Command::new("git")
        .args(args)
        .current_dir(dir)
        .status()
        .is_ok_and(|status| status.success())
}

#[test]
fn worktree_reads_refuse_links_outside_and_follow_links_inside() {
    let temp = TempDir::new("worktree-link");
    let root = temp.path.join("project");
    fs::create_dir_all(&root).expect("project");
    fs::write(root.join("inside.txt"), b"inside bytes").expect("inside file");
    let outside = temp.path.join("outside.txt");
    fs::write(&outside, b"SECRET-LEAK").expect("outside file");

    if !try_symlink_file(&root.join("inside.txt"), &root.join("inside-link.txt")) {
        eprintln!("skipping worktree link test: symbolic links are not permitted here");
        return;
    }
    if !try_symlink_file(&outside, &root.join("outside-link.txt")) {
        eprintln!("skipping worktree link test: symbolic links are not permitted here");
        return;
    }
    assert_eq!(
        eostudio_git::safety::read_worktree_file(&root, "inside-link.txt")
            .expect("read inside link")
            .as_deref(),
        Some(b"inside bytes".as_slice())
    );
    assert_eq!(
        eostudio_git::safety::read_worktree_file(&root, "outside-link.txt").expect("read outside"),
        None,
        "an outside link is not read"
    );
    assert!(eostudio_git::safety::path_is_outside_project(
        &root,
        &root.join("outside-link.txt")
    ));
}

#[test]
fn semantic_diff_does_not_read_an_outside_link() {
    let temp = TempDir::new("semantic-link");
    let root = temp.path.join("project");
    fs::create_dir_all(&root).expect("project");
    if !git(&root, &["init", "-q"]) {
        eprintln!("skipping semantic diff link test: git is not on PATH");
        return;
    }
    let _ = git(&root, &["config", "user.name", "Safety Test"]);
    let _ = git(&root, &["config", "user.email", "safety@example.test"]);
    fs::write(root.join("items.txt"), b"first").expect("tracked file");
    let outside = temp.path.join("outside.txt");
    fs::write(&outside, b"SECRET-LEAK").expect("outside file");
    if !try_symlink_file(&outside, &root.join("outside-link.txt")) {
        eprintln!("skipping semantic diff link test: symbolic links are not permitted here");
        return;
    }
    assert!(git(&root, &["add", "."]));
    assert!(git(&root, &["commit", "-q", "-m", "initial"]));
    // The target changes outside the project; the view still must not read it.
    fs::write(&outside, b"SECRET-LEAK-CHANGED").expect("outside change");
    let repo = GitRepo::open(&root).expect("open repo");
    let diff = repo
        .semantic_diff(DiffSide::Revision("HEAD"), DiffSide::WorkingTree)
        .expect("semantic diff");
    let text = format!("{diff:?}");
    assert!(
        !text.contains("SECRET-LEAK"),
        "outside link contents are not in the diff: {text}"
    );
}

#[test]
fn opening_git_views_does_not_start_configured_filter_programs() {
    let temp = TempDir::new("filter-open");
    let root = temp.path.join("project");
    fs::create_dir_all(&root).expect("project");
    if !git(&root, &["init", "-q"]) {
        eprintln!("skipping filter view test: git is not on PATH");
        return;
    }
    let _ = git(&root, &["config", "user.name", "Safety Test"]);
    let _ = git(&root, &["config", "user.email", "safety@example.test"]);
    fs::write(root.join(".gitattributes"), "tracked.txt filter=danger\n").expect("attributes");
    fs::write(root.join("tracked.txt"), "one").expect("tracked file");
    assert!(git(&root, &["add", "."]));
    assert!(git(&root, &["commit", "-q", "-m", "base"]));

    let marker = temp.path.join("filter-ran.txt");
    let script = temp.path.join("filter.sh");
    let marker_text = marker
        .to_string_lossy()
        .replace('\\', "/")
        .replace('\'', "'\\''");
    fs::write(&script, format!("cat\ntouch '{marker_text}'\n")).expect("script");
    let shell = gix::path::env::shell().to_string_lossy().replace('\\', "/");
    let shell_q = shell.replace('\'', "'\\''");
    let script_text = script
        .to_string_lossy()
        .replace('\\', "/")
        .replace('\'', "'\\''");
    let command = format!("'{shell_q}' '{script_text}' %f");
    assert!(git(&root, &["config", "filter.danger.clean", &command]));
    assert!(git(&root, &["config", "filter.danger.required", "true"]));
    fs::write(root.join("tracked.txt"), "two").expect("modify tracked file");

    let repo = GitRepo::open(&root).expect("open repo");
    let _ = repo.status().expect("status");
    assert!(
        !marker.exists(),
        "opening the Git panel status does not run a filter program"
    );
    let _ = repo
        .semantic_diff(DiffSide::Revision("HEAD"), DiffSide::WorkingTree)
        .expect("semantic diff");
    assert!(
        !marker.exists(),
        "opening a Git view diff does not run a filter program"
    );
}
