//! Tests on temporary repositories only. Every system-git invocation gets
//! isolated config and author env vars; the process environment also hides the
//! user's global and system git config from gix.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Once;
use std::sync::atomic::{AtomicUsize, Ordering};

use eostudio_core::index::RefIndex;
use eostudio_core::keys::Key;
use eostudio_core::map_model::{
    GraphicRow, GraphicTile, GridRow, GridTile, MapDocument, entity_record, set_map_name,
    set_map_size,
};
use eostudio_core::project::{NativeFs, Project, QuestDialect, QuestSource, blank_record};
use eostudio_core::record::{Record, Value};
use eostudio_core::schema::{DefaultValue, EditorHints, Field, FieldType};
use eostudio_core::schema_edit::{SchemaCommand, default_entity_layer, default_graphic_layer};

use crate::diff::{DiffSide, EditStatus, FileChange, TextLineKind};
use crate::error::GitError;
use crate::map_diff::MapEntityKind;
use crate::project::{PathKind, map_path};
use crate::repo::{ConflictKind, ConflictSide, GitRepo, RepoOperation, StatusKind};

fn init_env() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        // SAFETY: every test calls init_env before spawning git or opening a
        // repository; this process only runs temporary-repository tests.
        unsafe {
            std::env::set_var("GIT_CONFIG_GLOBAL", null_config_path());
            std::env::set_var("GIT_CONFIG_NOSYSTEM", "1");
        }
    });
}

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        init_env();
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "eostudio-git-test-{}-{label}-{id}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

fn null_config_path() -> &'static str {
    if cfg!(windows) { "NUL" } else { "/dev/null" }
}

fn git_command(dir: Option<&Path>, args: &[&str]) -> std::process::Output {
    init_env();
    let mut command = Command::new("git");
    if let Some(dir) = dir {
        command.arg("-C").arg(dir);
    }
    command
        .args(args)
        .env("GIT_CONFIG_GLOBAL", null_config_path())
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "System Author")
        .env("GIT_AUTHOR_EMAIL", "system-author@example.test")
        .env("GIT_COMMITTER_NAME", "System Committer")
        .env("GIT_COMMITTER_EMAIL", "system-committer@example.test")
        .env("GIT_AUTHOR_DATE", "2026-01-02T03:04:05+0000")
        .env("GIT_COMMITTER_DATE", "2026-01-02T03:04:05+0000")
        .output()
        .expect("run system git")
}

fn git_ok(dir: Option<&Path>, args: &[&str]) -> String {
    let output = git_command(dir, args);
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn init_repo(root: &Path) {
    std::fs::create_dir_all(root).expect("create repo dir");
    git_ok(Some(root), &["init", "-b", "main"]);
    git_ok(Some(root), &["config", "core.autocrlf", "false"]);
    git_ok(Some(root), &["config", "user.name", "Config Author"]);
    git_ok(
        Some(root),
        &["config", "user.email", "config-author@example.test"],
    );
}

fn write_file(root: &Path, relative: &str, contents: &str) {
    let path = root.join(relative);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("create parent dir");
    }
    std::fs::write(path, contents).expect("write file");
}

fn status_for<'a>(
    statuses: &'a [crate::repo::FileStatus],
    path: &str,
) -> &'a crate::repo::FileStatus {
    statuses
        .iter()
        .find(|entry| entry.path == path)
        .unwrap_or_else(|| panic!("missing status for {path}: {statuses:?}"))
}

fn save_project(project: &mut Project, root: &Path) {
    let root_text = root.to_str().expect("UTF-8 temp path");
    project
        .save(&NativeFs, root_text)
        .expect("save project to temp dir");
}

fn git_add_all_commit(root: &Path, message: &str) {
    git_ok(Some(root), &["add", "-A"]);
    git_ok(Some(root), &["commit", "-m", message]);
}

#[test]
fn status_reports_staged_unstaged_untracked_and_deleted() {
    let temp = TempDir::new("status");
    let root = temp.path();
    init_repo(root);
    write_file(root, "staged.txt", "one\n");
    write_file(root, "unstaged.txt", "one\n");
    write_file(root, "deleted.txt", "one\n");
    git_add_all_commit(root, "base");

    write_file(root, "staged.txt", "two\n");
    git_ok(Some(root), &["add", "staged.txt"]);
    write_file(root, "unstaged.txt", "two\n");
    std::fs::remove_file(root.join("deleted.txt")).expect("delete file");
    write_file(root, "untracked.txt", "new\n");

    let repo = GitRepo::open(root).expect("open repo");
    let statuses = repo.status().expect("status");
    let staged = status_for(&statuses, "staged.txt");
    assert_eq!(staged.staged, Some(StatusKind::Modified));
    assert_eq!(staged.unstaged, None);
    assert!(!staged.conflicted);
    let unstaged = status_for(&statuses, "unstaged.txt");
    assert_eq!(unstaged.staged, None);
    assert_eq!(unstaged.unstaged, Some(StatusKind::Modified));
    let deleted = status_for(&statuses, "deleted.txt");
    assert_eq!(deleted.unstaged, Some(StatusKind::Deleted));
    let untracked = status_for(&statuses, "untracked.txt");
    assert!(untracked.untracked);
    assert!(untracked.is_dirty());
}

#[test]
fn status_reports_conflicted_paths_and_refuses_commit() {
    let temp = TempDir::new("conflict");
    let root = temp.path();
    init_repo(root);
    write_file(root, "conflict.txt", "base\n");
    git_add_all_commit(root, "base");

    git_ok(Some(root), &["checkout", "-b", "side"]);
    write_file(root, "conflict.txt", "side\n");
    git_add_all_commit(root, "side change");
    git_ok(Some(root), &["checkout", "main"]);
    write_file(root, "conflict.txt", "main\n");
    git_add_all_commit(root, "main change");
    let merge = git_command(Some(root), &["merge", "--no-edit", "side"]);
    assert!(!merge.status.success(), "merge should conflict");

    let repo = GitRepo::open(root).expect("open repo");
    let statuses = repo.status().expect("status");
    let conflict = status_for(&statuses, "conflict.txt");
    assert!(conflict.conflicted);
    assert!(conflict.is_dirty());
    let error = repo.commit("should fail").expect_err("conflicted commit");
    assert!(error.to_string().contains("conflict"), "{error}");
}

#[test]
fn stage_and_unstage_paths_round_trip() {
    let temp = TempDir::new("stage");
    let root = temp.path();
    init_repo(root);
    write_file(root, "tracked.txt", "one\n");
    git_add_all_commit(root, "base");

    let repo = GitRepo::open(root).expect("open repo");
    write_file(root, "new.txt", "new\n");
    repo.stage(&["new.txt"]).expect("stage new");
    let statuses = repo.status().expect("status");
    let new_status = status_for(&statuses, "new.txt");
    assert_eq!(new_status.staged, Some(StatusKind::Added));
    assert!(!new_status.untracked);

    repo.unstage(&["new.txt"]).expect("unstage new");
    let statuses = repo.status().expect("status");
    let new_status = status_for(&statuses, "new.txt");
    assert_eq!(new_status.staged, None);
    assert!(new_status.untracked);

    write_file(root, "tracked.txt", "two\n");
    repo.stage(&["tracked.txt"]).expect("stage modified");
    let statuses = repo.status().expect("status");
    let tracked = status_for(&statuses, "tracked.txt");
    assert_eq!(tracked.staged, Some(StatusKind::Modified));
    assert_eq!(tracked.unstaged, None);

    repo.unstage(&["tracked.txt"]).expect("unstage modified");
    let statuses = repo.status().expect("status");
    let tracked = status_for(&statuses, "tracked.txt");
    assert_eq!(tracked.staged, None);
    assert_eq!(tracked.unstaged, Some(StatusKind::Modified));

    std::fs::remove_file(root.join("tracked.txt")).expect("delete tracked");
    repo.stage(&["tracked.txt"]).expect("stage deletion");
    let statuses = repo.status().expect("status");
    let tracked = status_for(&statuses, "tracked.txt");
    assert_eq!(tracked.staged, Some(StatusKind::Deleted));
    assert_eq!(tracked.unstaged, None);

    repo.unstage(&["tracked.txt"]).expect("unstage deletion");
    let statuses = repo.status().expect("status");
    let tracked = status_for(&statuses, "tracked.txt");
    assert_eq!(tracked.staged, None);
    assert_eq!(tracked.unstaged, Some(StatusKind::Deleted));
}

#[test]
fn commit_uses_author_from_git_config() {
    let temp = TempDir::new("commit");
    let root = temp.path();
    init_repo(root);
    write_file(root, "file.txt", "hello\n");
    let repo = GitRepo::open(root).expect("open repo");
    repo.stage(&["file.txt"]).expect("stage");
    let commit = repo.commit("Initial commit").expect("commit");
    assert_eq!(commit.summary, "Initial commit");
    assert_eq!(commit.author_name, "Config Author");
    assert_eq!(commit.author_email, "config-author@example.test");
    assert_eq!(commit.short_id.len(), 7);
    assert!(repo.status().expect("status").is_empty());

    write_file(root, "file.txt", "second\n");
    repo.stage(&["file.txt"]).expect("stage second");
    let second = repo.commit("Second commit").expect("commit second");
    assert_eq!(second.summary, "Second commit");
}

#[test]
fn branches_create_switch_and_dirty_refusal() {
    let temp = TempDir::new("branches");
    let root = temp.path();
    init_repo(root);
    write_file(root, "main.txt", "main\n");
    let repo = GitRepo::open(root).expect("open repo");
    repo.stage(&["main.txt"]).expect("stage");
    repo.commit("base").expect("commit");

    let list = repo.branches().expect("branches");
    assert_eq!(list.current.as_deref(), Some("main"));
    assert_eq!(list.branches.len(), 1);
    assert!(list.branches[0].is_current);

    repo.create_branch("topic").expect("create branch");
    let duplicate = repo.create_branch("topic").expect_err("duplicate branch");
    assert!(matches!(duplicate, GitError::BranchExists { .. }));
    let list = repo.branches().expect("branches");
    assert!(list.branches.iter().any(|branch| branch.name == "topic"));
    assert_eq!(list.current.as_deref(), Some("main"));

    repo.switch_branch("topic").expect("switch topic");
    let list = repo.branches().expect("branches");
    assert_eq!(list.current.as_deref(), Some("topic"));
    write_file(root, "topic.txt", "topic\n");
    write_file(root, "main.txt", "topic main\n");
    repo.stage(&["topic.txt", "main.txt"]).expect("stage topic");
    repo.commit("topic change").expect("commit topic");

    repo.switch_branch("main").expect("switch main");
    assert!(!root.join("topic.txt").exists());
    assert_eq!(
        std::fs::read_to_string(root.join("main.txt")).expect("read main"),
        "main\n"
    );
    let list = repo.branches().expect("branches");
    assert_eq!(list.current.as_deref(), Some("main"));

    write_file(root, "main.txt", "dirty\n");
    let error = repo.switch_branch("topic").expect_err("dirty switch");
    match error {
        GitError::Dirty { paths } => assert!(paths.iter().any(|path| path == "main.txt")),
        other => panic!("expected dirty error, got {other}"),
    }

    let missing = repo.switch_branch("missing").expect_err("missing branch");
    assert!(matches!(missing, GitError::BranchNotFound { .. }));
}

#[test]
fn history_repository_and_per_path_with_exact_rename() {
    let temp = TempDir::new("history");
    let root = temp.path();
    init_repo(root);
    let repo = GitRepo::open(root).expect("open repo");
    write_file(root, "a.txt", "a1\n");
    repo.stage(&["a.txt"]).expect("stage");
    repo.commit("first").expect("commit first");
    write_file(root, "a.txt", "a2\n");
    repo.stage(&["a.txt"]).expect("stage");
    repo.commit("second").expect("commit second");
    write_file(root, "b.txt", "b\n");
    repo.stage(&["b.txt"]).expect("stage");
    repo.commit("third").expect("commit third");
    let renamed = std::fs::rename(root.join("b.txt"), root.join("c.txt")).is_ok();
    assert!(renamed);
    repo.stage(&["b.txt", "c.txt"]).expect("stage rename");
    repo.commit("rename b to c").expect("commit rename");

    let history = repo.history(Some(10)).expect("history");
    let summaries: Vec<&str> = history
        .iter()
        .map(|commit| commit.summary.as_str())
        .collect();
    assert_eq!(summaries, vec!["rename b to c", "third", "second", "first"]);
    let limited = repo.history(Some(2)).expect("limited history");
    assert_eq!(limited.len(), 2);
    assert_eq!(limited[0].summary, "rename b to c");

    let a_history = repo.history_path("a.txt", None).expect("a history");
    let a_summaries: Vec<&str> = a_history
        .iter()
        .map(|commit| commit.summary.as_str())
        .collect();
    assert_eq!(a_summaries, vec!["second", "first"]);

    let c_history = repo.history_path("c.txt", None).expect("c history");
    let c_summaries: Vec<&str> = c_history
        .iter()
        .map(|commit| commit.summary.as_str())
        .collect();
    assert_eq!(c_summaries, vec!["rename b to c", "third"]);
}

#[test]
fn text_at_revision_reads_old_and_new_versions() {
    let temp = TempDir::new("blob");
    let root = temp.path();
    init_repo(root);
    let repo = GitRepo::open(root).expect("open repo");
    write_file(root, "file.txt", "old line\n");
    repo.stage(&["file.txt"]).expect("stage");
    repo.commit("first").expect("commit first");
    write_file(root, "file.txt", "new line\n");
    repo.stage(&["file.txt"]).expect("stage");
    repo.commit("second").expect("commit second");

    assert_eq!(
        repo.text_at("HEAD", "file.txt").expect("head text"),
        Some("new line\n".to_owned())
    );
    assert_eq!(
        repo.text_at("HEAD~1", "file.txt").expect("parent text"),
        Some("old line\n".to_owned())
    );
    assert_eq!(repo.bytes_at("HEAD", "missing.txt").expect("missing"), None);
}

#[test]
fn push_pull_fetch_local_bare_remote_and_failing_remote() {
    let temp = TempDir::new("network");
    let remote = temp.path().join("remote.git");
    let repo_a = temp.path().join("a");
    let repo_b = temp.path().join("b");
    std::fs::create_dir_all(&remote).expect("create bare dir");
    git_ok(Some(&remote), &["init", "--bare", "-b", "main"]);
    init_repo(&repo_a);
    write_file(&repo_a, "file.txt", "one\n");
    let a = GitRepo::open(&repo_a).expect("open a");
    a.stage(&["file.txt"]).expect("stage");
    a.commit("first").expect("commit");
    let remote_url = remote.to_str().expect("remote path");
    git_ok(Some(&repo_a), &["remote", "add", "origin", remote_url]);

    let push = a.push(Some("origin"), Some("main")).expect("push");
    assert!(!push.lines.is_empty(), "push should report progress lines");
    let remote_head = git_ok(
        None,
        &["--git-dir", remote_url, "rev-parse", "refs/heads/main"],
    );
    assert!(!remote_head.trim().is_empty());

    git_ok(
        Some(temp.path()),
        &["clone", remote_url, repo_b.to_str().expect("repo b path")],
    );
    git_ok(Some(&repo_b), &["config", "core.autocrlf", "false"]);
    git_ok(Some(&repo_b), &["config", "user.name", "Config Author"]);
    git_ok(
        Some(&repo_b),
        &["config", "user.email", "config-author@example.test"],
    );
    let b = GitRepo::open(&repo_b).expect("open b");

    write_file(&repo_a, "second.txt", "two\n");
    a.stage(&["second.txt"]).expect("stage second");
    a.commit("second").expect("commit second");
    let push2 = a.push(Some("origin"), Some("main")).expect("push second");
    assert!(!push2.lines.is_empty());
    let pushed_id = git_ok(Some(&repo_a), &["rev-parse", "HEAD"]);
    assert_eq!(pushed_id.trim().len(), 40);

    let fetch = b.fetch(Some("origin")).expect("fetch");
    assert!(
        !fetch.lines.is_empty(),
        "fetch should report progress lines"
    );
    let fetched_remote = git_ok(Some(&repo_b), &["rev-parse", "origin/main"]);
    assert_eq!(fetched_remote.trim(), pushed_id.trim());

    let pull = b.pull(Some("origin"), Some("main")).expect("pull");
    assert!(!pull.lines.is_empty(), "pull should report progress lines");
    assert_eq!(
        std::fs::read_to_string(repo_b.join("second.txt")).expect("pulled file"),
        "two\n"
    );

    let error = a
        .push(Some("no-such-remote"), Some("main"))
        .expect_err("failing remote");
    match error {
        GitError::GitCommand {
            operation, stderr, ..
        } => {
            assert_eq!(operation, "push");
            assert!(!stderr.is_empty(), "error should include git's stderr");
            assert!(
                stderr.contains("no-such-remote") || stderr.contains("does not appear"),
                "{stderr}"
            );
        }
        other => panic!("expected git command error, got {other}"),
    }
    let error = a.fetch(Some("no-such-remote")).expect_err("failing fetch");
    assert!(matches!(
        error,
        GitError::GitCommand {
            operation: "fetch",
            ..
        }
    ));
}

#[test]
fn project_paths_map_to_kind_table_and_key() {
    let record = map_path("items/wooden_sword.toml");
    assert_eq!(record.kind, PathKind::Record);
    assert_eq!(record.table.as_deref(), Some("items"));
    assert_eq!(record.key.as_deref(), Some("wooden_sword"));
    assert_eq!(record.record_key().expect("key").as_str(), "wooden_sword");

    let map = map_path("maps/aeven.toml");
    assert_eq!(map.kind, PathKind::Map);
    assert_eq!(map.table.as_deref(), Some("maps"));
    assert_eq!(map.key.as_deref(), Some("aeven"));

    let quest = map_path("quests/intro.oqf");
    assert_eq!(quest.kind, PathKind::Quest);
    assert_eq!(quest.table.as_deref(), Some("quests"));
    assert_eq!(quest.key.as_deref(), Some("intro"));

    let quest_meta = map_path("quests/intro.toml");
    assert_eq!(quest_meta.kind, PathKind::QuestMeta);
    assert_eq!(quest_meta.key.as_deref(), Some("intro"));

    let gui = map_path("gui/screens/main-menu.toml");
    assert_eq!(gui.kind, PathKind::Gui);
    assert_eq!(gui.key.as_deref(), Some("screens/main-menu.toml"));

    let client = map_path("client/help/faq.txt");
    assert_eq!(client.kind, PathKind::Client);
    assert_eq!(client.table.as_deref(), Some("client"));
    assert_eq!(client.key.as_deref(), Some("help/faq.txt"));

    let schema = map_path("schema/items.toml");
    assert_eq!(schema.kind, PathKind::Schema);
    assert_eq!(schema.table.as_deref(), Some("items"));

    assert_eq!(map_path("eostudio.toml").kind, PathKind::Manifest);
    assert_eq!(map_path("ids.lock.toml").kind, PathKind::Lock);
    assert_eq!(map_path("formulas.toml").kind, PathKind::Formulas);
    assert_eq!(map_path("gfx/gfx001/5.png").kind, PathKind::Graphics);
    let layer = map_path("gfx/gfx021/layers/7/101-0.toml");
    assert_eq!(layer.kind, PathKind::Graphics);
    assert_eq!(layer.key.as_deref(), Some("gfx021/layers/7/101-0.toml"));
    assert_eq!(
        map_path("passthrough/server/foo.txt").kind,
        PathKind::Passthrough
    );
    assert_eq!(map_path("README.md").kind, PathKind::Other);
}

fn base_project() -> Project {
    Project::from_preset("0.3.x", "Git Diff Test").expect("preset project")
}

fn add_item(project: &mut Project, key: &str, name: &str, graphic: i64) {
    let schema = project.schema("items").expect("items schema").clone();
    let mut record = blank_record(&schema);
    record.insert("name".into(), Value::Str(name.to_owned()));
    record.insert("graphic_id".into(), Value::Int(graphic));
    project.insert_record("items", Key::new(key).expect("key"), record);
}

#[test]
fn semantic_diff_records_fields_with_labels_and_added_deleted() {
    let temp = TempDir::new("record-diff");
    let root = temp.path();
    init_repo(root);
    let mut project = base_project();
    add_item(&mut project, "wooden_sword", "Wooden Sword", 100);
    add_item(&mut project, "old_item", "Old Item", 50);
    save_project(&mut project, root);
    git_add_all_commit(root, "base project");

    add_item(&mut project, "wooden_sword", "Iron Sword", 101);
    add_item(&mut project, "iron_sword", "Iron Sword", 102);
    project
        .remove_record("items", &Key::new("old_item").expect("key"))
        .expect("remove old item");
    save_project(&mut project, root);

    let repo = GitRepo::open(root).expect("open repo");
    let diff = repo
        .semantic_diff(DiffSide::Revision("HEAD"), DiffSide::WorkingTree)
        .expect("semantic diff");

    let wooden = diff
        .file("items/wooden_sword.toml")
        .expect("wooden changed");
    assert_eq!(wooden.mapping.kind, PathKind::Record);
    assert_eq!(wooden.mapping.table.as_deref(), Some("items"));
    assert_eq!(wooden.mapping.key.as_deref(), Some("wooden_sword"));
    assert_eq!(wooden.name.as_deref(), Some("Iron Sword"));
    let FileChange::Record(record) = &wooden.change else {
        panic!("expected record diff");
    };
    assert_eq!(record.status, EditStatus::Modified);
    assert_eq!(record.name, "Iron Sword");
    let name_change = record
        .fields
        .iter()
        .find(|change| change.field == "name")
        .expect("name change");
    assert_eq!(name_change.label, "Name");
    assert_eq!(name_change.before.as_deref(), Some("Wooden Sword"));
    assert_eq!(name_change.after.as_deref(), Some("Iron Sword"));
    let graphic_change = record
        .fields
        .iter()
        .find(|change| change.field == "graphic_id")
        .expect("graphic change");
    assert_eq!(graphic_change.label, "Graphic");
    assert_eq!(graphic_change.before.as_deref(), Some("100"));
    assert_eq!(graphic_change.after.as_deref(), Some("101"));

    let added = diff.file("items/iron_sword.toml").expect("added record");
    let FileChange::Record(record) = &added.change else {
        panic!("expected record diff");
    };
    assert_eq!(record.status, EditStatus::Added);
    assert_eq!(record.name, "Iron Sword");

    let deleted = diff.file("items/old_item.toml").expect("deleted record");
    let FileChange::Record(record) = &deleted.change else {
        panic!("expected record diff");
    };
    assert_eq!(record.status, EditStatus::Deleted);
    assert_eq!(record.name, "Old Item");

    // Revision against revision produces the same semantic diff.
    git_add_all_commit(root, "edit records");
    let committed = repo
        .semantic_diff(DiffSide::Revision("HEAD~1"), DiffSide::Revision("HEAD"))
        .expect("revision diff");
    assert_eq!(committed, diff);
}

fn sample_map(project: &Project) -> MapDocument {
    let schema = project.map_schema().expect("maps schema").clone();
    let mut document = MapDocument::empty(&schema);
    document.header.insert(
        "rid".into(),
        Value::List(vec![Value::Int(1), Value::Int(2)]),
    );
    set_map_name(&mut document, &schema, "Aeven");
    set_map_size(&mut document, &schema, 20, 20);
    let mut music = Record::new();
    music.insert("id".into(), Value::Int(4));
    music.insert(
        "control".into(),
        Value::Enum("interrupt_if_different_play_once".into()),
    );
    document.header.insert("music".into(), Value::Struct(music));
    document
        .header
        .insert("can_scroll".into(), Value::Bool(false));
    document.header.insert("relog_x".into(), Value::Int(5));
    document.header.insert("relog_y".into(), Value::Int(6));
    document
        .graphic_layers
        .get_mut("ground")
        .unwrap()
        .rows
        .push(GraphicRow {
            y: 2,
            tiles: vec![GraphicTile { x: 3, graphic: 101 }],
        });
    document.entity_layers.insert(
        "spawns".into(),
        vec![entity_record(
            &schema,
            "spawns",
            &[
                ("x", Value::Int(4)),
                ("y", Value::Int(5)),
                (
                    "npc",
                    Value::Ref(eostudio_core::record::RefValue::Key(
                        Key::new("guard").expect("key"),
                    )),
                ),
                ("spawn_type", Value::Int(1)),
                ("time", Value::Int(60)),
                ("amount", Value::Int(1)),
            ],
        )],
    );
    document
}

#[test]
fn semantic_diff_maps_reports_tile_and_entity_changes() {
    let temp = TempDir::new("map-diff");
    let root = temp.path();
    init_repo(root);
    let mut project = base_project();
    let map_key = Key::new("aeven").expect("key");
    let map = sample_map(&project);
    project.insert_map_document(map_key.clone(), map);
    save_project(&mut project, root);
    git_add_all_commit(root, "base map");

    let map = project.map_document_mut(&map_key).expect("map exists");
    map.graphic_layers.get_mut("ground").unwrap().rows[0].tiles[0].graphic = 202;
    let spawn = &mut map.entity_layers.get_mut("spawns").unwrap()[0];
    spawn.insert("spawn_type".into(), Value::Int(2));
    if let Some(Value::Struct(music)) = map.header.get_mut("music") {
        music.insert("id".into(), Value::Int(7));
    }
    save_project(&mut project, root);

    let repo = GitRepo::open(root).expect("open repo");
    let diff = repo
        .semantic_diff(DiffSide::Revision("HEAD"), DiffSide::WorkingTree)
        .expect("semantic diff");
    let file = diff.file("maps/aeven.toml").expect("map changed");
    assert_eq!(file.mapping.kind, PathKind::Map);
    assert_eq!(file.mapping.key.as_deref(), Some("aeven"));
    let FileChange::Map(map_diff) = &file.change else {
        panic!("expected map diff");
    };
    assert_eq!(map_diff.status, EditStatus::Modified);
    assert_eq!(map_diff.name, "Aeven");
    let tile = map_diff
        .tiles
        .iter()
        .find(|tile| tile.layer == "ground" && tile.x == 3 && tile.y == 2)
        .expect("ground tile change");
    assert_eq!(tile.before, Some(101));
    assert_eq!(tile.after, Some(202));
    let entity = map_diff
        .entities
        .iter()
        .find(|entity| entity.kind == MapEntityKind::Spawn && entity.x == 4 && entity.y == 5)
        .expect("spawn change");
    assert!(
        entity
            .before
            .as_deref()
            .is_some_and(|text| text.contains("spawn_type=fast")),
        "{entity:?}"
    );
    assert!(
        entity
            .after
            .as_deref()
            .is_some_and(|text| text.contains("spawn_type=quick")),
        "{entity:?}"
    );
    assert!(
        map_diff.header.iter().any(|change| change.field == "music"),
        "{map_diff:?}"
    );
}

#[test]
fn semantic_diff_maps_handles_custom_picture_objects_header_and_tile_type() {
    let temp = TempDir::new("custom-map-diff");
    let root = temp.path();
    init_repo(root);
    let mut project = base_project();
    let mut refs = RefIndex::build(&project);
    let weather = Field {
        name: "weather".into(),
        ty: FieldType::String { max_length: 24 },
        reserved: false,
        roles: Vec::new(),
        reference: None,
        element_reference: None,
        hints: EditorHints {
            label: Some("Weather".into()),
            ..Default::default()
        },
        default: Some(DefaultValue::String("Clear".into())),
        span: None,
    };
    let field_position = project.schema("maps").unwrap().fields.len();
    SchemaCommand::add_field_with_layout(
        &project,
        "maps",
        "",
        field_position,
        weather,
        None,
        Some("emf".into()),
    )
    .unwrap()
    .apply(&mut project, &mut refs)
    .expect("add weather field");
    SchemaCommand::add_graphic_layer(
        &project,
        default_graphic_layer("aura".into(), "Aura".into(), "gfx003".into()),
        Some("emf".into()),
    )
    .unwrap()
    .apply(&mut project, &mut refs)
    .expect("add aura layer");
    SchemaCommand::add_entity_layer(
        &project,
        default_entity_layer("lights".into(), "Lights".into()),
        Some("emf".into()),
    )
    .unwrap()
    .apply(&mut project, &mut refs)
    .expect("add lights layer");
    let radius = Field {
        name: "radius".into(),
        ty: FieldType::Int { min: 0, max: 255 },
        reserved: false,
        roles: Vec::new(),
        reference: None,
        element_reference: None,
        hints: EditorHints {
            label: Some("Radius".into()),
            ..Default::default()
        },
        default: Some(DefaultValue::Int(3)),
        span: None,
    };
    SchemaCommand::add_entity_field(
        &project,
        "lights",
        2,
        radius,
        Some(DefaultValue::Int(3)),
        Some("emf".into()),
    )
    .unwrap()
    .apply(&mut project, &mut refs)
    .expect("add radius");
    SchemaCommand::add_tile_type(
        &project,
        "specs",
        "Light Source",
        "light_source",
        37,
        "#ffd070",
        "L",
        None,
    )
    .unwrap()
    .apply(&mut project, &mut refs)
    .expect("add tile type");
    let schema = project.schema("maps").expect("maps schema").clone();
    let map_key = Key::new("aeven").expect("key");
    let mut map = MapDocument::empty(&schema);
    set_map_name(&mut map, &schema, "Aeven");
    set_map_size(&mut map, &schema, 12, 12);
    map.header
        .insert("weather".into(), Value::Str("Foggy".into()));
    map.graphic_layers
        .get_mut("aura")
        .expect("aura layer")
        .rows
        .push(GraphicRow {
            y: 2,
            tiles: vec![GraphicTile { x: 2, graphic: 101 }],
        });
    let light = entity_record(
        &schema,
        "lights",
        &[
            ("x", Value::Int(3)),
            ("y", Value::Int(4)),
            ("radius", Value::Int(3)),
        ],
    );
    map.entity_layers.get_mut("lights").unwrap().push(light);
    map.grid_layers
        .get_mut("specs")
        .unwrap()
        .rows
        .push(GridRow {
            y: 5,
            tiles: vec![GridTile {
                x: 5,
                value: Value::Int(0),
            }],
        });
    project.insert_map_document(map_key.clone(), map);
    save_project(&mut project, root);
    git_add_all_commit(root, "base custom map");

    let map = project.map_document_mut(&map_key).expect("map exists");
    map.header
        .insert("weather".into(), Value::Str("Rainy".into()));
    map.graphic_layers.get_mut("aura").unwrap().rows[0].tiles[0].graphic = 202;
    map.entity_layers.get_mut("lights").unwrap()[0].insert("radius".into(), Value::Int(5));
    map.grid_layers.get_mut("specs").unwrap().rows[0].tiles[0].value =
        Value::Enum("light_source".into());
    save_project(&mut project, root);

    let repo = GitRepo::open(root).expect("open repo");
    let diff = repo
        .semantic_diff(DiffSide::Revision("HEAD"), DiffSide::WorkingTree)
        .expect("semantic diff");
    let file = diff.file("maps/aeven.toml").expect("map changed");
    let FileChange::Map(map_diff) = &file.change else {
        panic!("expected map diff");
    };
    assert!(
        map_diff.header.iter().any(|change| {
            change.field == "weather"
                && change.label == "Weather"
                && change.before == "Foggy"
                && change.after == "Rainy"
        }),
        "{map_diff:?}"
    );
    assert!(
        map_diff.tiles.iter().any(|tile| {
            tile.layer == "aura"
                && tile.x == 2
                && tile.y == 2
                && tile.before == Some(101)
                && tile.after == Some(202)
        }),
        "{map_diff:?}"
    );
    assert!(
        map_diff.tiles.iter().any(|tile| {
            tile.layer == "specs"
                && tile.x == 5
                && tile.y == 5
                && tile.before == Some(0)
                && tile.after == Some(37)
        }),
        "custom tile type change is tracked: {map_diff:?}"
    );
    let entity = map_diff
        .entities
        .iter()
        .find(|entity| {
            entity.kind == MapEntityKind::Custom("lights".into()) && entity.x == 3 && entity.y == 4
        })
        .expect("custom object change");
    assert!(
        entity
            .after
            .as_deref()
            .is_some_and(|text| text.contains("radius=5")),
        "{entity:?}"
    );
}

#[test]
fn semantic_diff_quest_and_client_text_hunks() {
    let temp = TempDir::new("text-diff");
    let root = temp.path();
    init_repo(root);
    let mut project = base_project();
    let quest_key = Key::new("intro").expect("key");
    project.insert_quest(
        quest_key.clone(),
        QuestSource {
            dialect: QuestDialect::Original,
            text: "state = 0\nsay hello\nfinish\n".to_owned(),
        },
    );
    project.insert_client_file(
        "help/faq.txt".to_owned(),
        b"line one\nline two\nline three\n".to_vec(),
    );
    save_project(&mut project, root);
    git_add_all_commit(root, "base text");

    project.insert_quest(
        quest_key,
        QuestSource {
            dialect: QuestDialect::Original,
            text: "state = 0\nsay goodbye\nfinish\n".to_owned(),
        },
    );
    project.insert_client_file(
        "help/faq.txt".to_owned(),
        b"line one\nline two changed\nline three\n".to_vec(),
    );
    save_project(&mut project, root);

    let repo = GitRepo::open(root).expect("open repo");
    let diff = repo
        .semantic_diff(DiffSide::Revision("HEAD"), DiffSide::WorkingTree)
        .expect("semantic diff");

    let quest_file = diff.file("quests/intro.oqf").expect("quest changed");
    assert_eq!(quest_file.mapping.kind, PathKind::Quest);
    let FileChange::Text(quest) = &quest_file.change else {
        panic!("expected quest text diff");
    };
    assert_eq!(quest.status, EditStatus::Modified);
    assert!(!quest.hunks.is_empty());
    let lines: Vec<_> = quest.hunks.iter().flat_map(|hunk| &hunk.lines).collect();
    assert!(
        lines
            .iter()
            .any(|line| { line.kind == TextLineKind::Removed && line.text == "say hello" })
    );
    assert!(
        lines
            .iter()
            .any(|line| { line.kind == TextLineKind::Added && line.text == "say goodbye" })
    );
    assert!(
        lines
            .iter()
            .any(|line| { line.kind == TextLineKind::Context && line.text == "state = 0" })
    );

    let client_file = diff.file("client/help/faq.txt").expect("client changed");
    assert_eq!(client_file.mapping.kind, PathKind::Client);
    let FileChange::Text(client) = &client_file.change else {
        panic!("expected client text diff");
    };
    assert_eq!(client.status, EditStatus::Modified);
    let client_lines: Vec<_> = client.hunks.iter().flat_map(|hunk| &hunk.lines).collect();
    assert!(
        client_lines
            .iter()
            .any(|line| { line.kind == TextLineKind::Removed && line.text == "line two" })
    );
    assert!(
        client_lines
            .iter()
            .any(|line| { line.kind == TextLineKind::Added && line.text == "line two changed" })
    );
}

fn setup_conflict_repo(label: &str) -> (TempDir, std::path::PathBuf, GitRepo) {
    let temp = TempDir::new(label);
    let root = temp.path().to_path_buf();
    init_repo(&root);
    write_file(&root, "mod.txt", "base\n");
    write_file(&root, "del_them.txt", "base\n");
    write_file(&root, "del_us.txt", "base\n");
    std::fs::write(
        root.join("b.png"),
        b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDRbase",
    )
    .expect("write png");
    git_add_all_commit(&root, "base");
    git_ok(Some(&root), &["checkout", "-b", "side"]);
    write_file(&root, "mod.txt", "side\n");
    write_file(&root, "del_them.txt", "side\n");
    std::fs::remove_file(root.join("del_us.txt")).expect("delete del_us on side");
    std::fs::write(
        root.join("b.png"),
        b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDRside",
    )
    .expect("write png side");
    write_file(&root, "added.txt", "side added\n");
    git_add_all_commit(&root, "side");
    git_ok(Some(&root), &["checkout", "main"]);
    write_file(&root, "mod.txt", "main\n");
    std::fs::remove_file(root.join("del_them.txt")).expect("delete del_them on main");
    write_file(&root, "del_us.txt", "main\n");
    std::fs::write(
        root.join("b.png"),
        b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDRmain",
    )
    .expect("write png main");
    write_file(&root, "added.txt", "main added\n");
    git_add_all_commit(&root, "main");
    let merge = git_command(Some(&root), &["merge", "side"]);
    assert!(!merge.status.success(), "merge should conflict");
    let repo = GitRepo::open(&root).expect("open repo");
    (temp, root, repo)
}

#[test]
fn status_reports_every_conflict_kind_and_binary_flag() {
    let (_temp, _root, repo) = setup_conflict_repo("conflict-kinds");
    let statuses = repo.status().expect("status");
    assert_eq!(
        status_for(&statuses, "mod.txt").conflict_kind,
        Some(ConflictKind::BothModified)
    );
    // del_them.txt was deleted on our side (HEAD/main) and modified by theirs.
    assert_eq!(
        status_for(&statuses, "del_them.txt").conflict_kind,
        Some(ConflictKind::DeletedByUs)
    );
    assert!(
        !status_for(&statuses, "del_them.txt").untracked,
        "a conflicted path stays tracked even when the merge left its worktree file in place"
    );
    // del_us.txt was modified on our side and deleted by theirs.
    assert_eq!(
        status_for(&statuses, "del_us.txt").conflict_kind,
        Some(ConflictKind::DeletedByThem)
    );
    assert_eq!(
        status_for(&statuses, "added.txt").conflict_kind,
        Some(ConflictKind::BothAdded)
    );
    let png = status_for(&statuses, "b.png");
    assert_eq!(png.conflict_kind, Some(ConflictKind::BothModified));
    assert!(png.binary, "PNG conflict is marked binary");
    assert!(!status_for(&statuses, "mod.txt").binary);

    let state = repo.operation_state().expect("operation state");
    let RepoOperation::Merge { heads, message } = state else {
        panic!("expected merge state, got {state:?}");
    };
    assert_eq!(heads.len(), 1);
    assert_eq!(heads[0].len(), 40);
    assert!(message.contains("side"), "{message}");
}

#[test]
fn stage_refuses_conflicted_files_with_markers_and_stages_the_rest() {
    let (_temp, root, repo) = setup_conflict_repo("stage-markers");
    write_file(&root, "new.txt", "new\n");
    let outcome = repo
        .stage_checked(&["mod.txt", "new.txt"])
        .expect("stage batch");
    assert!(
        outcome.staged.contains(&"new.txt".to_owned()),
        "{outcome:?}"
    );
    assert!(
        outcome
            .refused_conflict_markers
            .contains(&"mod.txt".to_owned()),
        "{outcome:?}"
    );
    let refused = repo
        .stage(&["mod.txt"])
        .expect_err("stage refuses a conflicted file with markers");
    assert!(refused.to_string().contains("mod.txt"), "{refused}");
    let statuses = repo.status().expect("status");
    assert!(
        status_for(&statuses, "mod.txt").conflicted,
        "conflicted file stays conflicted"
    );
    assert!(
        !status_for(&statuses, "new.txt").untracked,
        "the rest of the batch is staged"
    );
    let unmerged = git_ok(Some(&root), &["ls-files", "-u"]);
    assert!(unmerged.contains("mod.txt"), "{unmerged}");
    let new_entry = git_ok(Some(&root), &["ls-files", "--stage", "new.txt"]);
    assert!(new_entry.starts_with("100644 "), "{new_entry}");

    // Removing the markers lets Mark as Resolved stage it.
    write_file(&root, "mod.txt", "resolved\n");
    let outcome = repo.stage_checked(&["mod.txt"]).expect("stage resolved");
    assert!(outcome.staged.contains(&"mod.txt".to_owned()));
    assert!(outcome.refused_conflict_markers.is_empty());
    assert!(!status_for(&repo.status().expect("status"), "mod.txt").conflicted);
}

#[test]
fn resolve_conflicts_use_mine_and_theirs_handle_deletions_and_binary() {
    let (_temp, root, repo) = setup_conflict_repo("resolve-sides");
    // Use Mine on modified text, Both-added and PNG; use Theirs on deletions.
    repo.resolve_conflict("mod.txt", ConflictSide::Mine)
        .expect("mine mod");
    repo.resolve_conflict("added.txt", ConflictSide::Mine)
        .expect("mine added");
    repo.resolve_conflict("b.png", ConflictSide::Mine)
        .expect("mine png");
    repo.resolve_conflict("del_them.txt", ConflictSide::Mine)
        .expect("mine deleted file");
    repo.resolve_conflict("del_us.txt", ConflictSide::Theirs)
        .expect("theirs deleted file");
    assert_eq!(
        std::fs::read_to_string(root.join("mod.txt")).unwrap(),
        "main\n"
    );
    assert_eq!(
        std::fs::read(root.join("b.png")).unwrap(),
        b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDRmain"
    );
    assert_eq!(
        std::fs::read_to_string(root.join("added.txt")).unwrap(),
        "main added\n"
    );
    assert!(!root.join("del_them.txt").exists(), "mine deleted the file");
    assert!(!root.join("del_us.txt").exists(), "theirs deleted the file");
    let statuses = repo.status().expect("status");
    assert!(
        statuses.iter().all(|entry| !entry.conflicted),
        "{statuses:?}"
    );
    let commit = repo.commit("merge sides").expect("merge commit");
    assert_eq!(commit.summary, "merge sides");
    let parents = git_ok(Some(&root), &["log", "-1", "--format=%P"]);
    assert_eq!(parents.split_whitespace().count(), 2, "{parents}");
    assert!(!root.join(".git/MERGE_HEAD").exists());
    assert!(!root.join(".git/MERGE_MSG").exists());
    assert!(
        git_ok(Some(&root), &["status", "--porcelain"])
            .trim()
            .is_empty()
    );
    git_ok(Some(&root), &["fsck", "--no-dangling"]);

    // Now check Use Theirs for the content conflicts and both sides for both-added.
    let temp = TempDir::new("resolve-theirs");
    let root = temp.path();
    init_repo(root);
    write_file(root, "a.txt", "base\n");
    write_file(root, "b.txt", "base\n");
    std::fs::write(
        root.join("c.png"),
        b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDRbase",
    )
    .unwrap();
    git_add_all_commit(root, "base");
    git_ok(Some(root), &["checkout", "-b", "side"]);
    write_file(root, "a.txt", "side\n");
    write_file(root, "both.txt", "side both\n");
    std::fs::write(
        root.join("c.png"),
        b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDRside",
    )
    .unwrap();
    git_add_all_commit(root, "side");
    git_ok(Some(root), &["checkout", "main"]);
    write_file(root, "a.txt", "main\n");
    write_file(root, "b.txt", "main\n");
    write_file(root, "both.txt", "main both\n");
    std::fs::write(
        root.join("c.png"),
        b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDRmain",
    )
    .unwrap();
    git_add_all_commit(root, "main");
    let merge = git_command(Some(root), &["merge", "side"]);
    assert!(!merge.status.success());
    let repo = GitRepo::open(root).expect("open repo");
    let resolved = repo
        .resolve_all_conflicts(ConflictSide::Theirs)
        .expect("resolve all theirs");
    assert!(resolved.contains(&"a.txt".to_owned()), "{resolved:?}");
    assert!(resolved.contains(&"both.txt".to_owned()), "{resolved:?}");
    assert!(resolved.contains(&"c.png".to_owned()), "{resolved:?}");
    assert_eq!(
        std::fs::read_to_string(root.join("a.txt")).unwrap(),
        "side\n"
    );
    assert_eq!(
        std::fs::read_to_string(root.join("both.txt")).unwrap(),
        "side both\n"
    );
    assert_eq!(
        std::fs::read(root.join("c.png")).unwrap(),
        b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDRside"
    );
    assert_eq!(
        std::fs::read_to_string(root.join("b.txt")).unwrap(),
        "main\n"
    );
    repo.commit("theirs merge").expect("commit");
    let parents = git_ok(Some(root), &["log", "-1", "--format=%P"]);
    assert_eq!(parents.split_whitespace().count(), 2, "{parents}");
    git_ok(Some(root), &["fsck", "--no-dangling"]);
}

#[test]
fn crlf_conflict_markers_are_detected_and_resolution_preserves_crlf() {
    let temp = TempDir::new("crlf-conflict");
    let root = temp.path();
    init_repo(root);
    git_ok(Some(root), &["config", "core.autocrlf", "true"]);
    std::fs::write(root.join("win.txt"), b"base\r\nline\r\n").unwrap();
    std::fs::write(root.join("edit.txt"), b"one\r\ntwo\r\nthree\r\n").unwrap();
    git_add_all_commit(root, "base");
    // With core.autocrlf=true, staging a CRLF edit must normalise only the
    // index blob (LF) without turning the change into a whole-file rewrite.
    std::fs::write(root.join("edit.txt"), b"one\r\nTWO\r\nthree\r\n").unwrap();
    let repo = GitRepo::open(root).expect("open repo");
    repo.stage(&["edit.txt"]).expect("stage crlf edit");
    let staged_blob = git_ok(Some(root), &["show", ":edit.txt"]);
    assert_eq!(staged_blob, "one\nTWO\nthree\n");
    let numstat = git_ok(Some(root), &["diff", "--cached", "--numstat", "edit.txt"]);
    assert!(
        numstat.starts_with("1\t1\tedit.txt"),
        "only one line changed, not whole-file CRLF churn: {numstat:?}"
    );
    assert_eq!(
        std::fs::read(root.join("edit.txt")).unwrap(),
        b"one\r\nTWO\r\nthree\r\n"
    );
    repo.discard(&["edit.txt"]).expect("discard crlf edit");
    assert_eq!(
        std::fs::read(root.join("edit.txt")).unwrap(),
        b"one\r\ntwo\r\nthree\r\n",
        "discard restores CRLF line endings in the working tree"
    );
    let status = git_ok(Some(root), &["status", "--porcelain"]);
    assert!(status.trim().is_empty(), "discard is clean: {status}");
    git_ok(Some(root), &["checkout", "-b", "side"]);
    std::fs::write(root.join("win.txt"), b"side\r\nline\r\n").unwrap();
    git_add_all_commit(root, "side");
    git_ok(Some(root), &["checkout", "main"]);
    std::fs::write(root.join("win.txt"), b"main\r\nline\r\n").unwrap();
    git_add_all_commit(root, "main");
    let merge = git_command(Some(root), &["merge", "side"]);
    assert!(!merge.status.success());
    let repo = GitRepo::open(root).expect("open repo");
    assert!(status_for(&repo.status().expect("status"), "win.txt").conflicted);
    let outcome = repo
        .stage_checked(&["win.txt"])
        .expect("stage crlf conflict");
    assert!(
        outcome
            .refused_conflict_markers
            .contains(&"win.txt".to_owned()),
        "CRLF conflict markers are detected: {outcome:?}"
    );
    assert!(repo.stage(&["win.txt"]).is_err());
    repo.resolve_conflict("win.txt", ConflictSide::Theirs)
        .expect("resolve theirs");
    assert_eq!(
        std::fs::read(root.join("win.txt")).unwrap(),
        b"side\r\nline\r\n",
        "resolving keeps CRLF in the working tree"
    );
    assert_eq!(git_ok(Some(root), &["show", ":win.txt"]), "side\nline\n");
    let status = git_ok(Some(root), &["status", "--porcelain"]);
    assert!(
        status.lines().any(|line| line == "M  win.txt"),
        "resolution is staged with no whole-file CRLF churn: {status:?}"
    );
    let numstat = git_ok(Some(root), &["diff", "--cached", "--numstat", "win.txt"]);
    assert!(
        numstat.starts_with("1\t1\twin.txt"),
        "only one line changed after resolving: {numstat:?}"
    );
    repo.commit("crlf merge").expect("commit");
    git_ok(Some(root), &["fsck", "--no-dangling"]);
}

#[test]
fn crlf_checkout_is_clean_in_status_and_semantic_diff() {
    let temp = TempDir::new("crlf-status");
    let root = temp.path();
    init_repo(root);
    git_ok(Some(root), &["config", "core.autocrlf", "true"]);
    write_file(root, "client/help/index.txt", "Hello\nWorld\n");
    git_add_all_commit(root, "base");
    // Git for Windows with core.autocrlf=true checks text files out with CRLF.
    std::fs::write(root.join("client/help/index.txt"), b"Hello\r\nWorld\r\n").unwrap();

    let repo = GitRepo::open(root).expect("open repo");
    let statuses = repo.status().expect("status");
    assert!(
        statuses.iter().all(|entry| !entry.is_dirty()),
        "a CRLF checkout must not show as modified: {statuses:?}"
    );
    let diff = repo
        .semantic_diff(DiffSide::Revision("HEAD"), DiffSide::WorkingTree)
        .expect("semantic diff");
    assert!(
        diff.is_empty(),
        "a CRLF checkout must have no semantic diff: {diff:?}"
    );
}

#[test]
fn abort_merge_restores_premerge_state_keeps_untracked_and_refuses_local_edits() {
    let (_temp, root, repo) = setup_conflict_repo("abort-merge");
    write_file(&root, "keep.txt", "untracked\n");
    write_file(&root, "unrelated.txt", "unrelated\n");
    // Also have a local edit to a tracked file not involved in the merge.
    // Recreate one commit with it to keep the merge valid; edit after merge.
    write_file(&root, "mod.txt", "manual edit without markers\n");
    let error = repo
        .abort_merge()
        .expect_err("must refuse to lose manual edit");
    assert!(
        !error.to_string().is_empty() && error.to_string().contains("mod.txt"),
        "{error}"
    );
    assert!(root.join(".git/MERGE_HEAD").exists(), "merge state is kept");
    assert_eq!(
        std::fs::read_to_string(root.join("mod.txt")).unwrap(),
        "manual edit without markers\n"
    );
    assert_eq!(
        std::fs::read_to_string(root.join("keep.txt")).unwrap(),
        "untracked\n"
    );
    // A fresh conflict that has not been manually edited aborts cleanly.
    let temp = TempDir::new("abort-merge-ok");
    let root = temp.path();
    init_repo(root);
    write_file(root, "a.txt", "base\n");
    write_file(root, "b.txt", "base\n");
    git_add_all_commit(root, "base");
    git_ok(Some(root), &["checkout", "-b", "side"]);
    write_file(root, "a.txt", "side\n");
    git_add_all_commit(root, "side");
    git_ok(Some(root), &["checkout", "main"]);
    write_file(root, "a.txt", "main\n");
    git_add_all_commit(root, "main");
    write_file(root, "keep.txt", "untracked\n");
    let merge = git_command(Some(root), &["merge", "side"]);
    assert!(!merge.status.success());
    // Local edit to an unrelated tracked file is preserved.
    git_ok(Some(root), &["config", "user.name", "Config Author"]);
    let repo = GitRepo::open(root).expect("open repo");
    write_file(root, "b.txt", "local edit\n");
    repo.abort_merge().expect("abort merge");
    assert!(!root.join(".git/MERGE_HEAD").exists());
    assert_eq!(
        std::fs::read_to_string(root.join("a.txt")).unwrap(),
        "main\n"
    );
    assert_eq!(
        std::fs::read_to_string(root.join("keep.txt")).unwrap(),
        "untracked\n"
    );
    assert_eq!(
        std::fs::read_to_string(root.join("b.txt")).unwrap(),
        "local edit\n"
    );
    let porcelain = git_ok(Some(root), &["status", "--porcelain"]);
    assert!(porcelain.contains("keep.txt"), "{porcelain}");
    assert!(porcelain.contains("b.txt"), "{porcelain}");
    assert!(!porcelain.contains("a.txt"), "{porcelain}");
    git_ok(Some(root), &["fsck", "--no-dangling"]);
}

#[test]
fn rebase_and_cherry_pick_are_detected_and_block_commit() {
    let temp = TempDir::new("cherry-pick");
    let root = temp.path();
    init_repo(root);
    write_file(root, "a.txt", "one\n");
    git_add_all_commit(root, "base");
    git_ok(Some(root), &["checkout", "-b", "side"]);
    write_file(root, "a.txt", "side\n");
    git_add_all_commit(root, "side");
    git_ok(Some(root), &["checkout", "main"]);
    write_file(root, "a.txt", "main\n");
    git_add_all_commit(root, "main");
    let side = git_ok(Some(root), &["rev-parse", "side"]).trim().to_owned();
    let pick = git_command(Some(root), &["cherry-pick", &side]);
    assert!(!pick.status.success());
    let repo = GitRepo::open(root).expect("open repo");
    assert_eq!(
        repo.operation_state().expect("state"),
        RepoOperation::CherryPick
    );
    let error = repo
        .commit("should fail")
        .expect_err("cherry-pick blocks commit");
    assert!(error.to_string().contains("cherry-pick"), "{error}");
    // Simulate a rebase state directory.
    git_ok(Some(root), &["cherry-pick", "--abort"]);
    std::fs::create_dir_all(root.join(".git/rebase-merge")).unwrap();
    assert_eq!(
        repo.operation_state().expect("state"),
        RepoOperation::Rebase
    );
    let error = repo
        .commit("should fail")
        .expect_err("rebase blocks commit");
    assert!(error.to_string().contains("rebase"), "{error}");
}

#[test]
fn stage_and_unstage_sort_the_index_once_per_operation() {
    let temp = TempDir::new("index-sort-once");
    let root = temp.path();
    init_repo(root);
    for index in 0..6 {
        write_file(root, &format!("f{index}.txt"), "base\n");
    }
    git_add_all_commit(root, "base");
    let repo = GitRepo::open(root).expect("open repo");
    for index in 0..6 {
        write_file(root, &format!("f{index}.txt"), "changed\n");
    }
    let paths: Vec<String> = (0..6).map(|index| format!("f{index}.txt")).collect();
    let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
    crate::repo::reset_index_sorts_for_test();
    repo.stage(&refs).expect("stage many");
    assert_eq!(
        crate::repo::index_sorts_for_test(),
        1,
        "the index is sorted once for the whole staging operation"
    );
    assert!(
        git_ok(Some(root), &["status", "--porcelain"])
            .lines()
            .all(|line| line.starts_with("M "))
    );
    crate::repo::reset_index_sorts_for_test();
    repo.unstage(&refs).expect("unstage many");
    assert_eq!(
        crate::repo::index_sorts_for_test(),
        1,
        "the index is sorted once for the whole unstaging operation"
    );
}

#[test]
fn abort_merge_refuses_local_edit_even_while_conflict_markers_remain() {
    let temp = TempDir::new("abort-marker-edit");
    let root = temp.path();
    init_repo(root);
    write_file(root, "a.txt", "base\n");
    git_add_all_commit(root, "base");
    git_ok(Some(root), &["checkout", "-b", "side"]);
    write_file(root, "a.txt", "side\n");
    git_add_all_commit(root, "side");
    git_ok(Some(root), &["checkout", "main"]);
    write_file(root, "a.txt", "main\n");
    git_add_all_commit(root, "main");
    let merge = git_command(Some(root), &["merge", "side"]);
    assert!(!merge.status.success());
    let repo = GitRepo::open(root).expect("open repo");
    let text = std::fs::read_to_string(root.join("a.txt")).unwrap();
    std::fs::write(root.join("a.txt"), format!("{text}local addition\n")).unwrap();
    let error = repo
        .abort_merge()
        .expect_err("local marker edit must not be lost");
    assert!(error.to_string().contains("a.txt"), "{error}");
    assert!(root.join(".git/MERGE_HEAD").exists());
    assert!(
        std::fs::read_to_string(root.join("a.txt"))
            .unwrap()
            .contains("local addition")
    );
}

#[test]
fn abort_merge_with_autocrlf_true_compares_and_restores_crlf_files() {
    let temp = TempDir::new("abort-autocrlf");
    let root = temp.path();
    init_repo(root);
    git_ok(Some(root), &["config", "core.autocrlf", "true"]);
    std::fs::write(root.join("conflict.txt"), b"base\r\nline\r\n").unwrap();
    std::fs::write(root.join("auto.txt"), b"one\r\ntwo\r\n").unwrap();
    git_add_all_commit(root, "base");
    git_ok(Some(root), &["checkout", "-b", "side"]);
    std::fs::write(root.join("conflict.txt"), b"side\r\nline\r\n").unwrap();
    std::fs::write(root.join("auto.txt"), b"SIDE\r\ntwo\r\n").unwrap();
    git_add_all_commit(root, "side");
    git_ok(Some(root), &["checkout", "main"]);
    std::fs::write(root.join("conflict.txt"), b"main\r\nline\r\n").unwrap();
    std::fs::write(root.join("auto.txt"), b"one\r\nMAIN\r\n").unwrap();
    git_add_all_commit(root, "main");
    let merge = git_command(Some(root), &["merge", "side"]);
    assert!(!merge.status.success());
    let repo = GitRepo::open(root).expect("open repo");
    repo.abort_merge().expect("abort with autocrlf=true");
    assert!(!root.join(".git/MERGE_HEAD").exists());
    assert_eq!(
        std::fs::read(root.join("conflict.txt")).unwrap(),
        b"main\r\nline\r\n"
    );
    assert_eq!(
        std::fs::read(root.join("auto.txt")).unwrap(),
        b"one\r\nMAIN\r\n"
    );
    let status = git_ok(Some(root), &["status", "--porcelain"]);
    assert!(status.trim().is_empty(), "{status}");
    git_ok(Some(root), &["fsck", "--no-dangling"]);
}

#[test]
fn unstage_skips_conflicted_paths_directly_and_through_parent_folder() {
    let temp = TempDir::new("unstage-conflict");
    let root = temp.path();
    init_repo(root);
    write_file(root, "dir/a.txt", "base\n");
    write_file(root, "dir/other.txt", "base\n");
    git_add_all_commit(root, "base");
    git_ok(Some(root), &["checkout", "-b", "side"]);
    write_file(root, "dir/a.txt", "side\n");
    git_add_all_commit(root, "side");
    git_ok(Some(root), &["checkout", "main"]);
    write_file(root, "dir/a.txt", "main\n");
    write_file(root, "dir/other.txt", "changed\n");
    git_add_all_commit(root, "main");
    let merge = git_command(Some(root), &["merge", "side"]);
    assert!(!merge.status.success());
    let repo = GitRepo::open(root).expect("open repo");
    let outcome = repo
        .unstage(&["dir/a.txt"])
        .expect("unstage direct conflict");
    assert_eq!(outcome.skipped_conflicted, vec!["dir/a.txt".to_owned()]);
    assert!(status_for(&repo.status().expect("status"), "dir/a.txt").conflicted);

    // Stage a change to the sibling, then unstage the folder: the sibling is
    // unstaged while the conflicted path keeps its stages.
    write_file(root, "dir/other.txt", "qwerty\n");
    repo.stage(&["dir/other.txt"]).expect("stage sibling");
    let outcome = repo.unstage(&["dir"]).expect("unstage folder");
    assert_eq!(outcome.skipped_conflicted, vec!["dir/a.txt".to_owned()]);
    assert!(
        outcome.unstaged.contains(&"dir/other.txt".to_owned()),
        "{outcome:?}"
    );
    assert!(status_for(&repo.status().expect("status"), "dir/a.txt").conflicted);
    let unmerged = git_ok(Some(root), &["ls-files", "-u"]);
    assert!(unmerged.contains("dir/a.txt"), "{unmerged}");
    assert_eq!(
        git_ok(
            Some(root),
            &["diff", "--cached", "--name-only", "--", "dir/other.txt"]
        )
        .trim(),
        ""
    );
    let statuses = repo.status().expect("status");
    let sibling = status_for(&statuses, "dir/other.txt");
    assert_eq!(sibling.staged, None);
    assert_eq!(sibling.unstaged, Some(StatusKind::Modified));
}

#[test]
fn stage_refuses_binary_and_delete_conflicts_until_mark_resolved() {
    let (_temp, root, repo) = setup_conflict_repo("stage-needs-choice");
    let outcome = repo
        .stage_checked(&["b.png", "del_them.txt", "mod.txt"])
        .expect("stage batch");
    assert!(
        outcome.refused_conflicts.contains(&"b.png".to_owned()),
        "{outcome:?}"
    );
    assert!(
        outcome
            .refused_conflicts
            .contains(&"del_them.txt".to_owned()),
        "{outcome:?}"
    );
    assert!(
        outcome
            .refused_conflict_markers
            .contains(&"mod.txt".to_owned()),
        "{outcome:?}"
    );
    assert!(outcome.staged.is_empty(), "{outcome:?}");
    let statuses = repo.status().expect("status");
    assert!(status_for(&statuses, "b.png").conflicted);
    assert!(status_for(&statuses, "del_them.txt").conflicted);
    let err = repo
        .stage(&["b.png"])
        .expect_err("binary conflict needs a choice");
    assert!(matches!(err, GitError::ConflictNeedsChoice { .. }), "{err}");

    // Mark as Resolved is the explicit way to accept the disk version.
    let outcome = repo.mark_resolved("b.png").expect("mark binary resolved");
    assert_eq!(outcome.staged, vec!["b.png".to_owned()]);
    let statuses = repo.status().expect("status");
    assert!(
        statuses
            .iter()
            .all(|entry| entry.path != "b.png" || !entry.conflicted),
        "{statuses:?}"
    );
    assert_eq!(
        std::fs::read(root.join("b.png")).unwrap(),
        b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDRmain"
    );
    let outcome = repo
        .mark_resolved("del_them.txt")
        .expect("mark delete/modify resolved");
    assert_eq!(outcome.staged, vec!["del_them.txt".to_owned()]);
    assert!(!status_for(&repo.status().expect("status"), "del_them.txt").conflicted);
    assert_eq!(
        std::fs::read_to_string(root.join("del_them.txt")).unwrap(),
        "side\n"
    );
}

#[test]
fn lone_separator_line_is_not_a_conflict_marker() {
    let temp = TempDir::new("lone-separator");
    let root = temp.path();
    init_repo(root);
    write_file(root, "help.txt", "base\n=======\nend\n");
    git_add_all_commit(root, "base");
    git_ok(Some(root), &["checkout", "-b", "side"]);
    write_file(root, "help.txt", "side\n=======\nend\n");
    git_add_all_commit(root, "side");
    git_ok(Some(root), &["checkout", "main"]);
    write_file(root, "help.txt", "main\n=======\nend\n");
    git_add_all_commit(root, "main");
    let merge = git_command(Some(root), &["merge", "side"]);
    assert!(!merge.status.success());
    let repo = GitRepo::open(root).expect("open repo");
    // A file with a lone ======= line, no opening/closing markers, is accepted.
    write_file(root, "help.txt", "resolved\n=======\nend\n");
    let outcome = repo.stage_checked(&["help.txt"]).expect("stage resolved");
    assert!(outcome.refused_conflict_markers.is_empty(), "{outcome:?}");
    assert_eq!(outcome.staged, vec!["help.txt".to_owned()]);
    assert!(!status_for(&repo.status().expect("status"), "help.txt").conflicted);
}

fn write_fake_filter_script(path: &Path) -> String {
    let script = r#"op="$1"
store="$2"
file="$3"
mkdir -p "$store"
case "$op" in
  clean)
    tmp="$store/tmp.$$"
    cat > "$tmp"
    wc_out=$(wc -c < "$tmp")
    set -- $wc_out
    key="$1"
    mv "$tmp" "$store/$key"
    printf 'version https://git-lfs.github.com/spec/v1\noid sha256:%s\nsize 1\n' "$key"
    ;;
  smudge)
    if [ -f .fake-lfs-fail ] && [ "${file%fail.png}" != "$file" ]; then
      exit 1
    fi
    IFS= read -r _line1
    IFS= read -r line2
    key=${line2#oid sha256:}
    cat "$store/$key"
    ;;
  fail)
    exit 1
    ;;
esac
"#;
    let _ = path;
    script.to_owned()
}

fn configure_fake_filter(root: &Path, script_name: &str, smudge_op: &str) {
    let script_path = root.join(script_name);
    let script = write_fake_filter_script(&script_path);
    std::fs::write(&script_path, script).expect("write filter script");
    let shell = gix::path::env::shell().to_string_lossy().replace('\\', "/");
    let shell_q = shell.replace('\'', "'\\''");
    let script_str = script_path
        .to_string_lossy()
        .replace('\\', "/")
        .replace('\'', "'\\''");
    let command = |op: &str| format!("'{shell_q}' '{script_str}' {op} '.fake-lfs-store' %f");
    git_ok(
        Some(root),
        &["config", "filter.fake.clean", &command("clean")],
    );
    git_ok(
        Some(root),
        &["config", "filter.fake.smudge", &command(smudge_op)],
    );
    git_ok(Some(root), &["config", "filter.fake.required", "true"]);
}

fn write_fake_lfs_attrs(root: &Path) {
    write_file(
        root,
        ".gitattributes",
        "gfx/gfx001/*.png filter=fake diff=fake -merge -text\n",
    );
}

const FAKE_BASE_PNG: &[u8] = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDRbase-image";
const FAKE_SIDE_PNG: &[u8] = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDRside-image-longer";
const FAKE_MAIN_PNG: &[u8] = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDRmain-image-longest";

#[test]
fn fake_lfs_filter_stage_discard_use_mine_theirs_resolve_and_abort() {
    let temp = TempDir::new("fake-lfs");
    let root = temp.path();
    init_repo(root);
    configure_fake_filter(root, "filter.sh", "smudge");
    write_fake_lfs_attrs(root);
    write_file(root, "gfx/gfx001/5.png", "placeholder");
    std::fs::write(root.join("gfx/gfx001/5.png"), FAKE_BASE_PNG).unwrap();
    std::fs::write(root.join("gfx/gfx001/6.png"), FAKE_BASE_PNG).unwrap();
    let repo = GitRepo::open(root).expect("open repo");
    repo.stage(&[".gitattributes", "gfx/gfx001/5.png", "gfx/gfx001/6.png"])
        .expect("stage base through fake lfs");
    let pointer = git_ok(Some(root), &["show", ":gfx/gfx001/5.png"]);
    assert!(
        pointer.starts_with("version https://git-lfs.github.com/spec/v1"),
        "{pointer}"
    );
    assert!(!pointer.contains("IHDR"), "{pointer}");
    assert_eq!(
        std::fs::read(root.join("gfx/gfx001/5.png")).unwrap(),
        FAKE_BASE_PNG
    );
    repo.commit("base").expect("commit base");

    // Discard writes the image back through the smudge filter, not the pointer.
    std::fs::write(root.join("gfx/gfx001/5.png"), b"edited-working-png").unwrap();
    repo.discard(&["gfx/gfx001/5.png"])
        .expect("discard fake lfs");
    assert_eq!(
        std::fs::read(root.join("gfx/gfx001/5.png")).unwrap(),
        FAKE_BASE_PNG
    );
    assert!(
        !std::fs::read(root.join("gfx/gfx001/5.png"))
            .unwrap()
            .starts_with(b"version https://git-lfs.github.com")
    );
    assert!(
        git_ok(Some(root), &["status", "--porcelain", "gfx/gfx001/5.png"])
            .trim()
            .is_empty()
    );

    // Conflict two LFS images and resolve one with Mine and one with Theirs.
    git_ok(Some(root), &["checkout", "-b", "side"]);
    std::fs::write(root.join("gfx/gfx001/5.png"), FAKE_SIDE_PNG).unwrap();
    std::fs::write(root.join("gfx/gfx001/6.png"), FAKE_SIDE_PNG).unwrap();
    repo.stage(&["gfx/gfx001/5.png", "gfx/gfx001/6.png"])
        .expect("stage side");
    repo.commit("side").expect("commit side");
    git_ok(Some(root), &["checkout", "main"]);
    std::fs::write(root.join("gfx/gfx001/5.png"), FAKE_MAIN_PNG).unwrap();
    std::fs::write(root.join("gfx/gfx001/6.png"), FAKE_MAIN_PNG).unwrap();
    repo.stage(&["gfx/gfx001/5.png", "gfx/gfx001/6.png"])
        .expect("stage main");
    repo.commit("main").expect("commit main");
    let merge = git_command(Some(root), &["merge", "side"]);
    assert!(!merge.status.success(), "LFS pointer merge should conflict");
    let repo = GitRepo::open(root).expect("open repo");
    let statuses = repo.status().expect("status");
    let conflict = status_for(&statuses, "gfx/gfx001/5.png");
    assert!(
        conflict.conflicted,
        "statuses: {statuses:?}, merge stderr: {}",
        String::from_utf8_lossy(&merge.stderr)
    );
    assert!(
        conflict.binary,
        "conflicted LFS pointer still counts as binary"
    );
    assert!(
        repo.stage(&["gfx/gfx001/5.png"]).is_err(),
        "stage must not decide LFS conflict"
    );

    repo.resolve_conflict("gfx/gfx001/5.png", ConflictSide::Mine)
        .expect("resolve mine fake lfs");
    assert_eq!(
        std::fs::read(root.join("gfx/gfx001/5.png")).unwrap(),
        FAKE_MAIN_PNG
    );
    repo.resolve_conflict("gfx/gfx001/6.png", ConflictSide::Theirs)
        .expect("resolve theirs fake lfs");
    assert_eq!(
        std::fs::read(root.join("gfx/gfx001/6.png")).unwrap(),
        FAKE_SIDE_PNG
    );
    repo.commit("merge lfs").expect("commit merge");
    git_ok(Some(root), &["fsck", "--no-dangling"]);

    // Abort Merge smudges HEAD images back and compares cleaned bytes.
    git_ok(Some(root), &["checkout", "-b", "third"]);
    std::fs::write(root.join("gfx/gfx001/5.png"), FAKE_SIDE_PNG).unwrap();
    repo.stage(&["gfx/gfx001/5.png"]).expect("stage third");
    repo.commit("third").expect("commit third");
    git_ok(Some(root), &["checkout", "main"]);
    std::fs::write(root.join("gfx/gfx001/5.png"), FAKE_BASE_PNG).unwrap();
    repo.stage(&["gfx/gfx001/5.png"])
        .expect("stage main change");
    repo.commit("main change").expect("commit main change");
    let merge = git_command(Some(root), &["merge", "third"]);
    assert!(!merge.status.success());
    let repo = GitRepo::open(root).expect("open repo");
    repo.abort_merge().expect("abort fake lfs merge");
    assert!(!root.join(".git/MERGE_HEAD").exists());
    assert_eq!(
        std::fs::read(root.join("gfx/gfx001/5.png")).unwrap(),
        FAKE_BASE_PNG
    );
    assert!(
        git_ok(Some(root), &["status", "--porcelain", "gfx/gfx001/5.png"])
            .trim()
            .is_empty()
    );
}

#[test]
fn fake_lfs_filter_failure_changes_nothing_for_batch_and_discard() {
    let temp = TempDir::new("fake-lfs-fail");
    let root = temp.path();
    init_repo(root);
    configure_fake_filter(root, "filter.sh", "smudge");
    write_fake_lfs_attrs(root);
    std::fs::create_dir_all(root.join("gfx/gfx001")).unwrap();
    std::fs::write(root.join("gfx/gfx001/5.png"), FAKE_BASE_PNG).unwrap();
    std::fs::write(root.join("gfx/gfx001/fail.png"), FAKE_BASE_PNG).unwrap();
    let repo = GitRepo::open(root).expect("open repo");
    repo.stage(&[".gitattributes", "gfx/gfx001/5.png", "gfx/gfx001/fail.png"])
        .expect("stage base");
    repo.commit("base").expect("commit base");

    let good_changed = b"good-working-change";
    let fail_changed = b"fail-working-change";
    std::fs::write(root.join("gfx/gfx001/5.png"), good_changed).unwrap();
    std::fs::write(root.join("gfx/gfx001/fail.png"), fail_changed).unwrap();
    std::fs::write(root.join(".fake-lfs-fail"), b"1").unwrap();
    let error = repo
        .discard(&["gfx/gfx001/5.png", "gfx/gfx001/fail.png"])
        .expect_err("second filter failure must abort the batch");
    assert!(!error.to_string().is_empty());
    assert_eq!(
        std::fs::read(root.join("gfx/gfx001/5.png")).unwrap(),
        good_changed,
        "first file must not be written when a later conversion fails"
    );
    assert_eq!(
        std::fs::read(root.join("gfx/gfx001/fail.png")).unwrap(),
        fail_changed
    );
    std::fs::remove_file(root.join(".fake-lfs-fail")).unwrap();

    // A failing smudge filter configured as required also changes nothing.
    configure_fake_filter(root, "filter-fail.sh", "fail");
    let repo = GitRepo::open(root).expect("reopen repo with failing filter");
    std::fs::write(root.join("gfx/gfx001/5.png"), good_changed).unwrap();
    let error = repo
        .discard(&["gfx/gfx001/5.png"])
        .expect_err("failing filter must abort discard");
    assert!(!error.to_string().is_empty());
    assert_eq!(
        std::fs::read(root.join("gfx/gfx001/5.png")).unwrap(),
        good_changed
    );
}

#[test]
fn unconfigured_lfs_never_replaces_a_real_png_with_a_pointer() {
    let temp = TempDir::new("unconfigured-lfs");
    let root = temp.path();
    init_repo(root);
    write_file(
        root,
        ".gitattributes",
        "gfx/gfx001/*.png filter=lfs diff=lfs merge=lfs -text\n",
    );
    let pointer = "version https://git-lfs.github.com/spec/v1\noid sha256:abc\nsize 42\n";
    write_file(root, "gfx/gfx001/5.png", pointer);
    git_add_all_commit(root, "pointer in git");
    std::fs::write(root.join("gfx/gfx001/5.png"), FAKE_BASE_PNG).unwrap();
    let repo = GitRepo::open(root).expect("open repo");
    let error = repo
        .discard(&["gfx/gfx001/5.png"])
        .expect_err("must not overwrite a real PNG with a pointer");
    assert!(error.to_string().contains("Git LFS"), "{error}");
    assert_eq!(
        std::fs::read(root.join("gfx/gfx001/5.png")).unwrap(),
        FAKE_BASE_PNG
    );
}

#[test]
fn worktree_file_writes_update_regular_files_in_place_and_replace_symlinks() {
    let temp = TempDir::new("in-place");
    let root = temp.path();
    let file = root.join("file.txt");
    std::fs::write(&file, b"one").expect("write initial file");
    #[cfg(unix)]
    let before_inode = {
        use std::os::unix::fs::MetadataExt;
        std::fs::metadata(&file).expect("metadata").ino()
    };
    crate::repo::write_worktree_file(root, &file, b"two", gix::index::entry::Mode::FILE)
        .expect("update file");
    assert_eq!(std::fs::read(&file).expect("read file"), b"two");
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        assert_eq!(
            std::fs::metadata(&file).expect("metadata").ino(),
            before_inode,
            "an existing regular file is overwritten in place, not replaced"
        );
    }

    #[cfg(unix)]
    {
        let target = root.join("target.txt");
        std::fs::write(&target, b"keep").expect("write target");
        let link = root.join("link.txt");
        std::os::unix::fs::symlink(&target, &link).expect("symlink");
        crate::repo::write_worktree_file(root, &link, b"replaced", gix::index::entry::Mode::FILE)
            .expect("replace symlink");
        assert_eq!(
            std::fs::read(&target).expect("read target"),
            b"keep",
            "writing must not follow an existing symlink"
        );
        assert!(
            !std::fs::symlink_metadata(&link)
                .expect("metadata")
                .file_type()
                .is_symlink()
        );
        assert_eq!(std::fs::read(&link).expect("read link path"), b"replaced");
    }
}

#[test]
#[ignore = "perf: run with cargo test -p eostudio-git --release -- --ignored --nocapture"]
fn perf_status_and_semantic_diff_5000_toml_files() {
    use std::time::Instant;

    let temp = TempDir::new("perf-5000");
    let root = temp.path();
    init_repo(root);
    let mut project = base_project();
    for index in 0..5000u32 {
        add_item(
            &mut project,
            &format!("item_{index:05}"),
            &format!("Item {index}"),
            i64::from(index),
        );
    }
    save_project(&mut project, root);
    git_add_all_commit(root, "5000 items");
    let repo = GitRepo::open(root).expect("open repo");

    // (a) 1,000 files really changed.
    for index in 0..1000u32 {
        let path = root.join(format!("items/item_{index:05}.toml"));
        let text = std::fs::read_to_string(&path).expect("read item");
        std::fs::write(
            &path,
            text.replace(
                &format!("name = \"Item {index}\""),
                &format!("name = \"Changed {index}\""),
            ),
        )
        .expect("write changed item");
    }
    let start = Instant::now();
    let statuses = repo.status().expect("status changed files");
    let status_changed_ms = start.elapsed().as_secs_f64() * 1000.0;
    let changed = statuses
        .iter()
        .filter(|entry| entry.unstaged == Some(StatusKind::Modified))
        .count();
    assert_eq!(changed, 1000, "status reports 1,000 changed files");
    let start = Instant::now();
    let diff = repo
        .semantic_diff(DiffSide::Revision("HEAD"), DiffSide::WorkingTree)
        .expect("semantic diff changed files");
    let diff_changed_ms = start.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(diff.files.len(), 1000, "semantic diff has 1,000 files");
    println!(
        "perf 5000 toml, 1000 changed: status {status_changed_ms:.1} ms, semantic diff {diff_changed_ms:.1} ms"
    );

    // (b) All 5,000 records checked out as CRLF with core.autocrlf=true.
    git_ok(Some(root), &["checkout", "--", "items"]);
    git_ok(Some(root), &["config", "core.autocrlf", "true"]);
    for index in 0..5000u32 {
        let path = root.join(format!("items/item_{index:05}.toml"));
        let text = std::fs::read_to_string(&path).expect("read item");
        std::fs::write(&path, text.replace('\n', "\r\n")).expect("write CRLF item");
    }
    let repo = GitRepo::open(root).expect("reopen repo with autocrlf");
    let start = Instant::now();
    let statuses = repo.status().expect("status CRLF checkout");
    let status_crlf_ms = start.elapsed().as_secs_f64() * 1000.0;
    assert!(
        statuses.iter().all(|entry| !entry.is_dirty()),
        "CRLF checkout is clean: {statuses:?}"
    );
    let start = Instant::now();
    let diff = repo
        .semantic_diff(DiffSide::Revision("HEAD"), DiffSide::WorkingTree)
        .expect("semantic diff CRLF checkout");
    let diff_crlf_ms = start.elapsed().as_secs_f64() * 1000.0;
    assert!(diff.is_empty(), "CRLF checkout has no semantic diff");
    println!(
        "perf 5000 toml, 5000 CRLF (core.autocrlf=true): status {status_crlf_ms:.1} ms, semantic diff {diff_crlf_ms:.1} ms"
    );
}
