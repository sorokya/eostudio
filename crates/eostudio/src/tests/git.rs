//! M10 B Git panel, menu, history and semantic diff tests on temporary repos.

use super::harness::*;
use eostudio_core::project::{QuestDialect, QuestSource, blank_record};
use eostudio_git::GitRepo;
use std::process::Command;
use std::sync::Once;

use crate::git_diff_doc::GitDoc;
use crate::msg::{DocumentMsg, EditorMsg, GitBranchDialogKind, GitMsg, MenuMsg, TreeMsg};
use bevel::ModalResult;

fn init_git_env() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        // SAFETY: app tests only use temporary repositories; isolating git config
        // and author env vars keeps the user's repositories/config untouched.
        unsafe {
            std::env::set_var("GIT_CONFIG_GLOBAL", "/dev/null");
            std::env::set_var("GIT_CONFIG_NOSYSTEM", "1");
            std::env::set_var("GIT_AUTHOR_NAME", "System Author");
            std::env::set_var("GIT_AUTHOR_EMAIL", "system-author@example.test");
            std::env::set_var("GIT_COMMITTER_NAME", "System Committer");
            std::env::set_var("GIT_COMMITTER_EMAIL", "system-committer@example.test");
            std::env::set_var("GIT_AUTHOR_DATE", "2026-01-02T03:04:05+0000");
            std::env::set_var("GIT_COMMITTER_DATE", "2026-01-02T03:04:05+0000");
        }
    });
}

fn git_output(dir: Option<&Path>, args: &[&str]) -> std::process::Output {
    init_git_env();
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
    let output = git_output(dir, args);
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn init_repo(root: &Path) {
    fs::create_dir_all(root).expect("create repo dir");
    git_ok(Some(root), &["init", "-b", "main"]);
    git_ok(Some(root), &["config", "user.name", "Config Author"]);
    git_ok(
        Some(root),
        &["config", "user.email", "config-author@example.test"],
    );
}

fn git_commit_all(root: &Path, message: &str) {
    git_ok(Some(root), &["add", "-A"]);
    git_ok(Some(root), &["commit", "-m", message]);
}

fn save_project(project: &mut Project, root: &Path) {
    let root_text = root.to_str().expect("UTF-8 temp path");
    project
        .save(&NativeFs, root_text)
        .expect("save project to temp repo");
}

fn base_project(name: &str) -> Project {
    Project::from_preset("0.3.x", name).expect("preset project")
}

fn add_item(project: &mut Project, key: &str, name: &str, graphic: i64) {
    let schema = project.schema("items").expect("items schema").clone();
    let mut record = blank_record(&schema);
    record.insert("name".into(), Value::Str(name.to_owned()));
    record.insert("graphic_id".into(), Value::Int(graphic));
    project.insert_record("items", Key::new(key).expect("key"), record);
}

fn add_test_map(project: &mut Project, key: &str, name: &str) -> Key {
    let schema = project.map_schema().expect("maps schema").clone();
    let mut document = map_model::MapDocument::empty(&schema);
    map_model::set_map_name(&mut document, &schema, name);
    map_model::set_map_size(&mut document, &schema, 8, 8);
    document
        .graphic_layers
        .get_mut("ground")
        .expect("ground layer")
        .rows
        .push(map_model::GraphicRow {
            y: 2,
            tiles: vec![map_model::GraphicTile { x: 3, graphic: 101 }],
        });
    document.entity_layers.insert(
        "spawns".into(),
        vec![map_model::entity_record(
            &schema,
            "spawns",
            &[
                ("x", Value::Int(4)),
                ("y", Value::Int(5)),
                (
                    "npc",
                    Value::Ref(RefValue::Key(Key::new("guard").expect("key"))),
                ),
                ("spawn_type", Value::Int(1)),
                ("time", Value::Int(60)),
                ("amount", Value::Int(1)),
            ],
        )],
    );
    let key = Key::new(key).expect("map key");
    project.insert_map_document(key.clone(), document);
    key
}

fn add_quest_and_client(
    project: &mut Project,
    quest_key: &str,
    quest_text: &str,
    client_text: &[u8],
) {
    project.insert_quest(
        Key::new(quest_key).expect("quest key"),
        QuestSource {
            dialect: QuestDialect::Original,
            text: quest_text.to_owned(),
        },
    );
    project.insert_client_file("help/faq.txt".to_owned(), client_text.to_vec());
}

fn seed_project(root: &Path) -> Project {
    let mut project = base_project("Git UI Test");
    add_item(&mut project, "wooden_sword", "Wooden Sword", 100);
    add_test_map(&mut project, "test_map", "Test Map");
    add_quest_and_client(
        &mut project,
        "intro",
        "state = 0\nsay hello\nfinish\n",
        b"line one\nline two\n",
    );
    save_project(&mut project, root);
    project
}

fn edit_working_tree(project: &mut Project) {
    add_item(project, "wooden_sword", "Iron Sword", 101);
    add_item(project, "iron_sword", "Iron Sword", 102);
    let map_key = Key::new("test_map").expect("map key");
    let map = project.map_document_mut(&map_key).expect("map exists");
    map.graphic_layers
        .get_mut("ground")
        .expect("ground layer")
        .rows[0]
        .tiles[0]
        .graphic = 202;
    let spawn = &mut map.entity_layers.get_mut("spawns").expect("spawns")[0];
    spawn.insert("spawn_type".into(), Value::Int(2));
    project.insert_quest(
        Key::new("intro").expect("quest key"),
        QuestSource {
            dialect: QuestDialect::Original,
            text: "state = 0\nsay goodbye\nfinish\n".to_owned(),
        },
    );
    project.insert_client_file(
        "help/faq.txt".to_owned(),
        b"line one\nline two changed\n".to_vec(),
    );
}

fn wait_until(h: &mut Harness<App>, label: &str, mut condition: impl FnMut(&App) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        while h.wait_for_message(Duration::ZERO) {}
        if condition(h.app()) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {label}; git notice: {:?}, output: {:?}",
            h.app().git.notice,
            h.app()
                .output_lines
                .iter()
                .rev()
                .take(4)
                .collect::<Vec<_>>()
        );
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
}

fn wait_project(h: &mut Harness<App>, path: &Path) {
    wait_until(h, "project load", |app| {
        app.open
            .as_ref()
            .is_some_and(|open| open.path == path && app.git.status_task.is_none())
    });
}

fn wait_git_idle(h: &mut Harness<App>) {
    wait_until(h, "git status refresh", |app| {
        app.git.status_task.is_none() && app.git.network_task.is_none()
    });
}

fn start_app(project_dir: &Path, config: &Path) -> (TestHooks, Harness<App>) {
    fs::create_dir_all(config).expect("create test config dir");
    let hooks = TestHooks::set(Some(config.to_path_buf()), Some(project_dir.to_path_buf()));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    wait_project(&mut h, project_dir);
    (hooks, h)
}

fn row_for<'a>(app: &'a App, path: &str) -> &'a crate::shell::git_panel::GitRow {
    app.git
        .rows
        .iter()
        .find(|row| row.path == path)
        .unwrap_or_else(|| panic!("missing git row for {path}; rows: {:?}", app.git.rows))
}

fn doc_key_for(h: &Harness<App>, predicate: impl Fn(&DocKey) -> bool) -> DocKey {
    h.app()
        .documents
        .iter()
        .find(|document| predicate(&document.key))
        .map(|document| document.key.clone())
        .expect("expected document")
}

#[test]
fn git_panel_groups_changes_stages_and_commits() {
    let temp = TempDir::new("git-ui-status");
    let config = temp.path.join("config");
    let repo = temp.path.join("repo");
    init_repo(&repo);
    let mut project = seed_project(&repo);
    git_commit_all(&repo, "base project");

    edit_working_tree(&mut project);
    save_project(&mut project, &repo);

    let (_hooks, mut h) = start_app(&repo, &config);

    // Grouping: records by table, maps, quests and client text, with readable names.
    let rows = h.app().git.rows.clone();
    let names: Vec<String> = rows.iter().map(|row| row.name.clone()).collect();
    assert!(names.contains(&"Iron Sword".to_owned()), "{names:?}");
    assert!(names.contains(&"Test Map".to_owned()), "{names:?}");
    assert!(names.contains(&"Faq".to_owned()), "{names:?}");
    assert!(
        rows.iter().all(|row| !row.name.contains('/')),
        "no raw paths in readable names: {names:?}"
    );
    let groups: Vec<String> = rows.iter().map(|row| row.group_title.clone()).collect();
    let items_index = groups
        .iter()
        .position(|g| g == "Items")
        .expect("Items group");
    let maps_index = groups.iter().position(|g| g == "Maps").expect("Maps group");
    let quests_index = groups
        .iter()
        .position(|g| g == "Quests")
        .expect("Quests group");
    let client_index = groups
        .iter()
        .position(|g| g == "Client text")
        .expect("Client text group");
    assert!(items_index < maps_index && maps_index < quests_index && quests_index < client_index);
    let list = h.app().git.widgets.list;
    let list_groups = h.ui()[list].group_list().to_vec();
    assert_eq!(list_groups.len(), 4, "{list_groups:?}");
    assert_eq!(list_groups[0].title(), "Items (2)");
    assert_eq!(
        row_for(h.app(), "items/wooden_sword.toml").status_text,
        "Modified (unstaged)"
    );
    assert_eq!(
        row_for(h.app(), "items/iron_sword.toml").status_text,
        "Untracked"
    );

    // Per-item stage and unstage.
    h.send(Msg::Git(GitMsg::Stage {
        path: "items/wooden_sword.toml".to_owned(),
    }));
    wait_until(&mut h, "stage selected row", |app| {
        app.git.status_task.is_none()
            && row_for(app, "items/wooden_sword.toml").status_text == "Modified (staged)"
    });
    h.send(Msg::Git(GitMsg::Unstage {
        path: "items/wooden_sword.toml".to_owned(),
    }));
    wait_until(&mut h, "unstage selected row", |app| {
        app.git.status_task.is_none()
            && row_for(app, "items/wooden_sword.toml").status_text == "Modified (unstaged)"
    });

    // Stage all, commit with the message box, and verify the repository is clean.
    h.send(Msg::Git(GitMsg::StageAll));
    wait_git_idle(&mut h);
    wait_until(&mut h, "all staged", |app| {
        app.git.status_task.is_none()
            && app
                .git
                .status
                .iter()
                .all(|entry| entry.staged.is_some() && !entry.untracked)
    });
    h.send(Msg::Git(GitMsg::CommitMessage("Update data".to_owned())));
    h.send(Msg::Git(GitMsg::Commit));
    wait_until(&mut h, "commit finishes", |app| {
        app.git.status_task.is_none() && app.git.status.is_empty()
    });
    let repo_open = GitRepo::open(&repo).expect("open repo");
    let history = repo_open.history(Some(5)).expect("history");
    assert_eq!(history[0].summary, "Update data");
    assert_eq!(history.len(), 2);
    assert!(h.app().git.notice.starts_with("Committed "));
    let message_edit = h.app().git.widgets.message_edit;
    assert_eq!(h.ui()[message_edit].text(), "");

    // Editing the repo externally and focusing the Git panel refreshes status.
    fs::write(repo.join("untracked.txt"), "new\n").expect("write untracked");
    let edit_id = h.app().git.widgets.message_edit.id();
    h.send(Msg::Editor(EditorMsg::FocusChanged { new: Some(edit_id) }));
    wait_until(&mut h, "focus refresh", |app| {
        app.git.status_task.is_none() && app.git.rows.iter().any(|row| row.path == "untracked.txt")
    });

    // Saving also triggers a refresh task.
    h.send(Msg::Menu(MenuMsg::Save));
    wait_git_idle(&mut h);
}

#[test]
fn git_branch_switch_refusal_and_dialogs() {
    let temp = TempDir::new("git-ui-branch");
    let config = temp.path.join("config");
    let repo = temp.path.join("repo");
    init_repo(&repo);
    let mut project = seed_project(&repo);
    git_commit_all(&repo, "base project");

    let (_hooks, mut h) = start_app(&repo, &config);

    // Create branch through the New branch dialog.
    h.send(Msg::Menu(MenuMsg::GitNewBranch));
    assert!(h.app().git.dialog.is_some(), "new branch dialog open");
    h.send(Msg::Git(GitMsg::BranchDialogText("topic".to_owned())));
    h.send(Msg::Git(GitMsg::BranchDialogResult {
        kind: GitBranchDialogKind::New,
        result: ModalResult::Ok,
    }));
    wait_until(&mut h, "branch created", |app| {
        app.git.status_task.is_none() && app.git.branch_names.iter().any(|name| name == "topic")
    });
    assert!(h.app().git.dialog.is_none());

    // Dirty working tree refuses a switch and reports the reason.
    add_item(&mut project, "wooden_sword", "Dirty Sword", 100);
    save_project(&mut project, &repo);
    h.send(Msg::Git(GitMsg::Refresh));
    wait_git_idle(&mut h);
    h.send(Msg::Git(GitMsg::SwitchBranch {
        name: "topic".to_owned(),
    }));
    wait_until(&mut h, "dirty switch refusal", |app| {
        app.git.notice.contains("Cannot switch branch")
    });
    assert!(
        h.app()
            .output_lines
            .iter()
            .any(|line| line.contains("uncommitted changes prevent switching branches")),
        "{:?}",
        h.app().output_lines
    );
    assert_eq!(h.app().git.branches.current.as_deref(), Some("main"));
    let combo = h.app().git.widgets.branch_combo;
    let selected = h.ui()[combo].selection();
    let expected = h
        .app()
        .git
        .branch_names
        .iter()
        .position(|name| name == "main");
    assert_eq!(selected, expected);

    // Undo the dirty file through git, then switch through the panel/message.
    git_ok(Some(&repo), &["checkout", "--", "items/wooden_sword.toml"]);
    h.send(Msg::Git(GitMsg::Refresh));
    wait_git_idle(&mut h);
    h.send(Msg::Git(GitMsg::SwitchBranch {
        name: "topic".to_owned(),
    }));
    wait_until(&mut h, "branch switched", |app| {
        app.git.status_task.is_none() && app.git.branches.current.as_deref() == Some("topic")
    });
    assert!(h.app().git.notice.contains("Switched to branch topic"));

    // Switch branch dialog opens with the other branch listed.
    h.send(Msg::Menu(MenuMsg::GitSwitchBranch));
    let dialog = h.app().git.dialog.as_ref().expect("switch dialog");
    assert!(dialog.branches.iter().any(|name| name == "main"));
    let form = dialog.form;
    h.ui().close(form);
    h.send(Msg::Git(GitMsg::BranchDialogResult {
        kind: GitBranchDialogKind::Switch,
        result: ModalResult::Cancel,
    }));
}

#[test]
fn git_history_and_semantic_diff_documents() {
    let temp = TempDir::new("git-ui-diff");
    let config = temp.path.join("config");
    let repo = temp.path.join("repo");
    init_repo(&repo);
    let mut project = seed_project(&repo);
    git_commit_all(&repo, "base project");
    edit_working_tree(&mut project);
    save_project(&mut project, &repo);
    git_commit_all(&repo, "Update data");

    let (_hooks, mut h) = start_app(&repo, &config);

    // Tree context action opens per-record history.
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::History,
        node_key: "record:items:wooden_sword".to_owned(),
    }));
    let history_doc = doc_key_for(&h, |key| matches!(key, DocKey::GitHistory { .. }));
    let history_len = {
        let document = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == history_doc)
            .expect("history doc");
        let Some(GitDoc::History(history)) = document.git.as_ref() else {
            panic!("expected history document");
        };
        assert_eq!(history.path.as_deref(), Some("items/wooden_sword.toml"));
        assert_eq!(history.commits.len(), 2);
        assert_eq!(history.commits[0].summary, "Update data");
        assert_eq!(history.commits[1].summary, "base project");
        history.commits.len()
    };
    assert_eq!(history_len, 2);
    let _ = h.render();
    let _ = h.render();
    {
        let document = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == history_doc)
            .expect("history doc");
        let Some(GitDoc::History(history)) = document.git.as_ref() else {
            panic!("expected history document");
        };
        let list = history.list;
        let rect = h.widget_rect(list).expect("history list visible");
        let widths: Vec<i32> = h.ui()[list]
            .columns()
            .iter()
            .map(|column| column.get_width())
            .collect();
        let border = h.ui().theme_metrics().field_border.max(0) * 2;
        let total: i32 = widths.iter().sum();
        assert!(
            widths[1] > 380,
            "history Summary column stretches past its initial width: {widths:?}"
        );
        assert!(
            total <= rect.width - border && total >= rect.width - border - 16,
            "history columns fill the list without a header stub: {total} in {} ({widths:?})",
            rect.width
        );
    }
    save_app_screenshot(&mut h, "w5-git-history.png");

    // Double-clicking the newest commit opens the record field diff document.
    h.send(Msg::Git(GitMsg::HistoryActivate {
        doc: history_doc,
        row: 0,
    }));
    let record_diff_key = doc_key_for(
        &h,
        |key| matches!(key, DocKey::GitDiff { path, .. } if path == "items/wooden_sword.toml"),
    );
    {
        let document = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == record_diff_key)
            .expect("record diff doc");
        let Some(GitDoc::Record(record)) = document.git.as_ref() else {
            panic!("expected record diff doc");
        };
        assert_eq!(record.diff.name, "Iron Sword");
        assert!(record.diff.fields.iter().any(|field| field.label == "Name"
            && field.before.as_deref() == Some("Wooden Sword")
            && field.after.as_deref() == Some("Iron Sword")));
        assert!(
            record
                .diff
                .fields
                .iter()
                .any(|field| field.field == "graphic_id")
        );
    }
    let _ = h.render();
    save_app_screenshot(&mut h, "m10-b-record-diff.png");

    // Map diff document with before/after toggle and highlighted changes.
    let map_key = DocKey::GitDiff {
        path: "maps/test_map.toml".to_owned(),
        from: Some("HEAD~1".to_owned()),
        to: Some("HEAD".to_owned()),
    };
    h.send(Msg::Document(DocumentMsg::Open(map_key.clone())));
    {
        let document = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == map_key)
            .expect("map diff doc");
        let Some(GitDoc::Map(map)) = document.git.as_ref() else {
            panic!("expected map diff doc");
        };
        assert!(!map.diff.tiles.is_empty());
        assert!(!map.diff.entities.is_empty());
        assert!(!map.show_before);
        assert!(
            map.scene_lines >= 30,
            "changed tile/entity fill and thick outlines are drawn: {} lines",
            map.scene_lines
        );
    }
    h.render();
    save_app_screenshot(&mut h, "m10-b-map-diff.png");
    h.send(Msg::Git(GitMsg::DiffMapSide {
        doc: map_key.clone(),
        before: true,
    }));
    {
        let document = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == map_key)
            .expect("map diff doc");
        let Some(GitDoc::Map(map)) = document.git.as_ref() else {
            panic!("expected map diff doc");
        };
        assert!(map.show_before);
        assert!(map.scene_lines >= 30);
    }
    let _ = h.render();

    // Quest and client text render as unified text diffs.
    for (path, removed, added) in [
        ("quests/intro.oqf", "-say hello", "+say goodbye"),
        ("client/help/faq.txt", "-line two", "+line two changed"),
    ] {
        let key = DocKey::GitDiff {
            path: path.to_owned(),
            from: Some("HEAD~1".to_owned()),
            to: Some("HEAD".to_owned()),
        };
        h.send(Msg::Document(DocumentMsg::Open(key.clone())));
        let (memo, unified) = {
            let document = h
                .app()
                .documents
                .iter()
                .find(|document| document.key == key)
                .expect("text diff doc");
            let Some(GitDoc::Text(text)) = document.git.as_ref() else {
                panic!("expected text diff doc for {path}");
            };
            assert!(text.unified.contains(removed), "{}", text.unified);
            assert!(text.unified.contains(added), "{}", text.unified);
            (text.memo, text.unified.clone())
        };
        assert_eq!(h.ui()[memo].text(), unified);
    }
}

#[test]
fn git_panel_hidden_without_repo_and_initialize_repository() {
    let temp = TempDir::new("git-ui-init");
    let config = temp.path.join("config");
    let repo = temp.path.join("repo");
    fs::create_dir_all(&repo).expect("project dir");
    seed_project(&repo);

    let (_hooks, mut h) = start_app(&repo, &config);
    let git_id = crate::shell::dock::GIT_ID;
    let dock = h.app().dock;
    assert_eq!(
        h.ui()[dock].is_panel_closed(git_id),
        Some(false),
        "Git panel stays visible outside a repository and explains why"
    );
    assert!(h.app().git.repo_root.is_none());
    let notice = h.app().git.widgets.notice_label;
    let caption = h.ui()[notice].caption().to_owned();
    assert!(
        caption.contains("No Git repository") && caption.contains("Initialize Repository"),
        "panel explains the missing repository: {caption}"
    );
    let commit = h.app().git.widgets.commit_button;
    let stage = h.app().git.widgets.stage_all_button;
    assert!(!h.ui()[commit].is_enabled());
    assert!(!h.ui()[stage].is_enabled());
    assert!(
        h.ui()[commit].hint_text().contains("No Git repository"),
        "disabled button explains itself: {}",
        h.ui()[commit].hint_text()
    );

    // Git menu offers Initialize Repository and disables repository commands.
    h.press_key(BevelKey::Char('g'), Modifiers::ALT);
    let items = h.menu_items();
    assert!(
        items
            .iter()
            .any(|(caption, enabled)| caption.contains("Initialize Repository") && *enabled),
        "Initialize Repository should be enabled: {items:?}"
    );
    assert!(
        items
            .iter()
            .any(|(caption, enabled)| caption.contains("Commit") && !*enabled),
        "Commit should be disabled without a repo: {items:?}"
    );
    h.press_key(BevelKey::Escape, Modifiers::NONE);

    h.send(Msg::Menu(MenuMsg::GitInitialize));
    wait_until(&mut h, "repository initialized", |app| {
        app.git.repo_root.is_some() && app.git.status_task.is_none()
    });
    assert!(repo.join(".git").is_dir(), "system git init created .git");
    assert_eq!(
        h.ui()[dock].is_panel_closed(git_id),
        Some(false),
        "Git panel appears after initialization"
    );
}

#[test]
fn git_editor_context_menu_offers_record_history() {
    let temp = TempDir::new("git-ui-ctx");
    let config = temp.path.join("config");
    let repo = temp.path.join("repo");
    init_repo(&repo);
    seed_project(&repo);
    git_commit_all(&repo, "base project");

    let (_hooks, mut h) = start_app(&repo, &config);
    let doc = DocKey::Record {
        table: "items".to_owned(),
        key: Key::new("wooden_sword").expect("key"),
    };
    h.send(Msg::Document(DocumentMsg::Open(doc)));
    let _ = h.render();
    let editor_root = h
        .app()
        .documents
        .iter()
        .find(|document| document.key.panel_id() == "record:items:wooden_sword")
        .and_then(|document| document.editor.as_ref())
        .map(|editor| editor.root)
        .expect("record editor root");
    let rect = h.widget_rect(editor_root).expect("editor visible");
    let _ = h.render();
    h.right_click(Point::new(
        rect.x + rect.width / 2,
        rect.y + rect.height / 2,
    ));
    let items = h.menu_items();
    assert!(
        items
            .iter()
            .any(|(caption, enabled)| caption.contains("History") && *enabled),
        "editor context menu should offer Git History: {items:?}"
    );
    h.press_key(BevelKey::Escape, Modifiers::NONE);
}

#[test]
fn git_push_fetch_and_pull_with_local_bare_remote() {
    let temp = TempDir::new("git-ui-network");
    init_git_env();
    let config = temp.path.join("config");
    let remote = temp.path.join("remote.git");
    let repo_a = temp.path.join("repo-a");
    let repo_b = temp.path.join("repo-b");
    fs::create_dir_all(&remote).expect("bare dir");
    git_ok(Some(&remote), &["init", "--bare", "-b", "main"]);
    init_repo(&repo_a);
    let mut project = seed_project(&repo_a);
    git_commit_all(&repo_a, "base project");
    let remote_url = remote.to_str().expect("remote path");
    git_ok(Some(&repo_a), &["remote", "add", "origin", remote_url]);
    git_ok(Some(&repo_a), &["push", "-u", "origin", "main"]);
    git_ok(
        Some(&temp.path),
        &["clone", remote_url, repo_b.to_str().expect("repo b path")],
    );
    git_ok(Some(&repo_b), &["config", "user.name", "Config Author"]);
    git_ok(
        Some(&repo_b),
        &["config", "user.email", "config-author@example.test"],
    );

    // Second commit in repo A, pushed from the app panel through system git.
    add_item(&mut project, "wooden_sword", "Pushed Sword", 111);
    save_project(&mut project, &repo_a);
    git_commit_all(&repo_a, "pushed change");

    let (_hooks, mut h) = start_app(&repo_a, &config);
    h.send(Msg::Git(GitMsg::Push));
    wait_until(&mut h, "push completes", |app| {
        app.git.network_task.is_none()
            && app.git.status_task.is_none()
            && app
                .output_lines
                .iter()
                .any(|line| line.contains("git push complete"))
    });
    let remote_head = git_ok(
        None,
        &["--git-dir", remote_url, "rev-parse", "refs/heads/main"],
    );
    let local_head = git_ok(Some(&repo_a), &["rev-parse", "HEAD"]);
    assert_eq!(remote_head.trim(), local_head.trim());
    assert!(
        h.app()
            .output_lines
            .iter()
            .any(|line| line.contains("git push complete"))
    );

    // Third commit in repo A pushed through system git, then fetched and pulled in repo B.
    add_item(&mut project, "wooden_sword", "Pulled Sword", 112);
    save_project(&mut project, &repo_a);
    git_commit_all(&repo_a, "pulled change");
    git_ok(Some(&repo_a), &["push"]);

    h.send(Msg::Menu(MenuMsg::OpenRecent(repo_b.clone())));
    wait_project(&mut h, &repo_b);
    h.send(Msg::Git(GitMsg::Fetch));
    wait_until(&mut h, "fetch completes", |app| {
        app.git.network_task.is_none()
            && app.git.status_task.is_none()
            && app
                .output_lines
                .iter()
                .any(|line| line.contains("git fetch complete"))
    });
    h.send(Msg::Menu(MenuMsg::GitPull));
    wait_until(&mut h, "pull completes", |app| {
        app.git.network_task.is_none()
            && app.git.status_task.is_none()
            && app
                .output_lines
                .iter()
                .any(|line| line.contains("git pull complete"))
    });
    let pulled =
        fs::read_to_string(repo_b.join("items/wooden_sword.toml")).expect("pulled record file");
    assert!(pulled.contains("Pulled Sword"), "{pulled}");
}

fn mutate_real_project(project: &mut Project, suffix: &str) {
    // One item record name and graphic so the record diff has two changed rows.
    let item_key = project
        .tables
        .get("items")
        .and_then(|table| table.keys().next().cloned())
        .expect("an item");
    let old = project
        .tables
        .get("items")
        .and_then(|table| table.get(&item_key))
        .cloned()
        .expect("item record");
    let base_name = match old.get("name") {
        Some(Value::Str(name)) => name
            .rsplit_once(" (")
            .map_or(name.as_str(), |(base, _)| base)
            .to_owned(),
        _ => "Renamed Item".to_owned(),
    };
    let mut updated = old;
    updated.insert("name".into(), Value::Str(format!("{base_name} ({suffix})")));
    let graphic = match updated.get("graphic_id") {
        Some(Value::Int(graphic)) => *graphic + 1,
        _ => 101,
    };
    updated.insert("graphic_id".into(), Value::Int(graphic));
    project.insert_record("items", item_key, updated);

    // One map: change a ground tile and a spawn entity near the default centre so
    // the visual diff screenshot shows the highlights.
    let map_key = project.map_documents.keys().next().cloned().expect("a map");
    let schema = project.map_schema().cloned().expect("map schema");
    let map = project.map_document_mut(&map_key).expect("map document");
    let center = (
        map_model::map_width(map, &schema) / 2,
        map_model::map_height(map, &schema) / 2,
    );
    let mut best_tile: Option<(i32, (i32, i32), i32)> = None;
    if let Some(ground) = map.graphic_layers.get_mut("ground") {
        for row in &mut ground.rows {
            for tile in &mut row.tiles {
                if tile.graphic == 0 {
                    continue;
                }
                let distance = (tile.x - center.0).abs() + (row.y - center.1).abs();
                let entry = (distance, (tile.x, row.y), tile.graphic);
                if best_tile.is_none_or(|(best, _, _)| distance < best) {
                    best_tile = Some(entry);
                }
            }
        }
    }
    if let Some((_, (tx, ty), graphic)) = best_tile
        && let Some(ground) = map.graphic_layers.get_mut("ground")
        && let Some(row) = ground.rows.iter_mut().find(|row| row.y == ty)
        && let Some(tile) = row.tiles.iter_mut().find(|tile| tile.x == tx)
    {
        tile.graphic = if graphic == 101 { 102 } else { 101 };
    }
    let spawn_layer = schema
        .map
        .as_ref()
        .and_then(|map_schema| {
            map_schema
                .entity_layers
                .iter()
                .find(|layer| layer.key == "spawns")
        })
        .map(|layer| layer.fields.clone());
    if let Some(fields) = spawn_layer
        && let Some(spawns) = map.entity_layers.get_mut("spawns")
    {
        let mut best_spawn: Option<(i32, usize)> = None;
        for (index, spawn) in spawns.iter().enumerate() {
            let Some((x, y)) = map_model::entity_coord(&fields, spawn) else {
                continue;
            };
            let distance = (x - center.0).abs() + (y - center.1).abs();
            if best_spawn.is_none_or(|(best, _)| distance < best) {
                best_spawn = Some((distance, index));
            }
        }
        if let Some((_, index)) = best_spawn
            && let Some(spawn) = spawns.get_mut(index)
        {
            let amount = match spawn.get("amount") {
                Some(Value::Int(amount)) => *amount + 1,
                _ => 2,
            };
            spawn.insert("amount".into(), Value::Int(amount));
        }
    }
    // One quest source line.
    let quest_key = project.quests.keys().next().cloned().expect("a quest");
    let mut source = project.quests.get(&quest_key).cloned().expect("quest");
    source.text.push_str("say changed\n");
    project.insert_quest(quest_key, source);

    // One client help page.
    let client_key = project
        .client_files
        .keys()
        .find(|key| key.starts_with("help/"))
        .cloned()
        .or_else(|| project.client_files.keys().next().cloned());
    if let Some(client_key) = client_key {
        let mut bytes = project
            .client_files
            .get(&client_key)
            .cloned()
            .unwrap_or_default();
        bytes.extend_from_slice(b"\nchanged line\n");
        project.insert_client_file(client_key, bytes);
    }
}

#[test]
fn m10_b_screenshots_git_panel_record_and_map_diff() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping m10_b_screenshots: server test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping m10_b_screenshots: client test data is missing");
        return;
    };
    let temp = TempDir::new("m10-b-shots");
    let config = temp.path.join("config");
    let repo = temp.path.join("repo");
    init_repo(&repo);
    import_tree_test_project(&server, &client_dir, &repo);
    git_commit_all(&repo, "base project");

    let repo_text = repo.to_string_lossy().into_owned();
    let mut project = Project::load(&NativeFs, &repo_text).expect("load imported project");
    mutate_real_project(&mut project, "committed");
    save_project(&mut project, &repo);
    git_commit_all(&repo, "update project data");

    // Leave working-tree edits so the panel and working-tree diffs have content.
    mutate_real_project(&mut project, "working");
    save_project(&mut project, &repo);

    let (_hooks, mut h) = start_app(&repo, &config);
    let panel = h.app().git_panel;
    h.ui().activate_panel(panel);
    let _ = h.render();
    save_app_screenshot(&mut h, "m10-b-git-panel.png");

    let record_path = h
        .app()
        .git
        .rows
        .iter()
        .find(|row| row.path.starts_with("items/"))
        .map(|row| row.path.clone())
        .expect("a changed item row");
    let record_key = DocKey::GitDiff {
        path: record_path,
        from: Some("HEAD".to_owned()),
        to: None,
    };
    h.send(Msg::Document(DocumentMsg::Open(record_key)));
    let _ = h.render();
    save_app_screenshot(&mut h, "m10-b-record-diff.png");

    let map_path = h
        .app()
        .git
        .rows
        .iter()
        .find(|row| row.path.starts_with("maps/"))
        .map(|row| row.path.clone())
        .expect("a changed map row");
    let map_key = DocKey::GitDiff {
        path: map_path,
        from: Some("HEAD".to_owned()),
        to: None,
    };
    h.send(Msg::Document(DocumentMsg::Open(map_key)));
    let _ = h.render();
    save_app_screenshot(&mut h, "m10-b-map-diff.png");
}

fn polish1_insert_record(
    project: &mut Project,
    table: &str,
    key: &str,
    fields: &[(&str, Value)],
) -> Key {
    let schema = project.schema(table).expect("table schema").clone();
    let key = Key::new(key).expect("valid key");
    let mut record = blank_record(&schema);
    for (name, value) in fields {
        record.insert((*name).to_owned(), value.clone());
    }
    project.insert_record(table, key.clone(), record);
    key
}

#[test]
fn polish1_record_diff_uses_editor_display_and_map_diff_has_one_summary() {
    let temp = TempDir::new("polish1-diff-display");
    let config = temp.path.join("config");
    let repo = temp.path.join("repo");
    init_repo(&repo);
    let mut project = base_project("Polish Diff Display");
    add_item(&mut project, "wooden_sword", "Wooden Sword", 100);
    project
        .tables
        .get_mut("items")
        .and_then(|items| items.get_mut(&Key::new("wooden_sword").expect("key")))
        .expect("wooden sword")
        .insert("type".into(), Value::Enum("Weapon".to_owned()));
    add_item(&mut project, "iron_sword", "Iron Sword", 101);
    polish1_insert_record(
        &mut project,
        "items",
        "steel_sword",
        &[
            ("name", Value::Str("Steel Sword".to_owned())),
            ("graphic_id", Value::Int(102)),
            ("type", Value::Enum("Weapon".to_owned())),
        ],
    );
    polish1_insert_record(
        &mut project,
        "shops",
        "first_shop",
        &[("name", Value::Str("First Shop".to_owned()))],
    );
    polish1_insert_record(
        &mut project,
        "shops",
        "second_shop",
        &[("name", Value::Str("Second Shop".to_owned()))],
    );
    polish1_insert_record(
        &mut project,
        "npcs",
        "keeper",
        &[
            ("name", Value::Str("Keeper".to_owned())),
            ("graphic_id", Value::Int(1)),
            ("type", Value::Enum("Shop".to_owned())),
            (
                "behavior_id",
                Value::Ref(RefValue::Key(Key::new("first_shop").expect("shop key"))),
            ),
            ("boss", Value::Int(0)),
            ("child", Value::Int(0)),
        ],
    );
    add_test_map(&mut project, "test_map", "Test Map");
    save_project(&mut project, &repo);
    git_commit_all(&repo, "base project");

    // Working-tree edits cover graphic, enum, choice, checkbox and references.
    let wooden = Key::new("wooden_sword").expect("item key");
    let mut record = project.tables["items"][&wooden].clone();
    record.insert("graphic_id".into(), Value::Int(101));
    record.insert("type".into(), Value::Enum("Armor".to_owned()));
    project.insert_record("items", wooden, record);
    let keeper = Key::new("keeper").expect("npc key");
    let mut record = project.tables["npcs"][&keeper].clone();
    record.insert(
        "behavior_id".into(),
        Value::Ref(RefValue::Key(Key::new("second_shop").expect("shop key"))),
    );
    record.insert("boss".into(), Value::Int(1));
    record.insert("child".into(), Value::Int(1));
    project.insert_record("npcs", keeper, record);
    let map_key = Key::new("test_map").expect("map key");
    let map = project.map_document_mut(&map_key).expect("map exists");
    map.graphic_layers
        .get_mut("ground")
        .expect("ground layer")
        .rows[0]
        .tiles[0]
        .graphic = 202;
    let spawn = &mut map.entity_layers.get_mut("spawns").expect("spawns")[0];
    spawn.insert("spawn_type".into(), Value::Int(2));
    save_project(&mut project, &repo);

    let (_hooks, mut h) = start_app(&repo, &config);
    let open_diff = |h: &mut Harness<App>, path: &str| {
        let key = DocKey::GitDiff {
            path: path.to_owned(),
            from: Some("HEAD".to_owned()),
            to: None,
        };
        h.send(Msg::Document(DocumentMsg::Open(key.clone())));
        let _ = h.render();
        key
    };

    let item_key = open_diff(&mut h, "items/wooden_sword.toml");
    {
        let document = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == item_key)
            .expect("item diff doc");
        let Some(GitDoc::Record(record)) = document.git.as_ref() else {
            panic!("expected record diff");
        };
        let row = |field: &str| {
            record
                .display_rows
                .iter()
                .find(|row| row.field == field)
                .unwrap_or_else(|| panic!("missing diff row {field}"))
        };
        let graphic = row("graphic_id");
        assert_eq!(graphic.label, "Graphic");
        assert_eq!(
            graphic.before.as_ref().map(|cell| cell.text.as_str()),
            Some("Graphic 100")
        );
        assert_eq!(
            graphic.after.as_ref().map(|cell| cell.text.as_str()),
            Some("Graphic 101")
        );
        let kind = row("type");
        assert_eq!(
            kind.before.as_ref().map(|cell| cell.text.as_str()),
            Some("Weapon")
        );
        assert_eq!(
            kind.after.as_ref().map(|cell| cell.text.as_str()),
            Some("Armor")
        );
    }

    let npc_key = open_diff(&mut h, "npcs/keeper.toml");
    {
        let document = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == npc_key)
            .expect("npc diff doc");
        let Some(GitDoc::Record(record)) = document.git.as_ref() else {
            panic!("expected record diff");
        };
        let row = |field: &str| {
            record
                .display_rows
                .iter()
                .find(|row| row.field == field)
                .unwrap_or_else(|| panic!("missing diff row {field}"))
        };
        let reference = row("behavior_id");
        assert_eq!(
            reference.before.as_ref().map(|cell| cell.text.as_str()),
            Some("First Shop (first_shop)")
        );
        assert_eq!(
            reference.after.as_ref().map(|cell| cell.text.as_str()),
            Some("Second Shop (second_shop)")
        );
        let boss = row("boss");
        assert_eq!(
            boss.before.as_ref().map(|cell| cell.text.as_str()),
            Some("None")
        );
        assert_eq!(
            boss.after.as_ref().map(|cell| cell.text.as_str()),
            Some("Boss")
        );
        let child = row("child");
        assert_eq!(
            child.before.as_ref().map(|cell| cell.text.as_str()),
            Some("false")
        );
        assert_eq!(
            child.after.as_ref().map(|cell| cell.text.as_str()),
            Some("true")
        );
    }

    let map_diff_key = open_diff(&mut h, "maps/test_map.toml");
    let (before_button, after_button, summary_label, tiles, entities) = {
        let document = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == map_diff_key)
            .expect("map diff doc");
        let Some(GitDoc::Map(map)) = document.git.as_ref() else {
            panic!("expected map diff");
        };
        (
            map.before_button,
            map.after_button,
            map.summary_label,
            map.diff.tiles.len(),
            map.diff.entities.len(),
        )
    };
    assert_eq!(h.ui()[before_button].caption(), "Before");
    assert_eq!(h.ui()[after_button].caption(), "After");
    let summary = h.ui()[summary_label].caption().to_owned();
    assert_ne!(summary.trim(), "After", "side is toggles only");
    assert!(
        summary.contains("tile") && summary.contains("changed"),
        "{summary}"
    );
    assert!(tiles > 0);
    assert!(entities > 0);
}

#[test]
fn record_diff_shows_time_unit_label() {
    let temp = TempDir::new("time-diff-display");
    let config = temp.path.join("config");
    let repo = temp.path.join("repo");
    init_repo(&repo);
    let mut project = base_project("Time Diff Display");
    let spell_key = polish1_insert_record(
        &mut project,
        "spells",
        "fireball",
        &[
            ("name", Value::Str("Fireball".to_owned())),
            ("cast_time", Value::Int(2)),
        ],
    );
    save_project(&mut project, &repo);
    git_commit_all(&repo, "base project");

    let mut record = project.tables["spells"][&spell_key].clone();
    record.insert("cast_time".into(), Value::Int(3));
    project.insert_record("spells", spell_key, record);
    save_project(&mut project, &repo);

    let (_hooks, mut h) = start_app(&repo, &config);
    let diff_key = DocKey::GitDiff {
        path: "spells/fireball.toml".to_owned(),
        from: Some("HEAD".to_owned()),
        to: None,
    };
    h.send(Msg::Document(DocumentMsg::Open(diff_key.clone())));
    let _ = h.render();
    let document = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == diff_key)
        .expect("spell diff doc");
    let Some(GitDoc::Record(record)) = document.git.as_ref() else {
        panic!("expected record diff");
    };
    let row = record
        .display_rows
        .iter()
        .find(|row| row.field == "cast_time")
        .expect("cast time row");
    assert_eq!(
        row.before.as_ref().map(|cell| cell.text.as_str()),
        Some("2 units")
    );
    assert_eq!(
        row.after.as_ref().map(|cell| cell.text.as_str()),
        Some("3 units")
    );
}

#[test]
fn polish1_screenshots_record_diff_and_map_diff() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!(
            "skipping polish1_screenshots_record_diff_and_map_diff: server test data is missing"
        );
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!(
            "skipping polish1_screenshots_record_diff_and_map_diff: client test data is missing"
        );
        return;
    };
    let temp = TempDir::new("polish1-shots");
    let config = temp.path.join("config");
    let repo = temp.path.join("repo");
    init_repo(&repo);
    import_tree_test_project(&server, &client_dir, &repo);
    git_commit_all(&repo, "base project");

    let repo_text = repo.to_string_lossy().into_owned();
    let mut project = Project::load(&NativeFs, &repo_text).expect("load imported project");

    // Change an item to another existing item graphic so both sides have thumbnails.
    let item_keys: Vec<Key> = project
        .tables
        .get("items")
        .map(|items| items.keys().cloned().collect())
        .unwrap_or_default();
    let mut graphic_item: Option<(Key, i64, i64)> = None;
    let mut seen_graphics: Vec<i64> = Vec::new();
    for key in &item_keys {
        let graphic = match project.tables["items"][key].get("graphic_id") {
            Some(Value::Int(value)) => *value,
            _ => continue,
        };
        if graphic <= 0 {
            continue;
        }
        if let Some(&other) = seen_graphics.iter().find(|other| **other != graphic) {
            graphic_item = Some((key.clone(), graphic, other));
            break;
        }
        seen_graphics.push(graphic);
    }
    let (item_key, old_graphic, new_graphic) =
        graphic_item.expect("at least two items with different graphics");
    let mut record = project.tables["items"][&item_key].clone();
    record.insert("graphic_id".into(), Value::Int(new_graphic));
    if let Some(Value::Str(name)) = record.get("name").cloned() {
        record.insert("name".into(), Value::Str(format!("{name} (polish)")));
    }
    if let Some(Value::Enum(kind)) = record.get("type").cloned() {
        let other = if kind == "Weapon" { "Armor" } else { "Weapon" };
        record.insert("type".into(), Value::Enum(other.to_owned()));
    }
    project.insert_record("items", item_key.clone(), record);

    // Change a ground tile and a spawn near the map centre for the map diff.
    if let Some(map_key) = project.map_documents.keys().next().cloned() {
        let schema = project.map_schema().cloned().expect("map schema");
        let map = project.map_document_mut(&map_key).expect("map document");
        let center = (
            map_model::map_width(map, &schema) / 2,
            map_model::map_height(map, &schema) / 2,
        );
        let mut best_tile: Option<(i32, (i32, i32), i32)> = None;
        if let Some(ground) = map.graphic_layers.get_mut("ground") {
            for row in &mut ground.rows {
                for tile in &mut row.tiles {
                    if tile.graphic == 0 {
                        continue;
                    }
                    let distance = (tile.x - center.0).abs() + (row.y - center.1).abs();
                    if best_tile.is_none_or(|(best, _, _)| distance < best) {
                        best_tile = Some((distance, (tile.x, row.y), tile.graphic));
                    }
                }
            }
        }
        if let Some((_, (tx, ty), graphic)) = best_tile
            && let Some(ground) = map.graphic_layers.get_mut("ground")
            && let Some(tile) = ground
                .rows
                .iter_mut()
                .find(|row| row.y == ty)
                .and_then(|row| row.tiles.iter_mut().find(|tile| tile.x == tx))
        {
            tile.graphic = if graphic == 101 { 102 } else { 101 };
        }
        let spawn_fields = schema
            .map
            .as_ref()
            .and_then(|map_schema| {
                map_schema
                    .entity_layers
                    .iter()
                    .find(|layer| layer.key == "spawns")
            })
            .map(|layer| layer.fields.clone());
        if let Some(fields) = spawn_fields
            && let Some(spawns) = map.entity_layers.get_mut("spawns")
        {
            let mut best_spawn: Option<(i32, usize)> = None;
            for (index, spawn) in spawns.iter().enumerate() {
                let Some((x, y)) = map_model::entity_coord(&fields, spawn) else {
                    continue;
                };
                let distance = (x - center.0).abs() + (y - center.1).abs();
                if best_spawn.is_none_or(|(best, _)| distance < best) {
                    best_spawn = Some((distance, index));
                }
            }
            if let Some((_, index)) = best_spawn
                && let Some(spawn) = spawns.get_mut(index)
            {
                let amount = match spawn.get("amount") {
                    Some(Value::Int(amount)) => *amount + 1,
                    _ => 2,
                };
                spawn.insert("amount".into(), Value::Int(amount));
            }
        }
    }
    save_project(&mut project, &repo);

    let (_hooks, mut h) = start_app(&repo, &config);
    let item_path = format!("items/{}.toml", item_key.as_str());
    let item_diff = DocKey::GitDiff {
        path: item_path,
        from: Some("HEAD".to_owned()),
        to: None,
    };
    h.send(Msg::Document(DocumentMsg::Open(item_diff.clone())));
    let _ = h.render();
    let _ = h.render();
    {
        let document = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == item_diff)
            .expect("item diff doc");
        let Some(GitDoc::Record(record)) = document.git.as_ref() else {
            panic!("expected record diff");
        };
        let graphic = record
            .display_rows
            .iter()
            .find(|row| row.field == "graphic_id")
            .expect("graphic row");
        assert_eq!(
            graphic.before.as_ref().map(|cell| cell.text.clone()),
            Some(old_graphic.to_string())
        );
        assert_eq!(
            graphic.after.as_ref().map(|cell| cell.text.clone()),
            Some(new_graphic.to_string())
        );
        assert!(
            graphic
                .before
                .as_ref()
                .and_then(|cell| cell.image.as_ref())
                .is_some(),
            "old graphic has a thumbnail"
        );
        assert!(
            graphic
                .after
                .as_ref()
                .and_then(|cell| cell.image.as_ref())
                .is_some(),
            "new graphic has a thumbnail"
        );
    }
    save_app_screenshot(&mut h, "polish1-record-diff.png");

    let map_diff = DocKey::GitDiff {
        path: format!(
            "maps/{}.toml",
            project
                .map_documents
                .keys()
                .next()
                .expect("map key")
                .as_str()
        ),
        from: Some("HEAD".to_owned()),
        to: None,
    };
    h.send(Msg::Document(DocumentMsg::Open(map_diff.clone())));
    let _ = h.render();
    let _ = h.render();
    save_app_screenshot(&mut h, "polish1-map-diff.png");
}

#[test]
fn w5_git_history_list_columns_fill_both_sizes() {
    let temp = TempDir::new("w5-git-history-sizes");
    let repo = temp.path.join("repo");
    init_repo(&repo);
    let mut project = seed_project(&repo);
    git_commit_all(&repo, "base project");
    edit_working_tree(&mut project);
    save_project(&mut project, &repo);
    git_commit_all(&repo, "Update data");
    for (width, height, label) in [(1024, 768, "1024"), (1920, 1080, "1920")] {
        let config = temp.path.join(format!("config-{label}"));
        let (_hooks, mut h) = start_app_sized(&repo, &config, width, height);
        h.send(Msg::Tree(TreeMsg::ContextAction {
            action: TreeAction::History,
            node_key: "record:items:wooden_sword".to_owned(),
        }));
        let _ = h.render();
        let _ = h.render();
        let list = h
            .app()
            .documents
            .iter()
            .find_map(|document| match document.git.as_ref() {
                Some(GitDoc::History(history)) => Some(history.list),
                _ => None,
            })
            .expect("history list");
        let rect = h.widget_rect(list).expect("history list visible");
        let widths: Vec<i32> = h.ui()[list]
            .columns()
            .iter()
            .map(|column| column.get_width())
            .collect();
        let border = h.ui().theme_metrics().field_border.max(0) * 2;
        let total: i32 = widths.iter().sum();
        assert!(
            widths[1] > 380,
            "{label}: history Summary column stretches: {widths:?}"
        );
        assert!(
            total <= rect.width - border && total >= rect.width - border - 16,
            "{label}: history columns fill the list width without a stub: {total} in {} ({widths:?})",
            rect.width
        );
        save_app_screenshot(&mut h, &format!("w5-git-history-{label}.png"));
    }
}

fn start_app_sized(
    project_dir: &Path,
    config: &Path,
    width: u32,
    height: u32,
) -> (TestHooks, Harness<App>) {
    fs::create_dir_all(config).expect("create test config dir");
    let hooks = TestHooks::set(Some(config.to_path_buf()), Some(project_dir.to_path_buf()));
    let mut h = Harness::<App>::new(width, height).expect("a GPU adapter");
    let main_form = h.app().form;
    h.ui().set_form_size(main_form, width as i32, height as i32);
    wait_project(&mut h, project_dir);
    (hooks, h)
}

#[test]
fn git_panel_states_explain_and_disable_actions() {
    let temp = TempDir::new("git-ui-states");
    let config = temp.path.join("config");
    let repo = temp.path.join("repo");
    init_repo(&repo);
    let mut project = seed_project(&repo);
    git_commit_all(&repo, "base project");

    let (_hooks, mut h) = start_app(&repo, &config);
    let widgets = &h.app().git.widgets;
    let (commit, stage, unstage, pull, push, fetch, details) = (
        widgets.commit_button,
        widgets.stage_all_button,
        widgets.unstage_all_button,
        widgets.pull_button,
        widgets.push_button,
        widgets.fetch_button,
        widgets.details_link,
    );
    let notice = widgets.notice_label;
    let caption = h.ui()[notice].caption().to_owned();
    assert!(
        caption.contains("Nothing to commit") && caption.contains("No remote configured"),
        "clean repository with no remote says so: {caption}"
    );
    assert!(!h.ui()[commit].is_enabled());
    assert_eq!(h.ui()[commit].hint_text(), "Nothing to commit.");
    assert!(!h.ui()[stage].is_enabled());
    assert_eq!(h.ui()[stage].hint_text(), "No unstaged changes.");
    assert!(!h.ui()[unstage].is_enabled());
    assert_eq!(h.ui()[unstage].hint_text(), "No staged changes.");
    assert!(!h.ui()[pull].is_enabled());
    assert_eq!(
        h.ui()[pull].hint_text(),
        "No remote repository is configured."
    );
    assert!(!h.ui()[push].is_enabled());
    assert!(!h.ui()[fetch].is_enabled());
    assert!(!h.ui()[details].is_visible());

    // Unstaged changes: Commit stays disabled with a reason; staging enables Unstage All.
    edit_working_tree(&mut project);
    save_project(&mut project, &repo);
    h.send(Msg::Git(GitMsg::Refresh));
    wait_git_idle(&mut h);
    let caption = h.ui()[notice].caption().to_owned();
    assert!(caption.contains("stage changes to commit"), "{caption}");
    assert!(!h.ui()[commit].is_enabled());
    assert_eq!(
        h.ui()[commit].hint_text(),
        "Stage changes before committing."
    );
    h.send(Msg::Git(GitMsg::StageAll));
    wait_until(&mut h, "all staged", |app| {
        app.git.status_task.is_none() && app.git.status.iter().all(|entry| entry.staged.is_some())
    });
    assert!(h.ui()[unstage].is_enabled());
    assert!(!h.ui()[commit].is_enabled());
    assert_eq!(h.ui()[commit].hint_text(), "Enter a commit message.");
    h.send(Msg::Git(GitMsg::CommitMessage("All changes".to_owned())));
    assert!(h.ui()[commit].is_enabled());
    h.send(Msg::Git(GitMsg::UnstageAll));
    wait_until(&mut h, "all unstaged", |app| {
        app.git.status_task.is_none() && app.git.status.iter().all(|entry| entry.staged.is_none())
    });
    assert!(!h.ui()[unstage].is_enabled());
    assert_eq!(h.ui()[unstage].hint_text(), "No staged changes.");

    // Network operations without a remote give a plain reason and Output details link.
    h.send(Msg::Git(GitMsg::Push));
    let _ = h.render();
    let caption = h.ui()[notice].caption().to_owned();
    assert!(
        caption.contains("no remote repository is configured"),
        "plain push error: {caption}"
    );
    assert!(h.ui()[details].is_visible());
    assert!(h.app().git.notice_error);

    // Git missing disables pull/push/fetch and says so plainly.
    h.send(Msg::Git(GitMsg::TestGitAvailable(false)));
    let _ = h.render();
    let caption = h.ui()[notice].caption().to_owned();
    assert!(
        caption.contains("Git is not installed"),
        "missing git notice: {caption}"
    );
    assert!(!h.ui()[pull].is_enabled());
    assert_eq!(
        h.ui()[pull].hint_text(),
        "Git is not installed; pull, push and fetch are unavailable."
    );
}

#[test]
#[ignore = "UX dialogs Git state screenshots (writes PNGs to target/review; run with --ignored)"]
fn ux_dialogs_git_state_screens() {
    let temp = TempDir::new("ux-dialogs-git");
    for (width, height, label) in [(1024u32, 768u32, "1024"), (1920, 1080, "1920")] {
        // Clean repository with changes and no remote.
        let config = temp.path.join(format!("config-{label}"));
        let repo = temp.path.join(format!("repo-{label}"));
        init_repo(&repo);
        let mut project = seed_project(&repo);
        git_commit_all(&repo, "base project");
        let (_hooks, mut h) = start_app_sized(&repo, &config, width, height);
        let panel = h.app().git_panel;
        h.ui().activate_panel(panel);
        let _ = h.render();
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("ux-dialogs-{label}-git-clean.png"));

        edit_working_tree(&mut project);
        save_project(&mut project, &repo);
        h.send(Msg::Git(GitMsg::Refresh));
        wait_git_idle(&mut h);
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("ux-dialogs-{label}-git-changes.png"));

        h.send(Msg::Git(GitMsg::StageAll));
        wait_until(&mut h, "all staged", |app| {
            app.git.status_task.is_none()
                && app.git.status.iter().all(|entry| entry.staged.is_some())
        });
        h.send(Msg::Git(GitMsg::CommitMessage(
            "Update project data".to_owned(),
        )));
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("ux-dialogs-{label}-git-ready.png"));

        h.send(Msg::Git(GitMsg::TestGitAvailable(false)));
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("ux-dialogs-{label}-git-missing.png"));

        // Conflict state.
        let config = temp.path.join(format!("config-conflict-{label}"));
        let repo = temp.path.join(format!("repo-conflict-{label}"));
        init_repo(&repo);
        let _project = seed_project(&repo);
        let conflict_path = repo.join("conflict.txt");
        fs::write(&conflict_path, "base\n").expect("write conflict base");
        git_commit_all(&repo, "base project");
        git_ok(Some(&repo), &["checkout", "-b", "feature"]);
        fs::write(&conflict_path, "feature\n").expect("write feature side");
        git_commit_all(&repo, "feature change");
        git_ok(Some(&repo), &["checkout", "main"]);
        fs::write(&conflict_path, "main\n").expect("write main side");
        git_commit_all(&repo, "main change");
        let merge = git_output(Some(&repo), &["merge", "feature"]);
        assert!(!merge.status.success(), "merge should conflict");
        let (_hooks, mut h) = start_app_sized(&repo, &config, width, height);
        let panel = h.app().git_panel;
        h.ui().activate_panel(panel);
        let _ = h.render();
        let _ = h.render();
        let notice = h.app().git.widgets.notice_label;
        let caption = h.ui()[notice].caption().to_owned();
        assert!(caption.contains("Merge conflict"), "{caption}");
        let commit = h.app().git.widgets.commit_button;
        assert!(!h.ui()[commit].is_enabled());
        assert!(
            h.ui()[commit]
                .hint_text()
                .contains("Resolve merge conflicts"),
            "{}",
            h.ui()[commit].hint_text()
        );
        save_app_screenshot(&mut h, &format!("ux-dialogs-{label}-git-conflict.png"));
    }
}

#[test]
fn w3_branch_dialogs_have_guidance_before_typing_and_disable_empty_switch() {
    let temp = TempDir::new("w3-branch-dialogs");
    let config = temp.path.join("config");
    let repo = temp.path.join("repo");
    init_repo(&repo);
    let mut project = seed_project(&repo);
    git_commit_all(&repo, "base project");
    let _ = &mut project;

    let (_hooks, mut h) = start_app(&repo, &config);

    // Only "main" exists: Switch Branch has nothing selectable and no
    // highlighted empty combo.
    h.send(Msg::Menu(MenuMsg::GitSwitchBranch));
    let _ = h.render();
    let (combo, validation, ok) = {
        let dialog = h.app().git.dialog.as_ref().expect("switch dialog");
        (
            dialog.combo.expect("switch combo"),
            dialog.validation,
            dialog.ok,
        )
    };
    assert!(!h.ui()[combo].is_enabled(), "empty combo is disabled");
    assert_eq!(h.ui()[combo].selection(), None);
    assert_eq!(
        h.ui()[validation].caption(),
        "There is no other local branch to switch to."
    );
    assert!(!h.ui()[ok].is_enabled());
    h.send(Msg::Git(GitMsg::BranchDialogResult {
        kind: GitBranchDialogKind::Switch,
        result: ModalResult::Cancel,
    }));
    let _ = h.render();

    // New Branch shows guidance until the user types, then validates.
    h.send(Msg::Menu(MenuMsg::GitNewBranch));
    let _ = h.render();
    let (validation, ok) = {
        let dialog = h.app().git.dialog.as_ref().expect("new branch dialog");
        (dialog.validation, dialog.ok)
    };
    assert_eq!(
        h.ui()[validation].caption(),
        "Choose a short name for the new branch.",
        "guidance before typing, not an error"
    );
    assert!(!h.ui()[ok].is_enabled(), "OK starts disabled");
    h.send(Msg::Git(GitMsg::BranchDialogText("topic".to_owned())));
    let _ = h.render();
    assert_eq!(h.ui()[validation].caption(), "Branch name is available.");
    assert!(h.ui()[ok].is_enabled());
    h.send(Msg::Git(GitMsg::BranchDialogText("bad name".to_owned())));
    let _ = h.render();
    assert!(h.ui()[validation].caption().contains("characters git"));
    assert!(!h.ui()[ok].is_enabled());
    h.send(Msg::Git(GitMsg::BranchDialogText("main".to_owned())));
    let _ = h.render();
    assert_eq!(
        h.ui()[validation].caption(),
        "A branch named main already exists."
    );
    assert!(!h.ui()[ok].is_enabled());
    h.send(Msg::Git(GitMsg::BranchDialogResult {
        kind: GitBranchDialogKind::New,
        result: ModalResult::Cancel,
    }));
    let _ = h.render();
}
