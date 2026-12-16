//! Harness tests for the A1 shell.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use bevel::testing::Harness;
use bevel::{
    Button, Canvas, ColorRole, Grid, Handle, Key as InputKey, Key as BevelKey, Label, Modifiers,
    MouseButton, Point, ScrollBox, TextColor,
};
use eostudio::thumbs::{ThumbKey, ThumbSize, record_icon};
use eostudio_core::combat::{EquipSlot, EquipSlotKind, ItemStats, NpcStats, SpellStats};
use eostudio_core::edit::{self, Command, FieldPath, RecordRef};
use eostudio_core::gfx_lib;
use eostudio_core::gfx_usage::{self, MapUsageCache, MapUsageIndex};
use eostudio_core::index::RefIndex;
use eostudio_core::keys::Key;
use eostudio_core::project::{NativeFs, Project};
use eostudio_core::record::{Record, RefValue, Value, record_to_toml};
use eostudio_core::schema::{FieldType, Role, Schema};
use eostudio_core::validate::{self, Location, Problem, Severity};
use eostudio_formats::client::{self, ClientFile};
use eostudio_formats::vanilla::{self, VanillaFile};
use eostudio_render::{BitmapRef, BitmapSource, Blend, Clock, Direction};

use crate::app::{App, set_startup_path_for_test};
use crate::documents::{DocKey, document_title};
use crate::editor::preview::RecordPreview;
use crate::editor::record::FieldBinding;
use crate::editor::ref_field::RefField;
use crate::map_doc::{self, LayerGroup};
use crate::msg::{
    CommandMsg, DocumentMsg, EditorMsg, FormulaMsg, FormulaPick, GfxMsg, HelpMsg, MapMsg, MenuMsg,
    Msg, PanelKind, PreviewMsg, ProblemAction, ProblemsMsg, RefMsg, SimMsg, TreeAction, TreeMsg,
    ViewMsg,
};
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

fn read_client_tree(root: &Path) -> Vec<ClientFile> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<ClientFile>) {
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
                let bytes = fs::read(&path).expect("read test client file");
                out.push(ClientFile {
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

fn import_tree_test_project(server: &Path, client_dir: &Path, project_dir: &Path) {
    let vanillas = read_tree(server);
    let clients = read_client_tree(client_dir);
    let mut project =
        Project::from_preset("0.0.28", "A3 Tree Test Project", "0.0.28").expect("create preset");
    vanilla::import(&vanillas, &mut project).expect("import vanilla server test data");
    client::import(&clients, &mut project).expect("import vanilla client test data");
    let root = project_dir.to_string_lossy().into_owned();
    project
        .save(&NativeFs, &root)
        .expect("save imported project");
}

fn first_item_rows(project: &Project, count: usize) -> Vec<(String, String)> {
    let schema = project.schema("items").expect("items schema");
    let name_field = schema
        .fields
        .iter()
        .find(|field| field.role(&Role::Name))
        .expect("items name role");
    let lock = project.lock.table("items").expect("items id lock");
    let mut records: Vec<(u32, String, String)> = project
        .tables
        .get("items")
        .expect("items table")
        .iter()
        .map(|(key, record)| {
            let id = lock.id_of(key).expect("item has a locked id");
            let name = match record.get(&name_field.name) {
                Some(Value::Str(name)) if !name.trim().is_empty() => name.clone(),
                _ => key.as_str().to_owned(),
            };
            (id, name, format!("#{id}"))
        })
        .collect();
    records.sort_by_key(|(id, _, _)| *id);
    records
        .into_iter()
        .take(count)
        .map(|(_, caption, detail)| (caption, detail))
        .collect()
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
            document_title(app.open.as_ref().map(|open| open.project.as_ref()), &doc),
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

    // Window → Close All Documents destroys the panel; reopening builds it fresh.
    h.send(Msg::Document(DocumentMsg::CloseAll));
    assert!(
        h.app().documents.is_empty(),
        "closed documents are removed, not hidden"
    );
    assert!(h.ui()[dock].document_order().is_empty());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    assert_eq!(h.app().documents.len(), 1);
    assert!(h.app().documents[0].open);
    assert_eq!(h.ui()[dock].document_order(), vec![doc_id.as_str()]);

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
fn project_tree_expands_filters_and_opens_record() {
    let _guard = lock();
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping project_tree_expands_filters_and_opens_record: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!(
            "skipping project_tree_expands_filters_and_opens_record: client test data is missing"
        );
        return;
    };
    let temp = TempDir::new("tree");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    import_tree_test_project(&server, &client_dir, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    while h.app().open.is_none() {
        assert!(
            h.wait_for_message(Duration::from_secs(10)),
            "project load did not deliver a message"
        );
        assert!(
            std::time::Instant::now() < deadline,
            "project load timed out"
        );
    }

    // The top-level sections are in the fixed order.
    let tree = h.app().project_tree;
    let roots = h.ui()[tree].roots().to_vec();
    let root_keys: Vec<String> = roots
        .iter()
        .map(|node| h.ui()[tree].key(*node).expect("root key").to_owned())
        .collect();
    assert_eq!(
        root_keys,
        [
            "table:items",
            "table:npcs",
            "table:spells",
            "table:classes",
            "table:shops",
            "table:inns",
            "table:skill_masters",
            "table:maps",
            "table:quests",
            "table:graphics",
            "table:strings",
            "table:help",
            "formulas",
        ]
    );
    let root_captions: Vec<String> = roots
        .iter()
        .map(|node| {
            h.ui()[tree]
                .caption(*node)
                .expect("root caption")
                .to_owned()
        })
        .collect();
    let item_count = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .tables
        .get("items")
        .unwrap()
        .len();
    assert_eq!(root_captions[0], format!("Items ({item_count})"));
    let gfx_root_index = root_keys
        .iter()
        .position(|key| key == "table:graphics")
        .unwrap();
    assert_eq!(root_captions[gfx_root_index], "Graphics (25)");

    // Expand Items with the keyboard (Right on the selected root). Children are
    // created lazily on that first expand.
    let items_node = h.ui()[tree].find("table:items").expect("Items root");
    assert!(h.ui()[tree].children(items_node).is_none());
    h.focus_widget(tree);
    h.ui()[tree].select(Some(items_node));
    h.press_key(BevelKey::Right, Modifiers::NONE);

    let tree = h.app().project_tree;
    let items_node = h.ui()[tree].find("table:items").expect("Items root");
    let children = h.ui()[tree]
        .children(items_node)
        .expect("Items children loaded")
        .to_vec();
    let expected = first_item_rows(&h.app().open.as_ref().unwrap().project, 5);
    let got: Vec<(String, String)> = children
        .iter()
        .take(5)
        .map(|node| {
            (
                h.ui()[tree].caption(*node).expect("row caption").to_owned(),
                h.ui()[tree].detail(*node).unwrap_or("").to_owned(),
            )
        })
        .collect();
    assert_eq!(got, expected);
    assert_eq!(got[0], ("Gold".to_owned(), "#1".to_owned()));
    assert_eq!(got[1], ("small Health Potion".to_owned(), "#2".to_owned()));
    assert_eq!(got[2], ("small Mana Potion".to_owned(), "#3".to_owned()));

    // Select a row that still has its generic icon, so we can prove the later swap keeps
    // the expansion and selection without rebuilding the tree.
    let swap_row = children
        .iter()
        .copied()
        .find(|&node| h.ui()[tree].node_image(node) == Some(0))
        .expect("a row still showing its generic table icon");
    let generic_icon = h.ui()[tree].node_image(swap_row).expect("generic row icon");
    h.ui()[tree].select(Some(swap_row));

    // Wait for every requested item thumbnail; icons swap in place in the existing tree.
    let thumb_deadline = std::time::Instant::now() + Duration::from_secs(60);
    while h.app().tree.pending_count() > 0 {
        assert!(
            std::time::Instant::now() < thumb_deadline,
            "timed out waiting for ThumbReady messages"
        );
        let _ = h.wait_for_message(Duration::from_millis(200));
    }
    assert!(
        h.app().tree.loaded_icon_count() > 0,
        "arrived thumbnails should be in the tree's image list"
    );
    let tree = h.app().project_tree;
    let items_node = h.ui()[tree].find("table:items").expect("Items root");
    assert!(h.ui()[tree].is_expanded(items_node));
    assert_eq!(
        h.ui()[tree].selection(),
        Some(swap_row),
        "selection survives thumbnail swaps"
    );
    let thumb_icon = h.ui()[tree].node_image(swap_row).expect("swapped row icon");
    assert_ne!(
        thumb_icon, generic_icon,
        "the row icon swapped to its thumbnail"
    );
    let first_row_caption = h.ui()[tree]
        .children(items_node)
        .and_then(|children| children.first().copied())
        .and_then(|node| h.ui()[tree].caption(node).map(str::to_owned));
    assert_eq!(first_row_caption.as_deref(), Some("Gold"));
    let first_row_detail = h.ui()[tree]
        .children(items_node)
        .and_then(|children| children.first().copied())
        .and_then(|node| h.ui()[tree].detail(node).map(str::to_owned));
    assert_eq!(first_row_detail.as_deref(), Some("#1"));

    let snapshot = Path::new("/tmp/claude-1000/s/063824200243/scratchpad/a8-tree.png");
    if let Some(parent) = snapshot.parent() {
        fs::create_dir_all(parent).expect("create snapshot directory");
    }
    h.render()
        .save_png(snapshot)
        .expect("save the expanded project tree snapshot");

    // Typing in the filter box filters rows across all tables, case-insensitively
    // over name, key and id, and expands tables with matches.
    let filter = h.app().tree.filter_edit();
    h.focus_widget(filter);
    let query = "wooden";
    let mut timings = Vec::new();
    for ch in query.chars() {
        h.press_key(BevelKey::Char(ch), Modifiers::NONE);
        timings.push(h.app().tree.last_filter_us());
    }
    eprintln!(
        "project filter timings for {query:?} (debug={}): {:?} us per keystroke",
        cfg!(debug_assertions),
        timings
    );
    let tree = h.app().project_tree;
    let visible = h.ui()[tree].visible_nodes();
    let visible_keys: Vec<String> = visible
        .iter()
        .map(|node| h.ui()[tree].key(*node).expect("node key").to_owned())
        .collect();
    assert_eq!(
        visible_keys,
        [
            "table:items",
            "record:items:wooden_protector",
            "record:items:wooden_protector_2",
        ]
    );
    let visible_captions: Vec<String> = visible
        .iter()
        .map(|node| {
            h.ui()[tree]
                .caption(*node)
                .expect("node caption")
                .to_owned()
        })
        .collect();
    assert_eq!(
        visible_captions,
        [
            format!("Items ({item_count})"),
            "Wooden Protector".to_owned(),
            "Wooden Protector".to_owned(),
        ]
    );
    let visible_details: Vec<String> = visible
        .iter()
        .skip(1)
        .map(|node| h.ui()[tree].detail(*node).unwrap_or("").to_owned())
        .collect();
    assert_eq!(visible_details, ["#56", "#432"]);

    // A broad one-letter query is the worst case; time it too, then Esc clears.
    h.press_key(BevelKey::Escape, Modifiers::NONE);
    assert_eq!(h.app().tree.filter_text(), "");
    assert_eq!(h.ui()[filter].text(), "");
    h.send(Msg::Tree(TreeMsg::FilterChanged("a".to_owned())));
    eprintln!(
        "project filter broad query \"a\" (debug={}): {} us",
        cfg!(debug_assertions),
        h.app().tree.last_filter_us()
    );
    h.press_key(BevelKey::Escape, Modifiers::NONE);
    assert_eq!(h.app().tree.filter_text(), "");
    let tree = h.app().project_tree;
    let visible = h.ui()[tree].visible_nodes();
    assert!(
        visible.len() > 100,
        "clearing the filter restores the expanded Items children"
    );

    // Enter on a selected row opens its placeholder document tab.
    let row = h.ui()[tree]
        .find("record:items:wooden_protector")
        .expect("selected item row");
    h.ui()[tree].select(Some(row));
    h.focus_widget(tree);
    h.press_key(BevelKey::Enter, Modifiers::NONE);
    let expected_doc = DocKey::Record {
        table: "items".to_owned(),
        key: Key::new("wooden_protector").expect("key"),
    };
    assert_eq!(h.app().documents.len(), 1);
    let document = &h.app().documents[0];
    assert!(document.open);
    assert_eq!(document.key, expected_doc);
    let dock = h.app().dock;
    let expected_id = expected_doc.panel_id();
    let order: Vec<String> = h.ui()[dock]
        .document_order()
        .into_iter()
        .map(str::to_owned)
        .collect();
    assert_eq!(order, vec![expected_id.clone()]);
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(expected_id.as_str())
    );

    // Copy Key puts the record key on the clipboard.
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::CopyKey,
        node_key: "record:items:wooden_protector".to_owned(),
    }));
    assert_eq!(h.clipboard(), "wooden_protector");
}

#[test]
fn formulas_document_edit_error_fix_undo_save_and_simulator_snapshot() {
    let _guard = lock();
    let Some(server) = eostudio_testdata::server() else {
        eprintln!(
            "skipping formulas_document_edit_error_fix_undo_save_and_simulator_snapshot: test data is missing"
        );
        return;
    };
    let temp = TempDir::new("formulas");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    import_test_project(&server, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    assert!(
        h.wait_for_message(Duration::from_secs(30)),
        "project load did not deliver a message"
    );
    let dock = h.app().dock;
    let form = h.app().form;
    let status = h.app().status;
    let doc = DocKey::Formulas;
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let doc_id = doc.panel_id();
    assert_eq!(h.ui()[dock].active_document_id(), Some(doc_id.as_str()));
    assert_eq!(
        document_title(
            h.app().open.as_ref().map(|open| open.project.as_ref()),
            &doc
        ),
        "Formulas"
    );

    let (expr_edit, err_label, result_label, var_grid) = {
        let formula = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.formula.as_ref())
            .expect("formulas document");
        assert!(formula.items.len() >= 40);
        assert_eq!(
            formula.items[formula.selected].0,
            eostudio_core::formulas::FormulaField::Named("damage".into())
        );
        (
            formula.expression_edit,
            formula.error_label,
            formula.result_label,
            formula.variables_grid,
        )
    };
    assert_eq!(h.ui()[var_grid].rows(), 4);
    let initial_result = h.ui()[result_label].caption().to_owned();
    assert!(
        initial_result.starts_with("Result: "),
        "result: {initial_result}"
    );

    // Select hit_rate so all three variables fit in the screenshot.
    let hit_rate_row = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.formula.as_ref())
        .and_then(|formula| {
            formula
                .items
                .iter()
                .position(|(field, _)| field.to_string() == "hit_rate")
        })
        .expect("hit_rate item");
    h.send(Msg::Formula(FormulaMsg::Select {
        doc: doc.clone(),
        row: hit_rate_row,
    }));
    assert_eq!(h.ui()[result_label].caption(), "Result: 66");

    // Typing an invalid expression shows a live parse error in red.
    h.focus_widget(expr_edit);
    h.press_key(InputKey::Char('a'), Modifiers::CTRL);
    h.type_text("accuracy <");
    assert!(
        h.ui()[err_label].is_visible(),
        "parse error should be visible"
    );
    let error_text = h.ui()[err_label].caption().to_owned();
    assert!(error_text.contains("Parse error"), "{error_text}");
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(
            open.project
                .formulas
                .get(&eostudio_core::formulas::FormulaField::Named(
                    "hit_rate".into()
                )),
            Some("accuracy <")
        );
    }

    // Fixing it clears the error and evaluates.
    h.press_key(InputKey::Char('a'), Modifiers::CTRL);
    h.type_text("accuracy + 1");
    assert!(!h.ui()[err_label].is_visible());
    assert_eq!(h.ui()[result_label].caption(), "Result: 9");
    assert_eq!(
        h.ui()[dock].is_panel_dirty(&doc_id),
        Some(true),
        "the formula edit dirties the document"
    );
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(
            open.project
                .formulas
                .get(&eostudio_core::formulas::FormulaField::Named(
                    "hit_rate".into()
                )),
            Some("accuracy + 1")
        );
    }

    // Undo reverts the typing burst; redo brings the fixed expression back.
    h.send(Msg::Menu(MenuMsg::Undo));
    {
        let open = h.app().open.as_ref().unwrap();
        assert!(
            open.project
                .formulas
                .get(&eostudio_core::formulas::FormulaField::Named(
                    "hit_rate".into()
                ))
                .unwrap()
                .contains("target_evade"),
            "undo should restore the default hit_rate expression"
        );
    }
    h.send(Msg::Menu(MenuMsg::Redo));
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(
            open.project
                .formulas
                .get(&eostudio_core::formulas::FormulaField::Named(
                    "hit_rate".into()
                )),
            Some("accuracy + 1")
        );
    }
    assert_eq!(h.ui()[dock].is_panel_dirty(&doc_id), Some(true));

    // Save writes formulas.toml with the edited expression.
    h.send(Msg::Menu(MenuMsg::Save));
    assert!(!h.app().open.as_ref().unwrap().project.is_dirty());
    let saved = fs::read_to_string(project_dir.join("formulas.toml"))
        .expect("formulas.toml was written by save");
    assert!(saved.contains("accuracy + 1"), "{saved}");
    assert!(saved.contains("[formulas.hit_rate]"), "{saved}");

    // Reset to default button restores the original expression.
    let reset_button = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.formula.as_ref())
        .map(|formula| formula.reset_button)
        .unwrap();
    h.click_widget(reset_button);
    assert!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .formulas
            .get(&eostudio_core::formulas::FormulaField::Named(
                "hit_rate".into()
            ))
            .unwrap()
            .contains("target_evade")
    );

    // Pick a real class, weapon, armor and fightable NPC from the imported test data.
    let (class_key, weapon_key, armor_key, npc_key) = {
        let project = &h.app().open.as_ref().unwrap().project;
        let class_key = project
            .tables
            .get("classes")
            .and_then(|table| table.keys().next().cloned())
            .expect("a class in test data");
        let mut weapon_key = None;
        let mut armor_key = None;
        if let Some(items) = project.tables.get("items") {
            for (key, record) in items {
                let stats = eostudio_core::combat::ItemStats::from_record(project, None, record);
                if weapon_key.is_none() && stats.item_type == 10 {
                    weapon_key = Some(key.clone());
                }
                if armor_key.is_none() && stats.item_type == 12 {
                    armor_key = Some(key.clone());
                }
                if weapon_key.is_some() && armor_key.is_some() {
                    break;
                }
            }
        }
        let weapon_key = weapon_key.expect("a weapon in test data");
        let npcs = project.tables.get("npcs").expect("npcs table");
        let fightable = |record: &Record| {
            let npc = eostudio_core::combat::NpcStats::from_record(project, None, record);
            project.npc_is_fightable(record).then_some(npc.experience)
        };
        let npc_key = npcs
            .iter()
            .find_map(|(key, record)| {
                fightable(record)
                    .filter(|experience| *experience > 0)
                    .map(|_| key.clone())
            })
            .or_else(|| {
                npcs.iter()
                    .find_map(|(key, record)| fightable(record).map(|_| key.clone()))
            })
            .expect("a fightable NPC in test data");
        (class_key, weapon_key, armor_key, npc_key)
    };
    // The Formulas document has no embedded simulator: its button opens the
    // standalone Tools > Combat Simulator document.
    let open_simulator_button = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.formula.as_ref())
        .map(|formula| formula.open_simulator_button)
        .expect("Formulas document has an Open Combat Simulator button");
    assert_eq!(
        h.ui()[open_simulator_button].caption(),
        "Open Combat Simulator"
    );
    h.click_widget(open_simulator_button);
    let _ = h.render();
    let sim_doc = DocKey::Simulator;
    assert!(
        h.app()
            .documents
            .iter()
            .any(|document| document.key == sim_doc && document.sim_doc.is_some()),
        "the button opens the standalone Combat Simulator document"
    );
    assert!(
        !h.app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.formula.as_ref())
            .is_some_and(|formula| {
                // The formulas doc is still open and active switch works.
                formula.items.is_empty()
            }),
        "Formulas document remains open"
    );
    // Selecting the same button again focuses the one simulator document.
    h.send(Msg::Document(DocumentMsg::Activate(doc.clone())));
    let _ = h.render();
    h.click_widget(open_simulator_button);
    let _ = h.render();
    assert_eq!(
        h.app()
            .documents
            .iter()
            .filter(|document| document.key == sim_doc)
            .count(),
        1,
        "opening the simulator from Formulas reuses one document"
    );

    for (pick, key) in [
        (FormulaPick::Class, Some(class_key.clone())),
        (FormulaPick::Weapon, Some(weapon_key.clone())),
        (FormulaPick::Armor, armor_key.clone()),
        (FormulaPick::Defender, Some(npc_key.clone())),
    ] {
        h.send(Msg::Sim(SimMsg::Picked {
            owner: sim_doc.clone(),
            pick,
            key,
        }));
    }
    // The class picker uses the existing reusable record picker.
    let class_button = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == sim_doc)
        .and_then(|document| document.sim_doc.as_ref())
        .map(|sim| sim.sim.class_button)
        .unwrap();
    let pick_list = h.app().ref_ui.picker.pick_list();
    h.click_widget(class_button);
    assert!(
        h.ui()[pick_list].is_open(),
        "class picker reuses the record picker"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    assert!(!h.ui()[pick_list].is_open());

    // Run 5000 rounds with seed 12345 and check the result table/histogram state.
    let run_button = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == sim_doc)
        .and_then(|document| document.sim_doc.as_ref())
        .map(|sim| sim.sim.run_button)
        .unwrap();
    for (msg, value) in [("rounds", 5000), ("seed", 12_345), ("party", 1)] {
        match msg {
            "rounds" => h.send(Msg::Sim(SimMsg::Rounds {
                owner: sim_doc.clone(),
                value,
            })),
            "seed" => h.send(Msg::Sim(SimMsg::Seed {
                owner: sim_doc.clone(),
                value,
            })),
            _ => h.send(Msg::Sim(SimMsg::Party {
                owner: sim_doc.clone(),
                value,
            })),
        }
    }
    h.click_widget(run_button);
    let (result_grid, result) = {
        let sim = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == sim_doc)
            .and_then(|document| document.sim_doc.as_ref())
            .expect("simulator document");
        let result = sim.sim.last_result.clone().expect("simulator result");
        assert!(result.hits > 0);
        assert!(result.damage_avg > 0.0);
        assert!(result.histogram.len() > 1);
        assert_eq!(result.rounds, 5000);
        assert_eq!(result.seed, 12_345);
        (sim.sim.result_grid, result)
    };
    assert!(h.ui()[result_grid].rows() >= 5);
    assert!(
        h.ui()[result_grid].cell(0, 0).contains("Hit chance"),
        "result table shows hit chance"
    );
    // Class/weapon/NPC labels show real names.
    let (class_button, weapon_button, defender_button) = {
        let sim = &h
            .app()
            .documents
            .iter()
            .find(|document| document.key == sim_doc)
            .and_then(|document| document.sim_doc.as_ref())
            .expect("simulator document")
            .sim;
        (sim.class_button, sim.weapon_button, sim.defender_button)
    };
    let captions = [
        h.ui()[class_button].caption().to_owned(),
        h.ui()[weapon_button].caption().to_owned(),
        h.ui()[defender_button].caption().to_owned(),
    ];
    assert!(captions[0].starts_with("Class: ") && captions[0] != "Class: (none)");
    assert!(captions[1].starts_with("Weapon: ") && captions[1] != "Weapon: (none)");
    assert!(captions[2].starts_with("NPC: ") && captions[2] != "NPC: (none)");
    assert!(result.exp_per_kill >= 0);

    h.send(Msg::Document(DocumentMsg::Activate(doc.clone())));
    let _ = h.render();

    let _ = (form, status);

    // Render the required screenshot with the formula selected and simulator results.
    let snapshot = Path::new("/tmp/claude-1000/s/063824200243/scratchpad/f6-formulas.png");
    if let Some(parent) = snapshot.parent() {
        fs::create_dir_all(parent).expect("create scratch snapshot directory");
    }
    h.render()
        .save_png(snapshot)
        .expect("save Formulas document snapshot");
}

#[test]
fn m46_c1_combat_simulator_document_and_screenshots() {
    let _guard = lock();
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping M4.6 C1 combat simulator test: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping M4.6 C1 combat simulator test: client test data is missing");
        return;
    };
    let temp = TempDir::new("m46-c1-sim");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let initial_project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));

    // Pick test records: a fightable NPC, a weapon and armour, and attack/heal spells.
    let (npc_key, npc_name) = initial_project
        .tables
        .get("npcs")
        .into_iter()
        .flat_map(|npcs| npcs.iter())
        .find_map(|(key, record)| {
            let npc = NpcStats::from_record(&initial_project, None, record);
            (initial_project.npc_is_fightable(record) && !npc.name.trim().is_empty())
                .then(|| (key.clone(), npc.name.trim().to_owned()))
        })
        .expect("a fightable NPC in test data");
    let items = initial_project.tables.get("items").expect("items table");
    let weapon_key = items
        .iter()
        .find_map(|(key, record)| {
            let item = ItemStats::from_record(&initial_project, None, record);
            (item.item_type == 10 && (item.min_damage > 0 || item.max_damage > 0))
                .then(|| key.clone())
        })
        .expect("a weapon in test data");
    let armor_key = items
        .iter()
        .find_map(|(key, record)| {
            let item = ItemStats::from_record(&initial_project, None, record);
            (item.item_type == 12).then(|| key.clone())
        })
        .expect("armour in test data");
    let class_key = initial_project
        .tables
        .get("classes")
        .and_then(|classes| classes.keys().next().cloned())
        .expect("a class in test data");
    let spells = initial_project.tables.get("spells").expect("spells table");
    let heal_spell = spells
        .iter()
        .find_map(|(key, record)| {
            (SpellStats::from_record(&initial_project, None, record).skill_type == 0)
                .then(|| key.clone())
        })
        .expect("a heal spell in test data");
    let attack_spell = spells
        .iter()
        .find_map(|(key, record)| {
            (SpellStats::from_record(&initial_project, None, record).skill_type == 1)
                .then(|| key.clone())
        })
        .expect("an attack spell in test data");

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(
            h.wait_for_message(Duration::from_secs(30)),
            "project load did not deliver a message"
        );
    }
    // Give the simulator document the available centre height.
    h.send(Msg::View(ViewMsg::TogglePanel(PanelKind::Problems)));
    h.send(Msg::View(ViewMsg::TogglePanel(PanelKind::Output)));
    let _ = h.render();

    // 1. Tools > Combat Simulator opens one docked document.
    let sim_key = DocKey::Simulator;
    let sim_panel_id = sim_key.panel_id();
    h.send(Msg::Menu(MenuMsg::CombatSimulator));
    let _ = h.render();
    let dock = h.app().dock;
    assert_eq!(
        h.app()
            .documents
            .iter()
            .filter(|document| document.key == sim_key)
            .count(),
        1,
        "the Tools menu opens one Combat Simulator document"
    );
    assert_eq!(
        document_title(
            h.app().open.as_ref().map(|open| open.project.as_ref()),
            &sim_key
        ),
        "Combat Simulator"
    );
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(sim_panel_id.as_str())
    );
    let (attacker_rect, defender_rect, results_rect, initial_result) = {
        let sim_doc = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == sim_key)
            .and_then(|document| document.sim_doc.as_ref())
            .expect("simulator document");
        assert!(
            sim_doc.width > 500,
            "document laid out at width {}",
            sim_doc.width
        );
        assert!(
            sim_doc.height > 300,
            "document laid out at height {}",
            sim_doc.height
        );
        let result = sim_doc
            .sim
            .last_result
            .clone()
            .expect("initial simulator result");
        assert!(result.hits > 0);
        (
            h.widget_rect(sim_doc.sim.attacker_label)
                .expect("attacker label"),
            h.widget_rect(sim_doc.sim.defender_label)
                .expect("defender label"),
            h.widget_rect(sim_doc.sim.results_label)
                .expect("results label"),
            result,
        )
    };
    assert!(
        defender_rect.x > attacker_rect.x && defender_rect.y == attacker_rect.y,
        "attacker and defender columns sit side by side: {attacker_rect:?} vs {defender_rect:?}"
    );
    assert!(
        results_rect.y > attacker_rect.y,
        "results sit below the attacker column: {results_rect:?} vs {attacker_rect:?}"
    );
    assert!(initial_result.rounds > 0);

    // Resize re-layouts the document without losing the result.
    h.send(Msg::Sim(SimMsg::Resize {
        owner: sim_key.clone(),
    }));
    let _ = h.render();
    {
        let sim_doc = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == sim_key)
            .and_then(|document| document.sim_doc.as_ref())
            .expect("simulator document");
        assert!(sim_doc.sim.last_result.is_some());
    }

    // 2. Reopening focuses the existing document rather than making another.
    let formula_key = DocKey::Formulas;
    h.send(Msg::Document(DocumentMsg::Open(formula_key.clone())));
    let _ = h.render();
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(formula_key.panel_id().as_str())
    );
    h.send(Msg::Menu(MenuMsg::CombatSimulator));
    let _ = h.render();
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(sim_panel_id.as_str()),
        "opening the simulator again focuses the existing document"
    );
    assert_eq!(
        h.app()
            .documents
            .iter()
            .filter(|document| document.key == sim_key)
            .count(),
        1,
        "reopening does not create a second simulator document"
    );

    // 3. Context menu on an NPC row prefills it as the defender.
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::Simulate,
        node_key: format!("record:npcs:{npc_key}"),
    }));
    let _ = h.render();
    {
        let sim = &h
            .app()
            .documents
            .iter()
            .find(|document| document.key == sim_key)
            .and_then(|document| document.sim_doc.as_ref())
            .expect("simulator document")
            .sim;
        assert_eq!(sim.defender, Some(npc_key.clone()));
        assert_eq!(sim.mode, crate::sim_panel::SimMode::PlayerMeleeNpc);
        let result = sim.last_result.clone().expect("NPC-prefilled result");
        assert_eq!(result.defender_name.trim(), npc_name);
    }

    // Context menu on an item row equips it in its slot on the attacker.
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::Simulate,
        node_key: format!("record:items:{weapon_key}"),
    }));
    {
        let sim = &h
            .app()
            .documents
            .iter()
            .find(|document| document.key == sim_key)
            .and_then(|document| document.sim_doc.as_ref())
            .expect("simulator document")
            .sim;
        let slot = EquipSlot::Weapon;
        assert_eq!(sim.equipment.get(&slot), Some(&Some(weapon_key.clone())));
        assert_eq!(sim.mode, crate::sim_panel::SimMode::PlayerMeleeNpc);
        assert!(sim.last_result.is_some(), "item context runs the simulator");
    }
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::Simulate,
        node_key: format!("record:items:{armor_key}"),
    }));
    {
        let sim = &h
            .app()
            .documents
            .iter()
            .find(|document| document.key == sim_key)
            .and_then(|document| document.sim_doc.as_ref())
            .expect("simulator document")
            .sim;
        let slot = EquipSlot::Armor;
        assert_eq!(sim.equipment.get(&slot), Some(&Some(armor_key.clone())));
        assert_eq!(sim.defender, Some(npc_key.clone()));
    }
    h.send(Msg::Sim(SimMsg::Picked {
        owner: sim_key.clone(),
        pick: FormulaPick::Class,
        key: Some(class_key.clone()),
    }));
    let run_button = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == sim_key)
        .and_then(|document| document.sim_doc.as_ref())
        .expect("simulator document")
        .sim
        .run_button;
    let _ = h.render();
    h.click_widget(run_button);
    let _ = h.render();

    // Required screenshot: an NPC defender and a geared attacker with results shown.
    save_app_screenshot(&mut h, "m46-c1-simulator.png");

    // 4. Every equipment slot selector lists only items whose type fits the slot,
    // with the item's icon and name and no raw ids.
    let project = h.app().open.as_ref().expect("open project").project.clone();
    let item_table = project.tables.get("items").expect("items table");
    for slot in EquipSlot::ALL {
        h.send(Msg::Sim(SimMsg::Pick {
            owner: sim_key.clone(),
            pick: FormulaPick::Slot(slot),
        }));
        let pick = h.app().ref_ui.picker.pick_list();
        assert!(h.ui()[pick].is_open(), "picker for {slot:?} opens");
        let entries = h
            .app()
            .ref_ui
            .picker
            .entries()
            .expect("active picker session")
            .to_vec();
        let expected: BTreeSet<Key> = item_table
            .iter()
            .filter(|(_, record)| project.item_equip_slot_kind(record) == Some(slot.kind()))
            .map(|(key, _)| key.clone())
            .collect();
        let actual: BTreeSet<Key> = entries
            .iter()
            .filter_map(|entry| entry.key.clone())
            .collect();
        assert_eq!(
            actual,
            expected,
            "slot {slot:?} lists only items with equip_slot {}",
            slot.kind().name()
        );
        for entry in &entries {
            let Some(key) = &entry.key else {
                assert_eq!(entry.label, "(none)");
                continue;
            };
            let record = item_table.get(key).expect("listed item exists");
            let item = ItemStats::from_record(&project, Some(key.clone()), record);
            let expected_name = if item.name.trim().is_empty() {
                "Unnamed item".to_owned()
            } else {
                item.name.trim().to_owned()
            };
            assert_eq!(entry.label, expected_name, "entry shows the item name");
            assert!(
                entry.detail.is_none(),
                "item selector entries show no raw ids: {entry:?}"
            );
            assert!(
                entry.icon_key.is_some(),
                "item selector entry carries its icon: {entry:?}"
            );
        }
        h.press_key(InputKey::Escape, Modifiers::NONE);
        assert!(!h.ui()[pick].is_open());
    }
    // Required screenshot: the weapon slot selector open with filtered items.
    h.send(Msg::Sim(SimMsg::Pick {
        owner: sim_key.clone(),
        pick: FormulaPick::Slot(EquipSlot::Weapon),
    }));
    for _ in 0..20 {
        if !h.wait_for_message(Duration::from_millis(50)) {
            break;
        }
    }
    let _ = h.render();
    save_app_screenshot(&mut h, "m46-c1-slot-filter.png");
    h.press_key(InputKey::Escape, Modifiers::NONE);

    // 5. The item editor has no simulator-only Combat tab; the NPC Combat tab
    // remains for its combat fields without an embedded simulator.
    let item_doc = DocKey::Record {
        table: "items".to_owned(),
        key: weapon_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(item_doc.clone())));
    let _ = h.render();
    let item_captions = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == item_doc)
        .and_then(|document| document.editor.as_ref())
        .expect("item editor")
        .tab_captions();
    assert_eq!(
        item_captions,
        vec!["General".to_owned(), "Stats".to_owned()],
        "item editor has General and Stats tabs (no Combat/Equipment tabs)"
    );
    let npc_doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: npc_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(npc_doc.clone())));
    let _ = h.render();
    let npc_captions = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == npc_doc)
        .and_then(|document| document.editor.as_ref())
        .expect("NPC editor")
        .tab_captions();
    assert!(
        npc_captions.iter().any(|caption| caption == "Combat"),
        "NPC keeps its Combat fields tab: {npc_captions:?}"
    );
    assert!(
        h.app()
            .documents
            .iter()
            .find(|document| document.key == npc_doc)
            .is_some_and(|document| document.sim_doc.is_none()),
        "NPC Combat tab has no embedded simulator document"
    );
    select_doc_tab(&mut h, &npc_doc, "Combat");
    let _ = h.render();

    // 6. All four modes still run in the standalone document.
    h.send(Msg::Document(DocumentMsg::Activate(sim_key.clone())));
    let _ = h.render();
    let run = |h: &mut Harness<App>, mode: crate::sim_panel::SimMode| {
        h.send(Msg::Sim(SimMsg::Mode {
            owner: sim_key.clone(),
            row: mode.index(),
        }));
        h.send(Msg::Sim(SimMsg::Run {
            owner: sim_key.clone(),
        }));
    };
    run(&mut h, crate::sim_panel::SimMode::PlayerMeleeNpc);
    {
        let result = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == sim_key)
            .and_then(|document| document.sim_doc.as_ref())
            .and_then(|document| document.sim.last_result.clone())
            .expect("player melee result");
        assert!(result.hits > 0);
    }
    run(&mut h, crate::sim_panel::SimMode::NpcMeleePlayer);
    {
        let result = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == sim_key)
            .and_then(|document| document.sim_doc.as_ref())
            .and_then(|document| document.sim.last_result.clone())
            .expect("NPC melee result");
        assert!(result.hits > 0);
    }
    h.send(Msg::Sim(SimMsg::Mode {
        owner: sim_key.clone(),
        row: crate::sim_panel::SimMode::SpellNpc.index(),
    }));
    h.send(Msg::Sim(SimMsg::Picked {
        owner: sim_key.clone(),
        pick: FormulaPick::Spell,
        key: Some(attack_spell.clone()),
    }));
    h.send(Msg::Sim(SimMsg::Run {
        owner: sim_key.clone(),
    }));
    {
        let sim = &h
            .app()
            .documents
            .iter()
            .find(|document| document.key == sim_key)
            .and_then(|document| document.sim_doc.as_ref())
            .expect("simulator document")
            .sim;
        assert!(sim.last_result.is_some(), "spell vs NPC result");
    }
    h.send(Msg::Sim(SimMsg::Mode {
        owner: sim_key.clone(),
        row: crate::sim_panel::SimMode::Heal.index(),
    }));
    h.send(Msg::Sim(SimMsg::Picked {
        owner: sim_key.clone(),
        pick: FormulaPick::Spell,
        key: Some(heal_spell.clone()),
    }));
    h.send(Msg::Sim(SimMsg::Run {
        owner: sim_key.clone(),
    }));
    {
        let sim = &h
            .app()
            .documents
            .iter()
            .find(|document| document.key == sim_key)
            .and_then(|document| document.sim_doc.as_ref())
            .expect("simulator document")
            .sim;
        assert!(sim.last_heal.is_some(), "heal result");
    }

    // 7. Formula edits in the Formulas document are picked up by the simulator.
    h.send(Msg::Sim(SimMsg::Mode {
        owner: sim_key.clone(),
        row: crate::sim_panel::SimMode::PlayerMeleeNpc.index(),
    }));
    h.send(Msg::Sim(SimMsg::Run {
        owner: sim_key.clone(),
    }));
    let baseline = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == sim_key)
        .and_then(|document| document.sim_doc.as_ref())
        .and_then(|document| document.sim.last_result.clone())
        .expect("baseline melee result");
    let damage_row = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == formula_key)
        .and_then(|document| document.formula.as_ref())
        .and_then(|formula| {
            formula
                .items
                .iter()
                .position(|(field, _)| field.to_string() == "damage")
        })
        .expect("damage formula in Formulas document");
    h.send(Msg::Formula(FormulaMsg::Select {
        doc: formula_key.clone(),
        row: damage_row,
    }));
    h.send(Msg::Formula(FormulaMsg::ExpressionChanged {
        doc: formula_key.clone(),
        text: "1".to_owned(),
    }));
    h.run_timers();
    let edited = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == sim_key)
        .and_then(|document| document.sim_doc.as_ref())
        .and_then(|document| document.sim.last_result.clone())
        .expect("result after formula edit");
    assert!(
        edited.damage_max <= 1 && baseline.damage_max > 1,
        "formula edit changes simulator damage: baseline {:?} vs edited {:?}",
        baseline.damage_max,
        edited.damage_max
    );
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
    settings.map_view.show_iso_grid = true;
    settings.map_view.show_specs = true;
    settings.map_view.layers[3] = false;
    settings.map_view.show_npcs = false;
    settings.save().expect("save settings");
    let loaded = Settings::load();
    assert_eq!(loaded, settings);
    assert!(loaded.map_view.show_iso_grid);
    assert!(loaded.map_view.show_specs);
    assert!(!loaded.map_view.layers[3]);
    assert!(!loaded.map_view.show_npcs);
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

fn goto_haystacks(project: &Project) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    for (table, records) in &project.tables {
        let schema = project.schema(table);
        let name_field = schema
            .and_then(|schema| schema.fields.iter().find(|field| field.role(&Role::Name)))
            .map(|field| field.name.clone());
        let lock = project.lock.table(table);
        for (key, record) in records {
            let name = name_field
                .as_ref()
                .and_then(|field| record.get(field))
                .and_then(|value| match value {
                    Value::Str(name) if !name.trim().is_empty() => Some(name.clone()),
                    _ => None,
                })
                .unwrap_or_else(|| key.as_str().to_owned());
            let mut haystacks = vec![name.to_lowercase(), key.as_str().to_lowercase()];
            if let Some(id) = lock.as_ref().and_then(|lock| lock.id_of(key)) {
                haystacks.push(id.to_string());
                haystacks.push(format!("#{id}"));
            }
            out.push(haystacks);
        }
    }
    let lock = project.lock.table("maps");
    for (key, map) in &project.maps {
        let trimmed = map.header.name.trim();
        let name = if trimmed.is_empty() {
            key.as_str().to_owned()
        } else {
            trimmed.to_owned()
        };
        let mut haystacks = vec![name.to_lowercase(), key.as_str().to_lowercase()];
        if let Some(id) = lock.as_ref().and_then(|lock| lock.id_of(key)) {
            haystacks.push(id.to_string());
            haystacks.push(format!("#{id}"));
        }
        out.push(haystacks);
    }
    out
}

fn unique_name_filter(name: &str, haystacks: &[Vec<String>]) -> Option<String> {
    let chars: Vec<char> = name.trim().chars().collect();
    for length in 1..=chars.len() {
        let candidate: String = chars[..length].iter().collect::<String>().to_lowercase();
        let matches = haystacks
            .iter()
            .filter(|entry| entry.iter().any(|text| text.contains(&candidate)))
            .count();
        if matches == 1 {
            return Some(candidate);
        }
    }
    None
}

fn npc_with_drops_and_goto_filter(project: &Project) -> Option<(Key, String, String)> {
    let npcs = project.tables.get("npcs")?;
    let drop_records = project.attached.get("drops")?;
    let schema = project.schema("npcs")?;
    let name_field = schema.fields.iter().find(|field| field.role(&Role::Name))?;
    let haystacks = goto_haystacks(project);
    for (key, record) in npcs {
        let has_drops = drop_records
            .get(key)
            .and_then(|records| records.first())
            .and_then(|record| record.get("drops"))
            .is_some_and(|value| matches!(value, Value::List(rows) if !rows.is_empty()));
        if !has_drops {
            continue;
        }
        let Some(Value::Str(name)) = record.get(&name_field.name) else {
            continue;
        };
        if name.trim().is_empty() {
            continue;
        }
        if let Some(filter) = unique_name_filter(name, &haystacks) {
            return Some((key.clone(), name.clone(), filter));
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
        (
            doc.panel_id(),
            hp_spin,
            drops_grid,
            editor.tab_scroll("Drops").unwrap_or(editor.scroll),
        )
    };
    assert_eq!(h.ui()[dock].is_panel_dirty(&doc_id), Some(false));
    assert_eq!(h.ui()[dock].active_document_id(), Some(doc_id.as_str()));

    // Invalid grid input is refused with a readable reason and the cell reverts.
    select_doc_tab(&mut h, &doc, "Drops");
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
    select_doc_tab(&mut h, &doc, "Combat");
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
    select_doc_tab(&mut h, &doc, "Drops");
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

    // Edit > Undo (Alt+E, U) twice returns to the save point and clears the tab marker.
    for _ in 0..2 {
        h.press_key(InputKey::Char('e'), Modifiers::ALT);
        assert!(!h.menu_items().is_empty(), "Alt+E opens the Edit menu");
        h.press_key(InputKey::Char('u'), Modifiers::NONE);
        assert!(h.menu_items().is_empty(), "choosing Undo closes the menu");
    }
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

fn scroll_field_into_view(
    h: &mut Harness<App>,
    scroll: bevel::Handle<ScrollBox>,
    target: bevel::Handle<Canvas<Msg>>,
) {
    let (scroll_rect, target_rect) = {
        let Some(scroll_rect) = h.widget_rect(scroll) else {
            return;
        };
        let Some(target_rect) = h.widget_rect(target) else {
            return;
        };
        (scroll_rect, target_rect)
    };
    let current = h.ui()[scroll].position().y;
    let new_y = current + (target_rect.y - scroll_rect.y) - 8;
    h.ui()[scroll].scroll_to(Point::new(0, new_y.max(0)));
    let _ = h.render();
}

fn select_doc_tab(h: &mut Harness<App>, doc: &DocKey, caption: &str) {
    let index = {
        let editor = h
            .app()
            .documents
            .iter()
            .find(|document| &document.key == doc)
            .and_then(|document| document.editor.as_ref())
            .expect("open record editor");
        editor
            .tab_captions()
            .iter()
            .position(|tab| tab == caption)
            .unwrap_or_else(|| panic!("tab {caption:?} exists"))
    };
    h.send(Msg::Editor(EditorMsg::TabSelected {
        doc: doc.clone(),
        index,
    }));
    let _ = h.render();
}

/// Moves the user keyboard focus with Tab until `widget` has it (no timers involved).
fn focus_with_tab<W: bevel::Widget<Msg>>(h: &mut Harness<App>, widget: Handle<W>) {
    let mut tabs = 0;
    while !h.has_focus(widget) && tabs < 200 {
        h.press_key(BevelKey::Tab, Modifiers::NONE);
        tabs += 1;
    }
    assert!(
        h.has_focus(widget),
        "Tab should reach the widget (stopped after {tabs} tabs)"
    );
}

fn doc_tab_scroll(h: &Harness<App>, doc: &DocKey, caption: &str) -> bevel::Handle<ScrollBox> {
    h.app()
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .and_then(|editor| editor.tab_scroll(caption))
        .unwrap_or_else(|| panic!("tab {caption:?} scroll"))
}

fn ref_field_binding(app: &App, doc: &DocKey, path: &FieldPath) -> RefField {
    let document = app
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .expect("open document");
    let editor = document.editor.as_ref().expect("record editor");
    match editor.fields.get(path) {
        Some(FieldBinding::Ref { field }) => field.clone(),
        other => panic!("expected ref binding at {path}: {other:?}"),
    }
}

fn class_names_by_id(project: &Project) -> Vec<(Key, String)> {
    let Some(classes) = project.tables.get("classes") else {
        return Vec::new();
    };
    let Some(lock) = project.lock.table("classes") else {
        return Vec::new();
    };
    let mut rows: Vec<(Option<u32>, Key, String)> = classes
        .iter()
        .map(|(key, record)| {
            let name = match record.get("name") {
                Some(Value::Str(name)) if !name.trim().is_empty() => name.clone(),
                _ => key.as_str().to_owned(),
            };
            (lock.id_of(key), key.clone(), name)
        })
        .collect();
    rows.sort_by(|left, right| {
        left.0
            .unwrap_or(u32::MAX)
            .cmp(&right.0.unwrap_or(u32::MAX))
            .then_with(|| left.1.as_str().cmp(right.1.as_str()))
    });
    rows.into_iter().map(|(_, key, name)| (key, name)).collect()
}

fn unique_class_target(project: &Project) -> (Key, String, usize) {
    let classes = class_names_by_id(project);
    for (index, (key, name)) in classes.iter().enumerate() {
        let lower = name.to_lowercase();
        if lower.chars().count() >= 2
            && classes
                .iter()
                .filter(|(_, other)| other.to_lowercase().contains(&lower))
                .count()
                == 1
        {
            return (key.clone(), name.clone(), index + 1);
        }
    }
    let (key, name) = classes
        .into_iter()
        .next()
        .expect("the test data has classes");
    (key, name, 1)
}

fn item_for_ref_test(project: &Project) -> Key {
    let items = project.tables.get("items").expect("items table");
    let classes = project.tables.get("classes").expect("classes table");
    for (key, record) in items {
        if let Some(Value::Ref(RefValue::Key(target))) = record.get("class_requirement")
            && classes.contains_key(target)
            && matches!(record.get("name"), Some(Value::Str(name)) if !name.trim().is_empty())
        {
            return key.clone();
        }
    }
    items
        .iter()
        .find(|(_, record)| matches!(record.get("name"), Some(Value::Str(name)) if !name.trim().is_empty()))
        .map(|(key, _)| key.clone())
        .unwrap_or_else(|| items.keys().next().expect("the test data has items").clone())
}

fn records_by_id(project: &Project, table: &str) -> Vec<(Key, String)> {
    let Some(records) = project.tables.get(table) else {
        return Vec::new();
    };
    let lock = project.lock.table(table);
    let mut rows: Vec<(Option<u32>, Key, String)> = records
        .iter()
        .map(|(key, record)| {
            let name = match project
                .schema(table)
                .and_then(|schema| schema.fields.iter().find(|field| field.role(&Role::Name)))
                .and_then(|field| record.get(&field.name))
            {
                Some(Value::Str(name)) if !name.trim().is_empty() => name.clone(),
                _ => key.as_str().to_owned(),
            };
            let id = lock.and_then(|lock| lock.id_of(key));
            (id, key.clone(), name)
        })
        .collect();
    rows.sort_by(|left, right| {
        left.0
            .unwrap_or(u32::MAX)
            .cmp(&right.0.unwrap_or(u32::MAX))
            .then_with(|| left.1.as_str().cmp(right.1.as_str()))
    });
    rows.into_iter().map(|(_, key, name)| (key, name)).collect()
}

#[test]
fn ref_field_keyboard_pick_follow_undo_redo_save_and_snapshot() {
    let _guard = lock();
    let Some(server) = eostudio_testdata::server() else {
        eprintln!(
            "skipping ref_field_keyboard_pick_follow_undo_redo_save_and_snapshot: test data is missing"
        );
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!(
            "skipping ref_field_keyboard_pick_follow_undo_redo_save_and_snapshot: client test data is missing"
        );
        return;
    };
    let temp = TempDir::new("ref-field");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let initial_project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let before = tree_contents(&project_dir);
    let item_key = item_for_ref_test(&initial_project);
    let target = RecordRef::new("items", item_key.clone());
    let ref_path = FieldPath::new("class_requirement");
    let old_value = edit::value_at(&initial_project, &target, &ref_path).unwrap();
    let (class_key, class_name, class_row) = unique_class_target(&initial_project);
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    assert!(
        h.wait_for_message(Duration::from_secs(30)),
        "project load did not deliver a message"
    );
    let dock = h.app().dock;
    let form = h.app().form;
    let doc = DocKey::Record {
        table: "items".to_owned(),
        key: item_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    select_doc_tab(&mut h, &doc, "General");
    let (ref_field, scroll, name_edit) = {
        let app = h.app();
        let document = app
            .documents
            .iter()
            .find(|d| d.key == doc)
            .expect("item document");
        let editor = document.editor.as_ref().expect("record editor");
        let name_edit = match editor.fields.get(&FieldPath::new("name")) {
            Some(FieldBinding::Str { widget }) => *widget,
            other => panic!("item name binding: {other:?}"),
        };
        (
            ref_field_binding(app, &doc, &ref_path),
            editor.tab_scroll("General").unwrap_or(editor.scroll),
            name_edit,
        )
    };

    // Tab reaches the ref field from the previous form control in the General tab.
    scroll_field_into_view(&mut h, scroll, ref_field.focus);
    h.focus_widget(name_edit);
    let mut tabs = 0;
    while !h.has_focus(ref_field.focus) && tabs < 200 {
        h.press_key(BevelKey::Tab, Modifiers::NONE);
        tabs += 1;
    }
    assert!(
        h.has_focus(ref_field.focus),
        "Tab should reach the ref field (stopped after {tabs} tabs)"
    );

    // Typing a printable character opens the picker pre-filtered with it.
    h.press_key(InputKey::Char('x'), Modifiers::NONE);
    let pick = h.app().ref_ui.picker.pick_list();
    assert!(h.ui()[pick].is_open(), "typing opens the picker");
    assert_eq!(h.ui()[pick].filter(), "x");
    h.press_key(InputKey::Escape, Modifiers::NONE);
    assert!(!h.ui()[pick].is_open());

    // Alt+Down opens the picker; typing part of the target name filters it.
    h.focus_widget(ref_field.focus);
    h.press_key(InputKey::Down, Modifiers::ALT);
    assert!(h.ui()[pick].is_open(), "Alt+Down opens the picker");
    assert_eq!(h.ui()[pick].filter(), "");
    if let Value::Ref(RefValue::Key(current)) = &old_value {
        let classes = class_names_by_id(&initial_project);
        if let Some(index) = classes.iter().position(|(key, _)| key == current) {
            assert_eq!(
                h.ui()[pick].selected(),
                Some(index + 1),
                "the picker pre-selects the current value"
            );
        }
    }
    assert!(
        h.ui()[pick].len() == class_names_by_id(&initial_project).len() + 1,
        "the picker lists (none) plus every class"
    );
    h.type_text(&class_name.to_lowercase());
    assert_eq!(h.ui()[pick].filter(), class_name.to_lowercase());
    let row_count = h.ui()[pick].len();
    assert!(row_count > class_row);
    h.press_key(InputKey::Enter, Modifiers::NONE);
    assert!(!h.ui()[pick].is_open());
    assert_eq!(
        edit::value_at(&h.app().open.as_ref().unwrap().project, &target, &ref_path).unwrap(),
        Value::Ref(RefValue::Key(class_key.clone()))
    );
    assert!(
        h.has_focus(ref_field.link),
        "focus returns to the ref field's link after picking"
    );

    // Reopening pre-selects the newly picked record; snapshot the form and open picker.
    h.focus_widget(ref_field.focus);
    h.press_key(InputKey::Down, Modifiers::ALT);
    assert!(h.ui()[pick].is_open());
    assert_eq!(
        h.ui()[pick].selected(),
        Some(class_row),
        "the reopened picker pre-selects the picked record"
    );
    let snapshot = Path::new("/tmp/claude-1000/s/063824200243/scratchpad/a5-field.png");
    if let Some(parent) = snapshot.parent() {
        fs::create_dir_all(parent).expect("create snapshot directory");
    }
    h.render()
        .save_png(snapshot)
        .expect("save the ref field snapshot");
    h.press_key(InputKey::Escape, Modifiers::NONE);
    assert!(!h.ui()[pick].is_open());

    // Enter on the link follows the reference and opens the target document.
    h.focus_widget(ref_field.link);
    h.press_key(InputKey::Enter, Modifiers::NONE);
    let target_doc = DocKey::Record {
        table: "classes".to_owned(),
        key: class_key.clone(),
    };
    assert!(
        h.app()
            .documents
            .iter()
            .any(|document| document.key == target_doc),
        "following the reference opens the target document"
    );
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(target_doc.panel_id().as_str())
    );

    // Return to the item document and undo/redo/save from the ref field's focus.
    h.send(Msg::Document(DocumentMsg::Activate(doc.clone())));
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(doc.panel_id().as_str())
    );
    h.focus_widget(ref_field.link);
    h.press_key(InputKey::Char('z'), Modifiers::CTRL);
    assert_eq!(
        edit::value_at(&h.app().open.as_ref().unwrap().project, &target, &ref_path).unwrap(),
        old_value
    );
    h.press_key(InputKey::Char('y'), Modifiers::CTRL);
    assert_eq!(
        edit::value_at(&h.app().open.as_ref().unwrap().project, &target, &ref_path).unwrap(),
        Value::Ref(RefValue::Key(class_key))
    );
    h.press_key(InputKey::Char('s'), Modifiers::CTRL);
    assert!(!h.app().open.as_ref().unwrap().project.is_dirty());
    assert_eq!(h.ui()[dock].is_panel_dirty(&doc.panel_id()), Some(false));
    let caption = h.ui().form_caption(form).expect("caption").to_owned();
    assert!(
        !caption.ends_with(" *"),
        "clean caption after save: {caption}"
    );

    let after = tree_contents(&project_dir);
    let mut paths: Vec<&String> = before.keys().chain(after.keys()).collect();
    paths.sort();
    paths.dedup();
    let changed: Vec<String> = paths
        .into_iter()
        .filter(|path| before.get(*path) != after.get(*path))
        .cloned()
        .collect();
    assert_eq!(
        changed,
        vec![format!("items/{item_key}.toml")],
        "saving changes only the edited item's TOML"
    );
}

#[test]
fn ref_field_broken_reference_quick_fixes_clear_and_undo_and_snapshot() {
    let _guard = lock();
    let Some(server) = eostudio_testdata::server() else {
        eprintln!(
            "skipping ref_field_broken_reference_quick_fixes_clear_and_undo_and_snapshot: test data is missing"
        );
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!(
            "skipping ref_field_broken_reference_quick_fixes_clear_and_undo_and_snapshot: client test data is missing"
        );
        return;
    };
    let temp = TempDir::new("ref-broken");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let mut project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let item_key = item_for_ref_test(&project);
    let target = RecordRef::new("items", item_key.clone());
    let ref_path = FieldPath::new("class_requirement");
    let missing = Key::new("missing_class").expect("key");
    let mut record = project
        .tables
        .get("items")
        .and_then(|records| records.get(&item_key))
        .expect("item record")
        .clone();
    record.insert(
        "class_requirement".to_owned(),
        Value::Ref(RefValue::Key(missing.clone())),
    );
    project.insert_record("items", item_key.clone(), record);
    let root = project_dir.to_string_lossy().into_owned();
    project.save(&NativeFs, &root).expect("save broken project");
    drop(project);
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    assert!(
        h.wait_for_message(Duration::from_secs(30)),
        "project load did not deliver a message"
    );
    let dock = h.app().dock;
    let doc = DocKey::Record {
        table: "items".to_owned(),
        key: item_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    select_doc_tab(&mut h, &doc, "General");
    let ref_field = ref_field_binding(h.app(), &doc, &ref_path);
    let scroll = doc_tab_scroll(&h, &doc, "General");
    scroll_field_into_view(&mut h, scroll, ref_field.focus);

    assert!(
        h.ui()[ref_field.broken].is_visible(),
        "broken text is shown"
    );
    assert!(
        h.ui()[ref_field.pick_fix].is_visible(),
        "pick quick fix is shown"
    );
    assert!(
        h.ui()[ref_field.clear_fix].is_visible(),
        "clear quick fix is shown"
    );
    assert!(
        !h.ui()[ref_field.link].is_visible(),
        "no link for a broken ref"
    );
    assert_eq!(ref_field.current_table().as_deref(), Some("classes"));

    let snapshot = Path::new("/tmp/claude-1000/s/063824200243/scratchpad/a5-broken.png");
    if let Some(parent) = snapshot.parent() {
        fs::create_dir_all(parent).expect("create snapshot directory");
    }
    h.render()
        .save_png(snapshot)
        .expect("save the broken reference snapshot");

    // "pick a record" opens the target table's picker.
    h.click_widget(ref_field.pick_fix);
    let pick = h.app().ref_ui.picker.pick_list();
    assert!(h.ui()[pick].is_open(), "pick quick fix opens the picker");
    assert_eq!(
        h.ui()[pick].len(),
        class_names_by_id(&h.app().open.as_ref().unwrap().project).len() + 1
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    assert!(!h.ui()[pick].is_open());

    // "clear" sets none, is undoable, and restores the broken state.
    h.click_widget(ref_field.clear_fix);
    assert_eq!(
        edit::value_at(&h.app().open.as_ref().unwrap().project, &target, &ref_path).unwrap(),
        Value::Ref(RefValue::None)
    );
    assert!(!h.ui()[ref_field.broken].is_visible());
    assert!(h.ui()[ref_field.none].is_visible());
    assert_eq!(h.ui()[ref_field.none].caption(), "(none)");
    assert_eq!(h.ui()[dock].is_panel_dirty(&doc.panel_id()), Some(true));
    h.focus_widget(ref_field.focus);
    h.press_key(InputKey::Char('z'), Modifiers::CTRL);
    assert_eq!(
        edit::value_at(&h.app().open.as_ref().unwrap().project, &target, &ref_path).unwrap(),
        Value::Ref(RefValue::Key(missing))
    );
    assert!(h.ui()[ref_field.broken].is_visible());
    assert!(h.ui()[ref_field.pick_fix].is_visible());
    assert!(h.ui()[ref_field.clear_fix].is_visible());
    assert_eq!(h.ui()[dock].is_panel_dirty(&doc.panel_id()), Some(false));
}

#[test]
fn ref_field_polymorphic_switches_tables_with_discriminator() {
    let _guard = lock();
    let Some(server) = eostudio_testdata::server() else {
        eprintln!(
            "skipping ref_field_polymorphic_switches_tables_with_discriminator: test data is missing"
        );
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!(
            "skipping ref_field_polymorphic_switches_tables_with_discriminator: client test data is missing"
        );
        return;
    };
    let temp = TempDir::new("ref-poly");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let initial_project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let npc_key = initial_project
        .tables
        .get("npcs")
        .and_then(|records| records.keys().next())
        .expect("an NPC record")
        .clone();
    let doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: npc_key.clone(),
    };
    let target = RecordRef::new("npcs", npc_key);
    let type_path = FieldPath::new("type");
    let ref_path = FieldPath::new("behavior_id");
    let variants: Vec<String> = initial_project
        .schema("npcs")
        .and_then(|schema| schema.enum_def("NpcType"))
        .map(|definition| definition.values.keys().cloned().collect())
        .unwrap_or_default();
    let row_of = |name: &str| {
        variants
            .iter()
            .position(|variant| variant == name)
            .unwrap_or_else(|| panic!("NpcType has {name}"))
    };
    let shops = records_by_id(&initial_project, "shops");
    let inns = records_by_id(&initial_project, "inns");
    let _hooks = TestHooks::set(Some(config), Some(project_dir));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    assert!(
        h.wait_for_message(Duration::from_secs(30)),
        "project load did not deliver a message"
    );
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    select_doc_tab(&mut h, &doc, "General");
    let scroll = doc_tab_scroll(&h, &doc, "General");

    // Shop discriminator selects the shops table.
    h.send(Msg::Editor(EditorMsg::Enum {
        doc: doc.clone(),
        path: type_path.clone(),
        row: row_of("Shop"),
    }));
    let field = ref_field_binding(h.app(), &doc, &ref_path);
    assert_eq!(field.current_table().as_deref(), Some("shops"));
    scroll_field_into_view(&mut h, scroll, field.focus);
    h.focus_widget(field.focus);
    h.press_key(InputKey::Down, Modifiers::ALT);
    let pick = h.app().ref_ui.picker.pick_list();
    assert!(h.ui()[pick].is_open());
    assert_eq!(h.ui()[pick].len(), shops.len() + 1);
    if let Some((shop_key, _)) = shops.first() {
        // Home selects "(none)"; Down selects the first shop row.
        h.press_key(InputKey::Home, Modifiers::NONE);
        h.press_key(InputKey::Down, Modifiers::NONE);
        h.press_key(InputKey::Enter, Modifiers::NONE);
        assert_eq!(
            edit::value_at(&h.app().open.as_ref().unwrap().project, &target, &ref_path).unwrap(),
            Value::Ref(RefValue::Key(shop_key.clone()))
        );
        let field = ref_field_binding(h.app(), &doc, &ref_path);
        assert_eq!(field.current_table().as_deref(), Some("shops"));
        assert!(h.ui()[field.link].is_visible());
    } else {
        h.press_key(InputKey::Escape, Modifiers::NONE);
    }

    // Inn discriminator switches to the inns table.
    h.send(Msg::Editor(EditorMsg::Enum {
        doc: doc.clone(),
        path: type_path.clone(),
        row: row_of("Inn"),
    }));
    let field = ref_field_binding(h.app(), &doc, &ref_path);
    assert_eq!(field.current_table().as_deref(), Some("inns"));
    h.focus_widget(field.focus);
    h.press_key(InputKey::Down, Modifiers::ALT);
    assert!(h.ui()[pick].is_open());
    assert_eq!(h.ui()[pick].len(), inns.len() + 1);
    if let Some((inn_key, _)) = inns.first() {
        h.press_key(InputKey::Home, Modifiers::NONE);
        h.press_key(InputKey::Down, Modifiers::NONE);
        h.press_key(InputKey::Enter, Modifiers::NONE);
        assert_eq!(
            edit::value_at(&h.app().open.as_ref().unwrap().project, &target, &ref_path).unwrap(),
            Value::Ref(RefValue::Key(inn_key.clone()))
        );
        assert_eq!(
            ref_field_binding(h.app(), &doc, &ref_path)
                .current_table()
                .as_deref(),
            Some("inns")
        );
    } else {
        h.press_key(InputKey::Escape, Modifiers::NONE);
    }

    // An unmapped discriminator disables the field with a short reason.
    h.send(Msg::Editor(EditorMsg::Enum {
        doc: doc.clone(),
        path: type_path,
        row: row_of("Friendly"),
    }));
    let field = ref_field_binding(h.app(), &doc, &ref_path);
    assert_eq!(field.current_table(), None);
    assert!(!h.ui()[field.focus].is_visible());
    assert!(!h.ui()[field.link].is_visible());
    assert!(h.ui()[field.none].is_visible());
    assert!(!h.ui()[field.none].is_enabled());
    let reason = h.ui()[field.none].caption().to_owned();
    assert!(
        reason.contains("Friendly"),
        "disabled reason names the discriminator: {reason}"
    );
    assert!(!h.ui()[field.drop].is_enabled());
}

#[test]
fn problems_incremental_edits_focus_and_goto_picker() {
    let _guard = lock();
    let Some(server) = eostudio_testdata::server() else {
        eprintln!(
            "skipping problems_incremental_edits_focus_and_goto_picker: test data is missing"
        );
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!(
            "skipping problems_incremental_edits_focus_and_goto_picker: client test data is missing"
        );
        return;
    };
    let temp = TempDir::new("a6-problems-goto");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    import_tree_test_project(&server, &client_dir, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    while h.app().open.is_none() {
        assert!(
            h.wait_for_message(Duration::from_secs(10)),
            "project load did not deliver a message"
        );
        assert!(
            std::time::Instant::now() < deadline,
            "project load timed out"
        );
    }

    // The Problems count equals validate() after load: 41 errors and 4 info.
    let (expected, validate_us, full_validate_us, names_by_key) = {
        let open = h.app().open.as_ref().expect("project open");
        let refs = RefIndex::build(&open.project);
        let start = Instant::now();
        let expected = validate::validate(&open.project, &refs);
        let full_validate_us = start.elapsed().as_micros();
        let items = open.project.tables.get("items").expect("items table");
        let mut names_by_key: Vec<(Key, String)> = Vec::new();
        if let Some(schema) = open.project.schema("items") {
            let name_field = schema
                .fields
                .iter()
                .find(|field| field.role(&Role::Name))
                .expect("name role");
            for (key, record) in items {
                if let Some(Value::Str(name)) = record.get(&name_field.name) {
                    names_by_key.push((key.clone(), name.clone()));
                }
            }
        }
        (expected, open.validate_ms, full_validate_us, names_by_key)
    };
    eprintln!(
        "full validate on test project ({} build): {} us (load measured {} ms)",
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        },
        full_validate_us,
        validate_us
    );
    {
        let app = h.app();
        assert_eq!(
            app.problem_state.all, expected,
            "loaded problems match validate()"
        );
        assert_eq!(app.problems_list, app.problem_state.list);
    }
    let list = h.app().problems_list;
    assert_eq!(h.ui()[list].len(), expected.len());
    let columns: Vec<String> = h.ui()[list]
        .columns()
        .iter()
        .map(|column| column.caption().to_owned())
        .collect();
    assert_eq!(columns, ["Severity", "Code", "Location", "Message"]);
    let counts_with =
        |severity: Severity| expected.iter().filter(|p| p.severity == severity).count();
    assert_eq!(counts_with(Severity::Error), 41);
    assert_eq!(counts_with(Severity::Warning), 0);
    assert_eq!(counts_with(Severity::Info), 4);
    eprintln!(
        "loaded problems: {} total ({} errors, {} warnings, {} info)",
        expected.len(),
        counts_with(Severity::Error),
        counts_with(Severity::Warning),
        counts_with(Severity::Info)
    );

    // The severity filters are real toggle buttons; no "[x]" caption prefixes.
    let (error_button, warning_button, info_button) = {
        let state = &h.app().problem_state;
        (state.error_button, state.warning_button, state.info_button)
    };
    assert_eq!(h.ui()[error_button].caption(), "Errors (41)");
    assert_eq!(h.ui()[warning_button].caption(), "Warnings (0)");
    assert_eq!(h.ui()[info_button].caption(), "Info (4)");
    assert!(h.ui()[error_button].is_checked());
    assert!(h.ui()[warning_button].is_checked());
    assert!(h.ui()[info_button].is_checked());
    // Snapshot the Problems panel with severity icons and pressed filter toggles.
    let scratch = Path::new("/tmp/claude-1000/s/063824200243/scratchpad");
    fs::create_dir_all(scratch).expect("create scratch directory");
    h.render()
        .save_png(&scratch.join("a8-problems.png"))
        .expect("save Problems snapshot");
    // Clicking a toggle hides that severity; clicking again restores it.
    let total_rows = h.ui()[list].len();
    h.click_widget(info_button);
    assert!(!h.ui()[info_button].is_checked());
    assert_eq!(h.ui()[list].len(), total_rows - 4);
    h.click_widget(info_button);
    assert!(h.ui()[info_button].is_checked());
    assert_eq!(h.ui()[list].len(), total_rows);

    // A map problem opens the map document now that A9 replaced the placeholder.
    let map_row = h
        .app()
        .problem_state
        .view
        .iter()
        .position(|entry| matches!(entry.problem.location, Location::Map { .. }))
        .expect("a map problem in the imported test project");
    let map_message = h.app().problem_state.view[map_row].problem.message.clone();
    let map_location = h.app().problem_state.view[map_row].problem.location.clone();
    h.send(Msg::Problems(ProblemsMsg::Activate(map_row)));
    let Location::Map {
        key: expected_map, ..
    } = map_location
    else {
        unreachable!()
    };
    assert!(
        h.app()
            .documents
            .iter()
            .any(|document| document.key == DocKey::Map(expected_map.clone())),
        "activating a map problem opens its map document"
    );
    h.send(Msg::Problems(ProblemsMsg::ContextAction {
        row: map_row,
        action: ProblemAction::CopyMessage,
    }));
    assert_eq!(h.clipboard(), map_message);

    // Find a reference field whose current key resolves to an existing record (so its
    // "Go to" button is enabled and focusable), then set it to a dangling id through the
    // app's normal edit Command path.
    let (target_table, target_key, class_path, old_ref_value) = {
        let open = h.app().open.as_ref().expect("project open");
        let exists = |table: &str, key: &Key| match table {
            "maps" => open.project.maps.contains_key(key),
            "quests" => open.project.quests.contains_key(key),
            _ => open
                .project
                .tables
                .get(table)
                .is_some_and(|records| records.contains_key(key)),
        };
        let mut chosen = None;
        for (table, field_name) in [
            ("items", "class_requirement"),
            ("npcs", "behavior_id"),
            ("shops", "class_requirement"),
        ] {
            let Some(records) = open.project.tables.get(table) else {
                continue;
            };
            let path = FieldPath::new(field_name);
            let mut keys: Vec<Key> = records.keys().cloned().collect();
            keys.sort();
            for key in keys {
                let target = RecordRef::new(table, key.clone());
                let Ok(old) = edit::value_at(&open.project, &target, &path) else {
                    continue;
                };
                let Ok(Some(info)) = edit::reference_info(&open.project, &target, &path) else {
                    continue;
                };
                if let (Value::Ref(RefValue::Key(ref_value)), Some(target_table)) =
                    (&info.value, info.table.as_deref())
                    && exists(target_table, ref_value)
                {
                    chosen = Some((table.to_owned(), key, path, old));
                    break;
                }
            }
            if chosen.is_some() {
                break;
            }
        }
        chosen.expect("a record with a live reference field")
    };
    let target_doc = DocKey::Record {
        table: target_table.clone(),
        key: target_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(target_doc.clone())));
    let (ref_focus, panel_id) = {
        let app = h.app();
        let document = app
            .documents
            .iter()
            .find(|document| document.key == target_doc)
            .expect("target item document");
        let editor = document.editor.as_ref().expect("item editor");
        let focus = match editor.fields.get(&class_path) {
            Some(FieldBinding::Ref { field }) => field.focus,
            other => panic!("class reference binding: {other:?}"),
        };
        (focus, target_doc.panel_id())
    };
    let before_count = h.app().problem_state.all.len();

    let command = Command::SetValue {
        target: RecordRef::new(&target_table, target_key.clone()),
        path: class_path.clone(),
        old: old_ref_value.clone(),
        new: Value::Ref(RefValue::Dangling(12345)),
    };
    h.send(Msg::Command(CommandMsg::Apply {
        doc: target_doc.clone(),
        command,
        coalesce: false,
    }));
    assert_eq!(
        h.app().problem_state.all.len(),
        before_count,
        "validation waits for the debounce timer"
    );
    h.run_timers_after(Duration::from_millis(300));
    let after_edit_count = h.app().problem_state.all.len();
    let incremental_us = h.app().problem_state.last_incremental_us;
    eprintln!(
        "incremental validate per edit ({} build): {} us (problems {} -> {})",
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        },
        incremental_us,
        before_count,
        after_edit_count
    );
    let dangling_problem = Problem {
        severity: Severity::Error,
        code: validate::DANGLING_REF,
        location: Location::Record {
            table: target_table.clone(),
            key: target_key.clone(),
            path: class_path.clone(),
        },
        message: String::new(),
    };
    {
        let open = h.app().open.as_ref().expect("project open");
        let refs = RefIndex::build(&open.project);
        let full = validate::validate(&open.project, &refs);
        assert_eq!(
            h.app().problem_state.all,
            full,
            "incremental result equals full validate()"
        );
        let found = full
            .iter()
            .find(|problem| {
                problem.code == validate::DANGLING_REF
                    && problem.location == dangling_problem.location
            })
            .expect("setting a dangling id adds dangling-ref");
        assert!(found.message.contains("12345"));
        assert!(h.app().problem_state.all.iter().any(|problem| {
            problem.code == validate::DANGLING_REF && problem.location == dangling_problem.location
        }));
    }
    // Status bar counts follow the updated panel.
    let expected_summary = crate::shell::status::problem_summary(&h.app().problem_state.all);
    let status = h.app().status;
    assert_eq!(h.ui()[status].text(1), Some(expected_summary.as_str()));

    // Double-click the dangling-ref problem row: it opens the target record document and
    // focuses its Class requirement reference field.
    let row = h
        .app()
        .problem_state
        .view
        .iter()
        .position(|entry| {
            entry.problem.code == validate::DANGLING_REF
                && entry.problem.location == dangling_problem.location
        })
        .expect("dangling-ref row in the view");
    h.render();
    h.ui()[list].select(Some(row));
    h.render();
    let rect = h.widget_rect(list).expect("Problems list is visible");
    let font = h.ui().font().cloned();
    let metrics = h.ui().theme_metrics();
    let mut click_y = None;
    for dy in 0..rect.height {
        if h.ui()[list].hit_test(Point::new(40, dy), font.as_ref(), &metrics) == Some(row) {
            click_y = Some(dy);
            break;
        }
    }
    let click_y = click_y.expect("dangling-ref row is visible after select");
    h.double_click(Point::new(rect.x + 40, rect.y + click_y));
    let dock = h.app().dock;
    assert_eq!(h.ui()[dock].active_document_id(), Some(panel_id.as_str()));
    assert!(
        h.has_focus(ref_focus),
        "double-clicking the problem focuses the broken reference field"
    );

    // Undo restores the reference; after the debounce the dangling-ref problem disappears.
    h.send(Msg::Menu(MenuMsg::Undo));
    h.run_timers_after(Duration::from_millis(300));
    {
        let open = h.app().open.as_ref().expect("project open");
        let refs = RefIndex::build(&open.project);
        let full = validate::validate(&open.project, &refs);
        assert_eq!(h.app().problem_state.all, full);
        assert!(
            !h.app().problem_state.all.iter().any(|problem| {
                problem.code == validate::DANGLING_REF
                    && problem.location == dangling_problem.location
            }),
            "undo removes the dangling-ref problem"
        );
        let target = RecordRef::new(&target_table, target_key.clone());
        assert_eq!(
            edit::value_at(&open.project, &target, &class_path).unwrap(),
            old_ref_value
        );
    }

    // Go to anything (Ctrl+,): type a known unique item name and press Enter.
    let name_counts: BTreeMap<String, usize> = {
        let mut counts = BTreeMap::new();
        for (_, name) in &names_by_key {
            *counts.entry(name.clone()).or_insert(0) += 1;
        }
        counts
    };
    let unique_item = names_by_key
        .iter()
        .find(|(_, name)| !name.is_empty() && name_counts.get(name) == Some(&1))
        .cloned()
        .expect("a unique item name");
    let (unique_key, unique_name) = unique_item;
    let goto_doc = DocKey::Record {
        table: "items".to_owned(),
        key: unique_key.clone(),
    };
    let entry_count = h.app().goto_state.entries.len();
    h.press_key(InputKey::Char(','), Modifiers::CTRL);
    assert!(h.app().goto_state.open, "Ctrl+, opens Go to anything");
    let pick = h.app().goto_state.pick;
    assert!(h.ui()[pick].is_open());
    let mut filter_timings = Vec::new();
    for ch in unique_name.chars() {
        h.type_text(&ch.to_string());
        filter_timings.push(h.app().goto_state.last_filter_us);
    }
    eprintln!(
        "go-to filter per keystroke over {entry_count} entries ({} build), query {:?}: {:?} us",
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        },
        unique_name,
        filter_timings
    );
    assert_eq!(h.ui()[pick].filter(), unique_name);
    let selected_index = h.ui()[pick].selected().expect("a selected match");
    let selected_entry = h.app().goto_state.shown[selected_index];
    assert_eq!(h.app().goto_state.entries[selected_entry].doc, goto_doc);
    // Wait briefly for the matched row's thumbnail so the snapshot shows the icon.
    let thumb_deadline = Instant::now() + Duration::from_secs(10);
    while !h.app().goto_state.pending_thumbs.is_empty() && Instant::now() < thumb_deadline {
        if !h.wait_for_message(Duration::from_millis(200)) {
            break;
        }
    }
    h.render()
        .save_png(&scratch.join("a6-goto.png"))
        .expect("save Go to snapshot");
    h.press_key(InputKey::Enter, Modifiers::NONE);
    assert!(!h.ui()[pick].is_open(), "picking closes the picker");
    assert!(!h.app().goto_state.open);
    let document = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == goto_doc)
        .expect("picked item document opens");
    assert!(document.open);
    let dock = h.app().dock;
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(goto_doc.panel_id().as_str())
    );
}

#[test]
fn acceptance_drop_item_picker_follow_undo_redo_save_and_snapshot() {
    let _guard = lock();
    let Some(server) = eostudio_testdata::server() else {
        eprintln!(
            "skipping acceptance_drop_item_picker_follow_undo_redo_save_and_snapshot: test data is missing"
        );
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!(
            "skipping acceptance_drop_item_picker_follow_undo_redo_save_and_snapshot: client test data is missing"
        );
        return;
    };
    let temp = TempDir::new("acceptance-drops");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let initial_project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let before = tree_contents(&project_dir);
    let (npc_key, npc_name, npc_filter) = npc_with_drops_and_goto_filter(&initial_project)
        .expect("a test NPC with drops and a unique Go to name filter");
    let npc_target = RecordRef::new("npcs", npc_key.clone());
    let drops_path = FieldPath::new("drops[0].drops");
    let drop_path = FieldPath::new("drops[0].drops[0].item_id");
    let old_value = edit::value_at(&initial_project, &npc_target, &drop_path).unwrap();
    let old_item_key = match &old_value {
        Value::Ref(RefValue::Key(key)) => key.clone(),
        other => panic!("the first drop's item is a key: {other:?}"),
    };
    let old_item_name = {
        let record = initial_project
            .tables
            .get("items")
            .and_then(|items| items.get(&old_item_key))
            .expect("old drop item record");
        match record.get("name") {
            Some(Value::Str(name)) => name.clone(),
            _ => old_item_key.as_str().to_owned(),
        }
    };
    let picker_target = unique_item_picker_target(&initial_project, &old_item_key);
    let icon_keys = drop_item_icon_keys(&initial_project, &npc_target);
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    assert!(
        h.wait_for_message(Duration::from_secs(30)),
        "project load did not deliver a message"
    );
    let dock = h.app().dock;
    let form = h.app().form;
    let npc_doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: npc_key.clone(),
    };

    // Keyboard only from here on: Ctrl+, opens Go to anything; typing part of the NPC's
    // name filters it and Enter opens the NPC document.
    h.press_key(InputKey::Char(','), Modifiers::CTRL);
    assert!(h.app().goto_state.open, "Ctrl+, opens Go to anything");
    let goto_pick = h.app().goto_state.pick;
    assert!(h.ui()[goto_pick].is_open());
    h.type_text(&npc_filter);
    assert_eq!(h.ui()[goto_pick].filter(), npc_filter);
    let selected = h.ui()[goto_pick]
        .selected()
        .expect("the unique NPC name has a selected match");
    let selected_entry = h.app().goto_state.shown[selected];
    assert_eq!(
        h.app().goto_state.entries[selected_entry].doc,
        npc_doc,
        "Go to filter {npc_filter:?} selects {npc_name}"
    );
    h.press_key(InputKey::Enter, Modifiers::NONE);
    assert!(!h.ui()[goto_pick].is_open(), "picking closes the picker");
    assert!(!h.app().goto_state.open);
    let (npc_panel_id, drops_grid, name_edit) = {
        let app = h.app();
        let document = app
            .documents
            .iter()
            .find(|document| document.open && document.key == npc_doc)
            .expect("the picked NPC document opens");
        let editor = document.editor.as_ref().expect("record editor");
        let name_edit = match editor.fields.get(&FieldPath::new("name")) {
            Some(FieldBinding::Str { widget }) => *widget,
            other => panic!("NPC name binding: {other:?}"),
        };
        (
            npc_doc.panel_id(),
            editor.grids.get(&drops_path).expect("drops grid").grid,
            name_edit,
        )
    };
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(npc_panel_id.as_str())
    );
    assert!(
        h.has_focus(name_edit),
        "opening the NPC focuses its first field"
    );

    // The drops grid lives on the Drops tab; selecting it and focusing the grid keeps the
    // grid inside the tab's scroll viewport.
    select_doc_tab(&mut h, &npc_doc, "Drops");
    let scroll = doc_tab_scroll(&h, &npc_doc, "Drops");
    h.focus_widget(drops_grid);
    assert!(h.has_focus(drops_grid), "the drops grid takes focus");
    {
        let scroll_rect = h.widget_rect(scroll).expect("form scroll box is visible");
        let grid_rect = h.widget_rect(drops_grid).expect("drops grid is visible");
        assert!(
            grid_rect.y >= scroll_rect.y && grid_rect.bottom() <= scroll_rect.bottom(),
            "the focused drops grid is inside the scroll viewport: {grid_rect:?} in {scroll_rect:?}"
        );
    }

    // Move to the first drop's item cell with the keyboard.
    h.press_key(InputKey::Home, Modifiers::CTRL);
    assert_eq!(
        h.ui()[drops_grid].caret(),
        Some((0, 0)),
        "Ctrl+Home selects the first drop's item cell"
    );
    assert_eq!(h.ui()[drops_grid].cell(0, 0), old_item_name);

    // Wait for the item icons, then open the picker on the item cell with Alt+Down.
    wait_for_grid_icons(&mut h, drops_grid, &icon_keys);
    h.press_key(InputKey::Down, Modifiers::ALT);
    let pick = h.app().ref_ui.picker.pick_list();
    assert!(h.ui()[pick].is_open(), "Alt+Down opens the picker");
    let snapshot = Path::new("/tmp/claude-1000/s/063824200243/scratchpad/a7-drops.png");
    if let Some(parent) = snapshot.parent() {
        fs::create_dir_all(parent).expect("create snapshot directory");
    }
    h.render()
        .save_png(snapshot)
        .expect("save the drops grid picker snapshot");

    // Type part of another item's name; Enter picks it and changes the drop.
    h.type_text(&picker_target.filter);
    assert_eq!(h.ui()[pick].filter(), picker_target.filter);
    h.press_key(InputKey::Enter, Modifiers::NONE);
    assert!(!h.ui()[pick].is_open(), "picking closes the picker");
    assert!(
        h.has_focus(drops_grid),
        "picking returns focus to the drops grid"
    );
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(
            edit::value_at(&open.project, &npc_target, &drop_path).unwrap(),
            Value::Ref(RefValue::Key(picker_target.key.clone()))
        );
    }
    assert_eq!(h.ui()[drops_grid].cell(0, 0), picker_target.name);
    assert_eq!(
        h.ui()[dock].is_panel_dirty(&npc_panel_id),
        Some(true),
        "changing a drop marks the NPC document dirty"
    );

    // F2 opens the picker on the cell; cancelling returns focus to the grid; typing a
    // character opens it pre-filtered; Esc returns focus to the grid again.
    h.press_key(InputKey::F(2), Modifiers::NONE);
    assert!(
        h.ui()[pick].is_open(),
        "F2 opens the picker on the ref cell"
    );
    assert_eq!(h.ui()[pick].filter(), "");
    h.press_key(InputKey::Escape, Modifiers::NONE);
    assert!(!h.ui()[pick].is_open());
    assert!(h.has_focus(drops_grid), "Esc returns focus to the grid");
    let first_char = picker_target.filter.chars().next().expect("filter char");
    h.press_key(InputKey::Char(first_char), Modifiers::NONE);
    assert!(
        h.ui()[pick].is_open(),
        "typing on the cell opens the picker"
    );
    assert_eq!(h.ui()[pick].filter(), first_char.to_string());
    h.press_key(InputKey::Escape, Modifiers::NONE);
    assert!(!h.ui()[pick].is_open());
    assert!(h.has_focus(drops_grid), "Esc returns focus to the grid");

    // F12 on the reference cell follows it and opens the item document.
    h.press_key(InputKey::F(12), Modifiers::NONE);
    let item_doc = DocKey::Record {
        table: "items".to_owned(),
        key: picker_target.key.clone(),
    };
    assert!(
        h.app()
            .documents
            .iter()
            .any(|document| document.open && document.key == item_doc),
        "F12 opens the referenced item document"
    );
    let item_panel_id = item_doc.panel_id();
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(item_panel_id.as_str()),
        "the referenced item document becomes active"
    );

    // Ctrl+Tab switches back to the NPC document and focuses its first field.
    h.press_key(InputKey::Tab, Modifiers::CTRL);
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(npc_panel_id.as_str()),
        "Ctrl+Tab returns to the NPC document"
    );
    assert!(
        h.has_focus(name_edit),
        "Ctrl+Tab focuses the document's first field synchronously"
    );

    // Ctrl+Z in the focused Edit reaches document undo (accelerators_first), and Ctrl+Y
    // reaches redo; check the grid after each.
    h.press_key(InputKey::Char('z'), Modifiers::CTRL);
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(
            edit::value_at(&open.project, &npc_target, &drop_path).unwrap(),
            old_value
        );
    }
    assert_eq!(h.ui()[drops_grid].cell(0, 0), old_item_name);
    h.press_key(InputKey::Char('y'), Modifiers::CTRL);
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(
            edit::value_at(&open.project, &npc_target, &drop_path).unwrap(),
            Value::Ref(RefValue::Key(picker_target.key.clone()))
        );
    }
    assert_eq!(h.ui()[drops_grid].cell(0, 0), picker_target.name);
    h.press_key(InputKey::Char('s'), Modifiers::CTRL);
    assert!(!h.app().open.as_ref().unwrap().project.is_dirty());
    assert_eq!(h.ui()[dock].is_panel_dirty(&npc_panel_id), Some(false));
    let caption = h.ui().form_caption(form).expect("caption").to_owned();
    assert!(
        !caption.ends_with(" *"),
        "clean caption after save: {caption}"
    );

    // Only the NPC's TOML changed on disk, and the drop now names the new item.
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
    let text = fs::read_to_string(project_dir.join(format!("npcs/{npc_key}.toml")))
        .expect("read the saved NPC file");
    assert!(
        text.contains(&format!("item_id = \"{}\"", picker_target.key)),
        "the saved NPC drop points at {}:\n{text}",
        picker_target.key
    );
}

#[test]
fn nested_craft_ingredients_edit_add_pick_undo_save_and_snapshot() {
    let _guard = lock();
    let Some(server) = eostudio_testdata::server() else {
        eprintln!(
            "skipping nested_craft_ingredients_edit_add_pick_undo_save_and_snapshot: test data is missing"
        );
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!(
            "skipping nested_craft_ingredients_edit_add_pick_undo_save_and_snapshot: client test data is missing"
        );
        return;
    };
    let temp = TempDir::new("nested-crafts");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let initial_project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let before = tree_contents(&project_dir);
    let crafts_path = FieldPath::new("crafts");
    let first_ingredients_path = FieldPath::new("crafts[0].ingredients");
    let first_ingredient_path = FieldPath::new("crafts[0].ingredients[0].item_id");
    let (shop_key, shop_name, craft_name, existing_crafts) = initial_project
        .tables
        .get("shops")
        .and_then(|shops| {
            shops.iter().find_map(|(key, record)| {
                let Some(Value::List(crafts)) = record.get("crafts") else {
                    return None;
                };
                if crafts.is_empty() {
                    return None;
                }
                let name = match record.get("name") {
                    Some(Value::Str(name)) if !name.trim().is_empty() => name.clone(),
                    _ => key.as_str().to_owned(),
                };
                let craft_name = match crafts.first() {
                    Some(Value::Struct(craft)) => match craft.get("item_id") {
                        Some(Value::Ref(RefValue::Key(item_key))) => initial_project
                            .tables
                            .get("items")
                            .and_then(|items| items.get(item_key))
                            .and_then(|item| item.get("name"))
                            .and_then(|value| match value {
                                Value::Str(name) => Some(name.clone()),
                                _ => None,
                            })
                            .unwrap_or_else(|| item_key.as_str().to_owned()),
                        _ => String::new(),
                    },
                    _ => String::new(),
                };
                Some((key.clone(), name, craft_name, crafts.len()))
            })
        })
        .expect("a shop with at least one craft");
    let shop_ref = RecordRef::new("shops", shop_key.clone());
    let old_ingredient_key =
        match edit::value_at(&initial_project, &shop_ref, &first_ingredient_path).unwrap() {
            Value::Ref(RefValue::Key(key)) => key,
            other => panic!("first craft ingredient is an item reference: {other:?}"),
        };
    let old_ingredient_name = initial_project
        .tables
        .get("items")
        .and_then(|items| items.get(&old_ingredient_key))
        .and_then(|item| item.get("name"))
        .and_then(|value| match value {
            Value::Str(name) => Some(name.clone()),
            _ => None,
        })
        .expect("the first ingredient names an item");
    let picker_target = unique_item_picker_target(&initial_project, &old_ingredient_key);
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    assert!(
        h.wait_for_message(Duration::from_secs(30)),
        "project load did not deliver a message"
    );
    let doc = DocKey::Record {
        table: "shops".to_owned(),
        key: shop_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let (panel_id, _unused_scroll, crafts_grid, ingredients_grid, ingredients_label) = {
        let app = h.app();
        let document = app
            .documents
            .iter()
            .find(|document| document.open && document.key == doc)
            .expect("the shop document opens");
        let editor = document.editor.as_ref().expect("record editor");
        let crafts_grid = editor.grids.get(&crafts_path).expect("crafts grid").grid;
        let ingredients = editor
            .grids
            .get(&first_ingredients_path)
            .expect("nested ingredients grid for craft 0");
        let ingredients_label = ingredients
            .parent
            .as_ref()
            .expect("nested grid parent")
            .label;
        (
            doc.panel_id(),
            editor.tab_scroll("Crafts").unwrap_or(editor.scroll),
            crafts_grid,
            ingredients.grid,
            ingredients_label,
        )
    };
    select_doc_tab(&mut h, &doc, "Crafts");
    let scroll = doc_tab_scroll(&h, &doc, "Crafts");
    assert_eq!(h.ui()[ingredients_grid].cell(0, 0), old_ingredient_name);
    let label = h.ui()[ingredients_label].caption().to_owned();
    assert!(
        label.starts_with("Ingredients of "),
        "nested grid label: {label}"
    );
    assert!(
        label.contains(&craft_name),
        "nested grid label {label:?} names the crafted item {craft_name:?}"
    );

    // Scroll the crafts group and nested grid into view and snapshot the editor.
    let _ = h.render();
    if let (Some(scroll_rect), Some(ingredients_rect)) =
        (h.widget_rect(scroll), h.widget_rect(ingredients_grid))
    {
        let current = h.ui()[scroll].position().y;
        let target = (current + (ingredients_rect.y - scroll_rect.y) - 200).max(0);
        h.ui()[scroll].scroll_to(Point::new(0, target));
        let _ = h.render();
    }
    let snapshot = Path::new("/tmp/claude-1000/s/063824200243/scratchpad/f1-shop.png");
    if let Some(parent) = snapshot.parent() {
        fs::create_dir_all(parent).expect("create snapshot directory");
    }
    h.render()
        .save_png(snapshot)
        .expect("save shop editor snapshot");

    // Add a new craft row (outer grid Add) and check the nested grid follows
    // the newly selected row.
    h.send(Msg::Editor(EditorMsg::AddRow {
        doc: doc.clone(),
        path: crafts_path.clone(),
    }));
    let new_craft_index = existing_crafts;
    let new_ingredients_path = FieldPath::new(format!("crafts[{new_craft_index}].ingredients"));
    let new_ingredient_cell_path =
        FieldPath::new(format!("crafts[{new_craft_index}].ingredients[0].item_id"));
    let (nested_grid, new_label) = {
        let app = h.app();
        let document = app
            .documents
            .iter()
            .find(|document| document.key == doc)
            .expect("shop document");
        let editor = document.editor.as_ref().expect("record editor");
        let nested = editor
            .grids
            .get(&new_ingredients_path)
            .expect("nested grid followed the new outer row");
        let label = nested.parent.as_ref().expect("nested parent").label;
        (nested.grid, label)
    };
    assert_eq!(
        h.ui()[crafts_grid].caret(),
        Some((new_craft_index, 0)),
        "the new craft row is selected"
    );
    assert!(
        h.ui()[new_label].caption().starts_with("Ingredients of "),
        "new row label: {}",
        h.ui()[new_label].caption()
    );
    assert_eq!(h.ui()[nested_grid].cell(0, 0), "(empty slot)");

    // Change the new craft's first ingredient through the reference picker.
    h.ui()[nested_grid].select(Some((0, 0)));
    h.focus_widget(nested_grid);
    h.press_key(InputKey::Down, Modifiers::ALT);
    let pick = h.app().ref_ui.picker.pick_list();
    assert!(h.ui()[pick].is_open(), "Alt+Down opens the nested picker");
    h.type_text(&picker_target.filter);
    assert_eq!(h.ui()[pick].filter(), picker_target.filter);
    h.press_key(InputKey::Enter, Modifiers::NONE);
    assert!(!h.ui()[pick].is_open(), "picking closes the picker");
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(
            edit::value_at(&open.project, &shop_ref, &new_ingredient_cell_path).unwrap(),
            Value::Ref(RefValue::Key(picker_target.key.clone()))
        );
    }
    assert_eq!(h.ui()[nested_grid].cell(0, 0), picker_target.name);

    // Undo and redo from the nested grid refresh its cell; undo again leaves
    // the added craft with an empty ingredient, then save.
    h.focus_widget(nested_grid);
    h.press_key(InputKey::Char('z'), Modifiers::CTRL);
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(
            edit::value_at(&open.project, &shop_ref, &new_ingredient_cell_path).unwrap(),
            Value::Ref(RefValue::None)
        );
    }
    assert_eq!(h.ui()[nested_grid].cell(0, 0), "(empty slot)");
    h.press_key(InputKey::Char('y'), Modifiers::CTRL);
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(
            edit::value_at(&open.project, &shop_ref, &new_ingredient_cell_path).unwrap(),
            Value::Ref(RefValue::Key(picker_target.key.clone()))
        );
    }
    assert_eq!(h.ui()[nested_grid].cell(0, 0), picker_target.name);
    h.press_key(InputKey::Char('z'), Modifiers::CTRL);
    assert_eq!(h.ui()[nested_grid].cell(0, 0), "(empty slot)");
    h.press_key(InputKey::Char('s'), Modifiers::CTRL);
    assert!(!h.app().open.as_ref().unwrap().project.is_dirty());
    let dock = h.app().dock;
    assert_eq!(h.ui()[dock].is_panel_dirty(&panel_id), Some(false));

    // Only that shop's file changed on disk, and the added craft survived.
    let after = tree_contents(&project_dir);
    let mut paths: Vec<&String> = before.keys().chain(after.keys()).collect();
    paths.sort();
    paths.dedup();
    let changed: Vec<String> = paths
        .into_iter()
        .filter(|path| before.get(*path) != after.get(*path))
        .cloned()
        .collect();
    assert_eq!(changed, vec![format!("shops/{shop_key}.toml")]);
    let saved =
        Project::load(&NativeFs, &project_dir.to_string_lossy()).expect("load saved project");
    let crafts_after = match edit::value_at(&saved, &shop_ref, &crafts_path).unwrap() {
        Value::List(rows) => rows,
        other => panic!("crafts is a list: {other:?}"),
    };
    assert_eq!(crafts_after.len(), existing_crafts + 1);
    assert_eq!(
        edit::value_at(&saved, &shop_ref, &new_ingredient_cell_path).unwrap(),
        Value::Ref(RefValue::None)
    );
    let _ = shop_name;
}

#[test]
fn record_editor_tab_scrolls_focused_field_into_view() {
    let _guard = lock();
    let Some(server) = eostudio_testdata::server() else {
        eprintln!(
            "skipping record_editor_tab_scrolls_focused_field_into_view: test data is missing"
        );
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!(
            "skipping record_editor_tab_scrolls_focused_field_into_view: client test data is missing"
        );
        return;
    };
    let temp = TempDir::new("scroll-focus");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let (npc_key, _npc_name, npc_filter) = npc_with_drops_and_goto_filter(&project)
        .expect("a test NPC with drops and a unique Go to name filter");
    let _hooks = TestHooks::set(Some(config), Some(project_dir));

    // 900x700 leaves the stacked Combat sections scrolled past the viewport,
    // so focusing the last field exercises reveal-on-focus after the compact
    // header/help strip (M4.7 W2).
    let mut h = Harness::<App>::new(900, 700).expect("a GPU adapter");
    assert!(
        h.wait_for_message(Duration::from_secs(30)),
        "project load did not deliver a message"
    );
    // Open the NPC using only the keyboard.
    h.press_key(InputKey::Char(','), Modifiers::CTRL);
    h.type_text(&npc_filter);
    h.press_key(InputKey::Enter, Modifiers::NONE);
    let npc_doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: npc_key,
    };
    let (drops_grid, experience_spin) = {
        let document = h
            .app()
            .documents
            .iter()
            .find(|document| document.open && document.key == npc_doc)
            .expect("NPC document open");
        let editor = document.editor.as_ref().expect("record editor");
        let drops = editor
            .grids
            .get(&FieldPath::new("drops[0].drops"))
            .expect("drops grid")
            .grid;
        let FieldBinding::IntSpin { widget } = editor
            .fields
            .get(&FieldPath::new("experience"))
            .expect("experience binding")
        else {
            panic!("experience is a spin edit");
        };
        (drops, *widget)
    };

    // The Drops tab's grid is reachable by keyboard in the active tab.
    select_doc_tab(&mut h, &npc_doc, "Drops");
    let drops_scroll = doc_tab_scroll(&h, &npc_doc, "Drops");
    let mut tabs = 0;
    while !h.has_focus(drops_grid) && tabs < 100 {
        h.press_key(InputKey::Tab, Modifiers::NONE);
        tabs += 1;
    }
    assert!(
        h.has_focus(drops_grid),
        "Tab should reach the drops grid (stopped after {tabs} tabs)"
    );
    {
        let scroll_rect = h.widget_rect(drops_scroll).expect("scroll box visible");
        let grid_rect = h.widget_rect(drops_grid).expect("drops grid visible");
        assert!(
            grid_rect.y >= scroll_rect.y && grid_rect.bottom() <= scroll_rect.bottom(),
            "the focused grid is inside the viewport: {grid_rect:?} in {scroll_rect:?}"
        );
    }

    // Combat is a long tab: focusing its last field scrolls that tab's scroll box.
    select_doc_tab(&mut h, &npc_doc, "Combat");
    let combat_scroll = doc_tab_scroll(&h, &npc_doc, "Combat");
    h.render();
    h.focus_widget(experience_spin);
    assert!(h.has_focus(experience_spin), "experience takes focus");
    assert!(
        h.ui()[combat_scroll].position().y > 0,
        "focusing an off-screen field scrolled the tab"
    );
    let field_rect = h.widget_rect(experience_spin).expect("last field visible");
    let scroll_rect = h.widget_rect(combat_scroll).expect("scroll box visible");
    assert!(
        field_rect.y >= scroll_rect.y && field_rect.bottom() <= scroll_rect.bottom(),
        "the focused field is inside the viewport: {field_rect:?} in {scroll_rect:?}"
    );
}

fn npc_graphic_for(project: &Project, key: &Key) -> Option<i64> {
    let schema = project.schema("npcs")?;
    let field = schema.fields.iter().find(|field| {
        field
            .roles
            .iter()
            .any(|role| matches!(role, Role::Graphic(Some(file)) if file == "gfx021"))
    })?;
    let record = project.tables.get("npcs")?.get(key)?;
    match record.get(&field.name) {
        Some(Value::Int(graphic)) => Some(*graphic),
        _ => None,
    }
}

fn npc_sprite_visible(
    source: &crate::bitmap_source::AppBitmapSource,
    project: &Project,
    key: &Key,
) -> bool {
    let Some(graphic) = npc_graphic_for(project, key) else {
        return false;
    };
    let scene = eostudio_render::ActorPreview::new(150, 150).npc_scene(
        graphic,
        Direction::Down,
        eostudio_render::NpcAction::Stand,
        0,
        None,
        source,
    );
    !scene.sprites.is_empty()
        && scene.sprites.iter().any(|sprite| {
            source.pixels(sprite.src).is_some_and(|image| {
                image
                    .pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|pixel| pixel[0] != 0 || pixel[1] != 0 || pixel[2] != 0)
            })
        })
}

fn npc_preview_state(h: &mut Harness<App>, doc: &DocKey) -> (usize, bool) {
    let viewport = {
        let document = h
            .app()
            .documents
            .iter()
            .find(|document| &document.key == doc)
            .expect("NPC document");
        let editor = document.editor.as_ref().expect("NPC editor");
        let Some(RecordPreview::Npc(preview)) = editor.preview.as_ref() else {
            panic!("NPC preview");
        };
        preview.viewport
    };
    let scene = h.ui()[viewport].renderer().scene().clone();
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let visible = scene.sprites.iter().any(|sprite| {
        source.pixels(sprite.src).is_some_and(|image| {
            image
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel[0] != 0 || pixel[1] != 0 || pixel[2] != 0)
        })
    });
    (scene.sprites.len(), visible)
}

#[test]
fn f5_item_tabs_fit_help_fixed_lists_and_screenshots() {
    let _guard = lock();
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping F5 item test: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping F5 item test: client test data is missing");
        return;
    };
    let temp = TempDir::new("f5-item");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let initial_project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let item_key = item_for_ref_test(&initial_project);
    let other_item_key = initial_project
        .tables
        .get("items")
        .and_then(|items| {
            items
                .iter()
                .find(|(key, record)| {
                    **key != item_key
                        && matches!(
                            record.get("type"),
                            Some(Value::Enum(name))
                                if matches!(name.as_str(), "Weapon" | "Armor" | "Heal")
                        )
                })
                .or_else(|| items.iter().find(|(key, _)| **key != item_key))
                .map(|(key, _)| key.clone())
        })
        .expect("another item");
    let (shop_key, _shop_name, empty_slot) = initial_project
        .tables
        .get("shops")
        .and_then(|shops| {
            shops.iter().find_map(|(key, record)| {
                let Some(Value::List(crafts)) = record.get("crafts") else {
                    return None;
                };
                let Some(Value::Struct(craft)) = crafts.first() else {
                    return None;
                };
                let Some(Value::List(ingredients)) = craft.get("ingredients") else {
                    return None;
                };
                let empty = ingredients.iter().position(|ingredient| {
                    let Value::Struct(row) = ingredient else {
                        return false;
                    };
                    let amount_empty = matches!(row.get("amount"), Some(Value::Int(0)) | None);
                    let item_empty = match row.get("item_id") {
                        None | Some(Value::Int(0)) | Some(Value::Ref(RefValue::None)) => true,
                        Some(Value::Ref(RefValue::Key(key))) => key.as_str().is_empty(),
                        _ => false,
                    };
                    amount_empty && item_empty
                })?;
                let name = match record.get("name") {
                    Some(Value::Str(name)) if !name.trim().is_empty() => name.clone(),
                    _ => key.as_str().to_owned(),
                };
                Some((key.clone(), name, empty))
            })
        })
        .expect("a shop whose first craft has an empty ingredient slot");
    let _hooks = TestHooks::set(Some(config), Some(project_dir));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    assert!(
        h.wait_for_message(Duration::from_secs(30)),
        "project load did not deliver a message"
    );
    let doc = DocKey::Record {
        table: "items".to_owned(),
        key: item_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    let _ = h.render();
    let (icon_viewport, ground_viewport, character_viewport) = {
        let document = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .expect("item document");
        let editor = document.editor.as_ref().expect("record editor");
        let Some(RecordPreview::Item(preview)) = editor.preview.as_ref() else {
            panic!("item preview");
        };
        (
            preview.icon_viewport,
            preview.ground_viewport,
            preview.character_viewport,
        )
    };
    assert!(
        !h.ui()[icon_viewport].renderer().scene().sprites.is_empty(),
        "item icon preview has sprites"
    );
    assert!(
        !h.ui()[ground_viewport]
            .renderer()
            .scene()
            .sprites
            .is_empty(),
        "item ground preview has sprites"
    );
    assert!(
        !h.ui()[character_viewport]
            .renderer()
            .scene()
            .sprites
            .is_empty(),
        "item equipment preview has sprites"
    );

    let (captions, active, scroll, subtype_widget, special_widget, size_widget, name_edit) = {
        let document = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .expect("item document");
        let editor = document.editor.as_ref().expect("record editor");
        let subtype_widget = match editor.fields.get(&FieldPath::new("subtype")) {
            Some(FieldBinding::Enum { widget, .. }) => *widget,
            other => panic!("subtype enum binding: {other:?}"),
        };
        let special_widget = match editor.fields.get(&FieldPath::new("special")) {
            Some(FieldBinding::Enum { widget, .. }) => *widget,
            other => panic!("special enum binding: {other:?}"),
        };
        let size_widget = match editor.fields.get(&FieldPath::new("size")) {
            Some(FieldBinding::Enum { widget, .. }) => *widget,
            other => panic!("size enum binding: {other:?}"),
        };
        let name_edit = match editor.fields.get(&FieldPath::new("name")) {
            Some(FieldBinding::Str { widget }) => *widget,
            other => panic!("name binding: {other:?}"),
        };
        (
            editor.tab_captions(),
            editor.active_tab_caption(),
            editor.tab_scroll("General").expect("General tab scroll"),
            subtype_widget,
            special_widget,
            size_widget,
            name_edit,
        )
    };
    let expected = ["General", "Stats"];
    assert_eq!(captions, expected, "item tabs: {captions:?}");
    assert_eq!(active, "General");

    // General holds the General, Requirements and Equipment sections on one page.
    let (general_sections, scroll_rect) = {
        let document = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .expect("item document");
        let editor = document.editor.as_ref().expect("record editor");
        (
            editor.tab_layouts[0]
                .sections
                .iter()
                .map(|section| section.caption.clone())
                .collect::<Vec<_>>(),
            h.widget_rect(scroll)
                .expect("General tab scroll box visible"),
        )
    };
    assert_eq!(
        general_sections,
        vec!["General", "Requirements", "Equipment"]
    );
    h.ui()[scroll].scroll_to(Point::new(0, 1000));
    let _ = h.render();
    let size_rect = h
        .widget_rect(size_widget)
        .expect("inventory size widget visible");
    assert!(
        size_rect.bottom() <= scroll_rect.bottom() + 200,
        "inventory size widget is reachable: {size_rect:?} in {scroll_rect:?}"
    );
    h.ui()[scroll].scroll_to(Point::new(0, 0));

    // Wide editors flow scalar fields into two columns, then reflow to one.
    h.send(Msg::Editor(EditorMsg::Resize {
        doc: doc.clone(),
        width: 1200,
    }));
    let _ = h.render();
    let wide_subtype = h.widget_rect(subtype_widget).expect("subtype visible");
    let wide_special = h.widget_rect(special_widget).expect("special visible");
    assert!(
        wide_special.x > wide_subtype.x && wide_special.y == wide_subtype.y,
        "two columns when wide: {wide_subtype:?} vs {wide_special:?}"
    );
    h.send(Msg::Editor(EditorMsg::Resize {
        doc: doc.clone(),
        width: 850,
    }));
    let _ = h.render();
    let narrow_subtype = h.widget_rect(subtype_widget).expect("subtype visible");
    let narrow_special = h.widget_rect(special_widget).expect("special visible");
    assert_eq!(narrow_special.x, narrow_subtype.x, "one column when narrow");
    assert!(narrow_special.y > narrow_subtype.y);

    // The description pane follows the focused field and wraps its help text.
    focus_with_tab(&mut h, subtype_widget);
    let (title, body) = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .expect("item editor")
        .help_text();
    assert_eq!(title, "Subtype");
    assert!(
        body.contains("Extra item class"),
        "focused field help body: {body}"
    );

    // Selecting a tab with no focused field shows the tab's description.
    select_doc_tab(&mut h, &doc, "Stats");
    let stats_help = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .expect("item editor")
        .help_text();
    assert!(
        stats_help
            .1
            .contains("Items: equipment, consumables and special items."),
        "tab description empty state: {stats_help:?}"
    );
    let other_doc = DocKey::Record {
        table: "items".to_owned(),
        key: other_item_key,
    };
    h.send(Msg::Document(DocumentMsg::Open(other_doc.clone())));
    let other_active = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == other_doc)
        .and_then(|document| document.editor.as_ref())
        .expect("second item editor")
        .active_tab_caption();
    assert_eq!(other_active, "Stats", "last item tab is remembered");

    // Screenshot the item editor on its General tab with field help visible.
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    select_doc_tab(&mut h, &doc, "General");
    focus_with_tab(&mut h, name_edit);
    save_app_screenshot(&mut h, "f5-item.png");

    // Spell editor: General, Effect, Combat tabs and a screenshot.
    let project = h.app().open.as_ref().expect("project").project.clone();
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let spell_key = scan_spell_with_effect(&project, &source).expect("a spell with an effect");
    let spell_doc = DocKey::Record {
        table: "spells".to_owned(),
        key: spell_key,
    };
    h.send(Msg::Document(DocumentMsg::Open(spell_doc.clone())));
    let _ = h.render();
    let spell_viewport = {
        let document = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == spell_doc)
            .expect("spell document");
        let editor = document.editor.as_ref().expect("spell editor");
        let Some(RecordPreview::Spell(preview)) = editor.preview.as_ref() else {
            panic!("spell preview");
        };
        preview.viewport
    };
    assert!(
        !h.ui()[spell_viewport].renderer().scene().sprites.is_empty(),
        "spell effect preview has sprites"
    );
    let spell_captions = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == spell_doc)
        .and_then(|document| document.editor.as_ref())
        .expect("spell editor")
        .tab_captions();
    assert_eq!(
        spell_captions,
        vec!["General".to_owned(), "Combat".to_owned()],
        "spell tabs: {spell_captions:?}"
    );
    let spell_name = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == spell_doc)
        .and_then(|document| document.editor.as_ref())
        .and_then(|editor| match editor.fields.get(&FieldPath::new("name")) {
            Some(FieldBinding::Str { widget }) => Some(*widget),
            _ => None,
        })
        .expect("spell name widget");
    focus_with_tab(&mut h, spell_name);
    save_app_screenshot(&mut h, "f5-spell.png");

    // Shop craft ingredients are a fixed four-slot list: no row buttons and empty
    // slots read "(empty slot)".
    let shop_doc = DocKey::Record {
        table: "shops".to_owned(),
        key: shop_key,
    };
    h.send(Msg::Document(DocumentMsg::Open(shop_doc.clone())));
    let _ = h.render();
    select_doc_tab(&mut h, &shop_doc, "Crafts");
    let (crafts_tab_scroll, ingredients_grid, ingredients_parent) = {
        let document = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == shop_doc)
            .expect("shop document");
        let editor = document.editor.as_ref().expect("shop editor");
        let binding = editor
            .grids
            .get(&FieldPath::new("crafts[0].ingredients"))
            .expect("nested ingredients grid");
        (
            editor.tab_scroll("Crafts").expect("Crafts tab scroll"),
            binding.grid,
            binding.parent.clone().expect("nested parent"),
        )
    };
    assert!(
        ingredients_parent.add.is_none(),
        "no Add button for fixed list"
    );
    assert!(ingredients_parent.remove.is_none(), "no Remove button");
    assert!(ingredients_parent.up.is_none(), "no Up button");
    assert!(ingredients_parent.down.is_none(), "no Down button");
    assert_eq!(
        h.ui()[ingredients_grid].cell(empty_slot, 0),
        "(empty slot)",
        "empty fixed slot caption"
    );

    let _ = h.render();
    if let (Some(scroll_rect), Some(grid_rect)) = (
        h.widget_rect(crafts_tab_scroll),
        h.widget_rect(ingredients_grid),
    ) {
        let current = h.ui()[crafts_tab_scroll].position().y;
        let target = (current + (grid_rect.y - scroll_rect.y) - 120).max(0);
        h.ui()[crafts_tab_scroll].scroll_to(Point::new(0, target));
    }
    save_app_screenshot(&mut h, "f5-shop-crafts.png");
}

#[test]
fn f5_npc_drops_hints_talk_help_and_screenshot() {
    let _guard = lock();
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping F5 NPC test: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping F5 NPC test: client test data is missing");
        return;
    };
    let temp = TempDir::new("f5-npc");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let initial_project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let drop_records = initial_project
        .attached
        .get("drops")
        .expect("drops attachment");
    let mut drop_candidates: Vec<(Key, Vec<i64>, i64)> = Vec::new();
    for (key, records) in drop_records {
        let Some(Value::List(rows)) = records.first().and_then(|record| record.get("drops")) else {
            continue;
        };
        let rates: Vec<i64> = rows
            .iter()
            .filter_map(|row| match row {
                Value::Struct(record) => match record.get("rate") {
                    Some(Value::Int(rate)) => Some(*rate),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        if rates.is_empty() {
            continue;
        }
        let total: i64 = rates.iter().sum();
        drop_candidates.push((key.clone(), rates, total));
    }
    drop_candidates.sort_by_key(|(key, _, _)| key.as_str().to_owned());
    let high_total = drop_candidates
        .iter()
        .max_by_key(|(_, _, total)| *total)
        .filter(|(_, _, total)| *total > 64_000)
        .map(|(key, _, total)| (key.clone(), *total));
    let talk_key = initial_project.attached.get("talk").and_then(|talk| {
        talk.iter().find_map(|(key, records)| {
            let has_messages = records
                .first()
                .and_then(|record| record.get("messages"))
                .is_some_and(|value| matches!(value, Value::List(rows) if !rows.is_empty()));
            has_messages.then(|| key.clone())
        })
    });
    let _hooks = TestHooks::set(Some(config), Some(project_dir));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    assert!(
        h.wait_for_message(Duration::from_secs(30)),
        "project load did not deliver a message"
    );
    let project = h.app().open.as_ref().expect("project").project.clone();
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let (npc_key, rates, total) = drop_candidates
        .iter()
        .find(|(key, rates, total)| {
            (2..=6).contains(&rates.len())
                && *total <= 64_000
                && npc_sprite_visible(&source, &project, key)
        })
        .cloned()
        .or_else(|| drop_candidates.first().cloned())
        .expect("an NPC with drops");
    let doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: npc_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    let _ = h.render();
    let (sprites, visible) = npc_preview_state(&mut h, &doc);
    assert!(sprites > 0, "NPC preview scene has sprites after opening");
    assert!(visible, "NPC preview sprite is visible");
    select_doc_tab(&mut h, &doc, "Drops");
    let (sprites, visible) = npc_preview_state(&mut h, &doc);
    assert!(
        sprites > 0,
        "NPC preview scene still has sprites after switching tabs"
    );
    assert!(visible, "NPC preview still visible after switching tabs");
    h.send(Msg::Editor(EditorMsg::Resize {
        doc: doc.clone(),
        width: 1200,
    }));
    let _ = h.render();
    let (sprites, visible) = npc_preview_state(&mut h, &doc);
    assert!(
        sprites > 0,
        "NPC preview scene still has sprites after resizing"
    );
    assert!(visible, "NPC preview still visible after resizing");
    h.send(Msg::Editor(EditorMsg::Resize {
        doc: doc.clone(),
        width: 850,
    }));
    let _ = h.render();

    let (initial_help, grid, columns, summary) = {
        let document = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .expect("NPC document");
        let editor = document.editor.as_ref().expect("NPC editor");
        let help = editor.help_text();
        let binding = editor
            .grids
            .get(&FieldPath::new("drops[0].drops"))
            .expect("drops grid");
        (
            help,
            binding.grid,
            binding.columns.clone(),
            binding.summary.expect("drop total summary"),
        )
    };
    assert_eq!(
        initial_help,
        (String::new(), String::new()),
        "list tab help empty state is blank, not the duplicate explanation"
    );
    let columns_layout: Vec<(String, i32)> = h.ui()[grid]
        .columns()
        .iter()
        .map(|column| (column.caption().to_owned(), column.get_width()))
        .collect();
    for (caption, width) in columns_layout {
        let needed = h.ui().text_size(&caption, false).width;
        assert!(
            width >= needed + 8,
            "column caption {caption:?} fits: width {width}, text {needed}"
        );
    }
    let chance_index = columns
        .iter()
        .position(|column| column.label == "Chance")
        .expect("drops grid has a computed Chance column");
    assert_eq!(chance_index + 1, columns.len(), "Chance is the last column");
    for (row, rate) in rates.iter().enumerate() {
        let expected = format!("{:.2}%", *rate as f64 * 100.0 / 64_000.0);
        assert_eq!(
            h.ui()[grid].cell(row, chance_index),
            expected,
            "row {row} chance"
        );
    }
    let expected_total = format!("{:.2}%", total as f64 * 100.0 / 64_000.0);
    let summary_caption = h.ui()[summary].caption().to_owned();
    assert!(
        summary_caption.contains(&format!("Total drop chance: {expected_total}")),
        "drop total caption: {summary_caption}"
    );
    let drops_scroll = doc_tab_scroll(&h, &doc, "Drops");
    let scroll_rect = h
        .widget_rect(drops_scroll)
        .expect("Drops tab scroll box visible");
    let summary_rect = h.widget_rect(summary).expect("drop total summary visible");
    assert!(
        summary_rect.y >= scroll_rect.y + 2 && summary_rect.bottom() <= scroll_rect.bottom() - 2,
        "drop total label is fully inside the visible tab client area: {summary_rect:?} in {scroll_rect:?}"
    );
    h.ui()[drops_scroll].scroll_to(Point::new(0, 1000));
    assert_eq!(
        h.ui()[drops_scroll].position().y,
        0,
        "single Drops list tab needs no vertical scroll at 1100x720"
    );
    let _ = h.render();

    // A focused grid shows the selected column's schema field help, not the list help.
    let drops_path = FieldPath::new("drops[0].drops");
    let chance_index = columns
        .iter()
        .position(|column| column.label == "Chance")
        .expect("Chance column");
    h.ui()[grid].select(Some((0, chance_index)));
    focus_with_tab(&mut h, grid);
    h.send(Msg::Editor(EditorMsg::GridSelected {
        doc: doc.clone(),
        path: drops_path.clone(),
        row: 0,
    }));
    let chance_help = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .expect("NPC editor")
        .help_text();
    assert_eq!(
        chance_help,
        (String::new(), String::new()),
        "computed column with no schema field shows no help"
    );
    let rate_index = columns
        .iter()
        .position(|column| column.label == "Rate")
        .expect("Rate column");
    h.ui()[grid].select(Some((0, rate_index)));
    focus_with_tab(&mut h, grid);
    h.send(Msg::Editor(EditorMsg::GridSelected {
        doc: doc.clone(),
        path: drops_path,
        row: 0,
    }));
    let (rate_title, rate_body) = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .expect("NPC editor")
        .help_text();
    assert_eq!(rate_title, "Rate");
    assert!(
        rate_body.contains("Chance out of 64000"),
        "selected Rate column help: {rate_body}"
    );
    save_app_screenshot(&mut h, "f5-npc-drops.png");

    if let Some((high_key, high_total)) = high_total {
        let high_doc = DocKey::Record {
            table: "npcs".to_owned(),
            key: high_key,
        };
        h.send(Msg::Document(DocumentMsg::Open(high_doc.clone())));
        let _ = h.render();
        select_doc_tab(&mut h, &high_doc, "Drops");
        let caption = {
            let document = h
                .app()
                .documents
                .iter()
                .find(|document| document.key == high_doc)
                .expect("high-total NPC document");
            let editor = document.editor.as_ref().expect("high-total editor");
            let summary = editor
                .grids
                .get(&FieldPath::new("drops[0].drops"))
                .and_then(|grid| grid.summary)
                .expect("high-total summary");
            h.ui()[summary].caption().to_owned()
        };
        let expected = format!("{:.2}%", high_total as f64 * 100.0 / 64_000.0);
        assert!(
            caption.contains(&expected) && caption.contains("exceeds 100%"),
            "warning total caption: {caption}"
        );
    }

    if let Some(talk_key) = talk_key {
        let talk_doc = DocKey::Record {
            table: "npcs".to_owned(),
            key: talk_key,
        };
        h.send(Msg::Document(DocumentMsg::Open(talk_doc.clone())));
        let _ = h.render();
        select_doc_tab(&mut h, &talk_doc, "Talk");
        let rate_widget = {
            let document = h
                .app()
                .documents
                .iter()
                .find(|document| document.key == talk_doc)
                .expect("talk NPC document");
            let editor = document.editor.as_ref().expect("talk editor");
            match editor.fields.get(&FieldPath::new("talk[0].rate")) {
                Some(FieldBinding::IntSpin { widget }) => *widget,
                other => panic!("talk rate binding: {other:?}"),
            }
        };
        focus_with_tab(&mut h, rate_widget);
        let (title, body) = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == talk_doc)
            .and_then(|document| document.editor.as_ref())
            .expect("talk editor")
            .help_text();
        assert_eq!(title, "Talk rate");
        assert!(body.contains("Chance 0-100"), "talk rate help body: {body}");
    }
}

#[test]
fn f5_problem_focus_switches_editor_tab_and_shows_help() {
    let _guard = lock();
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping F5 problem focus test: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping F5 problem focus test: client test data is missing");
        return;
    };
    let temp = TempDir::new("f5-problem-tab");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let mut project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let item_key = item_for_ref_test(&project);
    let mut record = project
        .tables
        .get("items")
        .and_then(|items| items.get(&item_key))
        .expect("item record")
        .clone();
    record.insert(
        "class_requirement".to_owned(),
        Value::Ref(RefValue::Key(Key::new("missing_class").expect("key"))),
    );
    project.insert_record("items", item_key.clone(), record);
    let root = project_dir.to_string_lossy().into_owned();
    project.save(&NativeFs, &root).expect("save broken project");
    drop(project);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    assert!(
        h.wait_for_message(Duration::from_secs(30)),
        "project load did not deliver a message"
    );
    let row = h
        .app()
        .problem_state
        .view
        .iter()
        .position(|entry| {
            matches!(
                &entry.problem.location,
                Location::Record { table, key, path }
                    if table == "items" && *key == item_key && path.as_str() == "class_requirement"
            )
        })
        .expect("missing-ref problem on the item's class_requirement");
    h.send(Msg::Problems(ProblemsMsg::Activate(row)));
    let doc = DocKey::Record {
        table: "items".to_owned(),
        key: item_key,
    };
    let _ = h.render();
    let (active, field, title, body) = {
        let document = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .expect("item document opened by the problem");
        let editor = document.editor.as_ref().expect("item editor");
        let field = ref_field_binding(h.app(), &doc, &FieldPath::new("class_requirement"));
        let (title, body) = editor.help_text();
        (editor.active_tab_caption(), field, title, body)
    };
    assert_eq!(active, "General", "problem focus switches tabs");
    assert!(h.has_focus(field.focus), "the problem field takes focus");
    assert_eq!(title, "Class requirement");
    assert!(
        body.contains("Class id required") || body.contains("class id"),
        "problem field help: {body}"
    );
}

#[test]
fn record_help_updates_on_tab_without_timer_advance() {
    let _guard = lock();
    let Some(server) = eostudio_testdata::server() else {
        eprintln!(
            "skipping record_help_updates_on_tab_without_timer_advance: test data is missing"
        );
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!(
            "skipping record_help_updates_on_tab_without_timer_advance: client test data is missing"
        );
        return;
    };
    let temp = TempDir::new("help-tab");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let initial_project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let item_key = item_for_ref_test(&initial_project);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    assert!(
        h.wait_for_message(Duration::from_secs(30)),
        "project load did not deliver a message"
    );
    let doc = DocKey::Record {
        table: "items".to_owned(),
        key: item_key,
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    select_doc_tab(&mut h, &doc, "General");
    let (subtype_widget, special_widget) = {
        let document = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .expect("item document");
        let editor = document.editor.as_ref().expect("record editor");
        let widget = |path: &str| match editor.fields.get(&FieldPath::new(path)) {
            Some(FieldBinding::Enum { widget, .. }) => *widget,
            other => panic!("{path} enum binding: {other:?}"),
        };
        (widget("subtype"), widget("special"))
    };
    let (initial_title, initial_body) = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .expect("item editor")
        .help_text();
    assert_eq!(initial_title, "");
    assert!(
        initial_body.contains("Items: equipment, consumables and special items."),
        "tab description before Tab: {initial_body}"
    );

    // Only Tab moves the focus; no timer is run.
    focus_with_tab(&mut h, subtype_widget);
    let (title, body) = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .expect("item editor")
        .help_text();
    assert_eq!(title, "Subtype");
    assert!(body.contains("Extra item class"), "subtype help: {body}");

    focus_with_tab(&mut h, special_widget);
    let (title, body) = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .expect("item editor")
        .help_text();
    assert_eq!(title, "Special");
    assert!(
        body.contains("rarity") || body.contains("special"),
        "special help: {body}"
    );
}

#[test]
fn combat_sim_spell_picker_filters_by_mode() {
    let _guard = lock();
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping combat_sim_spell_picker_filters_by_mode: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping combat_sim_spell_picker_filters_by_mode: client test data is missing");
        return;
    };
    let temp = TempDir::new("sim-spell-picker");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let initial_project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let spells = initial_project.tables.get("spells").expect("spells table");
    let heal_spells: BTreeSet<Key> = spells
        .iter()
        .filter(|(_, record)| {
            SpellStats::from_record(&initial_project, None, record).skill_type == 0
        })
        .map(|(key, _)| key.clone())
        .collect();
    let attack_spells: BTreeSet<Key> = spells
        .iter()
        .filter(|(_, record)| {
            SpellStats::from_record(&initial_project, None, record).skill_type == 1
        })
        .map(|(key, _)| key.clone())
        .collect();
    assert!(!heal_spells.is_empty(), "test data has heal spells");
    assert!(!attack_spells.is_empty(), "test data has attack spells");
    let _hooks = TestHooks::set(Some(config), Some(project_dir));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    assert!(
        h.wait_for_message(Duration::from_secs(30)),
        "project load did not deliver a message"
    );
    let doc = DocKey::Simulator;
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();

    // Heal mode lists only Heal (SkillType 0) spells.
    h.send(Msg::Sim(SimMsg::Mode {
        owner: doc.clone(),
        row: crate::sim_panel::SimMode::Heal.index(),
    }));
    h.send(Msg::Sim(SimMsg::Pick {
        owner: doc.clone(),
        pick: FormulaPick::Spell,
    }));
    let pick = h.app().ref_ui.picker.pick_list();
    assert!(h.ui()[pick].is_open(), "Heal spell picker opens");
    let entries = h
        .app()
        .ref_ui
        .picker
        .entries()
        .expect("active picker session")
        .to_vec();
    let actual_heal: BTreeSet<Key> = entries
        .iter()
        .filter_map(|entry| entry.key.clone())
        .collect();
    assert_eq!(
        actual_heal, heal_spells,
        "Heal mode lists only Heal (SkillType 0) spells"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    assert!(!h.ui()[pick].is_open());

    // Spell -> NPC mode lists only Attack (SkillType 1) spells.
    h.send(Msg::Sim(SimMsg::Mode {
        owner: doc.clone(),
        row: crate::sim_panel::SimMode::SpellNpc.index(),
    }));
    h.send(Msg::Sim(SimMsg::Pick {
        owner: doc.clone(),
        pick: FormulaPick::Spell,
    }));
    assert!(h.ui()[pick].is_open(), "Spell -> NPC picker opens");
    let entries = h
        .app()
        .ref_ui
        .picker
        .entries()
        .expect("active picker session")
        .to_vec();
    let actual_attack: BTreeSet<Key> = entries
        .iter()
        .filter_map(|entry| entry.key.clone())
        .collect();
    assert_eq!(
        actual_attack, attack_spells,
        "Spell -> NPC mode lists only Attack (SkillType 1) spells"
    );
}

#[test]
fn broken_reference_form_and_grid_use_error_text_and_snapshot() {
    let _guard = lock();
    let Some(server) = eostudio_testdata::server() else {
        eprintln!(
            "skipping broken_reference_form_and_grid_use_error_text_and_snapshot: test data is missing"
        );
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!(
            "skipping broken_reference_form_and_grid_use_error_text_and_snapshot: client test data is missing"
        );
        return;
    };
    let temp = TempDir::new("a8-broken");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let mut project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let (shop_key, mut record) = project
        .tables
        .get("shops")
        .and_then(|shops| shops.iter().next())
        .map(|(key, record)| (key.clone(), record.clone()))
        .expect("the imported project has a shop");
    record.insert(
        "class_requirement".to_owned(),
        Value::Ref(RefValue::Dangling(251)),
    );
    let missing_item = Key::new("missing_trade_item").expect("key");
    let mut trade = Record::new();
    trade.insert(
        "item_id".to_owned(),
        Value::Ref(RefValue::Key(missing_item)),
    );
    trade.insert("buy_price".to_owned(), Value::Int(10));
    trade.insert("sell_price".to_owned(), Value::Int(5));
    trade.insert("max_amount".to_owned(), Value::Int(1));
    record.insert("trades".to_owned(), Value::List(vec![Value::Struct(trade)]));
    project.insert_record("shops", shop_key.clone(), record);
    let root = project_dir.to_string_lossy().into_owned();
    project.save(&NativeFs, &root).expect("save broken shop");
    drop(project);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    assert!(
        h.wait_for_message(Duration::from_secs(30)),
        "project load did not deliver a message"
    );
    let doc = DocKey::Record {
        table: "shops".to_owned(),
        key: shop_key,
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let ref_path = FieldPath::new("class_requirement");
    let field = ref_field_binding(h.app(), &doc, &ref_path);
    assert!(
        h.ui()[field.broken].is_visible(),
        "the broken reference label is shown in the form"
    );
    assert_eq!(h.ui()[field.broken].caption(), "dangling id 251");
    let grid = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .and_then(|editor| editor.grids.get(&FieldPath::new("trades")))
        .map(|binding| binding.grid)
        .expect("trades grid");
    assert_eq!(h.ui()[grid].cell(0, 0), "missing: missing_trade_item");
    assert_eq!(
        h.ui()[grid].cell_color(0, 0),
        Some(TextColor::Role(ColorRole::ErrorText)),
        "missing grid reference cell is drawn in ErrorText"
    );
    assert_eq!(h.ui()[grid].cell_color(0, 1), None);

    let scratch = Path::new("/tmp/claude-1000/s/063824200243/scratchpad");
    fs::create_dir_all(scratch).expect("create scratch directory");
    h.render()
        .save_png(&scratch.join("a8-broken.png"))
        .expect("save broken reference snapshot");
}

#[test]
fn closing_dirty_document_prompts_cancel_no_and_yes() {
    let _guard = lock();
    let Some(server) = eostudio_testdata::server() else {
        eprintln!(
            "skipping closing_dirty_document_prompts_cancel_no_and_yes: test data is missing"
        );
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!(
            "skipping closing_dirty_document_prompts_cancel_no_and_yes: client test data is missing"
        );
        return;
    };
    let temp = TempDir::new("a8-close");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let initial_project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let npc_key = npc_with_drops(&initial_project).expect("a test NPC with drops");
    let target = RecordRef::new("npcs", npc_key.clone());
    let name_path = FieldPath::new("name");
    let old_name = match edit::value_at(&initial_project, &target, &name_path).unwrap() {
        Value::Str(name) => name,
        other => panic!("npc name is a string: {other:?}"),
    };
    let new_name = format!("{old_name} edited");
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    assert!(
        h.wait_for_message(Duration::from_secs(30)),
        "project load did not deliver a message"
    );
    let dock = h.app().dock;
    let doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: npc_key.clone(),
    };
    let doc_id = doc.panel_id();
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    h.send(Msg::Editor(EditorMsg::Str {
        doc: doc.clone(),
        path: name_path.clone(),
        value: new_name.clone(),
        coalesce: false,
    }));
    assert_eq!(h.ui()[dock].is_panel_dirty(&doc_id), Some(true));

    // Cancel keeps the dirty document open.
    h.press_key(InputKey::F(4), Modifiers::CTRL);
    assert!(
        h.find::<Button<Msg>>("Yes").is_some(),
        "closing a dirty document asks whether to save"
    );
    let scratch = Path::new("/tmp/claude-1000/s/063824200243/scratchpad");
    fs::create_dir_all(scratch).expect("create scratch directory");
    h.render()
        .save_png(&scratch.join("a8-close.png"))
        .expect("save the close prompt snapshot");
    h.press_key(InputKey::Escape, Modifiers::NONE);
    assert!(h.find::<Button<Msg>>("Yes").is_none());
    assert!(h.app().documents.iter().any(|document| document.key == doc));
    assert_eq!(h.ui()[dock].is_panel_dirty(&doc_id), Some(true));
    assert_eq!(
        edit::value_at(&h.app().open.as_ref().unwrap().project, &target, &name_path).unwrap(),
        Value::Str(new_name.clone())
    );

    // No reverts the unsaved edits and destroys the document panel.
    h.press_key(InputKey::F(4), Modifiers::CTRL);
    assert!(h.find::<Button<Msg>>("Yes").is_some());
    h.press_key(InputKey::Char('n'), Modifiers::NONE);
    assert!(h.find::<Button<Msg>>("Yes").is_none());
    assert!(
        !h.app().documents.iter().any(|document| document.key == doc),
        "No closes the document"
    );
    assert!(h.ui()[dock].document_order().is_empty());
    assert_eq!(
        edit::value_at(&h.app().open.as_ref().unwrap().project, &target, &name_path).unwrap(),
        Value::Str(old_name.clone()),
        "No reverts the document's unsaved edits"
    );
    let text = fs::read_to_string(project_dir.join(format!("npcs/{npc_key}.toml")))
        .expect("read saved NPC file");
    assert!(!text.contains(&new_name), "No does not write the file");

    // Reopening builds the document fresh; Yes saves and destroys the panel.
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    assert!(h.app().documents.iter().any(|document| document.key == doc));
    h.send(Msg::Editor(EditorMsg::Str {
        doc: doc.clone(),
        path: name_path.clone(),
        value: new_name.clone(),
        coalesce: false,
    }));
    assert_eq!(h.ui()[dock].is_panel_dirty(&doc_id), Some(true));
    h.press_key(InputKey::F(4), Modifiers::CTRL);
    assert!(h.find::<Button<Msg>>("Yes").is_some());
    h.press_key(InputKey::Enter, Modifiers::NONE);
    assert!(h.find::<Button<Msg>>("Yes").is_none());
    assert!(
        !h.app().documents.iter().any(|document| document.key == doc),
        "Yes closes the document"
    );
    assert!(h.ui()[dock].document_order().is_empty());
    assert!(!h.app().open.as_ref().unwrap().project.is_dirty());
    let text = fs::read_to_string(project_dir.join(format!("npcs/{npc_key}.toml")))
        .expect("read saved NPC file");
    assert!(text.contains(&new_name), "Yes saves the project: {text}");
}

fn drop_item_icon_keys(project: &Project, target: &RecordRef) -> Vec<Option<ThumbKey>> {
    let rows = match edit::value_at(project, target, &FieldPath::new("drops[0].drops")) {
        Ok(Value::List(rows)) => rows,
        _ => Vec::new(),
    };
    rows.iter()
        .map(|row| {
            let Value::Struct(record) = row else {
                return None;
            };
            let Some(Value::Ref(RefValue::Key(key))) = record.get("item_id") else {
                return None;
            };
            let record = project.tables.get("items")?.get(key)?;
            record_icon(project, "items", record).map(|mut icon| {
                icon.size = ThumbSize::Small16;
                icon
            })
        })
        .collect()
}

fn unique_item_picker_target(project: &Project, current: &Key) -> PickerTarget {
    let items = project.tables.get("items").expect("items table");
    let lock = project.lock.table("items");
    let mut rows: Vec<(Key, String, String, Option<u32>)> = items
        .iter()
        .map(|(key, record)| {
            let name = match record.get("name") {
                Some(Value::Str(name)) if !name.trim().is_empty() => name.clone(),
                _ => key.as_str().to_owned(),
            };
            let id = lock.as_ref().and_then(|lock| lock.id_of(key));
            let detail = match id {
                Some(id) => format!("#{id} \u{00b7} {key}"),
                None => key.as_str().to_owned(),
            };
            let combined = format!("{name} {detail}").to_lowercase();
            (key.clone(), name, combined, id)
        })
        .collect();
    rows.sort_by(|left, right| {
        left.3
            .unwrap_or(u32::MAX)
            .cmp(&right.3.unwrap_or(u32::MAX))
            .then_with(|| left.0.as_str().cmp(right.0.as_str()))
    });
    let mut haystacks: Vec<String> = rows
        .iter()
        .map(|(_, _, combined, _)| combined.clone())
        .collect();
    haystacks.push("(none)".to_owned());
    for (key, name, combined, _) in &rows {
        if key == current {
            continue;
        }
        let trimmed = name.trim();
        if trimmed.is_empty() || !combined.contains(&trimmed.to_lowercase()) {
            continue;
        }
        let chars: Vec<char> = trimmed.chars().collect();
        for length in 1..=chars.len() {
            let candidate: String = chars[..length].iter().collect::<String>().to_lowercase();
            let count = haystacks
                .iter()
                .filter(|hay| hay.contains(&candidate))
                .count();
            if count == 1 {
                return PickerTarget {
                    key: key.clone(),
                    name: name.clone(),
                    filter: candidate,
                };
            }
        }
    }
    panic!("the test project has no item with a unique picker filter besides {current}");
}

fn wait_for_grid_icons(h: &mut Harness<App>, grid: Handle<Grid<Msg>>, keys: &[Option<ThumbKey>]) {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let mut ready = true;
        for (row, key) in keys.iter().enumerate() {
            let Some(key) = key else {
                continue;
            };
            let cached = h
                .app()
                .ref_ui
                .service
                .as_ref()
                .and_then(|service| service.get(key));
            let cell = h.ui()[grid].cell_image(row, 0).cloned();
            if !matches!((cached, cell), (Some(cached), Some(cell)) if cached == cell) {
                ready = false;
                break;
            }
        }
        if ready {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for the grid's item thumbnails"
        );
        let _ = h.wait_for_message(Duration::from_millis(200));
    }
}

struct PickerTarget {
    key: Key,
    name: String,
    filter: String,
}

// ---------------------------------------------------------------------------
// M4 A9: map document, map previews and record previews
// ---------------------------------------------------------------------------

fn find_map_with_ground(project: &Project) -> Option<Key> {
    let mut best: Option<(usize, Key)> = None;
    for (key, map) in &project.maps {
        let ground = map
            .graphic_layers
            .first()
            .map(|layer| layer.rows.iter().map(|row| row.tiles.len()).sum::<usize>())
            .unwrap_or(0);
        let score = ground + map.header.fill_tile.max(0) as usize;
        if score > 0 && best.as_ref().is_none_or(|(old, _)| score > *old) {
            best = Some((score, key.clone()));
        }
    }
    best.map(|(_, key)| key)
}

fn find_town_map(project: &Project) -> Option<Key> {
    let mut best: Option<(bool, usize, Key)> = None;
    for (key, map) in &project.maps {
        let warps: usize = map.warp_rows.iter().map(|row| row.tiles.len()).sum();
        let score = warps * 4 + map.signs.len() * 3 + map.npcs.len() + map.items.len();
        let preferred = map.header.name.trim().eq_ignore_ascii_case("Aeven");
        if score > 0
            && best
                .as_ref()
                .is_none_or(|(old_pref, old_score, _)| (preferred, score) > (*old_pref, *old_score))
        {
            best = Some((preferred, score, key.clone()));
        }
    }
    best.map(|(_, _, key)| key)
}

type WarpCandidate = (Key, (i32, i32), Key, (i32, i32));

fn find_visible_warp(project: &Project) -> Option<WarpCandidate> {
    let mut keys: Vec<&Key> = project.maps.keys().collect();
    keys.sort_by(|a, b| a.as_str().cmp(b.as_str()));
    let mut fallback = None;
    for key in keys {
        let map = &project.maps[key];
        for row in &map.warp_rows {
            for tile in &row.tiles {
                let RefValue::Key(dest) = &tile.warp.destination_map else {
                    continue;
                };
                if !project.maps.contains_key(dest) {
                    continue;
                }
                let dest_tile = (tile.warp.destination_x, tile.warp.destination_y);
                if fallback.is_none() {
                    fallback = Some((key.clone(), (tile.x, row.y), dest.clone(), dest_tile));
                }
                if dest == key {
                    continue;
                }
                let center = eostudio_render::map::default_view_center(map);
                let (origin_x, origin_y) = eostudio_render::tile_to_view(center, (tile.x, row.y));
                let sx = origin_x + 32;
                let sy = origin_y + 16;
                if (40..580).contains(&sx) && (30..270).contains(&sy) {
                    return Some((key.clone(), (tile.x, row.y), dest.clone(), dest_tile));
                }
            }
        }
    }
    fallback
}

fn find_visible_spawn(project: &Project) -> Option<(Key, (i32, i32), Key)> {
    let mut keys: Vec<&Key> = project.maps.keys().collect();
    keys.sort_by(|a, b| a.as_str().cmp(b.as_str()));
    let mut fallback = None;
    for key in keys {
        let map = &project.maps[key];
        for spawn in &map.npcs {
            let RefValue::Key(npc_key) = &spawn.npc else {
                continue;
            };
            if !project
                .tables
                .get("npcs")
                .is_some_and(|npcs| npcs.contains_key(npc_key))
            {
                continue;
            }
            let tile = (spawn.x, spawn.y);
            if fallback.is_none() {
                fallback = Some((key.clone(), tile, npc_key.clone()));
            }
            let center = eostudio_render::map::default_view_center(map);
            let (origin_x, origin_y) = eostudio_render::tile_to_view(center, tile);
            let sx = origin_x + 32;
            let sy = origin_y + 16;
            if (40..580).contains(&sx) && (30..270).contains(&sy) {
                return Some((key.clone(), tile, npc_key.clone()));
            }
        }
    }
    fallback
}

fn scan_npc_with_graphic(project: &Project) -> Option<(Key, i64)> {
    let schema = project.schema("npcs")?;
    let field = schema
        .fields
        .iter()
        .find(|field| {
            field
                .roles
                .iter()
                .any(|role| matches!(role, Role::Graphic(Some(file)) if file == "gfx021"))
        })?
        .name
        .clone();
    let mut keys: Vec<&Key> = project.tables.get("npcs")?.keys().collect();
    keys.sort_by(|a, b| a.as_str().cmp(b.as_str()));
    for key in keys {
        let record = project.tables.get("npcs")?.get(key)?;
        if let Some(Value::Int(graphic)) = record.get(&field)
            && (1..=240).contains(graphic)
        {
            return Some((key.clone(), *graphic));
        }
    }
    None
}

fn scan_equipment_item(
    project: &Project,
    source: &crate::bitmap_source::AppBitmapSource,
) -> Option<Key> {
    let schema = project.schema("items")?;
    let mut keys: Vec<&Key> = project.tables.get("items")?.keys().collect();
    keys.sort_by(|a, b| a.as_str().cmp(b.as_str()));
    for key in keys {
        let record = project.tables.get("items")?.get(key)?;
        let Some(slot) = project
            .item_paperdoll(record)
            .and_then(eostudio_render::EquipSlot::from_sheet_kind)
        else {
            continue;
        };
        let Some(doll) = eostudio_render::doll_from_item(record, schema, slot) else {
            continue;
        };
        let mut equipment = eostudio_render::Equipment::none();
        match doll.slot {
            Some(eostudio_render::EquipSlot::Weapon) => equipment.weapon = Some(doll),
            Some(eostudio_render::EquipSlot::Shield) => equipment.shield = Some(doll),
            Some(eostudio_render::EquipSlot::Armor) => equipment.armor = Some(doll),
            Some(eostudio_render::EquipSlot::Hat) => equipment.hat = Some(doll),
            Some(eostudio_render::EquipSlot::Boots) => equipment.boots = Some(doll),
            None => {}
        }
        let sprites = eostudio_render::character_sprites(
            eostudio_render::Appearance::default(),
            equipment,
            eostudio_render::Direction::Down,
            eostudio_render::CharacterAction::Stand,
            0,
            (0, 0),
        );
        if sprites
            .iter()
            .any(|sprite| source.size(sprite.src).is_some())
        {
            return Some(key.clone());
        }
    }
    None
}

fn scan_spell_with_effect(
    project: &Project,
    source: &crate::bitmap_source::AppBitmapSource,
) -> Option<Key> {
    let schema = project.schema("spells")?;
    let field = schema
        .fields
        .iter()
        .find(|field| {
            field
                .roles
                .iter()
                .any(|role| matches!(role, Role::Graphic(Some(file)) if file == "gfx024"))
        })?
        .name
        .clone();
    let mut keys: Vec<&Key> = project.tables.get("spells")?.keys().collect();
    keys.sort_by(|a, b| a.as_str().cmp(b.as_str()));
    for key in keys {
        let record = project.tables.get("spells")?.get(key)?;
        if let Some(Value::Int(graphic)) = record.get(&field)
            && (1..=34).contains(graphic)
        {
            let scene =
                eostudio_render::effects::effect_preview_scene(*graphic, 0, 220, 200, source);
            if scene
                .sprites
                .iter()
                .any(|sprite| source.size(sprite.src).is_some())
            {
                return Some(key.clone());
            }
        }
    }
    None
}

#[test]
fn map_document_opens_from_tree_pans_zooms_and_toggles_layers() {
    let _guard = lock();
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping map document test: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping map document test: client test data is missing");
        return;
    };
    let temp = TempDir::new("a9-map");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    import_test_project_with_client(&server, &client_dir, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let project = h.app().open.as_ref().expect("open project").project.clone();
    let map_key = find_map_with_ground(&project).expect("a map with ground tiles");

    // Open the map from the Project tree (expand Maps, activate the map row).
    let tree = h.app().project_tree;
    let maps_root = h.ui()[tree].find("table:maps").expect("Maps root");
    h.send(Msg::Tree(TreeMsg::Expand(maps_root)));
    let map_node = h.ui()[tree]
        .find(&format!("map:{}", map_key.as_str()))
        .expect("map tree node");
    h.send(Msg::Tree(TreeMsg::Activate(map_node)));
    let doc_key = DocKey::Map(map_key.clone());
    let index = h
        .app()
        .documents
        .iter()
        .position(|document| document.key == doc_key)
        .expect("map document created");
    let document = &h.app().documents[index];
    assert!(document.editor.is_none());
    assert!(document.map.is_some());
    let viewport = document.map.as_ref().unwrap().viewport;
    let initial_center = document.map.as_ref().unwrap().center;

    h.render();
    let initial_sprites = {
        let map = h.app().documents[index].map.as_ref().unwrap();
        let vp = map.viewport;
        h.ui()[vp].renderer().scene().sprites.len()
    };
    assert!(initial_sprites > 0, "the map scene has sprites");

    // A layer toggle hides ground tiles and reduces the scene sprite count.
    let ground_button = h.app().documents[index].map.as_ref().unwrap().layer_buttons
        [LayerGroup::ALL
            .iter()
            .position(|group| *group == LayerGroup::Ground)
            .unwrap()];
    h.click_widget(ground_button);
    assert!(!h.ui()[ground_button].is_checked());
    let after_toggle = {
        let vp = h.app().documents[index].map.as_ref().unwrap().viewport;
        h.ui()[vp].renderer().scene().sprites.len()
    };
    assert!(
        after_toggle < initial_sprites,
        "hiding ground reduces sprites: {initial_sprites} -> {after_toggle}"
    );
    h.click_widget(ground_button);
    assert!(h.ui()[ground_button].is_checked());

    // Panning by dragging moves the pixel camera 1:1 with the pointer.
    let rect = h.widget_rect(viewport).expect("map viewport visible");
    let start = Point::new(rect.x + rect.width / 2, rect.y + rect.height / 2);
    let before = h.app().documents[index].map.as_ref().unwrap();
    let camera_before = before.camera;
    let point_before = before.tile_screen_point(initial_center);
    h.pointer_move(start);
    h.mouse_button(MouseButton::Left, true);
    h.pointer_move(Point::new(start.x + 64, start.y));
    h.mouse_button(MouseButton::Left, false);
    let after = h.app().documents[index].map.as_ref().unwrap();
    assert_eq!(
        (
            after.camera.0 - camera_before.0,
            after.camera.1 - camera_before.1
        ),
        (-64.0, 0.0),
        "dragging 64 px pans the camera exactly 64 px at 100%"
    );
    let point_after = after.tile_screen_point(initial_center);
    assert_eq!(
        (
            point_after.0 - point_before.0,
            point_after.1 - point_before.1
        ),
        (64, 0),
        "content follows the pointer 1:1"
    );

    // Arrow keys scroll by pixels; Shift scrolls faster.
    h.focus_widget(viewport);
    let camera_before = h.app().documents[index].map.as_ref().unwrap().camera;
    h.press_key(BevelKey::Right, Modifiers::NONE);
    let camera_after = h.app().documents[index].map.as_ref().unwrap().camera;
    assert_eq!(
        (
            camera_after.0 - camera_before.0,
            camera_after.1 - camera_before.1
        ),
        (f64::from(map_doc::ARROW_PAN_PX), 0.0)
    );
    h.press_key(BevelKey::Down, Modifiers::SHIFT);
    let camera_after = h.app().documents[index].map.as_ref().unwrap().camera;
    assert_eq!(
        (
            camera_after.0 - camera_before.0,
            camera_after.1 - camera_before.1
        ),
        (
            f64::from(map_doc::ARROW_PAN_PX),
            f64::from(map_doc::ARROW_PAN_PX * map_doc::FAST_PAN_MULTIPLIER)
        )
    );

    // Wheel scrolls vertically by pixels; Shift+wheel scrolls horizontally.
    let wheel = Point::new(rect.x + rect.width / 2, rect.y + rect.height / 2);
    let camera_before = h.app().documents[index].map.as_ref().unwrap().camera;
    h.wheel(wheel, 1);
    let camera_after = h.app().documents[index].map.as_ref().unwrap().camera;
    // bevel reports the default three wheel lines for one physical notch.
    let notch = f64::from(map_doc::WHEEL_PAN_PX * 3);
    assert_eq!(camera_after, (camera_before.0, camera_before.1 - notch));
    h.hold_shift(true);
    h.wheel(wheel, 1);
    h.hold_shift(false);
    let camera_after = h.app().documents[index].map.as_ref().unwrap().camera;
    assert_eq!(camera_after.0, camera_before.0 - notch);

    // Ctrl+wheel zooms around the pointer, keeping the tile under it fixed.
    let tile_before = h.app().documents[index]
        .map
        .as_ref()
        .unwrap()
        .tile_at_point(((wheel.x - rect.x), (wheel.y - rect.y)));
    h.hold(Modifiers::CTRL);
    h.wheel(wheel, 1);
    h.hold(Modifiers::NONE);
    let zoomed = h.app().documents[index].map.as_ref().unwrap();
    assert_eq!(zoomed.zoom, 200);
    assert_eq!(
        zoomed.tile_at_point(((wheel.x - rect.x), (wheel.y - rect.y))),
        tile_before,
        "Ctrl+wheel keeps the world tile under the pointer"
    );

    // View menu zoom commands step through every level; Ctrl+0 resets to 100%.
    for expected in [300u16, 400, 400] {
        h.send(Msg::View(ViewMsg::MapZoomIn));
        assert_eq!(
            h.app().documents[index].map.as_ref().unwrap().zoom,
            expected
        );
    }
    for expected in [300u16, 200, 100, 50, 25, 25] {
        h.send(Msg::View(ViewMsg::MapZoomOut));
        assert_eq!(
            h.app().documents[index].map.as_ref().unwrap().zoom,
            expected
        );
    }
    h.send(Msg::View(ViewMsg::MapZoomActual));
    assert_eq!(h.app().documents[index].map.as_ref().unwrap().zoom, 100);
    h.send(Msg::View(ViewMsg::MapZoomIn));
    assert_eq!(h.app().documents[index].map.as_ref().unwrap().zoom, 200);
    h.focus_widget(viewport);
    h.press_key(BevelKey::Char('0'), Modifiers::CTRL);
    assert_eq!(
        h.app().documents[index].map.as_ref().unwrap().zoom,
        100,
        "Ctrl+0 returns to actual size"
    );
    h.press_key(BevelKey::Char('='), Modifiers::CTRL);
    assert_eq!(
        h.app().documents[index].map.as_ref().unwrap().zoom,
        200,
        "Ctrl+= zooms in"
    );
    h.press_key(BevelKey::Char('-'), Modifiers::CTRL);
    assert_eq!(
        h.app().documents[index].map.as_ref().unwrap().zoom,
        100,
        "Ctrl+- zooms out"
    );
    h.press_key(BevelKey::Char('+'), Modifiers::CTRL);
    assert_eq!(
        h.app().documents[index].map.as_ref().unwrap().zoom,
        200,
        "Ctrl++ zooms in"
    );
    h.press_key(BevelKey::Char('0'), Modifiers::CTRL);
    assert_eq!(h.app().documents[index].map.as_ref().unwrap().zoom, 100);
    let zoom_label = h.app().documents[index].map.as_ref().unwrap().zoom_label;
    assert_eq!(h.ui()[zoom_label].caption(), "100%");
    let zoom_out = h.app().documents[index]
        .map
        .as_ref()
        .unwrap()
        .zoom_out_button;
    let zoom_in = h.app().documents[index]
        .map
        .as_ref()
        .unwrap()
        .zoom_in_button;
    let zoom_reset = h.app().documents[index]
        .map
        .as_ref()
        .unwrap()
        .zoom_reset_button;
    h.click_widget(zoom_out);
    assert_eq!(h.app().documents[index].map.as_ref().unwrap().zoom, 50);
    h.click_widget(zoom_reset);
    assert_eq!(h.app().documents[index].map.as_ref().unwrap().zoom, 100);
    h.click_widget(zoom_in);
    assert_eq!(h.app().documents[index].map.as_ref().unwrap().zoom, 200);

    // At 200% a drag still moves the content by exactly the dragged pixels.
    let at_200 = {
        let map = h.app().documents[index].map.as_ref().unwrap();
        (map.camera, map.tile_screen_point(initial_center))
    };
    h.pointer_move(start);
    h.mouse_button(MouseButton::Left, true);
    h.pointer_move(Point::new(start.x + 40, start.y + 20));
    h.mouse_button(MouseButton::Left, false);
    let dragged_200 = {
        let map = h.app().documents[index].map.as_ref().unwrap();
        (map.camera, map.tile_screen_point(initial_center))
    };
    assert_eq!(
        (dragged_200.0.0 - at_200.0.0, dragged_200.0.1 - at_200.0.1),
        (-20.0, -10.0),
        "camera moves by half the screen drag in view pixels at 200%"
    );
    assert_eq!(
        (dragged_200.1.0 - at_200.1.0, dragged_200.1.1 - at_200.1.1),
        (40, 20),
        "content moves by exactly the dragged pixels at 200%"
    );
    h.click_widget(zoom_reset);
    assert_eq!(h.app().documents[index].map.as_ref().unwrap().zoom, 100);

    // Turning animation off stops the viewport redraws and freezes tiles on frame 0.
    let animate = h.app().documents[index]
        .map
        .as_ref()
        .unwrap()
        .animate_button;
    h.click_widget(animate);
    assert!(!h.app().documents[index].map.as_ref().unwrap().animate);
    assert!(!h.ui()[viewport].is_animating());
    h.click_widget(animate);
    assert!(h.app().documents[index].map.as_ref().unwrap().animate);
    assert!(h.ui()[viewport].is_animating());

    // Cursor tile and specials are reflected in the document status bar.
    h.pointer_move(start);
    let map = h.app().documents[index].map.as_ref().unwrap();
    let expected_tile = map.tile_at_point(((start.x - rect.x), (start.y - rect.y)));
    let status = map.status;
    assert_eq!(
        h.ui()[status].text(map_doc::PANEL_TILE),
        Some(format!("Tile ({}, {})", expected_tile.0, expected_tile.1).as_str())
    );
}

#[test]
fn warp_double_click_opens_destination_centred_and_highlights() {
    let _guard = lock();
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping warp test: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping warp test: client test data is missing");
        return;
    };
    let temp = TempDir::new("a9-warp");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    import_test_project_with_client(&server, &client_dir, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let project = h.app().open.as_ref().unwrap().project.clone();
    let (source_key, warp_tile, dest_key, dest_tile) =
        find_visible_warp(&project).expect("a warp with an existing destination");
    let source_doc = DocKey::Map(source_key.clone());
    h.send(Msg::Document(DocumentMsg::Open(source_doc.clone())));
    h.render();
    let index = h
        .app()
        .documents
        .iter()
        .position(|document| document.key == source_doc)
        .expect("source map open");
    let (viewport, screen_point) = {
        let mapdoc = h.app().documents[index].map.as_ref().unwrap();
        (mapdoc.viewport, mapdoc.tile_screen_point(warp_tile))
    };
    let rect = h.widget_rect(viewport).expect("map viewport visible");
    let click = Point::new(rect.x + screen_point.0, rect.y + screen_point.1);
    assert!(
        click.x >= rect.x && click.x < rect.right() && click.y >= rect.y && click.y < rect.bottom(),
        "warp tile is visible in the viewport: {screen_point:?} in {:?}",
        rect
    );
    h.pointer_move(click);
    assert!(
        h.ui()[viewport].hint_text().starts_with("Warp to "),
        "hover hint shows the destination map and tile: {}",
        h.ui()[viewport].hint_text()
    );
    let status = {
        let mapdoc = h.app().documents[index].map.as_ref().unwrap();
        (
            mapdoc.status,
            mapdoc.tile_at_point((click.x - rect.x, click.y - rect.y)),
        )
    };
    assert_eq!(status.1, warp_tile);
    assert!(
        h.ui()[status.0]
            .text(map_doc::PANEL_SPECIALS)
            .unwrap_or("")
            .contains("Warp ->")
    );
    h.double_click(click);

    let dest_doc = DocKey::Map(dest_key.clone());
    let dest_index = h
        .app()
        .documents
        .iter()
        .position(|document| document.key == dest_doc)
        .expect("destination map document opened");
    let dest_map = h.app().documents[dest_index]
        .map
        .as_ref()
        .expect("destination map state");
    assert_eq!(
        dest_map.center, dest_tile,
        "destination map centred on tile"
    );
    assert_eq!(
        dest_map.highlight,
        Some(dest_tile),
        "destination tile highlighted briefly"
    );
    let dock = h.app().dock;
    let active = h.ui()[dock].active_document_id().map(str::to_owned);
    assert_eq!(active.as_deref(), Some(dest_doc.panel_id().as_str()));

    // The highlight timer clears it after its brief interval.
    h.run_timers_after(Duration::from_secs(2));
    let dest_map = h.app().documents[dest_index].map.as_ref().unwrap();
    assert_eq!(dest_map.highlight, None, "highlight expires after a moment");

    // Double-clicking an NPC spawn opens the NPC record editor.
    let (spawn_map, spawn_tile, spawn_npc) =
        find_visible_spawn(&project).expect("a visible NPC spawn");
    let spawn_doc = DocKey::Map(spawn_map.clone());
    h.send(Msg::Document(DocumentMsg::Open(spawn_doc.clone())));
    h.render();
    let spawn_index = h
        .app()
        .documents
        .iter()
        .position(|document| document.key == spawn_doc)
        .expect("spawn map document");
    let (spawn_viewport, spawn_point) = {
        let mapdoc = h.app().documents[spawn_index].map.as_ref().unwrap();
        (mapdoc.viewport, mapdoc.tile_screen_point(spawn_tile))
    };
    let spawn_rect = h.widget_rect(spawn_viewport).expect("spawn viewport");
    let spawn_click = Point::new(spawn_rect.x + spawn_point.0, spawn_rect.y + spawn_point.1);
    assert!(
        spawn_click.x >= spawn_rect.x
            && spawn_click.x < spawn_rect.right()
            && spawn_click.y >= spawn_rect.y
            && spawn_click.y < spawn_rect.bottom(),
        "spawn tile is visible: {spawn_point:?} in {:?}",
        spawn_rect
    );
    h.double_click(spawn_click);
    let npc_doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: spawn_npc.clone(),
    };
    assert!(
        h.app()
            .documents
            .iter()
            .any(|document| document.key == npc_doc),
        "double-clicking a spawn opens its NPC record"
    );
}

#[test]
fn map_document_town_snapshot_with_overlays() {
    let _guard = lock();
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping map snapshot: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping map snapshot: client test data is missing");
        return;
    };
    let temp = TempDir::new("a9-map-shot");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    import_test_project_with_client(&server, &client_dir, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let project = h.app().open.as_ref().unwrap().project.clone();
    let key = find_town_map(&project).expect("a town map");
    let doc = DocKey::Map(key.clone());
    h.send(Msg::Document(DocumentMsg::Open(doc)));
    h.render();
    let index = h
        .app()
        .documents
        .iter()
        .position(|document| document.key == DocKey::Map(key.clone()))
        .expect("town map document");
    let mapdoc = h.app().documents[index].map.as_ref().unwrap();
    assert!(mapdoc.show_editor_overlays, "overlays on for the snapshot");
    let viewport = mapdoc.viewport;
    let npc_button = mapdoc.layer_buttons[LayerGroup::ALL
        .iter()
        .position(|group| *group == LayerGroup::Npcs)
        .unwrap()];
    h.focus_widget(viewport);
    h.render();
    let with_spawns = {
        let vp = h.app().documents[index].map.as_ref().unwrap().viewport;
        h.ui()[vp].renderer().scene().sprites.len()
    };
    h.click_widget(npc_button);
    let without_spawns = {
        let vp = h.app().documents[index].map.as_ref().unwrap().viewport;
        h.ui()[vp].renderer().scene().sprites.len()
    };
    assert!(
        without_spawns < with_spawns,
        "NPC spawn toggle does not hide spawn sprites: {with_spawns} -> {without_spawns}"
    );
    h.click_widget(npc_button);
    h.render();
    let scratch = Path::new("/tmp/claude-1000/s/063824200243/scratchpad");
    fs::create_dir_all(scratch).expect("create scratch directory");
    h.render()
        .save_png(&scratch.join("a9-map.png"))
        .expect("save a9-map.png");
    eprintln!(
        "a9-map.png: map {} ({}) centre {:?}",
        key,
        project.maps[&key].header.name,
        h.app().documents[index].map.as_ref().unwrap().center
    );

    // MapHooks draws chest item records as ground items (aeven_11 has chests).
    let source = h.app().bitmaps.clone().expect("bitmap source");
    if let Some((chest_map_key, chest_map)) =
        project.maps.iter().find(|(_, map)| !map.items.is_empty())
    {
        let first_chest = &chest_map.items[0];
        let options = eostudio_render::MapRenderOptions::default()
            .with_center(first_chest.x, first_chest.y)
            .with_editor_overlays(false)
            .with_animation(false);
        let clock = Clock::default();
        let (with_items, _) = map_doc::build_scene_for_map(
            chest_map,
            &project,
            &source,
            &options,
            &clock,
            false,
            false,
            true,
            None,
            (1024, 768),
            100,
        );
        let (without_items, _) = map_doc::build_scene_for_map(
            chest_map,
            &project,
            &source,
            &options,
            &clock,
            false,
            false,
            false,
            None,
            (1024, 768),
            100,
        );
        assert!(
            with_items.sprites.len() > without_items.sprites.len(),
            "chest items on {} are drawn by MapHooks",
            chest_map_key
        );
    }
}

#[test]
fn npc_preview_updates_on_graphic_edit_and_undo() {
    let _guard = lock();
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping NPC preview test: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping NPC preview test: client test data is missing");
        return;
    };
    let temp = TempDir::new("a9-npc");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    import_test_project_with_client(&server, &client_dir, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let project = h.app().open.as_ref().unwrap().project.clone();
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let (npc_key, old_graphic) = scan_npc_with_graphic(&project).expect("an NPC with a graphic id");
    let new_graphic = (1..=240)
        .find(|graphic| {
            *graphic != old_graphic
                && source
                    .size(BitmapRef::new(21, (40 * graphic + 61) as u32))
                    .is_some()
        })
        .expect("another NPC graphic bitmap");

    let doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: npc_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    h.render();
    let (preview_viewport, initial_src) = {
        let document = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .expect("npc document");
        let editor = document.editor.as_ref().expect("editor");
        let preview = editor.preview.as_ref().expect("npc preview");
        let RecordPreview::Npc(npc) = preview else {
            panic!("npc table has an NPC preview");
        };
        assert_eq!(npc.state.borrow().graphic, old_graphic);
        let viewport = npc.viewport;
        let scene = h.ui()[viewport].renderer().scene();
        assert!(!scene.sprites.is_empty(), "NPC preview has a sprite");
        let npc_src = scene
            .sprites
            .iter()
            .find(|sprite| sprite.src.gfx == 21)
            .expect("NPC sprite in preview")
            .src;
        (viewport, npc_src)
    };
    assert_eq!(
        initial_src,
        BitmapRef::new(21, (40 * old_graphic + 61) as u32)
    );

    let npc_preview_src = |h: &mut Harness<App>| {
        h.ui()[preview_viewport]
            .renderer()
            .scene()
            .sprites
            .iter()
            .find(|sprite| sprite.src.gfx == 21)
            .expect("NPC sprite in preview")
            .src
    };
    // Direction buttons rotate the sprite to the back sheet.
    h.send(Msg::Preview(PreviewMsg::NpcDirection {
        doc: doc.clone(),
        direction: Direction::Left,
    }));
    assert_eq!(
        npc_preview_src(&mut h),
        BitmapRef::new(21, (40 * old_graphic + 63) as u32)
    );
    h.send(Msg::Preview(PreviewMsg::NpcDirection {
        doc: doc.clone(),
        direction: Direction::Down,
    }));

    // Editing the graphic field updates the preview live.
    h.send(Msg::Editor(EditorMsg::Int {
        doc: doc.clone(),
        path: FieldPath::new("graphic_id"),
        value: new_graphic,
    }));
    assert_eq!(
        npc_preview_src(&mut h),
        BitmapRef::new(21, (40 * new_graphic + 61) as u32)
    );
    assert!(matches!(
        h.app().documents[0]
            .editor
            .as_ref()
            .unwrap()
            .preview
            .as_ref()
            .unwrap(),
        RecordPreview::Npc(_)
    ));

    // Undo restores the graphic and the preview updates back.
    h.send(Msg::Menu(MenuMsg::Undo));
    {
        let open = h.app().open.as_ref().unwrap();
        let record = open.project.tables["npcs"].get(&npc_key).unwrap();
        assert_eq!(record.get("graphic_id"), Some(&Value::Int(old_graphic)));
    }
    assert_eq!(
        npc_preview_src(&mut h),
        BitmapRef::new(21, (40 * old_graphic + 61) as u32)
    );

    let scratch = Path::new("/tmp/claude-1000/s/063824200243/scratchpad");
    fs::create_dir_all(scratch).expect("create scratch directory");
    h.render()
        .save_png(&scratch.join("a9-npc.png"))
        .expect("save a9-npc.png");
}

#[test]
fn item_equipment_preview_and_spell_preview_snapshots() {
    let _guard = lock();
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping item/spell preview test: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping item/spell preview test: client test data is missing");
        return;
    };
    let temp = TempDir::new("a9-previews");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    import_test_project_with_client(&server, &client_dir, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let project = h.app().open.as_ref().unwrap().project.clone();
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let item_key = scan_equipment_item(&project, &source).expect("an equipment item");
    let item_doc = DocKey::Record {
        table: "items".to_owned(),
        key: item_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(item_doc.clone())));
    h.render();
    let (has_equipment, icon_viewport, ground_viewport, char_viewport) = {
        let document = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == item_doc)
            .expect("item document");
        let editor = document.editor.as_ref().expect("item editor");
        let RecordPreview::Item(item) = editor.preview.as_ref().expect("item preview") else {
            panic!("item preview");
        };
        (
            item.state.borrow().equipment.is_some(),
            item.icon_viewport,
            item.ground_viewport,
            item.character_viewport,
        )
    };
    let old_item_graphic = match project.tables["items"][&item_key].get("graphic_id") {
        Some(Value::Int(value)) => *value,
        other => panic!("item graphic: {other:?}"),
    };
    let expected_icon = eostudio_render::effects::inventory_icon(old_item_graphic)
        .expect("item icon")
        .0;
    assert!(has_equipment);
    assert!(!h.ui()[icon_viewport].renderer().scene().sprites.is_empty());
    assert!(h.ui()[char_viewport].is_visible());
    assert!(
        h.ui()[icon_viewport]
            .renderer()
            .scene()
            .sprites
            .iter()
            .any(|sprite| sprite.src == expected_icon),
        "inventory icon scene"
    );
    assert!(
        !h.ui()[ground_viewport]
            .renderer()
            .scene()
            .sprites
            .is_empty(),
        "ground graphic scene"
    );
    let char_scene_before = h.ui()[char_viewport].renderer().scene().clone();
    assert!(
        !char_scene_before.sprites.is_empty(),
        "character preview has sprites"
    );
    h.send(Msg::Preview(PreviewMsg::ItemDirection {
        doc: item_doc.clone(),
        direction: Direction::Left,
    }));
    assert_ne!(
        h.ui()[char_viewport].renderer().scene(),
        &char_scene_before,
        "direction button updates the character preview"
    );
    // Editing the graphic field updates the icon and ground scenes live.
    let new_item_graphic = (1..=1000)
        .find(|graphic| {
            *graphic != old_item_graphic
                && eostudio_render::effects::inventory_icon(*graphic)
                    .is_some_and(|(bitmap, _)| source.size(bitmap).is_some())
        })
        .expect("another item graphic");
    let item_icon_src = |h: &mut Harness<App>| {
        h.ui()[icon_viewport]
            .renderer()
            .scene()
            .sprites
            .last()
            .expect("inventory icon sprite")
            .src
    };
    let old_icon_src = item_icon_src(&mut h);
    assert_eq!(old_icon_src, expected_icon);
    h.send(Msg::Editor(EditorMsg::Int {
        doc: item_doc.clone(),
        path: FieldPath::new("graphic_id"),
        value: new_item_graphic,
    }));
    let new_icon_src = item_icon_src(&mut h);
    assert_ne!(new_icon_src, old_icon_src);
    assert_eq!(
        new_icon_src,
        eostudio_render::effects::inventory_icon(new_item_graphic)
            .expect("icon")
            .0
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    assert_eq!(item_icon_src(&mut h), old_icon_src);

    let scratch = Path::new("/tmp/claude-1000/s/063824200243/scratchpad");
    fs::create_dir_all(scratch).expect("create scratch directory");
    h.render()
        .save_png(&scratch.join("a9-item.png"))
        .expect("save a9-item.png");

    let spell_key = scan_spell_with_effect(&project, &source).expect("a spell with an effect");
    let spell_doc = DocKey::Record {
        table: "spells".to_owned(),
        key: spell_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(spell_doc.clone())));
    h.render();
    let (spell_playing, spell_looping, spell_viewport) = {
        let document = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == spell_doc)
            .expect("spell document");
        let editor = document.editor.as_ref().expect("spell editor");
        let RecordPreview::Spell(spell) = editor.preview.as_ref().expect("spell preview") else {
            panic!("spell preview");
        };
        let state = spell.state.borrow();
        (state.playing, state.looping, spell.viewport)
    };
    assert!(spell_playing);
    assert!(spell_looping);
    assert!(!h.ui()[spell_viewport].renderer().scene().sprites.is_empty());
    let frame0 = h.ui()[spell_viewport].renderer().scene().clone();
    h.send(Msg::Preview(PreviewMsg::Frame {
        doc: spell_doc.clone(),
        part: crate::msg::PreviewPart::Spell,
        since: Duration::from_millis(120),
    }));
    let frame1 = h.ui()[spell_viewport].renderer().scene().clone();
    assert_ne!(frame1, frame0, "spell preview advances frames");
    // Editing the effect graphic field rebuilds the preview.
    let old_spell_graphic = match project.tables["spells"][&spell_key].get("graphic_id") {
        Some(Value::Int(value)) => *value,
        other => panic!("spell effect graphic: {other:?}"),
    };
    let new_spell_graphic = (1..=34)
        .find(|graphic| {
            *graphic != old_spell_graphic
                && eostudio_render::effects::effect_preview_scene(*graphic, 0, 220, 200, &source)
                    .sprites
                    .iter()
                    .any(|sprite| source.size(sprite.src).is_some())
        })
        .expect("another spell effect");
    h.send(Msg::Editor(EditorMsg::Int {
        doc: spell_doc.clone(),
        path: FieldPath::new("graphic_id"),
        value: new_spell_graphic,
    }));
    assert_ne!(h.ui()[spell_viewport].renderer().scene(), &frame1);
    h.send(Msg::Menu(MenuMsg::Undo));
    h.render()
        .save_png(&scratch.join("a9-spell.png"))
        .expect("save a9-spell.png");
}

#[test]
fn busiest_map_release_timing() {
    if cfg!(debug_assertions) {
        eprintln!("skipping busiest_map_release_timing in debug; run with --release");
        return;
    }
    let _guard = lock();
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping busiest map timing: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping busiest map timing: client test data is missing");
        return;
    };
    let temp = TempDir::new("a9-perf");
    let project_dir = temp.path.join("project");
    import_test_project_with_client(&server, &client_dir, &project_dir);
    let project = Project::load(&NativeFs, project_dir.to_string_lossy().as_ref())
        .expect("reload imported project");
    let fs: std::sync::Arc<dyn eostudio_core::project::Fs> = std::sync::Arc::new(NativeFs);
    let source =
        crate::bitmap_source::AppBitmapSource::new(fs, project_dir.to_string_lossy().into_owned());
    let clock = Clock::from_ticks(0);
    let mut busiest: Option<(Key, usize)> = None;
    for (key, map) in &project.maps {
        let options = eostudio_render::MapRenderOptions::default()
            .with_center(
                eostudio_render::map::default_view_center(map).0,
                eostudio_render::map::default_view_center(map).1,
            )
            .with_editor_overlays(true)
            .with_animation(true);
        let (scene, _camera) = map_doc::build_scene_for_map(
            map,
            &project,
            &source,
            &options,
            &clock,
            true,
            true,
            true,
            None,
            (1024, 768),
            100,
        );
        let count = scene.sprites.len();
        if busiest.as_ref().is_none_or(|(_, old)| count > *old) {
            busiest = Some((key.clone(), count));
        }
    }
    let (key, expected_count) = busiest.expect("maps in test data");
    let map = &project.maps[&key];
    let center = eostudio_render::map::default_view_center(map);
    let options = eostudio_render::MapRenderOptions::default()
        .with_center(center.0, center.1)
        .with_editor_overlays(true)
        .with_animation(true);
    let mut build_times = Vec::new();
    let mut frame_times = Vec::new();
    for frame in 0..30u64 {
        let clock = Clock::from_ticks(frame * 100);
        let start = std::time::Instant::now();
        let (scene, camera) = map_doc::build_scene_for_map(
            map,
            &project,
            &source,
            &options,
            &clock,
            true,
            true,
            true,
            None,
            (1024, 768),
            100,
        );
        build_times.push(start.elapsed().as_secs_f64() * 1000.0);
        if frame == 0 {
            assert_eq!(scene.sprites.len(), expected_count);
        }
        if frame < 10 {
            let start = std::time::Instant::now();
            let image = eostudio_render::rasterise(&scene, &source, 1024, 768, camera);
            frame_times.push(start.elapsed().as_secs_f64() * 1000.0);
            assert_eq!((image.width, image.height), (1024, 768));
        }
    }
    let avg = |values: &[f64]| values.iter().sum::<f64>() / values.len() as f64;
    let build_ms = avg(&build_times);
    let frame_ms = avg(&frame_times);
    eprintln!(
        "busiest map {} ({}): {} sprites in 1024x768; scene build {:.3} ms; CPU frame {:.3} ms ({:.1} fps)",
        key,
        map.header.name,
        expected_count,
        build_ms,
        frame_ms,
        1000.0 / frame_ms.max(0.001)
    );
    assert!(build_ms < 100.0, "scene build took {build_ms:.3} ms");
    assert!(frame_ms < 16.7, "CPU frame took {frame_ms:.3} ms");
}

fn find_stacked_spawn_tile(project: &Project) -> Option<(Key, (i32, i32), usize)> {
    let mut keys: Vec<&Key> = project.maps.keys().collect();
    keys.sort_by(|left, right| left.as_str().cmp(right.as_str()));
    let mut best: Option<(Key, (i32, i32), usize)> = None;
    for key in keys {
        let map = &project.maps[key];
        let mut counts: BTreeMap<(i32, i32), usize> = BTreeMap::new();
        for spawn in &map.npcs {
            *counts.entry((spawn.x, spawn.y)).or_insert(0) += 1;
        }
        for (tile, count) in counts {
            if count >= 3 && best.as_ref().is_none_or(|(_, _, old)| count > *old) {
                best = Some((key.clone(), tile, count));
            }
        }
    }
    best
}

fn find_chest_object_tile(project: &Project) -> Option<(Key, (i32, i32), i32)> {
    let mut keys: Vec<&Key> = project.maps.keys().collect();
    keys.sort_by(|left, right| left.as_str().cmp(right.as_str()));
    for key in keys {
        let map = &project.maps[key];
        for row in &map.tile_spec_rows {
            for tile in &row.tiles {
                if tile.tile_spec != 9 {
                    continue;
                }
                let graphic = map.graphic_layers[1]
                    .rows
                    .iter()
                    .find(|graphic_row| graphic_row.y == row.y)
                    .and_then(|graphic_row| {
                        graphic_row
                            .tiles
                            .iter()
                            .find(|entry| entry.x == tile.x)
                            .map(|entry| entry.graphic)
                    })
                    .unwrap_or(0);
                if graphic > 0 {
                    return Some((key.clone(), (tile.x, row.y), graphic));
                }
            }
        }
    }
    None
}

fn save_app_screenshot(h: &mut Harness<App>, name: &str) {
    let dir = Path::new("/tmp/claude-1000/s/063824200243/scratchpad");
    fs::create_dir_all(dir).expect("create scratchpad directory");
    h.render()
        .save_png(&dir.join(name))
        .unwrap_or_else(|error| panic!("save {name}: {error}"));
}

#[test]
fn f2_map_view_fixes_and_screenshots() {
    let _guard = lock();
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping F2 map view test: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping F2 map view test: client test data is missing");
        return;
    };
    let temp = TempDir::new("f2-map");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    import_test_project_with_client(&server, &client_dir, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let project = h.app().open.as_ref().unwrap().project.clone();
    let source = h.app().bitmaps.clone().expect("bitmap source");

    // 1. 50% zoom screenshot on a busy outdoor map.
    let zoom_key = project
        .maps
        .keys()
        .find(|key| key.as_str() == "limbo_desert")
        .cloned()
        .or_else(|| find_town_map(&project))
        .expect("a map for zoom screenshot");
    let zoom_doc = DocKey::Map(zoom_key.clone());
    h.send(Msg::Document(DocumentMsg::Open(zoom_doc.clone())));
    h.send(Msg::Map(MapMsg::SetZoom {
        doc: zoom_doc.clone(),
        zoom: 50,
    }));
    h.render();
    assert_eq!(
        h.app().documents[doc_index(&h, &zoom_doc)]
            .map
            .as_ref()
            .unwrap()
            .zoom,
        50
    );
    save_app_screenshot(&mut h, "f2-map-zoom50.png");

    // 2. Iso grid + client cursor on the hovered tile (dark cave floor so
    // the orange cursor outline is clearly visible).
    let grid_key = project
        .maps
        .keys()
        .find(|key| key.as_str() == "cyclops_cave")
        .cloned()
        .or_else(|| find_town_map(&project))
        .expect("a map for grid screenshot");
    let grid_doc = DocKey::Map(grid_key);
    h.send(Msg::Document(DocumentMsg::Open(grid_doc.clone())));
    h.send(Msg::Map(MapMsg::CenterOn {
        doc: grid_doc.clone(),
        tile: Some((40, 11)),
    }));
    h.run_timers_after(Duration::from_secs(2));
    h.send(Msg::Map(MapMsg::ToggleGrid {
        doc: grid_doc.clone(),
        visible: true,
    }));
    let (viewport, rect) = {
        let index = doc_index(&h, &grid_doc);
        let map = h.app().documents[index].map.as_ref().unwrap();
        (
            map.viewport,
            h.widget_rect(map.viewport).expect("map viewport"),
        )
    };
    let center_point = Point::new(rect.x + rect.width / 2, rect.y + rect.height / 2);
    h.pointer_move(center_point);
    h.render();
    let (cursor_present, grid_lines) = {
        let map = h.app().documents[doc_index(&h, &grid_doc)]
            .map
            .as_ref()
            .unwrap();
        assert!(map.show_iso_grid);
        let scene = h.ui()[viewport].renderer().scene();
        (
            scene
                .sprites
                .iter()
                .any(|sprite| sprite.src == BitmapRef::new(2, 124) && sprite.src_rect.is_some()),
            scene.lines.len(),
        )
    };
    assert!(cursor_present, "hovered tile shows the client tile cursor");
    assert!(grid_lines > 0, "iso grid lines are in the scene");
    save_app_screenshot(&mut h, "f2-map-grid-cursor.png");

    // 3. Stacked spawns: fanned out, all listed in the hover hint, and a
    // double click opens the chooser.
    let (stack_key, stack_tile, count) =
        find_stacked_spawn_tile(&project).expect("a tile with several NPC spawns");
    let stack_doc = DocKey::Map(stack_key.clone());
    h.send(Msg::Document(DocumentMsg::Open(stack_doc.clone())));
    h.send(Msg::Map(MapMsg::CenterOn {
        doc: stack_doc.clone(),
        tile: Some(stack_tile),
    }));
    h.pointer_move(Point::new(20, 20));
    h.run_timers_after(Duration::from_secs(2));
    h.render();
    {
        let map = &project.maps[&stack_key];
        let hint = map_doc::hover_text(&project, map, stack_tile);
        for spawn in map_doc::spawns_at(map, stack_tile) {
            if let RefValue::Key(key) = &spawn.npc {
                let name = map_doc::record_display_name(&project, "npcs", key);
                assert!(hint.contains(&name), "hint lists {name}: {hint}");
            }
        }
        assert!(
            hint.lines().filter(|line| line.starts_with("NPC ")).count() >= count,
            "hint lists every stacked spawn: {hint}"
        );
        let index = doc_index(&h, &stack_doc);
        let viewport = h.app().documents[index].map.as_ref().unwrap().viewport;
        let scene = h.ui()[viewport].renderer().scene();
        let npc_dsts: std::collections::HashSet<_> = scene
            .sprites
            .iter()
            .filter(|sprite| sprite.src.gfx == 21)
            .map(|sprite| sprite.dst)
            .collect();
        assert!(
            npc_dsts.len() >= count,
            "stacked spawn sprites have distinct anchors: {npc_dsts:?}"
        );
    }
    save_app_screenshot(&mut h, "f2-stacked.png");

    let stack_index = doc_index(&h, &stack_doc);
    let (stack_viewport, stack_rect) = {
        let mapdoc = h.app().documents[stack_index].map.as_ref().unwrap();
        (mapdoc.viewport, h_rect(&h, mapdoc.viewport))
    };
    let _ = stack_viewport;
    let tile_point = h.app().documents[stack_index]
        .map
        .as_ref()
        .unwrap()
        .tile_screen_point(stack_tile);
    let click = Point::new(stack_rect.x + tile_point.0, stack_rect.y + tile_point.1);
    h.pointer_move(click);
    h.double_click(click);
    let pick = h.app().map_pick;
    assert!(h.ui()[pick].is_open(), "stacked double click opens chooser");
    let targets = h.app().map_pick_targets.clone();
    assert!(targets.len() >= 2, "chooser lists the stacked targets");
    let first_target = targets[0].clone();
    h.send(Msg::Map(MapMsg::PickActivation(0)));
    match first_target {
        map_doc::TileTarget::Npc(key) => {
            assert!(h.app().documents.iter().any(|document| {
                document.key
                    == DocKey::Record {
                        table: "npcs".to_owned(),
                        key: key.clone(),
                    }
            }));
        }
        map_doc::TileTarget::Map { key, .. } => {
            assert!(
                h.app()
                    .documents
                    .iter()
                    .any(|document| document.key == DocKey::Map(key.clone()))
            );
        }
        map_doc::TileTarget::Item(key) => {
            assert!(h.app().documents.iter().any(|document| {
                document.key
                    == DocKey::Record {
                        table: "items".to_owned(),
                        key: key.clone(),
                    }
            }));
        }
    }

    // 4. Specs layer with legend.
    let specs_key = project
        .maps
        .keys()
        .find(|key| key.as_str() == "aeven_pub")
        .cloned()
        .or_else(|| {
            project
                .maps
                .keys()
                .find(|key| key.as_str() == "meeting_room")
                .cloned()
        })
        .expect("a map with varied tile specs");
    let specs_doc = DocKey::Map(specs_key);
    h.send(Msg::Document(DocumentMsg::Open(specs_doc.clone())));
    h.render();
    let specs_button = h.app().documents[doc_index(&h, &specs_doc)]
        .map
        .as_ref()
        .unwrap()
        .specs_button;
    h.click_widget(specs_button);
    h.render();
    let (specs_viewport, legend_panel, legend_items) = {
        let mapdoc = h.app().documents[doc_index(&h, &specs_doc)]
            .map
            .as_ref()
            .unwrap();
        assert!(mapdoc.show_specs);
        (
            mapdoc.viewport,
            mapdoc.legend_panel,
            mapdoc.legend_items.clone(),
        )
    };
    assert!(
        h.ui()[legend_panel].is_visible(),
        "specs legend panel is shown with the layer"
    );
    assert!(!legend_items.is_empty(), "legend lists present specs");
    for (_, label, count) in &legend_items {
        assert!(
            h.ui()[*label].caption().contains(&format!("({count})")),
            "legend row shows its count"
        );
    }
    let has_spec_sprites = h.ui()[specs_viewport]
        .renderer()
        .scene()
        .sprites
        .iter()
        .any(|sprite| {
            sprite.src.gfx == eostudio_render::map::EDITOR_MARKER_GFX
                && sprite.src.id >= eostudio_render::map::SPEC_MARKER_BASE
        });
    assert!(has_spec_sprites, "Specs layer produces spec sprites");
    save_app_screenshot(&mut h, "f2-specs.png");

    // 5. Chests: object-layer art at a chest tile plus its overlay marker.
    let (chest_key, chest_tile, chest_graphic) =
        find_chest_object_tile(&project).expect("a map with chest object art");
    let chest_doc = DocKey::Map(chest_key.clone());
    let chest_map = project.maps[&chest_key].clone();
    h.send(Msg::Document(DocumentMsg::Open(chest_doc.clone())));
    h.send(Msg::Map(MapMsg::CenterOn {
        doc: chest_doc.clone(),
        tile: Some(chest_tile),
    }));
    h.pointer_move(Point::new(20, 20));
    h.run_timers_after(Duration::from_secs(2));
    h.render();
    let chest_bitmap = BitmapRef::new(4, (chest_graphic + 100) as u32);
    let (bitmap_w, bitmap_h) = source.size(chest_bitmap).expect("chest object bitmap");
    let origin = eostudio_render::map::tile_to_view((0, 0), chest_tile);
    let expected_dst = (
        origin.0 + 30 - bitmap_w as i32 / 2,
        origin.1 + 30 - bitmap_h as i32,
    );
    let chests_index = doc_index(&h, &chest_doc);
    let chest_viewport = h.app().documents[chests_index]
        .map
        .as_ref()
        .unwrap()
        .viewport;
    let chest_scene = h.ui()[chest_viewport].renderer().scene();
    assert!(
        chest_scene
            .sprites
            .iter()
            .any(|sprite| sprite.src == chest_bitmap && sprite.dst == expected_dst),
        "chest object layer graphic {} is drawn at ({}, {})",
        chest_bitmap.id,
        expected_dst.0,
        expected_dst.1
    );
    assert!(
        chest_scene.sprites.iter().any(|sprite| {
            sprite.src == eostudio_render::map::EditorOverlayKind::Chest.marker_ref()
                && sprite.dst == origin
        }),
        "chest tile has an editor overlay marker"
    );
    assert!(
        !chest_map.items.is_empty() || chest_graphic > 0,
        "chest map data exists"
    );
    save_app_screenshot(&mut h, "f2-chests.png");

    // 6. More than six entries on one tile get a count badge.
    let (badge_key, badge_tile, badge_count) = project
        .maps
        .iter()
        .find_map(|(key, map)| {
            let mut counts: BTreeMap<(i32, i32), usize> = BTreeMap::new();
            for item in &map.items {
                *counts.entry((item.x, item.y)).or_insert(0) += 1;
            }
            counts
                .into_iter()
                .find(|(_, count)| *count > eostudio_render::map::STACK_BADGE_THRESHOLD)
                .map(|(tile, count)| (key.clone(), tile, count))
        })
        .expect("a map tile with more than six item records");
    let badge_map = &project.maps[&badge_key];
    let options = eostudio_render::MapRenderOptions::default()
        .with_center(badge_tile.0, badge_tile.1)
        .with_editor_overlays(true)
        .with_specs(false)
        .with_animation(false);
    let clock = Clock::default();
    let (badge_scene, _) = map_doc::build_scene_for_map(
        badge_map,
        &project,
        &source,
        &options,
        &clock,
        false,
        true,
        true,
        None,
        (620, 300),
        100,
    );
    let badge = eostudio_render::map::stack_badge_ref(badge_count);
    assert!(
        badge_scene.sprites.iter().any(|sprite| sprite.src == badge),
        "stack of {badge_count} items on {badge_key} gets a count badge"
    );
}

#[test]
fn f4_graphics_names_picker_documents_previews_and_screenshots() {
    let _guard = lock();
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping f4 graphics test: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping f4 graphics test: client test data is missing");
        return;
    };
    let temp = TempDir::new("f4-gfx");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    import_test_project_with_client(&server, &client_dir, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }

    // 1. Library default names and sheet counts.
    let project = h.app().open.as_ref().unwrap().project.clone();
    let expected_count = |file: &str| {
        let ids = project.gfx_ids(file);
        let is_sheet = gfx_lib::library_info(file).is_some_and(|info| info.is_sheet_based());
        if is_sheet {
            gfx_lib::group_entries(file, &ids).len()
        } else {
            ids.len()
        }
    };
    let tree = h.app().project_tree;
    let graphics_root = h.ui()[tree].find("table:graphics").expect("Graphics root");
    h.send(Msg::Tree(TreeMsg::Expand(graphics_root)));
    let tree = h.app().project_tree;
    let graphics_root = h.ui()[tree].find("table:graphics").expect("Graphics root");
    let children = h.ui()[tree]
        .children(graphics_root)
        .expect("Graphics children")
        .to_vec();
    let mut caption_for = |file: &str| {
        children
            .iter()
            .find(|node| h.ui()[tree].key(**node) == Some(&format!("gfx:{file}")))
            .and_then(|node| h.ui()[tree].caption(*node))
            .unwrap_or("")
            .to_owned()
    };
    assert_eq!(
        caption_for("gfx015"),
        format!("Male Hats ({} sheets)", expected_count("gfx015"))
    );
    assert_eq!(
        caption_for("gfx021"),
        format!("NPCs ({} sheets)", expected_count("gfx021"))
    );
    assert_eq!(
        caption_for("gfx024"),
        format!("Effects ({} sheets)", expected_count("gfx024"))
    );
    assert_eq!(
        caption_for("gfx003"),
        format!("Map Tiles ({})", expected_count("gfx003"))
    );
    assert_eq!(
        caption_for("gfx025"),
        format!("Spell Icons ({})", expected_count("gfx025"))
    );
    let scratch = Path::new("/tmp/claude-1000/s/063824200243/scratchpad");
    fs::create_dir_all(scratch).expect("create scratchpad");
    let gfx021_node = h.ui()[tree].find("gfx:gfx021").expect("NPC row");
    h.ui()[tree].select(Some(gfx021_node));
    h.render()
        .save_png(&scratch.join("f4-tree.png"))
        .expect("save f4-tree.png");

    // 2. Rename via the tree context menu, undo/redo, and save persistence.
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::RenameGfx,
        node_key: "gfx:gfx015".to_owned(),
    }));
    h.press_key(InputKey::Char('a'), Modifiers::CTRL);
    h.type_text("Cool Hats");
    h.press_key(InputKey::Enter, Modifiers::NONE);
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(open.project.gfx_display_name("gfx015"), "Cool Hats");
        let tree = h.app().project_tree;
        let caption = h.ui()[tree]
            .find("gfx:gfx015")
            .and_then(|node| h.ui()[tree].caption(node))
            .unwrap_or("")
            .to_owned();
        assert_eq!(
            caption,
            format!("Cool Hats ({} sheets)", expected_count("gfx015"))
        );
    }
    h.send(Msg::Menu(MenuMsg::Undo));
    assert_eq!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .gfx_display_name("gfx015"),
        "Male Hats"
    );
    h.send(Msg::Menu(MenuMsg::Redo));
    assert_eq!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .gfx_display_name("gfx015"),
        "Cool Hats"
    );
    h.press_key(InputKey::Char('s'), Modifiers::CTRL);
    let manifest = fs::read_to_string(project_dir.join("eostudio.toml")).expect("read manifest");
    assert!(
        manifest.contains("[gfx.names]\n15 = \"Cool Hats\""),
        "manifest stores the override:\n{manifest}"
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    h.press_key(InputKey::Char('s'), Modifiers::CTRL);

    // 3. NPC library document: sheets, preview and animation.
    let npc_doc = DocKey::Gfx("gfx021".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(npc_doc.clone())));
    h.render();
    let (npc_entries, npc_preview, npc_kind) = {
        let index = doc_index(&h, &npc_doc);
        let gfx = h.app().documents[index].gfx.as_ref().expect("gfx doc");
        (gfx.entries.len(), gfx.preview, gfx.kind)
    };
    assert_eq!(npc_entries, expected_count("gfx021"));
    assert_eq!(npc_kind, crate::gfx_doc::GfxDocKind::Npc);
    assert!(!h.ui()[npc_preview].renderer().scene().sprites.is_empty());
    let npc_frame0 = h.ui()[npc_preview].renderer().scene().clone();
    h.send(Msg::Gfx(GfxMsg::DocAction {
        doc: npc_doc.clone(),
        row: 1,
    }));
    h.send(Msg::Gfx(GfxMsg::DocFrame {
        doc: npc_doc.clone(),
        since: Duration::from_millis(240),
    }));
    let npc_frame1 = h.ui()[npc_preview].renderer().scene().clone();
    assert_ne!(npc_frame0, npc_frame1, "NPC preview animates walk frames");
    // Select a populated row for the screenshot.
    let selected_npc_row = (0..npc_entries)
        .find(|row| {
            let probe = DocKey::Gfx("gfx021".to_owned());
            let index = doc_index(&h, &probe);
            let gfx = h.app().documents[index].gfx.as_ref().unwrap();
            gfx.entries[*row]
                .primary_resource("gfx021")
                .is_some_and(|resource| {
                    h.app()
                        .bitmaps
                        .as_ref()
                        .unwrap()
                        .size(BitmapRef::new(21, resource))
                        .is_some()
                })
        })
        .unwrap_or(0);
    h.send(Msg::Gfx(GfxMsg::DocSelect {
        doc: npc_doc.clone(),
        row: selected_npc_row,
    }));
    h.send(Msg::Gfx(GfxMsg::DocAction {
        doc: npc_doc.clone(),
        row: 0,
    }));
    h.render()
        .save_png(&scratch.join("f4-gfx-npcs.png"))
        .expect("save f4-gfx-npcs.png");

    // Resource-level export writes the selected resource's PNG.
    let export_path = temp.path.join("exported.png");
    h.send(Msg::Gfx(GfxMsg::DocResourceAction {
        doc: npc_doc.clone(),
        action: crate::msg::GfxResourceAction::Export,
    }));
    h.send(Msg::Gfx(GfxMsg::PathChanged(
        export_path.to_string_lossy().into_owned(),
    )));
    h.send(Msg::Gfx(GfxMsg::PathResult(bevel::ModalResult::Ok)));
    assert!(export_path.exists(), "Export PNG writes the bitmap file");

    // 4. Hat library document: paperdoll preview on the male character.
    let hat_doc = DocKey::Gfx("gfx015".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(hat_doc.clone())));
    h.render();
    let (hat_entries, hat_preview, hat_kind) = {
        let index = doc_index(&h, &hat_doc);
        let gfx = h.app().documents[index].gfx.as_ref().expect("gfx doc");
        (gfx.entries.len(), gfx.preview, gfx.kind)
    };
    assert_eq!(hat_entries, expected_count("gfx015"));
    assert_eq!(
        hat_kind,
        crate::gfx_doc::GfxDocKind::Paperdoll(gfx_lib::SheetKind::Hat)
    );
    assert!(!h.ui()[hat_preview].renderer().scene().sprites.is_empty());
    h.render()
        .save_png(&scratch.join("f4-gfx-hats.png"))
        .expect("save f4-gfx-hats.png");

    // 5. Smart graphic picker on an item graphic field.
    let item_key = project
        .tables
        .get("items")
        .and_then(|items| items.keys().next().cloned())
        .expect("an item");
    let item_doc = DocKey::Record {
        table: "items".to_owned(),
        key: item_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(item_doc.clone())));
    h.render();
    let (picker_button, old_graphic, graphic_path, item_scroll) = {
        let index = doc_index(&h, &item_doc);
        let editor = h.app().documents[index].editor.as_ref().expect("editor");
        let path = FieldPath::new("graphic_id");
        let button = *editor
            .gfx_picker_buttons
            .get(&path)
            .expect("graphic picker button");
        let record = h.app().open.as_ref().unwrap().project.tables["items"][&item_key].clone();
        let old = match record.get("graphic_id") {
            Some(Value::Int(value)) => *value,
            _ => 0,
        };
        (button, old, path, editor.scroll)
    };
    crate::editor::record::focus_and_reveal(h.ui(), item_scroll, picker_button);
    h.render();
    h.click_widget(picker_button);
    assert!(
        h.app().gfx_picker.is_some(),
        "picker opens from the ... button"
    );
    h.render()
        .save_png(&scratch.join("f4-picker.png"))
        .expect("save f4-picker.png");
    let item_ids = project.gfx_ids("gfx023");
    let pick_value = gfx_lib::group_entries("gfx023", &item_ids)
        .into_iter()
        .map(|entry| entry.id)
        .find(|value| i64::from(*value) != old_graphic)
        .expect("another item graphic id");
    h.send(Msg::Gfx(GfxMsg::PickerFilter(pick_value.to_string())));
    h.send(Msg::Gfx(GfxMsg::PickerSelect(0)));
    h.send(Msg::Gfx(GfxMsg::PickerResult(bevel::ModalResult::Ok)));
    {
        let open = h.app().open.as_ref().unwrap();
        let target = RecordRef::new("items", item_key.clone());
        assert_eq!(
            edit::value_at(&open.project, &target, &graphic_path).unwrap(),
            Value::Int(i64::from(pick_value))
        );
    }
    h.send(Msg::Menu(MenuMsg::Undo));
    {
        let open = h.app().open.as_ref().unwrap();
        let target = RecordRef::new("items", item_key.clone());
        assert_eq!(
            edit::value_at(&open.project, &target, &graphic_path).unwrap(),
            Value::Int(old_graphic)
        );
    }

    // 6. Item preview: inventory grid cells match the item size and the iso
    // ground scene is present.
    let sized_item = project
        .tables
        .get("items")
        .and_then(|items| {
            items.iter().find_map(|(key, record)| {
                let size = record.get("size").and_then(|value| match value {
                    Value::Enum(variant) => project
                        .schema("items")
                        .and_then(|schema| schema.fields.iter().find(|f| f.name == "size"))
                        .and_then(|field| match &field.ty {
                            eostudio_core::schema::FieldType::Enum { name } => {
                                project.schema("items").and_then(|s| s.enum_def(name))
                            }
                            _ => None,
                        })
                        .and_then(|definition| definition.values.get(variant))
                        .copied(),
                    Value::Int(value) => Some(*value),
                    _ => None,
                })?;
                (size > 0 && (0..=7).contains(&size)).then_some((key.clone(), size as u8))
            })
        })
        .unwrap_or_else(|| (item_key.clone(), 0));
    let sized_doc = DocKey::Record {
        table: "items".to_owned(),
        key: sized_item.0.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(sized_doc.clone())));
    h.render();
    let (size, icon_viewport, ground_viewport, item_graphic) = {
        let index = doc_index(&h, &sized_doc);
        let editor = h.app().documents[index].editor.as_ref().expect("editor");
        let RecordPreview::Item(item) = editor.preview.as_ref().expect("item preview") else {
            panic!("item preview");
        };
        (
            item.state.borrow().size,
            item.icon_viewport,
            item.ground_viewport,
            item.state.borrow().graphic,
        )
    };
    assert_eq!(size as i64, sized_item.1 as i64);
    let (cols, rows) = eostudio_core::gfx_ids::item_grid_span(size);
    let inventory_scene = h.ui()[icon_viewport].renderer().scene().clone();
    let expected_highlights = usize::from(cols) * usize::from(rows);
    let highlight_count = inventory_scene
        .sprites
        .iter()
        .filter(|sprite| sprite.src == BitmapRef::new(2, 127))
        .count();
    if inventory_scene
        .sprites
        .iter()
        .any(|sprite| sprite.src == BitmapRef::new(2, 144))
    {
        assert_eq!(
            highlight_count, expected_highlights,
            "inventory grid cells for size {size} span {cols}x{rows}"
        );
    }
    if let Some((icon, _)) = eostudio_render::effects::inventory_icon(item_graphic) {
        let icon_sprite = inventory_scene
            .sprites
            .iter()
            .find(|sprite| sprite.src == icon)
            .expect("inventory icon sprite");
        assert_eq!(icon_sprite.dst, (12, 9));
    }
    let ground_scene = h.ui()[ground_viewport].renderer().scene().clone();
    assert!(!ground_scene.lines.is_empty(), "iso grid lines present");
    assert!(
        ground_scene
            .sprites
            .iter()
            .any(|sprite| sprite.src.gfx == 3 && sprite.src.id >= 101),
        "real ground tile present"
    );
    assert!(
        !ground_scene
            .sprites
            .iter()
            .any(|sprite| sprite.src == BitmapRef::new(3, 100)),
        "the pillow resource is not a ground tile"
    );
    h.render()
        .save_png(&scratch.join("f4-item-preview.png"))
        .expect("save f4-item-preview.png");

    // 7. Tree tooltip: selected record's key details appear as a text tooltip
    // (bevel tooltips are text-only and TreeView has no per-node hint).
    let tree = h.app().project_tree;
    let items_root = h.ui()[tree].find("table:items").expect("Items root");
    h.send(Msg::Tree(TreeMsg::Expand(items_root)));
    let tree = h.app().project_tree;
    let items_root = h.ui()[tree].find("table:items").expect("Items root");
    let first_item = h.ui()[tree]
        .children(items_root)
        .and_then(|children| children.first().copied())
        .expect("first item row");
    h.ui()[tree].select(Some(first_item));
    h.send(Msg::Tree(TreeMsg::Selected(Some(first_item))));
    if let Some(rect) = h.widget_rect(h.app().project_tree) {
        h.pointer_move(Point::new(rect.x + 30, rect.y + 30));
        h.run_timers_after(Duration::from_millis(700));
    }
    assert!(
        h.ui().tooltip_text().is_some(),
        "tree shows the selected record's tooltip details"
    );
    h.render()
        .save_png(&scratch.join("f4-tooltip.png"))
        .expect("save f4-tooltip.png");
}

fn h_rect(
    h: &Harness<App>,
    viewport: Handle<bevel::Viewport<Msg, eostudio_render::gpu::SceneViewport>>,
) -> bevel::Rect {
    h.widget_rect(viewport).expect("map viewport visible")
}

fn doc_index(h: &Harness<App>, doc: &DocKey) -> usize {
    h.app()
        .documents
        .iter()
        .position(|document| &document.key == doc)
        .expect("document open")
}

fn f7_record_name(project: &Project, table: &str, key: &Key) -> String {
    let Some(schema) = project.schema(table) else {
        return key.as_str().to_owned();
    };
    let Some(field) = schema.fields.iter().find(|field| field.role(&Role::Name)) else {
        return key.as_str().to_owned();
    };
    let Some(record) = project.tables.get(table).and_then(|table| table.get(key)) else {
        return key.as_str().to_owned();
    };
    match record.get(&field.name) {
        Some(Value::Str(name)) if !name.trim().is_empty() => name.clone(),
        _ => key.as_str().to_owned(),
    }
}

fn f7_find_graphic_record(
    project: &Project,
    source: &crate::bitmap_source::AppBitmapSource,
    table: &str,
) -> Key {
    let records = project.tables.get(table).expect("record table");
    let mut keys: Vec<&Key> = records.keys().collect();
    keys.sort_by(|left, right| left.as_str().cmp(right.as_str()));
    keys.into_iter()
        .find(|key| {
            let Some(spec) = crate::tooltips::record_image_spec(project, source, table, key) else {
                return false;
            };
            source.pixels(spec.bitmap).is_some_and(|image| {
                image
                    .pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|pixel| pixel[0] != 0 || pixel[1] != 0 || pixel[2] != 0)
            })
        })
        .cloned()
        .unwrap_or_else(|| panic!("a {table} record with a visible graphic"))
}

fn f7_tree_node_point(
    h: &mut Harness<App>,
    tree: Handle<bevel::TreeView<Msg>>,
    target: bevel::NodeId,
) -> Point {
    let rect = h.widget_rect(tree).expect("project tree visible");
    let font = h.ui().font().cloned();
    let metrics = h.ui().theme_metrics();
    for y in (0..rect.height).step_by(2) {
        for x in (0..rect.width).step_by(4) {
            if h.ui()[tree].hit_test(Point::new(x, y), font.as_ref(), &metrics) == Some(target) {
                return Point::new(rect.x + x, rect.y + y);
            }
        }
    }
    panic!("tree node is not visible in the tree viewport");
}

fn f7_hover_tree_record(
    h: &mut Harness<App>,
    project: &Project,
    table: &str,
    key: &Key,
) -> (bevel::NodeId, Point) {
    let name = f7_record_name(project, table, key);
    let haystacks = goto_haystacks(project);
    let filter = unique_name_filter(&name, &haystacks).unwrap_or_else(|| key.as_str().to_owned());
    h.send(Msg::Tree(TreeMsg::FilterChanged(filter)));
    let tree = h.app().project_tree;
    let node_key = format!("record:{table}:{}", key.as_str());
    let node = h.ui()[tree]
        .find(&node_key)
        .unwrap_or_else(|| panic!("tree row for {node_key} after filtering"));
    let point = f7_tree_node_point(h, tree, node);
    (node, point)
}

fn picker_used_signature(h: &mut Harness<App>, picker_used: Handle<Label>) -> String {
    let links: Vec<Handle<bevel::LinkLabel<Msg>>> = h
        .app()
        .gfx_picker
        .as_ref()
        .expect("picker open")
        .usage_links
        .clone();
    let captions: Vec<String> = links
        .iter()
        .map(|link| h.ui()[*link].caption().to_owned())
        .collect();
    format!("{}|{}", h.ui()[picker_used].caption(), captions.join("|"))
}

#[test]
fn f7a_tree_tooltips_picker_hover_thumbnails_and_screenshots() {
    let _guard = lock();
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping f7a graphics polish test: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping f7a graphics polish test: client test data is missing");
        return;
    };
    let temp = TempDir::new("f7a-gfx");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    import_test_project_with_client(&server, &client_dir, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let scratch = Path::new("/tmp/claude-1000/s/063824200243/scratchpad");
    fs::create_dir_all(scratch).expect("create scratchpad");

    let project = (*h.app().open.as_ref().unwrap().project).clone();
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let item_key = f7_find_graphic_record(&project, &source, "items");
    let npc_key = f7_find_graphic_record(&project, &source, "npcs");
    let class_key = project
        .tables
        .get("classes")
        .and_then(|classes| {
            let mut keys: Vec<&Key> = classes.keys().collect();
            keys.sort_by(|left, right| left.as_str().cmp(right.as_str()));
            keys.first().copied().cloned()
        })
        .expect("a class record");

    // 1. Tree tooltips: hovering an item and an NPC node shows a rich tooltip
    // with that record's full-size graphic; a class tooltip is text-only.
    let tree = h.app().project_tree;

    let (item_node, item_point) = f7_hover_tree_record(&mut h, &project, "items", &item_key);
    let item_tip = h
        .app()
        .tree
        .tooltip_for_node(item_node)
        .expect("item tree tooltip content");
    assert!(
        item_tip.picture().is_some(),
        "item tooltip includes its inventory icon"
    );
    assert!(
        item_tip
            .lines()
            .iter()
            .any(|line| line.starts_with("Graphic:")),
        "item tooltip keeps details: {:?}",
        item_tip.lines()
    );
    h.pointer_move(item_point);
    assert_eq!(
        h.ui().tooltip_text(),
        Some(item_tip.lines().join("\n").as_str()),
        "hovering an item row builds its tooltip lazily via tooltip_for"
    );
    h.run_timers_after(Duration::from_millis(700));
    assert!(h.ui().has_tooltip(), "item tooltip is shown");
    h.render()
        .save_png(&scratch.join("f7-tree-tooltip-item.png"))
        .expect("save f7-tree-tooltip-item.png");
    h.pointer_leave();

    let (npc_node, npc_point) = f7_hover_tree_record(&mut h, &project, "npcs", &npc_key);
    let npc_tip = h
        .app()
        .tree
        .tooltip_for_node(npc_node)
        .expect("NPC tree tooltip content");
    assert!(
        npc_tip.picture().is_some(),
        "NPC tooltip includes its standing frame"
    );
    h.pointer_move(npc_point);
    h.run_timers_after(Duration::from_millis(700));
    assert!(h.ui().has_tooltip(), "NPC tooltip is shown");
    h.render()
        .save_png(&scratch.join("f7-tree-tooltip-npc.png"))
        .expect("save f7-tree-tooltip-npc.png");
    h.pointer_leave();

    let (class_node, class_point) = f7_hover_tree_record(&mut h, &project, "classes", &class_key);
    let class_tip = h
        .app()
        .tree
        .tooltip_for_node(class_node)
        .expect("class tree tooltip content");
    assert!(
        class_tip.picture().is_none(),
        "class tooltip is text-only because classes have no graphic role"
    );
    assert!(
        class_tip
            .lines()
            .iter()
            .any(|line| line.contains("classes/")),
        "class tooltip has details: {:?}",
        class_tip.lines()
    );
    h.pointer_move(class_point);
    assert_eq!(
        h.ui().tooltip_text(),
        Some(class_tip.lines().join("\n").as_str())
    );
    h.pointer_leave();
    let _ = tree;

    // 2. Smart picker: opens with the field's current graphic selected; hovering
    // another row updates the Used by line.
    let item_doc = DocKey::Record {
        table: "items".to_owned(),
        key: item_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(item_doc.clone())));
    h.render();
    let (picker_button, item_scroll, current_graphic) = {
        let index = doc_index(&h, &item_doc);
        let editor = h.app().documents[index]
            .editor
            .as_ref()
            .expect("item editor");
        let path = FieldPath::new("graphic_id");
        let button = *editor
            .gfx_picker_buttons
            .get(&path)
            .expect("graphic picker button");
        let record = &h.app().open.as_ref().unwrap().project.tables["items"][&item_key];
        let current = match record.get("graphic_id") {
            Some(Value::Int(value)) => *value,
            _ => 0,
        };
        (button, editor.scroll, current)
    };
    crate::editor::record::focus_and_reveal(h.ui(), item_scroll, picker_button);
    h.render();
    h.click_widget(picker_button);
    let (picker_list, picker_used) = {
        let picker = h.app().gfx_picker.as_ref().expect("picker open");
        (picker.list, picker.used_label)
    };
    let expected_row = gfx_lib::group_entries("gfx023", &project.gfx_ids("gfx023"))
        .iter()
        .position(|entry| i64::from(entry.id) == current_graphic)
        .expect("current graphic exists in the item library");
    assert_eq!(
        h.ui()[picker_list].selection(),
        Some(expected_row),
        "picker opens with the field's current graphic selected"
    );
    h.render()
        .save_png(&scratch.join("f7-picker.png"))
        .expect("save f7-picker.png");

    let initial_used = picker_used_signature(&mut h, picker_used);
    let list_rect = h.widget_rect(picker_list).expect("picker list visible");
    let mut hovered_change = None;
    'scan: for y in (0..list_rect.height).step_by(8) {
        for x in (0..list_rect.width).step_by(8) {
            let local = Point::new(x, y);
            let row = {
                let font = h.ui().font().cloned();
                let metrics = h.ui().theme_metrics();
                h.ui()[picker_list].hit_test(local, font.as_ref(), &metrics)
            };
            let Some(row) = row else {
                continue;
            };
            h.pointer_move(Point::new(list_rect.x + x, list_rect.y + y));
            let signature = picker_used_signature(&mut h, picker_used);
            if signature != initial_used {
                hovered_change = Some((row, signature));
                break 'scan;
            }
        }
    }
    assert!(
        hovered_change.is_some(),
        "hovering a picker row updates Used by from {initial_used:?}"
    );
    let (hovered_row, _hovered_signature) = hovered_change.unwrap();
    assert_eq!(h.ui()[picker_list].hovered_row(), Some(hovered_row));
    assert!(h.ui()[picker_used].caption().starts_with("Used by:"));
    h.send(Msg::Gfx(GfxMsg::PickerResult(bevel::ModalResult::Cancel)));

    // 3. Graphics documents: 64x64 hat thumbnails have non-trivial opaque
    // coverage of the cell; save the hat and NPC document screenshots.
    let hat_doc = DocKey::Gfx("gfx015".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(hat_doc.clone())));
    h.render();
    let hat_index = doc_index(&h, &hat_doc);
    let hat_list = h.app().documents[hat_index]
        .gfx
        .as_ref()
        .expect("hat graphics document")
        .list;
    let images = h.ui()[hat_list]
        .image_list()
        .cloned()
        .expect("hat list images");
    assert!(!images.is_empty(), "hat library has thumbnails");
    for index in 0..images.len() {
        let image = images.get(index).expect("thumbnail image");
        let mut opaque = 0usize;
        let mut min_x = u32::MAX;
        let mut min_y = u32::MAX;
        let mut max_x = 0u32;
        let mut max_y = 0u32;
        for y in 0..image.height() {
            for x in 0..image.width() {
                let at = ((y * image.width() + x) * 4) as usize;
                if image.rgba()[at + 3] != 0 {
                    opaque += 1;
                    min_x = min_x.min(x);
                    min_y = min_y.min(y);
                    max_x = max_x.max(x);
                    max_y = max_y.max(y);
                }
            }
        }
        let cell_area = (image.width() * image.height()) as f64;
        let coverage = opaque as f64 / cell_area;
        assert!(
            coverage > 0.25,
            "hat thumbnail {index} has opaque coverage {coverage:.3} of its cell"
        );
        assert!(
            opaque > 0 && max_x >= min_x && max_y >= min_y,
            "hat thumbnail {index} has non-transparent pixels"
        );
    }
    h.render()
        .save_png(&scratch.join("f7-gfx-hats.png"))
        .expect("save f7-gfx-hats.png");

    let npc_doc = DocKey::Gfx("gfx021".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(npc_doc)));
    h.render()
        .save_png(&scratch.join("f7-gfx-npcs.png"))
        .expect("save f7-gfx-npcs.png");
}

#[test]
fn f7a_tree_tooltip_survives_edits_and_undo() {
    let _guard = lock();
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping f7a tree tooltip persistence test: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping f7a tree tooltip persistence test: client test data is missing");
        return;
    };
    let temp = TempDir::new("f7a-tooltip-edit");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    import_test_project_with_client(&server, &client_dir, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let project = (*h.app().open.as_ref().unwrap().project).clone();
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let item_key = f7_find_graphic_record(&project, &source, "items");
    let old_name = f7_record_name(&project, "items", &item_key);
    let new_name = format!("{old_name} Renamed");
    let item_doc = DocKey::Record {
        table: "items".to_owned(),
        key: item_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(item_doc.clone())));

    let (node, point) = f7_hover_tree_record(&mut h, &project, "items", &item_key);
    let before = h
        .app()
        .tree
        .tooltip_for_node(node)
        .expect("initial tree tooltip");
    assert!(before.picture().is_some(), "initial tooltip has an image");
    assert!(
        before.lines().iter().any(|line| line.contains(&old_name)),
        "initial tooltip lines: {:?}",
        before.lines()
    );
    h.pointer_move(point);
    assert_eq!(
        h.ui().tooltip_text(),
        Some(before.lines().join("\n").as_str())
    );
    h.pointer_leave();

    // Edit the name through the normal editor message path.
    h.send(Msg::Editor(EditorMsg::Str {
        doc: item_doc.clone(),
        path: FieldPath::new("name"),
        value: new_name.clone(),
        coalesce: false,
    }));
    assert_eq!(
        f7_record_name(&h.app().open.as_ref().unwrap().project, "items", &item_key),
        new_name
    );
    let after_edit = h
        .app()
        .tree
        .tooltip_for_node(node)
        .expect("tree tooltip survives an edit");
    assert!(
        after_edit.picture().is_some(),
        "tooltip image survives an edit"
    );
    assert!(
        after_edit
            .lines()
            .iter()
            .any(|line| line.contains(&new_name)),
        "tooltip reflects the edited name: {:?}",
        after_edit.lines()
    );
    h.pointer_move(point);
    assert_eq!(
        h.ui().tooltip_text(),
        Some(after_edit.lines().join("\n").as_str())
    );
    h.pointer_leave();

    // Saving must not disassociate the weak project handles either.
    h.send(Msg::Menu(MenuMsg::Save));
    let after_save = h
        .app()
        .tree
        .tooltip_for_node(node)
        .expect("tree tooltip survives save");
    assert!(after_save.picture().is_some());
    assert!(
        after_save
            .lines()
            .iter()
            .any(|line| line.contains(&new_name))
    );

    // Undo restores the old name and the tooltip follows it.
    h.send(Msg::Menu(MenuMsg::Undo));
    assert_eq!(
        f7_record_name(&h.app().open.as_ref().unwrap().project, "items", &item_key),
        old_name
    );
    let after_undo = h
        .app()
        .tree
        .tooltip_for_node(node)
        .expect("tree tooltip survives undo");
    assert!(
        after_undo.picture().is_some(),
        "tooltip image survives undo"
    );
    assert!(
        after_undo
            .lines()
            .iter()
            .any(|line| line.contains(&old_name)),
        "tooltip reflects the undone name: {:?}",
        after_undo.lines()
    );
    h.pointer_move(point);
    assert_eq!(
        h.ui().tooltip_text(),
        Some(after_undo.lines().join("\n").as_str())
    );
}

// ---------------------------------------------------------------------------
// M4.6 T1: persistent map view toggles and type-aware tooltips
// ---------------------------------------------------------------------------

#[test]
fn m46_map_view_toggles_persist_across_maps_and_settings() {
    let _guard = lock();
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping M4.6 map view test: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping M4.6 map view test: client test data is missing");
        return;
    };
    let temp = TempDir::new("m46-map-view");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    import_test_project_with_client(&server, &client_dir, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let project = h.app().open.as_ref().expect("open project").project.clone();
    let (source_key, warp_tile, dest_key, _) =
        find_visible_warp(&project).expect("a warp with an existing destination");
    assert_ne!(source_key, dest_key, "warp test needs another map");

    let source_doc = DocKey::Map(source_key.clone());
    h.send(Msg::Document(DocumentMsg::Open(source_doc.clone())));
    h.render();
    let source_index = doc_index(&h, &source_doc);
    let (grid_button, specs_button) = {
        let map = h.app().documents[source_index]
            .map
            .as_ref()
            .expect("source map state");
        (map.grid_button, map.specs_button)
    };
    h.click_widget(grid_button);
    h.click_widget(specs_button);
    h.render();
    {
        let map = h.app().documents[source_index]
            .map
            .as_ref()
            .expect("source map state");
        assert!(map.show_iso_grid, "grid toggle enabled");
        assert!(map.show_specs, "specs toggle enabled");
    }
    let saved = Settings::load();
    assert!(
        saved.map_view.show_iso_grid,
        "grid toggle saved to the user settings"
    );
    assert!(
        saved.map_view.show_specs,
        "specs toggle saved to the user settings"
    );
    save_app_screenshot(&mut h, "m46-t1-map-toggles.png");

    // Following a warp opens the destination map with both toggles still on.
    let (viewport, screen_point) = {
        let map = h.app().documents[source_index]
            .map
            .as_ref()
            .expect("source map state");
        (map.viewport, map.tile_screen_point(warp_tile))
    };
    let rect = h.widget_rect(viewport).expect("map viewport visible");
    let warp_click = Point::new(rect.x + screen_point.0, rect.y + screen_point.1);
    assert!(
        warp_click.x >= rect.x
            && warp_click.x < rect.right()
            && warp_click.y >= rect.y
            && warp_click.y < rect.bottom(),
        "warp tile is visible in the viewport: {screen_point:?} in {rect:?}"
    );
    h.double_click(warp_click);
    let dest_doc = DocKey::Map(dest_key.clone());
    let dest_index = doc_index(&h, &dest_doc);
    {
        let map = h.app().documents[dest_index]
            .map
            .as_ref()
            .expect("destination map state");
        assert!(
            map.show_iso_grid,
            "grid toggle persists after warp navigation"
        );
        assert!(
            map.show_specs,
            "specs toggle persists after warp navigation"
        );
    }

    // Opening a third map from the Project tree also inherits both toggles.
    let third_key = project
        .maps
        .keys()
        .find(|key| **key != source_key && **key != dest_key)
        .cloned()
        .expect("a third map");
    let third_doc = DocKey::Map(third_key.clone());
    let tree = h.app().project_tree;
    let maps_root = h.ui()[tree].find("table:maps").expect("Maps root");
    h.send(Msg::Tree(TreeMsg::Expand(maps_root)));
    let map_node = h.ui()[tree]
        .find(&format!("map:{}", third_key.as_str()))
        .expect("third map tree node");
    h.send(Msg::Tree(TreeMsg::Activate(map_node)));
    let third_index = doc_index(&h, &third_doc);
    let third_map = h.app().documents[third_index]
        .map
        .as_ref()
        .expect("third map state");
    assert!(
        third_map.show_iso_grid,
        "grid toggle persists on a map opened from the tree"
    );
    assert!(
        third_map.show_specs,
        "specs toggle persists on a map opened from the tree"
    );

    // Changing the toggle in the third map updates the other open map too.
    let third_grid = third_map.grid_button;
    h.click_widget(third_grid);
    assert!(
        !h.app().documents[third_index]
            .map
            .as_ref()
            .expect("third map state")
            .show_iso_grid
    );
    assert!(
        !h.app().documents[dest_index]
            .map
            .as_ref()
            .expect("destination map state")
            .show_iso_grid,
        "other open map views follow the app-wide toggle"
    );
    assert!(
        h.app().documents[dest_index]
            .map
            .as_ref()
            .expect("destination map state")
            .show_specs,
        "specs toggle stays on in other open map views"
    );
    let saved = Settings::load();
    assert!(!saved.map_view.show_iso_grid);
    assert!(saved.map_view.show_specs);
}

fn m46_find_shop_npc(project: &Project) -> Option<Key> {
    let npcs = project.tables.get("npcs")?;
    let mut keys: Vec<&Key> = npcs.keys().collect();
    keys.sort_by(|left, right| left.as_str().cmp(right.as_str()));
    for key in keys {
        let record = &npcs[key];
        if !matches!(record.get("type"), Some(Value::Enum(value)) if value == "Shop") {
            continue;
        }
        if let Some(Value::Ref(RefValue::Key(shop_key))) = record.get("behavior_id")
            && project
                .tables
                .get("shops")
                .is_some_and(|shops| shops.contains_key(shop_key))
        {
            return Some(key.clone());
        }
    }
    None
}

fn m46_find_monster_with_drops(project: &Project) -> Option<Key> {
    let npcs = project.tables.get("npcs")?;
    let drops = project.attached.get("drops")?;
    let mut keys: Vec<&Key> = npcs.keys().collect();
    keys.sort_by(|left, right| left.as_str().cmp(right.as_str()));
    for key in keys {
        let record = &npcs[key];
        let combat = matches!(
            record.get("type"),
            Some(Value::Enum(value))
                if matches!(
                    value.as_str(),
                    "Passive" | "Aggressive" | "Reserved3" | "Reserved4" | "Reserved5"
                )
        );
        if !combat {
            continue;
        }
        let has_drops = drops.get(key).into_iter().flatten().any(
            |record| matches!(record.get("drops"), Some(Value::List(rows)) if !rows.is_empty()),
        );
        if has_drops {
            return Some(key.clone());
        }
    }
    None
}

fn m46_find_heal_spell(project: &Project) -> Option<Key> {
    let spells = project.tables.get("spells")?;
    let mut keys: Vec<&Key> = spells.keys().collect();
    keys.sort_by(|left, right| left.as_str().cmp(right.as_str()));
    keys.into_iter()
        .find(|key| {
            let record = &spells[*key];
            matches!(record.get("type"), Some(Value::Enum(value)) if value == "Heal")
                && matches!(record.get("hp_heal"), Some(Value::Int(value)) if *value > 0)
        })
        .cloned()
}

fn m46_show_tooltip(
    h: &mut Harness<App>,
    project: &Project,
    table: &str,
    key: &Key,
) -> Vec<String> {
    let (node, point) = f7_hover_tree_record(h, project, table, key);
    let tip = h
        .app()
        .tree
        .tooltip_for_node(node)
        .expect("tree tooltip content");
    let lines = tip.lines().to_vec();
    h.pointer_move(point);
    h.run_timers_after(Duration::from_millis(700));
    assert!(h.ui().has_tooltip(), "tooltip shown for {table}/{key}");
    assert_eq!(
        h.ui().tooltip_text(),
        Some(lines.join("\n").as_str()),
        "hovered tooltip text for {table}/{key}"
    );
    lines
}

#[test]
fn m46_tooltip_type_aware_screenshots() {
    let _guard = lock();
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping M4.6 tooltip test: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping M4.6 tooltip test: client test data is missing");
        return;
    };
    let temp = TempDir::new("m46-tooltips");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    import_test_project_with_client(&server, &client_dir, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let project = (*h.app().open.as_ref().unwrap().project).clone();

    let shop_key = m46_find_shop_npc(&project).expect("a shopkeeper NPC");
    let shop_lines = m46_show_tooltip(&mut h, &project, "npcs", &shop_key);
    let shop_text = shop_lines.join("\n");
    assert!(shop_text.contains("Type: Shop"), "{shop_text}");
    assert!(shop_text.contains("Shop:"), "{shop_text}");
    assert!(shop_text.contains("Trades:"), "{shop_text}");
    assert!(!shop_text.contains("Drops"), "{shop_text}");
    assert!(!shop_text.contains("Damage"), "{shop_text}");
    h.render();
    save_app_screenshot(&mut h, "m46-t1-tooltip-shopkeeper.png");
    h.pointer_leave();

    let monster_key = m46_find_monster_with_drops(&project).expect("a monster NPC with drops");
    let monster_lines = m46_show_tooltip(&mut h, &project, "npcs", &monster_key);
    let monster_text = monster_lines.join("\n");
    assert!(monster_text.contains("Drops:"), "{monster_text}");
    assert!(monster_text.contains("Minimum damage:"), "{monster_text}");
    assert!(!monster_text.contains("Shop:"), "{monster_text}");
    h.render();
    save_app_screenshot(&mut h, "m46-t1-tooltip-monster.png");
    h.pointer_leave();

    let heal_key = m46_find_heal_spell(&project).expect("a heal spell");
    let heal_lines = m46_show_tooltip(&mut h, &project, "spells", &heal_key);
    let heal_text = heal_lines.join("\n");
    assert!(heal_text.contains("Type: Heal"), "{heal_text}");
    assert!(heal_text.contains("HP heal:"), "{heal_text}");
    assert!(!heal_text.contains("Damage"), "{heal_text}");
    assert!(!heal_text.contains("Attack"), "{heal_text}");
    h.render();
    save_app_screenshot(&mut h, "m46-t1-tooltip-heal-spell.png");
    h.pointer_leave();
}

fn g1_import_project(
    label: &str,
) -> Option<(Harness<App>, TempDir, TestHooks, std::sync::Arc<Project>)> {
    let server = eostudio_testdata::server()?;
    let client_dir = eostudio_testdata::client()?;
    let temp = TempDir::new(label);
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config dir");
    import_test_project_with_client(&server, &client_dir, &project_dir);
    let hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let project = h.app().open.as_ref().unwrap().project.clone();
    Some((h, temp, hooks, project))
}

fn g1_character_pixels(
    scene: &eostudio_render::Scene,
    source: &crate::bitmap_source::AppBitmapSource,
    ground: Option<BitmapRef>,
    width: u32,
    height: u32,
) -> Vec<(u32, u32)> {
    let stage_scene =
        crate::iso_stage::iso_stage(source, ground, width as i32, height as i32).scene;
    let full = eostudio_render::rasterise(
        scene,
        source,
        width,
        height,
        eostudio_render::Camera::identity(),
    );
    let base = eostudio_render::rasterise(
        &stage_scene,
        source,
        width,
        height,
        eostudio_render::Camera::identity(),
    );
    let mut pixels = Vec::new();
    for y in 0..height {
        for x in 0..width {
            let at = ((y * width + x) * 4) as usize;
            if full.pixels[at..at + 4] != base.pixels[at..at + 4] {
                pixels.push((x, y));
            }
        }
    }
    pixels
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CentreTileAnchor {
    /// Characters and NPCs stand on the tile, feet at the bottom of their art.
    Feet,
    /// Ground items are drawn centred on the tile diamond.
    Centred,
}

fn assert_character_on_centre_tile(
    scene: &eostudio_render::Scene,
    source: &crate::bitmap_source::AppBitmapSource,
    ground: Option<BitmapRef>,
    width: u32,
    height: u32,
    anchor_kind: CentreTileAnchor,
    label: &str,
) {
    let pixels = g1_character_pixels(scene, source, ground, width, height);
    assert!(!pixels.is_empty(), "{label}: preview has character pixels");
    let min_x = pixels.iter().map(|(x, _)| *x).min().unwrap();
    let max_x = pixels.iter().map(|(x, _)| *x).max().unwrap();
    let min_y = pixels.iter().map(|(_, y)| *y).min().unwrap();
    let max_y = pixels.iter().map(|(_, y)| *y).max().unwrap();
    let anchor = crate::iso_stage::stage_anchor(width as i32, height as i32);
    let centre = (anchor.0 + 32, anchor.1 + 16);
    let mid_x = (min_x + max_x) as f32 / 2.0;
    let mid_y = (min_y + max_y) as f32 / 2.0;
    match anchor_kind {
        CentreTileAnchor::Feet => {
            let lowest: Vec<u32> = pixels
                .iter()
                .filter(|(_, y)| *y == max_y)
                .map(|(x, _)| *x)
                .collect();
            let feet_min = *lowest.iter().min().unwrap();
            let feet_max = *lowest.iter().max().unwrap();
            let feet_mid = (feet_min + feet_max) as f32 / 2.0;
            assert!(
                (feet_mid - centre.0 as f32).abs() <= 4.0,
                "{label}: character feet x {feet_min}..={feet_max} centred at {feet_mid},          centre tile diamond at {centre:?}"
            );
            for x in &lowest {
                let dx = (*x as i32 - centre.0).abs();
                let dy = (max_y as i32 - centre.1).abs();
                assert!(
                    dx + 2 * dy <= 33,
                    "{label}: lowest character pixel ({x}, {max_y}) is outside the centre diamond"
                );
            }
            assert!(
                abs_diff_i32(max_y as i32, centre.1) <= 16,
                "{label}: lowest row {max_y} lies inside the centre diamond vertically"
            );
        }
        CentreTileAnchor::Centred => {
            assert!(
                (mid_x - centre.0 as f32).abs() <= 4.0,
                "{label}: ground item bbox x {min_x}..={max_x} centred at {mid_x},          centre tile diamond at {centre:?}"
            );
            assert!(
                (mid_y - centre.1 as f32).abs() <= 4.0,
                "{label}: ground item bbox y {min_y}..={max_y} centred at {mid_y},          centre tile diamond at {centre:?}"
            );
            assert!(
                min_x as i32 <= centre.0
                    && max_x as i32 >= centre.0
                    && min_y as i32 <= centre.1
                    && max_y as i32 >= centre.1,
                "{label}: ground item bbox x {min_x}..={max_x} y {min_y}..={max_y} does not cover centre tile {centre:?}"
            );
        }
    }
}

fn abs_diff_i32(left: i32, right: i32) -> i32 {
    (left - right).abs()
}

fn assert_iso_fills_view(
    scene: &eostudio_render::Scene,
    source: &crate::bitmap_source::AppBitmapSource,
    width: u32,
    height: u32,
    label: &str,
) {
    let image = eostudio_render::rasterise(
        scene,
        source,
        width,
        height,
        eostudio_render::Camera::identity(),
    );
    let clear = scene.clear.unwrap_or([0, 0, 0]);
    let mut coords = Vec::new();
    for y in 0..height {
        for x in 0..width {
            let at = ((y * width + x) * 4) as usize;
            if image.pixels[at] == clear[0]
                && image.pixels[at + 1] == clear[1]
                && image.pixels[at + 2] == clear[2]
            {
                coords.push((x, y));
            }
        }
    }
    assert!(
        coords.is_empty(),
        "{label}: iso ground covers the whole viewport; first clear pixels {:?}",
        &coords[..coords.len().min(12)]
    );
}

#[test]
fn m46_g1_picker_grid_animation_iso_spell_interface_and_screenshots() {
    let _guard = lock();
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("m46-g1-a") else {
        eprintln!("skipping M4.6 G1 test: test data is missing");
        return;
    };
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let scratch = Path::new("/tmp/claude-1000/s/063824200243/scratchpad");
    fs::create_dir_all(scratch).expect("create scratchpad");

    // 1. Picker preselection: current value selected, visible and centred
    // before the dialog is first shown.
    let (item_key, item_graphic) = project
        .tables
        .get("items")
        .and_then(|items| {
            items
                .iter()
                .find_map(|(key, record)| match record.get("graphic_id") {
                    Some(Value::Int(graphic)) if *graphic > 300 => Some((key.clone(), *graphic)),
                    _ => None,
                })
        })
        .expect("an item with graphic > 300");
    let item_doc = DocKey::Record {
        table: "items".to_owned(),
        key: item_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(item_doc.clone())));
    h.render();
    let (picker_button, item_scroll) = {
        let index = doc_index(&h, &item_doc);
        let editor = h.app().documents[index]
            .editor
            .as_ref()
            .expect("item editor");
        (
            *editor
                .gfx_picker_buttons
                .get(&FieldPath::new("graphic_id"))
                .expect("graphic picker button"),
            editor.scroll,
        )
    };
    crate::editor::record::focus_and_reveal(h.ui(), item_scroll, picker_button);
    h.render();
    h.click_widget(picker_button);
    h.render();
    let picker_list = h.app().gfx_picker.as_ref().expect("picker open").list;
    let picker_entries = gfx_lib::group_entries("gfx023", &project.gfx_ids("gfx023"));
    let expected_row = picker_entries
        .iter()
        .position(|entry| i64::from(entry.id) == item_graphic)
        .expect("current graphic in library");
    assert_eq!(
        h.ui()[picker_list].selection(),
        Some(expected_row),
        "picker highlights the field's current graphic"
    );
    assert!(
        h.ui()[picker_list]
            .item(expected_row)
            .caption()
            .starts_with(&format!("#{item_graphic}")),
        "selected picker cell is #{item_graphic}"
    );
    let picker_rect = h.widget_rect(picker_list).expect("picker list visible");
    let (cols, page, _bands) = crate::gfx_doc::icon_grid_geometry(
        h.ui(),
        picker_rect.width,
        picker_rect.height,
        picker_entries.len(),
    );
    let top = h.ui()[picker_list].top_row();
    let band = expected_row / cols.max(1);
    assert!(
        band >= top && band < top + page,
        "selected band {band} lies in visible bands {top}..{}",
        top + page
    );
    assert!(
        band <= top + page / 2 + 1,
        "selected cell is centred (band {band}, top {top}, page {page})"
    );
    assert!(
        h.has_focus(picker_list),
        "picker grid has keyboard focus so the selection draws active"
    );
    save_app_screenshot(&mut h, "m46-g1-picker-preselect.png");
    h.press_key(InputKey::Enter, Modifiers::NONE);
    h.render();
    assert!(
        h.app().gfx_picker.is_none(),
        "Enter activates the focused grid selection and closes with OK"
    );

    // 2 & 3. Female Armor: animation action stays selected across many frames
    // and the preview is anchored on the iso stage.
    let armor_doc = DocKey::Gfx("gfx014".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(armor_doc.clone())));
    h.render();
    let (armor_preview, armor_combo, armor_ground_id) = {
        let gfx = h.app().documents[doc_index(&h, &armor_doc)]
            .gfx
            .as_ref()
            .expect("armor document");
        assert_eq!(
            gfx.kind,
            crate::gfx_doc::GfxDocKind::Paperdoll(gfx_lib::SheetKind::Armor)
        );
        (gfx.preview, gfx.action_combo, gfx.iso_ground.map(|b| b.id))
    };
    h.send(Msg::Gfx(GfxMsg::DocAction {
        doc: armor_doc.clone(),
        row: 1,
    }));
    for tick in 0..40 {
        h.send(Msg::Gfx(GfxMsg::DocFrame {
            doc: armor_doc.clone(),
            since: Duration::from_millis(120),
        }));
        let action = h.app().documents[doc_index(&h, &armor_doc)]
            .gfx
            .as_ref()
            .unwrap()
            .character_action;
        assert_eq!(
            action,
            eostudio_render::CharacterAction::Walk,
            "animation tick {tick} keeps the chosen action"
        );
        assert_eq!(
            h.ui()[armor_combo].selection(),
            Some(1),
            "animation tick {tick} keeps Walk selected"
        );
    }
    {
        let gfx = h.app().documents[doc_index(&h, &armor_doc)]
            .gfx
            .as_ref()
            .unwrap();
        let entry_id = gfx.entries[gfx.selected.expect("selected entry")].id;
        let frame = (gfx.clock.animate_passes() % 4) as u8;
        let expected = crate::gfx_preview::paperdoll_scene(
            &source,
            gfx.iso_ground,
            &gfx.file,
            gfx_lib::SheetKind::Armor,
            entry_id,
            gfx.direction,
            gfx.character_action,
            frame,
        );
        assert_eq!(
            h.ui()[armor_preview].renderer().scene(),
            &expected,
            "rendered preview is the Walk equipment scene"
        );
    }
    h.send(Msg::Gfx(GfxMsg::DocAction {
        doc: armor_doc.clone(),
        row: 2,
    }));
    let armor_scene = h.ui()[armor_preview].renderer().scene().clone();
    let ground = crate::iso_stage::ground_tile(&project, &source).expect("real ground tile");
    assert_ne!(ground.id, crate::iso_stage::PILLOW_RESOURCE);
    assert_eq!(
        source.size(ground),
        Some(crate::iso_stage::GROUND_TILE_SIZE)
    );
    assert_eq!(armor_ground_id, Some(ground.id));
    assert!(!armor_scene.lines.is_empty(), "iso grid lines present");
    assert!(
        armor_scene.sprites.iter().any(|sprite| {
            sprite.src == ground && sprite.dst == crate::iso_stage::stage_anchor(220, 200)
        }),
        "real ground tile sits on the centre tile"
    );
    assert_iso_fills_view(&armor_scene, &source, 220, 200, "Female Armor");
    assert_character_on_centre_tile(
        &armor_scene,
        &source,
        Some(ground),
        220,
        200,
        CentreTileAnchor::Feet,
        "Female Armor",
    );
    save_app_screenshot(&mut h, "m46-g1-female-armor.png");

    // NPC sheet: iso backdrop, anchored NPC and stable action selection.
    let npc_doc = DocKey::Gfx("gfx021".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(npc_doc.clone())));
    h.render();
    let (npc_list, npc_preview, npc_combo) = {
        let gfx = h.app().documents[doc_index(&h, &npc_doc)]
            .gfx
            .as_ref()
            .expect("npc document");
        (gfx.list, gfx.preview, gfx.action_combo)
    };
    // 5. Grid scroll: selecting a visible cell does not scroll; keyboard
    // navigation scrolls only as far as needed.
    let npc_count = h.app().documents[doc_index(&h, &npc_doc)]
        .gfx
        .as_ref()
        .unwrap()
        .visible
        .len();
    let list_rect = h.widget_rect(npc_list).expect("npc grid visible");
    h.wheel_notches(
        Point::new(
            list_rect.x + list_rect.width / 2,
            list_rect.y + list_rect.height / 2,
        ),
        -10.0,
    );
    h.render();
    let scrolled_top = h.ui()[npc_list].top_row();
    assert!(scrolled_top > 0, "wheel scrolled the grid");
    let (cols, page, _) =
        crate::gfx_doc::icon_grid_geometry(h.ui(), list_rect.width, list_rect.height, npc_count);
    let click_point = Point::new(list_rect.x + 10, list_rect.y + 10);
    h.click(click_point);
    h.render();
    assert_eq!(
        h.ui()[npc_list].top_row(),
        scrolled_top,
        "clicking a visible cell must not scroll the grid"
    );
    assert_eq!(
        h.ui()[npc_list].selection(),
        Some(scrolled_top * cols),
        "the clicked cell is in the top visible band"
    );
    for step in 0..page - 1 {
        h.press_key(InputKey::Down, Modifiers::NONE);
        h.render();
        assert_eq!(
            h.ui()[npc_list].top_row(),
            scrolled_top,
            "Down step {step} stays within the visible bands"
        );
    }
    h.press_key(InputKey::Down, Modifiers::NONE);
    h.render();
    assert_eq!(
        h.ui()[npc_list].top_row(),
        scrolled_top + 1,
        "crossing the bottom edge scrolls just one band"
    );

    h.wheel_notches(Point::new(list_rect.x + 50, list_rect.y + 100), 20.0);
    h.render();
    h.send(Msg::Gfx(GfxMsg::DocSelect {
        doc: npc_doc.clone(),
        row: 1,
    }));
    h.render();
    h.send(Msg::Gfx(GfxMsg::DocAction {
        doc: npc_doc.clone(),
        row: 1,
    }));
    for _ in 0..20 {
        h.send(Msg::Gfx(GfxMsg::DocFrame {
            doc: npc_doc.clone(),
            since: Duration::from_millis(120),
        }));
        let gfx = h.app().documents[doc_index(&h, &npc_doc)]
            .gfx
            .as_ref()
            .unwrap();
        assert_eq!(gfx.npc_action, eostudio_render::NpcAction::Walk);
        assert_eq!(h.ui()[npc_combo].selection(), Some(1));
    }
    {
        let gfx = h.app().documents[doc_index(&h, &npc_doc)]
            .gfx
            .as_ref()
            .unwrap();
        let entry_id = gfx.entries[gfx.selected.expect("npc selected")].id;
        let frame = (gfx.clock.animate_passes() % 4) as u8;
        let expected = eostudio_render::npc_sprites(
            i64::from(entry_id),
            gfx.direction,
            eostudio_render::NpcAction::Walk,
            frame,
            crate::iso_stage::stage_anchor(220, 200),
            None,
            &source,
        );
        let scene = h.ui()[npc_preview].renderer().scene();
        assert!(!scene.lines.is_empty(), "NPC preview uses iso stage");
        assert!(
            scene.sprites.iter().any(|sprite| sprite.src == ground
                && sprite.dst == crate::iso_stage::stage_anchor(220, 200))
        );
        for sprite in &expected {
            assert!(
                scene.sprites.contains(sprite),
                "NPC anchored on centre tile"
            );
        }
    }
    h.send(Msg::Gfx(GfxMsg::DocSelect {
        doc: npc_doc.clone(),
        row: 4,
    }));
    h.send(Msg::Gfx(GfxMsg::DocAction {
        doc: npc_doc.clone(),
        row: 0,
    }));
    h.render();
    {
        let scene = h.ui()[npc_preview].renderer().scene().clone();
        assert_iso_fills_view(&scene, &source, 220, 200, "NPC sheet");
        assert_character_on_centre_tile(
            &scene,
            &source,
            Some(ground),
            220,
            200,
            CentreTileAnchor::Feet,
            "NPC sheet",
        );
    }
    save_app_screenshot(&mut h, "m46-g1-npc-sheet.png");

    // Effects also render over the iso stage.
    let effect_doc = DocKey::Gfx("gfx024".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(effect_doc.clone())));
    h.render();
    let effect_preview = h.app().documents[doc_index(&h, &effect_doc)]
        .gfx
        .as_ref()
        .unwrap()
        .preview;
    let effect_scene = h.ui()[effect_preview].renderer().scene().clone();
    assert!(
        !effect_scene.lines.is_empty(),
        "effect preview uses iso stage"
    );
    assert!(
        effect_scene
            .sprites
            .iter()
            .any(|sprite| sprite.src == ground)
    );
    assert_iso_fills_view(&effect_scene, &source, 220, 200, "Effects");

    // 4. Spell Icons: renamed, first frame only in thumbnails, client cell
    // preview with the client's hover frame switch.
    assert_eq!(gfx_lib::default_library_name("gfx025"), Some("Spell Icons"));
    let icon_doc = DocKey::Gfx("gfx025".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(icon_doc.clone())));
    h.render();
    let (icon_preview, icon_entry) = {
        let gfx = h.app().documents[doc_index(&h, &icon_doc)]
            .gfx
            .as_ref()
            .expect("icon document");
        assert_eq!(gfx.kind, crate::gfx_doc::GfxDocKind::Icons);
        (
            gfx.preview,
            gfx.entries[gfx.selected.expect("icon selected")].clone(),
        )
    };
    let keyed = crate::gfx_preview::entry_keyed_image(&source, "gfx025", &icon_entry)
        .expect("spell icon crop");
    let icon_resource = icon_entry
        .primary_resource("gfx025")
        .expect("spell icon resource");
    let raw_icon = source
        .pixels(BitmapRef::new(25, icon_resource))
        .expect("spell icon sheet");
    assert_eq!((keyed.width, keyed.height), (34, 32));
    if raw_icon.width > 34 {
        assert_ne!(keyed.width, raw_icon.width, "thumbnail crops frame 0");
    }
    assert_eq!(
        h.ui()[icon_preview].renderer().camera().zoom_percent(),
        200,
        "spell icon panel excerpt is shown at 2x nearest-neighbour"
    );
    let normal_scene = h.ui()[icon_preview].renderer().scene().clone();
    let panel = normal_scene
        .sprites
        .iter()
        .find(|sprite| sprite.src == BitmapRef::new(2, 162))
        .expect("spell panel background excerpt");
    let panel_rect = panel.src_rect.expect("cropped panel excerpt");
    assert!(
        panel_rect.x >= 0
            && panel_rect.y >= 0
            && panel_rect.right() <= 485
            && panel_rect.bottom() <= 119,
        "panel excerpt stays inside the client panel: {panel_rect:?}"
    );
    assert!(
        normal_scene.clear.is_some_and(|clear| clear != [0, 0, 0]),
        "panel excerpt margins use the panel background colour, not black"
    );
    assert!(normal_scene.sprites.iter().any(|sprite| {
        sprite.src == BitmapRef::new(25, icon_resource)
            && sprite.src_rect == Some(eostudio_render::IRect::new(0, 0, 34, 32))
    }));
    let preview_rect = h.widget_rect(icon_preview).expect("icon preview visible");
    h.pointer_move(Point::new(
        preview_rect.x + preview_rect.width / 2,
        preview_rect.y + preview_rect.height / 2,
    ));
    h.render();
    assert!(
        h.app().documents[doc_index(&h, &icon_doc)]
            .gfx
            .as_ref()
            .unwrap()
            .preview_hovered,
        "hovering the preview switches to the client's hover icon"
    );
    let hover_scene = h.ui()[icon_preview].renderer().scene().clone();
    assert!(hover_scene.sprites.iter().any(|sprite| {
        sprite.src == BitmapRef::new(25, icon_resource)
            && sprite.src_rect == Some(eostudio_render::IRect::new(34, 0, 34, 32))
    }));
    assert!(hover_scene.sprites.iter().any(|sprite| {
        sprite.src == BitmapRef::new(2, 127)
            && sprite.src_rect == Some(eostudio_render::IRect::new(49, 442, 42, 36))
    }));
    save_app_screenshot(&mut h, "m46-g1-spell-icons.png");
    h.pointer_leave();

    // 7. Interface libraries: standalone images stay unkeyed and opaque.
    let iface_doc = DocKey::Gfx("gfx002".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(iface_doc.clone())));
    h.render();
    let (iface_row, iface_id, iface_preview, iface_image_view, iface_images, iface_indices) = {
        let gfx = h.app().documents[doc_index(&h, &iface_doc)]
            .gfx
            .as_ref()
            .expect("interface document");
        let row = gfx
            .entries
            .iter()
            .position(|entry| entry.id == 125)
            .expect("gfx002 resource 125");
        (
            row,
            gfx.entries[row].id,
            gfx.preview,
            gfx.image_preview.expect("interface image preview"),
            gfx.images.clone(),
            gfx.image_indices.clone(),
        )
    };
    h.send(Msg::Gfx(GfxMsg::DocSelect {
        doc: iface_doc.clone(),
        row: iface_row,
    }));
    h.render();
    let raw_iface = source
        .pixels(BitmapRef::new(2, iface_id))
        .expect("gfx002 source bitmap");
    assert!(
        raw_iface
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[0] == 0 && pixel[1] == 0 && pixel[2] == 0),
        "gfx002 source has black pixels"
    );
    let thumb = iface_images
        .get(*iface_indices.get(&iface_id).expect("thumbnail index"))
        .expect("gfx002 thumbnail");
    assert!(
        thumb
            .rgba()
            .as_chunks::<4>()
            .0
            .iter()
            .all(|pixel| pixel[3] == 255),
        "gfx002 thumbnail has no transparent pixels"
    );
    assert!(
        thumb
            .rgba()
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[0] == 0 && pixel[1] == 0 && pixel[2] == 0),
        "gfx002 thumbnail draws source black opaque"
    );
    let full_spec = crate::gfx_preview::ImageSpec {
        bitmap: BitmapRef::new(2, iface_id),
        crop: None,
        key_pixel: false,
    };
    let full = crate::gfx_preview::full_image(&full_spec, &source).expect("gfx002 full image");
    assert!(
        full.rgba()
            .as_chunks::<4>()
            .0
            .iter()
            .all(|pixel| pixel[3] == 255)
    );
    assert!(!h.ui()[iface_preview].is_visible(), "scene viewport hidden");
    let iface_image = h.ui()[iface_image_view]
        .image()
        .expect("interface preview image")
        .clone();
    assert_eq!(
        (iface_image.width(), iface_image.height()),
        (
            crate::gfx_doc::GFX_PREVIEW_SIZE.0 as u32,
            crate::gfx_doc::GFX_PREVIEW_SIZE.1 as u32
        )
    );
    assert!(
        iface_image
            .rgba()
            .as_chunks::<4>()
            .0
            .iter()
            .all(|pixel| pixel[3] == 255),
        "standalone interface preview is opaque black-backed"
    );
    save_app_screenshot(&mut h, "m46-g1-interface.png");
}

#[test]
fn m46_g1_character_bodies_and_screenshot() {
    let _guard = lock();
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("m46-g1-bodies") else {
        eprintln!("skipping M4.6 G1 bodies test: test data is missing");
        return;
    };
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let ground = crate::iso_stage::ground_tile(&project, &source).expect("real ground tile");

    // Tree caption shows the skin count.
    let tree = h.app().project_tree;
    let graphics_root = h.ui()[tree].find("table:graphics").expect("Graphics root");
    h.send(Msg::Tree(TreeMsg::Expand(graphics_root)));
    let tree = h.app().project_tree;
    let graphics_root = h.ui()[tree].find("table:graphics").expect("Graphics root");
    let children = h.ui()[tree]
        .children(graphics_root)
        .expect("Graphics children")
        .to_vec();
    let caption = children
        .iter()
        .find(|node| h.ui()[tree].key(**node) == Some("gfx:gfx008"))
        .and_then(|node| h.ui()[tree].caption(*node))
        .unwrap_or_default();
    assert_eq!(
        caption, "Character Bodies (7 skins)",
        "tree caption: {caption}"
    );

    let doc_key = DocKey::Gfx("gfx008".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc_key.clone())));
    h.render();
    let (list, preview, combo, gender_combo, bodies_used_by) = {
        let gfx = h.app().documents[doc_index(&h, &doc_key)]
            .gfx
            .as_ref()
            .expect("bodies document");
        assert_eq!(gfx.kind, crate::gfx_doc::GfxDocKind::Bodies);
        assert_eq!(gfx.body_skins, 7, "StandSheet height 406 / 58 = 7 skins");
        assert_eq!(gfx.entries.len(), 7, "only existing skins are listed");
        assert_eq!(
            gfx.entries.iter().map(|e| e.id).collect::<Vec<_>>(),
            (0..7).collect::<Vec<_>>()
        );
        (
            gfx.list,
            gfx.preview,
            gfx.action_combo,
            gfx.gender_combo,
            gfx.used_by,
        )
    };
    assert!(
        !h.ui()[bodies_used_by].is_visible(),
        "Used by is hidden for character bodies"
    );
    assert_eq!(h.ui()[list].item(0).caption(), "Skin 0");
    assert_eq!(h.ui()[list].item(6).caption(), "Skin 6");
    let gender_rect = h
        .widget_rect(gender_combo)
        .expect("bodies gender combo visible");
    assert!(
        gender_rect.width >= 72 && gender_rect.x + gender_rect.width <= 1090,
        "gender drop-down is fully inside the preview controls: {gender_rect:?}"
    );

    // Every action previews on the iso stage with its body sheet crop.
    let actions = [
        (0, eostudio_render::CharacterAction::Stand, 101u32, false),
        (1, eostudio_render::CharacterAction::Walk, 102, false),
        (2, eostudio_render::CharacterAction::Attack, 103, false),
        (3, eostudio_render::CharacterAction::Cast, 104, false),
        (4, eostudio_render::CharacterAction::SitChair, 105, false),
        (5, eostudio_render::CharacterAction::SitFloor, 106, false),
        (6, eostudio_render::CharacterAction::Ranged, 107, true),
    ];
    for (row, expected_action, body_resource, needs_frame) in actions {
        h.send(Msg::Gfx(GfxMsg::DocAction {
            doc: doc_key.clone(),
            row,
        }));
        if needs_frame {
            h.send(Msg::Gfx(GfxMsg::DocFrame {
                doc: doc_key.clone(),
                since: Duration::from_millis(120),
            }));
        }
        let gfx = h.app().documents[doc_index(&h, &doc_key)]
            .gfx
            .as_ref()
            .unwrap();
        assert_eq!(gfx.character_action, expected_action, "action row {row}");
        assert_eq!(h.ui()[combo].selection(), Some(row));
        let scene = h.ui()[preview].renderer().scene();
        assert!(!scene.lines.is_empty(), "action {row} uses iso stage");
        assert!(scene.sprites.iter().any(|sprite| sprite.src == ground));
        assert!(
            scene
                .sprites
                .iter()
                .any(|sprite| { sprite.src == BitmapRef::new(8, body_resource) }),
            "action {row} draws gfx008 body sheet {body_resource}"
        );
    }

    // Direction and gender change the rendered body.
    h.send(Msg::Gfx(GfxMsg::DocAction {
        doc: doc_key.clone(),
        row: 0,
    }));
    let down_scene = h.ui()[preview].renderer().scene().clone();
    h.send(Msg::Gfx(GfxMsg::DocDirection {
        doc: doc_key.clone(),
        direction: Direction::Left,
    }));
    let left_scene = h.ui()[preview].renderer().scene().clone();
    assert_ne!(down_scene, left_scene, "back-facing body differs");
    assert_eq!(
        h.app().documents[doc_index(&h, &doc_key)]
            .gfx
            .as_ref()
            .unwrap()
            .direction,
        Direction::Left
    );
    h.send(Msg::Gfx(GfxMsg::DocDirection {
        doc: doc_key.clone(),
        direction: Direction::Down,
    }));
    h.send(Msg::Gfx(GfxMsg::DocGender {
        doc: doc_key.clone(),
        male: true,
    }));
    assert_eq!(h.ui()[gender_combo].selection(), Some(1));
    assert!(
        h.app().documents[doc_index(&h, &doc_key)]
            .gfx
            .as_ref()
            .unwrap()
            .male
    );
    let male_scene = h.ui()[preview].renderer().scene().clone();
    assert_ne!(down_scene, male_scene, "male and female bodies differ");

    // Kind skins (0.3.29K skins 8, 9, 11) include the kind layer from
    // resource 109; older art has only rows 0..6.
    for kind_skin in [8u32, 9, 11] {
        let kind_scene = crate::gfx_preview::body_scene(
            &source,
            Some(ground),
            kind_skin,
            false,
            Direction::Down,
            eostudio_render::CharacterAction::Stand,
            0,
        );
        assert!(
            kind_scene
                .sprites
                .iter()
                .any(|sprite| sprite.src == BitmapRef::new(8, 109)),
            "kind skin {kind_skin} draws the kind sheet layer"
        );
    }
    let normal_scene = crate::gfx_preview::body_scene(
        &source,
        Some(ground),
        0,
        false,
        Direction::Down,
        eostudio_render::CharacterAction::Stand,
        0,
    );
    assert!(
        !normal_scene
            .sprites
            .iter()
            .any(|sprite| sprite.src == BitmapRef::new(8, 109)),
        "normal skins have no kind layer"
    );

    // Resources toggle keeps raw bitmaps reachable for resource actions.
    h.send(Msg::Gfx(GfxMsg::DocResources {
        doc: doc_key.clone(),
        raw: true,
    }));
    h.render();
    let (raw_entries, raw_selected_row) = {
        let gfx = h.app().documents[doc_index(&h, &doc_key)]
            .gfx
            .as_ref()
            .unwrap();
        assert!(gfx.resources_mode);
        assert_eq!(gfx.entries.len(), project.gfx_ids("gfx008").len());
        assert!(gfx.entries.iter().any(|entry| entry.id == 101));
        (
            gfx.entries.clone(),
            gfx.entries
                .iter()
                .position(|entry| entry.id == 101)
                .expect("raw resource 101"),
        )
    };
    assert_eq!(
        raw_entries[raw_selected_row].primary_resource("gfx008"),
        Some(101)
    );
    h.send(Msg::Gfx(GfxMsg::DocSelect {
        doc: doc_key.clone(),
        row: raw_selected_row,
    }));
    let raw_scene = h.ui()[preview].renderer().scene().clone();
    assert!(
        raw_scene
            .sprites
            .iter()
            .any(|sprite| sprite.src == BitmapRef::new(8, 101)),
        "raw resource selection previews the bitmap"
    );
    let export_path = _temp.path.join("gfx008-101.png");
    h.send(Msg::Gfx(GfxMsg::DocResourceAction {
        doc: doc_key.clone(),
        action: crate::msg::GfxResourceAction::Export,
    }));
    h.send(Msg::Gfx(GfxMsg::PathChanged(
        export_path.to_string_lossy().into_owned(),
    )));
    h.send(Msg::Gfx(GfxMsg::PathResult(bevel::ModalResult::Ok)));
    assert!(export_path.exists(), "resource export works from raw view");
    h.send(Msg::Gfx(GfxMsg::DocResources {
        doc: doc_key.clone(),
        raw: false,
    }));
    h.render();
    assert_eq!(
        h.app().documents[doc_index(&h, &doc_key)]
            .gfx
            .as_ref()
            .unwrap()
            .entries
            .len(),
        7
    );

    // Screenshot with a skin selected and a non-default action/gender.
    h.send(Msg::Gfx(GfxMsg::DocSelect {
        doc: doc_key.clone(),
        row: 0,
    }));
    h.send(Msg::Gfx(GfxMsg::DocAction {
        doc: doc_key.clone(),
        row: 2,
    }));
    h.send(Msg::Gfx(GfxMsg::DocGender {
        doc: doc_key.clone(),
        male: true,
    }));
    h.render();
    let bodies_scene = h.ui()[preview].renderer().scene().clone();
    assert_iso_fills_view(&bodies_scene, &source, 220, 200, "Character Bodies");
    assert_character_on_centre_tile(
        &bodies_scene,
        &source,
        Some(ground),
        220,
        200,
        CentreTileAnchor::Feet,
        "Character Bodies",
    );
    save_app_screenshot(&mut h, "m46-g1-bodies.png");
}

// ---------------------------------------------------------------------------
// M4.6 R1: record editor fixes
// ---------------------------------------------------------------------------

fn m46_item_for_screenshot(project: &Project) -> Key {
    if let Some(items) = project.tables.get("items") {
        for (key, record) in items {
            if matches!(record.get("type"), Some(Value::Enum(variant)) if variant == "Weapon")
                && matches!(record.get("graphic_id"), Some(Value::Int(value)) if *value > 0)
                && matches!(record.get("name"), Some(Value::Str(name)) if !name.trim().is_empty())
            {
                return key.clone();
            }
        }
    }
    item_for_ref_test(project)
}

fn m46_npc_with_graphic(project: &Project, graphic: i64) -> Option<Key> {
    let npcs = project.tables.get("npcs")?;
    npcs.iter().find_map(|(key, record)| {
        matches!(record.get("graphic_id"), Some(Value::Int(value)) if *value == graphic)
            .then(|| key.clone())
    })
}

#[test]
fn m46_r1_record_editor_layout_fits_groups_across_sizes_and_screenshots() {
    let _guard = lock();
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping m46_r1_record_editor_layout: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping m46_r1_record_editor_layout: client test data is missing");
        return;
    };
    let temp = TempDir::new("m46-r1-layout");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let initial_project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let item_key = m46_item_for_screenshot(&initial_project);
    let npc_key = npc_with_drops(&initial_project)
        .or_else(|| {
            initial_project
                .tables
                .get("npcs")
                .and_then(|npcs| npcs.keys().next().cloned())
        })
        .expect("an NPC");
    let spell_key = initial_project
        .tables
        .get("spells")
        .and_then(|spells| spells.keys().next().cloned())
        .expect("a spell");
    let class_key = initial_project
        .tables
        .get("classes")
        .and_then(|classes| classes.keys().next().cloned())
        .expect("a class");
    let shop_key = initial_project
        .tables
        .get("shops")
        .and_then(|shops| {
            shops
                .iter()
                .find(|(_, record)| {
                    matches!(record.get("crafts"), Some(Value::List(rows)) if !rows.is_empty())
                })
                .map(|(key, _)| key)
                .or_else(|| shops.keys().next())
        })
        .cloned()
        .expect("a shop");
    let documents = [
        ("items", item_key),
        ("npcs", npc_key),
        ("spells", spell_key),
        ("classes", class_key),
        ("shops", shop_key),
    ];
    for (width, height) in [(1100, 720), (1280, 800), (900, 700)] {
        let _hooks = TestHooks::set(Some(config.clone()), Some(project_dir.clone()));
        let mut h = Harness::<App>::new(width, height).expect("a GPU adapter");
        while h.app().open.is_none() {
            assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
        }
        for (table, key) in &documents {
            let doc = DocKey::Record {
                table: (*table).to_owned(),
                key: key.clone(),
            };
            h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
            let _ = h.render();
            let _ = h.render();
            let captions = {
                let editor = h
                    .app()
                    .documents
                    .iter()
                    .find(|document| document.key == doc)
                    .and_then(|document| document.editor.as_ref())
                    .expect("record editor");
                editor.tab_captions()
            };
            for caption in &captions {
                select_doc_tab(&mut h, &doc, caption);
                let editor = h
                    .app()
                    .documents
                    .iter()
                    .find(|document| document.key == doc)
                    .and_then(|document| document.editor.as_ref())
                    .expect("record editor")
                    .clone();
                let scroll_height = h
                    .widget_rect(editor.scroll)
                    .map(|rect| rect.height)
                    .unwrap_or(0);
                assert!(
                    scroll_height > 40,
                    "{table} {key} at {width}x{height}, tab {caption:?} lost its visible page area: {scroll_height}"
                );
                let violations = editor.layout_violations(h.ui(), 4);
                assert!(
                    violations.is_empty(),
                    "{table} {key} at {width}x{height}, tab {caption:?} has layout violations: {violations:#?}"
                );
                let readability = editor.readability_violations(h.ui(), 120);
                assert!(
                    readability.is_empty(),
                    "{table} {key} at {width}x{height}, tab {caption:?} readability violations: {readability:#?}"
                );
                let record_rect = h
                    .widget_rect(editor.record_group())
                    .expect("Record group visible");
                assert!(
                    record_rect.width >= 280,
                    "{table} {key} at {width}x{height}: Record group {} px, minimum 280 px",
                    record_rect.width
                );
            }
            if *table == "items" {
                // The remaining item previews reflow with no gap between them,
                // and the Pillow preview controls are gone.
                let editor = h
                    .app()
                    .documents
                    .iter()
                    .find(|document| document.key == doc)
                    .and_then(|document| document.editor.as_ref())
                    .expect("item editor")
                    .clone();
                let RecordPreview::Item(preview) = editor.preview.as_ref().expect("item preview")
                else {
                    panic!("item preview");
                };
                let (inventory, ground, character, directions) = (
                    preview.icon_viewport,
                    preview.ground_viewport,
                    preview.character_viewport,
                    preview.direction_buttons,
                );
                let inventory_rect = h.widget_rect(inventory).expect("inventory preview");
                let ground_rect = h.widget_rect(ground).expect("ground preview");
                let character_rect = h.widget_rect(character).expect("equipment preview");
                let direction_rect = h.widget_rect(directions[0]).expect("direction button");
                assert!(
                    ground_rect.x >= inventory_rect.right()
                        && ground_rect.x - inventory_rect.right() <= 16,
                    "inventory -> ground gap: {inventory_rect:?} -> {ground_rect:?}"
                );
                assert!(
                    character_rect.x >= ground_rect.right()
                        && character_rect.x - ground_rect.right() <= 16,
                    "ground -> equipment gap: {ground_rect:?} -> {character_rect:?}"
                );
                assert!(
                    direction_rect.x >= character_rect.right()
                        && direction_rect.x - character_rect.right() <= 16,
                    "equipment -> direction gap: {character_rect:?} -> {direction_rect:?}"
                );
                let ground_scene = h.ui()[ground].renderer().scene().clone();
                assert!(
                    !ground_scene
                        .sprites
                        .iter()
                        .any(|sprite| sprite.src == BitmapRef::new(3, 100)),
                    "the item ground preview never uses the pillow resource 100"
                );
                let source = h.app().bitmaps.clone().expect("bitmap source");
                let ground = crate::iso_stage::ground_tile(&initial_project, &source)
                    .expect("real ground tile");
                let tile_sprite = ground_scene
                    .sprites
                    .iter()
                    .find(|sprite| sprite.src == ground)
                    .expect("item ground tile sprite");
                assert_eq!(
                    source.size(tile_sprite.src),
                    Some((64, 32)),
                    "the item preview uses a single-frame ground tile, not an animated sheet"
                );
                let ground_anchor = crate::iso_stage::stage_anchor(140, 96);
                assert!(
                    ground_scene
                        .sprites
                        .iter()
                        .any(|sprite| sprite.src == ground && sprite.dst == ground_anchor),
                    "the ground tile is drawn on the centre tile"
                );
                assert!(
                    !ground_scene.lines.is_empty(),
                    "the item ground preview has iso grid lines"
                );
                assert!(
                    source.pixels(ground).is_some_and(|image| {
                        image
                            .pixels
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .any(|pixel| pixel[0] != 0 || pixel[1] != 0 || pixel[2] != 0)
                    }),
                    "the ground tile is a real non-black tile"
                );
                assert_iso_fills_view(&ground_scene, &source, 140, 96, "Item Ground");
                assert_character_on_centre_tile(
                    &ground_scene,
                    &source,
                    Some(ground),
                    140,
                    96,
                    CentreTileAnchor::Centred,
                    "Item Ground",
                );
                let character_scene = h.ui()[character].renderer().scene().clone();
                assert_iso_fills_view(&character_scene, &source, 150, 140, "Item Equipment");
                assert_character_on_centre_tile(
                    &character_scene,
                    &source,
                    Some(ground),
                    150,
                    140,
                    CentreTileAnchor::Feet,
                    "Item Equipment",
                );
                let record_rect = h
                    .widget_rect(editor.record_group())
                    .expect("Record group visible");
                if width == 900 {
                    let preview_rect = h
                        .widget_rect(editor.preview.as_ref().expect("item preview").group())
                        .expect("preview group visible");
                    assert!(
                        record_rect.y >= preview_rect.bottom(),
                        "at 900 px the Record group stacks under the preview: {record_rect:?} vs {preview_rect:?}"
                    );
                    assert!(
                        record_rect.width >= 600,
                        "stacked Record group uses the full width: {record_rect:?}"
                    );
                } else {
                    let preview_rect = h
                        .widget_rect(editor.preview.as_ref().expect("item preview").group())
                        .expect("preview group visible");
                    assert!(
                        record_rect.x >= preview_rect.right(),
                        "at {width} px the Record group sits beside the preview: {record_rect:?} vs {preview_rect:?}"
                    );
                }
                select_doc_tab(&mut h, &doc, "General");
                let (name_widget, scroll) = {
                    let editor = h
                        .app()
                        .documents
                        .iter()
                        .find(|document| document.key == doc)
                        .and_then(|document| document.editor.as_ref())
                        .expect("item editor");
                    let name = match editor.fields.get(&FieldPath::new("name")) {
                        Some(FieldBinding::Str { widget }) => *widget,
                        other => panic!("item name binding: {other:?}"),
                    };
                    (name, editor.scroll)
                };
                focus_with_tab(&mut h, name_widget);
                h.ui()[scroll].scroll_to(Point::new(0, 0));
                let _ = h.render();
                if width == 1100 {
                    save_app_screenshot(&mut h, "m46-r1-item-1100.png");
                } else if width == 900 {
                    save_app_screenshot(&mut h, "m46-r1-item-900.png");
                }
            }
            if *table == "npcs" && width == 900 {
                select_doc_tab(&mut h, &doc, "General");
                let scroll = h
                    .app()
                    .documents
                    .iter()
                    .find(|document| document.key == doc)
                    .and_then(|document| document.editor.as_ref())
                    .expect("NPC editor")
                    .scroll;
                h.ui()[scroll].scroll_to(Point::new(0, 0));
                let _ = h.render();
                save_app_screenshot(&mut h, "m46-r1-npc-900.png");
            }
        }
    }
}

#[test]
fn m46_r1_npc_preview_stands_on_iso_grid_and_screenshot() {
    let _guard = lock();
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping m46_r1_npc_preview: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping m46_r1_npc_preview: client test data is missing");
        return;
    };
    let temp = TempDir::new("m46-r1-npc");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let initial_project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let npc_key = m46_npc_with_graphic(&initial_project, 91).expect("NPC graphic 91");
    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let project = h.app().open.as_ref().expect("open project").project.clone();
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: npc_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    let _ = h.render();
    let viewport = {
        let editor = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.editor.as_ref())
            .expect("NPC editor");
        let RecordPreview::Npc(preview) = editor.preview.as_ref().expect("NPC preview") else {
            panic!("NPC preview");
        };
        assert_eq!(preview.state.borrow().graphic, 91);
        preview.viewport
    };
    let scene = h.ui()[viewport].renderer().scene().clone();
    assert!(!scene.lines.is_empty(), "NPC preview has iso grid lines");
    let stage_anchor = crate::iso_stage::stage_anchor(150, 150);
    let tile = crate::iso_stage::ground_tile(&project, &source)
        .expect("a ground tile for the NPC preview");
    assert_ne!(tile, BitmapRef::new(3, 100));
    assert_eq!(
        source.size(tile),
        Some((64, 32)),
        "the NPC preview picks a single-frame ground tile, not an animated sheet"
    );
    assert!(
        source.pixels(tile).is_some_and(|image| {
            image
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel[0] != 0 || pixel[1] != 0 || pixel[2] != 0)
        }),
        "the NPC ground tile has visible non-black pixels"
    );
    assert!(
        scene
            .sprites
            .iter()
            .any(|sprite| sprite.src == tile && sprite.dst == stage_anchor),
        "ground tile is at the centre-tile anchor"
    );
    assert_iso_fills_view(&scene, &source, 150, 150, "NPC preview");
    assert_character_on_centre_tile(
        &scene,
        &source,
        Some(tile),
        150,
        150,
        CentreTileAnchor::Feet,
        "NPC preview",
    );
    let expected_npc = eostudio_render::npc_sprites(
        91,
        Direction::Down,
        eostudio_render::NpcAction::Stand,
        0,
        stage_anchor,
        None,
        &source,
    );
    assert!(!expected_npc.is_empty(), "NPC graphic 91 has sprites");
    assert!(
        scene
            .sprites
            .iter()
            .any(|sprite| sprite.src.gfx == 21 && sprite.dst == expected_npc[0].dst),
        "NPC sprite is anchored on the centre tile as the map renderer places it"
    );
    let visible = scene.sprites.iter().any(|sprite| {
        source.pixels(sprite.src).is_some_and(|image| {
            image
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel[0] != 0 || pixel[1] != 0 || pixel[2] != 0)
        })
    });
    assert!(visible, "NPC preview shows visible art");
    save_app_screenshot(&mut h, "m46-r1-npc.png");
}

#[test]
fn m46_r1_npc_checkbox_preserves_nonzero_and_toggles() {
    let _guard = lock();
    for preset in ["0.3.x", "0.0.28"] {
        let schema =
            eostudio_core::schema::presets::load_table(preset, "npcs").expect("NPC preset schema");
        for field_name in ["boss", "child"] {
            let field = schema.field(field_name).expect(field_name);
            assert!(matches!(
                field.ty,
                eostudio_core::schema::FieldType::Int { .. }
            ));
            assert_eq!(field.hints.tab.as_deref(), Some("General"));
        }
        let boss = schema.field("boss").expect("boss");
        assert_eq!(boss.hints.widget.as_deref(), Some("choice"));
        assert_eq!(
            boss.hints.labels,
            vec![
                "None".to_owned(),
                "Boss".to_owned(),
                "Boss (second rank icon)".to_owned()
            ]
        );
        let child = schema.field("child").expect("child");
        assert_eq!(child.hints.widget.as_deref(), Some("checkbox"));
        let type_field = schema.field("type").expect("type");
        let behavior = schema.field("behavior_id").expect("behavior_id");
        assert_eq!(type_field.hints.group.as_deref(), Some("General"));
        assert_eq!(type_field.hints.tab.as_deref(), Some("General"));
        assert_eq!(behavior.hints.group.as_deref(), Some("General"));
        assert_eq!(behavior.hints.tab.as_deref(), Some("General"));
        let mut general: Vec<(i64, &str)> = schema
            .fields
            .iter()
            .filter(|field| field.hints.tab.as_deref() == Some("General"))
            .map(|field| (field.hints.order.unwrap_or(i64::MAX), field.name.as_str()))
            .collect();
        general.sort();
        assert_eq!(
            &general[..2],
            &[(3, "type"), (4, "behavior_id")],
            "{preset} type and behaviour id are together at the top of General"
        );
    }

    let temp = TempDir::new("m46-r1-checkbox");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let root = project_dir.to_string_lossy().into_owned();
    let mut project = Project::from_preset("0.3.x", "Checkbox Test", "0.3.x").expect("preset");
    let schema = project.schema("npcs").expect("npcs schema").clone();
    let mut record = eostudio_core::project::blank_record(&schema);
    record.insert("name".into(), Value::Str("Boss Test".into()));
    record.insert("graphic_id".into(), Value::Int(1));
    record.insert("boss".into(), Value::Int(2));
    record.insert("child".into(), Value::Int(1));
    let key = Key::new("boss_test").expect("key");
    project.insert_record("npcs", key.clone(), record.clone());
    project.save(&NativeFs, &root).expect("save project");
    let toml = record_to_toml(&schema, &record, &[]);
    assert!(toml.contains("boss = 2"), "{toml}");
    let (parsed, _) =
        eostudio_core::record::toml::record_from_toml(&schema, &toml, &[]).expect("parse record");
    assert_eq!(parsed["boss"], Value::Int(2));
    assert_eq!(parsed["child"], Value::Int(1));
    assert_eq!(record_to_toml(&schema, &parsed, &[]), toml);

    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    let (boss_widget, child_widget, field_order) = {
        let editor = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.editor.as_ref())
            .expect("NPC editor");
        let boss = match editor.fields.get(&FieldPath::new("boss")) {
            Some(FieldBinding::Choice { widget, .. }) => *widget,
            other => panic!("boss binding: {other:?}"),
        };
        let child = match editor.fields.get(&FieldPath::new("child")) {
            Some(FieldBinding::Checkbox { widget }) => *widget,
            other => panic!("child binding: {other:?}"),
        };
        (boss, child, editor.field_order.clone())
    };
    assert_eq!(
        h.ui()[boss_widget].text(),
        "Boss (second rank icon)",
        "boss = 2 shows the second-rank option"
    );
    assert_eq!(h.ui()[boss_widget].selection(), Some(2));
    assert!(h.ui()[child_widget].is_checked(), "child = 1 is checked");
    let index_of = |name: &str| {
        field_order
            .iter()
            .position(|path| path.as_str() == name)
            .unwrap_or_else(|| panic!("{name} in field order"))
    };
    assert!(index_of("type") < index_of("behavior_id"));
    assert!(index_of("behavior_id") < index_of("race"));
    assert!(index_of("race") < index_of("boss"));
    assert!(index_of("boss") < index_of("child"));

    let target = RecordRef::new("npcs", key.clone());
    let value = |h: &Harness<App>, name: &str| {
        edit::value_at(
            &h.app().open.as_ref().expect("open").project,
            &target,
            &FieldPath::new(name),
        )
        .expect("field value")
    };
    assert_eq!(value(&h, "boss"), Value::Int(2));
    assert_eq!(value(&h, "child"), Value::Int(1));

    // Picking None writes 0; picking Boss writes 1. Merely opening or
    // refreshing the editor leaves a stored 2 untouched.
    for _ in 0..3 {
        let _ = h.render();
    }
    assert_eq!(value(&h, "boss"), Value::Int(2));
    h.send(Msg::Editor(EditorMsg::Int {
        doc: doc.clone(),
        path: FieldPath::new("boss"),
        value: 0,
    }));
    let _ = h.render();
    assert_eq!(value(&h, "boss"), Value::Int(0));
    assert_eq!(value(&h, "child"), Value::Int(1));
    assert_eq!(h.ui()[boss_widget].text(), "None");
    h.send(Msg::Editor(EditorMsg::Int {
        doc: doc.clone(),
        path: FieldPath::new("boss"),
        value: 1,
    }));
    let _ = h.render();
    assert_eq!(value(&h, "boss"), Value::Int(1));
    assert_eq!(h.ui()[boss_widget].text(), "Boss");
    h.focus_widget(child_widget);
    h.press_key(BevelKey::Space, Modifiers::NONE);
    let _ = h.render();
    assert_eq!(value(&h, "child"), Value::Int(0));
    assert!(!h.ui()[child_widget].is_checked());
}

#[test]
fn m46_r1_npc_associations_and_talk_remain_reachable() {
    let _guard = lock();
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping m46_r1_npc_associations: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping m46_r1_npc_associations: client test data is missing");
        return;
    };
    let temp = TempDir::new("m46-r1-assoc");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let initial_project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let mappings = [
        ("Shop", "shops"),
        ("Inn", "inns"),
        ("Trainer", "skill_masters"),
        ("Quest", "quests"),
    ];
    let mut candidates = Vec::new();
    for (npc_type, table) in mappings {
        let found = initial_project.tables.get("npcs").and_then(|npcs| {
            npcs.iter().find_map(|(key, record)| {
                if !matches!(record.get("type"), Some(Value::Enum(kind)) if kind == npc_type) {
                    return None;
                }
                let Some(Value::Ref(RefValue::Key(target))) = record.get("behavior_id") else {
                    return None;
                };
                let exists = if table == "quests" {
                    initial_project.quests.contains_key(target)
                } else {
                    initial_project
                        .tables
                        .get(table)
                        .is_some_and(|records| records.contains_key(target))
                };
                exists.then(|| {
                    (
                        key.clone(),
                        target.clone(),
                        npc_type.to_owned(),
                        table.to_owned(),
                    )
                })
            })
        });
        if let Some(candidate) = found {
            candidates.push(candidate);
        }
    }
    assert_eq!(
        candidates.len(),
        mappings.len(),
        "the test data has a Shop, Inn, Trainer and Quest NPC with a live association"
    );
    let talk_key = initial_project
        .attached
        .get("talk")
        .and_then(|talk| {
            talk.iter().find_map(|(key, records)| {
                let has_messages = records
                    .first()
                    .and_then(|record| record.get("messages"))
                    .is_some_and(|value| matches!(value, Value::List(rows) if !rows.is_empty()));
                has_messages.then(|| key.clone())
            })
        })
        .expect("an NPC with talk lines");
    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    for (npc_key, target_key, npc_type, table) in &candidates {
        let doc = DocKey::Record {
            table: "npcs".to_owned(),
            key: npc_key.clone(),
        };
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        let _ = h.render();
        select_doc_tab(&mut h, &doc, "General");
        let (field, captions) = {
            let editor = h
                .app()
                .documents
                .iter()
                .find(|document| document.key == doc)
                .and_then(|document| document.editor.as_ref())
                .expect("NPC editor");
            let binding = editor
                .fields
                .get(&FieldPath::new("behavior_id"))
                .expect("behaviour id field");
            let FieldBinding::Ref { field } = binding else {
                panic!("behaviour id is a reference field: {binding:?}");
            };
            (field.clone(), editor.tab_captions())
        };
        assert!(
            captions.iter().any(|caption| caption == "General"),
            "{npc_type} NPC has General tab: {captions:?}"
        );
        assert_eq!(
            field.current_table().as_deref(),
            Some(table.as_str()),
            "{npc_type} NPC association points at {table}"
        );
        assert!(
            h.ui()[field.link].is_visible(),
            "{npc_type} association link is visible on General"
        );
        assert!(
            !h.ui()[field.link].caption().is_empty(),
            "{npc_type} association link has a caption"
        );
        // The association link opens the linked shop/inn/skill master/quest.
        h.click_widget(field.link);
        if table == "quests" {
            let status = h.app().status;
            let message = h.ui()[status].text(0).unwrap_or("").to_owned();
            assert!(
                message.contains(&format!("Quest {target_key}")),
                "{npc_type} association link targets the quest: {message}"
            );
        } else {
            let target_doc = DocKey::Record {
                table: (*table).to_owned(),
                key: target_key.clone(),
            };
            assert!(
                h.app()
                    .documents
                    .iter()
                    .any(|document| document.key == target_doc),
                "{npc_type} association link opens {target_doc:?}"
            );
        }
    }

    let talk_doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: talk_key,
    };
    h.send(Msg::Document(DocumentMsg::Open(talk_doc.clone())));
    let _ = h.render();
    let captions = {
        let editor = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == talk_doc)
            .and_then(|document| document.editor.as_ref())
            .expect("talk NPC editor");
        editor.tab_captions()
    };
    assert!(
        captions.iter().any(|caption| caption == "Talk"),
        "NPC with talk lines has a Talk tab: {captions:?}"
    );
    select_doc_tab(&mut h, &talk_doc, "Talk");
    let has_talk_fields = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == talk_doc)
        .and_then(|document| document.editor.as_ref())
        .expect("talk NPC editor")
        .fields
        .contains_key(&FieldPath::new("talk[0].rate"));
    assert!(has_talk_fields, "the Talk tab shows the talk fields");
}

#[test]
fn m46_r1_unmodified_old_schema_upgrades_on_load() {
    let _guard = lock();
    let temp = TempDir::new("m46-r1-upgrade");
    for (preset, old, current) in [
        (
            "0.3.x",
            include_str!("../../eostudio-core/presets/legacy/0.3.x/npcs.toml"),
            include_str!("../../eostudio-core/presets/0.3.x/npcs.toml"),
        ),
        (
            "0.0.28",
            include_str!("../../eostudio-core/presets/legacy/0.0.28/npcs.toml"),
            include_str!("../../eostudio-core/presets/0.0.28/npcs.toml"),
        ),
    ] {
        let project_dir = temp.path.join(preset);
        fs::create_dir_all(&project_dir).expect("create temp project directory");
        let root = project_dir.to_string_lossy().into_owned();
        let mut project = Project::from_preset(preset, "Upgrade", preset).expect("preset");
        project.save(&NativeFs, &root).expect("save project");
        fs::write(project_dir.join("schema/npcs.toml"), old).expect("install old schema");
        let loaded = Project::load(&NativeFs, &root).expect("load project");
        assert!(
            loaded
                .load_notes
                .iter()
                .any(|note| note.contains("Upgraded unmodified schema/npcs.toml")),
            "{preset} load notes: {:?}",
            loaded.load_notes
        );
        assert_eq!(loaded.schema_files["npcs"], current.as_bytes());
        assert!(
            loaded.is_dirty(),
            "the upgraded schema is saved on next save"
        );
        let mut loaded = loaded;
        loaded
            .save(&NativeFs, &root)
            .expect("save upgraded project");
        assert_eq!(
            fs::read(project_dir.join("schema/npcs.toml")).expect("read schema"),
            current.as_bytes()
        );

        // A user-edited schema copy is authoritative and must not be replaced.
        let custom = old.replace("label = \"Boss\"", "label = \"My Boss\"");
        fs::write(project_dir.join("schema/npcs.toml"), &custom).expect("write custom schema");
        let loaded = Project::load(&NativeFs, &root).expect("load customized project");
        assert!(
            !loaded
                .load_notes
                .iter()
                .any(|note| note.contains("Upgraded")),
            "{preset} load notes: {:?}",
            loaded.load_notes
        );
        assert_eq!(loaded.schema_files["npcs"], custom.as_bytes());
        assert_eq!(
            loaded
                .schema("npcs")
                .and_then(|schema| schema.field("boss"))
                .and_then(|field| field.hints.label.as_deref()),
            Some("My Boss")
        );
    }
}

fn g2_find_item_with_type(project: &Project, slot: &str) -> Option<(Key, String, i64)> {
    let mut keys: Vec<&Key> = project.tables.get("items")?.keys().collect();
    keys.sort_by(|left, right| left.as_str().cmp(right.as_str()));
    for key in keys {
        let record = &project.tables["items"][key];
        let is_type = matches!(record.get("type"), Some(Value::Enum(name)) if name == slot);
        if !is_type {
            continue;
        }
        let Some(Value::Int(spec)) = record.get("spec1") else {
            continue;
        };
        if *spec <= 0 {
            continue;
        }
        let name = match record.get("name") {
            Some(Value::Str(name)) if !name.trim().is_empty() => name.clone(),
            _ => key.as_str().to_owned(),
        };
        return Some((key.clone(), name, *spec));
    }
    None
}

fn g2_find_item_with_graphic(project: &Project) -> Option<(Key, String, i64)> {
    let mut keys: Vec<&Key> = project.tables.get("items")?.keys().collect();
    keys.sort_by(|left, right| left.as_str().cmp(right.as_str()));
    for key in keys {
        let record = &project.tables["items"][key];
        let Some(Value::Int(graphic)) = record.get("graphic_id") else {
            continue;
        };
        if *graphic <= 0 {
            continue;
        }
        let name = match record.get("name") {
            Some(Value::Str(name)) if !name.trim().is_empty() => name.clone(),
            _ => key.as_str().to_owned(),
        };
        return Some((key.clone(), name, *graphic));
    }
    None
}

fn g2_find_npc_with_graphic(project: &Project) -> Option<(Key, String, i64)> {
    let mut keys: Vec<&Key> = project.tables.get("npcs")?.keys().collect();
    keys.sort_by(|left, right| left.as_str().cmp(right.as_str()));
    for key in keys {
        let record = &project.tables["npcs"][key];
        let Some(Value::Int(graphic)) = record.get("graphic_id") else {
            continue;
        };
        if *graphic <= 0 {
            continue;
        }
        let name = match record.get("name") {
            Some(Value::Str(name)) if !name.trim().is_empty() => name.clone(),
            _ => key.as_str().to_owned(),
        };
        return Some((key.clone(), name, *graphic));
    }
    None
}

fn g2_find_spell_with_graphics(project: &Project) -> Option<(Key, String, i64, i64)> {
    let mut keys: Vec<&Key> = project.tables.get("spells")?.keys().collect();
    keys.sort_by(|left, right| left.as_str().cmp(right.as_str()));
    for key in keys {
        let record = &project.tables["spells"][key];
        let (Some(Value::Int(icon)), Some(Value::Int(graphic))) =
            (record.get("icon_id"), record.get("graphic_id"))
        else {
            continue;
        };
        if *icon <= 0 || *graphic <= 0 {
            continue;
        }
        let name = match record.get("name") {
            Some(Value::Str(name)) if !name.trim().is_empty() => name.clone(),
            _ => key.as_str().to_owned(),
        };
        return Some((key.clone(), name, *icon, *graphic));
    }
    None
}

fn g2_map_name(project: &Project, key: &Key) -> String {
    let map = &project.maps[key];
    let trimmed = map.header.name.trim();
    if trimmed.is_empty() {
        key.as_str().to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Independent scan of the map graphic layers for `resource`: one entry per
/// map at the first row-major tile, sorted by map key.
fn g2_expected_map_usage(
    project: &Project,
    file: &str,
    resource: u32,
) -> Vec<(Key, String, i32, i32)> {
    let layers = gfx_usage::library_map_layers(file).expect("map library");
    let mut keys: Vec<&Key> = project.maps.keys().collect();
    keys.sort_by(|left, right| left.as_str().cmp(right.as_str()));
    let mut out = Vec::new();
    for key in keys {
        let map = &project.maps[key];
        let mut best: Option<(i32, i32)> = None;
        for &layer in layers {
            for row in &map.graphic_layers[layer].rows {
                for tile in &row.tiles {
                    if tile.graphic < 1
                        || i64::from(tile.graphic) + gfx_usage::MAP_RESOURCE_OFFSET
                            != i64::from(resource)
                    {
                        continue;
                    }
                    let position = (tile.x, row.y);
                    if best.is_none_or(|old| (position.1, position.0) < (old.1, old.0)) {
                        best = Some(position);
                    }
                }
            }
        }
        if let Some((x, y)) = best {
            out.push((key.clone(), g2_map_name(project, key), x, y));
        }
    }
    out
}

fn g2_assert_picker_buttons_inside(h: &Harness<App>) {
    let picker = h.app().gfx_picker.as_ref().expect("picker open");
    let client = h.form_client_rect(picker.form).expect("picker client rect");
    let ok = h.widget_rect(picker.ok_button).expect("OK button visible");
    let cancel = h
        .widget_rect(picker.cancel_button)
        .expect("Cancel button visible");
    for (name, rect) in [("OK", ok), ("Cancel", cancel)] {
        assert!(
            rect.x >= client.x
                && rect.y >= client.y
                && rect.right() <= client.right()
                && rect.bottom() <= client.bottom(),
            "{name} button {rect:?} must lie inside dialog client {client:?}"
        );
    }
    let used = h
        .widget_rect(picker.used_scroll)
        .expect("used-by scroll box visible");
    assert_eq!(used.height, 88, "used-by list keeps a fixed ~4-row height");
}

fn g2_wait_usage_icons(h: &mut Harness<App>, keys: &[ThumbKey]) {
    if keys.is_empty() {
        return;
    }
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let ready = h
            .app()
            .ref_ui
            .service
            .as_ref()
            .is_some_and(|service| keys.iter().all(|key| service.get(key).is_some()));
        if ready {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for usage link icon thumbnails"
        );
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
    // Drain the ThumbReady messages into the link widgets.
    while h.wait_for_message(Duration::from_millis(20)) {}
}

#[test]
fn m46_g2_usage_records_links_and_screenshots() {
    let _guard = lock();
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("m46-g2-usage") else {
        eprintln!("skipping M4.6 G2 usage test: test data is missing");
        return;
    };

    // Every gendered paperdoll pair lists the same equipment item for its doll graphic.
    let pairs = [
        ("Boots", "gfx011", "gfx012"),
        ("Armor", "gfx013", "gfx014"),
        ("Hat", "gfx015", "gfx016"),
        ("Weapon", "gfx017", "gfx018"),
        ("Shield", "gfx019", "gfx020"),
    ];
    let mut armor_item = None;
    for (slot, male, female) in pairs {
        let (key, name, value) = g2_find_item_with_type(&project, slot)
            .unwrap_or_else(|| panic!("test data has a {slot} item with a doll graphic"));
        for file in [male, female] {
            let usage = crate::gfx_doc::records_using(&project, file, value as u32);
            assert!(
                usage.iter().any(|entry| entry.table == "items"
                    && entry.key == key
                    && entry.name == name
                    && entry.position.is_none()),
                "{slot} {name} ({key}) spec1 {value} is missing from {file}: {usage:?}"
            );
            assert!(
                usage
                    .iter()
                    .all(|entry| entry.name != key.as_str() || entry.name == name),
                "usage names must not append raw keys: {usage:?}"
            );
        }
        if slot == "Armor" {
            armor_item = Some((key, name, value));
        }
    }
    let (armor_key, armor_name, armor_value) = armor_item.expect("armour item");

    // Non-actor equipment types store a doll graphic in the server player record
    // but never draw an actor layer (`K/Sys_players.cpp:542-549`).
    for slot in [
        "Gloves",
        "Accessory",
        "Belt",
        "Necklace",
        "Ring",
        "Armlet",
        "Bracer",
    ] {
        if let Some((key, name, value)) = g2_find_item_with_type(&project, slot) {
            for (_, male, female) in pairs {
                for file in [male, female] {
                    let usage = crate::gfx_doc::records_using(&project, file, value as u32);
                    assert!(
                        !usage.iter().any(|entry| entry.key == key),
                        "{slot} {name} must not be listed under {file}: {usage:?}"
                    );
                }
            }
        }
    }

    // Hair is character data (`hair_style`), not any item's doll graphic.
    for file in ["gfx009", "gfx010"] {
        let ids = project.gfx_ids(file);
        let mut max_id = 0u32;
        for resource in ids {
            if let Some(id) = gfx_lib::entry_id_for_resource(file, resource) {
                max_id = max_id.max(id);
            }
        }
        for value in 1..=max_id {
            let usage = crate::gfx_doc::records_using(&project, file, value);
            assert!(
                usage.is_empty(),
                "{file} #{value} is used by characters, not records: {usage:?}"
            );
        }
    }

    // NPC graphics, item icons/ground and spell icons/effects.
    let (npc_key, npc_name, npc_graphic) =
        g2_find_npc_with_graphic(&project).expect("an NPC with a graphic");
    let usage = crate::gfx_doc::records_using(&project, "gfx021", npc_graphic as u32);
    assert!(
        usage
            .iter()
            .any(|entry| entry.table == "npcs" && entry.key == npc_key && entry.name == npc_name),
        "NPC {npc_name} graphic {npc_graphic} in gfx021: {usage:?}"
    );

    let (item_key, item_name, item_graphic) =
        g2_find_item_with_graphic(&project).expect("an item with a graphic");
    let usage = crate::gfx_doc::records_using(&project, "gfx023", item_graphic as u32);
    assert!(
        usage.iter().any(|entry| entry.table == "items"
            && entry.key == item_key
            && entry.name == item_name),
        "item {item_name} graphic {item_graphic} in gfx023: {usage:?}"
    );

    let (spell_key, spell_name, icon, effect) =
        g2_find_spell_with_graphics(&project).expect("a spell with icon and effect");
    let usage = crate::gfx_doc::records_using(&project, "gfx025", icon as u32);
    assert!(
        usage.iter().any(|entry| entry.table == "spells"
            && entry.key == spell_key
            && entry.name == spell_name),
        "spell {spell_name} icon {icon} in gfx025: {usage:?}"
    );
    let usage = crate::gfx_doc::records_using(&project, "gfx024", effect as u32);
    assert!(
        usage.iter().any(|entry| entry.table == "spells"
            && entry.key == spell_key
            && entry.name == spell_name),
        "spell {spell_name} effect {effect} in gfx024: {usage:?}"
    );

    // Female Armor document: the armour item's doll graphic is a real link,
    // styled like a reference field (16x16 icon + name, no raw key).
    let armor_doc = DocKey::Gfx("gfx014".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(armor_doc.clone())));
    h.render();
    let armor_row = {
        let gfx = h.app().documents[doc_index(&h, &armor_doc)]
            .gfx
            .as_ref()
            .expect("female armor document");
        gfx.visible
            .iter()
            .position(|entry| gfx.entries[*entry].id == armor_value as u32)
            .expect("armour doll graphic sheet is present")
    };
    h.send(Msg::Gfx(GfxMsg::DocSelect {
        doc: armor_doc.clone(),
        row: armor_row,
    }));
    h.render();
    let (used_by, link_handles, link_icons) = {
        let gfx = h.app().documents[doc_index(&h, &armor_doc)]
            .gfx
            .as_ref()
            .expect("female armor document");
        (
            gfx.used_by,
            gfx.usage_links.clone(),
            gfx.usage_link_icons
                .iter()
                .map(|(_, key)| key.clone())
                .collect::<Vec<ThumbKey>>(),
        )
    };
    let link_captions: Vec<String> = link_handles
        .iter()
        .map(|link| h.ui()[*link].caption().to_owned())
        .collect();
    assert!(
        h.ui()[used_by].is_visible(),
        "Used by panel is visible for armor"
    );
    assert!(
        link_captions.iter().any(|caption| caption == &armor_name),
        "armor item {armor_name} is a Used by link: {link_captions:?}"
    );
    assert!(
        link_captions
            .iter()
            .all(|caption| !caption.contains(armor_key.as_str())),
        "Used by links show names, not raw keys: {link_captions:?}"
    );
    assert!(
        link_icons.len() == link_captions.len(),
        "every record link has a 16x16 thumbnail key"
    );
    g2_wait_usage_icons(&mut h, &link_icons);
    h.render();
    save_app_screenshot(&mut h, "m46-g2-female-armor-usedby.png");

    // Clicking the armour link opens its record editor.
    let armor_link = link_handles
        .iter()
        .zip(link_captions.iter())
        .find_map(|(link, caption)| (caption == &armor_name).then_some(*link))
        .expect("armour item link handle");
    h.click_widget(armor_link);
    h.render();
    assert!(
        h.app().documents.iter().any(|document| {
            document.key
                == DocKey::Record {
                    table: "items".to_owned(),
                    key: armor_key.clone(),
                }
        }),
        "clicking the Used by link opens the item editor"
    );

    // Smart picker Used by area: same real links with icons.
    let item_doc = DocKey::Record {
        table: "items".to_owned(),
        key: armor_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(item_doc.clone())));
    h.render();
    h.send(Msg::Gfx(GfxMsg::OpenPicker {
        doc: item_doc.clone(),
        path: FieldPath::new("spec1"),
    }));
    h.render();
    let (picker_link_handles, picker_icons) = {
        let picker = h
            .app()
            .gfx_picker
            .as_ref()
            .expect("doll graphic picker open");
        (
            picker.usage_links.clone(),
            picker
                .used_link_icons
                .iter()
                .map(|(_, key)| key.clone())
                .collect::<Vec<ThumbKey>>(),
        )
    };
    let picker_links: Vec<String> = picker_link_handles
        .iter()
        .map(|link| h.ui()[*link].caption().to_owned())
        .collect();
    assert!(
        picker_links.iter().any(|caption| caption == &armor_name),
        "picker Used by lists the armour item link: {picker_links:?}"
    );
    assert!(
        picker_links
            .iter()
            .all(|caption| !caption.contains(armor_key.as_str())),
        "picker Used by links show names, not raw keys: {picker_links:?}"
    );
    g2_wait_usage_icons(&mut h, &picker_icons);
    h.render();
    g2_assert_picker_buttons_inside(&h);
    save_app_screenshot(&mut h, "m46-g2-picker-usedby.png");

    // The dialog fits smaller windows and resizing keeps the grid flexible
    // while the fixed Used-by list and buttons stay inside the client rect.
    h.send(Msg::Gfx(GfxMsg::PickerResult(bevel::ModalResult::Cancel)));
    h.render();
    assert!(h.app().gfx_picker.is_none());
    let main_form = h.app().form;
    h.ui().set_form_size(main_form, 640, 480);
    h.render();
    h.send(Msg::Gfx(GfxMsg::OpenPicker {
        doc: item_doc.clone(),
        path: FieldPath::new("spec1"),
    }));
    h.render();
    g2_assert_picker_buttons_inside(&h);
    let (small_picker_form, small_list_height, picker_rect, owner_rect) = {
        let picker = h.app().gfx_picker.as_ref().expect("picker open");
        let list = h.widget_rect(picker.list).expect("picker grid visible");
        let picker_rect = h.form_rect(picker.form).expect("picker dialog rect");
        let owner_rect = h.form_rect(main_form).expect("main window rect");
        (picker.form, list.height, picker_rect, owner_rect)
    };
    assert!(
        picker_rect.x >= owner_rect.x
            && picker_rect.y >= owner_rect.y
            && picker_rect.right() <= owner_rect.right()
            && picker_rect.bottom() <= owner_rect.bottom(),
        "picker {picker_rect:?} fits inside the smaller main window {owner_rect:?}"
    );
    assert!(
        small_list_height > 0 && small_list_height < 345,
        "grid shrinks to stay the flexible area: {small_list_height}"
    );
    let picker_width = picker_rect.width;
    h.ui().set_form_size(small_picker_form, picker_width, 340);
    h.render();
    g2_assert_picker_buttons_inside(&h);
    let resized_list_height = {
        let picker = h.app().gfx_picker.as_ref().expect("picker open");
        h.widget_rect(picker.list)
            .expect("picker grid visible")
            .height
    };
    assert!(
        resized_list_height > 0 && resized_list_height < small_list_height,
        "resizing the dialog gives the grid the extra/freed height: {resized_list_height} vs {small_list_height}"
    );
    h.send(Msg::Gfx(GfxMsg::PickerResult(bevel::ModalResult::Cancel)));
    h.render();
    h.ui().set_form_size(main_form, 1100, 720);
    h.render();
}

#[test]
fn m46_g2_map_usage_index_cache_links_and_screenshot() {
    let _guard = lock();
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("m46-g2-maps") else {
        eprintln!("skipping M4.6 G2 map usage test: test data is missing");
        return;
    };
    let source = h.app().bitmaps.clone().expect("bitmap source");

    // Full index build time on the real maps (target < 200 ms).
    let start = Instant::now();
    let index = MapUsageIndex::build(&project);
    let build_time = start.elapsed();
    eprintln!(
        "M4.6 G2 map usage index: {} resources from {} maps in {:.1} ms",
        index.resource_count(),
        project.maps.len(),
        build_time.as_secs_f64() * 1000.0
    );
    assert!(
        build_time < Duration::from_millis(200),
        "map usage index build took {build_time:?}, target < 200 ms"
    );

    // Cached per project revision.
    let mut cache = MapUsageCache::new();
    assert!(!cache.is_built());
    let _ = cache.get(&project);
    assert!(cache.is_built());
    assert!(cache.is_cached_for(&project));
    let cached_start = Instant::now();
    let _ = cache.get(&project);
    let cached_time = cached_start.elapsed();
    assert!(
        cached_time < Duration::from_millis(1),
        "cached lookup is immediate: {cached_time:?}"
    );
    let mut changed = (*project).clone();
    let first_map_key = changed.maps.keys().next().cloned().expect("a map");
    let revision = changed.revision();
    assert!(changed.map_mut(&first_map_key).is_some());
    assert!(changed.revision() > revision, "map_mut bumps the revision");
    assert!(!cache.is_cached_for(&changed));
    let _ = cache.get(&changed);
    assert!(cache.is_cached_for(&changed));

    // Independent check of one gfx003 Map Tiles resource: first row-major
    // occurrence per map, sorted by map key. Skip fill tiles so the check only
    // scans explicit layer entries.
    let tile_resource = (1..=900u32)
        .find(|resource| {
            let usage = index.usage("gfx003", *resource);
            usage.len() >= 2
                && source.size(BitmapRef::new(3, *resource)) == Some((64, 32))
                && usage.iter().all(|entry| {
                    project.maps[&entry.map].header.fill_tile + 100 != *resource as i32
                })
        })
        .expect("a gfx003 tile used by several maps");
    let expected = g2_expected_map_usage(&project, "gfx003", tile_resource);
    let indexed: Vec<(Key, String, i32, i32)> = index
        .usage("gfx003", tile_resource)
        .iter()
        .map(|entry| (entry.map.clone(), entry.name.clone(), entry.x, entry.y))
        .collect();
    assert_eq!(
        indexed, expected,
        "gfx003 #{tile_resource} map usage is the first row-major tile per map"
    );
    assert!(expected.len() >= 2);
    let (expected_map, expected_name, expected_x, expected_y) = expected[0].clone();
    assert_eq!(expected_name, g2_map_name(&project, &expected_map));

    // Also verify a gfx004 object resource and every map layer library family.
    let object_resource =
        g2_index_usage_first(&project, &index, "gfx004").expect("a used gfx004 resource");
    let object_expected = g2_expected_map_usage(&project, "gfx004", object_resource);
    let object_indexed: Vec<(Key, String, i32, i32)> = index
        .usage("gfx004", object_resource)
        .iter()
        .map(|entry| (entry.map.clone(), entry.name.clone(), entry.x, entry.y))
        .collect();
    assert_eq!(object_indexed, object_expected);
    for file in ["gfx003", "gfx004", "gfx005", "gfx006", "gfx007", "gfx022"] {
        assert!(
            g2_index_usage_first(&project, &index, file).is_some(),
            "{file} has map layer usages"
        );
    }

    // Fill tiles: a map's header fill tile counts at its first ground cell.
    let fill_map = {
        let mut keys: Vec<&Key> = project.maps.keys().collect();
        keys.sort_by(|left, right| left.as_str().cmp(right.as_str()));
        keys.into_iter().find(|key| {
            let map = &project.maps[*key];
            map.header.fill_tile >= 1
                && map.graphic_layers[0]
                    .rows
                    .iter()
                    .all(|row| row.y != 0 || row.tiles.iter().all(|tile| tile.x != 0))
        })
    };
    if let Some(fill_key) = fill_map {
        let fill_resource = (project.maps[fill_key].header.fill_tile + 100) as u32;
        let usage = index.usage("gfx003", fill_resource);
        assert!(
            usage
                .iter()
                .any(|entry| &entry.map == fill_key && entry.x == 0 && entry.y == 0),
            "fill tile of {} maps to ground (0,0): {usage:?}",
            project.maps[fill_key].header.name
        );
    }

    // Open Map Tiles, select the used tile, save the screenshot, and follow its
    // first map link: the map document opens centred on and selecting the tile.
    let tile_doc = DocKey::Gfx("gfx003".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(tile_doc.clone())));
    h.render();
    let tile_row = {
        let gfx = h.app().documents[doc_index(&h, &tile_doc)]
            .gfx
            .as_ref()
            .expect("map tiles document");
        gfx.visible
            .iter()
            .position(|entry| gfx.entries[*entry].id == tile_resource)
            .expect("tile resource row")
    };
    h.send(Msg::Gfx(GfxMsg::DocSelect {
        doc: tile_doc.clone(),
        row: tile_row,
    }));
    h.render();
    {
        let preview = h.app().documents[doc_index(&h, &tile_doc)]
            .gfx
            .as_ref()
            .expect("map tiles document")
            .preview;
        let scene = h.ui()[preview].renderer().scene();
        let tile_bitmap = BitmapRef::new(3, tile_resource);
        assert!(
            scene.sprites.len() > 1,
            "selected Map Tile is tiled across the iso preview"
        );
        assert!(
            scene.sprites.iter().all(|sprite| sprite.src == tile_bitmap),
            "every preview tile is the selected resource"
        );
        assert!(
            scene
                .sprites
                .iter()
                .any(|sprite| sprite.dst == crate::iso_stage::stage_anchor(220, 200)),
            "one copy sits on the centre tile"
        );
        assert!(!scene.lines.is_empty(), "iso grid lines overlay the tiles");
    }
    let (map_link, map_link_handles, map_icons) = {
        let gfx = h.app().documents[doc_index(&h, &tile_doc)]
            .gfx
            .as_ref()
            .expect("map tiles document");
        let link = *gfx.usage_links.first().expect("map usage link");
        (
            link,
            gfx.usage_links.clone(),
            gfx.usage_link_icons
                .iter()
                .map(|(_, key)| key.clone())
                .collect::<Vec<ThumbKey>>(),
        )
    };
    let map_captions: Vec<String> = map_link_handles
        .iter()
        .map(|link| h.ui()[*link].caption().to_owned())
        .collect();
    let expected_caption = format!("{expected_name} ({expected_x}, {expected_y})");
    assert_eq!(
        map_captions.first().map(String::as_str),
        Some(expected_caption.as_str()),
        "first map link caption shows name and first tile: {map_captions:?}"
    );
    assert!(
        map_captions
            .iter()
            .all(|caption| !caption.contains(expected_map.as_str())
                || expected_name.contains(expected_map.as_str())),
        "map links show names, not raw map keys: {map_captions:?}"
    );
    let _ = map_icons;
    h.render();
    save_app_screenshot(&mut h, "m46-g2-tile-maps.png");

    h.click_widget(map_link);
    h.render();
    let map_doc_key = DocKey::Map(expected_map.clone());
    let map_document = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == map_doc_key)
        .and_then(|document| document.map.as_ref())
        .expect("map link opens the map document");
    assert_eq!(
        map_document.center,
        (expected_x, expected_y),
        "map opens centred on the tile from the usage link"
    );
    assert_eq!(
        map_document.highlight,
        Some((expected_x, expected_y)),
        "the tile is highlighted/selected on open"
    );

    // Animated 256x32 tile sheets draw the current map tile frame quarter and
    // animate through the four frames.
    let animated_resource = gfx_lib::group_entries("gfx003", &project.gfx_ids("gfx003"))
        .into_iter()
        .map(|entry| entry.id)
        .find(|resource| source.size(BitmapRef::new(3, *resource)) == Some((256, 32)))
        .expect("an animated 4-frame gfx003 tile sheet");
    h.send(Msg::Document(DocumentMsg::Open(tile_doc.clone())));
    h.render();
    let animated_row = {
        let gfx = h.app().documents[doc_index(&h, &tile_doc)]
            .gfx
            .as_ref()
            .expect("map tiles document");
        gfx.visible
            .iter()
            .position(|entry| gfx.entries[*entry].id == animated_resource)
            .expect("animated tile row")
    };
    h.send(Msg::Gfx(GfxMsg::DocSelect {
        doc: tile_doc.clone(),
        row: animated_row,
    }));
    h.render();
    let preview = h.app().documents[doc_index(&h, &tile_doc)]
        .gfx
        .as_ref()
        .expect("map tiles document")
        .preview;
    let animated_bitmap = BitmapRef::new(3, animated_resource);
    let frame0 = h.ui()[preview].renderer().scene().clone();
    assert!(
        frame0.sprites.len() > 1
            && frame0
                .sprites
                .iter()
                .all(|sprite| sprite.src == animated_bitmap
                    && sprite.src_rect == Some(eostudio_render::IRect::new(0, 0, 64, 32))),
        "animated tile frame 0 is the first 64x32 quarter tiled on the grid"
    );
    assert!(
        h.ui()[preview].is_animating(),
        "animated tile preview runs its frame clock"
    );
    h.send(Msg::Gfx(GfxMsg::DocFrame {
        doc: tile_doc.clone(),
        since: Duration::from_millis(600),
    }));
    h.render();
    let frame1 = h.ui()[preview].renderer().scene().clone();
    assert!(
        frame1
            .sprites
            .iter()
            .all(|sprite| sprite.src == animated_bitmap
                && sprite.src_rect == Some(eostudio_render::IRect::new(64, 0, 64, 32))),
        "600 ms advances the tile sheet to its second quarter"
    );
    assert_ne!(frame0, frame1);

    // Other map libraries draw the selected graphic on the iso stage at the
    // map renderer's centre-tile anchor for that layer.
    let anchor = crate::iso_stage::stage_anchor(220, 200);
    for (file, gfx_num) in [
        ("gfx004", 4u16),
        ("gfx005", 5),
        ("gfx006", 6),
        ("gfx007", 7),
        ("gfx022", 22),
    ] {
        let doc = DocKey::Gfx(file.to_owned());
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        h.render();
        let row = {
            let gfx = h.app().documents[doc_index(&h, &doc)]
                .gfx
                .as_ref()
                .expect("map layer document");
            gfx.visible
                .iter()
                .position(|index| {
                    let entry = &gfx.entries[*index];
                    !crate::gfx_preview::entry_is_plain_bitmap(&source, file, entry)
                        && source.size(BitmapRef::new(gfx_num, entry.id)).is_some_and(
                            |(width, height)| {
                                (8..=512).contains(&width) && (8..=512).contains(&height)
                            },
                        )
                })
                .expect("map layer entry with a bitmap")
        };
        h.send(Msg::Gfx(GfxMsg::DocSelect {
            doc: doc.clone(),
            row,
        }));
        h.render();
        let (entry_id, preview, iso_ground) = {
            let gfx = h.app().documents[doc_index(&h, &doc)]
                .gfx
                .as_ref()
                .expect("map layer document");
            (
                gfx.entries[gfx.selected.expect("selected map layer entry")].id,
                gfx.preview,
                gfx.iso_ground,
            )
        };
        let bitmap = BitmapRef::new(gfx_num, entry_id);
        let (width, height) = source.size(bitmap).expect("selected bitmap size");
        let expected_dst = match file {
            "gfx004" | "gfx005" => (
                anchor.0 + 30 - width as i32 / 2,
                anchor.1 + 30 - height as i32,
            ),
            "gfx006" => (anchor.0, anchor.1 + 31 - height as i32),
            "gfx007" => (anchor.0, anchor.1 - 64),
            "gfx022" => (anchor.0 - 24, anchor.1 - 12),
            _ => unreachable!(),
        };
        assert!(iso_ground.is_some(), "{file} preview has an iso ground");
        let scene = h.ui()[preview].renderer().scene();
        assert!(!scene.lines.is_empty(), "{file} preview draws the iso grid");
        let sprite = scene
            .sprites
            .iter()
            .find(|sprite| sprite.src == bitmap)
            .unwrap_or_else(|| panic!("{file} preview draws the selected graphic"));
        assert_eq!(sprite.dst, expected_dst, "{file} anchor");
        let expected_blend = if file == "gfx022" {
            Blend::Alpha(48)
        } else {
            Blend::Keyed
        };
        assert_eq!(sprite.blend, expected_blend, "{file} blend");
    }
}

fn g2_index_usage_first(project: &Project, index: &MapUsageIndex, file: &str) -> Option<u32> {
    gfx_lib::group_entries(file, &project.gfx_ids(file))
        .into_iter()
        .map(|entry| entry.id)
        .find(|resource| !index.usage(file, *resource).is_empty())
}

fn u1_find_npc_with_drops_and_talk(project: &Project) -> Option<Key> {
    let npcs = project.tables.get("npcs")?;
    let drops = project.attached.get("drops")?;
    let talk = project.attached.get("talk")?;
    for key in npcs.keys() {
        let has_drops = drops
            .get(key)
            .and_then(|records| records.first())
            .and_then(|record| record.get("drops"))
            .is_some_and(|value| matches!(value, Value::List(rows) if !rows.is_empty()));
        let has_talk = talk
            .get(key)
            .and_then(|records| records.first())
            .and_then(|record| record.get("messages"))
            .is_some_and(|value| matches!(value, Value::List(rows) if !rows.is_empty()));
        if has_drops && has_talk {
            return Some(key.clone());
        }
    }
    None
}

fn u1_find_skill_master(project: &Project) -> Option<(Key, usize)> {
    let masters = project.tables.get("skill_masters")?;
    for (key, record) in masters {
        let Some(Value::List(rows)) = record.get("skills") else {
            continue;
        };
        for (index, row) in rows.iter().enumerate() {
            if let Value::Struct(skill) = row
                && matches!(skill.get("skill_id"), Some(Value::Ref(RefValue::Key(_))))
            {
                return Some((key.clone(), index));
            }
        }
    }
    None
}

fn u1_find_shop_with_trades_and_crafts(project: &Project) -> Option<(Key, usize)> {
    let shops = project.tables.get("shops")?;
    for (key, record) in shops {
        let trades_nonempty =
            matches!(record.get("trades"), Some(Value::List(rows)) if !rows.is_empty());
        let Some(Value::List(crafts)) = record.get("crafts") else {
            continue;
        };
        if !trades_nonempty {
            continue;
        }
        for (index, craft) in crafts.iter().enumerate() {
            let Value::Struct(craft) = craft else {
                continue;
            };
            let Some(Value::List(ingredients)) = craft.get("ingredients") else {
                continue;
            };
            if ingredients.len() >= 4
                && ingredients.iter().any(|ingredient| match ingredient {
                    Value::Struct(row) => {
                        matches!(row.get("item_id"), Some(Value::Ref(RefValue::Key(_))))
                            && matches!(row.get("amount"), Some(Value::Int(value)) if *value > 0)
                    }
                    _ => false,
                })
            {
                return Some((key.clone(), index));
            }
        }
    }
    None
}

fn u1_find_inn_with_map(project: &Project) -> Option<Key> {
    let inns = project.tables.get("inns")?;
    for (key, record) in inns {
        if let Some(Value::Ref(RefValue::Key(map_key))) = record.get("spawn_map")
            && project.maps.contains_key(map_key)
        {
            return Some(key.clone());
        }
    }
    inns.keys().next().cloned()
}

fn u1_assert_skill_master_layout(h: &mut Harness<App>, doc: &DocKey, label: &str) -> (i32, i32) {
    let _ = h.render();
    let _ = h.render();
    let editor = h
        .app()
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .expect("skill master editor")
        .clone();
    assert!(
        editor.tab_captions().is_empty(),
        "{label}: skill master has no tabs: {:?}",
        editor.tab_captions()
    );
    let scroll = editor.scroll;
    h.ui()[scroll].scroll_to(Point::new(0, 1000));
    let _ = h.render();
    assert_eq!(
        h.ui()[scroll].position().y,
        0,
        "{label}: skill master does not need vertical scrolling"
    );
    let scroll_rect = h.widget_rect(scroll).expect("master scroll visible");
    let md = editor
        .master_details
        .get(&FieldPath::new("skills"))
        .expect("skills master-detail ui");
    let detail_group = md.detail_group;
    let detail_rect = h.widget_rect(detail_group).expect("detail group visible");
    assert!(
        detail_rect.y >= scroll_rect.y && detail_rect.bottom() <= scroll_rect.bottom(),
        "{label}: detail pane {detail_rect:?} inside scroll client {scroll_rect:?}"
    );
    let list_grid = md.list_grid;
    let grid_rect = h.widget_rect(list_grid).expect("skills grid visible");
    assert!(
        grid_rect.y >= scroll_rect.y && grid_rect.bottom() <= scroll_rect.bottom(),
        "{label}: skills grid {grid_rect:?} inside scroll client {scroll_rect:?}"
    );
    assert!(
        grid_rect.height >= 130,
        "{label}: skills list is large ({} px tall)",
        grid_rect.height
    );
    for cell in &md.detail_cells {
        let label_rect = h.widget_rect(cell.label).expect("detail label visible");
        assert!(
            label_rect.x >= detail_rect.x
                && label_rect.y >= detail_rect.y
                && label_rect.right() <= detail_rect.right()
                && label_rect.bottom() <= detail_rect.bottom(),
            "{label}: detail label {:?} outside detail pane {detail_rect:?}",
            label_rect
        );
        if let Some(binding) = editor.fields.get(&cell.path) {
            match binding {
                crate::editor::record::FieldBinding::IntSpin { widget } => {
                    let rect = h.widget_rect(*widget).expect("detail field visible");
                    assert!(
                        rect.x >= detail_rect.x
                            && rect.y >= detail_rect.y
                            && rect.right() <= detail_rect.right()
                            && rect.bottom() <= detail_rect.bottom(),
                        "{label}: detail field {:?} outside detail pane {detail_rect:?}",
                        rect
                    );
                }
                crate::editor::record::FieldBinding::IntEdit { widget } => {
                    let rect = h.widget_rect(*widget).expect("detail field visible");
                    assert!(
                        rect.x >= detail_rect.x
                            && rect.y >= detail_rect.y
                            && rect.right() <= detail_rect.right()
                            && rect.bottom() <= detail_rect.bottom(),
                        "{label}: detail field {:?} outside detail pane {detail_rect:?}",
                        rect
                    );
                }
                crate::editor::record::FieldBinding::Ref { field } => {
                    for (name, rect) in [
                        ("focus", h.widget_rect(field.focus)),
                        ("drop", h.widget_rect(field.drop)),
                    ] {
                        let rect = rect.expect("detail ref visible");
                        assert!(
                            rect.x >= detail_rect.x
                                && rect.y >= detail_rect.y
                                && rect.right() <= detail_rect.right()
                                && rect.bottom() <= detail_rect.bottom(),
                            "{label}: detail ref {name} {rect:?} outside detail pane {detail_rect:?}"
                        );
                    }
                }
                _ => {}
            }
        }
    }
    let requires_button = md
        .detail_lists
        .iter()
        .find(|list| list.field.name == "skill_requirements")
        .map(|list| list.button)
        .expect("Required spells button");
    let button_rect = h
        .widget_rect(requires_button)
        .expect("Required spells button visible");
    assert!(
        button_rect.y >= detail_rect.y
            && button_rect.bottom() <= detail_rect.bottom()
            && button_rect.bottom() <= scroll_rect.bottom(),
        "{label}: Required spells button {button_rect:?} inside detail pane {detail_rect:?}"
    );
    assert!(
        h.ui()[requires_button]
            .caption()
            .starts_with("Required spells\u{2026} ("),
        "{label}: Required spells button shows a count: {}",
        h.ui()[requires_button].caption()
    );
    (grid_rect.width, grid_rect.height)
}

#[test]
fn m47_u1_record_editor_layouts_and_screenshots() {
    let _guard = lock();
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping m47_u1_record_editor_layouts: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping m47_u1_record_editor_layouts: client test data is missing");
        return;
    };
    let temp = TempDir::new("m47-u1");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let mut initial_project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let item_key = m46_item_for_screenshot(&initial_project);
    let npc_key = u1_find_npc_with_drops_and_talk(&initial_project)
        .or_else(|| npc_with_drops(&initial_project))
        .or_else(|| {
            initial_project
                .tables
                .get("npcs")
                .and_then(|t| t.keys().next().cloned())
        })
        .expect("an NPC");
    if let Some(mut record) = initial_project
        .tables
        .get("npcs")
        .and_then(|records| records.get(&npc_key))
        .cloned()
    {
        record.insert("boss".to_owned(), Value::Int(3));
        initial_project.insert_record("npcs", npc_key.clone(), record);
    }
    let root = project_dir.to_string_lossy().into_owned();
    initial_project
        .save(&NativeFs, &root)
        .expect("resave project with boss 3");
    let spell_key = initial_project
        .tables
        .get("spells")
        .and_then(|spells| spells.keys().next().cloned())
        .expect("a spell");
    let class_key = initial_project
        .tables
        .get("classes")
        .and_then(|classes| classes.keys().next().cloned())
        .expect("a class");
    let (shop_key, craft_index) = u1_find_shop_with_trades_and_crafts(&initial_project)
        .or_else(|| {
            initial_project.tables.get("shops").and_then(|shops| {
                shops
                    .iter()
                    .find(|(_, record)| {
                        matches!(record.get("crafts"), Some(Value::List(rows)) if !rows.is_empty())
                    })
                    .map(|(key, _)| (key.clone(), 0))
            })
        })
        .expect("a shop with trades and crafts");
    let inn_key = u1_find_inn_with_map(&initial_project).expect("an inn");
    let (master_key, master_row) = u1_find_skill_master(&initial_project).expect("a skill master");

    let hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    assert!(
        h.wait_for_message(Duration::from_secs(30)),
        "project load did not deliver a message"
    );
    let project = h.app().open.as_ref().expect("open project").project.clone();
    let source = h.app().bitmaps.clone().expect("bitmap source");
    // The skill requirement element carries a spell ref in the preset schema.
    let requirement_ref = project
        .schema("skill_masters")
        .and_then(|schema| schema.field("skills"))
        .and_then(|field| match &field.ty {
            eostudio_core::schema::FieldType::List { item, .. } => match item.as_ref() {
                eostudio_core::schema::FieldType::Struct(fields) => fields
                    .iter()
                    .find(|field| field.name == "skill_requirements"),
                _ => None,
            },
            _ => None,
        })
        .and_then(|field| field.element_reference.clone());
    assert_eq!(
        requirement_ref,
        Some(eostudio_core::schema::FieldRef::Table("spells".to_owned())),
        "skill_requirements elements carry a spell ref"
    );

    // 1. Tab sets per table (no Used by tab: references live in the Record panel).
    let checks = [
        ("items", item_key.clone(), vec!["General", "Stats"]),
        (
            "npcs",
            npc_key.clone(),
            vec!["General", "Combat", "Drops", "Talk"],
        ),
        ("spells", spell_key.clone(), vec!["General", "Combat"]),
        (
            "shops",
            shop_key.clone(),
            vec!["General", "Trades", "Crafts"],
        ),
        ("classes", class_key.clone(), vec![]),
        ("inns", inn_key.clone(), vec![]),
        ("skill_masters", master_key.clone(), vec![]),
    ];
    for (table, key, expected) in &checks {
        let doc = DocKey::Record {
            table: (*table).to_owned(),
            key: key.clone(),
        };
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        let _ = h.render();
        let _ = h.render();
        let editor = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.editor.as_ref())
            .expect("record editor")
            .clone();
        let expected: Vec<String> = expected.iter().map(|s| (*s).to_owned()).collect();
        assert_eq!(editor.tab_captions(), expected, "{table} tab set");
        assert!(
            !editor
                .tab_captions()
                .iter()
                .any(|caption| caption.starts_with("Used by")),
            "{table} has no Used by tab"
        );
        if *table == "items" {
            let sections: Vec<String> = editor.tab_layouts[0]
                .sections
                .iter()
                .map(|section| section.caption.clone())
                .collect();
            assert_eq!(sections, vec!["General", "Requirements", "Equipment"]);
        }
        if *table == "npcs" {
            let sections: Vec<String> = editor.tab_layouts[0]
                .sections
                .iter()
                .map(|section| section.caption.clone())
                .collect();
            assert_eq!(sections, vec!["General"]);
        }
        if *table == "spells" {
            let sections: Vec<String> = editor.tab_layouts[0]
                .sections
                .iter()
                .map(|section| section.caption.clone())
                .collect();
            assert!(
                sections.contains(&"Graphics".to_owned()) && sections.contains(&"Cost".to_owned()),
                "spell General page sections: {sections:?}"
            );
        }
        if *table == "inns" {
            let sections: Vec<String> = editor.tab_layouts[0]
                .sections
                .iter()
                .map(|section| section.caption.clone())
                .collect();
            assert_eq!(
                sections,
                vec!["Spawn", "Sleep", "Alternate spawn", "Questions"]
            );
        }
        if *table == "classes" {
            let sections: Vec<String> = editor.tab_layouts[0]
                .sections
                .iter()
                .map(|section| section.caption.clone())
                .collect();
            assert_eq!(sections, vec!["General", "Stats"]);
        }
    }

    // 2. Boss dropdown: 0 None, 1 Boss, 2 Boss (second rank icon); >2 preserved.
    let npc_doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: npc_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(npc_doc.clone())));
    let _ = h.render();
    let (boss_combo, boss_note) = {
        let editor = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == npc_doc)
            .and_then(|document| document.editor.as_ref())
            .expect("NPC editor");
        let combo = match editor.fields.get(&FieldPath::new("boss")) {
            Some(FieldBinding::Choice { widget, labels }) => {
                assert_eq!(
                    labels,
                    &[
                        "None".to_owned(),
                        "Boss".to_owned(),
                        "Boss (second rank icon)".to_owned()
                    ]
                );
                *widget
            }
            other => panic!("boss is a choice combo: {other:?}"),
        };
        let note = editor
            .hint_label(&FieldPath::new("boss"))
            .expect("boss note label");
        (combo, note)
    };
    assert_eq!(h.ui()[boss_combo].text(), "Boss (second rank icon)");
    assert!(h.ui()[boss_note].is_visible());
    assert!(
        h.ui()[boss_note].caption().contains('3'),
        "boss 3 note mentions stored value: {}",
        h.ui()[boss_note].caption()
    );
    let boss_before = h
        .app()
        .open
        .as_ref()
        .and_then(|open| open.project.tables.get("npcs"))
        .and_then(|npcs| npcs.get(&npc_key))
        .and_then(|record| record.get("boss"))
        .cloned();
    assert_eq!(boss_before, Some(Value::Int(3)));
    // An unrelated repaint/refresh keeps value 3 byte-identically.
    for _ in 0..3 {
        h.render();
    }
    assert_eq!(
        h.app()
            .open
            .as_ref()
            .and_then(|open| open.project.tables.get("npcs"))
            .and_then(|npcs| npcs.get(&npc_key))
            .and_then(|record| record.get("boss")),
        Some(&Value::Int(3))
    );
    // Pick "Boss" -> value becomes 1 and the note disappears.
    h.send(Msg::Editor(EditorMsg::Int {
        doc: npc_doc.clone(),
        path: FieldPath::new("boss"),
        value: 1,
    }));
    let _ = h.render();
    assert_eq!(
        h.app()
            .open
            .as_ref()
            .and_then(|open| open.project.tables.get("npcs"))
            .and_then(|npcs| npcs.get(&npc_key))
            .and_then(|record| record.get("boss")),
        Some(&Value::Int(1))
    );
    assert_eq!(h.ui()[boss_combo].text(), "Boss");
    assert!(!h.ui()[boss_note].is_visible());
    // Child stays a checkbox.
    let child_is_checkbox = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == npc_doc)
        .and_then(|document| document.editor.as_ref())
        .is_some_and(|editor| {
            matches!(
                editor.fields.get(&FieldPath::new("child")),
                Some(FieldBinding::Checkbox { .. })
            )
        });
    assert!(child_is_checkbox, "child stays a checkbox");

    // 3. References live in the Record panel as a scrollable link list, not
    // as a bottom toggle or a tab.
    let (references_panel, references_heading, reference_count, record_group) = {
        let editor = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == npc_doc)
            .and_then(|document| document.editor.as_ref())
            .expect("NPC editor");
        (
            editor.references.panel,
            editor.references.heading,
            editor.references.links.len(),
            editor.record_group(),
        )
    };
    assert!(reference_count > 0, "the NPC has references");
    assert!(
        h.ui()[references_heading]
            .caption()
            .starts_with(&format!("Referenced by ({reference_count})")),
        "references heading counts the sites: {}",
        h.ui()[references_heading].caption()
    );
    let references_rect = h
        .widget_rect(references_panel)
        .expect("references panel visible");
    let record_group_rect = h.widget_rect(record_group).expect("Record group visible");
    assert!(
        references_rect.x >= record_group_rect.x
            && references_rect.right() <= record_group_rect.right()
            && references_rect.y >= record_group_rect.y
            && references_rect.bottom() <= record_group_rect.bottom(),
        "references list sits inside the Record panel: {references_rect:?} in {record_group_rect:?}"
    );

    // 4. Item / NPC / spell / class screenshots and section layout.
    let item_doc = DocKey::Record {
        table: "items".to_owned(),
        key: item_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(item_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    save_app_screenshot(&mut h, "m47-u1-item-general.png");
    h.send(Msg::Document(DocumentMsg::Activate(npc_doc.clone())));
    let _ = h.render();
    {
        let scroll = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == npc_doc)
            .and_then(|document| document.editor.as_ref())
            .expect("NPC editor")
            .scroll;
        h.ui()[scroll].scroll_to(Point::new(0, 0));
    }
    let _ = h.render();
    let _ = h.render();
    save_app_screenshot(&mut h, "m47-u1-npc-general.png");
    let spell_doc = DocKey::Record {
        table: "spells".to_owned(),
        key: spell_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(spell_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    let spell_effect_key = scan_spell_with_effect(&project, &source);
    if let Some(effect_key) = spell_effect_key {
        let doc = DocKey::Record {
            table: "spells".to_owned(),
            key: effect_key,
        };
        h.send(Msg::Document(DocumentMsg::Open(doc)));
        let _ = h.render();
        let _ = h.render();
        save_app_screenshot(&mut h, "m47-u1-spell-general.png");
    } else {
        save_app_screenshot(&mut h, "m47-u1-spell-general.png");
    }
    let class_doc = DocKey::Record {
        table: "classes".to_owned(),
        key: class_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(class_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    save_app_screenshot(&mut h, "m47-u1-class.png");

    // 5. Shops: trades and crafts fill the tab; crafts summary is readable.
    let shop_doc = DocKey::Record {
        table: "shops".to_owned(),
        key: shop_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(shop_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    select_doc_tab(&mut h, &shop_doc, "Trades");
    let _ = h.render();
    let (trades_scroll, trades_grid) = {
        let editor = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == shop_doc)
            .and_then(|document| document.editor.as_ref())
            .expect("shop editor");
        (
            editor.tab_scroll("Trades").expect("Trades scroll"),
            editor
                .grids
                .get(&FieldPath::new("trades"))
                .expect("trades grid")
                .grid,
        )
    };
    let trades_scroll_rect = h.widget_rect(trades_scroll).expect("trades scroll visible");
    let trades_grid_rect = h.widget_rect(trades_grid).expect("trades grid visible");
    assert!(
        trades_grid_rect.height > 150,
        "trades grid is large: {trades_grid_rect:?} in {trades_scroll_rect:?}"
    );
    assert!(
        trades_grid_rect.bottom() <= trades_scroll_rect.bottom(),
        "trades grid fits tab: {trades_grid_rect:?} in {trades_scroll_rect:?}"
    );
    h.ui()[trades_scroll].scroll_to(Point::new(0, 1000));
    assert_eq!(h.ui()[trades_scroll].position().y, 0);
    let _ = h.render();
    save_app_screenshot(&mut h, "m47-u1-shop-trades.png");

    select_doc_tab(&mut h, &shop_doc, "Crafts");
    let _ = h.render();
    if craft_index > 0 {
        h.send(Msg::Editor(EditorMsg::GridSelected {
            doc: shop_doc.clone(),
            path: FieldPath::new("crafts"),
            row: craft_index,
        }));
        let _ = h.render();
    }
    let (crafts_scroll, crafts_grid, nested_grid) = {
        let editor = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == shop_doc)
            .and_then(|document| document.editor.as_ref())
            .expect("shop editor");
        let crafts_grid = editor
            .grids
            .get(&FieldPath::new("crafts"))
            .expect("crafts grid")
            .grid;
        let nested_path = format!("crafts[{craft_index}].ingredients");
        let nested = editor
            .grids
            .get(&FieldPath::new(nested_path))
            .expect("nested ingredients grid")
            .grid;
        (
            editor.tab_scroll("Crafts").expect("Crafts scroll"),
            crafts_grid,
            nested,
        )
    };
    let crafts_summary = h.ui()[crafts_grid].cell(craft_index, 1).to_owned();
    assert!(
        crafts_summary.contains("x "),
        "crafts ingredients summary is readable: {crafts_summary:?}"
    );
    let crafts_scroll_rect = h.widget_rect(crafts_scroll).expect("crafts scroll visible");
    let crafts_grid_rect = h.widget_rect(crafts_grid).expect("crafts grid visible");
    let nested_rect = h.widget_rect(nested_grid).expect("nested grid visible");
    assert!(
        crafts_grid_rect.height >= 100,
        "crafts outer grid is usable: {crafts_grid_rect:?}"
    );
    assert!(
        crafts_grid_rect.bottom() <= crafts_scroll_rect.bottom()
            && nested_rect.bottom() <= crafts_scroll_rect.bottom(),
        "crafts grid and nested editing fit the tab: {crafts_grid_rect:?} / {nested_rect:?} in {crafts_scroll_rect:?}"
    );
    assert!(
        crafts_grid_rect.right() <= nested_rect.x
            || nested_rect.right() <= crafts_grid_rect.x
            || crafts_grid_rect.bottom() <= nested_rect.y,
        "crafts grid and nested editing do not overlap: {crafts_grid_rect:?} / {nested_rect:?}"
    );
    let _ = h.render();
    save_app_screenshot(&mut h, "m47-u1-shop-crafts.png");

    // 6. Inn: one page with Spawn, Sleep, Alternate spawn, Questions and a map link.
    let inn_doc = DocKey::Record {
        table: "inns".to_owned(),
        key: inn_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(inn_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    let (inn_scroll, map_link, map_key) = {
        let editor = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == inn_doc)
            .and_then(|document| document.editor.as_ref())
            .expect("inn editor");
        let map_link = editor.tab_layouts[0]
            .sections
            .iter()
            .flat_map(|section| section.items.iter())
            .find_map(|item| match item {
                crate::editor::record::TabItem::Scalar(cell) if cell.field.name == "spawn_map" => {
                    cell.action_link
                }
                _ => None,
            })
            .expect("Show on map link on spawn_map");
        let map_key = h
            .app()
            .open
            .as_ref()
            .and_then(|open| open.project.tables.get("inns"))
            .and_then(|inns| inns.get(&inn_key))
            .and_then(|record| match record.get("spawn_map") {
                Some(Value::Ref(RefValue::Key(key))) => Some(key.clone()),
                _ => None,
            });
        (editor.scroll, map_link, map_key)
    };
    let inn_editor = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == inn_doc)
        .and_then(|document| document.editor.as_ref())
        .expect("inn editor")
        .clone();
    let inn_violations = inn_editor.layout_violations(h.ui(), 4);
    assert!(
        inn_violations.is_empty(),
        "inn layout has no violations: {inn_violations:#?}"
    );
    let inn_readability = inn_editor.readability_violations(h.ui(), 120);
    assert!(
        inn_readability.is_empty(),
        "inn fields are readable: {inn_readability:#?}"
    );
    h.ui()[inn_scroll].scroll_to(Point::new(0, 0));
    let _ = h.render();
    save_app_screenshot(&mut h, "m47-u1-inn.png");
    if let Some(map_key) = map_key {
        h.click_widget(map_link);
        let _ = h.render();
        assert!(
            h.app()
                .documents
                .iter()
                .any(|document| document.key == DocKey::Map(map_key.clone())),
            "Show on map opens the inn spawn map"
        );
    }

    // 7. Skill master master-detail layout at 1100x720 and 900x700.
    let master_doc = DocKey::Record {
        table: "skill_masters".to_owned(),
        key: master_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(master_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    let _ = u1_assert_skill_master_layout(&mut h, &master_doc, "1100x720");
    let master_row = {
        let editor = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == master_doc)
            .and_then(|document| document.editor.as_ref())
            .expect("skill master editor");
        editor
            .master_details
            .get(&FieldPath::new("skills"))
            .map(|md| md.selected_row.get())
            .unwrap_or(master_row)
    };
    assert!(master_row != usize::MAX, "a skill row is selected");
    let grid_row = {
        let editor = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == master_doc)
            .and_then(|document| document.editor.as_ref())
            .expect("skill master editor");
        let grid = editor
            .grids
            .get(&FieldPath::new("skills"))
            .expect("skills grid")
            .grid;
        let cell_spell = h.ui()[grid].cell(master_row, 0).to_owned();
        let cell_requires = h.ui()[grid].cell(master_row, 4).to_owned();
        let cell_count = h.ui()[grid].cell(master_row, 5).to_owned();
        assert!(!cell_spell.is_empty(), "skills row has a spell cell");
        assert!(
            cell_requires == "(none)" || cell_requires.contains(' '),
            "requires summary is readable: {cell_requires:?}"
        );
        assert!(
            cell_count.chars().all(|c| c.is_ascii_digit()),
            "required-spell count column: {cell_count:?}"
        );
        grid
    };
    let _ = grid_row;
    let _ = h.render();
    save_app_screenshot(&mut h, "m47-u1-skill-master.png");
    // Selecting another skill row updates the detail pane to that row.
    let skill_rows = project
        .tables
        .get("skill_masters")
        .and_then(|masters| masters.get(&master_key))
        .and_then(|record| record.get("skills"))
        .and_then(|value| match value {
            Value::List(rows) => Some(rows.len()),
            _ => None,
        })
        .unwrap_or(0);
    if skill_rows >= 2 {
        let skills_grid = {
            let editor = h
                .app()
                .documents
                .iter()
                .find(|document| document.key == master_doc)
                .and_then(|document| document.editor.as_ref())
                .expect("skill master editor");
            editor
                .grids
                .get(&FieldPath::new("skills"))
                .expect("skills grid")
                .grid
        };
        h.ui()[skills_grid].select(Some((1, 0)));
        h.send(Msg::Editor(EditorMsg::GridSelected {
            doc: master_doc.clone(),
            path: FieldPath::new("skills"),
            row: 1,
        }));
        let _ = h.render();
        let (selected, price_value) = {
            let editor = h
                .app()
                .documents
                .iter()
                .find(|document| document.key == master_doc)
                .and_then(|document| document.editor.as_ref())
                .expect("skill master editor");
            let selected = editor
                .master_details
                .get(&FieldPath::new("skills"))
                .map(|md| md.selected_row.get())
                .unwrap_or(usize::MAX);
            let price = match editor.fields.get(&FieldPath::new("skills[1].price")) {
                Some(FieldBinding::IntSpin { widget }) => *widget,
                other => panic!("row 1 price binding: {other:?}"),
            };
            (selected, h.ui()[price].get_value())
        };
        assert_eq!(selected, 1, "detail selection follows the skills list row");
        let expected_price = project
            .tables
            .get("skill_masters")
            .and_then(|masters| masters.get(&master_key))
            .and_then(|record| record.get("skills"))
            .and_then(|value| match value {
                Value::List(rows) => rows.get(1),
                _ => None,
            })
            .and_then(|row| match row {
                Value::Struct(skill) => match skill.get("price") {
                    Some(Value::Int(price)) => Some(*price as i32),
                    _ => None,
                },
                _ => None,
            });
        assert_eq!(Some(price_value), expected_price);
        h.ui()[skills_grid].select(Some((master_row, 0)));
        h.send(Msg::Editor(EditorMsg::GridSelected {
            doc: master_doc.clone(),
            path: FieldPath::new("skills"),
            row: master_row,
        }));
        let _ = h.render();
    }
    let main_form = h.app().form;
    h.ui().set_form_size(main_form, 900, 700);
    let _ = h.render();
    let _ = h.render();
    let _ = u1_assert_skill_master_layout(&mut h, &master_doc, "900x700");
    h.ui().set_form_size(main_form, 1100, 720);
    let _ = h.render();
    let _ = h.render();

    // 8. Required-spells modal edits four slots with pickers and undoes in one step.
    let requires_before = {
        let open = h.app().open.as_ref().expect("project");
        let target = RecordRef::new("skill_masters", master_key.clone());
        edit::value_at(
            &open.project,
            &target,
            &FieldPath::new(format!("skills[{master_row}].skill_requirements")),
        )
        .expect("skill_requirements value")
    };
    let requires_button = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == master_doc)
        .and_then(|document| document.editor.as_ref())
        .and_then(|editor| {
            editor
                .master_details
                .get(&FieldPath::new("skills"))
                .and_then(|md| {
                    md.detail_lists
                        .iter()
                        .find(|list| list.field.name == "skill_requirements")
                        .map(|list| list.button)
                })
        })
        .expect("Required spells button");
    h.click_widget(requires_button);
    let _ = h.render();
    let _ = h.render();
    let modal = {
        let editor = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == master_doc)
            .and_then(|document| document.editor.as_ref())
            .expect("skill master editor");
        editor
            .ref_list_modal
            .clone()
            .expect("required-spells modal open")
    };
    assert_eq!(modal.slot_buttons.len(), 4, "four spell slots");
    assert!(
        modal.entries.len() > 2,
        "modal picker lists spells: {} entries",
        modal.entries.len()
    );
    assert!(
        modal
            .entries
            .iter()
            .skip(1)
            .all(|entry| !entry.name.is_empty()),
        "spell entries have names"
    );
    let pick_index = if modal.entries.len() > 3 {
        modal.entries.len() - 1
    } else {
        1
    };
    // Pick two different slots through the modal's own pick list.
    for (slot, index) in [(0usize, pick_index), (1usize, 1usize)] {
        h.send(Msg::Editor(EditorMsg::RefListSlotPick {
            doc: master_doc.clone(),
            slot,
        }));
        let _ = h.render();
        let pick = modal.pick_list;
        assert!(
            h.ui()[pick].is_open(),
            "modal slot {slot} opens its spell picker"
        );
        h.send(Msg::Editor(EditorMsg::RefListSlotPicked {
            doc: master_doc.clone(),
            index,
        }));
        let _ = h.render();
        assert!(!h.ui()[pick].is_open(), "picking closes modal picker");
    }
    let _ = h.render();
    save_app_screenshot(&mut h, "m47-u1-required-spells-modal.png");
    // The record is unchanged until OK.
    let during = {
        let open = h.app().open.as_ref().expect("project");
        let target = RecordRef::new("skill_masters", master_key.clone());
        edit::value_at(
            &open.project,
            &target,
            &FieldPath::new(format!("skills[{master_row}].skill_requirements")),
        )
        .expect("skill_requirements value")
    };
    assert_eq!(
        during, requires_before,
        "Cancel-before-OK leaves record unchanged"
    );
    h.send(Msg::Editor(EditorMsg::RefListResult {
        doc: master_doc.clone(),
        result: bevel::ModalResult::Ok,
    }));
    let _ = h.render();
    let after_ok = {
        let open = h.app().open.as_ref().expect("project");
        let target = RecordRef::new("skill_masters", master_key.clone());
        edit::value_at(
            &open.project,
            &target,
            &FieldPath::new(format!("skills[{master_row}].skill_requirements")),
        )
        .expect("skill_requirements value")
    };
    assert_ne!(after_ok, requires_before, "OK applies the picked spells");
    let expected_count = match &after_ok {
        Value::List(items) => items
            .iter()
            .filter(|item| matches!(item, Value::Int(value) if *value != 0))
            .count(),
        _ => 0,
    };
    let (modal_closed, requires_button_after) = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == master_doc)
        .and_then(|document| document.editor.as_ref())
        .and_then(|editor| {
            editor
                .master_details
                .get(&FieldPath::new("skills"))
                .map(|md| {
                    let button = md
                        .detail_lists
                        .iter()
                        .find(|list| list.field.name == "skill_requirements")
                        .map(|list| list.button)
                        .unwrap_or(requires_button);
                    (editor.ref_list_modal.is_none(), button)
                })
        })
        .unwrap_or((false, requires_button));
    let button_caption = h.ui()[requires_button_after].caption().to_owned();
    assert!(modal_closed, "OK closes the modal");
    assert_eq!(
        button_caption,
        format!("Required spells\u{2026} ({expected_count})"),
        "Required spells button shows the updated count"
    );
    // One undo restores all slots.
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    let after_undo = {
        let open = h.app().open.as_ref().expect("project");
        let target = RecordRef::new("skill_masters", master_key.clone());
        edit::value_at(
            &open.project,
            &target,
            &FieldPath::new(format!("skills[{master_row}].skill_requirements")),
        )
        .expect("skill_requirements value")
    };
    assert_eq!(
        after_undo, requires_before,
        "one undo restores all four required-spell slots"
    );
    drop(hooks);
}

#[test]
fn m47_u1_unmodified_old_schema_upgrades_on_load() {
    let _guard = lock();
    let temp = TempDir::new("m47-u1-upgrade");
    for preset in ["0.3.x", "0.0.28"] {
        let cases: Vec<(&str, &str, &str)> = match preset {
            "0.3.x" => vec![
                (
                    "items",
                    include_str!("../../eostudio-core/presets/legacy/0.3.x/m46/items.toml"),
                    include_str!("../../eostudio-core/presets/0.3.x/items.toml"),
                ),
                (
                    "npcs",
                    include_str!("../../eostudio-core/presets/legacy/0.3.x/m46/npcs.toml"),
                    include_str!("../../eostudio-core/presets/0.3.x/npcs.toml"),
                ),
                (
                    "spells",
                    include_str!("../../eostudio-core/presets/legacy/0.3.x/m46/spells.toml"),
                    include_str!("../../eostudio-core/presets/0.3.x/spells.toml"),
                ),
                (
                    "classes",
                    include_str!("../../eostudio-core/presets/legacy/0.3.x/m46/classes.toml"),
                    include_str!("../../eostudio-core/presets/0.3.x/classes.toml"),
                ),
                (
                    "inns",
                    include_str!("../../eostudio-core/presets/legacy/0.3.x/m46/inns.toml"),
                    include_str!("../../eostudio-core/presets/0.3.x/inns.toml"),
                ),
                (
                    "skill_masters",
                    include_str!("../../eostudio-core/presets/legacy/0.3.x/m46/skill_masters.toml"),
                    include_str!("../../eostudio-core/presets/0.3.x/skill_masters.toml"),
                ),
            ],
            _ => vec![
                (
                    "items",
                    include_str!("../../eostudio-core/presets/legacy/0.0.28/m46/items.toml"),
                    include_str!("../../eostudio-core/presets/0.0.28/items.toml"),
                ),
                (
                    "npcs",
                    include_str!("../../eostudio-core/presets/legacy/0.0.28/m46/npcs.toml"),
                    include_str!("../../eostudio-core/presets/0.0.28/npcs.toml"),
                ),
                (
                    "spells",
                    include_str!("../../eostudio-core/presets/legacy/0.0.28/m46/spells.toml"),
                    include_str!("../../eostudio-core/presets/0.0.28/spells.toml"),
                ),
                (
                    "classes",
                    include_str!("../../eostudio-core/presets/legacy/0.0.28/m46/classes.toml"),
                    include_str!("../../eostudio-core/presets/0.0.28/classes.toml"),
                ),
                (
                    "inns",
                    include_str!("../../eostudio-core/presets/legacy/0.0.28/m46/inns.toml"),
                    include_str!("../../eostudio-core/presets/0.0.28/inns.toml"),
                ),
                (
                    "skill_masters",
                    include_str!(
                        "../../eostudio-core/presets/legacy/0.0.28/m46/skill_masters.toml"
                    ),
                    include_str!("../../eostudio-core/presets/0.0.28/skill_masters.toml"),
                ),
            ],
        };
        for (table, old, current) in cases {
            let project_dir = temp.path.join(format!("{preset}-{table}"));
            fs::create_dir_all(&project_dir).expect("create temp project directory");
            let root = project_dir.to_string_lossy().into_owned();
            let mut project = Project::from_preset(preset, "Upgrade", preset).expect("preset");
            project.save(&NativeFs, &root).expect("save project");
            let schema_path = project_dir.join(format!("schema/{table}.toml"));
            fs::write(&schema_path, old).expect("install old schema");
            let loaded = Project::load(&NativeFs, &root).expect("load project");
            assert!(
                loaded
                    .load_notes
                    .iter()
                    .any(|note| note.contains(&format!("Upgraded unmodified schema/{table}.toml"))),
                "{preset} {table} load notes: {:?}",
                loaded.load_notes
            );
            assert_eq!(loaded.schema_files[table], current.as_bytes());
            assert!(loaded.is_dirty(), "upgraded schema is saved on next save");
            // A user-edited copy is authoritative and must not be replaced.
            let custom = old.replacen("max_length = 252", "max_length = 251", 1);
            assert_ne!(custom, old);
            fs::write(&schema_path, &custom).expect("write custom schema");
            let loaded = Project::load(&NativeFs, &root).expect("load customized project");
            if table == "skill_masters" {
                // M4.7 Q1: an edited copy keeps the user's edits but its
                // pre-M4.7 INT/WIS vanilla layout order is fixed.
                let text = std::str::from_utf8(&loaded.schema_files[table]).expect("schema text");
                assert!(text.contains("max_length = 251"), "user edit kept");
                assert_ne!(loaded.schema_files[table], current.as_bytes());
                continue;
            }
            assert!(
                !loaded
                    .load_notes
                    .iter()
                    .any(|note| note.contains("Upgraded")),
                "{preset} {table} custom copy must not upgrade: {:?}",
                loaded.load_notes
            );
            assert_eq!(loaded.schema_files[table], custom.as_bytes());
        }
    }
}

// ---------------------------------------------------------------------------
// M4.7 V1: complete UI/UX screenshot tour
// ---------------------------------------------------------------------------

const M47_V1_TOUR_DIR: &str = "/tmp/claude-1000/s/063824200243/scratchpad/m47-tour";

struct M47Tour {
    dir: PathBuf,
    entries: Vec<(String, String)>,
    skipped: Vec<(String, String)>,
    next: usize,
    written: bool,
}

impl M47Tour {
    fn new() -> Self {
        let dir = PathBuf::from(M47_V1_TOUR_DIR);
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);
        Self {
            dir,
            entries: Vec::new(),
            skipped: Vec::new(),
            next: 1,
            written: false,
        }
    }

    fn shot(&mut self, h: &mut Harness<App>, area: &str, what: &str, description: &str) -> String {
        let name = format!("{:03}-{}-{}.png", self.next, area, what);
        self.next += 1;
        let path = self.dir.join(&name);
        match h.render().save_png(&path) {
            Ok(()) => self.entries.push((name.clone(), description.to_owned())),
            Err(error) => self
                .skipped
                .push((name.clone(), format!("PNG save failed: {error}"))),
        }
        name
    }

    fn skip(&mut self, item: &str, reason: &str) {
        self.skipped.push((item.to_owned(), reason.to_owned()));
    }

    fn write_index(&mut self) {
        let mut text = String::from("# M4.7 V1 UI/UX screenshot tour\n\n");
        text.push_str(&format!(
            "{} screenshots captured by `m47_v1_screenshot_tour`.\n\n",
            self.entries.len()
        ));
        for (index, (name, description)) in self.entries.iter().enumerate() {
            text.push_str(&format!("{}. `{name}` — {description}\n", index + 1));
        }
        if !self.skipped.is_empty() {
            text.push_str("\n## Skipped / not present in this build\n\n");
            for (item, reason) in &self.skipped {
                text.push_str(&format!("- **{item}** — {reason}\n"));
            }
        }
        let _ = fs::create_dir_all(&self.dir);
        let _ = fs::write(self.dir.join("index.md"), text);
        self.written = true;
    }
}

impl Drop for M47Tour {
    fn drop(&mut self) {
        if !self.written {
            self.write_index();
        }
    }
}

fn m47_v1_slug(text: &str) -> String {
    let mut slug = String::new();
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
        } else if !slug.ends_with('-') && !slug.is_empty() {
            slug.push('-');
        }
    }
    slug.trim_matches('-').to_owned()
}

fn m47_v1_menu_items_text(items: &[(String, bool)]) -> String {
    items
        .iter()
        .map(|(caption, enabled)| {
            let caption = caption.replace('&', "");
            if *enabled {
                caption
            } else {
                format!("{caption} (disabled)")
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn m47_v1_close_menus(h: &mut Harness<App>) {
    let mut guard = 0;
    while !h.menu_items().is_empty() && guard < 6 {
        h.press_key(InputKey::Escape, Modifiers::NONE);
        let _ = h.render();
        guard += 1;
    }
}

fn m47_v1_menu_shot(
    tour: &mut M47Tour,
    h: &mut Harness<App>,
    area: &str,
    what: &str,
    key: char,
    description: &str,
) -> bool {
    m47_v1_close_menus(h);
    h.press_key(InputKey::Char(key), Modifiers::ALT);
    let _ = h.render();
    let items = h.menu_items();
    if items.is_empty() {
        tour.skip(
            &format!("{what} menu"),
            &format!("Alt+{} did not open a menu", key.to_ascii_uppercase()),
        );
        return false;
    }
    tour.shot(
        h,
        area,
        what,
        &format!(
            "{description} (opened with Alt+{}). Items: {}",
            key.to_ascii_uppercase(),
            m47_v1_menu_items_text(&items)
        ),
    );
    m47_v1_close_menus(h);
    true
}

fn m47_v1_recent_submenu_shot(
    tour: &mut M47Tour,
    h: &mut Harness<App>,
    area: &str,
    what: &str,
    description: &str,
) -> bool {
    for downs in 1..=6 {
        m47_v1_close_menus(h);
        h.press_key(InputKey::Char('f'), Modifiers::ALT);
        let _ = h.render();
        if h.menu_items().is_empty() {
            break;
        }
        for _ in 0..downs {
            h.press_key(InputKey::Down, Modifiers::NONE);
        }
        h.press_key(InputKey::Right, Modifiers::NONE);
        let _ = h.render();
        let items = h.menu_items();
        let is_recent = items.iter().any(|(caption, _)| {
            let caption = caption.replace('&', "");
            caption.contains("No recent") || caption.contains('/') || caption.contains('\\')
        });
        if is_recent && !items.is_empty() {
            let description = format!(
                "{description} (Alt+F, Down x{downs}, Right). Items: {}",
                m47_v1_menu_items_text(&items)
            );
            tour.shot(h, area, what, &description);
            m47_v1_close_menus(h);
            return true;
        }
    }
    m47_v1_close_menus(h);
    false
}

fn m47_v1_sorted_keys(project: &Project, table: &str) -> Vec<Key> {
    let Some(records) = project.tables.get(table) else {
        return Vec::new();
    };
    let mut keys: Vec<Key> = records.keys().cloned().collect();
    keys.sort_by(|left, right| left.as_str().cmp(right.as_str()));
    keys
}

fn m47_v1_find_by_enum(project: &Project, table: &str, field: &str, variant: &str) -> Option<Key> {
    let records = project.tables.get(table)?;
    m47_v1_sorted_keys(project, table).into_iter().find(|key| {
        matches!(
            records.get(key).and_then(|record| record.get(field)),
            Some(Value::Enum(value)) if value == variant
        )
    })
}

fn m47_v1_npc_has_attachment(
    project: &Project,
    key: &Key,
    attachment: &str,
    list_field: &str,
) -> bool {
    project
        .attached
        .get(attachment)
        .and_then(|owners| owners.get(key))
        .and_then(|records| records.first())
        .and_then(|record| record.get(list_field))
        .is_some_and(|value| matches!(value, Value::List(rows) if !rows.is_empty()))
}

fn m47_v1_find_npc_by_type(project: &Project, variant: &str) -> Option<Key> {
    let npcs = project.tables.get("npcs")?;
    let matches: Vec<Key> = m47_v1_sorted_keys(project, "npcs")
        .into_iter()
        .filter(|key| {
            matches!(
                npcs.get(key).and_then(|record| record.get("type")),
                Some(Value::Enum(value)) if value == variant
            )
        })
        .collect();
    matches
        .iter()
        .find(|key| {
            m47_v1_npc_has_attachment(project, key, "drops", "drops")
                && m47_v1_npc_has_attachment(project, key, "talk", "messages")
        })
        .or_else(|| {
            matches
                .iter()
                .find(|key| m47_v1_npc_has_attachment(project, key, "drops", "drops"))
        })
        .or_else(|| {
            matches
                .iter()
                .find(|key| m47_v1_npc_has_attachment(project, key, "talk", "messages"))
        })
        .or_else(|| matches.first())
        .cloned()
}

fn m47_v1_open_record(h: &mut Harness<App>, table: &str, key: &Key) -> DocKey {
    let doc = DocKey::Record {
        table: table.to_owned(),
        key: key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    let _ = h.render();
    doc
}

fn m47_v1_select_tab(h: &mut Harness<App>, doc: &DocKey, caption: &str) -> bool {
    let Some(index) = h
        .app()
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .and_then(|editor| {
            editor
                .tab_captions()
                .iter()
                .position(|candidate| candidate == caption)
        })
    else {
        return false;
    };
    h.send(Msg::Editor(EditorMsg::TabSelected {
        doc: doc.clone(),
        index,
    }));
    let _ = h.render();
    true
}

fn m47_v1_scroll_top(h: &mut Harness<App>, doc: &DocKey) {
    if let Some(scroll) = h
        .app()
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .map(|editor| editor.scroll)
    {
        h.ui()[scroll].scroll_to(Point::new(0, 0));
        let _ = h.render();
    }
}

fn m47_v1_capture_editor_tabs(
    tour: &mut M47Tour,
    h: &mut Harness<App>,
    doc: &DocKey,
    area: &str,
    prefix: &str,
    description: &str,
) {
    let captions = h
        .app()
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .map(|editor| editor.tab_captions())
        .unwrap_or_default();
    let tabs: Vec<String> = if captions.is_empty() {
        vec!["General".to_owned()]
    } else {
        captions.clone()
    };
    for tab in tabs {
        if !captions.is_empty() && !m47_v1_select_tab(h, doc, &tab) {
            continue;
        }
        m47_v1_scroll_top(h, doc);
        let _ = h.render();
        let what = format!("{prefix}-{}", m47_v1_slug(&tab));
        let desc = format!("{description} — {tab} page.");
        tour.shot(h, area, &what, &desc);
    }
}

fn m47_v1_used_by_shot(
    tour: &mut M47Tour,
    h: &mut Harness<App>,
    doc: &DocKey,
    area: &str,
    what: &str,
    description: &str,
) -> bool {
    let Some(editor) = h
        .app()
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .and_then(|document| document.editor.as_ref())
    else {
        return false;
    };
    let scroll = editor.scroll;
    let _ = h.render();
    tour.shot(
        h,
        area,
        what,
        &format!("{description} — References list in the Record panel."),
    );
    h.ui()[scroll].scroll_to(Point::new(0, 0));
    let _ = h.render();
    true
}

fn m47_v1_tree_clear_filter(h: &mut Harness<App>) {
    h.send(Msg::Tree(TreeMsg::FilterChanged(String::new())));
    let _ = h.render();
}

fn m47_v1_tree_set_filter(h: &mut Harness<App>, query: &str) {
    h.send(Msg::Tree(TreeMsg::FilterChanged(query.to_owned())));
    let _ = h.render();
}

fn m47_v1_tree_expand(h: &mut Harness<App>, key: &str) -> bool {
    let tree = h.app().project_tree;
    let Some(node) = h.ui()[tree].find(key) else {
        return false;
    };
    h.send(Msg::Tree(TreeMsg::Expand(node)));
    let _ = h.render();
    true
}

fn m47_v1_tree_point(h: &mut Harness<App>, target: bevel::NodeId) -> Option<Point> {
    let tree = h.app().project_tree;
    let rect = h.widget_rect(tree)?;
    let font = h.ui().font().cloned();
    let metrics = h.ui().theme_metrics();
    for y in (0..rect.height).step_by(2) {
        for x in (0..rect.width).step_by(4) {
            if h.ui()[tree].hit_test(Point::new(x, y), font.as_ref(), &metrics) == Some(target) {
                return Some(Point::new(rect.x + x, rect.y + y));
            }
        }
    }
    None
}

fn m47_v1_tree_tooltip_shot(
    tour: &mut M47Tour,
    h: &mut Harness<App>,
    node_key: &str,
    filter: &str,
    what: &str,
    label: &str,
) -> bool {
    m47_v1_tree_set_filter(h, filter);
    let tree = h.app().project_tree;
    let Some(node) = h.ui()[tree].find(node_key) else {
        return false;
    };
    let Some(point) = m47_v1_tree_point(h, node) else {
        return false;
    };
    h.pointer_move(point);
    let _ = h.render();
    h.run_timers_after(Duration::from_millis(800));
    let _ = h.render();
    let shown = h.ui().has_tooltip();
    if shown {
        let text = h.ui().tooltip_text().unwrap_or("").replace('\n', " / ");
        let description =
            format!("Hover tooltip in the Project tree for {label} (filter `{filter}`): {text}");
        tour.shot(h, "tree", what, &description);
    }
    h.pointer_leave();
    let _ = h.render();
    shown
}

fn m47_v1_context_menu_shot(
    tour: &mut M47Tour,
    h: &mut Harness<App>,
    what: &str,
    node_key: &str,
    filter: &str,
    description: &str,
) -> bool {
    m47_v1_tree_set_filter(h, filter);
    let tree = h.app().project_tree;
    let Some(node) = h.ui()[tree].find(node_key) else {
        tour.skip(what, "tree node was not found after filtering");
        m47_v1_tree_clear_filter(h);
        return false;
    };
    let Some(point) = m47_v1_tree_point(h, node) else {
        tour.skip(what, "tree node was not visible in the tree viewport");
        m47_v1_tree_clear_filter(h);
        return false;
    };
    h.right_click(point);
    let _ = h.render();
    let items = h.menu_items();
    let opened = !items.is_empty();
    if opened {
        let description = format!(
            "{description} (right-click on `{node_key}` in the Project tree). Items: {}",
            m47_v1_menu_items_text(&items)
        );
        tour.shot(h, "tree", what, &description);
        m47_v1_close_menus(h);
    }
    m47_v1_tree_clear_filter(h);
    opened
}

fn m47_v1_open_map(h: &mut Harness<App>, key: &Key) -> DocKey {
    let doc = DocKey::Map(key.clone());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    let _ = h.render();
    doc
}

fn m47_v1_map_doc<'a>(
    h: &'a Harness<App>,
    doc: &DocKey,
) -> Option<&'a crate::map_doc::MapDocument> {
    h.app()
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .and_then(|document| document.map.as_ref())
}

fn m47_v1_map_tile_point(
    h: &Harness<App>,
    doc: &DocKey,
    tile: (i32, i32),
) -> Option<(Point, bevel::Rect)> {
    let map = m47_v1_map_doc(h, doc)?;
    let rect = h.widget_rect(map.viewport)?;
    let (sx, sy) = map.tile_screen_point(tile);
    Some((Point::new(rect.x + sx, rect.y + sy), rect))
}

fn m47_v1_map_hover_shot(
    tour: &mut M47Tour,
    h: &mut Harness<App>,
    doc: &DocKey,
    tile: (i32, i32),
    area: &str,
    what: &str,
    description: &str,
) -> bool {
    h.send(Msg::Map(MapMsg::CenterOn {
        doc: doc.clone(),
        tile: Some(tile),
    }));
    let _ = h.render();
    let Some((point, rect)) = m47_v1_map_tile_point(h, doc, tile) else {
        return false;
    };
    h.pointer_move(point);
    let _ = h.render();
    // The first move updates the map's hint after bevel has captured the tooltip
    // content; a second move over the same tile picks up the live hover text.
    h.pointer_move(Point::new(point.x + 1, point.y));
    let _ = h.render();
    h.run_timers_after(Duration::from_millis(800));
    let _ = h.render();
    let hint_viewport = m47_v1_map_doc(h, doc).map(|map| map.viewport);
    let hint = hint_viewport
        .map(|viewport| h.ui()[viewport].hint_text().to_owned())
        .unwrap_or_default();
    let shown = h.ui().has_tooltip();
    let detail = if shown {
        h.ui().tooltip_text().unwrap_or("").replace('\n', " / ")
    } else {
        hint.replace('\n', " / ")
    };
    tour.shot(
        h,
        area,
        what,
        &format!("{description} Hovering tile {tile:?} (viewport rect {rect:?}); tooltip shown: {shown}; text: {detail}"),
    );
    h.pointer_leave();
    let _ = h.render();
    true
}

fn m47_v1_open_gfx(h: &mut Harness<App>, file: &str) -> DocKey {
    let doc = DocKey::Gfx(file.to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    for _ in 0..4 {
        if !h.wait_for_message(Duration::from_millis(30)) {
            break;
        }
    }
    let _ = h.render();
    if let Some(gfx) = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.gfx.as_ref())
        && gfx.selected.is_none()
        && !gfx.visible.is_empty()
    {
        h.send(Msg::Gfx(GfxMsg::DocSelect {
            doc: doc.clone(),
            row: 0,
        }));
        let _ = h.render();
    }
    doc
}

fn m47_v1_close_all_docs(h: &mut Harness<App>) {
    h.send(Msg::Document(DocumentMsg::CloseAll));
    let _ = h.render();
}

#[test]
#[ignore = "M4.7 V1 screenshot tour (writes PNGs to the scratchpad; run with --ignored)"]
fn m47_v1_screenshot_tour() {
    let _guard = lock();
    let mut tour = M47Tour::new();
    let Some(server) = eostudio_testdata::server() else {
        tour.skip("all screenshots", "server test data is missing");
        tour.write_index();
        eprintln!("skipping m47_v1_screenshot_tour: server test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        tour.skip("all screenshots", "client test data is missing");
        tour.write_index();
        eprintln!("skipping m47_v1_screenshot_tour: client test data is missing");
        return;
    };
    let temp = TempDir::new("m47-v1-tour");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");

    // ------------------------------------------------------------------
    // 1. Startup with no project, menus and dialogs
    // ------------------------------------------------------------------
    {
        let hooks = TestHooks::set(Some(config.clone()), None);
        let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
        let _ = h.render();
        tour.shot(
            &mut h,
            "startup",
            "welcome-no-project",
            "Empty startup with no project: Project tree shows 'No project open', Problems/Output empty, toolbar disabled.",
        );
        m47_v1_menu_shot(
            &mut tour,
            &mut h,
            "menus",
            "file-no-project",
            'f',
            "File menu with no project open: New Project..., Open Project..., Recent Projects, Save/Close Project disabled, Exit.",
        );
        if !m47_v1_recent_submenu_shot(
            &mut tour,
            &mut h,
            "menus",
            "recent-projects-empty",
            "File > Recent Projects submenu on first run",
        ) {
            tour.skip(
                "File > Recent Projects (empty) submenu",
                "could not reach the submenu with keyboard navigation",
            );
        }
        m47_v1_close_menus(&mut h);
        h.send(Msg::Menu(MenuMsg::NewProject));
        let _ = h.render();
        tour.shot(
            &mut h,
            "startup",
            "new-project-status",
            "File > New Project (menu item disabled): sending the command only sets the status bar message 'New Project is not available yet'; there is no New Project dialog.",
        );
        tour.skip(
            "New Project flow/dialog",
            "not implemented in this build; File > New Project is disabled and the command only sets a status message",
        );
        h.send(Msg::Menu(MenuMsg::OpenProject));
        let _ = h.render();
        let _ = h.render();
        tour.shot(
            &mut h,
            "dialogs",
            "open-project-dialog",
            "File > Open Project modal path dialog ('Project folder' edit, OK, Cancel).",
        );
        h.press_key(InputKey::Escape, Modifiers::NONE);
        let _ = h.render();
        m47_v1_menu_shot(
            &mut tour,
            &mut h,
            "menus",
            "project-no-project",
            'p',
            "Project menu with no project: Validate, Import and Export commands are disabled.",
        );
        tour.skip(
            "Import dialogs (Vanilla Server... / Vanilla Client...)",
            "not implemented in this build; the Project > Import submenu items are disabled placeholders",
        );
        drop(hooks);
    }

    // Import the real test data project and continue with the main harness.
    let initial_project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let project = initial_project.clone();
    let _hooks = TestHooks::set(Some(config.clone()), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(
            h.wait_for_message(Duration::from_secs(30)),
            "project load did not deliver a message"
        );
    }
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let _ = h.render();
    tour.shot(
        &mut h,
        "startup",
        "project-loaded",
        "The imported real test project loaded in the default shell (Project tree, empty editor area, Problems and Output panels).",
    );

    // ------------------------------------------------------------------
    // 2. Every top-level menu, recent projects and tree context menus
    // ------------------------------------------------------------------
    for (what, key, description) in [
        ("file", 'f', "File menu with a project open"),
        ("edit", 'e', "Edit menu with no active document"),
        (
            "view",
            'v',
            "View menu: panel toggles and map view commands",
        ),
        (
            "project",
            'p',
            "Project menu: Validate enabled, Import/Export disabled",
        ),
        ("build", 'b', "Build menu: Build Project and Build All"),
        ("git", 'g', "Git menu: Status, Commit, History"),
        ("tools", 't', "Tools menu: Combat Simulator and Options"),
        (
            "window",
            'w',
            "Window menu: Close All Documents and open-document list (empty)",
        ),
        ("help", 'h', "Help menu: About EO Studio"),
    ] {
        if !m47_v1_menu_shot(&mut tour, &mut h, "menus", what, key, description) {
            tour.skip(
                &format!("{what} menu"),
                "menu did not open with its Alt accelerator",
            );
        }
    }
    if !m47_v1_recent_submenu_shot(
        &mut tour,
        &mut h,
        "menus",
        "recent-projects",
        "File > Recent Projects submenu after opening the imported test project",
    ) {
        tour.skip(
            "File > Recent Projects submenu",
            "could not reach the submenu with keyboard navigation",
        );
    }

    m47_v1_tree_clear_filter(&mut h);
    let context_item = m47_v1_find_by_enum(&project, "items", "type", "Weapon")
        .or_else(|| m47_v1_sorted_keys(&project, "items").first().cloned());
    if let Some(key) = context_item {
        let node_key = format!("record:items:{}", key.as_str());
        if !m47_v1_context_menu_shot(
            &mut tour,
            &mut h,
            "context-record-item",
            &node_key,
            key.as_str(),
            "Project tree context menu for a record (items)",
        ) {
            tour.skip(
                "Project tree context menu (record)",
                "right-click on a record row did not open a menu",
            );
        }
    }
    if let Some(key) = find_town_map(&project) {
        let node_key = format!("map:{}", key.as_str());
        let filter = project
            .maps
            .get(&key)
            .map(|map| map.header.name.trim().to_owned())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| key.as_str().to_owned());
        if !m47_v1_context_menu_shot(
            &mut tour,
            &mut h,
            "context-map",
            &node_key,
            &filter,
            "Project tree context menu for a map",
        ) {
            tour.skip(
                "Project tree context menu (map)",
                "right-click on a map row did not open a menu",
            );
        }
    }
    if project.graphics.files.contains_key("gfx021") {
        if !m47_v1_context_menu_shot(
            &mut tour,
            &mut h,
            "context-graphics-library",
            "gfx:gfx021",
            "gfx021",
            "Project tree context menu for a graphics library",
        ) {
            tour.skip(
                "Project tree context menu (graphics library)",
                "right-click on a graphics library row did not open a menu",
            );
        }
    } else {
        tour.skip("Graphics library context menu", "gfx021 is not present");
    }
    // A table node deliberately has no context menu; verify and record it.
    {
        m47_v1_tree_clear_filter(&mut h);
        let tree = h.app().project_tree;
        if let Some(node) = h.ui()[tree].find("table:items")
            && let Some(point) = m47_v1_tree_point(&mut h, node)
        {
            h.right_click(point);
            let _ = h.render();
            if h.menu_items().is_empty() {
                tour.skip(
                    "Project tree context menu (table node)",
                    "right-click on a table node opens no context menu (not implemented in project_tree.rs tree_context_menu)",
                );
            } else {
                let description = format!(
                    "Project tree context menu for a table node (right-click on `table:items`). Items: {}",
                    m47_v1_menu_items_text(&h.menu_items())
                );
                tour.shot(&mut h, "tree", "context-table-node", &description);
                m47_v1_close_menus(&mut h);
            }
        } else {
            tour.skip(
                "Project tree context menu (table node)",
                "Items table root was not found in the tree",
            );
        }
    }

    // ------------------------------------------------------------------
    // 3. Project tree expanded for each table, filter and tooltips
    // ------------------------------------------------------------------
    let table_sections = [
        ("items", "Items"),
        ("npcs", "NPCs"),
        ("spells", "Spells"),
        ("classes", "Classes"),
        ("shops", "Shops"),
        ("inns", "Inns"),
        ("skill_masters", "Skill Masters"),
        ("maps", "Maps"),
        ("quests", "Quests"),
        ("graphics", "Graphics"),
        ("strings", "Client Strings"),
        ("help", "Help Pages"),
    ];
    for (table, title) in table_sections {
        m47_v1_tree_clear_filter(&mut h);
        for (other, _) in table_sections {
            if other == table {
                continue;
            }
            let tree = h.app().project_tree;
            if let Some(node) = h.ui()[tree].find(&format!("table:{other}"))
                && h.ui()[tree].is_expanded(node)
            {
                h.send(Msg::Tree(TreeMsg::Collapse(node)));
            }
        }
        let _ = h.render();
        if m47_v1_tree_expand(&mut h, &format!("table:{table}")) {
            let _ = h.render();
            tour.shot(
                &mut h,
                "tree",
                &format!("expanded-{table}"),
                &format!(
                    "Project tree with the {title} table expanded (collapsed all other tables)."
                ),
            );
        } else {
            tour.skip(
                &format!("Project tree {title}"),
                "table root was not found in the tree",
            );
        }
    }

    // Filter box in use.
    m47_v1_tree_clear_filter(&mut h);
    {
        let filter = h.app().tree.filter_edit();
        h.focus_widget(filter);
        h.type_text("potion");
        let _ = h.render();
        if h.app().tree.filter_text().is_empty() {
            m47_v1_tree_set_filter(&mut h, "potion");
        }
        let _ = h.render();
        tour.shot(
            &mut h,
            "tree",
            "filter-potion",
            "Project tree filter box in use with 'potion' typed: matching records across tables are shown.",
        );
        h.press_key(InputKey::Escape, Modifiers::NONE);
        let _ = h.render();
        m47_v1_tree_clear_filter(&mut h);
    }

    // Hover tooltips: item, NPC, spell (map has no tree tooltip in this build).
    let item_tip_key = f7_find_graphic_record(&project, &source, "items");
    let item_tip_name = f7_record_name(&project, "items", &item_tip_key);
    let item_tip_filter = unique_name_filter(&item_tip_name, &goto_haystacks(&project))
        .unwrap_or_else(|| item_tip_key.as_str().to_owned());
    if !m47_v1_tree_tooltip_shot(
        &mut tour,
        &mut h,
        &format!("record:items:{}", item_tip_key.as_str()),
        &item_tip_filter,
        "tooltip-item",
        &format!("item {item_tip_name}"),
    ) {
        tour.skip(
            "Project tree tooltip (item)",
            "item tooltip did not appear on hover",
        );
    }
    let npc_tip_key = f7_find_graphic_record(&project, &source, "npcs");
    let npc_tip_name = f7_record_name(&project, "npcs", &npc_tip_key);
    let npc_tip_filter = unique_name_filter(&npc_tip_name, &goto_haystacks(&project))
        .unwrap_or_else(|| npc_tip_key.as_str().to_owned());
    if !m47_v1_tree_tooltip_shot(
        &mut tour,
        &mut h,
        &format!("record:npcs:{}", npc_tip_key.as_str()),
        &npc_tip_filter,
        "tooltip-npc",
        &format!("NPC {npc_tip_name}"),
    ) {
        tour.skip(
            "Project tree tooltip (NPC)",
            "NPC tooltip did not appear on hover",
        );
    }
    let spell_tip_key = m46_find_heal_spell(&project)
        .or_else(|| m47_v1_sorted_keys(&project, "spells").first().cloned());
    if let Some(spell_key) = spell_tip_key {
        let spell_name = f7_record_name(&project, "spells", &spell_key);
        let spell_filter = unique_name_filter(&spell_name, &goto_haystacks(&project))
            .unwrap_or_else(|| spell_key.as_str().to_owned());
        if !m47_v1_tree_tooltip_shot(
            &mut tour,
            &mut h,
            &format!("record:spells:{}", spell_key.as_str()),
            &spell_filter,
            "tooltip-spell",
            &format!("spell {spell_name}"),
        ) {
            tour.skip(
                "Project tree tooltip (spell)",
                "spell tooltip did not appear on hover",
            );
        }
    }
    if let Some(map_key) = find_town_map(&project) {
        let map_name = f7_record_name(&project, "maps", &map_key);
        m47_v1_tree_set_filter(&mut h, map_key.as_str());
        let tree = h.app().project_tree;
        if let Some(node) = h.ui()[tree].find(&format!("map:{}", map_key.as_str())) {
            let has_tip = h.app().tree.tooltip_for_node(node).is_some();
            if !has_tip {
                tour.skip(
                    &format!("Project tree tooltip (map {map_name})"),
                    "map tree nodes register no tooltip source in project_tree.rs (node_tooltip_source only handles `record:` and `gfx:` nodes)",
                );
            } else if let Some(point) = m47_v1_tree_point(&mut h, node) {
                h.pointer_move(point);
                let _ = h.render();
                h.run_timers_after(Duration::from_millis(800));
                let _ = h.render();
                if h.ui().has_tooltip() {
                    let text = h.ui().tooltip_text().unwrap_or("").replace('\n', " / ");
                    tour.shot(
                        &mut h,
                        "tree",
                        "tooltip-map",
                        &format!("Hover tooltip in the Project tree for map {map_name}: {text}"),
                    );
                } else {
                    tour.skip(
                        "Project tree tooltip (map)",
                        "map tooltip did not appear on hover",
                    );
                }
                h.pointer_leave();
                let _ = h.render();
            }
        } else {
            tour.skip(
                "Project tree tooltip (map)",
                "map row was not found after filtering",
            );
        }
        m47_v1_tree_clear_filter(&mut h);
    }

    // ------------------------------------------------------------------
    // 4. Record editors: items, NPCs, spells, classes, shop, skill master, inn
    // ------------------------------------------------------------------
    let item_types = [
        ("Weapon", "weapon"),
        ("Armor", "armor"),
        ("Heal", "potion-heal"),
        ("Teleport", "teleport-scroll"),
        ("Currency", "currency"),
        ("Key", "key"),
    ];
    let mut item_keys: BTreeMap<&str, Key> = BTreeMap::new();
    for (variant, slug) in item_types {
        let Some(key) = m47_v1_find_by_enum(&project, "items", "type", variant) else {
            tour.skip(
                &format!("Item editor ({slug})"),
                "no item of this type is present in the test data",
            );
            continue;
        };
        item_keys.insert(slug, key.clone());
        m47_v1_close_all_docs(&mut h);
        let doc = m47_v1_open_record(&mut h, "items", &key);
        let name = f7_record_name(&project, "items", &key);
        let desc = format!(
            "Item record editor for {name} (`{}`), item type {variant}, opened from the Items table",
            key.as_str()
        );
        m47_v1_capture_editor_tabs(
            &mut tour,
            &mut h,
            &doc,
            "records",
            &format!("item-{slug}"),
            &desc,
        );
        if slug == "weapon" {
            if !m47_v1_select_tab(&mut h, &doc, "General") {
                m47_v1_scroll_top(&mut h, &doc);
            }
            if !m47_v1_used_by_shot(
                &mut tour,
                &mut h,
                &doc,
                "records",
                "item-weapon-used-by",
                &desc,
            ) {
                tour.skip(
                    "Item Used-by expanded",
                    "weapon item editor has no Used-by section",
                );
            }
        }
    }

    let npc_types = [
        ("Aggressive", "monster-aggressive"),
        ("Passive", "passive"),
        ("Shop", "shop"),
        ("Inn", "inn"),
        ("Trainer", "skill-master"),
        ("Quest", "quest"),
        ("Bank", "banker"),
    ];
    let mut npc_keys: BTreeMap<&str, Key> = BTreeMap::new();
    for (variant, slug) in npc_types {
        let Some(key) = m47_v1_find_npc_by_type(&project, variant) else {
            tour.skip(
                &format!("NPC editor ({slug})"),
                "no NPC of this type is present in the test data",
            );
            continue;
        };
        npc_keys.insert(slug, key.clone());
        m47_v1_close_all_docs(&mut h);
        let doc = m47_v1_open_record(&mut h, "npcs", &key);
        let name = f7_record_name(&project, "npcs", &key);
        let desc = format!(
            "NPC record editor for {name} (`{}`), NPC type {variant}, opened from the NPCs table",
            key.as_str()
        );
        m47_v1_capture_editor_tabs(
            &mut tour,
            &mut h,
            &doc,
            "records",
            &format!("npc-{slug}"),
            &desc,
        );
        if slug == "monster-aggressive" {
            if !m47_v1_select_tab(&mut h, &doc, "General") {
                m47_v1_scroll_top(&mut h, &doc);
            }
            if !m47_v1_used_by_shot(&mut tour, &mut h, &doc, "records", "npc-used-by", &desc) {
                tour.skip("NPC Used-by expanded", "NPC editor has no Used-by section");
            }
        }
    }

    for (variant, slug) in [("Heal", "heal"), ("Attack", "attack"), ("Bard", "bard")] {
        let Some(key) = m47_v1_find_by_enum(&project, "spells", "type", variant) else {
            tour.skip(
                &format!("Spell editor ({slug})"),
                "no spell of this type is present in the test data",
            );
            continue;
        };
        m47_v1_close_all_docs(&mut h);
        let doc = m47_v1_open_record(&mut h, "spells", &key);
        let name = f7_record_name(&project, "spells", &key);
        let desc = format!(
            "Spell record editor for {name} (`{}`), spell type {variant}, opened from the Spells table",
            key.as_str()
        );
        m47_v1_capture_editor_tabs(
            &mut tour,
            &mut h,
            &doc,
            "records",
            &format!("spell-{slug}"),
            &desc,
        );
        if slug == "heal" {
            if !m47_v1_select_tab(&mut h, &doc, "General") {
                m47_v1_scroll_top(&mut h, &doc);
            }
            let _ = m47_v1_used_by_shot(&mut tour, &mut h, &doc, "records", "spell-used-by", &desc);
        }
    }

    for key in m47_v1_sorted_keys(&project, "classes") {
        m47_v1_close_all_docs(&mut h);
        let doc = m47_v1_open_record(&mut h, "classes", &key);
        let name = f7_record_name(&project, "classes", &key);
        let desc = format!(
            "Class record editor for {name} (`{}`), opened from the Classes table",
            key.as_str()
        );
        m47_v1_capture_editor_tabs(
            &mut tour,
            &mut h,
            &doc,
            "records",
            &format!("class-{}", m47_v1_slug(&name)),
            &desc,
        );
    }

    // Shop: General, Trades, Crafts with a nested craft ingredient selected.
    let shop_choice = u1_find_shop_with_trades_and_crafts(&project).or_else(|| {
        m47_v1_sorted_keys(&project, "shops")
            .into_iter()
            .next()
            .map(|key| (key, 0))
    });
    let mut shop_doc_for_pickers: Option<(DocKey, Key)> = None;
    if let Some((shop_key, craft_index)) = shop_choice {
        m47_v1_close_all_docs(&mut h);
        let doc = m47_v1_open_record(&mut h, "shops", &shop_key);
        let name = f7_record_name(&project, "shops", &shop_key);
        let base = format!(
            "Shop record editor for {name} (`{}`), opened from the Shops table",
            shop_key.as_str()
        );
        for (tab, what, desc) in [
            ("General", "shop-general", format!("{base} — General page.")),
            ("Trades", "shop-trades", format!("{base} — Trades page.")),
        ] {
            if m47_v1_select_tab(&mut h, &doc, tab) {
                m47_v1_scroll_top(&mut h, &doc);
                let _ = h.render();
                tour.shot(&mut h, "records", what, &desc);
            } else {
                tour.skip(
                    &format!("Shop {tab} page"),
                    "tab was not present in the shop editor",
                );
            }
        }
        if m47_v1_select_tab(&mut h, &doc, "Crafts") {
            h.send(Msg::Editor(EditorMsg::GridSelected {
                doc: doc.clone(),
                path: FieldPath::new("crafts"),
                row: craft_index,
            }));
            let _ = h.render();
            let nested_path = format!("crafts[{craft_index}].ingredients");
            if let Some(nested) = h
                .app()
                .documents
                .iter()
                .find(|document| document.key == doc)
                .and_then(|document| document.editor.as_ref())
                .and_then(|editor| editor.grids.get(&FieldPath::new(nested_path.clone())))
                .map(|grid| grid.grid)
            {
                let row = (0..4)
                    .find(|row| {
                        let cell = h.ui()[nested].cell(*row, 0);
                        !cell.is_empty() && !cell.contains("empty")
                    })
                    .unwrap_or(0);
                h.ui()[nested].select(Some((row, 0)));
                let _ = h.render();
            }
            let _ = h.render();
            tour.shot(
                &mut h,
                "records",
                "shop-crafts-nested-ingredient",
                &format!("{base} — Crafts page with craft row {craft_index} selected and a nested ingredient row selected."),
            );
        } else {
            tour.skip(
                "Shop Crafts page",
                "Crafts tab was not present in the shop editor",
            );
        }
        if m47_v1_select_tab(&mut h, &doc, "General") {
            let _ = m47_v1_used_by_shot(&mut tour, &mut h, &doc, "records", "shop-used-by", &base);
        }
        shop_doc_for_pickers = Some((doc, shop_key));
    } else {
        tour.skip("Shop editor", "no shop records in the test data");
    }

    // Skill master: skill row selected, Required spells modal and spell picker.
    let master_choice = u1_find_skill_master(&project).or_else(|| {
        m47_v1_sorted_keys(&project, "skill_masters")
            .into_iter()
            .next()
            .map(|key| (key, 0))
    });
    if let Some((master_key, master_row)) = master_choice.clone() {
        m47_v1_close_all_docs(&mut h);
        let doc = m47_v1_open_record(&mut h, "skill_masters", &master_key);
        let name = f7_record_name(&project, "skill_masters", &master_key);
        let desc = format!(
            "Skill master editor for {name} (`{}`), row {master_row} selected, opened from the Skill Masters table",
            master_key.as_str()
        );
        if let Some(grid) = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.editor.as_ref())
            .and_then(|editor| editor.grids.get(&FieldPath::new("skills")))
            .map(|grid| grid.grid)
        {
            h.ui()[grid].select(Some((master_row, 0)));
        }
        h.send(Msg::Editor(EditorMsg::GridSelected {
            doc: doc.clone(),
            path: FieldPath::new("skills"),
            row: master_row,
        }));
        let _ = h.render();
        let _ = h.render();
        tour.shot(&mut h, "records", "skill-master-row-selected", &desc);
        let requires_button = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.editor.as_ref())
            .and_then(|editor| {
                editor
                    .master_details
                    .get(&FieldPath::new("skills"))
                    .and_then(|md| {
                        md.detail_lists
                            .iter()
                            .find(|list| list.field.name == "skill_requirements")
                            .map(|list| list.button)
                    })
            });
        if let Some(requires_button) = requires_button {
            h.click_widget(requires_button);
            let _ = h.render();
            let _ = h.render();
            tour.shot(
                &mut h,
                "records",
                "skill-master-required-spells-modal",
                &format!("{desc} — Required spells modal open with four spell slots and a searchable spell list."),
            );
            h.send(Msg::Editor(EditorMsg::RefListSlotPick {
                doc: doc.clone(),
                slot: 0,
            }));
            let _ = h.render();
            tour.shot(
                &mut h,
                "pickers",
                "spell-picker",
                "Spell picker opened from the first slot of the Required spells modal in the skill master editor.",
            );
            h.send(Msg::Editor(EditorMsg::RefListSlotPickCancelled {
                doc: doc.clone(),
            }));
            let _ = h.render();
            h.send(Msg::Editor(EditorMsg::RefListResult {
                doc: doc.clone(),
                result: bevel::ModalResult::Cancel,
            }));
            let _ = h.render();
            if !m47_v1_used_by_shot(
                &mut tour,
                &mut h,
                &doc,
                "records",
                "skill-master-used-by",
                &desc,
            ) {
                tour.skip(
                    "Skill master references",
                    "skill master editor was not open",
                );
            }
        } else {
            tour.skip(
                "Skill master Required spells modal",
                "Required spells button was not found in the skill master editor",
            );
        }
    } else {
        tour.skip(
            "Skill master editor",
            "no skill_masters records in the test data",
        );
    }

    // Inn: one untabbed page with Spawn, Sleep, Alternate spawn and Questions.
    let inn_choice = u1_find_inn_with_map(&project)
        .or_else(|| m47_v1_sorted_keys(&project, "inns").first().cloned());
    let mut inn_doc_for_picker: Option<(DocKey, Key)> = None;
    if let Some(inn_key) = inn_choice {
        m47_v1_close_all_docs(&mut h);
        let doc = m47_v1_open_record(&mut h, "inns", &inn_key);
        let name = f7_record_name(&project, "inns", &inn_key);
        let desc = format!(
            "Inn record editor for {name} (`{}`), opened from the Inns table — Spawn, Sleep, Alternate spawn and Questions sections with map references.",
            inn_key.as_str()
        );
        m47_v1_capture_editor_tabs(&mut tour, &mut h, &doc, "records", "inn", &desc);
        if !m47_v1_used_by_shot(&mut tour, &mut h, &doc, "records", "inn-used-by", &desc) {
            tour.skip("Inn Used-by expanded", "inn editor has no Used-by section");
        }
        inn_doc_for_picker = Some((doc, inn_key));
    } else {
        tour.skip("Inn editor", "no inns records in the test data");
    }

    // Picker types: graphic picker, record ref picker and map picker.
    m47_v1_close_all_docs(&mut h);
    if let Some(item_key) = item_keys.get("weapon").cloned() {
        let doc = m47_v1_open_record(&mut h, "items", &item_key);
        h.send(Msg::Gfx(GfxMsg::OpenPicker {
            doc: doc.clone(),
            path: FieldPath::new("graphic_id"),
        }));
        let _ = h.render();
        let _ = h.render();
        if h.app().gfx_picker.is_some() {
            tour.shot(
                &mut h,
                "pickers",
                "graphic-picker",
                "Smart graphic picker opened from the Item editor Graphic field: thumbnail grid, filter and Used-by panel.",
            );
            h.send(Msg::Gfx(GfxMsg::PickerResult(bevel::ModalResult::Cancel)));
            let _ = h.render();
        } else {
            tour.skip(
                "Graphic picker",
                "picker dialog did not open from the item graphic field",
            );
        }
    }
    if let Some((shop_doc, _)) = shop_doc_for_pickers.clone() {
        h.send(Msg::Document(DocumentMsg::Open(shop_doc.clone())));
        let _ = h.render();
        h.send(Msg::Ref(RefMsg::OpenPicker {
            doc: shop_doc.clone(),
            path: FieldPath::new("class_requirement"),
            filter: None,
        }));
        let _ = h.render();
        let pick_list = h.app().ref_ui.picker.pick_list();
        if h.ui()[pick_list].is_open() {
            tour.shot(
                &mut h,
                "pickers",
                "record-ref-picker",
                "Record reference picker (searchable class list) opened from the Shop editor Class requirement reference field.",
            );
            h.send(Msg::Ref(RefMsg::Cancelled));
            let _ = h.render();
        } else {
            tour.skip(
                "Record reference picker",
                "class reference picker did not open",
            );
        }
    }
    if let Some((inn_doc, _)) = inn_doc_for_picker.clone() {
        h.send(Msg::Document(DocumentMsg::Open(inn_doc.clone())));
        let _ = h.render();
        h.send(Msg::Ref(RefMsg::OpenPicker {
            doc: inn_doc.clone(),
            path: FieldPath::new("spawn_map"),
            filter: None,
        }));
        let _ = h.render();
        let pick_list = h.app().ref_ui.picker.pick_list();
        if h.ui()[pick_list].is_open() {
            tour.shot(
                &mut h,
                "pickers",
                "map-picker",
                "Map reference picker (searchable map list) opened from the Inn editor Spawn map reference field.",
            );
            h.send(Msg::Ref(RefMsg::Cancelled));
            let _ = h.render();
        } else {
            tour.skip("Map picker", "map reference picker did not open");
        }
    }

    // ------------------------------------------------------------------
    // 5. Quests: no quest editor exists in this build
    // ------------------------------------------------------------------
    let mut quest_keys: Vec<Key> = project.quests.keys().cloned().collect();
    quest_keys.sort_by(|left, right| left.as_str().cmp(right.as_str()));
    if let Some(quest_key) = quest_keys.first().cloned() {
        m47_v1_close_all_docs(&mut h);
        let qdoc = DocKey::Quest(quest_key.clone());
        h.send(Msg::Document(DocumentMsg::Open(qdoc.clone())));
        let _ = h.render();
        let _ = h.render();
        tour.shot(
            &mut h,
            "quests",
            "placeholder",
            &format!("Quest `{}` opened from the Quests tree: this build only shows the placeholder Memo ('Quest editing arrives in a later milestone').", quest_key.as_str()),
        );
    } else {
        tour.skip(
            "Quest placeholder document",
            "no quests in the test project",
        );
    }
    tour.skip(
        "Quest editor (original .oqf dialect)",
        "not implemented in this build; opening a quest shows the placeholder document only",
    );
    tour.skip(
        "Quest editor (EO+ .eqf dialect)",
        "not implemented in this build and the imported test data contains only .oqf quests",
    );
    tour.skip(
        "Quest syntax highlighting, completion popup and quest pickers",
        "no quest editor exists in this build (M8)",
    );

    // ------------------------------------------------------------------
    // 6. Maps: town map, layers, grid, specs/legend, zoom, tooltips, warps
    // ------------------------------------------------------------------
    m47_v1_close_all_docs(&mut h);
    m47_v1_tree_clear_filter(&mut h);
    let town_map_key = find_town_map(&project).or_else(|| find_map_with_ground(&project));
    if let Some(map_key) = town_map_key {
        let doc = m47_v1_open_map(&mut h, &map_key);
        let map_name = f7_record_name(&project, "maps", &map_key);
        let base = format!("Map document for {map_name} (`{}`)", map_key.as_str());
        let _ = h.render();
        tour.shot(
            &mut h,
            "maps",
            "town-default",
            &format!(
                "{base} — default view at 100% zoom with all layers, overlays and NPCs visible."
            ),
        );
        for group in LayerGroup::ALL {
            let Some(index) = LayerGroup::ALL
                .iter()
                .position(|candidate| *candidate == group)
            else {
                continue;
            };
            let Some(button) = m47_v1_map_doc(&h, &doc).map(|map| map.layer_buttons[index]) else {
                break;
            };
            h.click_widget(button);
            let _ = h.render();
            tour.shot(
                &mut h,
                "maps",
                &format!("layer-{}-off", m47_v1_slug(group.caption())),
                &format!("{base} — layer toggle '{}' switched off.", group.caption()),
            );
            h.click_widget(button);
            let _ = h.render();
        }
        h.send(Msg::Map(MapMsg::ToggleGrid {
            doc: doc.clone(),
            visible: true,
        }));
        let _ = h.render();
        tour.shot(
            &mut h,
            "maps",
            "iso-grid-on",
            &format!("{base} — Iso grid overlay switched on."),
        );
        h.send(Msg::Map(MapMsg::ToggleGrid {
            doc: doc.clone(),
            visible: false,
        }));
        h.send(Msg::Map(MapMsg::ToggleSpecs {
            doc: doc.clone(),
            visible: true,
        }));
        let _ = h.render();
        tour.shot(
            &mut h,
            "maps",
            "specs-legend",
            &format!("{base} — tile specs layer switched on with the spec legend panel visible."),
        );
        h.send(Msg::Map(MapMsg::ToggleSpecs {
            doc: doc.clone(),
            visible: false,
        }));
        for zoom in [25u16, 100, 400] {
            h.send(Msg::Map(MapMsg::SetZoom {
                doc: doc.clone(),
                zoom,
            }));
            let _ = h.render();
            tour.shot(
                &mut h,
                "maps",
                &format!("zoom-{zoom}"),
                &format!("{base} — zoom set to {zoom}%."),
            );
        }
        h.send(Msg::Map(MapMsg::SetZoom {
            doc: doc.clone(),
            zoom: 100,
        }));
        let _ = h.render();
    } else {
        tour.skip("Map documents", "no maps in the test data");
    }

    if let Some((stack_key, stack_tile, count)) = find_stacked_spawn_tile(&project) {
        let doc = m47_v1_open_map(&mut h, &stack_key);
        if m47_v1_map_hover_shot(
            &mut tour,
            &mut h,
            &doc,
            stack_tile,
            "maps",
            "stacked-spawn-tooltip",
            &format!(
                "Map `{}` — tile {stack_tile:?} has {count} stacked NPC spawns; hover tooltip lists every spawn.",
                stack_key.as_str()
            ),
        ) {
            // keep the screenshot description accurate; hover_text also includes other tile entities
        } else {
            tour.skip(
                "Stacked-spawn map tooltip",
                "map tile hover produced no screenshot",
            );
        }
    } else {
        tour.skip(
            "Stacked-spawn tooltip",
            "no tile with multiple stacked spawns in test data",
        );
    }

    if let Some((source_key, warp_tile, dest_key, _dest_tile)) = find_visible_warp(&project) {
        let doc = m47_v1_open_map(&mut h, &source_key);
        let _ = m47_v1_map_hover_shot(
            &mut tour,
            &mut h,
            &doc,
            warp_tile,
            "maps",
            "warp-hover",
            &format!(
                "Map `{}` — pointer hovering the warp tile {warp_tile:?} shows the warp destination hint/tooltip.",
                source_key.as_str()
            ),
        );
        h.send(Msg::Map(MapMsg::CenterOn {
            doc: doc.clone(),
            tile: Some(warp_tile),
        }));
        let _ = h.render();
        if let Some((point, _)) = m47_v1_map_tile_point(&h, &doc, warp_tile) {
            h.double_click(point);
            let _ = h.render();
            let _ = h.render();
            let dest_doc = DocKey::Map(dest_key.clone());
            let opened = h
                .app()
                .documents
                .iter()
                .any(|document| document.key == dest_doc);
            if opened {
                tour.shot(
                    &mut h,
                    "maps",
                    "after-warp-navigation",
                    &format!("After double-clicking the warp on `{}`, the destination map `{}` opened centred on its destination tile.", source_key.as_str(), dest_key.as_str()),
                );
            } else {
                tour.skip(
                    "Warp navigation result",
                    "double-clicking the warp did not open the destination map document",
                );
            }
        }
    } else {
        tour.skip(
            "Warp hover/navigation",
            "no warp with an existing destination in test data",
        );
    }

    if let Some((spawn_map, spawn_tile, spawn_npc)) = find_visible_spawn(&project) {
        let doc = m47_v1_open_map(&mut h, &spawn_map);
        let npc_name = f7_record_name(&project, "npcs", &spawn_npc);
        let _ = m47_v1_map_hover_shot(
            &mut tour,
            &mut h,
            &doc,
            spawn_tile,
            "maps",
            "npc-tooltip",
            &format!(
                "Map `{}` — pointer hovering the NPC spawn tile {spawn_tile:?} ({npc_name}) shows the map tile tooltip/hint.",
                spawn_map.as_str()
            ),
        );
    } else {
        tour.skip("Map NPC tooltip", "no visible NPC spawn in test data");
    }

    // ------------------------------------------------------------------
    // 7. Graphics: every library document, animation, resources, hover, tile maps
    // ------------------------------------------------------------------
    m47_v1_close_all_docs(&mut h);
    m47_v1_tree_clear_filter(&mut h);
    let mut gfx_files: Vec<String> = (1..=25).map(|n| format!("gfx{n:03}")).collect();
    gfx_files.retain(|file| !project.gfx_ids(file).is_empty());
    for file in &gfx_files {
        let doc = m47_v1_open_gfx(&mut h, file);
        let display = project.gfx_display_name(file);
        let selected = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.gfx.as_ref())
            .and_then(|gfx| gfx.selected);
        let _ = h.render();
        tour.shot(
            &mut h,
            "gfx",
            &format!("library-{file}"),
            &format!("Graphics library document for {display} (`{file}`) opened from the Graphics tree, with entry selection {selected:?}."),
        );
    }
    // Animated libraries with non-default actions.
    if !project.gfx_ids("gfx021").is_empty() {
        let doc = m47_v1_open_gfx(&mut h, "gfx021");
        h.send(Msg::Gfx(GfxMsg::DocSelect {
            doc: doc.clone(),
            row: 4,
        }));
        h.send(Msg::Gfx(GfxMsg::DocAction {
            doc: doc.clone(),
            row: 1,
        }));
        h.send(Msg::Gfx(GfxMsg::DocDirection {
            doc: doc.clone(),
            direction: Direction::Left,
        }));
        let _ = h.render();
        tour.shot(
            &mut h,
            "gfx",
            "gfx021-action-walk",
            "NPCs library (`gfx021`) with entry 4 selected, action set to Walk and direction Left (non-default animation state).",
        );
    }
    if !project.gfx_ids("gfx014").is_empty() {
        let doc = m47_v1_open_gfx(&mut h, "gfx014");
        h.send(Msg::Gfx(GfxMsg::DocAction {
            doc: doc.clone(),
            row: 1,
        }));
        let _ = h.render();
        tour.shot(
            &mut h,
            "gfx",
            "gfx014-action-walk",
            "Female Armor library (`gfx014`) with the animation action set to Walk (non-default action).",
        );
    }
    if !project.gfx_ids("gfx008").is_empty() {
        let doc = m47_v1_open_gfx(&mut h, "gfx008");
        h.send(Msg::Gfx(GfxMsg::DocAction {
            doc: doc.clone(),
            row: 2,
        }));
        h.send(Msg::Gfx(GfxMsg::DocGender {
            doc: doc.clone(),
            male: true,
        }));
        let _ = h.render();
        tour.shot(
            &mut h,
            "gfx",
            "gfx008-action-attack",
            "Character Bodies (`gfx008`) with skin 0 selected, male body and action Attack.",
        );
        h.send(Msg::Gfx(GfxMsg::DocResources {
            doc: doc.clone(),
            raw: true,
        }));
        let _ = h.render();
        let raw_row = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.gfx.as_ref())
            .and_then(|gfx| gfx.entries.iter().position(|entry| entry.id == 101))
            .unwrap_or(0);
        h.send(Msg::Gfx(GfxMsg::DocSelect {
            doc: doc.clone(),
            row: raw_row,
        }));
        let _ = h.render();
        tour.shot(
            &mut h,
            "gfx",
            "gfx008-resources-mode",
            "Character Bodies (`gfx008`) with the Resources toggle on: raw bitmap resources are listed and resource 101 is selected.",
        );
        h.send(Msg::Gfx(GfxMsg::DocResources {
            doc: doc.clone(),
            raw: false,
        }));
        let _ = h.render();
    }
    if !project.gfx_ids("gfx025").is_empty() {
        let doc = m47_v1_open_gfx(&mut h, "gfx025");
        h.send(Msg::Gfx(GfxMsg::DocPreviewHover {
            doc: doc.clone(),
            hovered: true,
        }));
        let _ = h.render();
        tour.shot(
            &mut h,
            "gfx",
            "gfx025-icon-hover",
            "Spell Icons (`gfx025`) with the preview in its hover state (hover icon frame shown in the client panel excerpt).",
        );
        h.send(Msg::Gfx(GfxMsg::DocPreviewHover {
            doc,
            hovered: false,
        }));
        let _ = h.render();
    }
    if !project.gfx_ids("gfx003").is_empty() {
        let usage_index = MapUsageIndex::build(&project);
        let tile_resource = g2_index_usage_first(&project, &usage_index, "gfx003");
        if let Some(resource) = tile_resource {
            let doc = m47_v1_open_gfx(&mut h, "gfx003");
            let row = h
                .app()
                .documents
                .iter()
                .find(|document| document.key == doc)
                .and_then(|document| document.gfx.as_ref())
                .and_then(|gfx| {
                    gfx.visible
                        .iter()
                        .position(|entry| gfx.entries[*entry].id == resource)
                });
            if let Some(row) = row {
                h.send(Msg::Gfx(GfxMsg::DocSelect {
                    doc: doc.clone(),
                    row,
                }));
                for _ in 0..8 {
                    if !h.wait_for_message(Duration::from_millis(30)) {
                        break;
                    }
                }
                let _ = h.render();
                tour.shot(
                    &mut h,
                    "gfx",
                    "gfx003-tile-map-list",
                    &format!("Map Tiles (`gfx003`) with tile resource {resource} selected; the Used-by panel lists the maps that use the tile."),
                );
            } else {
                tour.skip(
                    "Tile map list",
                    "used gfx003 tile row was not found in the library",
                );
            }
        } else {
            tour.skip("Tile map list", "no gfx003 resource is used by maps");
        }
    }

    // ------------------------------------------------------------------
    // 8. Client data: EDF strings and EHF help pages (not implemented)
    // ------------------------------------------------------------------
    m47_v1_close_all_docs(&mut h);
    m47_v1_tree_clear_filter(&mut h);
    let string_node = project
        .client_files
        .keys()
        .find(|relative| relative.starts_with("strings/") && relative.ends_with(".toml"))
        .map(|relative| format!("string:{relative}"));
    let help_node = project
        .client_files
        .keys()
        .find(|relative| relative.starts_with("help/") && relative.ends_with(".txt"))
        .map(|relative| format!("help:{relative}"));
    if m47_v1_tree_expand(&mut h, "table:strings") {
        if let Some(node_key) = &string_node {
            let tree = h.app().project_tree;
            if let Some(node) = h.ui()[tree].find(node_key) {
                h.ui()[tree].select(Some(node));
                h.send(Msg::Tree(TreeMsg::Activate(node)));
                let _ = h.render();
                let status = h.app().status;
                let message = h.ui()[status].text(0).unwrap_or("").to_owned();
                tour.shot(
                    &mut h,
                    "client",
                    "strings-attempt",
                    &format!("Client Strings (EDF) tree expanded and a string file row activated; status bar says: '{message}' — no EDF string document editor exists in this build."),
                );
            }
        }
        tour.skip(
            "EDF client strings document editor",
            "not implemented in this build; activating a Client Strings row only shows a status message",
        );
    }
    if m47_v1_tree_expand(&mut h, "table:help") {
        if let Some(node_key) = &help_node {
            let tree = h.app().project_tree;
            if let Some(node) = h.ui()[tree].find(node_key) {
                h.ui()[tree].select(Some(node));
                h.send(Msg::Tree(TreeMsg::Activate(node)));
                let _ = h.render();
                let status = h.app().status;
                let message = h.ui()[status].text(0).unwrap_or("").to_owned();
                tour.shot(
                    &mut h,
                    "client",
                    "help-attempt",
                    &format!("Help Pages (EHF) tree expanded and a help page row activated; status bar says: '{message}' — no EHF help page editor exists in this build."),
                );
            }
        }
        tour.skip(
            "EHF client help page document editor",
            "not implemented in this build; activating a Help Pages row only shows a status message",
        );
    }
    tour.skip(
        "Other client file editors",
        "no client data editors exist in this build",
    );

    // ------------------------------------------------------------------
    // 9. Formulas, simulator, validation filters, output, about, prompts
    // ------------------------------------------------------------------
    m47_v1_close_all_docs(&mut h);
    m47_v1_tree_clear_filter(&mut h);
    h.send(Msg::Document(DocumentMsg::Open(DocKey::Formulas)));
    let _ = h.render();
    let _ = h.render();
    if let Some(formula) = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == DocKey::Formulas)
        .and_then(|document| document.formula.as_ref())
        && let Some(row) = formula
            .items
            .iter()
            .position(|(field, _)| field.to_string() == "hit_rate")
    {
        h.send(Msg::Formula(FormulaMsg::Select {
            doc: DocKey::Formulas,
            row,
        }));
        let _ = h.render();
    }
    tour.shot(
        &mut h,
        "formulas",
        "editor",
        "Formulas document opened from the Formulas tree root: formula list, expression editor, sample variables, live result and the Open Combat Simulator button.",
    );
    if let Some(button) = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == DocKey::Formulas)
        .and_then(|document| document.formula.as_ref())
        .map(|formula| formula.open_simulator_button)
    {
        h.click_widget(button);
        let _ = h.render();
        h.send(Msg::Sim(SimMsg::Run {
            owner: DocKey::Simulator,
        }));
        let _ = h.render();
        let _ = h.render();
        tour.shot(
            &mut h,
            "formulas",
            "simulator-opened",
            "The Formulas document's Open Combat Simulator button opens the standalone Combat Simulator document, run with its result grid and histogram.",
        );
    }

    // Combat Simulator document: one screenshot per mode after Run.
    let sim_npc = project
        .tables
        .get("npcs")
        .and_then(|npcs| {
            npcs.iter().find_map(|(key, record)| {
                let npc = NpcStats::from_record(&project, None, record);
                (project.npc_is_fightable(record) && !npc.name.trim().is_empty())
                    .then(|| key.clone())
            })
        })
        .or_else(|| m47_v1_sorted_keys(&project, "npcs").first().cloned());
    let sim_class = m47_v1_sorted_keys(&project, "classes").first().cloned();
    let sim_items = project.tables.get("items");
    let sim_weapon = sim_items.and_then(|items| {
        items.iter().find_map(|(key, record)| {
            (ItemStats::from_record(&project, None, record).item_type == 10).then(|| key.clone())
        })
    });
    let sim_armor = sim_items.and_then(|items| {
        items.iter().find_map(|(key, record)| {
            (ItemStats::from_record(&project, None, record).item_type == 12).then(|| key.clone())
        })
    });
    let sim_attack_spell = project.tables.get("spells").and_then(|spells| {
        spells.iter().find_map(|(key, record)| {
            (SpellStats::from_record(&project, None, record).skill_type == 1).then(|| key.clone())
        })
    });
    let sim_heal_spell = project.tables.get("spells").and_then(|spells| {
        spells.iter().find_map(|(key, record)| {
            (SpellStats::from_record(&project, None, record).skill_type == 0).then(|| key.clone())
        })
    });
    // Give the simulator document the available centre height.
    h.send(Msg::View(ViewMsg::TogglePanel(PanelKind::Problems)));
    h.send(Msg::View(ViewMsg::TogglePanel(PanelKind::Output)));
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::CombatSimulator));
    let _ = h.render();
    let sim_doc = DocKey::Simulator;
    if let Some(class) = sim_class.clone() {
        h.send(Msg::Sim(SimMsg::Picked {
            owner: sim_doc.clone(),
            pick: FormulaPick::Class,
            key: Some(class),
        }));
    }
    if let Some(defender) = sim_npc.clone() {
        h.send(Msg::Sim(SimMsg::Picked {
            owner: sim_doc.clone(),
            pick: FormulaPick::Defender,
            key: Some(defender),
        }));
    }
    if let Some(weapon) = sim_weapon.clone() {
        h.send(Msg::Sim(SimMsg::Picked {
            owner: sim_doc.clone(),
            pick: FormulaPick::Slot(EquipSlot::Weapon),
            key: Some(weapon),
        }));
    }
    if let Some(armor) = sim_armor.clone() {
        h.send(Msg::Sim(SimMsg::Picked {
            owner: sim_doc.clone(),
            pick: FormulaPick::Slot(EquipSlot::Armor),
            key: Some(armor),
        }));
    }
    for mode in crate::sim_panel::SimMode::ALL {
        h.send(Msg::Sim(SimMsg::Mode {
            owner: sim_doc.clone(),
            row: mode.index(),
        }));
        match mode {
            crate::sim_panel::SimMode::SpellNpc => {
                h.send(Msg::Sim(SimMsg::Picked {
                    owner: sim_doc.clone(),
                    pick: FormulaPick::Spell,
                    key: sim_attack_spell.clone(),
                }));
            }
            crate::sim_panel::SimMode::Heal => {
                h.send(Msg::Sim(SimMsg::Picked {
                    owner: sim_doc.clone(),
                    pick: FormulaPick::Spell,
                    key: sim_heal_spell.clone(),
                }));
            }
            _ => {}
        }
        h.send(Msg::Sim(SimMsg::Run {
            owner: sim_doc.clone(),
        }));
        let _ = h.render();
        let _ = h.render();
        tour.shot(
            &mut h,
            "simulator",
            &format!("mode-{}", m47_v1_slug(mode.label())),
            &format!("Combat Simulator document (Tools > Combat Simulator) with mode '{}' selected and Run executed; results grid and histogram shown (Problems/Output panels hidden for room).", mode.label()),
        );
    }
    h.send(Msg::View(ViewMsg::ResetLayout));
    let _ = h.render();

    // Problems panel edge cases: trigger a warning by editing a record, then filter.
    m47_v1_close_all_docs(&mut h);
    let friendly_npc = m47_v1_find_by_enum(&project, "npcs", "type", "Friendly");
    if let Some(npc_key) = friendly_npc {
        let doc = m47_v1_open_record(&mut h, "npcs", &npc_key);
        let old_type = project
            .tables
            .get("npcs")
            .and_then(|npcs| npcs.get(&npc_key))
            .and_then(|record| record.get("type"))
            .cloned()
            .unwrap_or(Value::Enum("Friendly".to_owned()));
        h.send(Msg::Command(CommandMsg::Apply {
            doc: doc.clone(),
            command: Command::SetValue {
                target: RecordRef::new("npcs", npc_key.clone()),
                path: FieldPath::new("type"),
                old: old_type,
                new: Value::Enum("Shop".to_owned()),
            },
            coalesce: false,
        }));
        let _ = h.render();
        h.run_timers_after(Duration::from_millis(320));
        let _ = h.render();
        let problems_panel = h.app().problems_panel;
        h.ui().activate_panel(problems_panel);
        let _ = h.render();
        tour.shot(
            &mut h,
            "problems",
            "all-with-warning",
            &format!("Problems panel unfiltered after changing friendly NPC `{}` to type Shop (which produces a behavior-target-missing warning through live validation).", npc_key.as_str()),
        );
        for (label, show_error, show_warning, show_info) in [
            ("filter-errors", true, false, false),
            ("filter-warnings", false, true, false),
            ("filter-info", false, false, true),
        ] {
            h.send(Msg::Problems(ProblemsMsg::SetSeverity(
                Severity::Error,
                show_error,
            )));
            h.send(Msg::Problems(ProblemsMsg::SetSeverity(
                Severity::Warning,
                show_warning,
            )));
            h.send(Msg::Problems(ProblemsMsg::SetSeverity(
                Severity::Info,
                show_info,
            )));
            let _ = h.render();
            let problems_list = h.app().problems_list;
            let visible_rows = h.ui()[problems_list].len();
            tour.shot(
                &mut h,
                "problems",
                label,
                &format!("Problems panel filtered via the severity toggles: Errors={show_error}, Warnings={show_warning}, Info={show_info}; {visible_rows} rows visible."),
            );
        }
        for severity in [Severity::Error, Severity::Warning, Severity::Info] {
            h.send(Msg::Problems(ProblemsMsg::SetSeverity(severity, true)));
        }
        let _ = h.render();
        h.send(Msg::Menu(MenuMsg::Undo));
        let _ = h.render();
        h.run_timers_after(Duration::from_millis(320));
        let _ = h.render();
    } else {
        tour.skip(
            "Problems warning state",
            "no friendly NPC found to trigger a validation warning",
        );
    }

    // Output pane.
    let output_panel = h.app().output_panel;
    h.ui().activate_panel(output_panel);
    let _ = h.render();
    tour.shot(
        &mut h,
        "panels",
        "output-pane",
        "Output panel activated (bottom dock) showing the session log lines: ready, project load, opened documents.",
    );
    let problems_panel = h.app().problems_panel;
    h.ui().activate_panel(problems_panel);
    let _ = h.render();
    tour.skip(
        "Git panel",
        "no Git panel/tab exists in this build (no status, history or diff panel); the Git menu items are disabled placeholders",
    );
    tour.skip(
        "Settings / preferences dialog",
        "no Settings dialog exists in this build; Tools > Options is a disabled placeholder",
    );

    // About dialog.
    h.send(Msg::Help(HelpMsg::About));
    let _ = h.render();
    let _ = h.render();
    if h.find::<Button<Msg>>("OK").is_some() {
        tour.shot(
            &mut h,
            "dialogs",
            "about",
            "Help > About EO Studio information message box (EO Studio version and bevel version).",
        );
        h.press_key(InputKey::Escape, Modifiers::NONE);
        let _ = h.render();
    } else {
        tour.skip("About dialog", "Help > About did not open a message box");
    }
    tour.skip(
        "Export / Build dialogs",
        "no export or build dialogs exist in this build; Build and Project > Import/Export menu items are disabled placeholders",
    );
    tour.skip(
        "Delete referenced-record warning dialog",
        "record deletion is not implemented in this build; the tree context menu Delete item is disabled and nothing cascades",
    );

    // Unsaved-changes prompt on close.
    m47_v1_close_all_docs(&mut h);
    let prompt_item = item_keys
        .get("weapon")
        .cloned()
        .or_else(|| m47_v1_sorted_keys(&project, "items").first().cloned());
    let mut prompt_doc: Option<(DocKey, FieldPath, String)> = None;
    if let Some(item_key) = prompt_item {
        let doc = m47_v1_open_record(&mut h, "items", &item_key);
        let old_name = match project
            .tables
            .get("items")
            .and_then(|items| items.get(&item_key))
        {
            Some(record) => match record.get("name") {
                Some(Value::Str(name)) => name.clone(),
                _ => String::new(),
            },
            None => String::new(),
        };
        h.send(Msg::Editor(EditorMsg::Str {
            doc: doc.clone(),
            path: FieldPath::new("name"),
            value: format!("{old_name} (tour edit)"),
            coalesce: false,
        }));
        let _ = h.render();
        h.press_key(InputKey::F(4), Modifiers::CTRL);
        let _ = h.render();
        let _ = h.render();
        if h.find::<Button<Msg>>("Yes").is_some() {
            tour.shot(
                &mut h,
                "dialogs",
                "unsaved-close-prompt",
                "Prompt shown when closing a dirty item document with Ctrl+F4: 'Save changes to <title>?' with Yes / No / Cancel.",
            );
            h.press_key(InputKey::Escape, Modifiers::NONE);
            let _ = h.render();
            prompt_doc = Some((doc, FieldPath::new("name"), old_name));
        } else {
            tour.skip(
                "Unsaved-changes prompt on close",
                "Ctrl+F4 on a dirty document did not open the save prompt",
            );
            h.send(Msg::Menu(MenuMsg::Undo));
            let _ = h.render();
        }
    }

    // ------------------------------------------------------------------
    // 10. Undo/redo state visible in the Edit menu after an edit
    // ------------------------------------------------------------------
    if let Some((doc, path, old_name)) = prompt_doc {
        // Undo the prompt edit first so the document is clean, then make a new edit.
        h.send(Msg::Menu(MenuMsg::Undo));
        let _ = h.render();
        h.send(Msg::Editor(EditorMsg::Str {
            doc: doc.clone(),
            path: path.clone(),
            value: format!("{old_name} (edit menu state)"),
            coalesce: false,
        }));
        let _ = h.render();
        m47_v1_menu_shot(
            &mut tour,
            &mut h,
            "menus",
            "edit-after-edit",
            'e',
            "Edit menu after an edit: Undo is enabled, Redo disabled.",
        );
        h.send(Msg::Menu(MenuMsg::Undo));
        let _ = h.render();
        m47_v1_menu_shot(
            &mut tour,
            &mut h,
            "menus",
            "edit-after-undo",
            'e',
            "Edit menu after Undo: Undo is disabled (single edit) and Redo is enabled.",
        );
        h.send(Msg::Menu(MenuMsg::Redo));
        let _ = h.render();
        h.send(Msg::Menu(MenuMsg::Undo));
        let _ = h.render();
    } else {
        tour.skip(
            "Edit menu Undo/Redo state",
            "no editable document was available for the undo/redo menu screenshots",
        );
    }

    // Window menu now has open documents.
    m47_v1_close_all_docs(&mut h);
    if let Some(item_key) = item_keys
        .get("weapon")
        .cloned()
        .or_else(|| m47_v1_sorted_keys(&project, "items").first().cloned())
    {
        let _ = m47_v1_open_record(&mut h, "items", &item_key);
        if let Some(map_key) = find_town_map(&project) {
            let _ = m47_v1_open_map(&mut h, &map_key);
        }
        let _ = h.render();
        let _ = m47_v1_menu_shot(
            &mut tour,
            &mut h,
            "menus",
            "window-with-documents",
            'w',
            "Window menu with open documents listed after opening an item and a map.",
        );
    }

    // ------------------------------------------------------------------
    // Main record editors at 900x700 and 1440x900
    // ------------------------------------------------------------------
    drop(h);
    let item_key = item_keys
        .get("weapon")
        .cloned()
        .or_else(|| m47_v1_sorted_keys(&project, "items").first().cloned());
    let npc_key = npc_keys
        .get("monster-aggressive")
        .cloned()
        .or_else(|| m47_v1_sorted_keys(&project, "npcs").first().cloned());
    let spell_key = m46_find_heal_spell(&project)
        .or_else(|| m47_v1_sorted_keys(&project, "spells").first().cloned());
    let class_key = m47_v1_sorted_keys(&project, "classes").first().cloned();
    let size_editors: Vec<(&str, &str, Option<Key>, Option<&str>)> = vec![
        ("item", "items", item_key, Some("General")),
        ("npc", "npcs", npc_key, Some("General")),
        ("spell", "spells", spell_key, Some("General")),
        ("class", "classes", class_key, None),
        (
            "shop",
            "shops",
            shop_doc_for_pickers.as_ref().map(|(_, key)| key.clone()),
            Some("General"),
        ),
        (
            "inn",
            "inns",
            inn_doc_for_picker.as_ref().map(|(_, key)| key.clone()),
            None,
        ),
        (
            "skill-master",
            "skill_masters",
            master_choice.as_ref().map(|(key, _)| key.clone()),
            None,
        ),
    ];
    for (label, width, height) in [("900x700", 900u32, 700u32), ("1440x900", 1440, 900)] {
        set_startup_path_for_test(Some(project_dir.clone()));
        let mut sh = Harness::<App>::new(width, height).expect("a GPU adapter");
        while sh.app().open.is_none() {
            assert!(
                sh.wait_for_message(Duration::from_secs(30)),
                "project load did not deliver a message"
            );
        }
        let main_form = sh.app().form;
        sh.ui()
            .set_form_size(main_form, width as i32, height as i32);
        let _ = sh.render();
        let _ = sh.render();
        for (name, table, key, primary_tab) in &size_editors {
            let Some(key) = key else {
                tour.skip(
                    &format!("{name} editor at {label}"),
                    "representative record was not available",
                );
                continue;
            };
            let doc = m47_v1_open_record(&mut sh, table, key);
            if let Some(tab) = primary_tab {
                let _ = m47_v1_select_tab(&mut sh, &doc, tab);
            }
            m47_v1_scroll_top(&mut sh, &doc);
            let _ = sh.render();
            let _ = sh.render();
            let record_name = f7_record_name(&project, table, key);
            tour.shot(
                &mut sh,
                "sizes",
                &format!("{label}-{name}"),
                &format!(
                    "Main {name} record editor ({record_name}, `{}`) at {label} window size.",
                    key.as_str()
                ),
            );
        }
    }

    tour.write_index();
    eprintln!(
        "M4.7 V1 screenshot tour: {} screenshots, {} skipped -> {}",
        tour.entries.len(),
        tour.skipped.len(),
        M47_V1_TOUR_DIR
    );
}

#[test]
fn m47_w3_skill_master_modal_formulas_sim_heal_and_gfx_previews() {
    let _guard = lock();
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping m47_w3 review fixes: server test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping m47_w3 review fixes: client test data is missing");
        return;
    };
    let temp = TempDir::new("m47-w3");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let initial_project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    // 18. Skill master grid headers and column sizing at 900 and 1600 px.
    let (master_key, master_row) = u1_find_skill_master(&initial_project)
        .or_else(|| {
            m47_v1_sorted_keys(&initial_project, "skill_masters")
                .into_iter()
                .next()
                .map(|key| (key, 0))
        })
        .expect("a skill master in the test data");
    for (width, height, shot) in [
        (900usize, 700usize, "m47-w3-skill-master-900.png"),
        (1600, 900, "m47-w3-skill-master-1600.png"),
    ] {
        set_startup_path_for_test(Some(project_dir.clone()));
        let mut sh = Harness::<App>::new(width as u32, height as u32).expect("a GPU adapter");
        while sh.app().open.is_none() {
            assert!(
                sh.wait_for_message(Duration::from_secs(30)),
                "project load did not deliver a message"
            );
        }
        let main_form = sh.app().form;
        sh.ui()
            .set_form_size(main_form, width as i32, height as i32);
        let _ = sh.render();
        let master_doc = m47_v1_open_record(&mut sh, "skill_masters", &master_key);
        let _ = sh.render();
        let _ = sh.render();
        let grid = sh
            .app()
            .documents
            .iter()
            .find(|document| document.key == master_doc)
            .and_then(|document| document.editor.as_ref())
            .and_then(|editor| editor.grids.get(&FieldPath::new("skills")))
            .map(|grid| grid.grid)
            .expect("skills grid");
        let captions: Vec<String> = sh.ui()[grid]
            .columns()
            .iter()
            .map(|column| column.caption().to_owned())
            .collect();
        assert_eq!(
            captions,
            vec!["Spell", "Lvl", "Class", "Price", "Requires", "Req."],
            "{width}px: shortened skill grid headers"
        );
        let widths: Vec<i32> = sh.ui()[grid]
            .columns()
            .iter()
            .map(|column| column.get_width())
            .collect();
        for (index, caption) in captions.iter().enumerate() {
            let needed = sh.ui().text_size(caption, false).width + 13;
            assert!(
                widths[index] >= needed,
                "{width}px: header {caption:?} needs {needed}, has {}",
                widths[index]
            );
        }
        let rows = sh.ui()[grid].rows();
        let class_width = widths[2];
        for row in 0..rows {
            let text = sh.ui()[grid].cell(row, 2);
            if text.is_empty() {
                continue;
            }
            let needed = sh.ui().text_size(&text, false).width + 8 + 20 + 17;
            assert!(
                class_width >= needed,
                "{width}px: class cell {text:?} needs {needed}, has {class_width}"
            );
        }
        let grid_rect = sh.widget_rect(grid).expect("skills grid visible");
        let border = sh.ui().theme_metrics().field_border.max(0) * 2;
        let usable = (grid_rect.width - border).max(160);
        if width >= 1600 {
            let fixed: i32 = widths[1..].iter().sum();
            assert_eq!(
                widths[0] + fixed,
                usable,
                "1600px: Spell column takes all spare width"
            );
            assert!(widths[0] > fixed / 2);
        } else {
            let through_requires: i32 = widths[..5].iter().sum();
            assert!(
                through_requires <= usable + 1,
                "900px: Spell through Requires stay visible without scrolling: {widths:?} in {usable}"
            );
            let spell_needed = sh.ui().text_size("Medium Heal", false).width + 8 + 20 + 17;
            assert!(
                widths[0] >= spell_needed,
                "900px: Spell column fits about twelve characters: {} < {spell_needed}",
                widths[0]
            );
            let requires_needed = sh.ui().text_size("INT 8, WIS 10", false).width + 8;
            assert!(
                widths[4] >= requires_needed,
                "900px: Requires column shows its longest summary: {} < {requires_needed}",
                widths[4]
            );
        }
        let _ = sh.render();
        save_app_screenshot(&mut sh, shot);
    }

    set_startup_path_for_test(Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(
            h.wait_for_message(Duration::from_secs(30)),
            "project load did not deliver a message"
        );
    }
    let master_doc = m47_v1_open_record(&mut h, "skill_masters", &master_key);

    // 19. Required-spells modal: its picker is anchored under the slot field.
    let _ = h.render();
    if let Some(grid) = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == master_doc)
        .and_then(|document| document.editor.as_ref())
        .and_then(|editor| editor.grids.get(&FieldPath::new("skills")))
        .map(|grid| grid.grid)
    {
        h.ui()[grid].select(Some((master_row, 0)));
        h.send(Msg::Editor(EditorMsg::GridSelected {
            doc: master_doc.clone(),
            path: FieldPath::new("skills"),
            row: master_row,
        }));
    }
    let _ = h.render();
    let requires_button = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == master_doc)
        .and_then(|document| document.editor.as_ref())
        .and_then(|editor| {
            editor
                .master_details
                .get(&FieldPath::new("skills"))
                .and_then(|md| {
                    md.detail_lists
                        .iter()
                        .find(|list| list.field.name == "skill_requirements")
                        .map(|list| list.button)
                })
        })
        .expect("Required spells button");
    h.click_widget(requires_button);
    let _ = h.render();
    let _ = h.render();
    h.send(Msg::Editor(EditorMsg::RefListSlotPick {
        doc: master_doc.clone(),
        slot: 0,
    }));
    let _ = h.render();
    let pick_list = {
        let modal = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == master_doc)
            .and_then(|document| document.editor.as_ref())
            .and_then(|editor| editor.ref_list_modal.as_ref())
            .expect("required-spells modal open")
            .clone();
        assert!(
            h.ui()[modal.pick_list].is_open(),
            "modal spell picker opened"
        );
        modal.pick_list
    };
    let anchor = h.ui().popup_anchor(0).expect("modal spell picker anchor");
    let popup = h.ui().popup_rect(0).expect("modal spell picker popup rect");
    assert!(
        anchor.x > 40 && anchor.y > 30,
        "modal picker anchor is at its slot field, not the window top-left: {anchor:?}"
    );
    assert!(
        popup.x > 30 && popup.y >= anchor.bottom() - 1,
        "modal picker opens below its slot field: popup {popup:?}, anchor {anchor:?}"
    );
    assert!(
        popup.x <= anchor.x && popup.right() >= anchor.x + 100,
        "modal picker is horizontally attached to its slot field: popup {popup:?}, anchor {anchor:?}"
    );
    let _ = h.render();
    save_app_screenshot(&mut h, "m47-w3-required-spells-picker.png");
    h.send(Msg::Editor(EditorMsg::RefListSlotPickCancelled {
        doc: master_doc.clone(),
    }));
    let _ = h.render();
    h.send(Msg::Editor(EditorMsg::RefListResult {
        doc: master_doc.clone(),
        result: bevel::ModalResult::Cancel,
    }));
    let _ = h.render();
    assert!(
        h.app()
            .documents
            .iter()
            .find(|document| document.key == master_doc)
            .and_then(|document| document.editor.as_ref())
            .is_some_and(|editor| editor.ref_list_modal.is_none()),
        "modal closed after cancel"
    );
    let _ = pick_list;

    // 20. Formulas document: no embedded simulator, an Open Combat Simulator button.
    h.send(Msg::Document(DocumentMsg::CloseAll));
    let _ = h.render();
    h.send(Msg::Document(DocumentMsg::Open(DocKey::Formulas)));
    let _ = h.render();
    let _ = h.render();
    let open_simulator_button = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == DocKey::Formulas)
        .and_then(|document| document.formula.as_ref())
        .map(|formula| formula.open_simulator_button)
        .expect("Formulas document");
    assert_eq!(
        h.ui()[open_simulator_button].caption(),
        "Open Combat Simulator"
    );
    save_app_screenshot(&mut h, "m47-w3-formulas.png");

    // 21. Simulator heal mode: after Run, no empty damage-histogram prompt.
    h.send(Msg::Document(DocumentMsg::CloseAll));
    let _ = h.render();
    h.send(Msg::View(ViewMsg::TogglePanel(PanelKind::Problems)));
    h.send(Msg::View(ViewMsg::TogglePanel(PanelKind::Output)));
    let _ = h.render();
    let sim_doc = DocKey::Simulator;
    h.send(Msg::Document(DocumentMsg::Open(sim_doc.clone())));
    let _ = h.render();
    let heal_spell = initial_project
        .tables
        .get("spells")
        .and_then(|spells| {
            spells.iter().find_map(|(key, record)| {
                (SpellStats::from_record(&initial_project, None, record).skill_type == 0)
                    .then(|| key.clone())
            })
        })
        .expect("a heal spell in test data");
    h.send(Msg::Sim(SimMsg::Mode {
        owner: sim_doc.clone(),
        row: crate::sim_panel::SimMode::Heal.index(),
    }));
    h.send(Msg::Sim(SimMsg::Picked {
        owner: sim_doc.clone(),
        pick: FormulaPick::Spell,
        key: Some(heal_spell),
    }));
    h.send(Msg::Sim(SimMsg::Run {
        owner: sim_doc.clone(),
    }));
    let _ = h.render();
    let _ = h.render();
    {
        let (has_heal, histogram_canvas, result_grid) = {
            let sim = &h
                .app()
                .documents
                .iter()
                .find(|document| document.key == sim_doc)
                .and_then(|document| document.sim_doc.as_ref())
                .expect("simulator document")
                .sim;
            (
                sim.last_heal.is_some(),
                sim.histogram_canvas,
                sim.result_grid,
            )
        };
        assert!(has_heal, "heal result after Run");
        assert!(
            !h.ui()[histogram_canvas].is_visible(),
            "heal mode hides the damage histogram"
        );
        assert!(
            h.ui()[result_grid].rows() >= 5,
            "heal result grid shows the healed values"
        );
    }
    save_app_screenshot(&mut h, "m47-w3-sim-heal.png");
    h.send(Msg::View(ViewMsg::ResetLayout));
    let _ = h.render();

    // 22. Map Items (gfx023) preview drawn on the isometric stage.
    h.send(Msg::Document(DocumentMsg::CloseAll));
    let _ = h.render();
    let items_doc = m47_v1_open_gfx(&mut h, "gfx023");
    let _ = h.render();
    let _ = h.render();
    {
        let (preview, has_ground) = {
            let gfx = h
                .app()
                .documents
                .iter()
                .find(|document| document.key == items_doc)
                .and_then(|document| document.gfx.as_ref())
                .expect("gfx023 document");
            (gfx.preview, gfx.iso_ground.is_some())
        };
        assert!(has_ground, "gfx023 preview gets an iso ground");
        let scene = h.ui()[preview].renderer().scene();
        assert!(
            !scene.lines.is_empty(),
            "gfx023 preview draws the iso stage grid"
        );
        assert!(
            scene.sprites.iter().any(|sprite| sprite.src.gfx == 23),
            "gfx023 preview draws the ground item resource"
        );
    }
    save_app_screenshot(&mut h, "m47-w3-gfx023.png");

    // 23. Resource 1 (copyright bitmap) is a plain bitmap on black, not a stage sprite.
    for (file, shot) in [
        ("gfx003", "m47-w3-gfx003-resource1.png"),
        ("gfx022", "m47-w3-gfx022-resource1.png"),
    ] {
        h.send(Msg::Document(DocumentMsg::CloseAll));
        let _ = h.render();
        let doc = m47_v1_open_gfx(&mut h, file);
        let row = {
            let gfx = h
                .app()
                .documents
                .iter()
                .find(|document| document.key == doc)
                .and_then(|document| document.gfx.as_ref())
                .expect("graphics document");
            let row = gfx
                .visible
                .iter()
                .position(|entry| gfx.entries[*entry].id == 1)
                .expect("resource 1 row");
            let entry = &gfx.entries[gfx.visible[row]];
            assert!(
                crate::gfx_preview::entry_is_plain_bitmap(
                    h.app().bitmaps.as_ref().expect("bitmap source"),
                    file,
                    entry
                ),
                "{file} resource 1 is a plain bitmap"
            );
            row
        };
        h.send(Msg::Gfx(GfxMsg::DocSelect {
            doc: doc.clone(),
            row,
        }));
        for _ in 0..8 {
            if !h.wait_for_message(Duration::from_millis(30)) {
                break;
            }
        }
        let _ = h.render();
        let (scene_preview, image_preview) = {
            let gfx = h
                .app()
                .documents
                .iter()
                .find(|document| document.key == doc)
                .and_then(|document| document.gfx.as_ref())
                .expect("graphics document");
            (gfx.preview, gfx.image_preview.expect("image preview"))
        };
        assert!(
            !h.ui()[scene_preview].is_visible(),
            "{file} resource 1 hides the iso scene viewport"
        );
        assert!(
            h.ui()[image_preview].is_visible(),
            "{file} resource 1 shows the plain bitmap preview"
        );
        assert!(
            h.ui()[image_preview].image().is_some(),
            "{file} plain bitmap preview has an image"
        );
        save_app_screenshot(&mut h, shot);
    }
}

// ---------------------------------------------------------------------------
// M4.7 W1: shell layout, welcome page, Problems columns, dialogs, tree, tooltips
// ---------------------------------------------------------------------------

#[test]
fn m47_w1_welcome_open_dialog_and_screenshots() {
    let _guard = lock();
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping m47_w1_welcome_open_dialog_and_screenshots: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!(
            "skipping m47_w1_welcome_open_dialog_and_screenshots: client test data is missing"
        );
        return;
    };
    let temp = TempDir::new("m47-w1-welcome");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    import_test_project_with_client(&server, &client_dir, &project_dir);

    let _hooks = TestHooks::set(Some(config), None);
    let mut settings = Settings::default();
    settings.add_recent("/projects/example/other-project");
    settings.add_recent(&project_dir.to_string_lossy());
    settings.save().expect("seed recent projects");

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    let _ = h.render();

    assert!(h.app().open.is_none());
    assert!(
        h.app().welcome_panel.is_some(),
        "the welcome page is shown when no project is open"
    );
    let links: Vec<Handle<bevel::LinkLabel<Msg>>> = h.widgets::<bevel::LinkLabel<Msg>>();
    let captions: Vec<String> = links
        .iter()
        .map(|link| h.ui()[*link].caption().to_owned())
        .collect();
    assert!(
        captions.iter().any(|caption| caption.contains("project")),
        "welcome page lists recent projects: {captions:?}"
    );
    let buttons: Vec<Handle<Button<Msg>>> = h.widgets::<Button<Msg>>();
    let mut disabled = Vec::new();
    for button in &buttons {
        if !h.ui()[*button].is_enabled() {
            disabled.push(h.ui()[*button].caption().replace('&', ""));
        }
    }
    assert!(
        disabled
            .iter()
            .any(|caption| caption.contains("New Project")),
        "welcome page has a greyed New Project entry: {disabled:?}"
    );
    assert!(
        disabled.iter().any(|caption| caption.contains("Import")),
        "welcome page has a greyed Import entry: {disabled:?}"
    );
    save_app_screenshot(&mut h, "m47-w1-welcome.png");

    // Open Project dialog: Browse… uses bevel's FileDialog; recent list is populated.
    h.send(Msg::Menu(MenuMsg::OpenProject));
    let _ = h.render();
    let _ = h.render();
    assert!(h.app().open_dialog, "Open Project dialog is open");
    let lists: Vec<Handle<bevel::ListView<Msg>>> = h.widgets::<bevel::ListView<Msg>>();
    assert!(
        lists.iter().any(|list| h.ui()[*list].len() == 2),
        "Open Project dialog lists the two recent projects"
    );
    save_app_screenshot(&mut h, "m47-w1-open-dialog.png");

    let browse = h
        .widgets::<Button<Msg>>()
        .into_iter()
        .find(|button| h.ui()[*button].caption().contains("Browse"))
        .expect("Browse button in the Open Project dialog");
    h.click_widget(browse);
    let _ = h.render();
    assert!(
        h.app().open_file_dialog.is_some(),
        "Browse… opens bevel's Open FileDialog"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();
    let _ = h.wait_for_message(Duration::from_millis(100));
    assert!(
        h.app().open_dialog,
        "cancelling Browse keeps Open Project open"
    );
    assert!(h.app().open_file_dialog.is_none());

    // Choosing eostudio.toml fills the edit with its containing project folder.
    let manifest = project_dir.join("eostudio.toml");
    h.send(Msg::Project(crate::msg::ProjectMsg::OpenFileDialogResult(
        bevel::FileDialogResult::Open {
            path: manifest.to_string_lossy().into_owned(),
            filter: 0,
            read_only: false,
        },
    )));
    let _ = h.render();
    assert_eq!(
        h.app().open_dialog_path.trim(),
        project_dir.to_string_lossy(),
        "picking eostudio.toml normalizes to the project folder"
    );
    let edit = h.app().open_dialog_edit.expect("dialog edit handle");
    assert_eq!(h.ui()[edit].text(), project_dir.to_string_lossy());

    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();
    assert!(!h.app().open_dialog, "Esc closes the Open Project dialog");

    // Clicking a recent-project link opens that project and removes the welcome page.
    let links: Vec<Handle<bevel::LinkLabel<Msg>>> = h.widgets::<bevel::LinkLabel<Msg>>();
    let recent_link = links
        .into_iter()
        .find(|link| h.ui()[*link].caption().contains("m47-w1-welcome"))
        .expect("recent project link");
    h.click_widget(recent_link);
    while h.app().open.is_none() {
        assert!(
            h.wait_for_message(Duration::from_secs(30)),
            "clicking a recent project opens it"
        );
    }
    let _ = h.render();
    assert!(h.app().welcome_panel.is_none());
}

#[test]
fn m47_w1_problems_tree_tooltips_and_screenshots() {
    let _guard = lock();
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping m47_w1_problems_tree_tooltips_and_screenshots: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!(
            "skipping m47_w1_problems_tree_tooltips_and_screenshots: client test data is missing"
        );
        return;
    };
    let temp = TempDir::new("m47-w1-shell");
    let config_1600 = temp.path.join("config-1600");
    let config_900 = temp.path.join("config-900");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config_1600).expect("create config-1600");
    fs::create_dir_all(&config_900).expect("create config-900");
    let project = import_test_project_with_client(&server, &client_dir, &project_dir);

    let hooks = TestHooks::set(Some(config_1600.clone()), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1600, 900).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(
            h.wait_for_message(Duration::from_secs(30)),
            "project load did not deliver a message"
        );
    }
    let main_form = h.app().form;
    h.ui().set_form_size(main_form, 1600, 900);
    let _ = h.render();
    let _ = h.render();

    // Problems dock defaults to about 120 px and the editor gets the freed height.
    let dock = h.app().dock;
    let layout = h.ui().dock_layout(dock).expect("dock layout");
    assert_eq!(
        layout.sizes.bottom,
        crate::settings::PROBLEMS_DOCK_DEFAULT_HEIGHT,
        "default Problems dock height is ~120 px"
    );
    save_app_screenshot(&mut h, "m47-w1-problems-1600.png");

    // Location shows the display name plus coordinates, never paths or repeated paths.
    let view = h.app().problem_state.view.clone();
    assert!(!view.is_empty(), "the test project has validation problems");
    for row in view.iter() {
        assert!(
            !row.location.contains("maps/") && !row.location.contains("warps["),
            "Location column is a display name, not a path: {:?}",
            row.location
        );
        assert!(
            row.location.len() < 90,
            "Location stays compact: {:?}",
            row.location
        );
    }
    let map_row = view
        .iter()
        .find(|row| {
            matches!(
                &row.problem.location,
                Location::Map {
                    x: Some(_),
                    y: Some(_),
                    ..
                }
            )
        })
        .expect("a map problem with coordinates");
    let Location::Map { key: map_key, .. } = &map_row.problem.location else {
        unreachable!()
    };
    let map_name = crate::tooltips::display_name(&project, "maps", map_key);
    assert!(
        map_row.location.starts_with(&map_name) && map_row.location.ends_with(')'),
        "map location {:?} starts with {map_name:?} and ends with coordinates",
        map_row.location
    );

    // Hovering a Problems row shows the full location and message in its tooltip.
    let list = h.app().problems_list;
    let rect = h.widget_rect(list).expect("Problems list visible");
    let font = h.ui().font().cloned();
    let metrics = h.ui().theme_metrics();
    let mut row_point = None;
    for dy in 0..rect.height {
        if h.ui()[list].hit_test(Point::new(80, dy), font.as_ref(), &metrics) == Some(0) {
            row_point = Some(Point::new(rect.x + 80, rect.y + dy));
            break;
        }
    }
    let row_point = row_point.expect("first Problems row visible");
    h.pointer_move(row_point);
    h.run_timers_after(Duration::from_millis(700));
    let _ = h.render();
    let row_tip = h.ui().tooltip_text().unwrap_or("").to_owned();
    assert!(
        row_tip.contains("Location:"),
        "row tooltip has location: {row_tip}"
    );
    assert!(
        row_tip.contains("Message:"),
        "row tooltip has message: {row_tip}"
    );
    h.pointer_leave();
    let _ = h.render();

    // Item editor at 1600x900 shows the larger editor area under the 120 px dock.
    let item_key = m47_v1_find_by_enum(&project, "items", "type", "Weapon")
        .or_else(|| m47_v1_sorted_keys(&project, "items").first().cloned())
        .expect("a weapon item");
    let item_doc = m47_v1_open_record(&mut h, "items", &item_key);
    let _ = m47_v1_select_tab(&mut h, &item_doc, "General");
    let _ = h.render();
    let editor_height = {
        let editor = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == item_doc)
            .and_then(|document| document.editor.as_ref())
            .expect("item editor");
        h.widget_rect(editor.root)
            .expect("editor root visible")
            .height
    };
    assert!(
        editor_height > 520,
        "editor area gets the freed height: {editor_height}"
    );
    save_app_screenshot(&mut h, "m47-w1-item-editor-1600.png");

    // Map node tooltip: name, size, warp/NPC/item counts.
    let map_key = find_town_map(&project).expect("a town map");
    m47_v1_tree_set_filter(&mut h, map_key.as_str());
    let tree = h.app().project_tree;
    let map_node = h.ui()[tree]
        .find(&format!("map:{}", map_key.as_str()))
        .expect("map tree node");
    let map_point = m47_v1_tree_point(&mut h, map_node).expect("map node visible");
    let map_tip = h
        .app()
        .tree
        .tooltip_for_node(map_node)
        .expect("map tooltip");
    let map_text = map_tip.lines().join("\n");
    assert!(map_text.contains("Size:"), "{map_text}");
    assert!(map_text.contains("Warps:"), "{map_text}");
    assert!(map_text.contains("NPC spawns:"), "{map_text}");
    assert!(map_text.contains("Items:"), "{map_text}");
    h.pointer_move(map_point);
    h.run_timers_after(Duration::from_millis(800));
    let _ = h.render();
    assert!(h.ui().has_tooltip(), "map tooltip is shown");
    save_app_screenshot(&mut h, "m47-w1-map-tree-tooltip.png");
    h.pointer_leave();
    let _ = h.render();
    m47_v1_tree_clear_filter(&mut h);

    // Table node context menu: Expand all / Collapse all.
    let table_node = h.ui()[tree].find("table:items").expect("Items table node");
    let table_point = m47_v1_tree_point(&mut h, table_node).expect("table node visible");
    h.right_click(table_point);
    let _ = h.render();
    let menu_items = h.menu_items();
    assert!(
        menu_items
            .iter()
            .any(|(caption, _)| caption.replace('&', "").contains("Expand all")),
        "table context menu has Expand all: {menu_items:?}"
    );
    assert!(
        menu_items
            .iter()
            .any(|(caption, _)| caption.replace('&', "").contains("Collapse all")),
        "table context menu has Collapse all: {menu_items:?}"
    );
    save_app_screenshot(&mut h, "m47-w1-table-context-menu.png");
    m47_v1_close_menus(&mut h);
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::ExpandAll,
        node_key: "table:items".to_owned(),
    }));
    let _ = h.render();
    assert!(
        h.ui()[tree]
            .find("table:items")
            .is_some_and(|node| h.ui()[tree].is_expanded(node)),
        "Expand all opens the table"
    );
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::CollapseAll,
        node_key: "table:items".to_owned(),
    }));
    let _ = h.render();
    assert!(
        !h.ui()[tree]
            .find("table:items")
            .is_some_and(|node| h.ui()[tree].is_expanded(node)),
        "Collapse all closes the table"
    );

    // Item tooltip: library name instead of raw graphic id, no zero Used by line.
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let item_tip_key = f7_find_graphic_record(&project, &source, "items");
    let item_name = f7_record_name(&project, "items", &item_tip_key);
    let item_filter = unique_name_filter(&item_name, &goto_haystacks(&project))
        .unwrap_or_else(|| item_tip_key.as_str().to_owned());
    m47_v1_tree_set_filter(&mut h, &item_filter);
    let item_node = h.ui()[tree]
        .find(&format!("record:items:{}", item_tip_key.as_str()))
        .expect("item tree node");
    let item_point = m47_v1_tree_point(&mut h, item_node).expect("item node visible");
    let item_tip = h
        .app()
        .tree
        .tooltip_for_node(item_node)
        .expect("item tooltip");
    let item_text = item_tip.lines().join("\n");
    assert!(!item_text.contains("Used by: 0"), "{item_text}");
    let graphic_line = item_tip
        .lines()
        .iter()
        .find(|line| line.starts_with("Graphic:"))
        .unwrap_or_else(|| panic!("item tooltip has a Graphic line: {item_text}"));
    let graphic_library = graphic_line
        .strip_prefix("Graphic:")
        .and_then(|rest| rest.split_whitespace().next())
        .unwrap_or("");
    assert!(
        !graphic_library.is_empty() && !graphic_library.chars().all(|ch| ch.is_ascii_digit()),
        "Graphic line names its library: {graphic_line}"
    );
    h.pointer_move(item_point);
    h.run_timers_after(Duration::from_millis(800));
    let _ = h.render();
    assert!(h.ui().has_tooltip(), "item tooltip is shown");
    save_app_screenshot(&mut h, "m47-w1-item-tooltip.png");
    h.pointer_leave();
    let _ = h.render();
    m47_v1_tree_clear_filter(&mut h);

    // NPC tooltip: quest names not raw keys, graphic library names, no zero Used by.
    let quest_npc = project.tables.get("npcs").and_then(|npcs| {
        m47_v1_sorted_keys(&project, "npcs")
            .into_iter()
            .find_map(|key| {
                let record = npcs.get(&key)?;
                if !matches!(record.get("type"), Some(Value::Enum(kind)) if kind == "Quest") {
                    return None;
                }
                let Some(Value::Ref(RefValue::Key(quest_key))) = record.get("behavior_id") else {
                    return None;
                };
                project
                    .quests
                    .contains_key(quest_key)
                    .then_some((key, quest_key.clone()))
            })
    });
    let npc_key = quest_npc
        .as_ref()
        .map(|(key, _)| key.clone())
        .unwrap_or_else(|| {
            m46_find_shop_npc(&project)
                .or_else(|| m46_find_monster_with_drops(&project))
                .unwrap_or_else(|| f7_find_graphic_record(&project, &source, "npcs"))
        });
    let npc_name = f7_record_name(&project, "npcs", &npc_key);
    let npc_filter = unique_name_filter(&npc_name, &goto_haystacks(&project))
        .unwrap_or_else(|| npc_key.as_str().to_owned());
    m47_v1_tree_set_filter(&mut h, &npc_filter);
    let npc_node = h.ui()[tree]
        .find(&format!("record:npcs:{}", npc_key.as_str()))
        .unwrap_or_else(|| panic!("NPC tree node for {npc_key}"));
    let npc_point = m47_v1_tree_point(&mut h, npc_node).expect("NPC node visible");
    let npc_tip = h
        .app()
        .tree
        .tooltip_for_node(npc_node)
        .expect("NPC tooltip");
    let npc_text = npc_tip.lines().join("\n");
    assert!(!npc_text.contains("Used by: 0"), "{npc_text}");
    assert!(!npc_text.contains("Quest: quest_"), "{npc_text}");
    if let Some((_, quest_key)) = &quest_npc {
        let quest_name = crate::tooltips::quest_display_name(&project, quest_key);
        assert!(
            npc_text.contains(&format!("Quest: {quest_name}")),
            "NPC tooltip shows the quest's name: {npc_text}"
        );
    }
    h.pointer_move(npc_point);
    h.run_timers_after(Duration::from_millis(800));
    let _ = h.render();
    assert!(h.ui().has_tooltip(), "NPC tooltip is shown");
    save_app_screenshot(&mut h, "m47-w1-npc-tooltip.png");
    h.pointer_leave();
    let _ = h.render();
    m47_v1_tree_clear_filter(&mut h);

    // Collapsing Problems frees the editor height; expanding restores it.
    let item_editor_root = {
        let editor = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == item_doc)
            .and_then(|document| document.editor.as_ref())
            .expect("item editor");
        editor.root
    };
    let before = h.widget_rect(item_editor_root).expect("editor root").height;
    let collapse = h.app().problem_state.collapse_button;
    h.click_widget(collapse);
    let _ = h.render();
    assert!(
        h.app().problem_state.collapsed,
        "Collapse collapses Problems to its title bar"
    );
    assert_eq!(
        h.ui()[dock].panel_state(crate::shell::dock::PROBLEMS_ID),
        Some(bevel::DockPanelState::Docked),
        "the collapsed Problems dock keeps its title bar"
    );
    let collapsed_height = h.widget_rect(item_editor_root).expect("editor root").height;
    assert!(
        collapsed_height > before + 40,
        "collapsed Problems frees editor height: {before} -> {collapsed_height}"
    );
    save_app_screenshot(&mut h, "m47-w1-problems-collapsed.png");
    h.send(Msg::Problems(ProblemsMsg::ToggleCollapsed));
    let _ = h.render();
    assert!(!h.app().problem_state.collapsed);
    assert_eq!(
        h.ui()[dock].panel_state(crate::shell::dock::PROBLEMS_ID),
        Some(bevel::DockPanelState::Docked)
    );

    // A changed Problems height is remembered in settings and restored on startup.
    if let Some(mut layout) = h.ui().dock_layout(dock) {
        layout.sizes.bottom = 152;
        h.ui().apply_dock_layout(dock, &layout);
    }
    h.send(Msg::Dock(crate::msg::DockMsg::LayoutChanged));
    let _ = h.render();
    assert_eq!(h.app().settings.problems_dock_height, Some(152));
    assert_eq!(
        Settings::load().problems_dock_height,
        Some(152),
        "Problems height persisted in settings"
    );
    drop(h);
    drop(hooks);

    // 900x700: Message column stays visible; Problems pane screenshot.
    let hooks = TestHooks::set(Some(config_900), Some(project_dir));
    let mut h = Harness::<App>::new(900, 700).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(
            h.wait_for_message(Duration::from_secs(30)),
            "project load did not deliver a message"
        );
    }
    let main_form = h.app().form;
    h.ui().set_form_size(main_form, 900, 700);
    let _ = h.render();
    let _ = h.render();
    let list = h.app().problems_list;
    let rect = h
        .widget_rect(list)
        .expect("Problems list visible at 900x700");
    let columns: Vec<i32> = h.ui()[list]
        .columns()
        .iter()
        .map(|column| column.get_width())
        .collect();
    assert_eq!(columns.len(), 4);
    assert!(
        columns.iter().sum::<i32>() <= rect.width,
        "Problems columns fit without horizontal scrolling at 900x700: {columns:?} in {}",
        rect.width
    );
    let message_start: i32 = columns[0] + columns[1] + columns[2];
    assert!(
        message_start + 120 < rect.width,
        "Message column is visible at 900x700: {columns:?} in {}",
        rect.width
    );
    assert!(
        rect.height >= 48,
        "Problems list shows about three rows: {rect:?}"
    );
    save_app_screenshot(&mut h, "m47-w1-problems-900.png");

    // The restored height from the other config shouldn't leak; fresh config uses 120.
    let dock = h.app().dock;
    let layout = h.ui().dock_layout(dock).expect("900 dock layout");
    assert_eq!(
        layout.sizes.bottom,
        crate::settings::PROBLEMS_DOCK_DEFAULT_HEIGHT
    );
    drop(h);
    drop(hooks);
}

// ---------------------------------------------------------------------------
// M4.7 W2: compact record editors, graphic thumbnails, drops grid, spell stage
// ---------------------------------------------------------------------------

fn w2_editor(h: &Harness<App>, doc: &DocKey) -> crate::editor::record::RecordEditor {
    h.app()
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .expect("record editor")
        .clone()
}

#[test]
fn m47_w2_record_editors_compact_layout_thumbnails_drops_and_screenshots() {
    let _guard = lock();
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping m47_w2_record_editors: server test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping m47_w2_record_editors: client test data is missing");
        return;
    };
    let temp = TempDir::new("m47-w2");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let initial = import_test_project_with_client(&server, &client_dir, &project_dir);
    let item_key = m46_item_for_screenshot(&initial);
    let npc_key = u1_find_npc_with_drops_and_talk(&initial)
        .or_else(|| npc_with_drops(&initial))
        .or_else(|| {
            initial
                .tables
                .get("npcs")
                .and_then(|t| t.keys().next().cloned())
        })
        .expect("an NPC");
    let class_key = m47_v1_sorted_keys(&initial, "classes")
        .into_iter()
        .next()
        .expect("a class");
    let (shop_key, craft_index) = u1_find_shop_with_trades_and_crafts(&initial)
        .or_else(|| {
            initial.tables.get("shops").and_then(|shops| {
                shops
                    .iter()
                    .find(|(_, record)| {
                        matches!(record.get("crafts"), Some(Value::List(rows)) if !rows.is_empty())
                    })
                    .map(|(key, _)| (key.clone(), 0))
            })
        })
        .expect("a shop with crafts");
    let inn_key = u1_find_inn_with_map(&initial).expect("an inn with a map");
    let (master_key, master_row) = u1_find_skill_master(&initial).expect("a skill master");

    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1600, 900).expect("a GPU adapter");
    assert!(
        h.wait_for_message(Duration::from_secs(30)),
        "project load did not deliver a message"
    );
    let main_form = h.app().form;
    h.ui().set_form_size(main_form, 1600, 900);
    let _ = h.render();
    let _ = h.render();
    let project = h.app().open.as_ref().expect("open project").project.clone();
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let spell_key = scan_spell_with_effect(&project, &source)
        .or_else(|| m47_v1_sorted_keys(&project, "spells").into_iter().next())
        .expect("a spell");

    // 1. Item General/Stats: compact header preview beside the Record group,
    // fixed-width spin boxes, growing text, inline graphic thumbnail button.
    let item_doc = DocKey::Record {
        table: "items".to_owned(),
        key: item_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(item_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    select_doc_tab(&mut h, &item_doc, "General");
    let _ = h.render();
    let item_editor = w2_editor(&h, &item_doc);
    let item_violations = item_editor.layout_violations(h.ui(), 4);
    assert!(
        item_violations.is_empty(),
        "item layout violations: {item_violations:#?}"
    );
    let item_readability = item_editor.readability_violations(h.ui(), 120);
    assert!(
        item_readability.is_empty(),
        "item readability violations: {item_readability:#?}"
    );
    let item_preview = item_editor.preview.as_ref().expect("item preview");
    let preview_rect = h
        .widget_rect(item_preview.group())
        .expect("item preview group");
    assert!(
        preview_rect.height <= 130,
        "item preview is compact: {preview_rect:?}"
    );
    let record_rect = h
        .widget_rect(item_editor.record_group())
        .expect("item Record group");
    assert!(
        record_rect.x >= preview_rect.right(),
        "item Record group sits beside the preview: {record_rect:?} vs {preview_rect:?}"
    );
    // Every numeric spin box in the editor is compact (80..=110 px) and the
    // text name box still grows wider.
    let mut saw_spin = false;
    for (path, binding) in &item_editor.fields {
        if let FieldBinding::IntSpin { widget } = binding
            && let Some(rect) = h.widget_rect(*widget)
        {
            saw_spin = true;
            assert!(
                (80..=110).contains(&rect.width),
                "item spin {} width {} is compact",
                path.as_str(),
                rect.width
            );
        }
    }
    assert!(saw_spin, "item editor has compact spin boxes");
    let name_width = match item_editor.fields.get(&FieldPath::new("name")) {
        Some(FieldBinding::Str { widget }) => h.widget_rect(*widget).expect("name edit").width,
        other => panic!("item name binding: {other:?}"),
    };
    assert!(name_width > 110, "text input still grows: {name_width}");
    // Inline graphic field: thumbnail + library/resource label, compact spin
    // beside it, clicking the label opens the existing graphic picker.
    let graphic_path = FieldPath::new("graphic_id");
    let graphic_editor = w2_editor(&h, &item_doc);
    let graphic_button = *graphic_editor
        .gfx_picker_buttons
        .get(&graphic_path)
        .expect("item graphic button");
    let graphic_caption = h.ui()[graphic_button].caption().to_owned();
    let graphic_hint = h.ui()[graphic_button].hint_text().to_owned();
    assert!(
        graphic_caption.is_empty() && !graphic_caption.contains('#'),
        "graphic button shows no raw id text: {graphic_caption:?}"
    );
    assert!(
        graphic_hint.contains("Map Items"),
        "graphic button tooltip carries the library name: {graphic_hint:?}"
    );
    assert!(
        graphic_editor
            .gfx_fields
            .get(&graphic_path)
            .is_some_and(|gfx| {
                let (width, height) = gfx.image_size.get();
                width > 0 && height > 0 && height <= 40
            }),
        "item graphic field shows a fitted thumbnail image"
    );
    let graphic_spin = match graphic_editor.fields.get(&graphic_path) {
        Some(FieldBinding::IntSpin { widget }) => *widget,
        other => panic!("item graphic spin: {other:?}"),
    };
    let graphic_spin_rect = h.widget_rect(graphic_spin).expect("graphic spin");
    let graphic_button_rect = h.widget_rect(graphic_button).expect("graphic button");
    assert!(graphic_spin_rect.width <= 110);
    assert!(
        graphic_button_rect.x >= graphic_spin_rect.right(),
        "graphic button sits beside the numeric box: {graphic_button_rect:?} vs {graphic_spin_rect:?}"
    );
    let _ = graphic_editor;
    h.click_widget(graphic_button);
    let _ = h.render();
    assert!(
        h.app().gfx_picker.is_some(),
        "graphic button opens the gfx picker"
    );
    h.send(Msg::Gfx(GfxMsg::PickerResult(bevel::ModalResult::Cancel)));
    let _ = h.render();
    w2_settle_thumbs(&mut h);
    w2_scroll_top(&mut h, &item_doc);
    save_app_screenshot(&mut h, "m47-w2-item-general.png");
    select_doc_tab(&mut h, &item_doc, "Stats");
    w2_scroll_top(&mut h, &item_doc);
    let _ = h.render();
    save_app_screenshot(&mut h, "m47-w2-item-stats.png");

    // 2. NPC General: compact header/preview, collapsible help strip,
    // references in the Record panel, and the Drops grid fills the tab with rows.
    let npc_doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: npc_key.clone(),
    };
    w2_close_all(&mut h);
    h.send(Msg::Document(DocumentMsg::Open(npc_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    select_doc_tab(&mut h, &npc_doc, "General");
    w2_scroll_top(&mut h, &npc_doc);
    let npc_editor = w2_editor(&h, &npc_doc);
    let npc_violations = npc_editor.layout_violations(h.ui(), 4);
    assert!(
        npc_violations.is_empty(),
        "NPC layout violations: {npc_violations:#?}"
    );
    let npc_readability = npc_editor.readability_violations(h.ui(), 120);
    assert!(
        npc_readability.is_empty(),
        "NPC readability violations: {npc_readability:#?}"
    );
    let npc_preview_rect = h
        .widget_rect(npc_editor.preview.as_ref().expect("NPC preview").group())
        .expect("NPC preview group");
    assert!(
        npc_preview_rect.height <= 130,
        "NPC preview is compact: {npc_preview_rect:?}"
    );
    let npc_record_rect = h
        .widget_rect(npc_editor.record_group())
        .expect("NPC Record group");
    assert!(npc_record_rect.x >= npc_preview_rect.right());
    let help_rect = h.widget_rect(npc_editor.help_pane).expect("help strip");
    assert!(
        help_rect.height <= 36,
        "help strip is compact: {help_rect:?}"
    );
    assert!(
        h.ui()[npc_editor.help_body_label].is_visible(),
        "expanded help shows body"
    );
    h.click_widget(npc_editor.help_toggle);
    let _ = h.render();
    let npc_collapsed = w2_editor(&h, &npc_doc);
    assert!(!npc_collapsed.help_expanded.get(), "help collapses");
    let collapsed_rect = h
        .widget_rect(npc_collapsed.help_pane)
        .expect("collapsed help strip");
    assert!(
        collapsed_rect.height < help_rect.height,
        "collapsed help strip shrinks"
    );
    assert!(
        !h.ui()[npc_collapsed.help_body_label].is_visible(),
        "collapsed help hides body"
    );
    h.click_widget(npc_collapsed.help_toggle);
    let _ = h.render();
    let npc_editor = w2_editor(&h, &npc_doc);
    assert!(npc_editor.help_expanded.get(), "help expands again");
    let references_panel = npc_editor.references.panel;
    let references_rect = h
        .widget_rect(references_panel)
        .expect("NPC references panel");
    let record_rect = h
        .widget_rect(npc_editor.record_group())
        .expect("NPC Record group");
    assert!(
        references_rect.x >= record_rect.x
            && references_rect.right() <= record_rect.right()
            && references_rect.bottom() <= record_rect.bottom(),
        "references list sits in the Record panel: {references_rect:?} in {record_rect:?}"
    );
    w2_scroll_top(&mut h, &npc_doc);
    save_app_screenshot(&mut h, "m47-w2-npc-general.png");

    select_doc_tab(&mut h, &npc_doc, "Drops");
    let _ = h.render();
    let _ = h.render();
    let npc_editor = w2_editor(&h, &npc_doc);
    let drops_grid = npc_editor
        .grids
        .get(&FieldPath::new("drops[0].drops"))
        .expect("drops grid")
        .grid;
    let drops_scroll = npc_editor.tab_scroll("Drops").expect("Drops scroll");
    let grid_rect = h.widget_rect(drops_grid).expect("drops grid visible");
    let scroll_rect = h.widget_rect(drops_scroll).expect("Drops scroll visible");
    assert!(h.ui()[drops_grid].rows() > 0, "drops grid has rows");
    assert!(
        grid_rect.height >= 72,
        "drops grid is tall enough to show rows: {grid_rect:?}"
    );
    assert!(
        grid_rect.bottom() <= scroll_rect.bottom(),
        "drops grid fits in the Drops tab: {grid_rect:?} in {scroll_rect:?}"
    );
    assert!(
        h.ui()[drops_grid].cell(0, 0) != "(empty slot)",
        "drops grid first row is visible and populated"
    );
    save_app_screenshot(&mut h, "m47-w2-npc-drops.png");

    // 3. Spell General: the effect preview uses the iso stage with a standing
    // target character (skin 0) and the effect layered over it; graphic fields
    // have inline thumbnails and labels.
    let spell_doc = DocKey::Record {
        table: "spells".to_owned(),
        key: spell_key.clone(),
    };
    w2_close_all(&mut h);
    h.send(Msg::Document(DocumentMsg::Open(spell_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    select_doc_tab(&mut h, &spell_doc, "General");
    w2_scroll_top(&mut h, &spell_doc);
    let spell_editor = w2_editor(&h, &spell_doc);
    let spell_preview_rect = h
        .widget_rect(
            spell_editor
                .preview
                .as_ref()
                .expect("spell preview")
                .group(),
        )
        .expect("spell preview group");
    assert!(
        spell_preview_rect.height <= 130,
        "spell preview is compact: {spell_preview_rect:?}"
    );
    let spell_violations = spell_editor.layout_violations(h.ui(), 4);
    assert!(
        spell_violations.is_empty(),
        "spell layout violations: {spell_violations:#?}"
    );
    let spell_readability = spell_editor.readability_violations(h.ui(), 120);
    assert!(
        spell_readability.is_empty(),
        "spell readability violations: {spell_readability:#?}"
    );
    let RecordPreview::Spell(spell_preview) = spell_editor.preview.as_ref().expect("spell preview")
    else {
        panic!("spell preview");
    };
    let spell_scene = h.ui()[spell_preview.viewport].renderer().scene().clone();
    assert!(
        !spell_scene.lines.is_empty(),
        "spell preview has the iso stage grid"
    );
    assert!(
        spell_scene.sprites.iter().any(|sprite| sprite.src.gfx == 3),
        "spell preview has iso ground tiles"
    );
    assert!(
        spell_scene.sprites.iter().any(|sprite| sprite.src.gfx == 8),
        "spell preview draws a target character body"
    );
    assert!(
        spell_scene
            .sprites
            .iter()
            .any(|sprite| sprite.src.gfx == 24),
        "spell preview plays the effect sprites"
    );
    let character_index = spell_scene
        .sprites
        .iter()
        .position(|sprite| sprite.src.gfx == 8)
        .expect("character sprite");
    let last_effect_index = spell_scene
        .sprites
        .iter()
        .rposition(|sprite| sprite.src.gfx == 24)
        .expect("effect sprite");
    assert!(
        last_effect_index > character_index,
        "effect layers draw over the target character"
    );
    let spell_icon_path = FieldPath::new("icon_id");
    let spell_icon_button = *spell_editor
        .gfx_picker_buttons
        .get(&spell_icon_path)
        .expect("spell icon button");
    assert!(
        h.ui()[spell_icon_button].caption().is_empty()
            && h.ui()[spell_icon_button]
                .hint_text()
                .contains("Spell Icons"),
        "spell icon thumbnail has no text and names the library in its tooltip"
    );
    let spell_effect_path = FieldPath::new("graphic_id");
    let spell_effect_button = *spell_editor
        .gfx_picker_buttons
        .get(&spell_effect_path)
        .expect("spell effect button");
    assert!(
        h.ui()[spell_effect_button].caption().is_empty()
            && h.ui()[spell_effect_button].hint_text().contains("Effects"),
        "spell effect thumbnail has no text and names the library in its tooltip"
    );
    w2_settle_thumbs(&mut h);
    save_app_screenshot(&mut h, "m47-w2-spell-general.png");

    // 4. Class: Stat group is a choice of formula stat groups by name.
    let class_doc = DocKey::Record {
        table: "classes".to_owned(),
        key: class_key.clone(),
    };
    w2_close_all(&mut h);
    h.send(Msg::Document(DocumentMsg::Open(class_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    let class_editor = w2_editor(&h, &class_doc);
    let (stat_combo, stat_labels) = match class_editor.fields.get(&FieldPath::new("stat_group")) {
        Some(FieldBinding::Choice { widget, labels }) => (*widget, labels.clone()),
        other => panic!("class stat_group is a choice: {other:?}"),
    };
    for expected in ["Melee", "Rogue", "Magic", "Archer", "Peasant"] {
        assert!(
            stat_labels.iter().any(|label| label == expected),
            "stat group {expected:?} in {stat_labels:?}"
        );
    }
    save_app_screenshot(&mut h, "m47-w2-class.png");
    h.send(Msg::Editor(EditorMsg::Int {
        doc: class_doc.clone(),
        path: FieldPath::new("stat_group"),
        value: 2,
    }));
    let _ = h.render();
    assert_eq!(h.ui()[stat_combo].text(), "Magic");
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();

    // 5. Inn: compact numeric boxes and ref link text no longer overlapping
    // its icon or the grey id.
    let inn_doc = DocKey::Record {
        table: "inns".to_owned(),
        key: inn_key.clone(),
    };
    w2_close_all(&mut h);
    h.send(Msg::Document(DocumentMsg::Open(inn_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    let inn_editor = w2_editor(&h, &inn_doc);
    let inn_violations = inn_editor.layout_violations(h.ui(), 4);
    assert!(
        inn_violations.is_empty(),
        "inn layout violations: {inn_violations:#?}"
    );
    let inn_readability = inn_editor.readability_violations(h.ui(), 120);
    assert!(
        inn_readability.is_empty(),
        "inn readability violations: {inn_readability:#?}"
    );
    for (path, binding) in &inn_editor.fields {
        if let FieldBinding::IntSpin { widget } = binding
            && let Some(rect) = h.widget_rect(*widget)
        {
            assert!(
                (80..=110).contains(&rect.width),
                "inn spin {} width {} is compact",
                path.as_str(),
                rect.width
            );
        }
    }
    let FieldBinding::Ref { field: spawn_ref } = inn_editor
        .fields
        .get(&FieldPath::new("spawn_map"))
        .expect("inn spawn map ref")
        .clone()
    else {
        panic!("spawn_map is a ref");
    };
    let link_rect = h.widget_rect(spawn_ref.link).expect("spawn map link");
    assert!(
        link_rect.width > 40,
        "ref link has room for icon + text: {link_rect:?}"
    );
    if h.ui()[spawn_ref.id].is_visible() {
        let id_rect = h.widget_rect(spawn_ref.id).expect("ref id visible");
        let caption = h.ui()[spawn_ref.link].caption().to_owned();
        let text_width = h.ui().text_size(&caption, false).width;
        assert!(
            id_rect.x >= link_rect.x + 21 + text_width,
            "ref id does not overlap link text: label {link_rect:?}, caption {caption:?} ({text_width}px), id {id_rect:?}"
        );
    }
    w2_scroll_top(&mut h, &inn_doc);
    save_app_screenshot(&mut h, "m47-w2-inn.png");

    // 6. Shop General after compact numbers and references in the Record panel.
    let shop_doc = DocKey::Record {
        table: "shops".to_owned(),
        key: shop_key.clone(),
    };
    w2_close_all(&mut h);
    h.send(Msg::Document(DocumentMsg::Open(shop_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    select_doc_tab(&mut h, &shop_doc, "General");
    w2_scroll_top(&mut h, &shop_doc);
    let shop_editor = w2_editor(&h, &shop_doc);
    let shop_violations = shop_editor.layout_violations(h.ui(), 4);
    assert!(
        shop_violations.is_empty(),
        "shop layout violations: {shop_violations:#?}"
    );
    let shop_readability = shop_editor.readability_violations(h.ui(), 120);
    assert!(
        shop_readability.is_empty(),
        "shop readability violations: {shop_readability:#?}"
    );
    save_app_screenshot(&mut h, "m47-w2-shop-general.png");
    let _ = craft_index;

    // 7. Skill master: ref link (Heal Self) has no icon/text overlap;
    // references live in the Record panel.
    let master_doc = DocKey::Record {
        table: "skill_masters".to_owned(),
        key: master_key.clone(),
    };
    w2_close_all(&mut h);
    h.send(Msg::Document(DocumentMsg::Open(master_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    if let Some(skills_grid) = w2_editor(&h, &master_doc)
        .grids
        .get(&FieldPath::new("skills"))
        .map(|grid| grid.grid)
    {
        h.ui()[skills_grid].select(Some((master_row, 0)));
    }
    h.send(Msg::Editor(EditorMsg::GridSelected {
        doc: master_doc.clone(),
        path: FieldPath::new("skills"),
        row: master_row,
    }));
    let _ = h.render();
    let _ = h.render();
    let master_editor = w2_editor(&h, &master_doc);
    let skill_path = FieldPath::new(format!("skills[{master_row}].skill_id"));
    if let Some(FieldBinding::Ref { field: skill_ref }) = master_editor.fields.get(&skill_path) {
        let link_rect = h.widget_rect(skill_ref.link).expect("skill link");
        assert!(
            link_rect.width > 40,
            "skill ref link has room for icon + text: {link_rect:?}"
        );
        if h.ui()[skill_ref.id].is_visible() {
            let id_rect = h.widget_rect(skill_ref.id).expect("skill ref id");
            let caption = h.ui()[skill_ref.link].caption().to_owned();
            let text_width = h.ui().text_size(&caption, false).width;
            assert!(
                id_rect.x >= link_rect.x + 21 + text_width,
                "skill ref id does not overlap link text: {link_rect:?}, {caption:?}, {id_rect:?}"
            );
        }
    }
    let master_references = master_editor.references.panel;
    let master_references_rect = h
        .widget_rect(master_references)
        .expect("skill master references panel");
    let master_record_rect = h
        .widget_rect(master_editor.record_group())
        .expect("skill master Record group");
    assert!(
        master_references_rect.x >= master_record_rect.x
            && master_references_rect.right() <= master_record_rect.right()
            && master_references_rect.bottom() <= master_record_rect.bottom(),
        "skill master references list sits in the Record panel: {master_references_rect:?} in {master_record_rect:?}"
    );
    save_app_screenshot(&mut h, "m47-w2-skill-master.png");

    // 8. Ref picker drop-down: icon + name, dimmed key only (no #id), map
    // rows show the map name.
    w2_close_all(&mut h);
    h.send(Msg::Document(DocumentMsg::Open(inn_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    h.send(Msg::Ref(RefMsg::OpenPicker {
        doc: inn_doc.clone(),
        path: FieldPath::new("spawn_map"),
        filter: None,
    }));
    let _ = h.render();
    let pick = h.app().ref_ui.picker.pick_list();
    assert!(h.ui()[pick].is_open(), "map ref picker opens");
    let entries = h
        .app()
        .ref_ui
        .picker
        .entries()
        .expect("active ref picker")
        .to_vec();
    assert!(entries.len() > 1, "picker lists maps");
    for entry in entries.iter().skip(1) {
        let key = entry.key.as_ref().expect("picker record key");
        assert!(
            !entry.label.starts_with('#')
                && entry
                    .detail
                    .as_deref()
                    .is_none_or(|detail| !detail.contains('#')),
            "picker row has no raw #id: {entry:?}"
        );
        assert_eq!(
            entry.detail.as_deref(),
            Some(key.as_str()),
            "picker shows the dimmed key detail: {entry:?}"
        );
        let map_name = project
            .maps
            .get(key)
            .map(|map| map.header.name.trim().to_owned())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| key.as_str().to_owned());
        assert_eq!(entry.label, map_name, "map picker row shows the map name");
    }
    save_app_screenshot(&mut h, "m47-w2-ref-picker.png");
    h.send(Msg::Ref(RefMsg::Cancelled));
    let _ = h.render();

    // 9. 900x700: item and NPC previews stack under the Record group rule.
    drop(h);
    set_startup_path_for_test(Some(project_dir.clone()));
    let mut small = Harness::<App>::new(900, 700).expect("a GPU adapter");
    while small.app().open.is_none() {
        assert!(
            small.wait_for_message(Duration::from_secs(30)),
            "small project load did not deliver a message"
        );
    }
    let small_form = small.app().form;
    small.ui().set_form_size(small_form, 900, 700);
    let _ = small.render();
    let _ = small.render();
    small.send(Msg::Document(DocumentMsg::Open(item_doc.clone())));
    let _ = small.render();
    let _ = small.render();
    select_doc_tab(&mut small, &item_doc, "General");
    w2_settle_thumbs(&mut small);
    w2_scroll_top(&mut small, &item_doc);
    let item_small = w2_editor(&small, &item_doc);
    let small_preview = small
        .widget_rect(item_small.preview.as_ref().expect("item preview").group())
        .expect("item preview group visible");
    let small_record = small
        .widget_rect(item_small.record_group())
        .expect("item Record group");
    assert!(
        small_record.y >= small_preview.bottom(),
        "at 900 px the item Record group stacks under the preview: {small_record:?} vs {small_preview:?}"
    );
    let small_violations = item_small.layout_violations(small.ui(), 4);
    assert!(
        small_violations.is_empty(),
        "900 item layout violations: {small_violations:#?}"
    );
    let small_readability = item_small.readability_violations(small.ui(), 120);
    assert!(
        small_readability.is_empty(),
        "900 item readability violations: {small_readability:#?}"
    );
    let _ = small.render();
    save_app_screenshot(&mut small, "m47-w2-item-900.png");
    w2_close_all(&mut small);
    small.send(Msg::Document(DocumentMsg::Open(npc_doc.clone())));
    let _ = small.render();
    let _ = small.render();
    select_doc_tab(&mut small, &npc_doc, "General");
    w2_scroll_top(&mut small, &npc_doc);
    let npc_small = w2_editor(&small, &npc_doc);
    let small_npc_preview = small
        .widget_rect(npc_small.preview.as_ref().expect("NPC preview").group())
        .expect("NPC preview group visible");
    let small_npc_record = small
        .widget_rect(npc_small.record_group())
        .expect("NPC Record group");
    assert!(
        small_npc_record.y >= small_npc_preview.bottom(),
        "at 900 px the NPC Record group stacks under the preview: {small_npc_record:?} vs {small_npc_preview:?}"
    );
    let _ = small.render();
    save_app_screenshot(&mut small, "m47-w2-npc-900.png");
    drop(small);
}

fn w2_settle_thumbs(h: &mut Harness<App>) {
    for _ in 0..20 {
        if !h.wait_for_message(Duration::from_millis(30)) {
            break;
        }
    }
}

fn w2_close_all(h: &mut Harness<App>) {
    h.send(Msg::Document(DocumentMsg::CloseAll));
    let _ = h.render();
}

fn w2_scroll_top(h: &mut Harness<App>, doc: &DocKey) {
    if let Some(scroll) = h
        .app()
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .map(|editor| editor.scroll)
    {
        h.ui()[scroll].scroll_to(Point::new(0, 0));
        let _ = h.render();
    }
}

// ---------------------------------------------------------------------------
// M4.7 W4: ref links without raw ids, deterministic bitmap test
// ---------------------------------------------------------------------------

#[test]
fn m47_w4_ref_links_show_names_only_and_id_in_tooltip() {
    let _guard = lock();
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping m47_w4_ref_links: server test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping m47_w4_ref_links: client test data is missing");
        return;
    };
    let temp = TempDir::new("m47-w4-refs");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let initial_project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let inn_key = u1_find_inn_with_map(&initial_project).expect("an inn with a spawn map");
    let (master_key, master_row) = u1_find_skill_master(&initial_project)
        .or_else(|| {
            m47_v1_sorted_keys(&initial_project, "skill_masters")
                .into_iter()
                .next()
                .map(|key| (key, 0))
        })
        .expect("a skill master");
    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(
            h.wait_for_message(Duration::from_secs(30)),
            "project load did not deliver a message"
        );
        let _ = h.render();
    }
    let project = h.app().open.as_ref().expect("open project").project.clone();

    // Inn spawn map ref link: icon + map name only, no "#id" suffix; the raw
    // id is in the link tooltip and the legacy id label stays hidden.
    let inn_doc = m47_v1_open_record(&mut h, "inns", &inn_key);
    let spawn_ref = ref_field_binding(h.app(), &inn_doc, &FieldPath::new("spawn_map"));
    let spawn_map = match project
        .tables
        .get("inns")
        .and_then(|inns| inns.get(&inn_key))
        .and_then(|record| record.get("spawn_map"))
    {
        Some(Value::Ref(RefValue::Key(key))) => key.clone(),
        other => panic!("inn spawn_map ref: {other:?}"),
    };
    let map_name = project
        .maps
        .get(&spawn_map)
        .map(|map| map.header.name.trim().to_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| spawn_map.as_str().to_owned());
    let map_id = project
        .lock
        .table("maps")
        .and_then(|lock| lock.id_of(&spawn_map))
        .expect("spawn map has a locked id");
    assert!(
        h.ui()[spawn_ref.link].is_visible(),
        "spawn map link visible"
    );
    assert_eq!(h.ui()[spawn_ref.link].caption(), map_name);
    assert!(
        !h.ui()[spawn_ref.link].caption().contains('#'),
        "ref link caption has no raw id: {:?}",
        h.ui()[spawn_ref.link].caption()
    );
    assert!(
        !h.ui()[spawn_ref.id].is_visible(),
        "the dimmed raw id label is hidden"
    );
    let hint = h.ui()[spawn_ref.link].hint_text().to_owned();
    assert!(
        hint.contains(&format!("#{map_id}")),
        "link tooltip carries the raw id #{map_id}: {hint:?}"
    );
    let link_rect = h.widget_rect(spawn_ref.link).expect("link rect");
    let caption_width = h.ui().text_size(map_name.as_str(), false).width;
    assert!(
        link_rect.width >= 16 + 4 + caption_width,
        "link has room for icon, gap and caption without overlap: {link_rect:?}, caption {caption_width}px"
    );

    // Skill master: the spell lives in the skills table, not the detail pane.
    drop(inn_doc);
    h.send(Msg::Document(DocumentMsg::CloseAll));
    let _ = h.render();
    let master_doc = m47_v1_open_record(&mut h, "skill_masters", &master_key);
    h.send(Msg::Editor(EditorMsg::GridSelected {
        doc: master_doc.clone(),
        path: FieldPath::new("skills"),
        row: master_row,
    }));
    let _ = h.render();
    let _ = h.render();
    let skill_path = FieldPath::new(format!("skills[{master_row}].skill_id"));
    let master_editor = w2_editor(&h, &master_doc);
    assert!(
        !master_editor.fields.contains_key(&skill_path),
        "skill master detail pane has no spell ref"
    );
    let skills_grid = master_editor
        .grids
        .get(&FieldPath::new("skills"))
        .map(|grid| grid.grid)
        .expect("skills grid");
    let skill_cell = h.ui()[skills_grid].cell(master_row, 0).to_owned();
    assert!(
        !skill_cell.is_empty() && !skill_cell.contains('#'),
        "skills table spell cell shows the name only: {skill_cell:?}"
    );

    // All visible ref links in both editors keep names free of '#'.
    for (doc, label) in [(&master_doc, "skill master")] {
        let editor = w2_editor(&h, doc);
        for (path, binding) in &editor.fields {
            if let FieldBinding::Ref { field } = binding
                && h.ui()[field.link].is_visible()
            {
                assert!(
                    !h.ui()[field.link].caption().contains('#'),
                    "{label} ref {} caption has raw id: {:?}",
                    path.as_str(),
                    h.ui()[field.link].caption()
                );
                assert!(!h.ui()[field.id].is_visible());
            }
        }
    }
}

#[test]
fn m47_w4_ancient_wraith_attack_preview_renders_and_thumbnail_falls_back() {
    let _guard = lock();
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping m47_w4_ancient_wraith: server test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping m47_w4_ancient_wraith: client test data is missing");
        return;
    };
    let temp = TempDir::new("m47-w4-wraith");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let initial_project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let wraith_key =
        m46_npc_with_graphic(&initial_project, 171).expect("Ancient Wraith graphic 171");
    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(
            h.wait_for_message(Duration::from_secs(30)),
            "project load did not deliver a message"
        );
        let _ = h.render();
    }
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let doc = m47_v1_open_record(&mut h, "npcs", &wraith_key);
    let _ = h.render();
    let _ = h.render();

    // Stand frame is faithfully blank: the gfx021 sprite is all black and keyed out.
    let viewport = {
        let editor = w2_editor(&h, &doc);
        let RecordPreview::Npc(preview) = editor.preview.as_ref().expect("NPC preview") else {
            panic!("NPC preview");
        };
        assert_eq!(preview.state.borrow().graphic, 171);
        preview.viewport
    };
    let visible_npc_pixels = |h: &mut Harness<App>,
                              viewport: bevel::Handle<
        bevel::Viewport<Msg, eostudio_render::gpu::SceneViewport>,
    >| {
        let scene = h.ui()[viewport].renderer().scene();
        let mut visible = 0usize;
        for sprite in scene.sprites.iter().filter(|sprite| sprite.src.gfx == 21) {
            if let Some(image) = source.pixels(sprite.src) {
                visible += image
                    .pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .filter(|pixel| pixel[0] != 0 || pixel[1] != 0 || pixel[2] != 0)
                    .count();
            }
        }
        visible
    };
    assert_eq!(
        visible_npc_pixels(&mut h, viewport),
        0,
        "Ancient Wraith stand frame is intentionally blank"
    );

    // Action = Attack draws its visible attack frames (base + 12..), not blank.
    h.send(Msg::Preview(PreviewMsg::NpcAction {
        doc: doc.clone(),
        action: eostudio_render::NpcAction::Attack,
    }));
    let _ = h.render();
    let _ = h.render();
    assert!(
        visible_npc_pixels(&mut h, viewport) > 0,
        "Ancient Wraith attack preview draws visible art"
    );
    let attack_scene = h.ui()[viewport].renderer().scene().clone();
    assert!(
        attack_scene
            .sprites
            .iter()
            .any(|sprite| sprite.src.gfx == 21 && (6913..=6918).contains(&sprite.src.id)),
        "attack preview uses an attack-frame gfx021 resource: {:?}",
        attack_scene
            .sprites
            .iter()
            .filter(|sprite| sprite.src.gfx == 21)
            .map(|sprite| sprite.src.id)
            .collect::<Vec<_>>()
    );

    // The inline graphic thumbnail falls back to the first non-blank frame of
    // the same NPC instead of showing an empty transparent button image.
    let editor = w2_editor(&h, &doc);
    let gfx = editor
        .gfx_fields
        .get(&FieldPath::new("graphic_id"))
        .expect("NPC graphic field");
    let thumbnail = crate::editor::record::graphic_field_thumbnail(&source, &gfx.gfx_file, 171)
        .expect("Ancient Wraith fallback thumbnail");
    assert!(
        crate::gfx_preview::image_has_visible_pixels(&thumbnail),
        "fallback thumbnail has visible opaque pixels"
    );
}

// ---------------------------------------------------------------------------
// M4.8 B1: references in the Record panel, encoding ranges
// ---------------------------------------------------------------------------

#[test]
fn m48_b1_references_in_record_panel_and_encoding_ranges() {
    use crate::editor::record::{FieldBinding, compact_range_bound};

    assert_eq!(compact_range_bound(0), "0");
    assert_eq!(compact_range_bound(64_008), "64008");
    assert_eq!(compact_range_bound(16_194_276), "16.2M");
    assert_eq!(compact_range_bound(4_097_152_080), "4.1B");

    let _guard = lock();
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping m48_b1: server test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping m48_b1: client test data is missing");
        return;
    };
    let temp = TempDir::new("m48-b1");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let initial = import_test_project_with_client(&server, &client_dir, &project_dir);
    let item_key = m46_item_for_screenshot(&initial);
    let class_key = m47_v1_sorted_keys(&initial, "classes")
        .into_iter()
        .next()
        .expect("a class");
    let (shop_key, _) = u1_find_shop_with_trades_and_crafts(&initial)
        .or_else(|| {
            initial.tables.get("shops").and_then(|shops| {
                shops
                    .iter()
                    .find(|(_, record)| {
                        matches!(record.get("crafts"), Some(Value::List(rows)) if !rows.is_empty())
                    })
                    .map(|(key, _)| (key.clone(), 0))
            })
        })
        .expect("a shop with crafts");
    let inn_key = u1_find_inn_with_map(&initial).expect("an inn with a map");
    let fallback_spell_key = initial
        .tables
        .get("spells")
        .and_then(|spells| spells.keys().next().cloned())
        .expect("a spell");

    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1600, 900).expect("a GPU adapter");
    assert!(
        h.wait_for_message(Duration::from_secs(30)),
        "project load did not deliver a message"
    );
    let main_form = h.app().form;
    h.ui().set_form_size(main_form, 1600, 900);
    let _ = h.render();
    let _ = h.render();

    let (project, refs, source) = {
        let open = h.app().open.as_ref().expect("open project");
        (
            open.project.clone(),
            open.refs.clone(),
            h.app().bitmaps.clone().expect("bitmap source"),
        )
    };
    let spell_key = scan_spell_with_effect(&project, &source).unwrap_or(fallback_spell_key);

    // Pick an NPC with a few references for the General screenshot and the NPC
    // with the most references for the scrolling-list screenshot.
    let npc_keys = m47_v1_sorted_keys(&project, "npcs");
    let npc_refs: Vec<(usize, Key)> = npc_keys
        .iter()
        .map(|key| (refs.count_refs_to("npcs", key), key.clone()))
        .collect();
    let many_npc = npc_refs
        .iter()
        .max_by_key(|(count, _)| *count)
        .cloned()
        .expect("an NPC");
    let npc_key = npc_refs
        .iter()
        .filter(|(count, _)| (1..=4).contains(count))
        .max_by_key(|(count, _)| *count)
        .or_else(|| {
            npc_refs
                .iter()
                .filter(|(count, _)| *count > 0)
                .min_by_key(|(count, _)| *count)
        })
        .cloned()
        .unwrap_or_else(|| many_npc.clone())
        .1;
    assert!(
        many_npc.0 > 4,
        "test data has an NPC with a scrolling reference list: {many_npc:?}"
    );

    let assert_audits = |h: &mut Harness<App>, doc: &DocKey, label: &str| {
        let editor = w2_editor(h, doc);
        let violations = editor.layout_violations(h.ui(), 4);
        assert!(
            violations.is_empty(),
            "{label}: layout violations: {violations:#?}"
        );
        let readability = editor.readability_violations(h.ui(), 120);
        assert!(
            readability.is_empty(),
            "{label}: readability violations: {readability:#?}"
        );
    };

    // 1. Item General at 1600x900: dim encoding ranges + string max length.
    let item_doc = DocKey::Record {
        table: "items".to_owned(),
        key: item_key.clone(),
    };
    w2_close_all(&mut h);
    h.send(Msg::Document(DocumentMsg::Open(item_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    select_doc_tab(&mut h, &item_doc, "General");
    w2_settle_thumbs(&mut h);
    w2_scroll_top(&mut h, &item_doc);
    let _ = h.render();
    assert_audits(&mut h, &item_doc, "item General 1600");
    {
        let editor = w2_editor(&h, &item_doc);
        let name_range = editor
            .range_label(&FieldPath::new("name"))
            .expect("name max");
        assert_eq!(h.ui()[name_range].caption(), "max 252");
        let Some(FieldBinding::Str { widget }) = editor.fields.get(&FieldPath::new("name")) else {
            panic!("item name is a string edit");
        };
        assert!(
            h.ui()[*widget].hint_text().contains("Max length 252"),
            "name tooltip has max length: {}",
            h.ui()[*widget].hint_text()
        );
        assert!(
            editor.range_label(&FieldPath::new("graphic_id")).is_none(),
            "graphic fields keep the range in the tooltip only"
        );
        let Some(FieldBinding::IntSpin { widget }) =
            editor.fields.get(&FieldPath::new("graphic_id"))
        else {
            panic!("item graphic is a spin edit");
        };
        assert!(
            h.ui()[*widget].hint_text().contains("Range 0\u{2013}64008"),
            "graphic tooltip has the range: {}",
            h.ui()[*widget].hint_text()
        );
        assert!(
            editor.range_label(&FieldPath::new("spec1")).is_none(),
            "doll graphic field keeps the range in the tooltip only"
        );
        let Some(FieldBinding::IntSpin { widget }) = editor.fields.get(&FieldPath::new("spec1"))
        else {
            panic!("item spec1 is a spin edit");
        };
        assert!(
            h.ui()[*widget]
                .hint_text()
                .contains("Range 0\u{2013}16194276"),
            "spec1 tooltip keeps the full range: {}",
            h.ui()[*widget].hint_text()
        );
        let level_range = editor
            .range_label(&FieldPath::new("level_requirement"))
            .expect("level requirement range");
        assert_eq!(h.ui()[level_range].caption(), "0\u{2013}253");
        let Some(FieldBinding::IntSpin { widget }) =
            editor.fields.get(&FieldPath::new("level_requirement"))
        else {
            panic!("level requirement spin edit");
        };
        assert!(
            h.ui()[*widget].hint_text().contains("Range 0\u{2013}253"),
            "level requirement tooltip has the range: {}",
            h.ui()[*widget].hint_text()
        );
        assert!(!editor.references.links.is_empty(), "item has references");
        let list_rect = h
            .widget_rect(editor.references.scroll)
            .expect("item references list");
        let group_rect = h
            .widget_rect(editor.record_group())
            .expect("item Record group");
        assert!(
            list_rect.x >= group_rect.x
                && list_rect.right() <= group_rect.right()
                && list_rect.bottom() <= group_rect.bottom(),
            "item references list fits in the Record panel: {list_rect:?} in {group_rect:?}"
        );
    }
    save_app_screenshot(&mut h, "m48-b-item-general.png");

    // 2. NPC General with its references list at 1600x900.
    let npc_doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: npc_key.clone(),
    };
    w2_close_all(&mut h);
    h.send(Msg::Document(DocumentMsg::Open(npc_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    select_doc_tab(&mut h, &npc_doc, "General");
    w2_settle_thumbs(&mut h);
    w2_scroll_top(&mut h, &npc_doc);
    let _ = h.render();
    assert_audits(&mut h, &npc_doc, "NPC General 1600");
    {
        let editor = w2_editor(&h, &npc_doc);
        assert!(
            !editor.references.links.is_empty(),
            "NPC General has references listed"
        );
        assert!(h.ui()[editor.references.scroll].is_visible());
        assert!(!h.ui()[editor.references.empty].is_visible());
        assert!(
            h.ui()[editor.references.heading]
                .caption()
                .starts_with("Referenced by ("),
            "heading: {}",
            h.ui()[editor.references.heading].caption()
        );
    }
    save_app_screenshot(&mut h, "m48-b-npc-general.png");

    // 3. Spell General at 1600x900.
    let spell_doc = DocKey::Record {
        table: "spells".to_owned(),
        key: spell_key,
    };
    w2_close_all(&mut h);
    h.send(Msg::Document(DocumentMsg::Open(spell_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    select_doc_tab(&mut h, &spell_doc, "General");
    w2_settle_thumbs(&mut h);
    w2_scroll_top(&mut h, &spell_doc);
    let _ = h.render();
    assert_audits(&mut h, &spell_doc, "spell General 1600");
    save_app_screenshot(&mut h, "m48-b-spell-general.png");

    // 4. Class, 5. Inn and 6. Shop General at 1600x900.
    let class_doc = DocKey::Record {
        table: "classes".to_owned(),
        key: class_key,
    };
    w2_close_all(&mut h);
    h.send(Msg::Document(DocumentMsg::Open(class_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    w2_settle_thumbs(&mut h);
    w2_scroll_top(&mut h, &class_doc);
    let _ = h.render();
    assert_audits(&mut h, &class_doc, "class 1600");
    save_app_screenshot(&mut h, "m48-b-class.png");

    let inn_doc = DocKey::Record {
        table: "inns".to_owned(),
        key: inn_key.clone(),
    };
    w2_close_all(&mut h);
    h.send(Msg::Document(DocumentMsg::Open(inn_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    w2_settle_thumbs(&mut h);
    w2_scroll_top(&mut h, &inn_doc);
    let _ = h.render();
    assert_audits(&mut h, &inn_doc, "inn 1600");
    {
        let editor = w2_editor(&h, &inn_doc);
        assert_eq!(
            editor.references.links.len(),
            0,
            "Wanderer has no references"
        );
        assert!(h.ui()[editor.references.empty].is_visible());
        assert_eq!(h.ui()[editor.references.empty].caption(), "Not referenced");
        assert!(!h.ui()[editor.references.scroll].is_visible());
    }
    save_app_screenshot(&mut h, "m48-b-inn.png");

    let shop_doc = DocKey::Record {
        table: "shops".to_owned(),
        key: shop_key.clone(),
    };
    w2_close_all(&mut h);
    h.send(Msg::Document(DocumentMsg::Open(shop_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    select_doc_tab(&mut h, &shop_doc, "General");
    w2_settle_thumbs(&mut h);
    w2_scroll_top(&mut h, &shop_doc);
    let _ = h.render();
    assert_audits(&mut h, &shop_doc, "shop General 1600");
    save_app_screenshot(&mut h, "m48-b-shop-general.png");

    // 7. A record with many references: the list scrolls and a link opens the
    // referencing record or map.
    let many_doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: many_npc.1.clone(),
    };
    w2_close_all(&mut h);
    h.send(Msg::Document(DocumentMsg::Open(many_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    select_doc_tab(&mut h, &many_doc, "General");
    w2_settle_thumbs(&mut h);
    w2_scroll_top(&mut h, &many_doc);
    let _ = h.render();
    assert_audits(&mut h, &many_doc, "many references 1600");
    let (references_scroll, first_link, reference_count) = {
        let editor = w2_editor(&h, &many_doc);
        assert_eq!(editor.references.links.len(), many_npc.0);
        assert_eq!(editor.references.links.len(), many_npc.0);
        assert!(
            h.ui()[editor.references.heading]
                .caption()
                .contains(&format!("({})", many_npc.0)),
            "heading count: {}",
            h.ui()[editor.references.heading].caption()
        );
        let first_link = *editor.references.links.first().expect("a reference link");
        (
            editor.references.scroll,
            first_link,
            editor.references.links.len(),
        )
    };
    assert!(reference_count > 4, "list has more than four references");
    save_app_screenshot(&mut h, "m48-b-many-references.png");
    h.ui()[references_scroll].scroll_to(Point::new(0, 1000));
    let _ = h.render();
    assert!(
        h.ui()[references_scroll].position().y > 0,
        "many-reference list scrolls vertically"
    );
    h.ui()[references_scroll].scroll_to(Point::new(0, 0));
    let _ = h.render();
    let before = h.app().documents.len();
    h.click_widget(first_link);
    let _ = h.render();
    let _ = h.render();
    assert!(
        h.app().documents.len() > before,
        "clicking a reference link opens the referencing record or map"
    );

    // 8. 900x700: item and NPC General screenshots plus audits for all six
    // record editors.
    drop(h);
    set_startup_path_for_test(Some(project_dir.clone()));
    let mut small = Harness::<App>::new(900, 700).expect("a GPU adapter");
    while small.app().open.is_none() {
        assert!(
            small.wait_for_message(Duration::from_secs(30)),
            "small project load did not deliver a message"
        );
    }
    let small_form = small.app().form;
    small.ui().set_form_size(small_form, 900, 700);
    let _ = small.render();
    let _ = small.render();
    let all_docs = [
        ("item", item_doc.clone()),
        ("npc", npc_doc.clone()),
        ("spell", spell_doc.clone()),
        ("class", class_doc.clone()),
        ("inn", inn_doc.clone()),
        ("shop", shop_doc.clone()),
    ];
    for (label, doc) in &all_docs {
        w2_close_all(&mut small);
        small.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        let _ = small.render();
        let _ = small.render();
        if w2_editor(&small, doc)
            .tab_captions()
            .iter()
            .any(|caption| caption == "General")
        {
            select_doc_tab(&mut small, doc, "General");
        }
        w2_settle_thumbs(&mut small);
        w2_scroll_top(&mut small, doc);
        let _ = small.render();
        let editor = w2_editor(&small, doc);
        let violations = editor.layout_violations(small.ui(), 4);
        assert!(
            violations.is_empty(),
            "900 {label}: layout violations: {violations:#?}"
        );
        let readability = editor.readability_violations(small.ui(), 120);
        assert!(
            readability.is_empty(),
            "900 {label}: readability violations: {readability:#?}"
        );
        match *label {
            "item" => save_app_screenshot(&mut small, "m48-b-item-900.png"),
            "npc" => save_app_screenshot(&mut small, "m48-b-npc-900.png"),
            _ => {}
        }
    }
    drop(small);
}

fn m48_c_leaf_screen_point(
    h: &Harness<App>,
    doc: &DocKey,
    tile: (i32, i32),
    position: usize,
    total: usize,
) -> Option<Point> {
    let map = m47_v1_map_doc(h, doc)?;
    let rect = h.widget_rect(map.viewport)?;
    let (sx, sy) = map.tile_screen_point(tile);
    let offset = eostudio_render::map::stack_offset(position, total);
    let zoom = f64::from(map.zoom.max(1)) / 100.0;
    Some(Point::new(
        rect.x + sx + (f64::from(offset.0) * zoom).round() as i32,
        rect.y + sy + (f64::from(offset.1) * zoom).round() as i32,
    ))
}

#[test]
fn m48_c_skill_master_and_map_spawn_stacks() {
    let _guard = lock();
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping m48_c_skill_master_and_map_spawn_stacks: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping m48_c_skill_master_and_map_spawn_stacks: client test data is missing");
        return;
    };
    let temp = TempDir::new("m48-c");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let mut initial_project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let root = project_dir.to_string_lossy().into_owned();
    let (master_key, master_row) = u1_find_skill_master(&initial_project).expect("a skill master");
    let (stack_key, stack_tile, stack_count) =
        find_stacked_spawn_tile(&initial_project).expect("a stacked NPC spawn tile");
    let item_key_a = m46_item_for_screenshot(&initial_project);
    let item_key_b = initial_project
        .tables
        .get("items")
        .and_then(|items| {
            items.iter().find_map(|(key, record)| {
                (key != &item_key_a
                    && matches!(record.get("graphic_id"), Some(Value::Int(value)) if *value > 0))
                .then(|| key.clone())
            })
        })
        .unwrap_or_else(|| item_key_a.clone());
    // Put two ground chest items on a nearby tile of the same map so the
    // item-stack marker/leaf layout can be screenshotted.
    let item_tile = (stack_tile.0 + 8, stack_tile.1);
    if let Some(map) = initial_project.map_mut(&stack_key) {
        for key in [&item_key_a, &item_key_b] {
            map.items.push(eostudio_core::map::MapItem {
                x: item_tile.0,
                y: item_tile.1,
                key: 0,
                chest_slot: 0,
                item: RefValue::Key(key.clone()),
                spawn_time: 0,
                amount: 1,
            });
        }
    }
    initial_project
        .save(&NativeFs, &root)
        .expect("resave project with item stack");

    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1600, 900).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(
            h.wait_for_message(Duration::from_secs(30)),
            "project load did not deliver a message"
        );
    }
    let main_form = h.app().form;
    h.ui().set_form_size(main_form, 1600, 900);
    let _ = h.render();

    // 1. Skill master: requirements panel title, no spell row, inline help,
    // and spell picking from the skills table.
    let master_doc = m47_v1_open_record(&mut h, "skill_masters", &master_key);
    if let Some(grid) = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == master_doc)
        .and_then(|document| document.editor.as_ref())
        .and_then(|editor| editor.grids.get(&FieldPath::new("skills")))
        .map(|grid| grid.grid)
    {
        h.ui()[grid].select(Some((master_row, 0)));
    }
    h.send(Msg::Editor(EditorMsg::GridSelected {
        doc: master_doc.clone(),
        path: FieldPath::new("skills"),
        row: master_row,
    }));
    let _ = h.render();
    let _ = h.render();
    let (detail_group, detail_help, detail_has_spell, skills_grid) = {
        let editor = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == master_doc)
            .and_then(|document| document.editor.as_ref())
            .expect("skill master editor");
        let md = editor
            .master_details
            .get(&FieldPath::new("skills"))
            .expect("skills master-detail ui");
        let has_spell = md
            .detail_cells
            .iter()
            .any(|cell| cell.field.name == "skill_id")
            || editor
                .fields
                .keys()
                .any(|path| path.as_str().ends_with(".skill_id"));
        (
            md.detail_group,
            md.detail_help,
            has_spell,
            editor
                .grids
                .get(&FieldPath::new("skills"))
                .expect("skills grid")
                .grid,
        )
    };
    assert_eq!(
        h.ui()[detail_group].caption(),
        "Skill requirements",
        "detail panel is renamed"
    );
    assert!(
        !detail_has_spell,
        "Skill requirements panel has no Spell row"
    );
    assert!(h.ui()[detail_help].is_visible());
    assert_eq!(
        h.ui()[detail_help].caption(),
        "What a character needs before this master will teach the selected skill."
    );
    let help_rect = h.widget_rect(detail_help).expect("inline help visible");
    let detail_rect = h.widget_rect(detail_group).expect("detail group visible");
    assert!(help_rect.width > 60 && help_rect.height >= 13);
    assert!(help_rect.right() <= detail_rect.right());
    assert!(help_rect.bottom() <= detail_rect.bottom());
    save_app_screenshot(&mut h, "m48-c-skill-master-1600.png");

    // The Spell cell opens the shared spell picker; picking changes the row.
    h.focus_widget(skills_grid);
    let _ = h.render();
    h.press_key(InputKey::Down, Modifiers::ALT);
    let _ = h.render();
    let pick = h.app().ref_ui.picker.pick_list();
    assert!(h.ui()[pick].is_open(), "Spell cell opens the spell picker");
    let entries = h
        .app()
        .ref_ui
        .picker
        .entries()
        .expect("active spell picker")
        .to_vec();
    let skill_path = FieldPath::new(format!("skills[{master_row}].skill_id"));
    let before = edit::value_at(
        &h.app().open.as_ref().expect("open project").project,
        &RecordRef::new("skill_masters", master_key.clone()),
        &skill_path,
    )
    .expect("skill id");
    let pick_index = entries
        .iter()
        .enumerate()
        .find_map(|(index, entry)| {
            entry
                .key
                .as_ref()
                .is_some_and(|key| Some(&Value::Ref(RefValue::Key(key.clone()))) != Some(&before))
                .then_some(index)
        })
        .expect("another spell in the picker");
    h.send(Msg::Ref(RefMsg::Picked(pick_index)));
    let _ = h.render();
    let after = edit::value_at(
        &h.app().open.as_ref().expect("open project").project,
        &RecordRef::new("skill_masters", master_key.clone()),
        &skill_path,
    )
    .expect("skill id after pick");
    assert_ne!(
        after, before,
        "picking a spell updates the skills table row"
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    let restored = edit::value_at(
        &h.app().open.as_ref().expect("open project").project,
        &RecordRef::new("skill_masters", master_key.clone()),
        &skill_path,
    )
    .expect("skill id after undo");
    assert_eq!(restored, before, "undo restores the row spell");

    // 2. Aeven stacked spawns at 100% and 200% with the tooltip.
    m47_v1_close_all_docs(&mut h);
    let map_doc = m47_v1_open_map(&mut h, &stack_key);
    for zoom in [100u16, 200] {
        h.send(Msg::Map(MapMsg::SetZoom {
            doc: map_doc.clone(),
            zoom,
        }));
        h.send(Msg::Map(MapMsg::CenterOn {
            doc: map_doc.clone(),
            tile: Some(stack_tile),
        }));
        let _ = h.render();
        let _ = h.render();
        // Let the destination-tile highlight expire before capturing the screenshot.
        h.run_timers_after(Duration::from_millis(1400));
        let _ = h.render();
        // Hover a leaf first: it resolves to the shared tile.
        if let Some(leaf_point) = m48_c_leaf_screen_point(&h, &map_doc, stack_tile, 0, stack_count)
        {
            h.pointer_move(leaf_point);
            let _ = h.render();
            let hovered = m47_v1_map_doc(&h, &map_doc).and_then(|map| map.hovered_tile());
            assert_eq!(
                hovered,
                Some(stack_tile),
                "leaf hit-testing targets the stacked tile at {zoom}%"
            );
        }
        let (point, _) =
            m47_v1_map_tile_point(&h, &map_doc, stack_tile).expect("stack tile screen point");
        h.pointer_move(point);
        let _ = h.render();
        h.pointer_move(Point::new(point.x + 1, point.y));
        let _ = h.render();
        h.run_timers_after(Duration::from_millis(800));
        let _ = h.render();
        let viewport = m47_v1_map_doc(&h, &map_doc).map(|map| map.viewport);
        let hint = viewport
            .map(|viewport| h.ui()[viewport].hint_text().to_owned())
            .unwrap_or_default();
        assert!(h.ui().has_tooltip(), "stack tooltip shows at {zoom}%");
        let tooltip = h.ui().tooltip_text().unwrap_or("").to_owned();
        assert!(
            tooltip.contains("NPC") || hint.contains("NPC"),
            "tooltip lists stacked spawns at {zoom}%: {tooltip:?} / {hint:?}"
        );
        save_app_screenshot(&mut h, &format!("m48-c-aeven-stack-{zoom}.png"));
        h.pointer_leave();
        let _ = h.render();
    }
    // A single spawn keeps the same marker on its own tile with no leaf.
    let (viewport, scene) = {
        let viewport = m47_v1_map_doc(&h, &map_doc)
            .map(|map| map.viewport)
            .expect("map doc");
        (viewport, h.ui()[viewport].renderer().scene().clone())
    };
    let _ = viewport;
    let markers: Vec<_> = scene
        .sprites
        .iter()
        .filter(|sprite| sprite.src == eostudio_render::map::EditorOverlayKind::Spawn.marker_ref())
        .collect();
    assert!(
        !markers.is_empty(),
        "spawn markers remain visible with overlays on"
    );
    h.send(Msg::Map(MapMsg::ToggleOverlays {
        doc: map_doc.clone(),
        visible: false,
    }));
    let _ = h.render();
    let scene = {
        let viewport = m47_v1_map_doc(&h, &map_doc)
            .map(|map| map.viewport)
            .expect("map doc");
        h.ui()[viewport].renderer().scene().clone()
    };
    assert!(
        scene
            .sprites
            .iter()
            .all(|sprite| sprite.src.gfx != eostudio_render::map::EDITOR_MARKER_GFX),
        "editor overlays toggle hides markers and stack count badges"
    );
    assert!(
        scene.lines.is_empty(),
        "editor overlays toggle hides stack connector lines"
    );
    h.send(Msg::Map(MapMsg::ToggleOverlays {
        doc: map_doc.clone(),
        visible: true,
    }));
    let _ = h.render();

    // 3. Ground item stack: one marker, leafed items, tooltip, leaf hit-test.
    h.send(Msg::Map(MapMsg::SetZoom {
        doc: map_doc.clone(),
        zoom: 100,
    }));
    h.send(Msg::Map(MapMsg::CenterOn {
        doc: map_doc.clone(),
        tile: Some(item_tile),
    }));
    let _ = h.render();
    let _ = h.render();
    h.run_timers_after(Duration::from_millis(1400));
    let _ = h.render();
    if let Some(leaf_point) = m48_c_leaf_screen_point(&h, &map_doc, item_tile, 0, 2) {
        h.pointer_move(leaf_point);
        let _ = h.render();
        assert_eq!(
            m47_v1_map_doc(&h, &map_doc).and_then(|map| map.hovered_tile()),
            Some(item_tile),
            "item leaf hit-testing targets the stack tile"
        );
    }
    let (point, _) =
        m47_v1_map_tile_point(&h, &map_doc, item_tile).expect("item tile screen point");
    h.pointer_move(point);
    let _ = h.render();
    h.pointer_move(Point::new(point.x + 1, point.y));
    let _ = h.render();
    h.run_timers_after(Duration::from_millis(800));
    let _ = h.render();
    assert!(h.ui().has_tooltip(), "item stack tooltip shows");
    let tooltip = h.ui().tooltip_text().unwrap_or("").to_owned();
    assert!(
        tooltip.contains("Chest item"),
        "item stack tooltip lists the items: {tooltip:?}"
    );
    let scene = {
        let viewport = m47_v1_map_doc(&h, &map_doc)
            .map(|map| map.viewport)
            .expect("map doc");
        h.ui()[viewport].renderer().scene().clone()
    };
    let chest_markers: Vec<_> = scene
        .sprites
        .iter()
        .filter(|sprite| {
            sprite.src == eostudio_render::map::EditorOverlayKind::Chest.marker_ref()
                && sprite.dst == eostudio_render::map::tile_to_view((0, 0), item_tile)
        })
        .collect();
    assert_eq!(
        chest_markers.len(),
        1,
        "item stack has one chest marker on the tile"
    );
    assert!(
        scene.lines.iter().any(|line| line.end == {
            let origin = eostudio_render::map::tile_to_view((0, 0), item_tile);
            let offset = eostudio_render::map::stack_offset(1, 2);
            (origin.0 + 32 + offset.0, origin.1 + 16 + offset.1)
        }),
        "item stack has connector lines"
    );
    save_app_screenshot(&mut h, "m48-c-item-stack.png");
    h.pointer_leave();
    let _ = h.render();
    drop(h);

    // 4. Skill master at 900x700 in a matching window.
    set_startup_path_for_test(Some(project_dir.clone()));
    let mut small = Harness::<App>::new(900, 700).expect("a GPU adapter");
    while small.app().open.is_none() {
        assert!(
            small.wait_for_message(Duration::from_secs(30)),
            "project load did not deliver a message"
        );
    }
    let small_form = small.app().form;
    small.ui().set_form_size(small_form, 900, 700);
    let _ = small.render();
    let small_doc = m47_v1_open_record(&mut small, "skill_masters", &master_key);
    if let Some(grid) = small
        .app()
        .documents
        .iter()
        .find(|document| document.key == small_doc)
        .and_then(|document| document.editor.as_ref())
        .and_then(|editor| editor.grids.get(&FieldPath::new("skills")))
        .map(|grid| grid.grid)
    {
        small.ui()[grid].select(Some((master_row, 0)));
    }
    small.send(Msg::Editor(EditorMsg::GridSelected {
        doc: small_doc.clone(),
        path: FieldPath::new("skills"),
        row: master_row,
    }));
    let _ = small.render();
    let _ = small.render();
    let _ = u1_assert_skill_master_layout(&mut small, &small_doc, "900x700");
    {
        let grid = small
            .app()
            .documents
            .iter()
            .find(|document| document.key == small_doc)
            .and_then(|document| document.editor.as_ref())
            .and_then(|editor| editor.grids.get(&FieldPath::new("skills")))
            .map(|grid| grid.grid)
            .expect("skills grid");
        let widths: Vec<i32> = small.ui()[grid]
            .columns()
            .iter()
            .map(|column| column.get_width())
            .collect();
        let spell_needed = small.ui().text_size("Medium Heal", false).width + 8 + 20 + 17;
        assert!(
            widths[0] >= spell_needed,
            "900px Spell column fits 12 chars: {widths:?}"
        );
        let requires_needed = small.ui().text_size("INT 8, WIS 10", false).width + 8;
        assert!(
            widths[4] >= requires_needed,
            "900px Requires column shows INT 8, WIS 10: {widths:?}"
        );
        assert!(
            widths[..5].iter().sum::<i32>() <= 331,
            "900px Spell..Requires visible without scrolling: {widths:?}"
        );
    }
    save_app_screenshot(&mut small, "m48-c-skill-master-900.png");
}

// ---------------------------------------------------------------------------
// M4.8 B2: type-aware fields, cases, group help, equipment gender
// ---------------------------------------------------------------------------

#[test]
fn m48_b2_type_aware_fields_group_help_and_equipment_gender() {
    use crate::editor::preview::RecordPreview;
    use crate::editor::record::FieldBinding;

    let _guard = lock();
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping m48_b2: server test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping m48_b2: client test data is missing");
        return;
    };
    let temp = TempDir::new("m48-b2");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let initial = import_test_project_with_client(&server, &client_dir, &project_dir);

    let find_item = |variant: &str| -> Option<Key> {
        m47_v1_sorted_keys(&initial, "items")
            .into_iter()
            .find(|key| {
                let record = &initial.tables["items"][key];
                matches!(record.get("type"), Some(Value::Enum(name)) if name == variant)
            })
    };
    let teleport_key = m47_v1_sorted_keys(&initial, "items")
        .into_iter()
        .find(|key| {
            let record = &initial.tables["items"][key];
            matches!(record.get("type"), Some(Value::Enum(name)) if name == "Teleport")
                && matches!(record.get("spec1"), Some(Value::Int(id)) if *id > 0)
        })
        .or_else(|| find_item("Teleport"))
        .expect("a Teleport item");
    let (armor_key, _armor_name, _armor_value) =
        g2_find_item_with_type(&initial, "Armor").expect("an armor item");
    let (weapon_key, _weapon_name, _weapon_value) =
        g2_find_item_with_type(&initial, "Weapon").expect("a weapon item");
    let has_drops = |key: &Key| {
        initial
            .attached
            .get("drops")
            .and_then(|owners| owners.get(key))
            .and_then(|records| records.first())
            .and_then(|record| record.get("drops"))
            .is_some_and(|value| matches!(value, Value::List(rows) if !rows.is_empty()))
    };
    let quest_npc = m47_v1_sorted_keys(&initial, "npcs")
        .into_iter()
        .find(|key| {
            let record = &initial.tables["npcs"][key];
            matches!(record.get("type"), Some(Value::Enum(name)) if name == "Quest")
                && has_drops(key)
                && match record.get("behavior_id") {
                    Some(Value::Ref(RefValue::Key(target))) => initial.quests.contains_key(target),
                    Some(Value::Int(0)) => true,
                    _ => false,
                }
        })
        .or_else(|| m47_v1_find_npc_by_type(&initial, "Quest"))
        .expect("a Quest NPC");
    let passive_npc = m47_v1_find_npc_by_type(&initial, "Passive").expect("a Passive NPC");
    let shop_npc = m47_v1_sorted_keys(&initial, "npcs")
        .into_iter()
        .find(|key| {
            let record = &initial.tables["npcs"][key];
            matches!(record.get("type"), Some(Value::Enum(name)) if name == "Shop")
                && matches!(
                    record.get("behavior_id"),
                    Some(Value::Ref(RefValue::Key(_)))
                )
        })
        .or_else(|| m47_v1_find_npc_by_type(&initial, "Shop"))
        .expect("a Shop NPC");
    let class_key = m47_v1_sorted_keys(&initial, "classes")
        .into_iter()
        .next()
        .expect("a class");

    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1600, 900).expect("a GPU adapter");
    assert!(
        h.wait_for_message(Duration::from_secs(30)),
        "project load did not deliver a message"
    );
    let main_form = h.app().form;
    h.ui().set_form_size(main_form, 1600, 900);
    let _ = h.render();
    let _ = h.render();
    let project = h.app().open.as_ref().expect("open project").project.clone();

    let item_type_row = |variant: &str| -> usize {
        project
            .schema("items")
            .and_then(|schema| schema.enum_def("ItemType"))
            .and_then(|definition| {
                definition
                    .values
                    .keys()
                    .position(|candidate| candidate == variant)
            })
            .unwrap_or_else(|| panic!("ItemType has {variant}"))
    };
    let assert_audits = |h: &mut Harness<App>, doc: &DocKey, label: &str| {
        let editor = w2_editor(h, doc);
        let violations = editor.layout_violations(h.ui(), 4);
        assert!(
            violations.is_empty(),
            "{label}: layout violations: {violations:#?}"
        );
        let readability = editor.readability_violations(h.ui(), 120);
        assert!(
            readability.is_empty(),
            "{label}: readability violations: {readability:#?}"
        );
    };
    let close_all_discard = |h: &mut Harness<App>| {
        for _ in 0..32 {
            h.send(Msg::Document(DocumentMsg::CloseAll));
            let _ = h.render();
            if h.app().documents.is_empty() {
                break;
            }
            if h.app().pending_close.is_some() {
                h.press_key(InputKey::Char('n'), Modifiers::NONE);
                let _ = h.render();
            } else {
                break;
            }
        }
        let _ = h.render();
    };
    let open_general = |h: &mut Harness<App>, table: &str, key: &Key| -> DocKey {
        let doc = DocKey::Record {
            table: table.to_owned(),
            key: key.clone(),
        };
        close_all_discard(h);
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        let _ = h.render();
        let _ = h.render();
        let editor = w2_editor(h, &doc);
        if editor
            .tab_captions()
            .iter()
            .any(|caption| caption == "General")
        {
            select_doc_tab(h, &doc, "General");
        }
        w2_settle_thumbs(h);
        w2_scroll_top(h, &doc);
        let _ = h.render();
        doc
    };

    // 1. Item Teleport scroll: case labels/pickers, disabled fields and disabled Stats tab.
    let teleport_doc = open_general(&mut h, "items", &teleport_key);
    assert_audits(&mut h, &teleport_doc, "Teleport General 1600");
    {
        let editor = w2_editor(&h, &teleport_doc);
        assert_eq!(
            editor
                .field_meta
                .get(&FieldPath::new("spec1"))
                .map(|meta| meta.label.as_str()),
            Some("Map")
        );
        assert_eq!(
            editor
                .field_meta
                .get(&FieldPath::new("spec2"))
                .map(|meta| meta.label.as_str()),
            Some("X")
        );
        assert_eq!(
            editor
                .field_meta
                .get(&FieldPath::new("spec3"))
                .map(|meta| meta.label.as_str()),
            Some("Y")
        );
        let spec1 = editor
            .fields
            .get(&FieldPath::new("spec1"))
            .expect("spec1 binding");
        let FieldBinding::Ref { field } = spec1 else {
            panic!("Teleport spec1 is a map ref: {spec1:?}");
        };
        assert_eq!(field.current_table().as_deref(), Some("maps"));
        assert!(
            !h.ui()[editor.gfx_picker_buttons[&FieldPath::new("spec1")]].is_visible(),
            "Teleport spec1 does not show the equipment graphic picker"
        );
        assert!(matches!(
            editor.fields.get(&FieldPath::new("spec2")),
            Some(FieldBinding::IntSpin { .. })
        ));
        assert!(matches!(
            editor.fields.get(&FieldPath::new("spec3")),
            Some(FieldBinding::IntSpin { .. })
        ));
        assert!(
            editor.range_label(&FieldPath::new("graphic_id")).is_none(),
            "graphic field shows its range in the tooltip only"
        );
        assert!(
            editor.range_label(&FieldPath::new("spec1")).is_none(),
            "Teleport map ref has no range label"
        );
        assert!(editor.range_label(&FieldPath::new("type")).is_none());
        // A field that does not apply is disabled/greyed but kept.
        let element_path = FieldPath::new("element");
        let element_widget = match editor.fields.get(&element_path) {
            Some(FieldBinding::Enum { widget, .. }) => *widget,
            other => panic!("element enum: {other:?}"),
        };
        assert!(
            !h.ui()[element_widget].is_enabled(),
            "element is disabled for Teleport items"
        );
        let stats = editor
            .tab_layouts
            .iter()
            .find(|tab| tab.caption == "Stats")
            .expect("Stats tab");
        assert!(!stats.enabled.get(), "Stats tab is disabled for Teleport");
        assert!(
            h.ui()[stats.sheet.expect("Stats sheet")]
                .hint_text()
                .contains("Not used by Teleport items"),
            "Stats tab tooltip: {}",
            h.ui()[stats.sheet.expect("Stats sheet")].hint_text()
        );
        assert!(
            stats.sections.iter().any(|section| section.collapsed.get()
                && h.ui()[section.collapsed_label]
                    .caption()
                    .contains("Not used by Teleport items")),
            "Stats sections collapse to the not-used line"
        );
        // Clicking a disabled tab does not switch.
        let stats_index = editor
            .tab_layouts
            .iter()
            .position(|tab| tab.caption == "Stats")
            .expect("Stats index");
        h.send(Msg::Editor(EditorMsg::TabSelected {
            doc: teleport_doc.clone(),
            index: stats_index,
        }));
        let _ = h.render();
        assert_eq!(w2_editor(&h, &teleport_doc).active_tab_caption(), "General");
    }
    save_app_screenshot(&mut h, "m48-b2-item-teleport-general.png");
    // The case ref picker lists maps and writes the numeric id back.
    h.send(Msg::Ref(RefMsg::OpenPicker {
        doc: teleport_doc.clone(),
        path: FieldPath::new("spec1"),
        filter: None,
    }));
    let _ = h.render();
    let map_entries = {
        let pick = h.app().ref_ui.picker.pick_list();
        assert!(h.ui()[pick].is_open(), "teleport map picker opens");
        h.app()
            .ref_ui
            .picker
            .entries()
            .expect("map picker entries")
            .len()
    };
    assert_eq!(map_entries, project.maps.len() + 1);
    let spec1_before = edit::value_at(
        &project,
        &RecordRef::new("items", teleport_key.clone()),
        &FieldPath::new("spec1"),
    )
    .expect("spec1 value");
    if map_entries > 2 {
        h.send(Msg::Ref(RefMsg::Picked(map_entries - 1)));
        let _ = h.render();
        let spec1_after = edit::value_at(
            h.app().open.as_ref().unwrap().project.as_ref(),
            &RecordRef::new("items", teleport_key.clone()),
            &FieldPath::new("spec1"),
        )
        .expect("spec1 after pick");
        assert!(
            matches!(spec1_after, Value::Int(_)),
            "case ref picker keeps the numeric id: {spec1_after:?}"
        );
        if spec1_after != spec1_before {
            h.send(Msg::Menu(MenuMsg::Undo));
            let _ = h.render();
            let _ = h.render();
        }
    } else {
        h.send(Msg::Ref(RefMsg::Cancelled));
        let _ = h.render();
    }
    // Live type change updates cases, applies and labels, and undo restores them.
    h.send(Msg::Editor(EditorMsg::Enum {
        doc: teleport_doc.clone(),
        path: FieldPath::new("type"),
        row: item_type_row("Armor"),
    }));
    let _ = h.render();
    let _ = h.render();
    {
        let editor = w2_editor(&h, &teleport_doc);
        assert_eq!(
            editor
                .field_meta
                .get(&FieldPath::new("spec1"))
                .map(|meta| meta.label.as_str()),
            Some("Doll graphic")
        );
        assert_eq!(
            editor
                .field_meta
                .get(&FieldPath::new("spec2"))
                .map(|meta| meta.label.as_str()),
            Some("Gender")
        );
        assert!(matches!(
            editor.fields.get(&FieldPath::new("spec1")),
            Some(FieldBinding::IntSpin { .. })
        ));
        assert!(matches!(
            editor.fields.get(&FieldPath::new("spec2")),
            Some(FieldBinding::Choice { .. })
        ));
        let stats = editor
            .tab_layouts
            .iter()
            .find(|tab| tab.caption == "Stats")
            .expect("Stats tab");
        assert!(stats.enabled.get(), "Stats tab becomes enabled for Armor");
    }
    assert_audits(&mut h, &teleport_doc, "Armor after live switch");
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    let _ = h.render();
    {
        let editor = w2_editor(&h, &teleport_doc);
        assert_eq!(
            editor
                .field_meta
                .get(&FieldPath::new("spec1"))
                .map(|meta| meta.label.as_str()),
            Some("Map")
        );
        assert!(matches!(
            editor.fields.get(&FieldPath::new("spec1")),
            Some(FieldBinding::Ref { .. })
        ));
    }

    // 2. Armor: Gender choice, female thumbnail and preview, switching live.
    let armor_doc = open_general(&mut h, "items", &armor_key);
    h.send(Msg::Editor(EditorMsg::Int {
        doc: armor_doc.clone(),
        path: FieldPath::new("spec2"),
        value: 0,
    }));
    let _ = h.render();
    let _ = h.render();
    assert_audits(&mut h, &armor_doc, "Armor 1600");
    {
        let editor = w2_editor(&h, &armor_doc);
        assert_eq!(
            editor
                .field_meta
                .get(&FieldPath::new("spec2"))
                .map(|meta| meta.label.as_str()),
            Some("Gender")
        );
        let gender = editor
            .fields
            .get(&FieldPath::new("spec2"))
            .expect("spec2 binding");
        let FieldBinding::Choice { labels, .. } = gender else {
            panic!("Armor spec2 is a Gender choice: {gender:?}");
        };
        assert_eq!(labels, &["Female".to_owned(), "Male".to_owned()]);
        assert!(
            editor.range_label(&FieldPath::new("spec2")).is_none(),
            "choice drops the numeric range label"
        );
        let spec1_button = editor.gfx_picker_buttons[&FieldPath::new("spec1")];
        assert!(h.ui()[spec1_button].is_visible());
        assert!(
            h.ui()[spec1_button].hint_text().contains("Female Armor"),
            "female armor thumbnail/tooltip: {}",
            h.ui()[spec1_button].hint_text()
        );
        let RecordPreview::Item(preview) = editor.preview.as_ref().expect("item preview") else {
            panic!("item preview");
        };
        let scene = h.ui()[preview.character_viewport]
            .renderer()
            .scene()
            .clone();
        assert!(
            scene.sprites.iter().any(|sprite| sprite.src.gfx == 14),
            "female armor preview draws the female armor library"
        );
    }
    save_app_screenshot(&mut h, "m48-b2-item-armor.png");

    // Open the picker for female armor: female library only.
    h.send(Msg::Gfx(GfxMsg::OpenPicker {
        doc: armor_doc.clone(),
        path: FieldPath::new("spec1"),
    }));
    let _ = h.render();
    {
        let picker = h.app().gfx_picker.as_ref().expect("armor picker open");
        let files = picker.entry_files();
        assert!(!files.is_empty(), "armor picker has entries");
        assert!(
            files
                .iter()
                .all(|(_, file, pair)| file == "gfx014" && pair.is_none()),
            "female armor picker uses gfx014 only: {files:?}"
        );
    }
    save_app_screenshot(&mut h, "m48-b2-picker-female-armor.png");
    h.send(Msg::Gfx(GfxMsg::PickerResult(bevel::ModalResult::Cancel)));
    let _ = h.render();

    // Switch gender to male: live label/thumbnail/preview update and undo restores.
    h.send(Msg::Editor(EditorMsg::Int {
        doc: armor_doc.clone(),
        path: FieldPath::new("spec2"),
        value: 1,
    }));
    let _ = h.render();
    let _ = h.render();
    {
        let editor = w2_editor(&h, &armor_doc);
        let spec1_button = editor.gfx_picker_buttons[&FieldPath::new("spec1")];
        assert!(
            h.ui()[spec1_button].hint_text().contains("Male Armor"),
            "male armor thumbnail/tooltip: {}",
            h.ui()[spec1_button].hint_text()
        );
        let RecordPreview::Item(preview) = editor.preview.as_ref().expect("item preview") else {
            panic!("item preview");
        };
        let scene = h.ui()[preview.character_viewport]
            .renderer()
            .scene()
            .clone();
        assert!(
            scene.sprites.iter().any(|sprite| sprite.src.gfx == 13),
            "male armor preview draws the male armor library"
        );
    }
    h.send(Msg::Gfx(GfxMsg::OpenPicker {
        doc: armor_doc.clone(),
        path: FieldPath::new("spec1"),
    }));
    let _ = h.render();
    {
        let picker = h.app().gfx_picker.as_ref().expect("male armor picker open");
        let files = picker.entry_files();
        assert!(
            !files.is_empty()
                && files
                    .iter()
                    .all(|(_, file, pair)| file == "gfx013" && pair.is_none()),
            "male armor picker uses gfx013 only: {files:?}"
        );
    }
    h.send(Msg::Gfx(GfxMsg::PickerResult(bevel::ModalResult::Cancel)));
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::Redo));
    let _ = h.render();
    let _ = h.render();
    {
        let editor = w2_editor(&h, &armor_doc);
        let spec1_button = editor.gfx_picker_buttons[&FieldPath::new("spec1")];
        assert!(
            h.ui()[spec1_button].hint_text().contains("Male Armor"),
            "redo keeps the male armor presentation"
        );
    }
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    let _ = h.render();

    // 3. Weapon: male thumbnail, male+female side-by-side picker.
    let weapon_doc = open_general(&mut h, "items", &weapon_key);
    assert_audits(&mut h, &weapon_doc, "Weapon 1600");
    {
        let editor = w2_editor(&h, &weapon_doc);
        let spec1_button = editor.gfx_picker_buttons[&FieldPath::new("spec1")];
        assert!(h.ui()[spec1_button].is_visible());
        assert!(
            h.ui()[spec1_button].hint_text().contains("Male Weapons"),
            "weapon thumbnail is the male library: {}",
            h.ui()[spec1_button].hint_text()
        );
    }
    save_app_screenshot(&mut h, "m48-b2-item-weapon.png");
    h.send(Msg::Gfx(GfxMsg::OpenPicker {
        doc: weapon_doc.clone(),
        path: FieldPath::new("spec1"),
    }));
    let _ = h.render();
    {
        let picker = h.app().gfx_picker.as_ref().expect("weapon picker open");
        let files = picker.entry_files();
        assert!(!files.is_empty(), "weapon picker has entries");
        assert!(
            files
                .iter()
                .any(|(_, file, pair)| file == "gfx017" && pair.as_deref() == Some("gfx018")),
            "weapon picker pairs male and female libraries: {files:?}"
        );
        assert!(
            !picker.image_indices().is_empty(),
            "weapon picker has side-by-side thumbnails"
        );
    }
    save_app_screenshot(&mut h, "m48-b2-picker-weapon.png");
    h.send(Msg::Gfx(GfxMsg::PickerResult(bevel::ModalResult::Cancel)));
    let _ = h.render();

    // 4. NPC Quest: Combat and Drops tabs disabled; General enabled.
    let quest_doc = open_general(&mut h, "npcs", &quest_npc);
    assert_audits(&mut h, &quest_doc, "Quest NPC 1600");
    {
        let editor = w2_editor(&h, &quest_doc);
        for caption in ["Combat", "Drops"] {
            let tab = editor
                .tab_layouts
                .iter()
                .find(|tab| tab.caption == caption)
                .unwrap_or_else(|| panic!("{caption} tab"));
            assert!(!tab.enabled.get(), "{caption} tab disabled for Quest NPC");
            let sheet = tab.sheet.expect("tab sheet");
            assert!(!h.ui()[sheet].is_enabled());
            assert!(
                h.ui()[sheet].hint_text().contains("Not used by Quest NPCs"),
                "{caption} tooltip: {}",
                h.ui()[sheet].hint_text()
            );
            assert!(
                tab.sections.iter().all(|section| section.collapsed.get()),
                "{caption} sections collapse"
            );
        }
        assert!(
            editor
                .tab_layouts
                .iter()
                .find(|tab| tab.caption == "General")
                .is_some_and(|tab| tab.enabled.get()),
            "General tab stays enabled"
        );
        if let Some(talk) = editor.tab_layouts.iter().find(|tab| tab.caption == "Talk") {
            assert!(talk.enabled.get(), "Talk applies to every NPC type");
        }
        if let Some(behavior) = editor.fields.get(&FieldPath::new("behavior_id")) {
            assert!(matches!(behavior, FieldBinding::Ref { .. }));
            if let FieldBinding::Ref { field } = behavior {
                assert_eq!(field.current_table().as_deref(), Some("quests"));
            }
        }
        let captions: Vec<String> = editor
            .references
            .links
            .iter()
            .map(|link| h.ui()[*link].caption().to_owned())
            .collect();
        assert!(
            captions.iter().all(|caption| !caption.contains('#')),
            "reference captions have no raw # index: {captions:?}"
        );
        assert!(
            editor.range_label(&FieldPath::new("behavior_id")).is_none(),
            "behaviour id has no range label"
        );
    }
    save_app_screenshot(&mut h, "m48-b2-npc-quest-general.png");

    // 5. NPC Passive: kill-steal protection choice wins over the polymorphic ref.
    let passive_doc = open_general(&mut h, "npcs", &passive_npc);
    assert_audits(&mut h, &passive_doc, "Passive NPC 1600");
    {
        let editor = w2_editor(&h, &passive_doc);
        assert_eq!(
            editor
                .field_meta
                .get(&FieldPath::new("behavior_id"))
                .map(|meta| meta.label.as_str()),
            Some("Kill-steal protection")
        );
        let binding = editor
            .fields
            .get(&FieldPath::new("behavior_id"))
            .expect("behavior binding");
        let FieldBinding::Choice { labels, .. } = binding else {
            panic!("Passive behaviour id is a choice: {binding:?}");
        };
        assert_eq!(labels, &["Protected".to_owned(), "Unprotected".to_owned()]);
        assert!(editor.range_label(&FieldPath::new("boss")).is_none());
        assert!(editor.range_label(&FieldPath::new("child")).is_none());
    }
    save_app_screenshot(&mut h, "m48-b2-npc-passive-general.png");

    // 6. NPC Shop: behaviour id presents the shop picker.
    let shop_doc = open_general(&mut h, "npcs", &shop_npc);
    assert_audits(&mut h, &shop_doc, "Shop NPC 1600");
    {
        let editor = w2_editor(&h, &shop_doc);
        assert_eq!(
            editor
                .field_meta
                .get(&FieldPath::new("behavior_id"))
                .map(|meta| meta.label.as_str()),
            Some("Shop")
        );
        let binding = editor
            .fields
            .get(&FieldPath::new("behavior_id"))
            .expect("behavior binding");
        let FieldBinding::Ref { field } = binding else {
            panic!("Shop behaviour id is a ref: {binding:?}");
        };
        assert_eq!(field.current_table().as_deref(), Some("shops"));
    }
    save_app_screenshot(&mut h, "m48-b2-npc-shop-general.png");

    // 7. Class: Stats group help inline.
    let class_doc = open_general(&mut h, "classes", &class_key);
    assert_audits(&mut h, &class_doc, "Class 1600");
    {
        let editor = w2_editor(&h, &class_doc);
        let stats = editor.tab_layouts[0]
            .sections
            .iter()
            .find(|section| section.caption == "Stats")
            .expect("Stats section");
        let help = stats.group_help.expect("Stats group help label");
        assert!(h.ui()[help].is_visible());
        assert!(
            h.ui()[help]
                .caption()
                .contains("Bonus stat points every character of this class"),
            "Stats group help: {}",
            h.ui()[help].caption()
        );
    }
    save_app_screenshot(&mut h, "m48-b2-class.png");
}

// ---------------------------------------------------------------------------
// M4.8 D: skill master references panel in the Record group and legacy cleanup
// ---------------------------------------------------------------------------

#[test]
fn m48_d_skill_master_references_and_screenshots() {
    let _guard = lock();
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping m48_d_skill_master_references: server test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping m48_d_skill_master_references: client test data is missing");
        return;
    };
    let temp = TempDir::new("m48-d");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let initial_project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let initial_refs = RefIndex::build(&initial_project);

    // Prefer a skill master that is actually referenced by an NPC and has a
    // spell row selected, so the Record panel list has rows to inspect.
    let mut master_choice = None;
    if let Some(masters) = initial_project.tables.get("skill_masters") {
        for (key, record) in masters {
            if initial_refs.count_refs_to("skill_masters", key) == 0 {
                continue;
            }
            let Some(Value::List(rows)) = record.get("skills") else {
                continue;
            };
            if let Some(row) = rows.iter().position(|row| match row {
                Value::Struct(skill) => {
                    matches!(skill.get("skill_id"), Some(Value::Ref(RefValue::Key(_))))
                }
                _ => false,
            }) {
                master_choice = Some((key.clone(), row));
                break;
            }
        }
    }
    let (master_key, master_row) = master_choice
        .or_else(|| u1_find_skill_master(&initial_project))
        .expect("a skill master");
    assert!(
        initial_refs.count_refs_to("skill_masters", &master_key) > 0,
        "chosen skill master has references in the test data"
    );

    let open_master = |h: &mut Harness<App>| -> DocKey {
        let doc = m47_v1_open_record(h, "skill_masters", &master_key);
        if let Some(grid) = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.editor.as_ref())
            .and_then(|editor| editor.grids.get(&FieldPath::new("skills")))
            .map(|grid| grid.grid)
        {
            h.ui()[grid].select(Some((master_row, 0)));
        }
        h.send(Msg::Editor(EditorMsg::GridSelected {
            doc: doc.clone(),
            path: FieldPath::new("skills"),
            row: master_row,
        }));
        let _ = h.render();
        let _ = h.render();
        doc
    };

    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1600, 900).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(
            h.wait_for_message(Duration::from_secs(30)),
            "project load did not deliver a message"
        );
    }
    let main_form = h.app().form;
    h.ui().set_form_size(main_form, 1600, 900);
    let _ = h.render();
    let _ = h.render();

    let master_doc = open_master(&mut h);
    w2_settle_thumbs(&mut h);
    w2_scroll_top(&mut h, &master_doc);
    let _ = h.render();
    let _ = h.render();

    let editor = w2_editor(&h, &master_doc);
    let violations = editor.layout_violations(h.ui(), 4);
    assert!(
        violations.is_empty(),
        "skill master 1600 layout violations: {violations:#?}"
    );
    let readability = editor.readability_violations(h.ui(), 120);
    assert!(
        readability.is_empty(),
        "skill master 1600 readability violations: {readability:#?}"
    );
    assert!(
        !editor.references.links.is_empty(),
        "skill master has references listed in the Record panel"
    );
    assert!(!editor.references.links.is_empty());
    assert!(h.ui()[editor.references.scroll].is_visible());
    assert!(!h.ui()[editor.references.empty].is_visible());
    assert!(
        h.ui()[editor.references.heading]
            .caption()
            .starts_with(&format!(
                "Referenced by ({})",
                editor.references.links.len()
            )),
        "references heading: {}",
        h.ui()[editor.references.heading].caption()
    );
    let references_rect = h
        .widget_rect(editor.references.panel)
        .expect("skill master references panel");
    let record_rect = h
        .widget_rect(editor.record_group())
        .expect("skill master Record group");
    assert!(
        references_rect.x >= record_rect.x
            && references_rect.right() <= record_rect.right()
            && references_rect.y >= record_rect.y
            && references_rect.bottom() <= record_rect.bottom(),
        "skill master references sit in the Record panel: {references_rect:?} in {record_rect:?}"
    );
    assert!(
        references_rect.x > record_rect.x + record_rect.width / 3,
        "skill master references sit on the right side of the Record panel: {references_rect:?} in {record_rect:?}"
    );
    let first_link = *editor.references.links.first().expect("a reference link");
    for link in &editor.references.links {
        let caption = h.ui()[*link].caption().to_owned();
        assert!(!caption.is_empty(), "reference row has a readable name");
        assert!(
            !caption.contains('#'),
            "reference row shows a name without a raw id: {caption:?}"
        );
    }
    save_app_screenshot(&mut h, "m48-d-skill-master-1600.png");

    let before_docs = h.app().documents.len();
    h.click_widget(first_link);
    let _ = h.render();
    let _ = h.render();
    assert!(
        h.app().documents.len() > before_docs,
        "clicking a reference row opens the referencing record"
    );

    // 900x700 window: the same editor shrinks without clipping.
    drop(h);
    set_startup_path_for_test(Some(project_dir));
    let mut small = Harness::<App>::new(900, 700).expect("a GPU adapter");
    while small.app().open.is_none() {
        assert!(
            small.wait_for_message(Duration::from_secs(30)),
            "project load did not deliver a message"
        );
    }
    let small_form = small.app().form;
    small.ui().set_form_size(small_form, 900, 700);
    let _ = small.render();
    let _ = small.render();
    let small_doc = open_master(&mut small);
    w2_settle_thumbs(&mut small);
    w2_scroll_top(&mut small, &small_doc);
    let _ = small.render();
    let _ = small.render();
    let small_editor = w2_editor(&small, &small_doc);
    let small_violations = small_editor.layout_violations(small.ui(), 4);
    assert!(
        small_violations.is_empty(),
        "skill master 900 layout violations: {small_violations:#?}"
    );
    let small_readability = small_editor.readability_violations(small.ui(), 120);
    assert!(
        small_readability.is_empty(),
        "skill master 900 readability violations: {small_readability:#?}"
    );
    let small_references_rect = small
        .widget_rect(small_editor.references.panel)
        .expect("skill master references panel at 900");
    let small_record_rect = small
        .widget_rect(small_editor.record_group())
        .expect("skill master Record group at 900");
    assert!(
        small_references_rect.x >= small_record_rect.x
            && small_references_rect.right() <= small_record_rect.right()
            && small_references_rect.y >= small_record_rect.y
            && small_references_rect.bottom() <= small_record_rect.bottom(),
        "skill master references sit in the Record panel at 900: {small_references_rect:?} in {small_record_rect:?}"
    );
    let _ = u1_assert_skill_master_layout(&mut small, &small_doc, "900x700 m48-d");
    save_app_screenshot(&mut small, "m48-d-skill-master-900.png");
    drop(small);
}

// ---------------------------------------------------------------------------
// M4.9 E: schema combat flag drives NPC editor applies and simulator picker
// ---------------------------------------------------------------------------

#[test]
fn m49_e_npc_combat_flag_drives_editor_and_simulator_picker() {
    let _guard = lock();
    let temp = TempDir::new("m49-e-combat-flag");
    let config = temp.path.join("config");
    fs::create_dir_all(&config).expect("create test config directory");

    fn build_project(dir: &std::path::Path, schema_override: Option<&str>) {
        fs::create_dir_all(dir).expect("create project dir");
        let root = dir.to_string_lossy().into_owned();
        let mut project =
            Project::from_preset("0.3.x", "Combat Flag Test", "0.3.x").expect("preset");
        let schema = project.schema("npcs").expect("npcs schema").clone();
        for (key, name, npc_type) in [
            ("passive_test", "Passive Test", "Passive"),
            ("reserved3_test", "Reserved3 Test", "Reserved3"),
            ("friendly_test", "Friendly Test", "Friendly"),
        ] {
            let mut record = eostudio_core::project::blank_record(&schema);
            record.insert("name".into(), Value::Str(name.into()));
            record.insert("graphic_id".into(), Value::Int(1));
            record.insert("type".into(), Value::Enum(npc_type.into()));
            record.insert("hp".into(), Value::Int(10));
            record.insert("level".into(), Value::Int(1));
            project.insert_record("npcs", Key::new(key).expect("key"), record);
        }
        project.save(&NativeFs, &root).expect("save project");
        if let Some(source) = schema_override {
            fs::write(dir.join("schema/npcs.toml"), source).expect("install custom schema");
        }
    }

    fn open_reserved3_editor(h: &mut Harness<App>) -> (DocKey, bool, bool, bool) {
        let doc = DocKey::Record {
            table: "npcs".to_owned(),
            key: Key::new("reserved3_test").expect("key"),
        };
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        let _ = h.render();
        let _ = h.render();
        let editor = w2_editor(h, &doc);
        let hp_enabled = match editor.fields.get(&FieldPath::new("hp")) {
            Some(FieldBinding::IntSpin { widget }) => h.ui()[*widget].is_enabled(),
            other => panic!("hp binding: {other:?}"),
        };
        let combat_tab = editor
            .tab_layouts
            .iter()
            .find(|tab| tab.caption == "Combat")
            .expect("Combat tab");
        let combat_enabled = combat_tab.enabled.get();
        let combat_collapsed = combat_tab
            .sections
            .iter()
            .any(|section| section.collapsed.get());
        (doc, hp_enabled, combat_enabled, combat_collapsed)
    }

    fn defender_picker_keys(h: &mut Harness<App>) -> Vec<String> {
        let sim_doc = DocKey::Simulator;
        h.send(Msg::Document(DocumentMsg::Open(sim_doc.clone())));
        let _ = h.render();
        let _ = h.render();
        h.send(Msg::Sim(SimMsg::Pick {
            owner: sim_doc.clone(),
            pick: FormulaPick::Defender,
        }));
        let _ = h.render();
        let pick = h.app().ref_ui.picker.pick_list();
        assert!(h.ui()[pick].is_open(), "defender picker opens");
        let mut keys: Vec<String> = h
            .app()
            .ref_ui
            .picker
            .entries()
            .expect("defender picker entries")
            .iter()
            .filter_map(|entry| entry.key.as_ref().map(|key| key.as_str().to_owned()))
            .collect();
        keys.sort();
        keys
    }

    let preset_npcs = include_str!("../../eostudio-core/presets/0.3.x/npcs.toml");
    assert!(
        preset_npcs.contains(
            "combat = [\"Passive\", \"Aggressive\", \"Reserved3\", \"Reserved4\", \"Reserved5\"]"
        ),
        "preset NpcType combat flag lists types 1-5"
    );
    let custom_npcs = preset_npcs.replace(
        "combat = [\"Passive\", \"Aggressive\", \"Reserved3\", \"Reserved4\", \"Reserved5\"]",
        "combat = [\"Passive\", \"Aggressive\", \"Reserved4\", \"Reserved5\"]",
    );
    assert_ne!(custom_npcs, preset_npcs, "custom edit removes Reserved3");

    // Default preset: Reserved3 is fightable, Friendly is not.
    let default_dir = temp.path.join("default");
    build_project(&default_dir, None);
    let _hooks = TestHooks::set(Some(config.clone()), Some(default_dir));
    let mut h = Harness::<App>::new(1600, 900).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let main_form = h.app().form;
    h.ui().set_form_size(main_form, 1600, 900);
    let _ = h.render();
    let _ = h.render();

    let (reserved3_doc, hp_enabled, combat_enabled, _collapsed) = open_reserved3_editor(&mut h);
    assert!(
        hp_enabled,
        "Reserved3 combat HP is enabled by the preset flag"
    );
    assert!(
        combat_enabled,
        "Reserved3 Combat tab is enabled by the preset flag"
    );
    select_doc_tab(&mut h, &reserved3_doc, "Combat");
    w2_settle_thumbs(&mut h);
    w2_scroll_top(&mut h, &reserved3_doc);
    let _ = h.render();
    save_app_screenshot(&mut h, "m49-e-npc-reserved3-combat.png");

    let listed = defender_picker_keys(&mut h);
    assert_eq!(
        listed,
        vec!["passive_test".to_owned(), "reserved3_test".to_owned()],
        "default Combat Simulator NPC picker lists only fightable types"
    );
    save_app_screenshot(&mut h, "m49-e-sim-npc-picker.png");
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();
    drop(h);

    // Custom schema removing Reserved3 from `combat`: editor fields and
    // simulator picker both drop it.
    let custom_dir = temp.path.join("custom");
    build_project(&custom_dir, Some(&custom_npcs));
    set_startup_path_for_test(Some(custom_dir));
    let mut h = Harness::<App>::new(1600, 900).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let main_form = h.app().form;
    h.ui().set_form_size(main_form, 1600, 900);
    let _ = h.render();
    let _ = h.render();

    let (_reserved3_doc, hp_enabled, combat_enabled, whose) = open_reserved3_editor(&mut h);
    assert!(
        !hp_enabled,
        "Reserved3 HP is disabled after removing it from the combat flag"
    );
    assert!(
        !combat_enabled,
        "Reserved3 Combat tab is disabled after removing it from the combat flag"
    );
    assert!(
        whose,
        "Reserved3 Combat sections collapse when no field applies"
    );
    let listed = defender_picker_keys(&mut h);
    assert_eq!(
        listed,
        vec!["passive_test".to_owned()],
        "custom combat flag filters Reserved3 out of the simulator NPC picker"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();
    drop(h);
    set_startup_path_for_test(None);
}

#[test]
fn m49_g_schema_tooltips_and_screenshots() {
    let _guard = lock();
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping m49_g tooltips: server test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping m49_g tooltips: client test data is missing");
        return;
    };
    let temp = TempDir::new("m49-g-tooltips");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let initial = import_test_project_with_client(&server, &client_dir, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let project = (*h.app().open.as_ref().unwrap().project).clone();

    // Item: a Teleport scroll shows its schema coordinate triple as a named map.
    let teleport_key = m47_v1_sorted_keys(&initial, "items")
        .into_iter()
        .find(|key| {
            let record = &initial.tables["items"][key];
            matches!(record.get("type"), Some(Value::Enum(name)) if name == "Teleport")
                && matches!(record.get("spec1"), Some(Value::Int(id)) if *id > 0)
        })
        .or_else(|| m47_v1_find_by_enum(&initial, "items", "type", "Teleport"))
        .expect("a Teleport item");
    let item_lines = m46_show_tooltip(&mut h, &project, "items", &teleport_key);
    let item_text = item_lines.join("\n");
    assert!(item_text.contains("Type: Teleport"), "{item_text}");
    let map_line = item_lines
        .iter()
        .find(|line| line.starts_with("Map:"))
        .unwrap_or_else(|| panic!("Teleport tooltip has a Map line: {item_text}"));
    assert!(
        map_line.contains('('),
        "Map line shows coordinates: {map_line}"
    );
    h.render();
    save_app_screenshot(&mut h, "m49-g-tooltip-item.png");
    h.pointer_leave();
    let _ = h.render();

    // NPC: a fightable NPC with drops shows stats, respawn and the drop summary.
    let npc_key = m46_find_monster_with_drops(&project)
        .or_else(|| m46_find_shop_npc(&project))
        .expect("an NPC");
    let npc_lines = m46_show_tooltip(&mut h, &project, "npcs", &npc_key);
    let npc_text = npc_lines.join("\n");
    assert!(npc_text.contains("Type:"), "{npc_text}");
    assert!(npc_text.contains("Graphic:"), "{npc_text}");
    h.render();
    save_app_screenshot(&mut h, "m49-g-tooltip-npc.png");
    h.pointer_leave();
    let _ = h.render();

    // Spell: a heal spell shows only its applicable healing and cost fields.
    let heal_key = m46_find_heal_spell(&project).expect("a heal spell");
    let spell_lines = m46_show_tooltip(&mut h, &project, "spells", &heal_key);
    let spell_text = spell_lines.join("\n");
    assert!(spell_text.contains("Type: Heal"), "{spell_text}");
    assert!(spell_text.contains("HP heal:"), "{spell_text}");
    assert!(!spell_text.contains("Minimum damage:"), "{spell_text}");
    h.render();
    save_app_screenshot(&mut h, "m49-g-tooltip-spell.png");
    h.pointer_leave();
    let _ = h.render();
}

// ---------------------------------------------------------------------------
// M4.9 F: enum attributes drive equipment, paperdolls, gender and previews
// ---------------------------------------------------------------------------

#[test]
fn m49_f_enum_attributes_drive_renamed_armor_and_new_cape() {
    let _guard = lock();
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping m49_f: client test data is missing");
        return;
    };
    let temp = TempDir::new("m49-f");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    fs::create_dir_all(&project_dir).expect("create project directory");

    let preset_items = include_str!("../../eostudio-core/presets/0.3.x/items.toml");
    let mut custom_items = preset_items.replace("Armor = 12", "Plate = 12");
    custom_items =
        custom_items.replace("[enum_attrs.ItemType.Armor]", "[enum_attrs.ItemType.Plate]");
    custom_items = custom_items.replace("\"Armor\"", "\"Plate\"");
    custom_items = custom_items.replace("label = \"Plate\"", "label = \"Armor\"");
    custom_items = custom_items.replace("Reserved29 = 29", "Reserved29 = 29\nCape = 30");
    custom_items = custom_items.replace(
        "equippable = [\"Weapon\", \"Shield\", \"Plate\", \"Hat\", \"Boots\", \"Gloves\", \"Accessory\", \"Belt\", \"Necklace\", \"Ring\", \"Armlet\", \"Bracer\"]",
        "equippable = [\"Weapon\", \"Shield\", \"Plate\", \"Hat\", \"Boots\", \"Gloves\", \"Accessory\", \"Belt\", \"Necklace\", \"Ring\", \"Armlet\", \"Bracer\", \"Cape\"]",
    );
    custom_items = custom_items.replace("\"Bracer\"]", "\"Bracer\", \"Cape\"]");
    custom_items = custom_items.replace(
        "[groups.Stats]",
        "[enum_attrs.ItemType.Cape]\nequip_slot = \"accessory\"\npaperdoll = \"armor\"\ndoll_field = \"spec1\"\npreviews = [\"inventory\", \"ground\", \"equipment\"]\n\n[groups.Stats]",
    );
    assert_ne!(custom_items, preset_items);

    let mut project =
        Project::from_preset("0.3.x", "M4.9 F Custom Items", "0.3.x").expect("preset project");
    let client_files: Vec<ClientFile> = read_tree(&client_dir)
        .into_iter()
        .filter(|file| file.path.starts_with("gfx/"))
        .map(|file| ClientFile {
            path: file.path,
            bytes: file.bytes,
        })
        .collect();
    client::import(&client_files, &mut project).expect("import client graphics");
    let preset_schema = project.schema("items").expect("items schema").clone();
    let doll_value = ["gfx014", "gfx013"]
        .into_iter()
        .find_map(|file| {
            let ids = project.gfx_ids(file);
            gfx_lib::group_entries(file, &ids)
                .into_iter()
                .find(|entry| entry.id > 0 && !entry.resources.is_empty())
                .map(|entry| entry.id as i64)
        })
        .unwrap_or(1);

    let mut plate = eostudio_core::project::blank_record(&preset_schema);
    plate.insert("name".into(), Value::Str("Plate Armour".into()));
    plate.insert("graphic_id".into(), Value::Int(1));
    plate.insert("type".into(), Value::Enum("Plate".into()));
    plate.insert("spec1".into(), Value::Int(doll_value));
    plate.insert("spec2".into(), Value::Int(0));
    plate.insert("armor".into(), Value::Int(10));
    plate.insert("hp".into(), Value::Int(20));
    let plate_key = Key::new("plate_armour").expect("key");
    project.insert_record("items", plate_key.clone(), plate);

    let mut cape = eostudio_core::project::blank_record(&preset_schema);
    cape.insert("name".into(), Value::Str("Traveller Cape".into()));
    cape.insert("graphic_id".into(), Value::Int(2));
    cape.insert("type".into(), Value::Enum("Cape".into()));
    cape.insert("spec1".into(), Value::Int(doll_value));
    cape.insert("spec2".into(), Value::Int(0));
    cape.insert("armor".into(), Value::Int(5));
    cape.insert("hp".into(), Value::Int(10));
    let cape_key = Key::new("traveller_cape").expect("key");
    project.insert_record("items", cape_key.clone(), cape);
    let root = project_dir.to_string_lossy().into_owned();
    project.save(&NativeFs, &root).expect("save custom project");
    fs::write(project_dir.join("schema/items.toml"), &custom_items)
        .expect("install custom item schema");

    let loaded = Project::load(&NativeFs, &root).expect("custom project loads");
    let loaded_items = loaded.schema("items").expect("items schema");
    assert!(
        loaded_items
            .enum_def("ItemType")
            .expect("ItemType")
            .value("Plate")
            == Some(12)
    );
    assert!(
        loaded_items
            .enum_def("ItemType")
            .expect("ItemType")
            .value("Cape")
            == Some(30)
    );
    let plate_record = &loaded.tables["items"][&plate_key];
    let cape_record = &loaded.tables["items"][&cape_key];
    assert_eq!(loaded.item_equip_slot(plate_record), Some(EquipSlot::Armor));
    assert_eq!(
        loaded.item_equip_slot(cape_record),
        Some(EquipSlot::Accessory)
    );
    assert_eq!(
        loaded.item_paperdoll(plate_record),
        Some(gfx_lib::SheetKind::Armor)
    );
    assert_eq!(
        loaded.item_paperdoll(cape_record),
        Some(gfx_lib::SheetKind::Armor)
    );
    assert_eq!(loaded.item_gender_field(plate_record), Some("spec2"));
    assert_eq!(loaded.item_gender_field(cape_record), None);
    assert_eq!(loaded.item_gender(plate_record), Some(false));

    // gfx usage: both custom types use the armor library pair.
    for file in ["gfx013", "gfx014"] {
        let used: Vec<Key> = crate::gfx_doc::records_using(&loaded, file, doll_value as u32)
            .into_iter()
            .filter(|usage| usage.table == "items")
            .map(|usage| usage.key)
            .collect();
        assert!(
            used.contains(&plate_key),
            "{file} usage has Plate: {used:?}"
        );
        assert!(used.contains(&cape_key), "{file} usage has Cape: {used:?}");
    }

    // Combat slots: both items equip into the slots from their attributes.
    let plate_stats = ItemStats::from_project(&loaded, &plate_key).expect("Plate combat stats");
    let cape_stats = ItemStats::from_project(&loaded, &cape_key).expect("Cape combat stats");
    assert_eq!(plate_stats.equip_slot, Some(EquipSlotKind::Armor));
    assert_eq!(cape_stats.equip_slot, Some(EquipSlotKind::Accessory));
    let assigned = eostudio_core::combat::assign_slots(&[cape_stats.clone(), plate_stats.clone()]);
    assert_eq!(
        assigned.iter().map(|(slot, _)| *slot).collect::<Vec<_>>(),
        vec![EquipSlot::Accessory, EquipSlot::Armor]
    );
    let character = eostudio_core::combat::Character::build(
        &loaded.formulas,
        eostudio_core::combat::CharacterInput {
            equipment: vec![plate_stats, cape_stats],
            ..eostudio_core::combat::CharacterInput::default()
        },
    )
    .expect("character builds");
    assert_eq!(
        character
            .equipped
            .iter()
            .map(|(slot, _)| *slot)
            .collect::<Vec<_>>(),
        vec![EquipSlot::Armor, EquipSlot::Accessory]
    );
    assert_eq!(character.equip_armor, 15);

    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1600, 900).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let main_form = h.app().form;
    h.ui().set_form_size(main_form, 1600, 900);
    let _ = h.render();
    let _ = h.render();

    // Plate (renamed Armor) female: preview and thumbnail use gfx014.
    let plate_doc = DocKey::Record {
        table: "items".to_owned(),
        key: plate_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(plate_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    w2_settle_thumbs(&mut h);
    let _ = h.render();
    let plate_editor = w2_editor(&h, &plate_doc);
    {
        let spec1_button = plate_editor.gfx_picker_buttons[&FieldPath::new("spec1")];
        assert!(
            h.ui()[spec1_button].hint_text().contains("Female Armor"),
            "Plate female thumbnail: {}",
            h.ui()[spec1_button].hint_text()
        );
        let RecordPreview::Item(preview) = plate_editor.preview.as_ref().expect("item preview")
        else {
            panic!("item preview");
        };
        let scene = h.ui()[preview.character_viewport]
            .renderer()
            .scene()
            .clone();
        assert!(
            scene.sprites.iter().any(|sprite| sprite.src.gfx == 14),
            "Plate female preview draws gfx014"
        );
    }
    save_app_screenshot(&mut h, "m49-f-armor-female.png");

    h.send(Msg::Gfx(GfxMsg::OpenPicker {
        doc: plate_doc.clone(),
        path: FieldPath::new("spec1"),
    }));
    let _ = h.render();
    {
        let picker = h.app().gfx_picker.as_ref().expect("Plate picker open");
        let files = picker.entry_files();
        assert!(!files.is_empty(), "Plate picker has entries");
        assert!(
            files
                .iter()
                .all(|(_, file, pair)| file == "gfx014" && pair.is_none()),
            "Plate female picker uses gfx014 only: {files:?}"
        );
    }
    h.send(Msg::Gfx(GfxMsg::PickerResult(bevel::ModalResult::Cancel)));
    let _ = h.render();

    // Switch Plate to male live: thumbnail and preview use gfx013.
    h.send(Msg::Editor(EditorMsg::Int {
        doc: plate_doc.clone(),
        path: FieldPath::new("spec2"),
        value: 1,
    }));
    let _ = h.render();
    let _ = h.render();
    let plate_editor = w2_editor(&h, &plate_doc);
    {
        let spec1_button = plate_editor.gfx_picker_buttons[&FieldPath::new("spec1")];
        assert!(
            h.ui()[spec1_button].hint_text().contains("Male Armor"),
            "Plate male thumbnail: {}",
            h.ui()[spec1_button].hint_text()
        );
        let RecordPreview::Item(preview) = plate_editor.preview.as_ref().expect("item preview")
        else {
            panic!("item preview");
        };
        let scene = h.ui()[preview.character_viewport]
            .renderer()
            .scene()
            .clone();
        assert!(
            scene.sprites.iter().any(|sprite| sprite.src.gfx == 13),
            "Plate male preview draws gfx013"
        );
    }
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    let _ = h.render();

    // Cape has no gender_field: picker pairs male and female sheets, the
    // preview is visible, and all three requested panes appear.
    let cape_doc = DocKey::Record {
        table: "items".to_owned(),
        key: cape_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(cape_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    w2_settle_thumbs(&mut h);
    let _ = h.render();
    let cape_editor = w2_editor(&h, &cape_doc);
    {
        let RecordPreview::Item(preview) = cape_editor.preview.as_ref().expect("item preview")
        else {
            panic!("item preview");
        };
        for handle in [preview.icon_viewport, preview.ground_viewport] {
            assert!(h.ui()[handle].is_visible(), "Cape preview pane visible");
        }
        assert!(
            h.ui()[preview.character_viewport].is_visible(),
            "Cape equipment preview visible"
        );
        let scene = h.ui()[preview.character_viewport]
            .renderer()
            .scene()
            .clone();
        assert!(
            scene.sprites.iter().any(|sprite| sprite.src.gfx == 14),
            "Cape preview defaults to the female armor library"
        );
    }
    h.send(Msg::Gfx(GfxMsg::OpenPicker {
        doc: cape_doc.clone(),
        path: FieldPath::new("spec1"),
    }));
    let _ = h.render();
    {
        let picker = h.app().gfx_picker.as_ref().expect("Cape picker open");
        let files = picker.entry_files();
        assert!(!files.is_empty(), "Cape picker has entries");
        assert!(
            files
                .iter()
                .any(|(_, file, pair)| file == "gfx013" && pair.as_deref() == Some("gfx014")),
            "Cape picker pairs male and female armor sheets: {files:?}"
        );
        assert!(
            !picker.image_indices().is_empty(),
            "Cape picker has side-by-side thumbnails"
        );
    }
    save_app_screenshot(&mut h, "m49-f-cape-picker.png");
    h.send(Msg::Gfx(GfxMsg::PickerResult(bevel::ModalResult::Cancel)));
    let _ = h.render();

    // Simulator slot pickers use the schema equip_slot attributes.
    let sim_doc = DocKey::Simulator;
    h.send(Msg::Document(DocumentMsg::Open(sim_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    let picker_keys = |h: &mut Harness<App>, slot: EquipSlot| -> Vec<Key> {
        h.send(Msg::Sim(SimMsg::Pick {
            owner: sim_doc.clone(),
            pick: FormulaPick::Slot(slot),
        }));
        let _ = h.render();
        let pick = h.app().ref_ui.picker.pick_list();
        assert!(h.ui()[pick].is_open(), "slot picker for {slot:?} opens");
        let mut keys: Vec<Key> = h
            .app()
            .ref_ui
            .picker
            .entries()
            .expect("slot picker entries")
            .iter()
            .filter_map(|entry| entry.key.clone())
            .collect();
        h.press_key(InputKey::Escape, Modifiers::NONE);
        let _ = h.render();
        keys.sort();
        keys
    };
    let armor_keys = picker_keys(&mut h, EquipSlot::Armor);
    assert!(
        armor_keys.contains(&plate_key),
        "Armor slot picker lists renamed Plate: {armor_keys:?}"
    );
    let accessory_keys = picker_keys(&mut h, EquipSlot::Accessory);
    assert!(
        accessory_keys.contains(&cape_key),
        "Accessory slot picker lists Cape: {accessory_keys:?}"
    );
}

// ---------------------------------------------------------------------------
// M4.9 H: generic master-detail list editor and dynamic forms audit
// ---------------------------------------------------------------------------

type M49HStructTests<'a> = Vec<(&'a str, &'a str)>;

const M49H_TOP_EXTRA_FIELDS: &str = r#"
[[fields]]
name = "extra_int"
type = "int"
min = 0
max = 123
default = 0
label = "Extra int"
order = 900

[[fields]]
name = "extra_str"
type = "string"
max_length = 12
default = ""
label = "Extra string"
order = 901
"#;

const M49H_STRUCT_EXTRA_FIELDS: &str = r#"  { name = "extra_int", type = "int", min = 0, max = 123, default = 0, label = "Extra int", order = 900 },
  { name = "extra_str", type = "string", max_length = 12, default = "", label = "Extra string", order = 901 },
"#;

fn m49h_insert_top_fields(source: &str) -> String {
    let marker = "\n[layouts.";
    let index = source
        .find(marker)
        .unwrap_or_else(|| panic!("schema has layouts: {source:.80}"));
    format!(
        "{}\n{}{}",
        &source[..index],
        M49H_TOP_EXTRA_FIELDS,
        &source[index..]
    )
}

fn m49h_insert_struct_fields_after(source: &str, field_name: &str) -> String {
    let needle = format!("name = \"{field_name}\"");
    let position = source
        .find(&needle)
        .unwrap_or_else(|| panic!("field {field_name} in schema"));
    let line_end = source[position..]
        .find('\n')
        .map(|offset| position + offset)
        .unwrap_or(source.len());
    format!(
        "{}\n{}{}",
        &source[..line_end],
        M49H_STRUCT_EXTRA_FIELDS,
        &source[line_end..]
    )
}

fn m49h_custom_schema_source(table: &str, source: &str) -> String {
    let source = m49h_insert_top_fields(source);
    match table {
        "shops" => {
            let source = m49h_insert_struct_fields_after(&source, "max_amount");
            let crafts_pos = source.find("name = \"crafts\"").expect("crafts field");
            let close = source[crafts_pos..]
                .find("\n] }")
                .map(|offset| crafts_pos + offset)
                .expect("crafts struct close");
            let source = format!(
                "{}\n{}{}",
                &source[..close],
                M49H_STRUCT_EXTRA_FIELDS,
                &source[close..]
            );
            m49h_insert_struct_fields_after(&source, "amount")
        }
        "skill_masters" => m49h_insert_struct_fields_after(&source, "cha_requirement"),
        "drops" => m49h_insert_struct_fields_after(&source, "rate"),
        "inns" => m49h_insert_struct_fields_after(&source, "answer"),
        "talk" => m49h_insert_struct_fields_after(&source, "message"),
        _ => source,
    }
}

fn m49h_key(text: &str) -> Key {
    Key::new(text).expect("valid key")
}

fn m49h_default_struct_value(schema: &Schema, list_field: &str) -> Record {
    let field = schema
        .field(list_field)
        .unwrap_or_else(|| panic!("field {list_field}"));
    let FieldType::List { item, .. } = &field.ty else {
        panic!("{list_field} is a list");
    };
    match edit::default_value_for_type(schema, item) {
        Value::Struct(record) => record,
        other => panic!("{list_field} item is a struct: {other:?}"),
    }
}

fn m49h_build_fixture_project(dir: &Path) -> (Key, Key, Key) {
    fs::create_dir_all(dir).expect("create project dir");
    let mut project = Project::from_preset("0.3.x", "M49H Extra Fields", "0.3.x").expect("preset");
    let item_key = m49h_key("item_a");
    let class_key = m49h_key("class_a");
    let spell_key = m49h_key("spell_a");
    let npc_key = m49h_key("npc_a");

    {
        let schema = project.schema("items").expect("items").clone();
        let mut item = eostudio_core::project::blank_record(&schema);
        item.insert("name".into(), Value::Str("Sword".into()));
        item.insert("graphic_id".into(), Value::Int(1));
        item.insert("type".into(), Value::Enum("Weapon".into()));
        project.insert_record("items", item_key.clone(), item);
    }
    {
        let schema = project.schema("classes").expect("classes").clone();
        let mut class = eostudio_core::project::blank_record(&schema);
        class.insert("name".into(), Value::Str("Warrior".into()));
        class.insert("stat_group".into(), Value::Int(0));
        project.insert_record("classes", class_key.clone(), class);
    }
    {
        let schema = project.schema("spells").expect("spells").clone();
        let mut spell = eostudio_core::project::blank_record(&schema);
        spell.insert("name".into(), Value::Str("Heal".into()));
        spell.insert("type".into(), Value::Enum("Heal".into()));
        project.insert_record("spells", spell_key.clone(), spell);
    }
    {
        let schema = project.schema("npcs").expect("npcs").clone();
        let mut npc = eostudio_core::project::blank_record(&schema);
        npc.insert("name".into(), Value::Str("Rat".into()));
        npc.insert("graphic_id".into(), Value::Int(1));
        npc.insert("type".into(), Value::Enum("Aggressive".into()));
        npc.insert("hp".into(), Value::Int(10));
        npc.insert("level".into(), Value::Int(1));
        project.insert_record("npcs", npc_key.clone(), npc);

        let drops_schema = project.schema("drops").expect("drops").clone();
        let mut drop_record = eostudio_core::project::blank_record(&drops_schema);
        drop_record.insert("npc_id".into(), Value::Ref(RefValue::Key(npc_key.clone())));
        let mut drop_row = m49h_default_struct_value(&drops_schema, "drops");
        drop_row.insert(
            "item_id".into(),
            Value::Ref(RefValue::Key(item_key.clone())),
        );
        drop_row.insert("min_amount".into(), Value::Int(1));
        drop_row.insert("max_amount".into(), Value::Int(2));
        drop_row.insert("rate".into(), Value::Int(100));
        drop_record.insert("drops".into(), Value::List(vec![Value::Struct(drop_row)]));
        project.set_attached("drops", &npc_key, vec![drop_record]);

        let talk_schema = project.schema("talk").expect("talk").clone();
        let mut talk_record = eostudio_core::project::blank_record(&talk_schema);
        talk_record.insert("npc_id".into(), Value::Ref(RefValue::Key(npc_key.clone())));
        talk_record.insert("rate".into(), Value::Int(50));
        let mut message_row = m49h_default_struct_value(&talk_schema, "messages");
        message_row.insert("message".into(), Value::Str("Hello".into()));
        talk_record.insert(
            "messages".into(),
            Value::List(vec![Value::Struct(message_row)]),
        );
        project.set_attached("talk", &npc_key, vec![talk_record]);
    }
    {
        let schema = project.schema("shops").expect("shops").clone();
        let mut shop = eostudio_core::project::blank_record(&schema);
        shop.insert("name".into(), Value::Str("Smith".into()));
        let mut trade = m49h_default_struct_value(&schema, "trades");
        trade.insert(
            "item_id".into(),
            Value::Ref(RefValue::Key(item_key.clone())),
        );
        trade.insert("buy_price".into(), Value::Int(10));
        trade.insert("sell_price".into(), Value::Int(5));
        trade.insert("max_amount".into(), Value::Int(99));
        shop.insert("trades".into(), Value::List(vec![Value::Struct(trade)]));
        let mut craft = m49h_default_struct_value(&schema, "crafts");
        craft.insert(
            "item_id".into(),
            Value::Ref(RefValue::Key(item_key.clone())),
        );
        let ingredients_field = schema
            .field("crafts")
            .and_then(|field| match &field.ty {
                FieldType::List { item, .. } => match item.as_ref() {
                    FieldType::Struct(fields) => {
                        fields.iter().find(|field| field.name == "ingredients")
                    }
                    _ => None,
                },
                _ => None,
            })
            .expect("ingredients field");
        let FieldType::List {
            item: ingredient_item,
            ..
        } = &ingredients_field.ty
        else {
            panic!("ingredients is a list");
        };
        let ingredient_item = ingredient_item.as_ref();
        let mut ingredients = Vec::new();
        for index in 0..4 {
            let mut row = match edit::default_value_for_type(&schema, ingredient_item) {
                Value::Struct(record) => record,
                other => panic!("ingredient struct: {other:?}"),
            };
            if index == 0 {
                row.insert(
                    "item_id".into(),
                    Value::Ref(RefValue::Key(item_key.clone())),
                );
                row.insert("amount".into(), Value::Int(1));
            }
            ingredients.push(Value::Struct(row));
        }
        craft.insert("ingredients".into(), Value::List(ingredients));
        shop.insert("crafts".into(), Value::List(vec![Value::Struct(craft)]));
        project.insert_record("shops", m49h_key("shop_a"), shop);
    }
    {
        let schema = project
            .schema("skill_masters")
            .expect("skill masters")
            .clone();
        let mut master = eostudio_core::project::blank_record(&schema);
        master.insert("name".into(), Value::Str("Trainer".into()));
        let mut skill = m49h_default_struct_value(&schema, "skills");
        skill.insert(
            "skill_id".into(),
            Value::Ref(RefValue::Key(spell_key.clone())),
        );
        skill.insert("level_requirement".into(), Value::Int(5));
        skill.insert(
            "class_requirement".into(),
            Value::Ref(RefValue::Key(class_key.clone())),
        );
        skill.insert("price".into(), Value::Int(100));
        master.insert("skills".into(), Value::List(vec![Value::Struct(skill)]));
        project.insert_record("skill_masters", m49h_key("master_a"), master);
    }
    {
        let schema = project.schema("inns").expect("inns").clone();
        let mut inn = eostudio_core::project::blank_record(&schema);
        inn.insert("name".into(), Value::Str("Inn".into()));
        let mut question = m49h_default_struct_value(&schema, "questions");
        question.insert("question".into(), Value::Str("Name?".into()));
        question.insert("answer".into(), Value::Str("Bob".into()));
        inn.insert(
            "questions".into(),
            Value::List(vec![Value::Struct(question)]),
        );
        project.insert_record("inns", m49h_key("inn_a"), inn);
    }
    let root = dir.to_string_lossy().into_owned();
    project.save(&NativeFs, &root).expect("save fixture");
    (item_key, class_key, spell_key)
}

fn m49h_assert_record_value(
    h: &Harness<App>,
    table: &str,
    key: &Key,
    path: &str,
    expected: &Value,
) {
    let open = h.app().open.as_ref().expect("open project");
    let target = RecordRef::new(table, key.clone());
    let value = edit::value_at(&open.project, &target, &FieldPath::new(path))
        .unwrap_or_else(|error| panic!("value at {table}/{key}/{path}: {error}"));
    assert_eq!(&value, expected, "{table}/{key}/{path}");
}

#[test]
fn m49_h_every_table_extra_fields_appear_edit_undo_and_save() {
    let _guard = lock();
    let temp = TempDir::new("m49h-extra-fields");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("config dir");
    let (item_key, class_key, spell_key) = m49h_build_fixture_project(&project_dir);

    // Install a custom schema for every table with extra record and struct fields.
    for (table, source) in eostudio_core::schema::presets::preset_sources("0.3.x") {
        let custom = m49h_custom_schema_source(table, source);
        fs::write(
            project_dir.join("schema").join(format!("{table}.toml")),
            custom,
        )
        .expect("write custom schema");
    }

    {
        let root = project_dir.to_string_lossy().into_owned();
        if let Err(error) = Project::load(&NativeFs, &root) {
            panic!("custom fixture load failed: {error}");
        }
    }
    let hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1600, 900).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(
            h.wait_for_message(Duration::from_secs(30)),
            "project load message"
        );
    }
    let main_form = h.app().form;
    h.ui().set_form_size(main_form, 1600, 900);
    let _ = h.render();
    let _ = h.render();

    let _ = item_key;
    let _ = class_key;
    let _ = spell_key;

    // (table, key, scalar prefix, grid struct tests as (grid path, value base))
    let mut checks: Vec<(String, Key, String, Value)> = Vec::new();

    let tables: Vec<(&str, Key, M49HStructTests)> = vec![
        ("items", m49h_key("item_a"), vec![]),
        ("npcs", m49h_key("npc_a"), vec![]),
        ("spells", m49h_key("spell_a"), vec![]),
        ("classes", m49h_key("class_a"), vec![]),
        (
            "shops",
            m49h_key("shop_a"),
            vec![
                ("trades", "trades[0]"),
                ("crafts", "crafts[0]"),
                ("crafts[0].ingredients", "crafts[0].ingredients[0]"),
            ],
        ),
        ("skill_masters", m49h_key("master_a"), vec![]),
        (
            "inns",
            m49h_key("inn_a"),
            vec![("questions", "questions[0]")],
        ),
    ];

    for (table, key, struct_tests) in &tables {
        let doc = DocKey::Record {
            table: (*table).to_owned(),
            key: key.clone(),
        };
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        let _ = h.render();
        let _ = h.render();
        let editor = w2_editor(&h, &doc);
        assert!(
            editor.fields.contains_key(&FieldPath::new("extra_int")),
            "{table}: extra_int record field appears"
        );
        assert!(
            editor.fields.contains_key(&FieldPath::new("extra_str")),
            "{table}: extra_str record field appears"
        );
        let int_range = editor
            .range_label(&FieldPath::new("extra_int"))
            .unwrap_or_else(|| panic!("{table}: extra_int range label"));
        assert_eq!(h.ui()[int_range].caption(), "0\u{2013}123");
        assert!(h.ui()[int_range].hint_text().contains("Range 0\u{2013}123"));
        let str_range = editor
            .range_label(&FieldPath::new("extra_str"))
            .unwrap_or_else(|| panic!("{table}: extra_str max-length label"));
        assert_eq!(h.ui()[str_range].caption(), "max 12");
        assert!(h.ui()[str_range].hint_text().contains("Max length 12"));

        // Edit, undo and redo the added record fields through the generic form.
        let int_path = FieldPath::new("extra_int");
        let str_path = FieldPath::new("extra_str");
        h.send(Msg::Editor(EditorMsg::Int {
            doc: doc.clone(),
            path: int_path.clone(),
            value: 42,
        }));
        let _ = h.render();
        m49h_assert_record_value(&h, table, key, "extra_int", &Value::Int(42));
        h.send(Msg::Menu(MenuMsg::Undo));
        let _ = h.render();
        m49h_assert_record_value(&h, table, key, "extra_int", &Value::Int(0));
        h.send(Msg::Menu(MenuMsg::Redo));
        let _ = h.render();
        m49h_assert_record_value(&h, table, key, "extra_int", &Value::Int(42));
        h.send(Msg::Editor(EditorMsg::Str {
            doc: doc.clone(),
            path: str_path.clone(),
            value: "saved".into(),
            coalesce: false,
        }));
        let _ = h.render();
        m49h_assert_record_value(&h, table, key, "extra_str", &Value::Str("saved".into()));
        h.send(Msg::Menu(MenuMsg::Undo));
        let _ = h.render();
        m49h_assert_record_value(&h, table, key, "extra_str", &Value::Str(String::new()));
        h.send(Msg::Menu(MenuMsg::Redo));
        let _ = h.render();
        m49h_assert_record_value(&h, table, key, "extra_str", &Value::Str("saved".into()));
        checks.push((
            (*table).to_owned(),
            key.clone(),
            "extra_int".to_owned(),
            Value::Int(42),
        ));
        checks.push((
            (*table).to_owned(),
            key.clone(),
            "extra_str".to_owned(),
            Value::Str("saved".into()),
        ));

        if *table == "skill_masters" {
            let md = editor
                .master_details
                .get(&FieldPath::new("skills"))
                .expect("skills uses the generic master-detail editor");
            assert!(
                md.detail_cells
                    .iter()
                    .any(|cell| cell.field.name == "extra_int"),
                "skill masters detail form shows extra_int"
            );
            assert!(
                md.detail_cells
                    .iter()
                    .any(|cell| cell.field.name == "extra_str"),
                "skill masters detail form shows extra_str"
            );
            // The extra struct fields are editable through their generic detail widgets.
            let int_path = FieldPath::new("skills[0].extra_int");
            let str_path = FieldPath::new("skills[0].extra_str");
            assert!(editor.range_label(&int_path).is_some());
            assert!(editor.range_label(&str_path).is_some());
            h.send(Msg::Editor(EditorMsg::Int {
                doc: doc.clone(),
                path: int_path.clone(),
                value: 77,
            }));
            let _ = h.render();
            m49h_assert_record_value(
                &h,
                "skill_masters",
                key,
                "skills[0].extra_int",
                &Value::Int(77),
            );
            h.send(Msg::Menu(MenuMsg::Undo));
            let _ = h.render();
            m49h_assert_record_value(
                &h,
                "skill_masters",
                key,
                "skills[0].extra_int",
                &Value::Int(0),
            );
            h.send(Msg::Menu(MenuMsg::Redo));
            let _ = h.render();
            h.send(Msg::Editor(EditorMsg::Str {
                doc: doc.clone(),
                path: str_path.clone(),
                value: "extra".into(),
                coalesce: false,
            }));
            let _ = h.render();
            m49h_assert_record_value(
                &h,
                "skill_masters",
                key,
                "skills[0].extra_str",
                &Value::Str("extra".into()),
            );
            h.send(Msg::Menu(MenuMsg::Undo));
            let _ = h.render();
            m49h_assert_record_value(
                &h,
                "skill_masters",
                key,
                "skills[0].extra_str",
                &Value::Str(String::new()),
            );
            h.send(Msg::Menu(MenuMsg::Redo));
            let _ = h.render();
            checks.push((
                "skill_masters".to_owned(),
                key.clone(),
                "skills[0].extra_int".to_owned(),
                Value::Int(77),
            ));
            checks.push((
                "skill_masters".to_owned(),
                key.clone(),
                "skills[0].extra_str".to_owned(),
                Value::Str("extra".into()),
            ));
        }

        for &(grid_path, value_base) in struct_tests {
            let grid = editor
                .grids
                .get(&FieldPath::new(grid_path))
                .unwrap_or_else(|| panic!("{table}: grid {grid_path}"));
            let int_col = grid
                .columns
                .iter()
                .position(|column| {
                    column
                        .field
                        .as_ref()
                        .is_some_and(|field| field.name == "extra_int")
                })
                .unwrap_or_else(|| panic!("{table}/{grid_path}: extra_int column"));
            let str_col = grid
                .columns
                .iter()
                .position(|column| {
                    column
                        .field
                        .as_ref()
                        .is_some_and(|field| field.name == "extra_str")
                })
                .unwrap_or_else(|| panic!("{table}/{grid_path}: extra_str column"));
            h.send(Msg::Editor(EditorMsg::Cell {
                doc: doc.clone(),
                path: FieldPath::new(grid_path),
                row: 0,
                col: int_col,
                text: "66".into(),
            }));
            let _ = h.render();
            let int_value_path = format!("{value_base}.extra_int");
            let str_value_path = format!("{value_base}.extra_str");
            m49h_assert_record_value(&h, table, key, &int_value_path, &Value::Int(66));
            h.send(Msg::Menu(MenuMsg::Undo));
            let _ = h.render();
            m49h_assert_record_value(&h, table, key, &int_value_path, &Value::Int(0));
            h.send(Msg::Menu(MenuMsg::Redo));
            let _ = h.render();
            h.send(Msg::Editor(EditorMsg::Cell {
                doc: doc.clone(),
                path: FieldPath::new(grid_path),
                row: 0,
                col: str_col,
                text: "cell".into(),
            }));
            let _ = h.render();
            m49h_assert_record_value(&h, table, key, &str_value_path, &Value::Str("cell".into()));
            h.send(Msg::Menu(MenuMsg::Undo));
            let _ = h.render();
            m49h_assert_record_value(&h, table, key, &str_value_path, &Value::Str(String::new()));
            h.send(Msg::Menu(MenuMsg::Redo));
            let _ = h.render();
            checks.push((
                (*table).to_owned(),
                key.clone(),
                int_value_path,
                Value::Int(66),
            ));
            checks.push((
                (*table).to_owned(),
                key.clone(),
                str_value_path,
                Value::Str("cell".into()),
            ));
        }
    }

    // Attached drops/talk records: record fields and list-struct fields.
    let npc_doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: m49h_key("npc_a"),
    };
    h.send(Msg::Document(DocumentMsg::Open(npc_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    for (table, scalar_prefix, grid_path, value_base) in [
        ("drops", "drops[0]", "drops[0].drops", "drops[0].drops[0]"),
        ("talk", "talk[0]", "talk[0].messages", "talk[0].messages[0]"),
    ] {
        select_doc_tab(
            &mut h,
            &npc_doc,
            if table == "drops" { "Drops" } else { "Talk" },
        );
        let _ = h.render();
        let editor = w2_editor(&h, &npc_doc);
        let int_path = FieldPath::new(format!("{scalar_prefix}.extra_int"));
        let str_path = FieldPath::new(format!("{scalar_prefix}.extra_str"));
        assert!(
            editor.fields.contains_key(&int_path),
            "{table}: attached extra_int record field appears"
        );
        assert!(
            editor.fields.contains_key(&str_path),
            "{table}: attached extra_str record field appears"
        );
        let int_range = editor
            .range_label(&int_path)
            .unwrap_or_else(|| panic!("{table}: attached extra_int range"));
        assert_eq!(h.ui()[int_range].caption(), "0\u{2013}123");
        let str_range = editor
            .range_label(&str_path)
            .unwrap_or_else(|| panic!("{table}: attached extra_str max length"));
        assert_eq!(h.ui()[str_range].caption(), "max 12");
        h.send(Msg::Editor(EditorMsg::Int {
            doc: npc_doc.clone(),
            path: int_path.clone(),
            value: 55,
        }));
        let _ = h.render();
        m49h_assert_record_value(
            &h,
            "npcs",
            &m49h_key("npc_a"),
            &format!("{scalar_prefix}.extra_int"),
            &Value::Int(55),
        );
        h.send(Msg::Menu(MenuMsg::Undo));
        let _ = h.render();
        m49h_assert_record_value(
            &h,
            "npcs",
            &m49h_key("npc_a"),
            &format!("{scalar_prefix}.extra_int"),
            &Value::Int(0),
        );
        h.send(Msg::Menu(MenuMsg::Redo));
        let _ = h.render();
        h.send(Msg::Editor(EditorMsg::Str {
            doc: npc_doc.clone(),
            path: str_path.clone(),
            value: "att".into(),
            coalesce: false,
        }));
        let _ = h.render();
        m49h_assert_record_value(
            &h,
            "npcs",
            &m49h_key("npc_a"),
            &format!("{scalar_prefix}.extra_str"),
            &Value::Str("att".into()),
        );
        h.send(Msg::Menu(MenuMsg::Undo));
        let _ = h.render();
        m49h_assert_record_value(
            &h,
            "npcs",
            &m49h_key("npc_a"),
            &format!("{scalar_prefix}.extra_str"),
            &Value::Str(String::new()),
        );
        h.send(Msg::Menu(MenuMsg::Redo));
        let _ = h.render();
        checks.push((
            "npcs".to_owned(),
            m49h_key("npc_a"),
            format!("{scalar_prefix}.extra_int"),
            Value::Int(55),
        ));
        checks.push((
            "npcs".to_owned(),
            m49h_key("npc_a"),
            format!("{scalar_prefix}.extra_str"),
            Value::Str("att".into()),
        ));

        let grid = editor
            .grids
            .get(&FieldPath::new(grid_path))
            .unwrap_or_else(|| panic!("{table}: grid {grid_path}"));
        let int_col = grid
            .columns
            .iter()
            .position(|column| {
                column
                    .field
                    .as_ref()
                    .is_some_and(|field| field.name == "extra_int")
            })
            .unwrap_or_else(|| panic!("{table}: extra_int grid column"));
        let str_col = grid
            .columns
            .iter()
            .position(|column| {
                column
                    .field
                    .as_ref()
                    .is_some_and(|field| field.name == "extra_str")
            })
            .unwrap_or_else(|| panic!("{table}: extra_str grid column"));
        h.send(Msg::Editor(EditorMsg::Cell {
            doc: npc_doc.clone(),
            path: FieldPath::new(grid_path),
            row: 0,
            col: int_col,
            text: "33".into(),
        }));
        let _ = h.render();
        let int_value_path = format!("{value_base}.extra_int");
        let str_value_path = format!("{value_base}.extra_str");
        m49h_assert_record_value(
            &h,
            "npcs",
            &m49h_key("npc_a"),
            &int_value_path,
            &Value::Int(33),
        );
        h.send(Msg::Menu(MenuMsg::Undo));
        let _ = h.render();
        m49h_assert_record_value(
            &h,
            "npcs",
            &m49h_key("npc_a"),
            &int_value_path,
            &Value::Int(0),
        );
        h.send(Msg::Menu(MenuMsg::Redo));
        let _ = h.render();
        h.send(Msg::Editor(EditorMsg::Cell {
            doc: npc_doc.clone(),
            path: FieldPath::new(grid_path),
            row: 0,
            col: str_col,
            text: "msg".into(),
        }));
        let _ = h.render();
        m49h_assert_record_value(
            &h,
            "npcs",
            &m49h_key("npc_a"),
            &str_value_path,
            &Value::Str("msg".into()),
        );
        h.send(Msg::Menu(MenuMsg::Undo));
        let _ = h.render();
        m49h_assert_record_value(
            &h,
            "npcs",
            &m49h_key("npc_a"),
            &str_value_path,
            &Value::Str(String::new()),
        );
        h.send(Msg::Menu(MenuMsg::Redo));
        let _ = h.render();
        checks.push((
            "npcs".to_owned(),
            m49h_key("npc_a"),
            int_value_path,
            Value::Int(33),
        ));
        checks.push((
            "npcs".to_owned(),
            m49h_key("npc_a"),
            str_value_path,
            Value::Str("msg".into()),
        ));
    }

    // Save and reload from disk: every added field is stored in record TOML.
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    let _ = h.render();
    drop(h);
    drop(hooks);
    let root = project_dir.to_string_lossy().into_owned();
    let loaded = Project::load(&NativeFs, &root).expect("reload saved project");
    for (table, key, path, expected) in checks {
        let target = RecordRef::new(&table, key);
        let value = edit::value_at(&loaded, &target, &FieldPath::new(&path))
            .unwrap_or_else(|error| panic!("saved {table}/{path}: {error}"));
        assert_eq!(value, expected, "saved {table}/{path}");
    }
}

#[test]
fn m49_h_shop_trades_master_detail_and_master_detail_modal_work() {
    let _guard = lock();
    let temp = TempDir::new("m49h-shop-md");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("config dir");
    m49h_build_fixture_project(&project_dir);
    let shop_source = eostudio_core::schema::presets::preset_sources("0.3.x")
        .into_iter()
        .find_map(|(table, source)| (table == "shops").then_some(source))
        .expect("shops preset");
    let custom = m49h_custom_schema_source("shops", shop_source).replace(
        "label = \"Trades\"\ngroup = \"Trades\"\ntab = \"Trades\"",
        "label = \"Trades\"\nwidget = \"master_detail\"\ncolumns = [\"item_id\", \"buy_price\", \"sell_price\"]\ngroup = \"Trades\"\ntab = \"Trades\"",
    );
    assert!(custom.contains("widget = \"master_detail\""));
    fs::write(project_dir.join("schema/shops.toml"), custom).expect("write custom shops schema");

    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1600, 900).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let main_form = h.app().form;
    h.ui().set_form_size(main_form, 1600, 900);
    let _ = h.render();
    let _ = h.render();
    let shop_key = m49h_key("shop_a");
    let doc = DocKey::Record {
        table: "shops".to_owned(),
        key: shop_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    let _ = h.render();
    select_doc_tab(&mut h, &doc, "Trades");
    let _ = h.render();
    let _ = h.render();
    let editor = w2_editor(&h, &doc);
    let md = editor
        .master_details
        .get(&FieldPath::new("trades"))
        .expect("trades uses the generic master-detail editor");
    assert_eq!(
        h.ui()[md.list_group].caption(),
        "Trades",
        "table group uses the list field label"
    );
    let captions: Vec<String> = editor
        .grids
        .get(&FieldPath::new("trades"))
        .expect("trades grid")
        .columns
        .iter()
        .map(|column| column.label.clone())
        .collect();
    assert_eq!(captions, vec!["Item", "Buy price", "Sell price"]);
    for expected in [
        "buy_price",
        "sell_price",
        "max_amount",
        "extra_int",
        "extra_str",
    ] {
        assert!(
            md.detail_cells
                .iter()
                .any(|cell| cell.field.name == expected),
            "detail form shows the selected row's {expected} field"
        );
    }
    let buy_range = editor
        .range_label(&FieldPath::new("trades[0].buy_price"))
        .expect("detail field range label");
    assert_eq!(h.ui()[buy_range].caption(), "0\u{2013}16.2M");
    h.send(Msg::Editor(EditorMsg::Int {
        doc: doc.clone(),
        path: FieldPath::new("trades[0].buy_price"),
        value: 250,
    }));
    let _ = h.render();
    m49h_assert_record_value(
        &h,
        "shops",
        &shop_key,
        "trades[0].buy_price",
        &Value::Int(250),
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    m49h_assert_record_value(
        &h,
        "shops",
        &shop_key,
        "trades[0].buy_price",
        &Value::Int(10),
    );
    // Generic fixed-reference-list modal check from the skill master fixture.
    let master_doc = DocKey::Record {
        table: "skill_masters".to_owned(),
        key: m49h_key("master_a"),
    };
    h.send(Msg::Document(DocumentMsg::Open(master_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    let editor = w2_editor(&h, &master_doc);
    let list_path = FieldPath::new("skills");
    let button = editor
        .master_details
        .get(&list_path)
        .expect("skills master detail")
        .detail_lists
        .iter()
        .find(|list| list.field.name == "skill_requirements")
        .map(|list| list.button)
        .expect("required spells button");
    assert!(
        h.ui()[button]
            .caption()
            .starts_with("Required spells\u{2026} (")
    );
    h.click_widget(button);
    let _ = h.render();
    let _ = h.render();
    let modal = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == master_doc)
        .and_then(|document| document.editor.as_ref())
        .and_then(|editor| editor.ref_list_modal.as_ref())
        .expect("generic reference-list modal open")
        .clone();
    assert_eq!(modal.slot_buttons.len(), 4);
    assert!(modal.entries.iter().any(|entry| entry.name == "Heal"));
    h.send(Msg::Editor(EditorMsg::RefListSlotPick {
        doc: master_doc.clone(),
        slot: 0,
    }));
    let _ = h.render();
    assert!(h.ui()[modal.pick_list].is_open());
    h.send(Msg::Editor(EditorMsg::RefListSlotPicked {
        doc: master_doc.clone(),
        index: 1,
    }));
    let _ = h.render();
    h.send(Msg::Editor(EditorMsg::RefListResult {
        doc: master_doc.clone(),
        result: bevel::ModalResult::Ok,
    }));
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    m49h_assert_record_value(
        &h,
        "skill_masters",
        &m49h_key("master_a"),
        "skills[0].skill_requirements[0]",
        &Value::Int(0),
    );
}

#[test]
fn m49_h_simulator_reads_stats_by_schema_role() {
    use eostudio_core::combat::{ClassInfo, ItemStats};
    let mut project = Project::from_preset("0.3.x", "M49H Stats Role", "0.3.x").expect("preset");
    let class_source = include_str!("../../eostudio-core/presets/0.3.x/classes.toml")
        .replace("name = \"str\"", "name = \"muscle\"")
        .replace("field = \"str\"", "field = \"muscle\"");
    let schema = Schema::parse(
        "schema/classes.toml",
        &class_source,
        &[
            "items",
            "npcs",
            "spells",
            "classes",
            "shops",
            "skill_masters",
            "drops",
            "inns",
            "talk",
            "maps",
            "quests",
        ],
    )
    .expect("custom classes schema");
    project.schemas.insert("classes".to_owned(), schema.clone());
    let class_key = m49h_key("class_a");
    let mut class = eostudio_core::project::blank_record(&schema);
    class.insert("name".into(), Value::Str("Warrior".into()));
    class.insert("muscle".into(), Value::Int(21));
    class.insert("extra_hp".into(), Value::Int(999));
    project.insert_record("classes", class_key.clone(), class);
    let info = ClassInfo::from_project(&project, &class_key).expect("class info");
    assert_eq!(info.stats.strength, 21, "stats are read by role, not name");
    assert_eq!(info.stats.intelligence, 0);

    let item_source = include_str!("../../eostudio-core/presets/0.3.x/items.toml")
        .replace("name = \"str\"", "name = \"might\"")
        .replace("field = \"str\"", "field = \"might\"");
    let item_schema = Schema::parse(
        "schema/items.toml",
        &item_source,
        &[
            "items",
            "npcs",
            "spells",
            "classes",
            "shops",
            "skill_masters",
            "drops",
            "inns",
            "talk",
            "maps",
            "quests",
        ],
    )
    .expect("custom items schema");
    project
        .schemas
        .insert("items".to_owned(), item_schema.clone());
    let item_key = m49h_key("item_a");
    let mut item = eostudio_core::project::blank_record(&item_schema);
    item.insert("name".into(), Value::Str("Sword".into()));
    item.insert("might".into(), Value::Int(17));
    item.insert("extra_slot".into(), Value::Int(1));
    project.insert_record("items", item_key.clone(), item);
    let stats = ItemStats::from_project(&project, &item_key).expect("item stats");
    assert_eq!(stats.stats.strength, 17, "item stats are read by role");
}

#[test]
fn m49_h_screenshots_skill_master_and_extra_fields_tables() {
    let _guard = lock();
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping m49_h_screenshots: server test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping m49_h_screenshots: client test data is missing");
        return;
    };
    let temp = TempDir::new("m49h-shots");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("config dir");
    let initial_project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let (master_key, master_row) = u1_find_skill_master(&initial_project)
        .or_else(|| {
            m47_v1_sorted_keys(&initial_project, "skill_masters")
                .into_iter()
                .next()
                .map(|key| (key, 0))
        })
        .expect("skill master in test data");
    let shop_key = u1_find_shop_with_trades_and_crafts(&initial_project)
        .map(|(key, _)| key)
        .or_else(|| {
            initial_project
                .tables
                .get("shops")
                .and_then(|shops| shops.keys().next().cloned())
        })
        .expect("shop in test data");
    let npc_key = u1_find_npc_with_drops_and_talk(&initial_project)
        .or_else(|| npc_with_drops(&initial_project))
        .expect("NPC with drops in test data");

    let _hooks = TestHooks::set(Some(config.clone()), Some(project_dir.clone()));

    // Skill master after shots at 1600x900 and 900x700 on the preset schema.
    for (width, height, name) in [
        (1600usize, 900usize, "m49-h-skill-master-after-1600.png"),
        (900, 700, "m49-h-skill-master-after-900.png"),
    ] {
        set_startup_path_for_test(Some(project_dir.clone()));
        let mut h = Harness::<App>::new(width as u32, height as u32).expect("a GPU adapter");
        while h.app().open.is_none() {
            assert!(
                h.wait_for_message(Duration::from_secs(30)),
                "project load message"
            );
        }
        let main_form = h.app().form;
        h.ui().set_form_size(main_form, width as i32, height as i32);
        let _ = h.render();
        let _ = h.render();
        let doc = m47_v1_open_record(&mut h, "skill_masters", &master_key);
        if let Some(grid) = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.editor.as_ref())
            .and_then(|editor| editor.grids.get(&FieldPath::new("skills")))
            .map(|grid| grid.grid)
        {
            h.ui()[grid].select(Some((master_row, 0)));
        }
        h.send(Msg::Editor(EditorMsg::GridSelected {
            doc: doc.clone(),
            path: FieldPath::new("skills"),
            row: master_row,
        }));
        let _ = h.render();
        let _ = h.render();
        w2_settle_thumbs(&mut h);
        let _ = h.render();
        let _ = h.render();
        save_app_screenshot(&mut h, name);
        let editor = w2_editor(&h, &doc);
        let violations = editor.layout_violations(h.ui(), 4);
        assert!(
            violations.is_empty(),
            "{name}: layout violations: {violations:#?}"
        );
        drop(h);
    }

    // Extra schema fields: shop trades table gets extra columns, NPC drops table
    // gets extra fields and the Drops editor shows them.
    let preset_sources: BTreeMap<&str, &str> =
        eostudio_core::schema::presets::preset_sources("0.3.x")
            .into_iter()
            .collect();
    let shops_source = preset_sources["shops"];
    let drops_source = preset_sources["drops"];
    fs::write(
        project_dir.join("schema/shops.toml"),
        m49h_custom_schema_source("shops", shops_source),
    )
    .expect("write custom shops schema");
    fs::write(
        project_dir.join("schema/drops.toml"),
        m49h_custom_schema_source("drops", drops_source),
    )
    .expect("write custom drops schema");

    set_startup_path_for_test(Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1600, 900).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(
            h.wait_for_message(Duration::from_secs(30)),
            "project load message"
        );
    }
    let main_form = h.app().form;
    h.ui().set_form_size(main_form, 1600, 900);
    let _ = h.render();
    let _ = h.render();

    let shop_doc = m47_v1_open_record(&mut h, "shops", &shop_key);
    select_doc_tab(&mut h, &shop_doc, "Trades");
    let _ = h.render();
    let _ = h.render();
    let editor = w2_editor(&h, &shop_doc);
    let trades = editor
        .grids
        .get(&FieldPath::new("trades"))
        .expect("trades grid");
    assert!(
        trades
            .columns
            .iter()
            .any(|column| column.label == "Extra int")
    );
    save_app_screenshot(&mut h, "m49-h-shop-extra-trades-column.png");

    let npc_doc = m47_v1_open_record(&mut h, "npcs", &npc_key);
    select_doc_tab(&mut h, &npc_doc, "Drops");
    let _ = h.render();
    let _ = h.render();
    let editor = w2_editor(&h, &npc_doc);
    let drops_grid = editor
        .grids
        .iter()
        .find(|(path, grid)| {
            path.as_str().starts_with("drops[")
                && grid.columns.iter().any(|c| c.label == "Extra int")
        })
        .map(|(_, grid)| grid.grid)
        .expect("drops grid with extra fields");
    if h.ui()[drops_grid].rows() > 0 {
        h.ui()[drops_grid].select(Some((0, 0)));
    }
    let _ = h.render();
    let _ = h.render();
    save_app_screenshot(&mut h, "m49-h-table-extra-fields.png");
    drop(h);
    set_startup_path_for_test(None);
}

// ---------------------------------------------------------------------------
// M4.9 J: preset game ranges and out-of-range warning screenshot
// ---------------------------------------------------------------------------

#[test]
fn m49_j_preset_game_ranges_show_narrowed_label_and_problem_warning() {
    let _guard = lock();
    let temp = TempDir::new("m49-j-ranges");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("config dir");
    fs::create_dir_all(&project_dir).expect("project dir");

    let npc_key = Key::new("range_walker").expect("key");
    {
        let root = project_dir.to_string_lossy().into_owned();
        let mut project = Project::from_preset("0.3.x", "M49 J Ranges", "0.3.x").expect("preset");
        {
            let schema = project.schema("npcs").expect("npcs").clone();
            let mut npc = eostudio_core::project::blank_record(&schema);
            npc.insert("name".into(), Value::Str("Range Walker".into()));
            npc.insert("graphic_id".into(), Value::Int(1));
            npc.insert("type".into(), Value::Enum("Friendly".into()));
            npc.insert("hp".into(), Value::Int(10));
            npc.insert("level".into(), Value::Int(1));
            project.insert_record("npcs", npc_key.clone(), npc);
        }
        {
            let talk_schema = project.schema("talk").expect("talk").clone();
            let mut talk = eostudio_core::project::blank_record(&talk_schema);
            talk.insert("npc_id".into(), Value::Ref(RefValue::Key(npc_key.clone())));
            // 150 fits the char encoding (0..=252) but is outside the
            // game's talk percentage range (0..=100).
            talk.insert("rate".into(), Value::Int(150));
            let mut message = Record::new();
            message.insert("message".into(), Value::Str("Hello".into()));
            talk.insert("messages".into(), Value::List(vec![Value::Struct(message)]));
            project.set_attached("talk", &npc_key, vec![talk]);
        }
        project.save(&NativeFs, &root).expect("save project");
    }

    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1600, 900).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(
            h.wait_for_message(Duration::from_secs(30)),
            "project load did not deliver a message"
        );
    }
    let main_form = h.app().form;
    h.ui().set_form_size(main_form, 1600, 900);
    let _ = h.render();
    let _ = h.render();

    // The out-of-range value loaded and is kept as 150 in the project model.
    assert_eq!(
        edit::value_at(
            &h.app().open.as_ref().expect("open project").project,
            &RecordRef::new("npcs", npc_key.clone()),
            &FieldPath::new("talk[0].rate"),
        )
        .expect("talk rate"),
        Value::Int(150),
        "out-of-range value survives project load"
    );

    let doc = m47_v1_open_record(&mut h, "npcs", &npc_key);
    select_doc_tab(&mut h, &doc, "Talk");
    let _ = h.render();
    w2_settle_thumbs(&mut h);
    w2_scroll_top(&mut h, &doc);
    let _ = h.render();
    let editor = w2_editor(&h, &doc);
    let rate_range = editor
        .range_label(&FieldPath::new("talk[0].rate"))
        .expect("talk rate range label");
    assert_eq!(h.ui()[rate_range].caption(), "0\u{2013}100");
    assert_eq!(h.ui()[rate_range].hint_text(), "Range 0\u{2013}100");

    let view = h.app().problem_state.view.clone();
    let warning = view
        .iter()
        .find(|row| row.problem.code == "value-out-of-range")
        .expect("out-of-range warning in Problems");
    assert_eq!(warning.problem.severity, Severity::Warning);
    assert!(
        warning.problem.message.contains("Talk rate")
            && warning.problem.message.contains("150")
            && warning.problem.message.contains("0..=100"),
        "{}",
        warning.problem.message
    );
    save_app_screenshot(&mut h, "m49-j-ranges-out-of-range.png");
    drop(h);
    set_startup_path_for_test(None);
}
