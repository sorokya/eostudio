//! Tests on temporary repositories only. Every system-git invocation gets
//! isolated config and author env vars; the process environment also hides the
//! user's global and system git config from gix.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Once;
use std::sync::atomic::{AtomicUsize, Ordering};

use eostudio_core::keys::Key;
use eostudio_core::map_model::{
    GraphicRow, GraphicTile, MapDocument, entity_record, set_map_name, set_map_size,
};
use eostudio_core::project::{NativeFs, Project, QuestDialect, QuestSource, blank_record};
use eostudio_core::record::{Record, Value};

use crate::diff::{DiffSide, EditStatus, FileChange, TextLineKind};
use crate::error::GitError;
use crate::map_diff::MapEntityKind;
use crate::project::{PathKind, map_path};
use crate::repo::{GitRepo, StatusKind};

fn init_env() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        // SAFETY: every test calls init_env before spawning git or opening a
        // repository; this process only runs temporary-repository tests.
        unsafe {
            std::env::set_var("GIT_CONFIG_GLOBAL", "/dev/null");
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

fn git_command(dir: Option<&Path>, args: &[&str]) -> std::process::Output {
    init_env();
    let mut command = Command::new("git");
    if let Some(dir) = dir {
        command.arg("-C").arg(dir);
    }
    command
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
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
    assert_eq!(
        map_path("passthrough/server/foo.txt").kind,
        PathKind::Passthrough
    );
    assert_eq!(map_path("README.md").kind, PathKind::Other);
}

fn base_project() -> Project {
    Project::from_preset("0.3.x", "Git Diff Test", "0.3.x").expect("preset project")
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
