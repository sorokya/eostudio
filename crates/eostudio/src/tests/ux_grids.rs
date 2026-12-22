//! Round 2 grids (plan 2A): spreadsheet entry, whole-selection row commands,
//! tab-separated clipboard with review dialog, one context menu, remembered
//! column widths, Esc restoring invalid cells and typed drop percentages.

use super::harness::*;

use bevel::{Key as BevelKey, ModalResult};
use eostudio_core::drops::effective_drop_rates;

fn settle(h: &mut Harness<App>) {
    let _ = h.render();
    let _ = h.render();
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
    h.ui().set_form_size(form, width as i32, height as i32);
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

#[test]
fn ux_grids_entry_mode_tabs_adds_and_opens_the_picker() {
    let Some((mut h, _temp, _hooks, npc)) = open_drops_grid("ux-grids-entry") else {
        eprintln!("skipping ux_grids_entry_mode_tabs_adds_and_opens_the_picker: test data missing");
        return;
    };
    let grid = npc.grid;
    h.focus_widget(grid);
    h.ui()[grid].select(Some((0, 0)));
    let _ = h.render();
    h.press_key(InputKey::Tab, Modifiers::NONE);
    settle(&mut h);
    assert_eq!(h.ui()[grid].caret(), Some((0, 1)), "Tab moves right");
    h.press_key(InputKey::Tab, Modifiers::SHIFT);
    settle(&mut h);
    assert_eq!(h.ui()[grid].caret(), Some((0, 0)), "Shift+Tab moves back");

    let before_rows = h.ui()[grid].rows();
    let last_row = before_rows.saturating_sub(1);
    let last_col = h.ui()[grid].cols().saturating_sub(1);
    h.ui()[grid].select(Some((last_row, last_col)));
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
    h.ui()[grid].select(Some((last_row, 0)));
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
    h.press_key(InputKey::Char('d'), Modifiers::CTRL);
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
    h.ui()[grid].select(Some((0, min_col)));
    h.focus_widget(grid);
    h.send(Msg::Menu(MenuMsg::Copy));
    settle(&mut h);
    let copied = h.clipboard().to_owned();
    h.ui()[grid].select(Some((0, max_col)));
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
    h.ui()[grid].select(Some((0, min_col)));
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
    h.ui()[grid].select(Some((0, min_col)));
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
    h.ui()[grid].select(Some((0, 0)));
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
    h.ui()[grid].select(Some((0, 0)));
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
    h.ui()[grid].select(Some((0, min_col)));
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
    let old_width = h.ui()[grid].columns()[col].get_width();
    let rect = h.widget_rect(grid).expect("grid rect");
    let left: i32 = h.ui()[grid].columns()[..col]
        .iter()
        .map(|column| column.get_width())
        .sum();
    let edge_x = rect.x + 2 + left + old_width;
    let header_y = rect.y + 2 + 10;
    h.drag(
        Point::new(edge_x, header_y),
        Point::new(edge_x + 60, header_y),
    );
    settle(&mut h);
    let new_width = h.ui()[grid].columns()[col].get_width();
    assert!(
        (new_width - (old_width + 60)).abs() <= 3,
        "dragging the divider widened {old_width} -> {new_width}"
    );
    let width_after_drag = new_width;

    // Editing another cell must not autosize the user-set column.
    h.ui()[grid].select(Some((0, col)));
    h.focus_widget(grid);
    h.press_key(InputKey::F(2), Modifiers::NONE);
    h.type_text("123456789");
    h.press_key(InputKey::Enter, Modifiers::NONE);
    settle(&mut h);
    assert_eq!(
        h.ui()[grid].columns()[col].get_width(),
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
        h.ui()[reopened].columns()[col].get_width(),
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
    h.ui()[grid].select(Some((0, chance_col)));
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
    h.ui()[grid].select(Some((0, chance_col)));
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
    h.ui()[grid].select(Some((0, min_col)));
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
    h.ui()[grid].select(Some((0, chance_col)));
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
        format!("{:.2}%", 50_000.0 * 100.0 / 64_000.0)
    );
    assert_eq!(
        h.ui()[grid].cell(1, chance_col),
        format!("{:.2}%", 14_000.0 * 100.0 / 64_000.0)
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
    assert!(
        hint.contains("cut") || hint.contains("never drops"),
        "cut row tooltip explains: {hint}"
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
    h.ui()[grid].select(Some((0, rate_col)));
    h.ui()[grid].select(Some((0, chance_col)));
    let _ = h.render();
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
    for key_name in ["twin_a", "twin_b"] {
        let mut item = blank_record(&item_schema);
        item.insert("name".to_owned(), Value::Str("Twin".to_owned()));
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
    let (grid, columns) = {
        let editor = w2_editor(&h, &doc);
        let binding = editor
            .grids
            .get(&FieldPath::new("trades"))
            .expect("trades grid");
        (binding.grid, binding.columns.clone())
    };
    assert_eq!(
        h.ui()[grid].rows(),
        0,
        "the synthetic shop starts with no trades"
    );
    assert_eq!(columns.len(), 4);
    h.set_clipboard("Twin\t10\t5\t50\nTwin\t20\t6\t60");
    h.ui()[grid].select(Some((0, 0)));
    h.send(Msg::Editor(EditorMsg::AddRow {
        doc: doc.clone(),
        path: FieldPath::new("trades"),
    }));
    settle(&mut h);
    // Remove the extra row the Add message created so the grid is empty again.
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert_eq!(h.ui()[grid].rows(), 0);
    h.focus_widget(grid);
    h.send(Msg::Menu(MenuMsg::Paste));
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
    assert_eq!(combos.len(), 2, "one picker per ambiguous pasted name");
    for issue in 0..2 {
        h.send(Msg::Editor(EditorMsg::GridPasteChoice {
            doc: doc.clone(),
            issue,
            choice: issue + 1,
        }));
    }
    h.send(Msg::Editor(EditorMsg::GridPasteResult {
        doc: doc.clone(),
        result: ModalResult::Ok,
    }));
    settle(&mut h);
    assert_eq!(
        h.ui()[grid].rows(),
        2,
        "pasting into an empty grid adds rows"
    );
    let target = RecordRef::new("shops", shop_key.clone());
    let items: Vec<Key> = ["trades[0].item_id", "trades[1].item_id"]
        .into_iter()
        .map(|path| match value(&h, &target, path) {
            Value::Ref(RefValue::Key(key)) => key,
            other => panic!("trade item reference: {other:?}"),
        })
        .collect();
    assert_ne!(
        items[0], items[1],
        "the two picks resolved to different records"
    );
    assert_eq!(value(&h, &target, "trades[0].buy_price"), Value::Int(10));
    assert_eq!(value(&h, &target, "trades[1].buy_price"), Value::Int(20));
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert_eq!(h.ui()[grid].rows(), 0, "the whole paste is one undo step");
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
        // shows 78.12% and the second is cut at 21.88% of its 31.25%.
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
        h.ui()[grid].select(Some((0, 0)));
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
    }
}
