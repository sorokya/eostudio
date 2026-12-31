//! Round 2 grids (plan 2A): spreadsheet entry, whole-selection row commands,
//! tab-separated clipboard with review dialog, one context menu, remembered
//! column widths, Esc restoring invalid cells and typed drop percentages.

use super::harness::*;

use bevel::{Key as BevelKey, ModalResult};
use eostudio_core::drops::effective_drop_rates;

fn settle(h: &mut Harness<App>) {
    h.paint();
    h.paint();
}

fn status_message(h: &mut Harness<App>) -> String {
    let status = h.app().status;
    h.ui()[status]
        .text(crate::shell::status::MESSAGE)
        .unwrap_or_default()
        .to_owned()
}

fn value(h: &Harness<App>, target: &RecordRef, path: &str) -> Value {
    edit::value_at(
        &h.app().open.as_ref().expect("open project").project,
        target,
        &FieldPath::new(path),
    )
    .expect("value")
}

fn undo_cursor(h: &Harness<App>, doc: &DocKey) -> usize {
    h.app()
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .expect("document")
        .undo
        .cursor()
}

struct NpcGrid {
    doc: DocKey,
    target: RecordRef,
    grid: Handle<Grid<Msg>>,
    path: FieldPath,
    columns: Vec<crate::editor::record::GridColumnSpec>,
    project: std::sync::Arc<Project>,
}

fn open_drops_grid(label: &str) -> Option<(Harness<App>, TempDir, TestHooks, NpcGrid)> {
    let (mut h, temp, hooks, project) = g1_import_project_full(label)?;
    let key = npc_with_drops(&project).expect("npc with drops");
    let doc = m47_v1_open_record(&mut h, "npcs", &key);
    select_doc_tab(&mut h, &doc, "Drops");
    settle(&mut h);
    let (grid, columns) = {
        let editor = w2_editor(&h, &doc);
        let binding = editor
            .grids
            .get(&FieldPath::new("drops[0].drops"))
            .expect("drops grid");
        (binding.grid, binding.columns.clone())
    };
    Some((
        h,
        temp,
        hooks,
        NpcGrid {
            doc,
            target: RecordRef::new("npcs", key),
            grid,
            path: FieldPath::new("drops[0].drops"),
            columns,
            project,
        },
    ))
}

fn open_drops_grid_at(
    label: &str,
    width: u32,
    height: u32,
) -> Option<(Harness<App>, TempDir, TestHooks, NpcGrid)> {
    let server = eostudio_testdata::server()?;
    let client_dir = eostudio_testdata::client()?;
    let temp = TempDir::new(label);
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("config dir");
    import_test_project_with_client_full(&server, &client_dir, &project_dir);
    let hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(width, height).expect("a GPU adapter");
    let deadline = Instant::now() + Duration::from_secs(60);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "project load timed out");
        let _ = h.wait_for_message(Duration::from_millis(100));
    }
    let form = h.app().form;
    {
        let __r = h.ui().form_rect(form).unwrap_or_default();
        h.ui()
            .set_form_bounds(form, __r.x, __r.y, width as i32, height as i32)
    };
    maximize_main_form(&mut h);
    let project = h.app().open.as_ref().unwrap().project.clone();
    let key = npc_with_drops(&project).expect("npc with drops");
    let doc = m47_v1_open_record(&mut h, "npcs", &key);
    select_doc_tab(&mut h, &doc, "Drops");
    settle(&mut h);
    let (grid, columns) = {
        let editor = w2_editor(&h, &doc);
        let binding = editor
            .grids
            .get(&FieldPath::new("drops[0].drops"))
            .expect("drops grid");
        (binding.grid, binding.columns.clone())
    };
    Some((
        h,
        temp,
        hooks,
        NpcGrid {
            doc,
            target: RecordRef::new("npcs", key),
            grid,
            path: FieldPath::new("drops[0].drops"),
            columns,
            project,
        },
    ))
}

fn column_index(columns: &[crate::editor::record::GridColumnSpec], field: &str) -> usize {
    columns
        .iter()
        .position(|column| {
            column
                .field
                .as_ref()
                .is_some_and(|candidate| candidate.name == field)
        })
        .unwrap_or_else(|| panic!("column {field}"))
}

fn chance_index(columns: &[crate::editor::record::GridColumnSpec]) -> usize {
    columns
        .iter()
        .position(|column| column.label == "Chance")
        .expect("Chance column")
}

fn ensure_rows(h: &mut Harness<App>, npc: &NpcGrid, rows: usize) {
    for _ in 0..rows {
        let count = match value(h, &npc.target, npc.path.as_str()) {
            Value::List(rows) => rows.len(),
            _ => 0,
        };
        if count >= rows {
            break;
        }
        h.send(Msg::Editor(EditorMsg::AddRow {
            doc: npc.doc.clone(),
            path: npc.path.clone(),
        }));
        settle(h);
    }
    let pick = h.app().ref_ui.picker.pick_list();
    let pick_open = h.ui().get(pick).is_some_and(|pick| pick.is_open());
    if pick_open {
        h.send(Msg::Ref(RefMsg::Cancelled));
        settle(h);
    }
    h.focus_widget(npc.grid);
    settle(h);
}

fn open_synthetic_project(
    label: &str,
    build: impl FnOnce(&mut Project),
) -> Option<(Harness<App>, TempDir, TestHooks, std::sync::Arc<Project>)> {
    let temp = TempDir::new(label);
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("config dir");
    fs::create_dir_all(&project_dir).expect("project dir");
    let root = project_dir.to_string_lossy().into_owned();
    let mut project = Project::from_preset("0.3.x", "Grids Test").expect("preset");
    build(&mut project);
    project.save(&NativeFs, &root).expect("save project");
    let hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    let deadline = Instant::now() + Duration::from_secs(60);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "project load timed out");
        let _ = h.wait_for_message(Duration::from_millis(100));
    }
    let project = h.app().open.as_ref().expect("open").project.clone();
    Some((h, temp, hooks, project))
}

struct EmptyShop {
    doc: DocKey,
    target: RecordRef,
    grid: Handle<Grid<Msg>>,
}

fn add_blank_shop(project: &mut Project, key_name: &str, display_name: &str) -> Key {
    let schema = project.schema("shops").expect("shops schema").clone();
    let mut shop = eostudio_core::project::blank_record(&schema);
    shop.insert("name".to_owned(), Value::Str(display_name.to_owned()));
    let key = Key::new(key_name).expect("shop key");
    project.insert_record("shops", key.clone(), shop);
    key
}

fn add_item(project: &mut Project, key_name: &str, display_name: &str) -> Key {
    let schema = project.schema("items").expect("items schema").clone();
    let mut item = eostudio_core::project::blank_record(&schema);
    item.insert("name".to_owned(), Value::Str(display_name.to_owned()));
    let key = Key::new(key_name).expect("item key");
    project.insert_record("items", key.clone(), item);
    key
}

fn open_empty_shop(
    label: &str,
    items: &[(&str, &str)],
) -> Option<(Harness<App>, TempDir, TestHooks, EmptyShop)> {
    let (mut h, temp, hooks, project) = open_synthetic_project(label, |project| {
        for (key, name) in items {
            add_item(project, key, name);
        }
        add_blank_shop(project, "grids_shop", "Grids Shop");
    })?;
    let shop_key = Key::new("grids_shop").expect("shop key");
    let doc = m47_v1_open_record(&mut h, "shops", &shop_key);
    settle(&mut h);
    let grid = {
        let editor = w2_editor(&h, &doc);
        editor
            .grids
            .get(&FieldPath::new("trades"))
            .expect("trades grid")
            .grid
    };
    let _ = project;
    Some((
        h,
        temp,
        hooks,
        EmptyShop {
            doc,
            target: RecordRef::new("shops", shop_key),
            grid,
        },
    ))
}

struct ShopFixture {
    source_doc: DocKey,
    source_target: RecordRef,
    source_key: Key,
    dest_key: Key,
    dest_doc: DocKey,
    crafts_path: FieldPath,
    craft_index: usize,
    crafts_grid: Handle<Grid<Msg>>,
    project: std::sync::Arc<Project>,
}

fn open_shop_with_crafts(label: &str) -> Option<(Harness<App>, TempDir, TestHooks, ShopFixture)> {
    let server = eostudio_testdata::server()?;
    let client_dir = eostudio_testdata::client()?;
    let temp = TempDir::new(label);
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("config dir");
    import_test_project_with_client_full(&server, &client_dir, &project_dir);
    let hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    let deadline = Instant::now() + Duration::from_secs(60);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "project load timed out");
        let _ = h.wait_for_message(Duration::from_millis(100));
    }
    let project = h.app().open.as_ref().expect("open").project.clone();
    let shops = project.tables.get("shops").expect("shops");
    let (source_key, craft_index) = shops.iter().find_map(|(key, record)| {
        let Some(Value::List(crafts)) = record.get("crafts") else {
            return None;
        };
        if crafts.is_empty() {
            return None;
        }
        let index = crafts
            .iter()
            .position(|craft| {
                let Value::Struct(record) = craft else {
                    return false;
                };
                matches!(
                    record.get("ingredients"),
                    Some(Value::List(ingredients)) if !ingredients.is_empty()
                )
            })
            .unwrap_or(0);
        Some((key.clone(), index))
    })?;
    let dest_key = shops
        .keys()
        .find(|key| *key != &source_key)
        .cloned()
        .expect("a second shop");
    let source_doc = m47_v1_open_record(&mut h, "shops", &source_key);
    settle(&mut h);
    h.send(Msg::Editor(EditorMsg::SectionTab {
        doc: source_doc.clone(),
        tab: 0,
        section: 1,
    }));
    settle(&mut h);
    let crafts_path = FieldPath::new("crafts");
    let crafts_grid = {
        let editor = w2_editor(&h, &source_doc);
        editor.grids.get(&crafts_path).expect("crafts grid").grid
    };
    let dest_doc = DocKey::Record {
        table: "shops".to_owned(),
        key: dest_key.clone(),
    };
    Some((
        h,
        temp,
        hooks,
        ShopFixture {
            source_doc,
            source_target: RecordRef::new("shops", source_key.clone()),
            source_key,
            dest_key,
            dest_doc,
            crafts_path,
            craft_index,
            crafts_grid,
            project,
        },
    ))
}

fn grid_for(
    h: &Harness<App>,
    doc: &DocKey,
    path: &str,
) -> Option<(
    Handle<Grid<Msg>>,
    Vec<crate::editor::record::GridColumnSpec>,
)> {
    let editor = h
        .app()
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .and_then(|document| document.editor.as_ref())?;
    let binding = editor.grids.get(&FieldPath::new(path))?;
    Some((binding.grid, binding.columns.clone()))
}

fn visible_button(h: &mut Harness<App>, form: bevel::FormId, caption: &str) -> Handle<Button<Msg>> {
    let candidates = h.widgets::<Button<Msg>>();
    candidates
        .into_iter()
        .find(|button| {
            h.widget_rect(*button).is_some()
                && h.ui().form_of(*button) == Some(form)
                && h.ui()[*button].caption().replace('&', "") == caption
        })
        .unwrap_or_else(|| panic!("visible {caption} button"))
}

fn assert_button_inside_form(h: &mut Harness<App>, form: bevel::FormId, caption: &str) {
    let button = visible_button(h, form, caption);
    let rect = h.widget_rect(button).expect("button rect");
    let form_rect = h.form_rect(form).expect("form rect");
    assert!(
        rect.x >= form_rect.x
            && rect.y >= form_rect.y
            && rect.right() <= form_rect.right()
            && rect.bottom() <= form_rect.bottom(),
        "{caption} {rect:?} is inside the form {form_rect:?}"
    );
}

fn refresh_grid_commands(h: &mut Harness<App>, doc: &DocKey, path: &str, row: usize) {
    h.send(Msg::Editor(EditorMsg::GridSelected {
        doc: doc.clone(),
        path: FieldPath::new(path),
        row,
    }));
    settle(h);
}

fn dialog_label_captions(h: &mut Harness<App>, form: bevel::FormId) -> Vec<String> {
    let labels = h.widgets::<Label>();
    let mut out = Vec::new();
    for label in labels {
        if h.widget_rect(label).is_some() && h.ui().form_of(label) == Some(form) {
            out.push(h.ui()[label].caption().to_owned());
        }
    }
    out
}

struct TalkGrid {
    doc: DocKey,
    target: RecordRef,
    grid: Handle<Grid<Msg>>,
}

fn open_talk_grid(label: &str) -> Option<(Harness<App>, TempDir, TestHooks, TalkGrid)> {
    let (mut h, temp, hooks, _project) = open_synthetic_project(label, |project| {
        let npc_key = Key::new("talker").expect("npc key");
        let npc_schema = project.schema("npcs").expect("npcs").clone();
        let mut npc = eostudio_core::project::blank_record(&npc_schema);
        npc.insert("name".into(), Value::Str("Talker".into()));
        project.insert_record("npcs", npc_key.clone(), npc);
        let talk_schema = project.schema("talk").expect("talk").clone();
        let mut talk = eostudio_core::project::blank_record(&talk_schema);
        talk.insert("npc_id".into(), Value::Ref(RefValue::Key(npc_key.clone())));
        talk.insert("rate".into(), Value::Int(100));
        let mut rows = Vec::new();
        for message in ["First", "Second"] {
            let mut row = Record::new();
            row.insert("message".into(), Value::Str(message.to_owned()));
            rows.push(Value::Struct(row));
        }
        talk.insert("messages".into(), Value::List(rows));
        project.set_attached("talk", &npc_key, vec![talk]);
    })?;
    let npc_key = Key::new("talker").expect("npc key");
    let doc = m47_v1_open_record(&mut h, "npcs", &npc_key);
    select_doc_tab(&mut h, &doc, "Talk");
    settle(&mut h);
    let (grid, _) = grid_for(&h, &doc, "talk[0].messages")?;
    Some((
        h,
        temp,
        hooks,
        TalkGrid {
            doc,
            target: RecordRef::new("npcs", npc_key),
            grid,
        },
    ))
}

#[test]
fn ux_grids_entry_mode_tabs_adds_and_opens_the_picker() {
    let Some((mut h, _temp, _hooks, npc)) = open_drops_grid("ux-grids-entry") else {
        eprintln!("skipping ux_grids_entry_mode_tabs_adds_and_opens_the_picker: test data missing");
        return;
    };
    let grid = npc.grid;
    h.focus_widget(grid);
    h.ui()[grid].set_selected(Some((0, 0)));
    h.paint();
    h.press_key(InputKey::Tab, Modifiers::NONE);
    settle(&mut h);
    assert_eq!(h.ui()[grid].caret(), Some((0, 1)), "Tab moves right");
    h.press_key(InputKey::Tab, Modifiers::SHIFT);
    settle(&mut h);
    assert_eq!(h.ui()[grid].caret(), Some((0, 0)), "Shift+Tab moves back");

    let before_rows = h.ui()[grid].rows();
    let last_row = before_rows.saturating_sub(1);
    let last_col = h.ui()[grid].cols().saturating_sub(1);
    h.ui()[grid].set_selected(Some((last_row, last_col)));
    h.press_key(InputKey::Tab, Modifiers::NONE);
    settle(&mut h);
    assert_eq!(
        h.ui()[grid].rows(),
        before_rows + 1,
        "Tab past the last cell adds a row"
    );
    assert_eq!(
        h.ui()[grid].caret(),
        Some((before_rows, 0)),
        "the new row selects its first cell"
    );
    let pick = h.app().ref_ui.picker.pick_list();
    assert!(
        h.ui()[pick].is_open(),
        "a reference first cell opens its picker"
    );
    assert!(h.app().pending_new_row.is_some());
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);
    assert!(!h.ui()[pick].is_open(), "Esc closes the picker");
    // Leaving the untouched keyboard-added row removes it again.
    h.send(Msg::Editor(EditorMsg::GridEscape {
        doc: npc.doc.clone(),
        path: npc.path.clone(),
        row: before_rows,
        col: 0,
    }));
    settle(&mut h);
    assert_eq!(
        h.ui()[grid].rows(),
        before_rows,
        "an untouched keyboard-added row goes away when left"
    );
    assert_eq!(
        undo_cursor(&h, &npc.doc),
        0,
        "the row is removed from undo too"
    );
    assert!(
        !h.has_focus(grid),
        "Esc leaves the grid for the next control when there is no error"
    );

    // Down on the last row adds a row too; the Add button focuses and opens too.
    h.focus_widget(grid);
    h.ui()[grid].set_selected(Some((last_row, 0)));
    h.press_key(InputKey::Down, Modifiers::NONE);
    settle(&mut h);
    assert_eq!(
        h.ui()[grid].rows(),
        before_rows + 1,
        "Down on last row adds"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);
    // Dismiss any picker left open by the keyboard append before clicking Add.
    if h.ui()[pick].is_open() {
        h.send(Msg::Ref(RefMsg::Cancelled));
        settle(&mut h);
    }
    h.send(Msg::Editor(EditorMsg::GridEscape {
        doc: npc.doc.clone(),
        path: npc.path.clone(),
        row: before_rows,
        col: 0,
    }));
    settle(&mut h);
    h.focus_widget(grid);
    let add = h
        .widgets::<Button<Msg>>()
        .into_iter()
        .find(|button| {
            h.widget_rect(*button).is_some() && h.ui()[*button].caption().replace('&', "") == "Add"
        })
        .expect("Add button");
    h.click_widget(add);
    settle(&mut h);
    assert_eq!(h.ui()[grid].rows(), before_rows + 1);
    assert_eq!(h.ui()[grid].caret(), Some((before_rows, 0)));
    assert!(
        h.ui()[pick].is_open(),
        "Add opens the first reference picker"
    );
}

#[test]
fn ux_grids_row_commands_use_whole_selection_and_one_undo() {
    let Some((mut h, _temp, _hooks, npc)) = open_drops_grid("ux-grids-rows") else {
        eprintln!("skipping ux_grids_row_commands_use_whole_selection_and_one_undo: data missing");
        return;
    };
    let grid = npc.grid;
    h.focus_widget(grid);
    ensure_rows(&mut h, &npc, 4);
    let start_rows = h.ui()[grid].rows();
    assert!(start_rows >= 4);

    let rows_values = |h: &Harness<App>| match value(h, &npc.target, npc.path.as_str()) {
        Value::List(rows) => rows,
        _ => panic!("drops list"),
    };
    h.ui()[grid].select_range((0, 0), (1, 0));
    let cursor = undo_cursor(&h, &npc.doc);
    h.press_key(InputKey::Char('d'), command_modifiers());
    settle(&mut h);
    assert_eq!(
        h.ui()[grid].rows(),
        start_rows + 2,
        "Ctrl+D duplicates both"
    );
    assert_eq!(
        undo_cursor(&h, &npc.doc),
        cursor + 1,
        "duplicate is one undo"
    );
    assert_eq!(
        h.ui()[grid].selection(),
        Some(((0, 0), (1, 0))),
        "the selection stays selected"
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert_eq!(h.ui()[grid].rows(), start_rows);

    // Move the two-row block down with Alt+Down and back with Alt+Up.
    let before = rows_values(&h);
    h.ui()[grid].select_range((0, 0), (1, 0));
    h.press_key(InputKey::Down, Modifiers::ALT);
    settle(&mut h);
    assert_eq!(h.ui()[grid].selection(), Some(((1, 0), (2, 0))));
    let after = rows_values(&h);
    assert_eq!(
        after[0],
        before[2].clone(),
        "the row after the block moved above it"
    );
    assert_eq!(after[1], before[0].clone());
    assert_eq!(after[2], before[1].clone());
    assert_eq!(undo_cursor(&h, &npc.doc), cursor + 1);
    h.press_key(InputKey::Up, Modifiers::ALT);
    settle(&mut h);
    assert_eq!(h.ui()[grid].selection(), Some(((0, 0), (1, 0))));
    assert_eq!(rows_values(&h)[0], before[0]);
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);

    // Insert adds one blank row per selected row and keeps the selection on
    // the original rows now shifted down.
    ensure_rows(&mut h, &npc, 3);
    let before_insert_rows = h.ui()[grid].rows();
    h.ui()[grid].select_range((1, 0), (2, 0));
    h.focus_widget(grid);
    h.press_key(InputKey::Insert, Modifiers::NONE);
    settle(&mut h);
    assert_eq!(h.ui()[grid].rows(), before_insert_rows + 2);
    assert_eq!(
        h.ui()[grid].selection(),
        Some(((3, 0), (4, 0))),
        "the original selection stays selected after the inserted rows"
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert_eq!(h.ui()[grid].rows(), before_insert_rows);

    // Delete and the Remove button remove both selected rows in one step.
    h.ui()[grid].select_range((0, 0), (1, 0));
    h.focus_widget(grid);
    let cursor = undo_cursor(&h, &npc.doc);
    h.send(Msg::Menu(MenuMsg::Delete));
    settle(&mut h);
    assert_eq!(h.ui()[grid].rows(), before_insert_rows - 2);
    assert_eq!(undo_cursor(&h, &npc.doc), cursor + 1);
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert_eq!(h.ui()[grid].rows(), before_insert_rows);
    h.ui()[grid].select_range((0, 0), (1, 0));
    let remove = h
        .widgets::<Button<Msg>>()
        .into_iter()
        .find(|button| {
            h.widget_rect(*button).is_some()
                && h.ui()[*button].caption().replace('&', "") == "Remove"
        })
        .expect("Remove button");
    h.click_widget(remove);
    settle(&mut h);
    assert_eq!(h.ui()[grid].rows(), before_insert_rows - 2);
}

#[test]
fn ux_grids_copy_single_cell_and_paste_spreadsheet_text() {
    let Some((mut h, _temp, _hooks, npc)) = open_drops_grid("ux-grids-clipboard") else {
        eprintln!("skipping ux_grids_copy_single_cell_and_paste_spreadsheet_text: data missing");
        return;
    };
    let grid = npc.grid;
    let min_col = column_index(&npc.columns, "min_amount");
    let max_col = column_index(&npc.columns, "max_amount");
    let chance_col = chance_index(&npc.columns);
    ensure_rows(&mut h, &npc, 2);
    // Select a single cell and paste into another cell.
    h.ui()[grid].set_selected(Some((0, min_col)));
    h.focus_widget(grid);
    h.send(Msg::Menu(MenuMsg::Copy));
    settle(&mut h);
    let copied = h.clipboard().to_owned();
    h.ui()[grid].set_selected(Some((0, max_col)));
    h.send(Msg::Menu(MenuMsg::Paste));
    settle(&mut h);
    assert_eq!(
        h.ui()[grid].cell(0, max_col),
        copied,
        "a copied single cell pastes into another cell"
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);

    // Paste a tab-separated block starting at min_amount: numbers and rate.
    h.set_clipboard("2\t3\t1600\t");
    h.ui()[grid].set_selected(Some((0, min_col)));
    h.focus_widget(grid);
    let cursor = undo_cursor(&h, &npc.doc);
    h.send(Msg::Menu(MenuMsg::Paste));
    settle(&mut h);
    assert_eq!(
        value(&h, &npc.target, "drops[0].drops[0].min_amount"),
        Value::Int(2)
    );
    assert_eq!(
        value(&h, &npc.target, "drops[0].drops[0].max_amount"),
        Value::Int(3)
    );
    assert_eq!(
        value(&h, &npc.target, "drops[0].drops[0].rate"),
        Value::Int(1600)
    );
    assert_eq!(h.ui()[grid].cell(0, chance_col), "2.50%");
    assert_eq!(
        undo_cursor(&h, &npc.doc),
        cursor + 1,
        "paste is one undo step"
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);

    // Empty grid paste adds rows.
    h.set_clipboard("2\t3\t1600");
    h.ui()[grid].set_selected(Some((0, min_col)));
    h.focus_widget(grid);
    h.send(Msg::Menu(MenuMsg::Paste));
    settle(&mut h);
    assert_eq!(
        value(&h, &npc.target, "drops[0].drops[0].rate"),
        Value::Int(1600)
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
}

#[test]
fn ux_grids_paste_reference_names_matches_and_unknown_dialog() {
    let Some((mut h, _temp, _hooks, npc)) = open_drops_grid("ux-grids-paste-refs") else {
        eprintln!(
            "skipping ux_grids_paste_reference_names_matches_and_unknown_dialog: data missing"
        );
        return;
    };
    let grid = npc.grid;
    let min_col = column_index(&npc.columns, "min_amount");
    ensure_rows(&mut h, &npc, 1);
    let current_key = match value(&h, &npc.target, "drops[0].drops[0].item_id") {
        Value::Ref(RefValue::Key(key)) => key,
        other => panic!("item ref: {other:?}"),
    };
    let target = unique_item_picker_target(&npc.project, &current_key);
    // Paste display name uppercase plus a min value; matching ignores case.
    h.set_clipboard(&format!("{}\t2", target.name.to_uppercase()));
    h.ui()[grid].set_selected(Some((0, 0)));
    h.focus_widget(grid);
    h.send(Msg::Menu(MenuMsg::Paste));
    settle(&mut h);
    assert_eq!(
        value(&h, &npc.target, "drops[0].drops[0].item_id"),
        Value::Ref(RefValue::Key(target.key.clone())),
        "reference name matched ignoring case"
    );
    assert_eq!(
        value(&h, &npc.target, "drops[0].drops[0].min_amount"),
        Value::Int(2)
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);

    // Unknown name and bad number appear in one review dialog; leaving the
    // name empty writes (none), and the bad number is left unchanged.
    let old_min = value(&h, &npc.target, "drops[0].drops[0].min_amount");
    h.set_clipboard("No Such Item At All\tnot a number");
    h.ui()[grid].set_selected(Some((0, 0)));
    h.focus_widget(grid);
    h.send(Msg::Menu(MenuMsg::Paste));
    settle(&mut h);
    let dialog_form = h
        .app()
        .grid_paste_dialog
        .as_ref()
        .map(|dialog| dialog.form)
        .expect("paste review dialog opens");
    let combos: Vec<_> = h
        .widgets::<bevel::ComboBox<Msg>>()
        .into_iter()
        .filter(|combo| {
            h.widget_rect(*combo).is_some() && h.ui().form_of(*combo) == Some(dialog_form)
        })
        .collect();
    assert_eq!(combos.len(), 1, "one picker for the unknown reference");
    let visible_labels: Vec<_> = h
        .widgets::<bevel::Label>()
        .into_iter()
        .filter(|label| h.widget_rect(*label).is_some())
        .collect();
    let texts: Vec<String> = visible_labels
        .iter()
        .map(|label| h.ui()[*label].caption().to_owned())
        .collect();
    assert!(
        texts.iter().any(|text| text.contains("No Such Item")),
        "dialog names the unknown reference: {texts:?}"
    );
    assert!(
        texts.iter().any(|text| text.contains("not a whole number")),
        "same dialog lists the bad number: {texts:?}"
    );
    h.send(Msg::Editor(EditorMsg::GridPasteResult {
        doc: npc.doc.clone(),
        result: ModalResult::Ok,
    }));
    settle(&mut h);
    assert!(h.app().grid_paste_dialog.is_none());
    assert_eq!(
        value(&h, &npc.target, "drops[0].drops[0].item_id"),
        Value::Ref(RefValue::None),
        "leaving the unknown name empty clears the reference"
    );
    assert_eq!(
        value(&h, &npc.target, "drops[0].drops[0].min_amount"),
        old_min,
        "the bad number cell was not changed"
    );
    assert!(!status_message(&mut h).contains("not"));
    let _ = (dialog_form, min_col);

    // A huge paste is refused with a plain message and changes nothing.
    let before = value(&h, &npc.target, "drops[0].drops[0].min_amount");
    let huge = (0..1005).map(|_| "1\t2\t3").collect::<Vec<_>>().join("\n");
    h.set_clipboard(&huge);
    h.ui()[grid].set_selected(Some((0, min_col)));
    h.focus_widget(grid);
    h.send(Msg::Menu(MenuMsg::Paste));
    settle(&mut h);
    assert!(h.app().grid_paste_dialog.is_none());
    assert!(
        status_message(&mut h).contains("too many") || status_message(&mut h).contains("too large"),
        "refusal message is plain: {}",
        status_message(&mut h)
    );
    assert_eq!(
        value(&h, &npc.target, "drops[0].drops[0].min_amount"),
        before
    );
}

#[test]
fn ux_grids_context_menu_has_the_actions_and_coordinates_last() {
    let Some((mut h, _temp, _hooks, npc)) = open_drops_grid("ux-grids-menu") else {
        eprintln!(
            "skipping ux_grids_context_menu_has_the_actions_and_coordinates_last: data missing"
        );
        return;
    };
    let grid = npc.grid;
    ensure_rows(&mut h, &npc, 2);
    let rect = h.widget_rect(grid).expect("grid visible");
    // A cell point inside row 0 col 0.
    let point = Point::new(rect.x + 40, rect.y + 2 + 24 + 12);
    h.right_click(point);
    settle(&mut h);
    let items = h.menu_items();
    let captions: Vec<String> = items
        .iter()
        .map(|(caption, _)| caption.replace('&', ""))
        .collect();
    for expected in [
        "Pick",
        "Open",
        "Duplicate",
        "Move Up",
        "Move Down",
        "Cut",
        "Copy",
        "Paste",
        "Delete",
    ] {
        assert!(
            captions.iter().any(|caption| caption.contains(expected)),
            "context menu has {expected}: {captions:?}"
        );
    }
    let pick_pos = captions
        .iter()
        .position(|c| c.contains("Pick"))
        .unwrap_or(usize::MAX);
    let delete_pos = captions
        .iter()
        .position(|c| c.contains("Delete"))
        .unwrap_or(0);
    assert!(pick_pos < delete_pos, "menu is ordered: {captions:?}");
    if let Some(map_pick) = captions.iter().position(|c| c.contains("Pick on Map")) {
        assert!(
            map_pick >= captions.len().saturating_sub(2),
            "coordinate entries stay at the end: {captions:?}"
        );
    }
    // Choosing Duplicate from the right-click menu runs the row command in
    // one undo step.
    let before = h.ui()[grid].rows();
    let duplicate = captions
        .iter()
        .position(|caption| caption.contains("Duplicate"))
        .expect("Duplicate item");
    for _ in 0..=duplicate {
        h.press_key(InputKey::Down, Modifiers::NONE);
    }
    h.press_key(InputKey::Enter, Modifiers::NONE);
    settle(&mut h);
    assert_eq!(h.ui()[grid].rows(), before + 1);
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert_eq!(h.ui()[grid].rows(), before);

    // The same menu is reachable with the keyboard context-menu key.
    h.focus_widget(grid);
    h.press_key(BevelKey::ContextMenu, Modifiers::NONE);
    settle(&mut h);
    assert!(!h.menu_items().is_empty());
    h.press_key(BevelKey::Escape, Modifiers::NONE);
}

#[test]
fn ux_grids_column_widths_stay_and_are_saved_per_table_and_column() {
    let Some((mut h, _temp, _hooks, npc)) = open_drops_grid("ux-grids-widths") else {
        eprintln!("skipping ux_grids_column_widths_stay_and_are_saved: data missing");
        return;
    };
    let grid = npc.grid;
    let col = column_index(&npc.columns, "min_amount");
    let old_width = h.ui()[grid].columns()[col].width();
    let rect = h.widget_rect(grid).expect("grid rect");
    let left: i32 = h.ui()[grid].columns()[..col]
        .iter()
        .map(|column| column.width())
        .sum();
    let edge_x = rect.x + 2 + left + old_width;
    let header_y = rect.y + 2 + 10;
    h.drag(
        Point::new(edge_x, header_y),
        Point::new(edge_x + 60, header_y),
    );
    settle(&mut h);
    let new_width = h.ui()[grid].columns()[col].width();
    assert!(
        (new_width - (old_width + 60)).abs() <= 3,
        "dragging the divider widened {old_width} -> {new_width}"
    );
    let width_after_drag = new_width;

    // Editing another cell must not autosize the user-set column.
    h.ui()[grid].set_selected(Some((0, col)));
    h.focus_widget(grid);
    h.press_key(InputKey::F(2), Modifiers::NONE);
    h.type_text("123456789");
    h.press_key(InputKey::Enter, Modifiers::NONE);
    settle(&mut h);
    assert_eq!(
        h.ui()[grid].columns()[col].width(),
        width_after_drag,
        "the user-set width stays after an edit"
    );

    // Close and reopen the record: the saved width comes back.
    m47_v1_close_all_docs(&mut h);
    let doc = m47_v1_open_record(&mut h, "npcs", &npc.target.key);
    select_doc_tab(&mut h, &doc, "Drops");
    settle(&mut h);
    let reopened = {
        let editor = w2_editor(&h, &doc);
        editor
            .grids
            .get(&npc.path)
            .map(|grid| grid.grid)
            .expect("grid")
    };
    assert_eq!(
        h.ui()[reopened].columns()[col].width(),
        width_after_drag,
        "saved column width is restored on reopen"
    );
}

#[test]
fn ux_grids_escape_restores_invalid_cell_and_drop_percent_marks_cut_rows() {
    let Some((mut h, _temp, _hooks, npc)) = open_drops_grid("ux-grids-rates") else {
        eprintln!(
            "skipping ux_grids_escape_restores_invalid_cell_and_drop_percent_marks_cut_rows: data missing"
        );
        return;
    };
    let grid = npc.grid;
    let min_col = column_index(&npc.columns, "min_amount");
    let max_col = column_index(&npc.columns, "max_amount");
    let rate_col = column_index(&npc.columns, "rate");
    let chance_col = chance_index(&npc.columns);
    ensure_rows(&mut h, &npc, 2);

    // New drop rows start at amount 1 to 1 from schema defaults.
    let last = h.ui()[grid].rows() - 1;
    assert_eq!(
        value(
            &h,
            &npc.target,
            &format!("drops[0].drops[{last}].min_amount")
        ),
        Value::Int(1)
    );
    assert_eq!(
        value(
            &h,
            &npc.target,
            &format!("drops[0].drops[{last}].max_amount")
        ),
        Value::Int(1)
    );

    // Typing a percentage into Chance stores the converted rate.
    h.ui()[grid].set_selected(Some((0, chance_col)));
    h.focus_widget(grid);
    h.press_key(InputKey::F(2), Modifiers::NONE);
    h.type_text("2.5%");
    h.press_key(InputKey::Enter, Modifiers::NONE);
    settle(&mut h);
    assert_eq!(
        value(&h, &npc.target, "drops[0].drops[0].rate"),
        Value::Int(1600)
    );
    assert_eq!(h.ui()[grid].cell(0, chance_col), "2.50%");
    assert_eq!(h.ui()[grid].cell(0, rate_col), "1600");
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);

    // Typing without a percent sign works too.
    h.ui()[grid].set_selected(Some((0, chance_col)));
    h.focus_widget(grid);
    h.press_key(InputKey::F(2), Modifiers::NONE);
    h.type_text("2.5");
    h.press_key(InputKey::Enter, Modifiers::NONE);
    settle(&mut h);
    assert_eq!(
        value(&h, &npc.target, "drops[0].drops[0].rate"),
        Value::Int(1600)
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);

    // An invalid number in a cell is kept red; Esc restores the stored value.
    let old_min = value(&h, &npc.target, "drops[0].drops[0].min_amount");
    h.ui()[grid].set_selected(Some((0, min_col)));
    h.focus_widget(grid);
    h.press_key(InputKey::F(2), Modifiers::NONE);
    h.type_text("abc");
    h.press_key(InputKey::Enter, Modifiers::NONE);
    settle(&mut h);
    assert_eq!(h.ui()[grid].cell(0, min_col), "abc");
    assert_eq!(
        h.ui()[grid].cell_color(0, min_col),
        Some(TextColor::Role(ColorRole::ErrorText))
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);
    assert_eq!(
        value(&h, &npc.target, "drops[0].drops[0].min_amount"),
        old_min
    );
    assert_ne!(h.ui()[grid].cell(0, min_col), "abc");
    assert_ne!(
        h.ui()[grid].cell_color(0, min_col),
        Some(TextColor::Role(ColorRole::ErrorText)),
        "Esc clears the cell error"
    );

    // An invalid percentage also clears on Esc.
    let old_rate = value(&h, &npc.target, "drops[0].drops[0].rate");
    h.ui()[grid].set_selected(Some((0, chance_col)));
    h.focus_widget(grid);
    h.press_key(InputKey::F(2), Modifiers::NONE);
    h.type_text("nope");
    h.press_key(InputKey::Enter, Modifiers::NONE);
    settle(&mut h);
    assert_eq!(h.ui()[grid].cell(0, chance_col), "nope");
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);
    assert_eq!(value(&h, &npc.target, "drops[0].drops[0].rate"), old_rate);
    assert_ne!(h.ui()[grid].cell(0, chance_col), "nope");

    // Two rows totalling over 100%: each Chance shows its effective chance and
    // the cut row is marked.
    let count = match value(&h, &npc.target, npc.path.as_str()) {
        Value::List(rows) => rows.len(),
        _ => 0,
    };
    assert!(count >= 2);
    for (row, rate) in [(0usize, 50_000i64), (1usize, 20_000i64)] {
        let rate_cell = format!("drops[{row}].rate");
        h.send(Msg::Editor(EditorMsg::Cell {
            doc: npc.doc.clone(),
            path: npc.path.clone(),
            row,
            col: rate_col,
            text: rate.to_string(),
        }));
        settle(&mut h);
        let _ = rate_cell;
    }
    let rates = [50_000, 20_000];
    let effective = effective_drop_rates(&[50_000, 20_000]);
    assert_eq!(effective, vec![50_000, 14_000]);
    assert_eq!(
        h.ui()[grid].cell(0, chance_col),
        "78.125%",
        "stored 50,000 rate shows as its percentage"
    );
    assert_eq!(
        h.ui()[grid].cell(1, chance_col),
        "21.875%",
        "cut row shows its real effective chance"
    );
    assert_eq!(
        h.ui()[grid].cell_color(1, chance_col),
        Some(TextColor::Role(ColorRole::ErrorText)),
        "the cut row is marked"
    );
    let hint = h.ui()[grid]
        .cell_hint(1, chance_col)
        .unwrap_or("")
        .to_owned();
    assert_eq!(
        hint, "Drops at 21.875% instead of 31.25%: the rows above already use 78.125%.",
        "cut row tooltip explains the percentages"
    );
    // A zero-chance row is warned as never dropping.
    h.send(Msg::Editor(EditorMsg::Cell {
        doc: npc.doc.clone(),
        path: npc.path.clone(),
        row: 0,
        col: rate_col,
        text: "0".to_owned(),
    }));
    settle(&mut h);
    h.ui()[grid].set_selected(Some((0, rate_col)));
    h.ui()[grid].set_selected(Some((0, chance_col)));
    h.paint();
    let zero_hint = h.ui()[grid].cell_hint(0, rate_col).unwrap_or("").to_owned();
    assert!(
        zero_hint.contains("never drops") || zero_hint.contains("chance is 0"),
        "zero-chance warning: {zero_hint}"
    );
    let _ = (max_col, rates);
}

#[test]
fn ux_grids_delete_key_deletes_text_in_focused_fields() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project_full("ux-grids-delete") else {
        eprintln!("skipping ux_grids_delete_key_deletes_text_in_focused_fields: data missing");
        return;
    };
    let key = npc_with_drops(&project).expect("npc");
    let doc = m47_v1_open_record(&mut h, "npcs", &key);
    settle(&mut h);
    let target = RecordRef::new("npcs", key.clone());
    let name_edit = match w2_editor(&h, &doc).fields.get(&FieldPath::new("name")) {
        Some(FieldBinding::Str { widget }) => *widget,
        other => panic!("name binding: {other:?}"),
    };
    let old_name = h.ui()[name_edit].text().to_owned();
    h.focus_widget(name_edit);
    h.press_key(InputKey::Home, Modifiers::NONE);
    h.press_key(InputKey::Delete, Modifiers::NONE);
    settle(&mut h);
    let after = h.ui()[name_edit].text().to_owned();
    assert_ne!(
        after, old_name,
        "Delete removes a character in a text field"
    );
    assert_eq!(after, old_name.chars().skip(1).collect::<String>());

    select_doc_tab(&mut h, &doc, "Combat");
    settle(&mut h);
    let hp = match w2_editor(&h, &doc).fields.get(&FieldPath::new("hp")) {
        Some(FieldBinding::IntSpin { widget }) => *widget,
        other => panic!("hp: {other:?}"),
    };
    let old_text = h.ui()[hp].text().to_owned();
    h.focus_widget(hp);
    h.press_key(InputKey::Home, Modifiers::NONE);
    h.press_key(InputKey::Delete, Modifiers::NONE);
    settle(&mut h);
    let after_hp = h.ui()[hp].text().to_owned();
    assert_ne!(after_hp, old_text, "Delete removes a digit in a spin box");
    assert_eq!(after_hp, old_text.chars().skip(1).collect::<String>());
    let _ = (target, doc);
}

#[test]
fn ux_grids_paste_into_empty_grid_resolves_ambiguous_names_in_one_dialog() {
    use bevel::ComboBox;
    use eostudio_core::project::blank_record;

    let temp = TempDir::new("ux-grids-empty");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("config dir");
    let root = project_dir.to_string_lossy().into_owned();
    let mut project = Project::from_preset("0.3.x", "Grids Test").expect("preset");
    let item_schema = project.schema("items").expect("items schema").clone();
    for (key_name, name) in [
        ("twin_a", "Twin"),
        ("twin_b", "Twin"),
        ("pair_a", "Pair"),
        ("pair_b", "Pair"),
    ] {
        let mut item = blank_record(&item_schema);
        item.insert("name".to_owned(), Value::Str(name.to_owned()));
        project.insert_record("items", Key::new(key_name).expect("key"), item);
    }
    let shop_schema = project.schema("shops").expect("shops schema").clone();
    let mut shop = blank_record(&shop_schema);
    shop.insert("name".to_owned(), Value::Str("Twin Shop".to_owned()));
    let shop_key = Key::new("twin_shop").expect("shop key");
    project.insert_record("shops", shop_key.clone(), shop);
    project.save(&NativeFs, &root).expect("save project");

    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    let deadline = Instant::now() + Duration::from_secs(60);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "project load timed out");
        let _ = h.wait_for_message(Duration::from_millis(100));
    }
    let doc = m47_v1_open_record(&mut h, "shops", &shop_key);
    settle(&mut h);
    let (grid, columns) = grid_for(&h, &doc, "trades").expect("trades grid");
    assert_eq!(h.ui()[grid].rows(), 0);
    assert_eq!(columns.len(), 4);
    h.set_clipboard("Twin\t10\t5\t50\nTwin\t20\t6\t60\nPair\t30\t7\t70\nPair\t40\t8\t80");
    h.ui()[grid].set_selected(Some((0, 0)));
    h.focus_widget(grid);
    refresh_grid_commands(&mut h, &doc, "trades", 0);
    h.press_key(InputKey::Char('v'), command_modifiers());
    settle(&mut h);
    let dialog_form = h
        .app()
        .grid_paste_dialog
        .as_ref()
        .map(|dialog| dialog.form)
        .expect("ambiguous names open the review dialog");
    let combos: Vec<_> = h
        .widgets::<ComboBox<Msg>>()
        .into_iter()
        .filter(|combo| {
            h.widget_rect(*combo).is_some() && h.ui().form_of(*combo) == Some(dialog_form)
        })
        .collect();
    assert_eq!(
        combos.len(),
        2,
        "one picker for each repeated ambiguous name in its column"
    );
    let labels = dialog_label_captions(&mut h, dialog_form);
    assert!(
        labels
            .iter()
            .any(|label| label.contains("Twin") && label.contains("used in 2 rows")),
        "same unknown name listed once with its row count: {labels:?}"
    );
    h.send(Msg::Editor(EditorMsg::GridPasteChoice {
        doc: doc.clone(),
        issue: 0,
        choice: 1,
    }));
    h.send(Msg::Editor(EditorMsg::GridPasteChoice {
        doc: doc.clone(),
        issue: 1,
        choice: 2,
    }));
    let ok = visible_button(&mut h, dialog_form, "OK");
    h.click_widget(ok);
    settle(&mut h);
    assert_eq!(
        h.ui()[grid].rows(),
        4,
        "pasting into an empty grid adds rows"
    );
    let target = RecordRef::new("shops", shop_key.clone());
    let items: Vec<Key> = (0..4)
        .map(
            |row| match value(&h, &target, &format!("trades[{row}].item_id")) {
                Value::Ref(RefValue::Key(key)) => key,
                other => panic!("trade item reference: {other:?}"),
            },
        )
        .collect();
    assert_eq!(items[0], items[1], "one choice applies to both Twin rows");
    assert_eq!(items[2], items[3], "one choice applies to both Pair rows");
    assert_ne!(items[0], items[2], "Twin and Pair resolved separately");
    assert_eq!(value(&h, &target, "trades[3].buy_price"), Value::Int(40));
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert_eq!(h.ui()[grid].rows(), 0, "the whole paste is one undo step");
}

#[test]
fn ux_grids_cut_and_full_width_copy_keep_stored_rows_including_ingredients() {
    let Some((mut h, _temp, _hooks, fx)) = open_shop_with_crafts("ux-grids-cut-copy") else {
        eprintln!(
            "skipping ux_grids_cut_and_full_width_copy_keep_stored_rows_including_ingredients: data missing"
        );
        return;
    };
    let crafts = |h: &Harness<App>| match value(h, &fx.source_target, "crafts") {
        Value::List(rows) => rows,
        other => panic!("crafts list: {other:?}"),
    };
    let original = crafts(&h);
    let craft_index = fx.craft_index;
    let craft = original[craft_index].clone();
    let original_len = original.len();
    let grid = fx.crafts_grid;
    let width = h.ui()[grid].cols();

    // Cut with one cell selected takes the whole row, deletes it in one undo
    // step, and pasting back restores nested ingredients too.
    h.ui()[grid].set_selected(Some((craft_index, 0)));
    h.focus_widget(grid);
    let cursor = undo_cursor(&h, &fx.source_doc);
    h.press_key(InputKey::Char('x'), command_modifiers());
    settle(&mut h);
    assert_eq!(h.ui()[grid].rows(), original_len - 1, "Cut removes one row");
    assert_eq!(
        undo_cursor(&h, &fx.source_doc),
        cursor + 1,
        "Cut is one undo step"
    );
    assert!(!h.clipboard().is_empty(), "Cut writes display text");
    h.press_key(InputKey::Char('z'), command_modifiers());
    settle(&mut h);
    assert_eq!(crafts(&h), original, "Undo restores the cut craft row");
    press_redo(&mut h);
    settle(&mut h);
    assert_eq!(h.ui()[grid].rows(), original_len - 1);
    let remaining_len = original_len - 1;
    let selected_after_cut = if remaining_len == 0 {
        None
    } else {
        Some(craft_index.min(remaining_len - 1))
    };
    let insert_at = selected_after_cut.map_or(0, |row| row + 1);
    let cursor_before_paste = undo_cursor(&h, &fx.source_doc);
    h.press_key(InputKey::Char('v'), command_modifiers());
    settle(&mut h);
    let after_paste = crafts(&h);
    assert_eq!(
        after_paste.len(),
        original_len,
        "Cut then Paste restores all rows"
    );
    assert_eq!(
        after_paste[insert_at], craft,
        "a one-cell Cut remembers every stored craft field, including ingredients"
    );
    assert_eq!(
        undo_cursor(&h, &fx.source_doc),
        cursor_before_paste + 1,
        "the pasted cut row is one undo step"
    );
    h.press_key(InputKey::Char('z'), command_modifiers());
    settle(&mut h);
    assert_eq!(h.ui()[grid].rows(), original_len - 1);
    press_redo(&mut h);
    settle(&mut h);
    assert_eq!(crafts(&h), after_paste);

    // A Copy block covering every column also keeps stored rows; pasting into
    // another shop overwrites from row 0 with one undo step.
    h.ui()[grid].select_range((insert_at, 0), (insert_at, width - 1));
    h.focus_widget(grid);
    h.press_key(InputKey::Char('c'), command_modifiers());
    settle(&mut h);
    let dest_before = match h.app().open.as_ref().and_then(|open| {
        edit::value_at(
            &open.project,
            &RecordRef::new("shops", fx.dest_key.clone()),
            &FieldPath::new("crafts"),
        )
        .ok()
    }) {
        Some(Value::List(rows)) => rows,
        _ => Vec::new(),
    };
    h.send(Msg::Document(DocumentMsg::Open(fx.dest_doc.clone())));
    settle(&mut h);
    h.send(Msg::Editor(EditorMsg::SectionTab {
        doc: fx.dest_doc.clone(),
        tab: 0,
        section: 1,
    }));
    settle(&mut h);
    let (dest_grid, _) = grid_for(&h, &fx.dest_doc, "crafts").expect("dest crafts grid");
    let dest_cursor = undo_cursor(&h, &fx.dest_doc);
    h.ui()[dest_grid].set_selected(Some((0, 0)));
    h.focus_widget(dest_grid);
    h.press_key(InputKey::Char('v'), command_modifiers());
    settle(&mut h);
    assert_eq!(
        value(
            &h,
            &RecordRef::new("shops", fx.dest_key.clone()),
            "crafts[0]"
        ),
        craft,
        "full-width Copy paste in another shop keeps ingredients and every stored field"
    );
    assert_eq!(
        undo_cursor(&h, &fx.dest_doc),
        dest_cursor + 1,
        "the cross-shop paste is one undo step"
    );
    h.press_key(InputKey::Char('z'), command_modifiers());
    settle(&mut h);
    let dest_after = match value(&h, &RecordRef::new("shops", fx.dest_key.clone()), "crafts") {
        Value::List(rows) => rows,
        other => panic!("dest crafts: {other:?}"),
    };
    assert_eq!(
        dest_after, dest_before,
        "undo restores the destination shop"
    );
    let _ = fx.source_key;
}

#[test]
fn ux_grids_copy_paste_keeps_stored_drop_rates_and_ignores_chance_with_rate() {
    let Some((mut h, _temp, _hooks, npc)) = open_drops_grid("ux-grids-rate-copy") else {
        eprintln!(
            "skipping ux_grids_copy_paste_keeps_stored_drop_rates_when_rate_present: data missing"
        );
        return;
    };
    let grid = npc.grid;
    ensure_rows(&mut h, &npc, 3);
    let rate_col = column_index(&npc.columns, "rate");
    let chance_col = chance_index(&npc.columns);
    let cols = h.ui()[grid].cols();
    let set_rate = |h: &mut Harness<App>, row: usize, text: &str| {
        h.send(Msg::Editor(EditorMsg::Cell {
            doc: npc.doc.clone(),
            path: npc.path.clone(),
            row,
            col: rate_col,
            text: text.to_owned(),
        }));
        settle(h);
    };
    let rates = |h: &Harness<App>| -> Vec<i64> {
        (0..3)
            .map(
                |row| match value(h, &npc.target, &format!("drops[0].drops[{row}].rate")) {
                    Value::Int(rate) => rate,
                    other => panic!("rate: {other:?}"),
                },
            )
            .collect()
    };
    for (row, text) in [(0, "1"), (1, "50001"), (2, "20000")] {
        set_rate(&mut h, row, text);
    }
    let original = vec![1, 50_001, 20_000];
    assert_eq!(rates(&h), original);
    assert_eq!(
        h.ui()[grid].cell(0, chance_col),
        eostudio_core::drops::format_percent(1),
        "rate 1 displays enough decimals to store 1 again"
    );

    // A partial block with Rate and Chance must let the stored Rate win over
    // the converted effective Chance, especially for the cut row.
    h.ui()[grid].select_range((0, rate_col), (2, chance_col));
    h.focus_widget(grid);
    h.press_key(InputKey::Char('c'), command_modifiers());
    settle(&mut h);
    for row in 0..3 {
        set_rate(&mut h, row, "100");
    }
    assert_eq!(rates(&h), vec![100, 100, 100]);
    h.ui()[grid].set_selected(Some((0, rate_col)));
    h.focus_widget(grid);
    h.press_key(InputKey::Char('v'), command_modifiers());
    settle(&mut h);
    assert_eq!(
        rates(&h),
        original,
        "Rate and Chance pasted together preserve stored rates, including the cut row"
    );
    assert_eq!(
        h.ui()[grid].cell(0, chance_col),
        eostudio_core::drops::format_percent(1)
    );
    h.press_key(InputKey::Char('z'), command_modifiers());
    settle(&mut h);
    assert_eq!(rates(&h), vec![100, 100, 100]);
    press_redo(&mut h);
    settle(&mut h);
    assert_eq!(rates(&h), original);

    // A full-width Copy keeps the stored rows too: pasting it back restores
    // the original rates after they were changed.
    h.ui()[grid].select_range((0, 0), (2, cols - 1));
    h.focus_widget(grid);
    h.press_key(InputKey::Char('c'), command_modifiers());
    settle(&mut h);
    for row in 0..3 {
        set_rate(&mut h, row, "100");
    }
    h.ui()[grid].set_selected(Some((0, 0)));
    h.focus_widget(grid);
    h.press_key(InputKey::Char('v'), command_modifiers());
    settle(&mut h);
    assert_eq!(
        rates(&h),
        original,
        "full-width copy/paste keeps rates 1, 50001 and the cut row unchanged"
    );
}

#[test]
fn ux_grids_percent_text_accepts_comma_and_refuses_out_of_range() {
    let Some((mut h, _temp, _hooks, npc)) = open_drops_grid("ux-grids-percent-range") else {
        eprintln!(
            "skipping ux_grids_percent_text_accepts_comma_and_refuses_out_of_range: data missing"
        );
        return;
    };
    let grid = npc.grid;
    ensure_rows(&mut h, &npc, 1);
    let min_col = column_index(&npc.columns, "min_amount");
    let chance_col = chance_index(&npc.columns);
    let rate = |h: &Harness<App>| value(h, &npc.target, "drops[0].drops[0].rate");

    h.ui()[grid].set_selected(Some((0, chance_col)));
    h.focus_widget(grid);
    h.press_key(InputKey::F(2), Modifiers::NONE);
    h.type_text("2,5%");
    h.press_key(InputKey::Enter, Modifiers::NONE);
    settle(&mut h);
    assert_eq!(rate(&h), Value::Int(1600), "one decimal comma is accepted");
    assert_eq!(h.ui()[grid].cell(0, chance_col), "2.50%");

    h.press_key(InputKey::F(2), Modifiers::NONE);
    h.type_text("150%");
    h.press_key(InputKey::Enter, Modifiers::NONE);
    settle(&mut h);
    assert_eq!(rate(&h), Value::Int(1600), "above 100% is refused");
    assert_eq!(h.ui()[grid].cell(0, chance_col), "150%");
    assert!(
        status_message(&mut h).contains("between 0% and 100%"),
        "plain range refusal: {}",
        status_message(&mut h)
    );
    assert_eq!(
        h.ui()[grid].cell_color(0, chance_col),
        Some(TextColor::Role(ColorRole::ErrorText))
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);
    assert_eq!(h.ui()[grid].cell(0, chance_col), "2.50%");

    h.press_key(InputKey::F(2), Modifiers::NONE);
    h.type_text("-1");
    h.press_key(InputKey::Enter, Modifiers::NONE);
    settle(&mut h);
    assert_eq!(rate(&h), Value::Int(1600), "below 0% is refused");
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);

    // Pasting an out-of-range percentage lists it in the review dialog and
    // leaves the stored rate unchanged.
    h.set_clipboard("150%");
    h.ui()[grid].set_selected(Some((0, chance_col)));
    h.focus_widget(grid);
    refresh_grid_commands(&mut h, &npc.doc, npc.path.as_str(), 0);
    h.press_key(InputKey::Char('v'), command_modifiers());
    settle(&mut h);
    let dialog_form = h
        .app()
        .grid_paste_dialog
        .as_ref()
        .map(|dialog| dialog.form)
        .expect("pasted out-of-range chance opens the review dialog");
    let labels = dialog_label_captions(&mut h, dialog_form);
    assert!(
        labels
            .iter()
            .any(|label| label.contains("between 0% and 100%")),
        "dialog explains the range: {labels:?}"
    );
    let ok = visible_button(&mut h, dialog_form, "OK");
    h.click_widget(ok);
    settle(&mut h);
    assert_eq!(rate(&h), Value::Int(1600));

    // A pasted decimal comma works without a dialog.
    h.set_clipboard("2,5%");
    h.ui()[grid].set_selected(Some((0, chance_col)));
    h.focus_widget(grid);
    refresh_grid_commands(&mut h, &npc.doc, npc.path.as_str(), 0);
    h.press_key(InputKey::Char('v'), command_modifiers());
    settle(&mut h);
    assert!(h.app().grid_paste_dialog.is_none());
    assert_eq!(rate(&h), Value::Int(1600));

    // An empty pasted cell leaves non-text cells alone.
    let old_min = value(&h, &npc.target, "drops[0].drops[0].min_amount");
    h.set_clipboard("\"\"");
    h.ui()[grid].set_selected(Some((0, min_col)));
    h.focus_widget(grid);
    refresh_grid_commands(&mut h, &npc.doc, npc.path.as_str(), 0);
    h.press_key(InputKey::Char('v'), command_modifiers());
    settle(&mut h);
    assert_eq!(
        value(&h, &npc.target, "drops[0].drops[0].min_amount"),
        old_min,
        "an empty pasted cell does not clear an integer"
    );
}

#[test]
fn ux_grids_unknown_name_is_not_auto_assigned_to_the_only_record() {
    let Some((mut h, _temp, _hooks, shop)) =
        open_empty_shop("ux-grids-single-item", &[("only_item", "Only Item")])
    else {
        eprintln!("skipping ux_grids_unknown_name_is_not_auto_assigned: data missing");
        return;
    };
    let grid = shop.grid;
    h.set_clipboard("Wrong Name\t10\t5\t50");
    h.ui()[grid].set_selected(Some((0, 0)));
    h.focus_widget(grid);
    refresh_grid_commands(&mut h, &shop.doc, "trades", 0);
    h.press_key(InputKey::Char('v'), command_modifiers());
    settle(&mut h);
    let dialog_form = h
        .app()
        .grid_paste_dialog
        .as_ref()
        .map(|dialog| dialog.form)
        .expect("an unknown name still asks even when the table has one record");
    let combos: Vec<_> = h
        .widgets::<bevel::ComboBox<Msg>>()
        .into_iter()
        .filter(|combo| {
            h.widget_rect(*combo).is_some() && h.ui().form_of(*combo) == Some(dialog_form)
        })
        .collect();
    assert_eq!(combos.len(), 1);
    let ok = visible_button(&mut h, dialog_form, "OK");
    h.click_widget(ok);
    settle(&mut h);
    assert_eq!(
        value(&h, &shop.target, "trades[0].item_id"),
        Value::Ref(RefValue::None),
        "leaving the unknown name empty clears it instead of picking the only record"
    );
    assert_eq!(
        value(&h, &shop.target, "trades[0].buy_price"),
        Value::Int(10)
    );
}

#[test]
fn ux_grids_paste_clears_pending_row_and_stops_when_the_list_changed() {
    let Some((mut h, _temp, _hooks, shop)) =
        open_empty_shop("ux-grids-paste-stale", &[("only_item", "Only Item")])
    else {
        eprintln!("skipping ux_grids_paste_clears_pending_row_and_stops: data missing");
        return;
    };
    let grid = shop.grid;
    h.focus_widget(grid);
    h.press_key(InputKey::Down, Modifiers::NONE);
    settle(&mut h);
    let pick = h.app().ref_ui.picker.pick_list();
    if h.ui()[pick].is_open() {
        h.press_key(InputKey::Escape, Modifiers::NONE);
        settle(&mut h);
    }
    assert_eq!(h.ui()[grid].rows(), 1);
    assert!(h.app().pending_new_row.is_some());
    h.set_clipboard("Wrong Name\t10\t5\t50");
    h.focus_widget(grid);
    refresh_grid_commands(&mut h, &shop.doc, "trades", 0);
    h.press_key(InputKey::Char('v'), command_modifiers());
    settle(&mut h);
    assert!(
        h.app().grid_paste_dialog.is_some(),
        "paste opens its review dialog"
    );
    assert_eq!(
        h.ui()[grid].rows(),
        0,
        "the untouched keyboard row is cleared before the paste is planned"
    );
    let dialog_form = h
        .app()
        .grid_paste_dialog
        .as_ref()
        .map(|dialog| dialog.form)
        .expect("dialog");
    let cancel = visible_button(&mut h, dialog_form, "Cancel");
    h.click_widget(cancel);
    settle(&mut h);
    assert!(h.app().grid_paste_dialog.is_none());

    h.focus_widget(grid);
    refresh_grid_commands(&mut h, &shop.doc, "trades", 0);
    h.press_key(InputKey::Char('v'), command_modifiers());
    settle(&mut h);
    let dialog_form = h
        .app()
        .grid_paste_dialog
        .as_ref()
        .map(|dialog| dialog.form)
        .expect("dialog reopens");
    // Change the list while the review dialog is open.
    h.send(Msg::Editor(EditorMsg::InsertRow {
        doc: shop.doc.clone(),
        path: FieldPath::new("trades"),
    }));
    settle(&mut h);
    assert_eq!(h.ui()[grid].rows(), 1, "the list changed behind the dialog");
    let ok = visible_button(&mut h, dialog_form, "OK");
    h.click_widget(ok);
    settle(&mut h);
    assert!(h.app().grid_paste_dialog.is_none());
    let status = status_message(&mut h);
    assert!(
        status.contains("changed") || status.contains("nothing was pasted"),
        "plain message after stale dialog OK: {status}"
    );
    assert_eq!(
        value(&h, &shop.target, "trades[0].buy_price"),
        Value::Int(0),
        "the stale paste never writes the planned values to the wrong row"
    );
}

#[test]
fn ux_grids_paste_dialog_fits_screen_buttons_and_long_issue_list() {
    let Some((mut h, _temp, _hooks, shop)) =
        open_empty_shop("ux-grids-dialog-height", &[("only_item", "Only Item")])
    else {
        eprintln!(
            "skipping ux_grids_paste_dialog_fits_screen_buttons_and_long_issue_list: data missing"
        );
        return;
    };
    let form = h.app().form;
    {
        let __r = h.ui().form_rect(form).unwrap_or_default();
        h.ui().set_form_bounds(form, __r.x, __r.y, 1024, 768)
    };
    settle(&mut h);
    let grid = shop.grid;
    let clipboard = (0..300)
        .map(|index| format!("Missing item {index}\t1\t2\t3"))
        .collect::<Vec<_>>()
        .join("\n");
    h.set_clipboard(&clipboard);
    h.ui()[grid].set_selected(Some((0, 0)));
    h.focus_widget(grid);
    refresh_grid_commands(&mut h, &shop.doc, "trades", 0);
    h.press_key(InputKey::Char('v'), command_modifiers());
    settle(&mut h);
    let dialog_form = h
        .app()
        .grid_paste_dialog
        .as_ref()
        .map(|dialog| dialog.form)
        .expect("long issue list opens the review dialog");
    let rect = h.form_rect(dialog_form).expect("dialog rect");
    assert!(
        rect.x >= 0 && rect.y >= 0 && rect.right() <= 1024 && rect.bottom() <= 768,
        "300 problems fit inside 1024x768: {rect:?}"
    );
    assert_button_inside_form(&mut h, dialog_form, "OK");
    assert_button_inside_form(&mut h, dialog_form, "Cancel");
    let scrolls: Vec<_> = h
        .widgets::<bevel::ScrollBox>()
        .into_iter()
        .filter(|scroll| {
            h.widget_rect(*scroll).is_some() && h.ui().form_of(*scroll) == Some(dialog_form)
        })
        .collect();
    assert_eq!(scrolls.len(), 1, "the issue list scrolls");
    let scroll_rect = h.widget_rect(scrolls[0]).expect("scroll rect");
    assert!(
        scroll_rect.height <= 400 && scroll_rect.bottom() < rect.bottom(),
        "scroll area is height-limited above the buttons: {scroll_rect:?} in {rect:?}"
    );
    let cancel = visible_button(&mut h, dialog_form, "Cancel");
    h.click_widget(cancel);
    settle(&mut h);
}

#[test]
fn ux_grids_choice_labels_sort_names_and_disambiguate_duplicates() {
    let mut project = Project::from_preset("0.3.x", "Choice Labels").expect("preset");
    let schema = project.schema("items").expect("items").clone();
    let mut insert = |key_name: &str, name: &str, graphic: Option<i64>, weight: Option<i64>| {
        let mut item = eostudio_core::project::blank_record(&schema);
        item.insert("name".into(), Value::Str(name.into()));
        if let Some(graphic) = graphic {
            item.insert("graphic_id".into(), Value::Int(graphic));
        }
        if let Some(weight) = weight {
            item.insert("weight".into(), Value::Int(weight));
        }
        let key = Key::new(key_name).expect("key");
        project.insert_record("items", key.clone(), item);
        key
    };
    let zeta = insert("z_key", "Zeta", None, None);
    let gold1 = insert("gold_key_1", "Gold", Some(1), Some(5));
    let gold2 = insert("gold_key_2", "Gold", Some(2), Some(7));
    let alpha = insert("a_key", "Alpha", None, None);
    let twin1 = insert("twin_key_1", "Twin", None, None);
    let twin2 = insert("twin_key_2", "Twin", None, None);
    let labels = crate::display::record_choice_labels(
        &project,
        "items",
        &[zeta, gold2, alpha, gold1, twin2, twin1],
    );
    let names: Vec<&str> = labels.iter().map(|(_, label)| label.as_str()).collect();
    assert_eq!(names.len(), 6);
    assert!(names[0].starts_with("Alpha"), "sorted by name: {names:?}");
    assert!(names[5].starts_with("Zeta"), "sorted by name: {names:?}");
    assert!(
        names.iter().all(|label| !label.contains("gold_key")
            && !label.contains("twin_key")
            && !label.contains("z_key")),
        "no raw record keys: {names:?}"
    );
    let gold_labels: Vec<&str> = names
        .iter()
        .copied()
        .filter(|label| label.starts_with("Gold"))
        .collect();
    assert_eq!(gold_labels.len(), 2);
    assert_ne!(
        gold_labels[0], gold_labels[1],
        "same-name Gold records differ"
    );
    let graphic_label = crate::display::field_label(schema.field("graphic_id").expect("graphic"));
    let weight_label = crate::display::field_label(schema.field("weight").expect("weight"));
    assert!(
        gold_labels
            .iter()
            .any(|label| label.contains(&graphic_label) && label.contains('1')),
        "schema field words explain the difference: {gold_labels:?}"
    );
    assert!(
        gold_labels
            .iter()
            .any(|label| label.contains(&weight_label) && label.contains('7')),
        "schema field words explain the difference: {gold_labels:?}"
    );
    assert!(
        gold_labels.iter().any(|label| label.contains("(1 of 2)"))
            && gold_labels.iter().any(|label| label.contains("(2 of 2)")),
        "duplicates are numbered: {gold_labels:?}"
    );
    let twins: Vec<&str> = names
        .iter()
        .copied()
        .filter(|label| label.starts_with("Twin"))
        .collect();
    assert_eq!(twins, vec!["Twin (1 of 2)", "Twin (2 of 2)"]);
}

#[test]
fn ux_grids_paste_quoted_cells_and_clear_text_cells() {
    let Some((mut h, _temp, _hooks, talk)) = open_talk_grid("ux-grids-quoted-paste") else {
        eprintln!("skipping ux_grids_paste_quoted_cells_and_clear_text_cells: data missing");
        return;
    };
    let grid = talk.grid;
    h.set_clipboard("\"Line one\nLine two\"\n\"Tab\there\"\n\"Say \"\"hi\"\"\"\n\"Hello\" he said");
    h.ui()[grid].set_selected(Some((0, 0)));
    h.focus_widget(grid);
    refresh_grid_commands(&mut h, &talk.doc, "talk[0].messages", 0);
    h.press_key(InputKey::Char('v'), command_modifiers());
    settle(&mut h);
    assert_eq!(h.ui()[grid].rows(), 4);
    assert_eq!(
        h.ui()[grid].cell(0, 0),
        "Line oneLine two",
        "a quoted cell with a line break is one cell and text cells drop line breaks"
    );
    assert_eq!(
        h.ui()[grid].cell(1, 0),
        "Tab here",
        "a quoted tab is one cell and text cells turn tabs into spaces"
    );
    assert_eq!(
        h.ui()[grid].cell(2, 0),
        "\"Say \"\"hi\"\"\"",
        "a quoted cell without tabs or line breaks stays exactly as written"
    );
    assert_eq!(
        h.ui()[grid].cell(3, 0),
        "\"Hello\" he said",
        "a cell that only starts with a quote stays literal"
    );
    assert_eq!(
        value(&h, &talk.target, "talk[0].messages[0].message"),
        Value::Str("Line oneLine two".to_owned())
    );
    h.press_key(InputKey::Char('z'), command_modifiers());
    settle(&mut h);
    assert_eq!(h.ui()[grid].rows(), 2, "the paste is one undo step");

    // An empty pasted TSV cell clears a text cell.
    h.set_clipboard("First\n\nThird");
    h.ui()[grid].set_selected(Some((0, 0)));
    h.focus_widget(grid);
    refresh_grid_commands(&mut h, &talk.doc, "talk[0].messages", 0);
    h.press_key(InputKey::Char('v'), command_modifiers());
    settle(&mut h);
    assert_eq!(h.ui()[grid].cell(1, 0), "");
    assert_eq!(
        value(&h, &talk.target, "talk[0].messages[1].message"),
        Value::Str(String::new())
    );
    h.press_key(InputKey::Char('z'), command_modifiers());
    settle(&mut h);
    assert_eq!(h.ui()[grid].cell(1, 0), "Second");
    let _ = talk.doc;
}

#[test]
fn ux_grids_paste_into_slot_cells_sets_amount_and_one_undo() {
    let Some((mut h, _temp, _hooks, fx)) = open_shop_with_crafts("ux-grids-slot-paste") else {
        eprintln!("skipping ux_grids_paste_into_slot_cells: data missing");
        return;
    };
    let grid = fx.crafts_grid;
    let row = fx.craft_index;
    let current_item = match value(&h, &fx.source_target, &format!("crafts[{row}].item_id")) {
        Value::Ref(RefValue::Key(key)) => key,
        other => panic!("craft item: {other:?}"),
    };
    let replacement = fx
        .project
        .tables
        .get("items")
        .and_then(|items| items.keys().find(|key| *key != &current_item).cloned())
        .expect("another item");
    let item_name = crate::display::record_name(&fx.project, "items", &replacement);
    let ingredients_before = value(&h, &fx.source_target, &format!("crafts[{row}].ingredients"));
    // Pasting a crafted item into the first slot of a row clears the old
    // slot 1 amount only when the slot becomes empty; a new item in a filled
    // slot keeps its amount.
    h.set_clipboard(&item_name);
    h.ui()[grid].set_selected(Some((row, 0)));
    h.focus_widget(grid);
    h.send(Msg::Editor(EditorMsg::GridSelected {
        doc: fx.source_doc.clone(),
        path: fx.crafts_path.clone(),
        row,
    }));
    settle(&mut h);
    h.press_key(InputKey::Char('v'), command_modifiers());
    settle(&mut h);
    assert!(h.app().grid_paste_dialog.is_none());
    assert_eq!(
        value(&h, &fx.source_target, &format!("crafts[{row}].item_id")),
        Value::Ref(RefValue::Key(replacement.clone())),
        "the pasted item replaces the old one"
    );
    assert_eq!(
        value(&h, &fx.source_target, &format!("crafts[{row}].ingredients")),
        ingredients_before,
        "pasting only the crafted item leaves ingredients untouched"
    );
    h.press_key(InputKey::Char('z'), command_modifiers());
    settle(&mut h);
    assert_eq!(
        value(&h, &fx.source_target, &format!("crafts[{row}].item_id")),
        Value::Ref(RefValue::Key(current_item))
    );
}

#[test]
fn ux_grids_tab_skips_read_only_simulated_and_empty_grid_tab_leaves() {
    let Some((mut h, _temp, _hooks, npc)) = open_drops_grid("ux-grids-tab-skip") else {
        eprintln!("skipping ux_grids_tab_skips_read_only_simulated: data missing");
        return;
    };
    let grid = npc.grid;
    ensure_rows(&mut h, &npc, 2);
    let chance_col = chance_index(&npc.columns);
    h.ui()[grid].set_selected(Some((0, chance_col)));
    h.focus_widget(grid);
    h.press_key(InputKey::Tab, Modifiers::NONE);
    settle(&mut h);
    assert_eq!(
        h.ui()[grid].caret(),
        Some((1, 0)),
        "Tab after Chance skips the read-only Simulated column and wraps rows"
    );
    h.press_key(InputKey::Tab, Modifiers::SHIFT);
    settle(&mut h);
    assert_eq!(
        h.ui()[grid].caret(),
        Some((0, chance_col)),
        "Shift+Tab skips Simulated backwards"
    );
    h.ui()[grid].set_selected(Some((0, 0)));
    h.focus_widget(grid);
    h.press_key(InputKey::Tab, Modifiers::SHIFT);
    settle(&mut h);
    assert!(
        !h.has_focus(grid),
        "Shift+Tab on the first cell leaves the grid backwards"
    );

    let Some((mut h, _temp, _hooks, shop)) =
        open_empty_shop("ux-grids-empty-tab", &[("only_item", "Only Item")])
    else {
        eprintln!("skipping ux_grids_empty_grid_tab: data missing");
        return;
    };
    let grid = shop.grid;
    assert_eq!(h.ui()[grid].rows(), 0);
    h.focus_widget(grid);
    h.press_key(InputKey::Tab, Modifiers::NONE);
    settle(&mut h);
    assert_eq!(h.ui()[grid].rows(), 0);
    assert!(!h.has_focus(grid), "Tab in an empty grid leaves it");
    h.focus_widget(grid);
    h.press_key(InputKey::Tab, Modifiers::SHIFT);
    settle(&mut h);
    assert_eq!(h.ui()[grid].rows(), 0);
    assert!(!h.has_focus(grid), "Shift+Tab in an empty grid leaves it");
    h.focus_widget(grid);
    h.press_key(InputKey::Down, Modifiers::NONE);
    settle(&mut h);
    assert_eq!(h.ui()[grid].rows(), 1, "Down adds the first row");
    let pick = h.app().ref_ui.picker.pick_list();
    if h.ui()[pick].is_open() {
        h.press_key(InputKey::Escape, Modifiers::NONE);
        settle(&mut h);
        h.press_key(InputKey::Escape, Modifiers::NONE);
        settle(&mut h);
    }
    assert_eq!(
        h.ui()[grid].rows(),
        0,
        "leaving drops the untouched keyboard row"
    );
    h.focus_widget(grid);
    h.press_key(InputKey::Insert, Modifiers::NONE);
    settle(&mut h);
    assert_eq!(h.ui()[grid].rows(), 1, "Insert adds the first row");
}

#[test]
fn ux_grids_invalid_cell_keeps_clicked_focus_and_escape_clears_only_that_cell() {
    let Some((mut h, _temp, _hooks, npc)) = open_drops_grid("ux-grids-invalid-focus") else {
        eprintln!("skipping ux_grids_invalid_cell_keeps_clicked_focus: data missing");
        return;
    };
    let grid = npc.grid;
    ensure_rows(&mut h, &npc, 1);
    let min_col = column_index(&npc.columns, "min_amount");
    let max_col = column_index(&npc.columns, "max_amount");
    let name_edit = match w2_editor(&h, &npc.doc).fields.get(&FieldPath::new("name")) {
        Some(FieldBinding::Str { widget }) => *widget,
        other => panic!("name edit: {other:?}"),
    };

    // Clicking another control commits the open cell but the invalid error
    // must not pull focus back to the grid.
    h.ui()[grid].set_selected(Some((0, min_col)));
    h.focus_widget(grid);
    h.press_key(InputKey::F(2), Modifiers::NONE);
    h.type_text("abc");
    h.click_widget(name_edit);
    settle(&mut h);
    assert!(
        h.has_focus(name_edit),
        "the clicked control keeps focus after the grid reports its invalid cell"
    );
    assert_eq!(h.ui()[grid].cell(0, min_col), "abc");
    assert_eq!(
        h.ui()[grid].cell_color(0, min_col),
        Some(TextColor::Role(ColorRole::ErrorText))
    );
    assert_eq!(
        value(&h, &npc.target, "drops[0].drops[0].min_amount"),
        Value::Int(1),
        "the invalid text is kept but the stored value stays unchanged"
    );

    // Clear that error, then make two cells invalid: Esc on the second clears
    // only the second cell.
    h.ui()[grid].set_selected(Some((0, min_col)));
    h.focus_widget(grid);
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);
    assert_ne!(
        h.ui()[grid].cell_color(0, min_col),
        Some(TextColor::Role(ColorRole::ErrorText))
    );
    for (col, text) in [(min_col, "abc"), (max_col, "xyz")] {
        h.ui()[grid].set_selected(Some((0, col)));
        h.focus_widget(grid);
        h.press_key(InputKey::F(2), Modifiers::NONE);
        h.type_text(text);
        h.press_key(InputKey::Enter, Modifiers::NONE);
        settle(&mut h);
    }
    assert_eq!(h.ui()[grid].cell(0, min_col), "abc");
    assert_eq!(h.ui()[grid].cell(0, max_col), "xyz");
    assert_eq!(
        h.ui()[grid].cell_color(0, max_col),
        Some(TextColor::Role(ColorRole::ErrorText))
    );
    h.ui()[grid].set_selected(Some((0, max_col)));
    h.focus_widget(grid);
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);
    assert_ne!(
        h.ui()[grid].cell_color(0, max_col),
        Some(TextColor::Role(ColorRole::ErrorText)),
        "Esc restores the invalid cell it is on"
    );
    assert_eq!(
        h.ui()[grid].cell_color(0, min_col),
        Some(TextColor::Role(ColorRole::ErrorText)),
        "Esc does not clear another invalid cell in the grid"
    );
    assert_eq!(h.ui()[grid].cell(0, min_col), "abc");
    h.ui()[grid].set_selected(Some((0, min_col)));
    h.focus_widget(grid);
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);
    assert_ne!(
        h.ui()[grid].cell_color(0, min_col),
        Some(TextColor::Role(ColorRole::ErrorText))
    );
}

#[test]
fn ux_grids_save_build_export_drop_pending_row_and_stay_clean() {
    let Some((mut h, _temp, _hooks, shop)) =
        open_empty_shop("ux-grids-save-pending", &[("only_item", "Only Item")])
    else {
        eprintln!("skipping ux_grids_save_build_export_drop_pending_row: data missing");
        return;
    };
    let grid = shop.grid;
    let dirty = |h: &Harness<App>| {
        h.app()
            .documents
            .iter()
            .find(|document| document.key == shop.doc)
            .expect("shop document")
            .dirty
    };
    let add_pending = |h: &mut Harness<App>| {
        h.focus_widget(grid);
        h.press_key(InputKey::Down, Modifiers::NONE);
        settle(h);
        let pick = h.app().ref_ui.picker.pick_list();
        if h.ui()[pick].is_open() {
            h.press_key(InputKey::Escape, Modifiers::NONE);
            settle(h);
        }
        assert_eq!(h.ui()[grid].rows(), 1);
        assert!(h.app().pending_new_row.is_some());
    };

    add_pending(&mut h);
    let open_path = h.app().open.as_ref().expect("open").path.clone();
    h.press_key(InputKey::Char('s'), command_modifiers());
    settle(&mut h);
    assert_eq!(
        h.ui()[grid].rows(),
        0,
        "Ctrl+S drops the untouched keyboard row before saving"
    );
    assert!(h.app().pending_new_row.is_none());
    assert!(!dirty(&h), "save leaves the document clean");
    let open_path_text = open_path.to_string_lossy().into_owned();
    let saved = Project::load(&NativeFs, &open_path_text).expect("load saved");
    let saved_shop_key = Key::new("grids_shop").expect("shop key");
    let saved_trades = saved
        .tables
        .get("shops")
        .and_then(|shops| shops.get(&saved_shop_key))
        .and_then(|record| record.get("trades"));
    assert!(
        saved_trades.is_none_or(|value| matches!(value, Value::List(rows) if rows.is_empty())),
        "the untouched row was never written to disk: {saved_trades:?}"
    );
    h.focus_widget(grid);
    h.press_key(InputKey::F(6), Modifiers::NONE);
    settle(&mut h);
    assert!(
        !dirty(&h),
        "leaving the grid after save does not dirty the document again"
    );

    add_pending(&mut h);
    h.send(Msg::Menu(MenuMsg::BuildProject));
    settle(&mut h);
    assert_eq!(
        h.ui()[grid].rows(),
        0,
        "Build drops the untouched keyboard row first"
    );
    assert!(h.app().pending_new_row.is_none());
    if h.app().build_dialog.is_some() {
        h.send(Msg::Work(crate::dialogs::messages::WorkMsg::BuildResult(
            ModalResult::Cancel,
        )));
        settle(&mut h);
    }

    add_pending(&mut h);
    h.send(Msg::Menu(MenuMsg::ExportProject(0)));
    settle(&mut h);
    assert_eq!(
        h.ui()[grid].rows(),
        0,
        "Export drops the untouched keyboard row first"
    );
    assert!(h.app().pending_new_row.is_none());
    if h.app().export_dialog.is_some() {
        h.send(Msg::Work(crate::dialogs::messages::WorkMsg::ExportResult(
            ModalResult::Cancel,
        )));
        settle(&mut h);
    }
}

#[test]
fn ux_grids_global_shortcuts_work_with_focus_in_the_grid() {
    let Some((mut h, _temp, _hooks, npc)) = open_drops_grid("ux-grids-shortcuts") else {
        eprintln!("skipping ux_grids_global_shortcuts_work_with_focus_in_the_grid: data missing");
        return;
    };
    let grid = npc.grid;
    ensure_rows(&mut h, &npc, 1);
    let min_col = column_index(&npc.columns, "min_amount");
    let old_min = value(&h, &npc.target, "drops[0].drops[0].min_amount");
    h.ui()[grid].set_selected(Some((0, min_col)));
    h.focus_widget(grid);
    h.press_key(InputKey::F(2), Modifiers::NONE);
    h.type_text("2");
    h.press_key(InputKey::Enter, Modifiers::NONE);
    settle(&mut h);
    assert_eq!(
        value(&h, &npc.target, "drops[0].drops[0].min_amount"),
        Value::Int(2)
    );
    // Ctrl+Z and Ctrl+S still reach the document shortcuts from the grid.
    h.focus_widget(grid);
    h.press_key(InputKey::Char('z'), command_modifiers());
    settle(&mut h);
    assert_eq!(
        value(&h, &npc.target, "drops[0].drops[0].min_amount"),
        old_min,
        "Ctrl+Z undoes the grid edit"
    );
    h.press_key(InputKey::Char('s'), command_modifiers());
    settle(&mut h);
    assert!(
        !h.app().open.as_ref().expect("open").project.is_dirty(),
        "Ctrl+S saves from the focused grid"
    );

    let item_key = match value(&h, &npc.target, "drops[0].drops[0].item_id") {
        Value::Ref(RefValue::Key(key)) => key,
        other => panic!("item ref: {other:?}"),
    };
    let item_doc = DocKey::Record {
        table: "items".to_owned(),
        key: item_key,
    };
    h.send(Msg::Document(DocumentMsg::Open(item_doc.clone())));
    settle(&mut h);
    let item_panel = item_doc.panel_id();
    let npc_panel = npc.doc.panel_id();
    let dock = h.app().dock;
    h.send(Msg::Document(DocumentMsg::Activate(npc.doc.clone())));
    settle(&mut h);
    h.ui()[grid].set_selected(Some((0, 0)));
    h.focus_widget(grid);
    h.press_key(InputKey::Tab, Modifiers::CTRL);
    settle(&mut h);
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(item_panel.as_str()),
        "Ctrl+Tab switches documents with the grid focused"
    );

    h.send(Msg::Document(DocumentMsg::Activate(npc.doc.clone())));
    settle(&mut h);
    h.ui()[grid].set_selected(Some((0, 0)));
    h.focus_widget(grid);
    h.press_key(InputKey::F(12), Modifiers::NONE);
    settle(&mut h);
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(item_panel.as_str()),
        "F12 follows the focused reference cell"
    );

    h.send(Msg::Document(DocumentMsg::Activate(npc.doc.clone())));
    settle(&mut h);
    h.focus_widget(grid);
    h.press_key(InputKey::F(6), Modifiers::NONE);
    settle(&mut h);
    assert!(
        !h.has_focus(grid),
        "F6 leaves the focused grid for another pane"
    );
    h.send(Msg::Document(DocumentMsg::Activate(npc.doc.clone())));
    settle(&mut h);
    let _ = npc_panel;
}

#[test]
fn ux_grids_blank_grid_context_menu_has_insert_and_paste() {
    let Some((mut h, _temp, _hooks, npc)) = open_drops_grid("ux-grids-menu-blank") else {
        eprintln!("skipping ux_grids_blank_grid_context_menu: data missing");
        return;
    };
    let grid = npc.grid;
    ensure_rows(&mut h, &npc, 2);
    h.set_clipboard("2\t3");
    let rect = h.widget_rect(grid).expect("drops grid rect");
    h.right_click(Point::new(rect.x + 60, rect.y + 2 + 24 + 24 * 3 + 10));
    settle(&mut h);
    let items = h.menu_items();
    let captions: Vec<String> = items
        .iter()
        .map(|(caption, _)| caption.replace('&', ""))
        .collect();
    assert!(
        captions.iter().any(|caption| caption.contains("Insert")),
        "grid menu includes Insert: {captions:?}"
    );
    let insert = captions
        .iter()
        .position(|caption| caption.contains("Insert"))
        .expect("Insert item");
    let duplicate = captions
        .iter()
        .position(|caption| caption.contains("Duplicate"))
        .expect("Duplicate item");
    let move_up = captions
        .iter()
        .position(|caption| caption.contains("Move Up"))
        .unwrap_or(usize::MAX);
    assert!(
        duplicate < insert && insert < move_up,
        "Insert comes after Duplicate: {captions:?}"
    );
    assert!(
        items
            .iter()
            .any(|(caption, enabled)| caption.replace('&', "").contains("Insert") && *enabled),
        "Insert is enabled on a blank part of the grid"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);

    let Some((mut h, _temp, _hooks, shop)) =
        open_empty_shop("ux-grids-menu-empty", &[("only_item", "Only Item")])
    else {
        eprintln!("skipping ux_grids_empty_context_menu: data missing");
        return;
    };
    let grid = shop.grid;
    assert_eq!(h.ui()[grid].rows(), 0);
    h.set_clipboard("Only Item\t1\t2\t3");
    let rect = h.widget_rect(grid).expect("empty grid rect");
    h.right_click(Point::new(rect.x + 50, rect.y + 24 + 20));
    settle(&mut h);
    let items = h.menu_items();
    let captions: Vec<String> = items
        .iter()
        .map(|(caption, enabled)| {
            format!(
                "{}{}",
                caption.replace('&', ""),
                if *enabled { "" } else { " (disabled)" }
            )
        })
        .collect();
    assert!(
        items
            .iter()
            .any(|(caption, enabled)| caption.replace('&', "").contains("Insert") && *enabled),
        "Insert is enabled in an empty grid: {captions:?}"
    );
    assert!(
        items
            .iter()
            .any(|(caption, enabled)| caption.replace('&', "").contains("Paste") && *enabled),
        "Paste is enabled in an empty grid when the clipboard has text: {captions:?}"
    );
    let insert = captions
        .iter()
        .position(|caption| caption.starts_with("Insert"))
        .expect("Insert item");
    for _ in 0..=insert {
        h.press_key(InputKey::Down, Modifiers::NONE);
    }
    h.press_key(InputKey::Enter, Modifiers::NONE);
    settle(&mut h);
    assert_eq!(
        h.ui()[grid].rows(),
        1,
        "Insert from the empty grid menu adds a row"
    );
}

#[test]
fn ux_grids_widths_use_list_path_apply_other_tabs_and_double_click_autosizes() {
    let Some((mut h, _temp, _hooks, _project)) =
        open_synthetic_project("ux-grids-width-tabs", |project| {
            add_item(project, "only_item", "Only Item");
            add_blank_shop(project, "shop_a", "Shop A");
            add_blank_shop(project, "shop_b", "Shop B");
        })
    else {
        eprintln!("skipping ux_grids_widths_use_list_path: data missing");
        return;
    };
    let key_a = Key::new("shop_a").expect("key");
    let key_b = Key::new("shop_b").expect("key");
    let doc_a = m47_v1_open_record(&mut h, "shops", &key_a);
    let doc_b = m47_v1_open_record(&mut h, "shops", &key_b);
    h.send(Msg::Document(DocumentMsg::Activate(doc_a.clone())));
    settle(&mut h);
    let (grid_a, cols_a) = grid_for(&h, &doc_a, "trades").expect("trades A");
    let (grid_b, _) = grid_for(&h, &doc_b, "trades").expect("trades B");
    let (crafts_grid, crafts_cols) = grid_for(&h, &doc_a, "crafts").expect("crafts A");
    let old_a = h.ui()[grid_a].columns()[0].width();
    let old_b = h.ui()[grid_b].columns()[0].width();
    let old_craft = h.ui()[crafts_grid].columns()[0].width();
    let rect = h.widget_rect(grid_a).expect("trades A rect");
    let edge = Point::new(rect.x + 2 + old_a, rect.y + 2 + 10);
    h.pointer_move(edge);
    h.pointer_down();
    h.pointer_move(Point::new(edge.x + 80, edge.y));
    let project_key = h.app().current_project_key.clone().expect("project key");
    let column_key = crate::editor::record::grid_column_key(&FieldPath::new("trades"), &cols_a[0]);
    assert!(
        h.app()
            .settings
            .grid_columns_for(&project_key)
            .get("shops")
            .is_none_or(|columns| !columns.contains_key(&column_key)),
        "settings are saved when the drag ends, not while moving"
    );
    assert_eq!(
        h.ui()[grid_b].columns()[0].width(),
        old_b,
        "other open tabs wait for the drag to end"
    );
    h.pointer_up();
    settle(&mut h);
    let new_a = h.ui()[grid_a].columns()[0].width();
    assert_eq!(new_a, old_a + 80);
    assert_eq!(
        h.ui()[grid_b].columns()[0].width(),
        new_a,
        "the finished width applies to another open tab of the same table"
    );
    assert_eq!(
        h.ui()[crafts_grid].columns()[0].width(),
        old_craft,
        "crafts item_id keeps its own width instead of sharing trades item_id"
    );
    let crafts_key =
        crate::editor::record::grid_column_key(&FieldPath::new("crafts"), &crafts_cols[0]);
    assert_ne!(column_key, crafts_key, "the list path is part of the key");
    let saved = h.app().settings.grid_columns_for(&project_key);
    assert_eq!(
        saved
            .get("shops")
            .and_then(|columns| columns.get(&column_key)),
        Some(&new_a)
    );
    assert!(
        saved
            .get("shops")
            .is_none_or(|columns| !columns.contains_key(&crafts_key))
    );
    h.double_click(Point::new(rect.x + 2 + new_a, rect.y + 2 + 10));
    settle(&mut h);
    assert_eq!(
        h.ui()[grid_a].columns()[0].width(),
        old_a,
        "double-clicking the divider returns the column to autosize"
    );
    assert_eq!(
        h.ui()[grid_b].columns()[0].width(),
        old_b,
        "other open tabs also return to their own autosize"
    );
    assert!(
        h.app()
            .settings
            .grid_columns_for(&project_key)
            .get("shops")
            .is_none_or(|columns| !columns.contains_key(&column_key)),
        "double-click forgets the saved width"
    );
}

#[test]
fn ux_grids_paste_uses_the_same_row_discriminator_for_a_polymorphic_reference() {
    use eostudio_core::project::blank_record;
    use eostudio_core::record::Record;
    use eostudio_core::schema::FieldRef;

    let mut project = Project::from_preset("0.3.x", "Polymorphic Paste").expect("preset");
    let npc_schema = project.schema("npcs").expect("npcs").clone();
    let type_field = npc_schema.field("type").expect("type").clone();
    let mut target_field = npc_schema
        .field("behavior_id")
        .expect("behavior_id")
        .clone();
    target_field.name = "target".to_owned();
    target_field.roles.clear();
    target_field.hints.label = Some("Target".to_owned());
    target_field.reference = Some(FieldRef::Polymorphic {
        by: "type".to_owned(),
        map: [("Shop", "shops"), ("Inn", "inns")]
            .into_iter()
            .map(|(key, table)| (key.to_owned(), table.to_owned()))
            .collect(),
    });
    let item_fields = vec![type_field.clone(), target_field.clone()];

    let shop_schema = project.schema("shops").expect("shops").clone();
    let mut row = Record::new();
    row.insert("type".into(), Value::Enum("Inn".into()));
    row.insert("target".into(), Value::Ref(RefValue::None));
    let mut shop = blank_record(&shop_schema);
    shop.insert("name".into(), Value::Str("Shop Name".into()));
    shop.insert(
        "trades".into(),
        Value::List(vec![Value::Struct(row.clone())]),
    );
    let shop_key = Key::new("target_shop").expect("shop key");
    project.insert_record("shops", shop_key.clone(), shop);

    let columns = vec![
        crate::editor::record::GridColumnSpec {
            quest_behavior: false,
            field: Some(target_field),
            label: "Target".into(),
            ty: eostudio_core::schema::FieldType::Int {
                min: 0,
                max: 64_008,
            },
            reference: true,
            ref_table: None,
            computed: None,
            row_path: vec![crate::editor::record::RowPathStep::Field("target".into())],
            slot: None,
        },
        crate::editor::record::GridColumnSpec {
            quest_behavior: false,
            field: Some(type_field),
            label: "Kind".into(),
            ty: eostudio_core::schema::FieldType::Enum {
                name: "NpcType".into(),
            },
            reference: false,
            ref_table: None,
            computed: None,
            row_path: vec![crate::editor::record::RowPathStep::Field("type".into())],
            slot: None,
        },
    ];
    let target = RecordRef::new("shops", shop_key.clone());
    let updates = crate::editor::grid_ops::prepare_paste_updates_for_test(
        &project,
        &target,
        &FieldPath::new("trades"),
        "npcs",
        &columns,
        &item_fields,
        &[Value::Struct(row)],
        0,
        0,
        "Shop Name\tShop",
    )
    .expect("paste plan");
    let value_at = |path: &str| {
        updates
            .iter()
            .find(|(candidate, _)| candidate.as_str() == path)
            .map(|(_, value)| value.clone())
    };
    assert_eq!(value_at("trades[0].type"), Some(Value::Enum("Shop".into())));
    assert_eq!(
        value_at("trades[0].target"),
        Some(Value::Ref(RefValue::Key(shop_key))),
        "the reference resolves in the table selected by the pasted discriminator"
    );
}

fn append_keyboard_row(h: &mut Harness<App>, grid: Handle<Grid<Msg>>) -> usize {
    let before = h.ui()[grid].rows();
    h.focus_widget(grid);
    h.press_key(InputKey::Down, Modifiers::NONE);
    settle(h);
    let pick = h.app().ref_ui.picker.pick_list();
    if h.ui()[pick].is_open() {
        h.press_key(InputKey::Escape, Modifiers::NONE);
        settle(h);
    }
    h.focus_widget(grid);
    assert_eq!(h.ui()[grid].rows(), before + 1);
    assert!(h.app().pending_new_row.is_some());
    before
}

fn type_in_grid_cell(
    h: &mut Harness<App>,
    grid: Handle<Grid<Msg>>,
    row: usize,
    col: usize,
    text: &str,
) {
    h.ui()[grid].set_selected(Some((row, col)));
    h.focus_widget(grid);
    h.press_key(InputKey::F(2), Modifiers::NONE);
    h.type_text(text);
    settle(h);
    assert_eq!(h.ui()[grid].editing(), Some((row, col)));
}

fn trigger_build_dialog_by_key(h: &mut Harness<App>) {
    open_main_menu(h, 'b');
    settle(h);
    let items = h.menu_items();
    assert!(
        items.iter().any(|(caption, enabled)| {
            caption.replace('&', "").starts_with("Build Project") && *enabled
        }),
        "the Build menu opens with Build Project enabled: {items:?}"
    );
    h.press_key(InputKey::Enter, Modifiers::NONE);
    settle(h);
    assert!(h.app().build_dialog.is_some(), "Build dialog opens by key");
}

fn trigger_export_dialog_by_key(h: &mut Harness<App>) {
    open_main_menu(h, 'p');
    settle(h);
    let items = h.menu_items();
    assert!(
        items
            .iter()
            .any(|(caption, _)| caption.replace('&', "") == "Export"),
        "the Project menu opens with Export: {items:?}"
    );
    // Validate -> Import -> Export -> Vanilla Server.
    h.press_key(InputKey::Down, Modifiers::NONE);
    h.press_key(InputKey::Down, Modifiers::NONE);
    h.press_key(InputKey::Right, Modifiers::NONE);
    settle(h);
    h.press_key(InputKey::Enter, Modifiers::NONE);
    settle(h);
    assert!(
        h.app().export_dialog.is_some(),
        "Export dialog opens by key"
    );
}

fn close_build_dialog(h: &mut Harness<App>) {
    if h.app().build_dialog.is_some() {
        h.send(Msg::Work(crate::dialogs::messages::WorkMsg::BuildResult(
            ModalResult::Cancel,
        )));
        settle(h);
    }
}

fn close_export_dialog(h: &mut Harness<App>) {
    if h.app().export_dialog.is_some() {
        h.send(Msg::Work(crate::dialogs::messages::WorkMsg::ExportResult(
            ModalResult::Cancel,
        )));
        settle(h);
    }
}

fn click_editor_tab(h: &mut Harness<App>, doc: &DocKey, caption: &str) {
    let (pages, captions) = {
        let editor = w2_editor(h, doc);
        let pages = editor.pages.expect("record editor pages");
        (pages, editor.tab_captions().to_vec())
    };
    let index = captions
        .iter()
        .position(|candidate| candidate == caption)
        .unwrap_or_else(|| panic!("tab {caption:?} in {captions:?}"));
    let rect = h.widget_rect(pages).expect("pages rect");
    let metrics = h.ui().theme_metrics();
    let mut x = metrics.tab_top;
    let mut point = None;
    for (i, text) in captions.iter().enumerate() {
        let width = h.ui().text_size(text, false).width + 2 * metrics.tab_pad;
        if i == index {
            point = Some(Point::new(
                rect.x + x + width / 2,
                rect.y + metrics.tab_top + metrics.tab_height / 2,
            ));
            break;
        }
        x += width;
    }
    h.click(point.expect("tab point"));
    settle(h);
}

#[test]
fn ux_grids_save_build_export_commit_a_typed_row_before_cleanup() {
    // Save with a typed value: commit stores 5, then the row is no longer untouched.
    let Some((mut h, _temp, _hooks, shop)) =
        open_empty_shop("ux-grids-save-typed", &[("only_item", "Only Item")])
    else {
        eprintln!(
            "skipping ux_grids_save_build_export_commit_a_typed_row_before_cleanup: data missing"
        );
        return;
    };
    append_keyboard_row(&mut h, shop.grid);
    type_in_grid_cell(&mut h, shop.grid, 0, 1, "5");
    h.press_key(InputKey::Char('s'), command_modifiers());
    settle(&mut h);
    assert_eq!(h.ui()[shop.grid].rows(), 1, "Ctrl+S keeps the typed row");
    assert_eq!(
        value(&h, &shop.target, "trades[0].buy_price"),
        Value::Int(5),
        "Ctrl+S commits the typed value into the row"
    );
    assert!(h.app().pending_new_row.is_none());

    // Save with an untouched row removes it.
    let Some((mut h, _temp, _hooks, shop)) =
        open_empty_shop("ux-grids-save-untouched", &[("only_item", "Only Item")])
    else {
        return;
    };
    append_keyboard_row(&mut h, shop.grid);
    h.press_key(InputKey::Char('s'), command_modifiers());
    settle(&mut h);
    assert_eq!(h.ui()[shop.grid].rows(), 0, "Ctrl+S drops an untouched row");

    // Save with an invalid value keeps the row and its error.
    let Some((mut h, _temp, _hooks, shop)) =
        open_empty_shop("ux-grids-save-invalid", &[("only_item", "Only Item")])
    else {
        return;
    };
    append_keyboard_row(&mut h, shop.grid);
    type_in_grid_cell(&mut h, shop.grid, 0, 1, "abc");
    h.press_key(InputKey::Char('s'), command_modifiers());
    settle(&mut h);
    assert_eq!(h.ui()[shop.grid].rows(), 1, "refused commit keeps the row");
    assert_eq!(h.ui()[shop.grid].cell(0, 1), "abc");
    assert_eq!(
        h.ui()[shop.grid].cell_color(0, 1),
        Some(TextColor::Role(ColorRole::ErrorText))
    );

    // Build by key press: typed row kept with value, untouched row removed.
    let Some((mut h, _temp, _hooks, shop)) =
        open_empty_shop("ux-grids-build-typed", &[("only_item", "Only Item")])
    else {
        return;
    };
    append_keyboard_row(&mut h, shop.grid);
    type_in_grid_cell(&mut h, shop.grid, 0, 1, "5");
    trigger_build_dialog_by_key(&mut h);
    assert_eq!(h.ui()[shop.grid].rows(), 1, "Build keeps the typed row");
    assert_eq!(
        value(&h, &shop.target, "trades[0].buy_price"),
        Value::Int(5)
    );
    close_build_dialog(&mut h);

    let Some((mut h, _temp, _hooks, shop)) =
        open_empty_shop("ux-grids-build-untouched", &[("only_item", "Only Item")])
    else {
        return;
    };
    append_keyboard_row(&mut h, shop.grid);
    trigger_build_dialog_by_key(&mut h);
    assert_eq!(h.ui()[shop.grid].rows(), 0, "Build drops an untouched row");
    close_build_dialog(&mut h);

    // Export by key press: typed row kept with value, untouched row removed.
    let Some((mut h, _temp, _hooks, shop)) =
        open_empty_shop("ux-grids-export-typed", &[("only_item", "Only Item")])
    else {
        return;
    };
    append_keyboard_row(&mut h, shop.grid);
    type_in_grid_cell(&mut h, shop.grid, 0, 1, "5");
    trigger_export_dialog_by_key(&mut h);
    assert_eq!(h.ui()[shop.grid].rows(), 1, "Export keeps the typed row");
    assert_eq!(
        value(&h, &shop.target, "trades[0].buy_price"),
        Value::Int(5)
    );
    close_export_dialog(&mut h);

    let Some((mut h, _temp, _hooks, shop)) =
        open_empty_shop("ux-grids-export-untouched", &[("only_item", "Only Item")])
    else {
        return;
    };
    append_keyboard_row(&mut h, shop.grid);
    trigger_export_dialog_by_key(&mut h);
    assert_eq!(h.ui()[shop.grid].rows(), 0, "Export drops an untouched row");
    close_export_dialog(&mut h);
}

#[test]
fn ux_grids_leaving_grid_commits_a_typed_row_before_cleanup() {
    // F6 with a typed row commits it; F6 with an untouched row drops it.
    let Some((mut h, _temp, _hooks, shop)) =
        open_empty_shop("ux-grids-f6-typed", &[("only_item", "Only Item")])
    else {
        return;
    };
    append_keyboard_row(&mut h, shop.grid);
    type_in_grid_cell(&mut h, shop.grid, 0, 1, "5");
    h.press_key(InputKey::F(6), Modifiers::NONE);
    settle(&mut h);
    assert_eq!(h.ui()[shop.grid].rows(), 1, "F6 keeps the typed row");
    assert_eq!(
        value(&h, &shop.target, "trades[0].buy_price"),
        Value::Int(5)
    );

    let Some((mut h, _temp, _hooks, shop)) =
        open_empty_shop("ux-grids-f6-untouched", &[("only_item", "Only Item")])
    else {
        return;
    };
    append_keyboard_row(&mut h, shop.grid);
    h.press_key(InputKey::F(6), Modifiers::NONE);
    settle(&mut h);
    assert_eq!(h.ui()[shop.grid].rows(), 0, "F6 drops an untouched row");

    // Clicking another control with a typed row commits it; untouched row drops.
    let name_edit = |h: &Harness<App>, doc: &DocKey| match w2_editor(h, doc)
        .fields
        .get(&FieldPath::new("name"))
    {
        Some(FieldBinding::Str { widget }) => *widget,
        other => panic!("name edit: {other:?}"),
    };
    let Some((mut h, _temp, _hooks, shop)) =
        open_empty_shop("ux-grids-click-typed", &[("only_item", "Only Item")])
    else {
        return;
    };
    append_keyboard_row(&mut h, shop.grid);
    type_in_grid_cell(&mut h, shop.grid, 0, 1, "5");
    let edit = name_edit(&h, &shop.doc);
    h.click_widget(edit);
    settle(&mut h);
    assert_eq!(h.ui()[shop.grid].rows(), 1, "click keeps the typed row");
    assert_eq!(
        value(&h, &shop.target, "trades[0].buy_price"),
        Value::Int(5)
    );
    assert!(h.has_focus(edit));

    let Some((mut h, _temp, _hooks, shop)) =
        open_empty_shop("ux-grids-click-untouched", &[("only_item", "Only Item")])
    else {
        return;
    };
    append_keyboard_row(&mut h, shop.grid);
    let edit = name_edit(&h, &shop.doc);
    h.click_widget(edit);
    settle(&mut h);
    assert_eq!(h.ui()[shop.grid].rows(), 0, "click drops an untouched row");

    // Refused commit when leaving by F6 keeps the row and error.
    let Some((mut h, _temp, _hooks, shop)) =
        open_empty_shop("ux-grids-f6-invalid", &[("only_item", "Only Item")])
    else {
        return;
    };
    append_keyboard_row(&mut h, shop.grid);
    type_in_grid_cell(&mut h, shop.grid, 0, 1, "abc");
    h.press_key(InputKey::F(6), Modifiers::NONE);
    settle(&mut h);
    assert_eq!(
        h.ui()[shop.grid].rows(),
        1,
        "refused F6 commit keeps the row"
    );
    assert_eq!(h.ui()[shop.grid].cell(0, 1), "abc");

    // Switching editor tabs while a cell editor is open commits typed rows and
    // drops untouched ones.
    let Some((mut h, _temp, _hooks, npc)) = open_drops_grid("ux-grids-tab-typed") else {
        return;
    };
    let before = h.ui()[npc.grid].rows();
    append_keyboard_row(&mut h, npc.grid);
    type_in_grid_cell(&mut h, npc.grid, before, 1, "5");
    click_editor_tab(&mut h, &npc.doc, "General");
    settle(&mut h);
    assert_eq!(
        h.ui()[npc.grid].rows(),
        before + 1,
        "tab switch keeps typed row"
    );
    assert_eq!(
        value(
            &h,
            &npc.target,
            &format!("drops[0].drops[{before}].min_amount")
        ),
        Value::Int(5)
    );

    let Some((mut h, _temp, _hooks, npc)) = open_drops_grid("ux-grids-tab-untouched") else {
        return;
    };
    let before = h.ui()[npc.grid].rows();
    append_keyboard_row(&mut h, npc.grid);
    click_editor_tab(&mut h, &npc.doc, "General");
    settle(&mut h);
    assert_eq!(
        h.ui()[npc.grid].rows(),
        before,
        "tab switch drops untouched row"
    );
}

#[test]
fn ux_grids_copy_paste_keeps_our_quoted_talk_line() {
    let Some((mut h, _temp, _hooks, talk)) = open_talk_grid("ux-grids-quoted-copy") else {
        return;
    };
    let grid = talk.grid;
    h.send(Msg::Editor(EditorMsg::Cell {
        doc: talk.doc.clone(),
        path: FieldPath::new("talk[0].messages"),
        row: 0,
        col: 0,
        text: "\"Stay away!\"".to_owned(),
    }));
    settle(&mut h);
    assert_eq!(h.ui()[grid].cell(0, 0), "\"Stay away!\"");
    h.ui()[grid].set_selected(Some((0, 0)));
    h.focus_widget(grid);
    refresh_grid_commands(&mut h, &talk.doc, "talk[0].messages", 0);
    h.press_key(InputKey::Char('c'), command_modifiers());
    settle(&mut h);
    assert_eq!(h.clipboard(), "\"Stay away!\"");
    h.ui()[grid].set_selected(Some((1, 0)));
    h.focus_widget(grid);
    h.press_key(InputKey::Char('v'), command_modifiers());
    settle(&mut h);
    assert!(h.app().grid_paste_dialog.is_none());
    assert_eq!(
        h.ui()[grid].cell(1, 0),
        "\"Stay away!\"",
        "our copy of a quoted talk line pastes back with its quotes"
    );
    assert_eq!(
        value(&h, &talk.target, "talk[0].messages[1].message"),
        Value::Str("\"Stay away!\"".to_owned())
    );
}

#[test]
fn ux_grids_copy_paste_ambiguous_reference_uses_the_copied_reference() {
    use eostudio_core::project::blank_record;
    use eostudio_core::record::Record;
    let Some((mut h, _temp, _hooks, _project)) =
        open_synthetic_project("ux-grids-copied-ref", |project| {
            for (key_name, graphic) in [("gloves_a", 1), ("gloves_b", 2)] {
                let schema = project.schema("items").expect("items").clone();
                let mut item = blank_record(&schema);
                item.insert("name".into(), Value::Str("Leather Gloves".into()));
                item.insert("graphic_id".into(), Value::Int(graphic));
                project.insert_record("items", Key::new(key_name).expect("key"), item);
            }
            let shop_schema = project.schema("shops").expect("shops").clone();
            for (shop_name, glove) in [("glove_shop_a", "gloves_a"), ("glove_shop_b", "gloves_b")] {
                let mut row = Record::new();
                row.insert(
                    "item_id".into(),
                    Value::Ref(RefValue::Key(Key::new(glove).expect("glove key"))),
                );
                row.insert("buy_price".into(), Value::Int(10));
                row.insert("sell_price".into(), Value::Int(5));
                row.insert("max_amount".into(), Value::Int(100));
                let mut shop = blank_record(&shop_schema);
                shop.insert("name".into(), Value::Str(shop_name.into()));
                shop.insert("trades".into(), Value::List(vec![Value::Struct(row)]));
                project.insert_record("shops", Key::new(shop_name).expect("shop key"), shop);
            }
        })
    else {
        return;
    };
    let shop_a = Key::new("glove_shop_a").expect("a");
    let shop_b = Key::new("glove_shop_b").expect("b");
    let doc_a = m47_v1_open_record(&mut h, "shops", &shop_a);
    settle(&mut h);
    let (grid_a, _) = grid_for(&h, &doc_a, "trades").expect("grid a");
    h.ui()[grid_a].set_selected(Some((0, 0)));
    h.focus_widget(grid_a);
    h.press_key(InputKey::Char('c'), command_modifiers());
    settle(&mut h);
    let copied = h.clipboard();
    assert!(
        copied.starts_with("Leather Gloves") && copied.contains("(1 of 2)"),
        "copied same-named reference keeps the shared disambiguated label: {copied:?}"
    );
    let doc_b = m47_v1_open_record(&mut h, "shops", &shop_b);
    settle(&mut h);
    let (grid_b, _) = grid_for(&h, &doc_b, "trades").expect("grid b");
    h.ui()[grid_b].set_selected(Some((0, 0)));
    h.focus_widget(grid_b);
    h.press_key(InputKey::Char('v'), command_modifiers());
    settle(&mut h);
    assert!(
        h.app().grid_paste_dialog.is_none(),
        "copied reference pastes without asking which same-named item is meant"
    );
    assert_eq!(
        value(&h, &RecordRef::new("shops", shop_b), "trades[0].item_id"),
        Value::Ref(RefValue::Key(Key::new("gloves_a").expect("gloves_a"))),
        "the exact copied stored reference is used"
    );
}

#[test]
#[ignore = "ux-grids review screenshots (writes PNGs to target/review; run with --ignored)"]
fn ux_grids_review_screenshots() {
    for (width, height) in [(1024u32, 768u32), (1920, 1080)] {
        let Some((mut h, _temp, _hooks, npc)) =
            open_drops_grid_at(&format!("ux-grids-shots-{width}"), width, height)
        else {
            eprintln!("skipping ux_grids_review_screenshots: test data missing");
            return;
        };
        let grid = npc.grid;
        let rate_col = column_index(&npc.columns, "rate");
        ensure_rows(&mut h, &npc, 2);
        // Two rows: 50,000 + 20,000 stored rates total over 100%, so the first
        // shows 78.125% and the second is cut at 21.875% of its 31.25%.
        for (row, rate) in [(0usize, "50000"), (1, "20000")] {
            h.send(Msg::Editor(EditorMsg::Cell {
                doc: npc.doc.clone(),
                path: npc.path.clone(),
                row,
                col: rate_col,
                text: rate.to_owned(),
            }));
        }
        settle(&mut h);
        h.focus_widget(grid);
        settle(&mut h);
        save_app_screenshot(&mut h, &format!("ux-grids-drops-{width}x{height}.png"));

        // The unified grid context menu over a drops row.
        let rect = h.widget_rect(grid).expect("grid visible");
        h.right_click(Point::new(rect.x + 80, rect.y + 2 + 24 + 12));
        settle(&mut h);
        save_app_screenshot(&mut h, &format!("ux-grids-menu-{width}x{height}.png"));
        h.press_key(InputKey::Escape, Modifiers::NONE);
        settle(&mut h);

        // The paste review dialog listing an unknown reference and bad number.
        h.set_clipboard("No Such Item At All\tnot a number");
        h.ui()[grid].set_selected(Some((0, 0)));
        h.focus_widget(grid);
        h.send(Msg::Menu(MenuMsg::Paste));
        settle(&mut h);
        save_app_screenshot(
            &mut h,
            &format!("ux-grids-paste-dialog-{width}x{height}.png"),
        );
        h.send(Msg::Editor(EditorMsg::GridPasteResult {
            doc: npc.doc.clone(),
            result: ModalResult::Cancel,
        }));
        settle(&mut h);

        // A long list of distinct unresolved names stays within the screen and
        // scrolls its issue list while the buttons stay visible.
        h.set_clipboard(
            &(0..80)
                .map(|index| format!("Missing item {index}\tnot a number"))
                .collect::<Vec<_>>()
                .join("\n"),
        );
        h.ui()[grid].set_selected(Some((0, 0)));
        h.focus_widget(grid);
        h.send(Msg::Menu(MenuMsg::Paste));
        settle(&mut h);
        save_app_screenshot(&mut h, &format!("ux-grids-paste-many-{width}x{height}.png"));
        h.send(Msg::Editor(EditorMsg::GridPasteResult {
            doc: npc.doc.clone(),
            result: ModalResult::Cancel,
        }));
        settle(&mut h);
    }
}

#[test]
#[ignore = "perf: run with cargo xtask perf"]
fn perf_paste_1000_rows_4_columns_into_drops_grid() {
    let Some((mut h, _temp, _hooks, npc)) = open_drops_grid("ux-grids-perf-paste") else {
        eprintln!("skipping perf_paste_1000_rows_4_columns_into_drops_grid: data missing");
        return;
    };
    let grid = npc.grid;
    let item_key = npc
        .project
        .tables
        .get("items")
        .and_then(|items| items.keys().next())
        .cloned()
        .expect("an item");
    let item_name = crate::display::record_name(&npc.project, "items", &item_key);
    let clipboard = (0..1000)
        .map(|_| format!("{item_name}\t1\t1\t1600"))
        .collect::<Vec<_>>()
        .join("\n");
    h.set_clipboard(&clipboard);
    h.ui()[grid].set_selected(Some((0, 0)));
    h.focus_widget(grid);
    // Fill the grid once without timing, so the measured paste overwrites
    // 1,000 existing rows (including the per-cell update lookup).
    h.send(Msg::Menu(MenuMsg::Paste));
    settle(&mut h);
    assert!(h.ui()[grid].rows() >= 1000);
    let start = std::time::Instant::now();
    h.send(Msg::Menu(MenuMsg::Paste));
    settle(&mut h);
    let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
    eprintln!("perf paste 1000x4 drops grid: {elapsed_ms:.2} ms");
    perf_budget(
        "paste 1000 rows x 4 columns into drops grid",
        elapsed_ms,
        250.0,
        false,
    );
}
