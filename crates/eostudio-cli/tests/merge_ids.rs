//! Integration tests for `eostudio-cli merge-ids` as a git merge driver.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use eostudio_core::idlock::IdLock;
use eostudio_core::keys::Key;
use eostudio_core::project::project_gitattributes;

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
            "eostudio-cli-merge-ids-{label}-{}-{nanos}-{counter}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create temp test directory");
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn git_available() -> bool {
    Command::new("git")
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success())
}

fn shell_quote(value: &str) -> String {
    let value = if cfg!(windows) {
        value.replace('\\', "/")
    } else {
        value.to_owned()
    };
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn git(dir: &Path, args: &[&str]) -> Output {
    Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .expect("run git")
}

fn git_ok(dir: &Path, args: &[&str]) -> String {
    let output = git(dir, args);
    assert!(
        output.status.success(),
        "git {args:?} failed with {}\nstdout:\n{}\nstderr:\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn init_repo(dir: &Path, binary: &str) {
    git_ok(dir, &["init", "-q"]);
    git_ok(dir, &["config", "user.name", "EO Studio Test"]);
    git_ok(dir, &["config", "user.email", "test@example.com"]);
    git_ok(dir, &["config", "commit.gpgsign", "false"]);
    // Git for Windows defaults to core.autocrlf=true; the test runs with it on
    // every platform so line-ending conversion is exercised on Linux too.
    git_ok(dir, &["config", "core.autocrlf", "true"]);
    git_ok(
        dir,
        &[
            "config",
            "merge.eostudio-ids.name",
            "EO Studio id lock merge driver",
        ],
    );
    let driver = format!("{} merge-ids %O %A %B %L %P", shell_quote(binary));
    git_ok(dir, &["config", "merge.eostudio-ids.driver", &driver]);
    fs::write(dir.join(".gitattributes"), project_gitattributes()).expect("write .gitattributes");
}

fn write_lock(dir: &Path, text: &str) {
    fs::write(dir.join("ids.lock.toml"), text).expect("write ids.lock.toml");
}

fn commit_lock(dir: &Path, text: &str, message: &str) {
    write_lock(dir, text);
    git_ok(dir, &["add", "ids.lock.toml"]);
    git_ok(dir, &["commit", "-q", "-m", message]);
}

fn lock(text: &str) -> IdLock {
    IdLock::from_toml(text).expect("parse merged ids.lock.toml")
}

fn key(name: &str) -> Key {
    name.parse().expect("valid key")
}

fn base_commit(dir: &Path, driver: &str) -> String {
    init_repo(dir, driver);
    commit_lock(
        dir,
        "[items]\nbase_sword = 1\n_high_water = 1\n",
        "base lock",
    );
    git_ok(dir, &["rev-parse", "HEAD"]).trim().to_owned()
}

#[test]
fn merge_unions_new_keys_with_colliding_ids() {
    if !git_available() {
        eprintln!("skipping merge_unions_new_keys_with_colliding_ids: git is not on PATH");
        return;
    }

    let temp = TempDir::new("collision");
    let dir = &temp.path;
    let binary = env!("CARGO_BIN_EXE_eostudio-cli");
    let base = base_commit(dir, binary);

    git_ok(dir, &["checkout", "-q", "-b", "ours"]);
    commit_lock(
        dir,
        "[items]\nbase_sword = 1\nour_sword = 2\n_high_water = 2\n",
        "ours adds our_sword",
    );
    let ours_commit = git_ok(dir, &["rev-parse", "HEAD"]).trim().to_owned();

    git_ok(dir, &["checkout", "-q", "-b", "theirs", &base]);
    commit_lock(
        dir,
        "[items]\nbase_sword = 1\ntheir_sword = 2\n_high_water = 2\n",
        "theirs adds their_sword",
    );

    git_ok(dir, &["checkout", "-q", "ours"]);
    assert_eq!(git_ok(dir, &["rev-parse", "HEAD"]).trim(), ours_commit);
    git_ok(dir, &["merge", "--no-edit", "theirs"]);

    let merged_text = fs::read_to_string(dir.join("ids.lock.toml")).expect("read merged lock");
    assert!(
        !merged_text.contains("<<<<<<<"),
        "lock has conflict markers"
    );
    let merged = lock(&merged_text);
    let items = merged.table("items").expect("items table");

    assert_eq!(items.id_of(&key("base_sword")), Some(1));
    let our_id = items.id_of(&key("our_sword")).expect("our_sword present");
    let their_id = items
        .id_of(&key("their_sword"))
        .expect("their_sword present");
    assert_ne!(our_id, their_id);
    assert_eq!(our_id, 2);
    assert_eq!(their_id, 3);
    assert_eq!(items.high_water(), 3);
    assert_eq!(
        merged_text,
        "[items]\nbase_sword = 1\nour_sword = 2\ntheir_sword = 3\n_high_water = 3\n"
    );
}

#[test]
fn merge_same_key_same_id_is_clean() {
    if !git_available() {
        eprintln!("skipping merge_same_key_same_id_is_clean: git is not on PATH");
        return;
    }

    let temp = TempDir::new("same-key");
    let dir = &temp.path;
    let binary = env!("CARGO_BIN_EXE_eostudio-cli");
    let base = base_commit(dir, binary);

    git_ok(dir, &["checkout", "-q", "-b", "ours"]);
    commit_lock(
        dir,
        "[items]\nbase_sword = 1\nshared_sword = 2\n_high_water = 2\n",
        "ours adds shared_sword",
    );

    git_ok(dir, &["checkout", "-q", "-b", "theirs", &base]);
    commit_lock(
        dir,
        "[items]\nbase_sword = 1\nshared_sword = 2\n_high_water = 2\n",
        "theirs adds shared_sword",
    );

    git_ok(dir, &["checkout", "-q", "ours"]);
    git_ok(dir, &["merge", "--no-edit", "theirs"]);

    let merged_text = fs::read_to_string(dir.join("ids.lock.toml")).expect("read merged lock");
    let merged = lock(&merged_text);
    let items = merged.table("items").expect("items table");
    assert_eq!(items.id_of(&key("base_sword")), Some(1));
    assert_eq!(items.id_of(&key("shared_sword")), Some(2));
    assert_eq!(items.high_water(), 2);
}

#[test]
fn parse_failure_leaves_ours_untouched_and_exits_one() {
    let temp = TempDir::new("parse-error");
    let dir = &temp.path;
    let base = dir.join("base.lock.toml");
    let ours = dir.join("ours.lock.toml");
    let theirs = dir.join("theirs.lock.toml");

    fs::write(&base, "[items]\na = 1\n_high_water = 1\n").expect("write base");
    let ours_text = "[items]\na = 1\nb = 2\n_high_water = 2\n";
    fs::write(&ours, ours_text).expect("write ours");
    fs::write(
        &theirs,
        "<<<<<<< HEAD\n[items]\na = 1\n=======\na = 2\n>>>>>>> branch\n",
    )
    .expect("write theirs");

    let output = Command::new(env!("CARGO_BIN_EXE_eostudio-cli"))
        .arg("merge-ids")
        .arg(&base)
        .arg(&ours)
        .arg(&theirs)
        .output()
        .expect("run merge-ids");

    assert_eq!(output.status.code(), Some(1));
    assert!(
        !output.stderr.is_empty(),
        "driver should explain the failure on stderr"
    );
    assert_eq!(
        fs::read_to_string(&ours).expect("read ours"),
        ours_text,
        "ours must not be modified when an input is invalid"
    );
}
