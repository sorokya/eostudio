//! Harness tests for the A1 shell.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use bevel::testing::Harness;
use bevel::{Key as InputKey, Modifiers, Point};
use eostudio_core::edit::{self, Command, FieldPath, RecordRef};
use eostudio_core::index::RefIndex;
use eostudio_core::keys::Key;
use eostudio_core::project::{NativeFs, Project};
use eostudio_core::record::{Record, Value, record_to_toml};
use eostudio_core::schema::Schema;
use eostudio_core::validate;
use eostudio_formats::client::{self, ClientFile};
use eostudio_formats::vanilla::{self, VanillaFile};

use crate::app::{App, set_startup_path_for_test};
use crate::documents::{DocKey, document_title};
use crate::editor::record::FieldBinding;
use crate::msg::{DocumentMsg, MenuMsg, Msg};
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

fn import_test_project_with_client(
    server: &Path,
    client_dir: &Path,
    project_dir: &Path,
) -> Project {
    let files = read_tree(server);
    let mut project =
        Project::from_preset("0.0.28", "A4 Test Project", "0.0.28").expect("create preset");
    vanilla::import(&files, &mut project).expect("import vanilla server test data");
    let client_files: Vec<ClientFile> = read_tree(client_dir)
        .into_iter()
        .map(|file| ClientFile {
            path: file.path,
            bytes: file.bytes,
        })
        .collect();
    client::import(&client_files, &mut project).expect("import vanilla client test data");
    let root = project_dir.to_string_lossy().into_owned();
    project
        .save(&NativeFs, &root)
        .expect("save imported project");
    project
}

fn tree_contents(root: &Path) -> BTreeMap<String, Vec<u8>> {
    read_tree(root)
        .into_iter()
        .map(|file| (file.path, file.bytes))
        .collect()
}

fn npc_with_drops(project: &Project) -> Option<Key> {
    let npcs = project.tables.get("npcs")?;
    let drop_records = project.attached.get("drops")?;
    for key in npcs.keys() {
        let has_drops = drop_records
            .get(key)
            .and_then(|records| records.first())
            .and_then(|record| record.get("drops"))
            .is_some_and(|value| matches!(value, Value::List(rows) if !rows.is_empty()));
        if has_drops {
            return Some(key.clone());
        }
    }
    None
}

#[test]
fn record_editor_edits_npc_undo_redo_save_and_snapshot() {
    let _guard = lock();
    let Some(server) = eostudio_testdata::server() else {
        eprintln!(
            "skipping record_editor_edits_npc_undo_redo_save_and_snapshot: test data is missing"
        );
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!(
            "skipping record_editor_edits_npc_undo_redo_save_and_snapshot: test data is missing"
        );
        return;
    };
    let temp = TempDir::new("record-editor");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let initial_project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let before = tree_contents(&project_dir);
    let npc_key = npc_with_drops(&initial_project).expect("a test NPC with drops");
    let target = RecordRef::new("npcs", npc_key.clone());
    let hp_path = FieldPath::new("hp");
    let drop_path = FieldPath::new("drops[0].drops[0].min_amount");
    let hp_old = match edit::value_at(&initial_project, &target, &hp_path).unwrap() {
        Value::Int(number) => number,
        other => panic!("hp is an int: {other:?}"),
    };
    let min_old = match edit::value_at(&initial_project, &target, &drop_path).unwrap() {
        Value::Int(number) => number,
        other => panic!("min_amount is an int: {other:?}"),
    };
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    assert!(
        h.wait_for_message(Duration::from_secs(30)),
        "project load did not deliver a message"
    );
    let dock = h.app().dock;
    let form = h.app().form;
    let status = h.app().status;
    let doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: npc_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));

    let (doc_id, hp_spin, drops_grid, scroll) = {
        let app = h.app();
        let document = app
            .documents
            .iter()
            .find(|d| d.key == doc)
            .expect("NPC document");
        let editor = document.editor.as_ref().expect("record editor");
        let hp_spin = match editor.fields.get(&hp_path) {
            Some(FieldBinding::IntSpin { widget }) => *widget,
            other => panic!("hp spin binding: {other:?}"),
        };
        let drops_grid = editor
            .grids
            .get(&FieldPath::new("drops[0].drops"))
            .expect("drops grid")
            .grid;
        (doc.panel_id(), hp_spin, drops_grid, editor.scroll)
    };
    assert_eq!(h.ui()[dock].is_panel_dirty(&doc_id), Some(false));
    assert_eq!(h.ui()[dock].active_document_id(), Some(doc_id.as_str()));

    // Invalid grid input is refused with a readable reason and the cell reverts.
    h.ui()[drops_grid].select(Some((0, 1)));
    h.focus_widget(drops_grid);
    h.press_key(InputKey::Enter, Modifiers::NONE);
    h.type_text("abc");
    h.press_key(InputKey::Enter, Modifiers::NONE);
    assert_eq!(h.ui()[drops_grid].cell(0, 1), min_old.to_string());
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(
            edit::value_at(&open.project, &target, &drop_path).unwrap(),
            Value::Int(min_old)
        );
    }
    let message = h.ui()[status].text(0).unwrap_or("").to_owned();
    assert!(
        message.contains("Invalid value") && message.contains("whole number"),
        "status reason: {message}"
    );
    assert_eq!(h.ui()[dock].is_panel_dirty(&doc_id), Some(false));

    // Change the NPC's hp through its spin field (Up/Down steps by one).
    let hp_new = if hp_old < 16_194_276 {
        hp_old + 1
    } else {
        hp_old - 1
    };
    let step_key = if hp_new > hp_old {
        InputKey::Up
    } else {
        InputKey::Down
    };
    h.focus_widget(hp_spin);
    h.press_key(step_key, Modifiers::NONE);
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(
            edit::value_at(&open.project, &target, &hp_path).unwrap(),
            Value::Int(hp_new)
        );
    }

    // Change the drop's minimum amount through the grid cell editor.
    h.ui()[drops_grid].select(Some((0, 1)));
    h.focus_widget(drops_grid);
    h.press_key(InputKey::Enter, Modifiers::NONE);
    h.type_text("7");
    h.press_key(InputKey::Enter, Modifiers::NONE);
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(
            edit::value_at(&open.project, &target, &drop_path).unwrap(),
            Value::Int(7)
        );
    }
    assert_eq!(h.ui()[drops_grid].cell(0, 1), "7");
    assert_eq!(h.ui()[dock].is_panel_dirty(&doc_id), Some(true));
    let caption = h.ui().form_caption(form).expect("caption").to_owned();
    assert!(caption.ends_with(" *"), "dirty caption: {caption}");

    // Keyboard undo/redo while the grid has focus acts on the active document.
    h.focus_widget(drops_grid);
    h.press_key(InputKey::Char('z'), Modifiers::CTRL);
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(
            edit::value_at(&open.project, &target, &hp_path).unwrap(),
            Value::Int(hp_new)
        );
        assert_eq!(
            edit::value_at(&open.project, &target, &drop_path).unwrap(),
            Value::Int(min_old)
        );
    }
    h.press_key(InputKey::Char('y'), Modifiers::CTRL);
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(
            edit::value_at(&open.project, &target, &drop_path).unwrap(),
            Value::Int(7)
        );
    }

    // Edit > Undo twice returns to the save point and clears the tab marker.
    h.send(Msg::Menu(MenuMsg::Undo));
    h.send(Msg::Menu(MenuMsg::Undo));
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(
            edit::value_at(&open.project, &target, &hp_path).unwrap(),
            Value::Int(hp_old)
        );
        assert_eq!(
            edit::value_at(&open.project, &target, &drop_path).unwrap(),
            Value::Int(min_old)
        );
    }
    assert_eq!(h.ui()[dock].is_panel_dirty(&doc_id), Some(false));

    h.send(Msg::Menu(MenuMsg::Redo));
    h.send(Msg::Menu(MenuMsg::Redo));
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(
            edit::value_at(&open.project, &target, &hp_path).unwrap(),
            Value::Int(hp_new)
        );
        assert_eq!(
            edit::value_at(&open.project, &target, &drop_path).unwrap(),
            Value::Int(7)
        );
    }
    assert_eq!(h.ui()[dock].is_panel_dirty(&doc_id), Some(true));

    // Snapshot the open NPC editor, also saving it to the requested scratch path.
    h.ui()[scroll].scroll_to(Point::new(0, 0));
    let image = h.render();
    let scratch = Path::new("/tmp/claude-1000/s/063824200243/scratchpad");
    fs::create_dir_all(scratch).expect("create scratch directory");
    image
        .save_png(&scratch.join("a4-npc.png"))
        .expect("save NPC editor snapshot");

    // Ctrl+S saves only the changed NPC file.
    h.focus_widget(drops_grid);
    h.press_key(InputKey::Char('s'), Modifiers::CTRL);
    {
        let open = h.app().open.as_ref().unwrap();
        assert!(!open.project.is_dirty(), "save clears project dirtiness");
    }
    assert_eq!(h.ui()[dock].is_panel_dirty(&doc_id), Some(false));
    let caption = h.ui().form_caption(form).expect("caption").to_owned();
    assert!(!caption.ends_with(" *"), "clean caption: {caption}");

    let after = tree_contents(&project_dir);
    let mut paths: Vec<&String> = before.keys().chain(after.keys()).collect();
    paths.sort();
    paths.dedup();
    let changed: Vec<String> = paths
        .into_iter()
        .filter(|path| before.get(*path) != after.get(*path))
        .cloned()
        .collect();
    assert_eq!(changed, vec![format!("npcs/{npc_key}.toml")]);

    // The saved file matches the canonical serialisation of the edited record.
    let mut expected = initial_project.clone();
    let mut refs = RefIndex::build(&expected);
    for (path, new) in [
        (hp_path.clone(), Value::Int(hp_new)),
        (drop_path.clone(), Value::Int(7)),
    ] {
        let old = edit::value_at(&expected, &target, &path).unwrap();
        let command = Command::SetValue {
            target: target.clone(),
            path,
            old,
            new,
        };
        command.validate(&expected).unwrap();
        command.apply(&mut expected, &mut refs).unwrap();
    }
    let schema = expected.schema("npcs").unwrap();
    let record = expected.tables["npcs"].get(&npc_key).unwrap();
    let attached_schemas: Vec<Schema> = expected
        .attached_schemas("npcs")
        .into_iter()
        .cloned()
        .collect();
    let attached_lists: Vec<(&Schema, &[Record])> = attached_schemas
        .iter()
        .map(|schema| {
            let records = expected
                .attached
                .get(&schema.table)
                .and_then(|owners| owners.get(&npc_key))
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            (schema, records)
        })
        .collect();
    let expected_text = record_to_toml(schema, record, &attached_lists);
    let actual_text = fs::read_to_string(project_dir.join(format!("npcs/{npc_key}.toml")))
        .expect("read NPC file");
    assert_eq!(actual_text, expected_text);

    // Opening an item editor is fast (release budget: under 100 ms).
    let item_key = initial_project
        .tables
        .get("items")
        .and_then(|items| items.keys().next())
        .expect("an item record")
        .clone();
    let start = Instant::now();
    h.send(Msg::Document(DocumentMsg::Open(DocKey::Record {
        table: "items".to_owned(),
        key: item_key,
    })));
    let elapsed = start.elapsed();
    eprintln!(
        "opening item editor took {} us ({} build)",
        elapsed.as_micros(),
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        }
    );
    if !cfg!(debug_assertions) {
        assert!(
            elapsed < Duration::from_millis(100),
            "opening an item editor took {elapsed:?}, over the 100 ms release budget"
        );
    }
}
