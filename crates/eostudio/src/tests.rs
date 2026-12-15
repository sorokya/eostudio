//! Harness tests for the A1 shell.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bevel::testing::Harness;
use eostudio_core::index::RefIndex;
use eostudio_core::keys::Key;
use eostudio_core::project::{NativeFs, Project};
use eostudio_core::validate;
use eostudio_formats::vanilla::{self, VanillaFile};

use crate::app::{App, set_startup_path_for_test};
use crate::documents::{DocKey, document_title};
use crate::msg::{DocumentMsg, Msg};
use crate::settings::{self, RECENT_LIMIT, Settings};

static TEST_LOCK: Mutex<()> = Mutex::new(());
static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

fn lock() -> MutexGuard<'static, ()> {
    TEST_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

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
            "eostudio-a1-{label}-{}-{nanos}-{counter}",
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

/// Restores the test hooks when a test ends, even on panic.
struct TestHooks;

impl TestHooks {
    fn set(config_dir: Option<PathBuf>, startup_path: Option<PathBuf>) -> Self {
        settings::set_config_dir_for_test(config_dir);
        set_startup_path_for_test(startup_path);
        Self
    }
}

impl Drop for TestHooks {
    fn drop(&mut self) {
        settings::set_config_dir_for_test(None);
        set_startup_path_for_test(None);
    }
}

fn read_tree(root: &Path) -> Vec<VanillaFile> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<VanillaFile>) {
        let mut entries: Vec<PathBuf> = fs::read_dir(dir)
            .expect("read directory")
            .map(|entry| entry.expect("entry").path())
            .collect();
        entries.sort();
        for path in entries {
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                let relative = path
                    .strip_prefix(root)
                    .expect("path is under the root")
                    .components()
                    .map(|part| part.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/");
                let bytes = fs::read(&path).expect("read test data file");
                out.push(VanillaFile {
                    path: relative,
                    bytes,
                });
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out.sort_by(|left, right| left.path.cmp(&right.path));
    out
}

fn import_test_project(server: &Path, project_dir: &Path) {
    let files = read_tree(server);
    let mut project =
        Project::from_preset("0.0.28", "A1 Test Project", "0.0.28").expect("create preset");
    vanilla::import(&files, &mut project).expect("import vanilla server test data");
    let root = project_dir.to_string_lossy().into_owned();
    project
        .save(&NativeFs, &root)
        .expect("save imported project");
}

fn first_record_with_name(project: &Project) -> (String, Key, String) {
    for (table, records) in &project.tables {
        let Some(schema) = project.schema(table) else {
            continue;
        };
        let Some(name_field) = schema
            .fields
            .iter()
            .find(|field| field.role(&eostudio_core::schema::Role::Name))
        else {
            continue;
        };
        for (key, record) in records {
            if let Some(eostudio_core::record::Value::Str(name)) = record.get(&name_field.name)
                && !name.is_empty()
            {
                return (table.clone(), key.clone(), name.clone());
            }
        }
    }
    panic!("the imported test project has no named record");
}

#[test]
fn opens_imported_project_lists_problems_and_opens_document() {
    let _guard = lock();
    let Some(server) = eostudio_testdata::server() else {
        eprintln!(
            "skipping opens_imported_project_lists_problems_and_opens_document: test data is missing"
        );
        return;
    };
    let temp = TempDir::new("open");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    import_test_project(&server, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    assert!(
        h.wait_for_message(Duration::from_secs(30)),
        "project load did not deliver a message"
    );

    let form = h.app().form;
    let caption = h
        .ui()
        .form_caption(form)
        .expect("the main form has a caption")
        .to_owned();
    assert_eq!(caption, "EO Studio \u{2014} A1 Test Project");

    let (expected_len, load_ms, doc) = {
        let app = h.app();
        let open = app.open.as_ref().expect("project should be open");
        assert_eq!(open.project.manifest.name, "A1 Test Project");
        let refs = RefIndex::build(&open.project);
        let expected = validate::validate(&open.project, &refs);
        assert_eq!(open.problems, expected, "stored problems match validate()");
        assert_eq!(
            app.output_lines
                .iter()
                .filter(|line| line.starts_with("Loaded project in "))
                .count(),
            1,
            "the Output pane logs the load time"
        );
        let (table, key, name) = first_record_with_name(&open.project);
        let doc_key = DocKey::Record { table, key };
        assert_eq!(
            document_title(Some(&open.project), &doc_key),
            name,
            "the document title is the record's name"
        );
        (expected.len(), open.load_ms, doc_key)
    };

    let problems_list = h.app().problems_list;
    let list_len = h.ui()[problems_list].len();
    let columns: Vec<String> = h.ui()[problems_list]
        .columns()
        .iter()
        .map(|column| column.caption().to_owned())
        .collect();
    assert_eq!(columns, ["Severity", "Code", "Location", "Message"]);
    assert_eq!(
        list_len, expected_len,
        "Problems lists one row per validate() finding"
    );

    let status = h.app().status;
    let expected_status = format!("Loaded project in {load_ms} ms");
    assert_eq!(h.ui()[status].text(0), Some(expected_status.as_str()));
    assert_eq!(h.ui()[status].text(2), Some("A1 Test Project"));

    eprintln!(
        "project open took {load_ms} ms ({} build)",
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        }
    );
    if !cfg!(debug_assertions) {
        assert!(
            load_ms < 1000,
            "project open took {load_ms} ms, over the 1 s release budget"
        );
    }

    // Open a placeholder document through the public message path and check the tab.
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let (panel, dock, doc_id, title) = {
        let app = h.app();
        assert_eq!(app.documents.len(), 1);
        let document = &app.documents[0];
        assert!(document.open);
        assert_eq!(document.key, doc);
        (
            document.panel,
            app.dock,
            doc.panel_id(),
            document_title(app.open.as_ref().map(|open| &open.project), &doc),
        )
    };
    assert_eq!(h.ui()[panel].title(), title);
    let order: Vec<String> = h.ui()[dock]
        .document_order()
        .into_iter()
        .map(str::to_owned)
        .collect();
    assert_eq!(order, vec![doc_id.clone()]);
    assert_eq!(h.ui()[dock].active_document_id(), Some(doc_id.as_str()));

    // Window → Close All Documents closes the tab but keeps the placeholder cached.
    h.send(Msg::Document(DocumentMsg::CloseAll));
    assert!(!h.app().documents[0].open);
    assert!(h.ui()[dock].document_order().is_empty());

    // View toggles a panel and persists the layout; Reset Layout restores the default and
    // clears the saved custom layout.
    let output_id = crate::shell::dock::OUTPUT_ID;
    let output_panel = h.app().output_panel;
    h.send(Msg::View(crate::msg::ViewMsg::TogglePanel(
        crate::msg::PanelKind::Output,
    )));
    assert_eq!(h.ui()[dock].is_panel_closed(output_id), Some(true));
    assert!(h.app().settings.dock_layout.is_some());
    h.send(Msg::View(crate::msg::ViewMsg::ResetLayout));
    assert_eq!(h.ui()[dock].is_panel_closed(output_id), Some(false));
    assert!(h.app().settings.dock_layout.is_none());
    // Reset keeps the open tool panels usable and the project open.
    assert!(h.app().open.is_some());
    assert_eq!(h.app().output_panel, output_panel);
}

#[test]
fn recent_projects_are_capped_and_persist() {
    let _guard = lock();
    let temp = TempDir::new("settings");
    let config = temp.path.join("config");
    fs::create_dir_all(&config).expect("create config");
    let _hooks = TestHooks::set(Some(config), None);

    let mut settings = Settings::default();
    for index in 0..10 {
        settings.add_recent(&format!("/projects/project-{index}"));
    }
    assert_eq!(settings.recent_projects.len(), RECENT_LIMIT);
    assert_eq!(settings.recent_projects[0], "/projects/project-9");
    assert_eq!(settings.recent_projects[7], "/projects/project-2");

    settings.add_recent("/projects/project-5");
    assert_eq!(settings.recent_projects.len(), RECENT_LIMIT);
    assert_eq!(settings.recent_projects[0], "/projects/project-5");
    assert_eq!(
        settings
            .recent_projects
            .iter()
            .filter(|entry| *entry == "/projects/project-5")
            .count(),
        1
    );

    settings.dock_layout = Some("(panels: [])".to_owned());
    settings.save().expect("save settings");
    let loaded = Settings::load();
    assert_eq!(loaded, settings);
}
