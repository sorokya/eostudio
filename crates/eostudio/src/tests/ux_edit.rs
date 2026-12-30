//! Round 2 editing and undo regressions (plan 1A, task r2-edit).

use super::harness::*;

use crate::display;
use crate::msg::{
    BulkMsg, DockMsg, EditorMsg, GfxMsg, GfxSheetAction, HelpDocMsg, MenuMsg, Msg, PaintAction,
    PaintMsg, PaintTool, SchemaMsg, TreeMsg,
};
use bevel::{KeyEvent, ModalResult};
use eostudio_core::edit::Command;
use eostudio_core::project::NativeFs;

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
        &h.app().open.as_ref().expect("project").project,
        target,
        &FieldPath::new(path),
    )
    .expect("value")
}

type NpcBundle = (
    Harness<App>,
    TempDir,
    TestHooks,
    Key,
    DocKey,
    Handle<bevel::SpinEdit<Msg>>,
    Handle<Grid<Msg>>,
);

fn npc_bundle(label: &str) -> Option<NpcBundle> {
    let (mut h, temp, hooks, project) = g1_import_project(label)?;
    let key = npc_with_drops(&project).expect("an NPC with drops");
    let doc = m47_v1_open_record(&mut h, "npcs", &key);
    let editor = w2_editor(&h, &doc);
    let grid = editor
        .grids
        .get(&FieldPath::new("drops[0].drops"))
        .expect("drops grid")
        .grid;
    let hp = match editor.fields.get(&FieldPath::new("hp")) {
        Some(FieldBinding::IntSpin { widget }) => *widget,
        other => panic!("hp binding: {other:?}"),
    };
    Some((h, temp, hooks, key, doc, hp, grid))
}

fn open_help_file(h: &mut Harness<App>) -> Option<(DocKey, Handle<bevel::Memo<Msg>>, String)> {
    let project = h.app().open.as_ref()?.project.clone();
    let file = project
        .client_files
        .keys()
        .find(|path| path.starts_with("help/") && path.ends_with(".txt"))?
        .clone();
    let doc = DocKey::Text(file.clone());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    settle(h);
    let memo = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.help.as_ref())
        .map(|help| help.memo)
        .expect("help memo");
    Some((doc, memo, file))
}

fn bulk_set_int(h: &mut Harness<App>, table: &str, field: &str, value: i64) {
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::BulkEdit,
        node_key: format!("table:{table}"),
    }));
    settle(h);
    assert!(h.app().bulk_edit_dialog.is_some(), "bulk editor opens");
    h.send(Msg::Bulk(BulkMsg::SelectAll));
    settle(h);
    h.send(Msg::Bulk(BulkMsg::IntText {
        path: FieldPath::new(field),
        text: value.to_string(),
    }));
    settle(h);
    h.send(Msg::Bulk(BulkMsg::Apply));
    settle(h);
    assert!(
        h.app().bulk_edit_dialog.is_none(),
        "bulk edit applied and closed"
    );
}

fn wait_project_open(h: &mut Harness<App>, deadline: Instant) {
    while h.app().open.is_none() || h.app().pending_load.is_some() {
        assert!(Instant::now() < deadline, "project load timed out");
        let _ = h.wait_for_message(Duration::from_millis(50));
        let _ = h.render();
    }
    settle(h);
}

#[test]
fn r2_edit_ctrl_s_commits_focused_spin_edit() {
    let Some((mut h, temp, _hooks, project)) = g1_import_project("r2-edit-spin") else {
        eprintln!("skipping r2_edit_ctrl_s_commits_focused_spin_edit: test data is missing");
        return;
    };
    let key = npc_with_drops(&project).expect("NPC with drops");
    let doc = m47_v1_open_record(&mut h, "npcs", &key);
    select_doc_tab(&mut h, &doc, "Combat");
    let target = RecordRef::new("npcs", key.clone());
    let old = value(&h, &target, "hp");
    let old_number = match old {
        Value::Int(number) => number,
        other => panic!("hp is an int: {other:?}"),
    };
    let new_number = if old_number == 77 { 78 } else { 77 };
    let hp = match w2_editor(&h, &doc).fields.get(&FieldPath::new("hp")) {
        Some(FieldBinding::IntSpin { widget }) => *widget,
        other => panic!("hp binding: {other:?}"),
    };
    h.focus_widget(hp);
    h.type_text(&new_number.to_string());
    h.press_key(InputKey::Char('s'), command_modifiers());
    settle(&mut h);

    assert_eq!(
        value(&h, &target, "hp"),
        Value::Int(i64::from(new_number)),
        "Ctrl+S commits the focused spin edit before saving"
    );
    assert_eq!(status_message(&mut h), "Project saved");
    assert!(
        !h.app().open.as_ref().unwrap().project.is_dirty(),
        "the committed change was saved"
    );
    assert!(h.has_focus(hp), "focus stays in the spin edit");
    let text = fs::read_to_string(
        temp.path
            .join(format!("project/npcs/{}.toml", key.as_str())),
    )
    .expect("saved NPC file");
    assert!(text.contains(&format!("hp = {new_number}")), "{text}");
}

#[test]
fn r2_edit_ctrl_s_commits_grid_cell_text() {
    let Some((mut h, _temp, _hooks, key, doc, _hp, grid)) = npc_bundle("r2-edit-grid-save") else {
        eprintln!("skipping r2_edit_ctrl_s_commits_grid_cell_text: test data is missing");
        return;
    };
    let target = RecordRef::new("npcs", key);
    let old = match value(&h, &target, "drops[0].drops[0].min_amount") {
        Value::Int(number) => number,
        other => panic!("min_amount is an int: {other:?}"),
    };
    let new_number = if old == 2 { 3 } else { 2 };
    select_doc_tab(&mut h, &doc, "Drops");
    h.ui()[grid].select(Some((0, 1)));
    h.focus_widget(grid);
    h.press_key(InputKey::F(2), Modifiers::NONE);
    h.type_text(&new_number.to_string());
    h.press_key(InputKey::Char('s'), command_modifiers());
    settle(&mut h);

    assert_eq!(
        value(&h, &target, "drops[0].drops[0].min_amount"),
        Value::Int(new_number),
        "Ctrl+S commits the open grid cell"
    );
    assert_eq!(
        h.ui()[grid].editing(),
        None,
        "the committed cell editor closes"
    );
    assert!(h.has_focus(grid), "focus stays in the grid");
    assert!(
        !h.app().open.as_ref().unwrap().project.is_dirty(),
        "the committed cell was saved"
    );
    assert_eq!(status_message(&mut h), "Project saved");
}

#[test]
fn r2_edit_ctrl_s_commits_text_field_memo_and_ref_field() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r2-edit-cover") else {
        eprintln!("skipping r2_edit_ctrl_s_commits_text_field_memo_and_ref_field: data missing");
        return;
    };
    let key = npc_with_drops(&project).expect("NPC with drops");
    let doc = m47_v1_open_record(&mut h, "npcs", &key);
    let target = RecordRef::new("npcs", key.clone());
    let old_name = match value(&h, &target, "name") {
        Value::Str(text) => text,
        other => panic!("name is text: {other:?}"),
    };
    let name_edit = match w2_editor(&h, &doc).fields.get(&FieldPath::new("name")) {
        Some(FieldBinding::Str { widget }) => *widget,
        other => panic!("name binding: {other:?}"),
    };
    let new_name = format!("{old_name} Jr");
    h.focus_widget(name_edit);
    h.type_text(&new_name);
    h.press_key(InputKey::Char('s'), command_modifiers());
    settle(&mut h);
    assert_eq!(
        value(&h, &target, "name"),
        Value::Str(new_name),
        "text field edit is saved"
    );
    assert!(!h.app().open.as_ref().unwrap().project.is_dirty());
    assert!(h.has_focus(name_edit), "text field keeps focus after save");

    // Memo document: Ctrl+S saves the text that was typed.
    let Some((help_doc, memo, help_file)) = open_help_file(&mut h) else {
        eprintln!("skipping memo part: no help file in test data");
        return;
    };
    let original = h.ui()[memo].text().to_owned();
    h.focus_widget(memo);
    h.ui()[memo].set_caret(original.chars().count());
    h.type_text("Z");
    settle(&mut h);
    let edited = h.ui()[memo].text().to_owned();
    assert_ne!(edited, original);
    h.press_key(InputKey::Char('s'), command_modifiers());
    settle(&mut h);
    let saved = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .client_files
        .get(&help_file)
        .cloned()
        .expect("saved help file");
    assert!(
        std::str::from_utf8(&saved).is_ok_and(|text| text.contains(edited.trim_end())),
        "memo edit saved: {help_doc:?}"
    );
    assert!(!h.app().open.as_ref().unwrap().project.is_dirty());

    // Reference field: Ctrl+S while it is focused saves and keeps focus.
    let shop_npc = m46_find_shop_npc(&project).expect("shop NPC");
    let shop_doc = m47_v1_open_record(&mut h, "npcs", &shop_npc);
    select_doc_tab(&mut h, &shop_doc, "General");
    let field = ref_field_binding(h.app(), &shop_doc, &FieldPath::new("behavior_id"));
    h.focus_widget(field.focus);
    h.press_key(InputKey::Char('s'), command_modifiers());
    settle(&mut h);
    assert_eq!(status_message(&mut h), "Project saved");
    assert!(
        h.has_focus(field.focus),
        "reference field keeps focus after save"
    );
}

#[test]
fn r2_edit_build_export_close_and_undo_commit_the_focused_field() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r2-edit-actions") else {
        eprintln!(
            "skipping r2_edit_build_export_close_and_undo_commit_the_focused_field: data missing"
        );
        return;
    };
    let key = npc_with_drops(&project).expect("NPC with drops");
    let doc = m47_v1_open_record(&mut h, "npcs", &key);
    select_doc_tab(&mut h, &doc, "Combat");
    let target = RecordRef::new("npcs", key.clone());
    let old = match value(&h, &target, "hp") {
        Value::Int(number) => number,
        other => panic!("hp is an int: {other:?}"),
    };
    let hp = match w2_editor(&h, &doc).fields.get(&FieldPath::new("hp")) {
        Some(FieldBinding::IntSpin { widget }) => *widget,
        other => panic!("hp binding: {other:?}"),
    };
    let name_edit = match w2_editor(&h, &doc).fields.get(&FieldPath::new("name")) {
        Some(FieldBinding::Str { widget }) => *widget,
        other => panic!("name binding: {other:?}"),
    };
    let type_hp = |h: &mut Harness<App>, value: i64| {
        h.focus_widget(name_edit);
        h.focus_widget(hp);
        h.type_text(&value.to_string());
    };

    // Build dialog entry.
    let v1 = old + 1;
    type_hp(&mut h, v1);
    h.send(Msg::Menu(MenuMsg::BuildProject));
    settle(&mut h);
    assert_eq!(value(&h, &target, "hp"), Value::Int(v1));
    assert!(h.app().build_dialog.is_some());
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);

    // Export dialog entry.
    let v2 = old + 2;
    type_hp(&mut h, v2);
    h.send(Msg::Menu(MenuMsg::ExportProject(0)));
    settle(&mut h);
    assert_eq!(value(&h, &target, "hp"), Value::Int(v2));
    assert!(h.app().export_dialog.is_some());
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);

    // Close tab commits before checking dirty state.
    let v3 = old + 3;
    type_hp(&mut h, v3);
    let panel_id = doc.panel_id();
    h.send(Msg::Dock(DockMsg::CloseRequested(panel_id)));
    settle(&mut h);
    assert_eq!(value(&h, &target, "hp"), Value::Int(v3));
    assert!(
        h.app().pending_close.is_some(),
        "the committed value makes the tab dirty before closing"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);
    assert!(h.app().pending_close.is_none());

    // Close project commits before asking about unsaved changes.
    let v4 = old + 4;
    type_hp(&mut h, v4);
    h.send(Msg::Menu(MenuMsg::CloseProject));
    settle(&mut h);
    assert_eq!(value(&h, &target, "hp"), Value::Int(v4));
    assert!(h.app().open.is_some());
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);
    assert!(h.app().open.is_some());

    // Exit commits before asking about unsaved changes.
    let v5 = old + 5;
    type_hp(&mut h, v5);
    h.send(Msg::Menu(MenuMsg::Exit));
    settle(&mut h);
    assert_eq!(value(&h, &target, "hp"), Value::Int(v5));
    assert!(h.app().open.is_some());
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);
    assert!(h.app().open.is_some());

    // Undo commits the typed value first, then undoes that new edit.
    let v6 = old + 6;
    type_hp(&mut h, v6);
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert_eq!(value(&h, &target, "hp"), Value::Int(v5));
    assert!(
        status_message(&mut h).starts_with("Undid: Change HP of "),
        "undo status after commit: {:?}",
        status_message(&mut h)
    );

    // Redo also commits first: the typed value is applied even when there is
    // nothing left to redo.
    let v7 = old + 7;
    type_hp(&mut h, v7);
    h.send(Msg::Menu(MenuMsg::Redo));
    settle(&mut h);
    assert_eq!(value(&h, &target, "hp"), Value::Int(v7));
}

#[test]
fn r2_edit_invalid_spin_and_grid_block_save() {
    let Some((mut h, temp, _hooks, project)) = g1_import_project("r2-edit-invalid") else {
        eprintln!("skipping r2_edit_invalid_spin_and_grid_block_save: test data is missing");
        return;
    };
    let key = npc_with_drops(&project).expect("NPC with drops");
    let doc = m47_v1_open_record(&mut h, "npcs", &key);
    let target = RecordRef::new("npcs", key.clone());
    let old_hp = value(&h, &target, "hp");

    // Invalid spin text keeps the typed text and stops Save.
    select_doc_tab(&mut h, &doc, "Combat");
    let hp = match w2_editor(&h, &doc).fields.get(&FieldPath::new("hp")) {
        Some(FieldBinding::IntSpin { widget }) => *widget,
        other => panic!("hp binding: {other:?}"),
    };
    h.focus_widget(hp);
    h.type_text("abc");
    h.press_key(InputKey::Char('s'), command_modifiers());
    settle(&mut h);
    assert_eq!(h.ui()[hp].text(), "abc");
    assert_eq!(value(&h, &target, "hp"), old_hp);
    assert!(
        status_message(&mut h).contains("Fix the highlighted"),
        "invalid spin blocks save: {:?}",
        status_message(&mut h)
    );

    // Fix it, then type an invalid grid cell: Save must commit and refuse it.
    h.focus_widget(hp);
    h.type_text("42");
    h.press_key(InputKey::Enter, Modifiers::NONE);
    settle(&mut h);
    let grid = w2_editor(&h, &doc)
        .grids
        .get(&FieldPath::new("drops[0].drops"))
        .expect("drops grid")
        .grid;
    let old_min = value(&h, &target, "drops[0].drops[0].min_amount");
    select_doc_tab(&mut h, &doc, "Drops");
    h.ui()[grid].select(Some((0, 1)));
    h.focus_widget(grid);
    h.press_key(InputKey::F(2), Modifiers::NONE);
    h.type_text("abc");
    let before = tree_contents(&temp.path.join("project"));
    h.press_key(InputKey::Char('s'), command_modifiers());
    settle(&mut h);
    assert_eq!(
        value(&h, &target, "drops[0].drops[0].min_amount"),
        old_min,
        "invalid grid text is not stored"
    );
    assert_eq!(h.ui()[grid].cell(0, 1), "abc");
    assert!(
        status_message(&mut h).contains("Fix the highlighted"),
        "invalid cell blocks save: {:?}",
        status_message(&mut h)
    );
    assert_eq!(
        tree_contents(&temp.path.join("project")),
        before,
        "nothing is written while the cell is invalid"
    );
}

#[test]
fn r2_edit_delete_in_grid_cell_edits_text_not_rows() {
    let Some((mut h, _temp, _hooks, key, doc, _hp, grid)) = npc_bundle("r2-edit-cell-keys") else {
        eprintln!("skipping r2_edit_delete_in_grid_cell_edits_text_not_rows: data missing");
        return;
    };
    select_doc_tab(&mut h, &doc, "Drops");
    let rows_before = h.ui()[grid].rows();
    assert!(rows_before >= 1);
    h.ui()[grid].select(Some((0, 1)));
    h.focus_widget(grid);
    h.press_key(InputKey::F(2), Modifiers::NONE);
    h.type_text("12");
    h.press_key(InputKey::Home, Modifiers::NONE);
    h.press_key(InputKey::Delete, Modifiers::NONE);
    settle(&mut h);
    assert_eq!(
        h.ui()[grid].rows(),
        rows_before,
        "Delete inside a cell editor keeps the row"
    );
    assert_eq!(h.ui()[grid].editing(), Some((0, 1)));
    h.press_key(InputKey::Enter, Modifiers::NONE);
    settle(&mut h);
    assert_eq!(
        h.ui()[grid].cell(0, 1),
        "2",
        "Delete removed the character after the caret"
    );
    let target = RecordRef::new("npcs", key);
    assert_eq!(
        value(&h, &target, "drops[0].drops[0].min_amount"),
        Value::Int(2)
    );
}

#[test]
fn r2_edit_one_undo_order_and_status_names_action() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r2-edit-undo-order") else {
        eprintln!("skipping r2_edit_one_undo_order_and_status_names_action: data missing");
        return;
    };
    let key = npc_with_drops(&project).expect("NPC with drops");
    let doc = m47_v1_open_record(&mut h, "npcs", &key);
    select_doc_tab(&mut h, &doc, "Combat");
    let target = RecordRef::new("npcs", key.clone());
    let old_hp = match value(&h, &target, "hp") {
        Value::Int(number) => number,
        other => panic!("hp is an int: {other:?}"),
    };
    let v1 = old_hp + 10;
    let v3 = old_hp + 50;
    h.send(Msg::Editor(EditorMsg::Int {
        doc: doc.clone(),
        path: FieldPath::new("hp"),
        value: v1,
    }));
    settle(&mut h);
    let npc_name = display::record_name(
        h.app().open.as_ref().unwrap().project.as_ref(),
        "npcs",
        &key,
    );
    let hp_path = FieldPath::new("hp");

    // Record each NPC's HP before the bulk edit so we can prove one undo
    // restores the whole batch.
    let before_bulk: Vec<(Key, Option<Value>)> = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .tables
        .get("npcs")
        .unwrap()
        .iter()
        .map(|(key, record)| (key.clone(), record.get("hp").cloned()))
        .collect();
    bulk_set_int(&mut h, "npcs", "hp", v3);
    assert_eq!(value(&h, &target, "hp"), Value::Int(v3));
    let other_changed = before_bulk.iter().find_map(|(candidate, old)| {
        if *candidate == key {
            return None;
        }
        let now = h
            .app()
            .open
            .as_ref()
            .unwrap()
            .project
            .tables
            .get("npcs")
            .and_then(|records| records.get(candidate))
            .and_then(|record| record.get("hp"))
            .cloned();
        (now == Some(Value::Int(v3)) && old != &Some(Value::Int(v3)))
            .then(|| (candidate.clone(), old.clone()))
    });

    let hp = match w2_editor(&h, &doc).fields.get(&hp_path) {
        Some(FieldBinding::IntSpin { widget }) => *widget,
        other => panic!("hp binding: {other:?}"),
    };
    h.focus_widget(hp);
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert_eq!(
        value(&h, &target, "hp"),
        Value::Int(v1),
        "first Undo reverts the newer bulk edit, not the older tab edit"
    );
    if let Some((other_key, old)) = &other_changed {
        let restored = h
            .app()
            .open
            .as_ref()
            .unwrap()
            .project
            .tables
            .get("npcs")
            .and_then(|records| records.get(other_key))
            .and_then(|record| record.get("hp"))
            .cloned();
        assert_eq!(restored, *old, "one undo reverts the whole bulk edit");
    }
    assert!(
        status_message(&mut h).starts_with("Undid: "),
        "status says what was undone: {:?}",
        status_message(&mut h)
    );

    h.focus_widget(hp);
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert_eq!(value(&h, &target, "hp"), Value::Int(old_hp));
    assert_eq!(
        status_message(&mut h),
        format!("Undid: Change HP of {npc_name}"),
        "status uses display names and the field label"
    );

    h.focus_widget(hp);
    h.send(Msg::Menu(MenuMsg::Redo));
    settle(&mut h);
    assert_eq!(value(&h, &target, "hp"), Value::Int(v1));
    assert!(
        status_message(&mut h).starts_with("Redid: "),
        "status says what was redone: {:?}",
        status_message(&mut h)
    );
    h.focus_widget(hp);
    h.send(Msg::Menu(MenuMsg::Redo));
    settle(&mut h);
    assert_eq!(value(&h, &target, "hp"), Value::Int(v3));
    if let Some((other_key, _)) = &other_changed {
        let restored = h
            .app()
            .open
            .as_ref()
            .unwrap()
            .project
            .tables
            .get("npcs")
            .and_then(|records| records.get(other_key))
            .and_then(|record| record.get("hp"))
            .cloned();
        assert_eq!(
            restored,
            Some(Value::Int(v3)),
            "redo restores the bulk edit"
        );
    }
}

#[test]
fn r2_edit_undo_never_writes_over_a_newer_field_edit() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r2-edit-guard") else {
        eprintln!("skipping r2_edit_undo_never_writes_over_a_newer_field_edit: data missing");
        return;
    };
    let first = npc_with_drops(&project).expect("NPC A with drops");
    let old_a = match value(&h, &RecordRef::new("npcs", first.clone()), "hp") {
        Value::Int(number) => number,
        other => panic!("hp: {other:?}"),
    };
    let v3 = old_a + 50;
    let v4 = old_a + 80;
    bulk_set_int(&mut h, "npcs", "hp", v3);
    let second = m47_v1_sorted_keys(&project, "npcs")
        .into_iter()
        .find(|key| {
            key != &first
                && h.app()
                    .open
                    .as_ref()
                    .unwrap()
                    .project
                    .tables
                    .get("npcs")
                    .and_then(|records| records.get(key))
                    .and_then(|record| record.get("hp"))
                    == Some(&Value::Int(v3))
        })
        .expect("another NPC changed by the bulk edit");

    let doc_a = m47_v1_open_record(&mut h, "npcs", &first);
    select_doc_tab(&mut h, &doc_a, "Combat");
    h.send(Msg::Editor(EditorMsg::Int {
        doc: doc_a.clone(),
        path: FieldPath::new("hp"),
        value: v4,
    }));
    settle(&mut h);
    assert_eq!(
        value(&h, &RecordRef::new("npcs", first.clone()), "hp"),
        Value::Int(v4)
    );

    let doc_b = m47_v1_open_record(&mut h, "npcs", &second);
    settle(&mut h);
    let name_b = match w2_editor(&h, &doc_b).fields.get(&FieldPath::new("name")) {
        Some(FieldBinding::Str { widget }) => *widget,
        other => panic!("name binding: {other:?}"),
    };
    h.focus_widget(name_b);
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert_eq!(
        value(&h, &RecordRef::new("npcs", first), "hp"),
        Value::Int(v4),
        "undoing the older bulk edit must not overwrite a newer edit of the same field"
    );
}

#[test]
fn r2_edit_schema_tab_undo_only_its_own_schema_commands() {
    let Some((mut h, _temp, _hooks, _project)) = g1_import_project("r2-edit-schema-undo") else {
        eprintln!("skipping r2_edit_schema_tab_undo_only_its_own_schema_commands: data missing");
        return;
    };
    let schema_doc = DocKey::Schema("items".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(schema_doc.clone())));
    settle(&mut h);
    let row = {
        let state = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == schema_doc)
            .and_then(|document| document.schema_doc.as_ref())
            .expect("schema doc");
        state
            .field_rows
            .iter()
            .position(|meta| meta.path.to_string() == "name")
            .expect("name field row")
    };
    h.send(Msg::Schema(SchemaMsg::SelectField {
        doc: schema_doc.clone(),
        row,
    }));
    settle(&mut h);
    h.send(Msg::Schema(SchemaMsg::FieldCell {
        doc: schema_doc.clone(),
        row,
        col: crate::schema_doc::FIELD_COL_LABEL,
        text: "Item Name".to_owned(),
    }));
    settle(&mut h);
    assert_eq!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .schema("items")
            .unwrap()
            .field("name")
            .and_then(|field| field.hints.label.clone()),
        Some("Item Name".to_owned())
    );

    // A newer project command on another table must not be the one a Schema-tab
    // Ctrl+Z reverses.
    bulk_set_int(&mut h, "classes", "str", 4321);
    let classes_after_bulk = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .tables
        .get("classes")
        .map(|records| {
            records
                .values()
                .filter(|record| record.get("str") == Some(&Value::Int(4321)))
                .count()
        })
        .unwrap_or(0);
    assert!(classes_after_bulk > 0, "bulk classes edit applied");

    h.send(Msg::Document(DocumentMsg::Activate(schema_doc.clone())));
    settle(&mut h);
    let grid = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == schema_doc)
        .and_then(|document| document.schema_doc.as_ref())
        .unwrap()
        .fields_grid;
    h.focus_widget(grid);
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    {
        let project = &h.app().open.as_ref().unwrap().project;
        let label = project
            .schema("items")
            .unwrap()
            .field("name")
            .and_then(|field| field.hints.label.clone());
        assert_ne!(
            label,
            Some("Item Name".to_owned()),
            "Ctrl+Z on the Schema tab reverted its own schema edit"
        );
        let still_bulk = project
            .tables
            .get("classes")
            .map(|records| {
                records
                    .values()
                    .filter(|record| record.get("str") == Some(&Value::Int(4321)))
                    .count()
            })
            .unwrap_or(0);
        assert_eq!(
            still_bulk, classes_after_bulk,
            "the unrelated bulk edit stays applied"
        );
    }
    assert!(
        status_message(&mut h).starts_with("Undid: "),
        "schema undo names the action: {:?}",
        status_message(&mut h)
    );
}

#[test]
fn r2_edit_undo_history_resets_on_close_open_and_switch() {
    let Some((mut h, _temp, _hooks, _project)) = g1_import_project("r2-edit-reset-undo") else {
        eprintln!("skipping r2_edit_undo_history_resets_on_close_open_and_switch: data missing");
        return;
    };
    let project_a = h.app().open.as_ref().unwrap().path.clone();
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::New,
        node_key: "table:items".to_owned(),
    }));
    settle(&mut h);
    assert!(
        h.app().project_undo.can_undo(),
        "new item is in undo history"
    );

    h.send(Msg::Menu(MenuMsg::CloseProject));
    settle(&mut h);
    if h.app().open.is_some() {
        h.send(Msg::Document(DocumentMsg::ProjectClosePromptResult(
            ModalResult::No,
        )));
        settle(&mut h);
    }
    assert!(h.app().open.is_none(), "project closed");
    assert!(
        h.app().project_undo.is_empty(),
        "closing the project resets its undo history"
    );

    h.send(Msg::Menu(MenuMsg::OpenRecent(project_a.clone())));
    wait_project_open(&mut h, Instant::now() + Duration::from_secs(60));
    assert!(
        h.app().project_undo.is_empty(),
        "opening a project starts with empty undo history"
    );

    // Switching projects also resets the history.
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::New,
        node_key: "table:items".to_owned(),
    }));
    settle(&mut h);
    assert!(h.app().project_undo.can_undo());
    let project_b = _temp.path.join("project_b");
    fs::create_dir_all(&project_b).expect("project B dir");
    let mut other = Project::from_preset("0.3.x", "Project B").expect("preset");
    other
        .save(&NativeFs, &project_b.to_string_lossy())
        .expect("save project B");
    h.send(Msg::Menu(MenuMsg::OpenRecent(project_b.clone())));
    settle(&mut h);
    h.send(Msg::Menu(MenuMsg::SwitchPromptResult(ModalResult::No)));
    let deadline = Instant::now() + Duration::from_secs(60);
    while !h
        .app()
        .open
        .as_ref()
        .is_some_and(|open| open.project.manifest.name == "Project B")
    {
        assert!(Instant::now() < deadline, "switch to project B timed out");
        let _ = h.wait_for_message(Duration::from_millis(50));
        let _ = h.render();
    }
    settle(&mut h);
    assert!(
        h.app().project_undo.is_empty(),
        "switching projects does not carry the old undo history"
    );
}

#[test]
fn r2_edit_bulk_type_change_applies_dependent_reference_changes() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r2-edit-bulk-type") else {
        eprintln!(
            "skipping r2_edit_bulk_type_change_applies_dependent_reference_changes: data missing"
        );
        return;
    };
    let npc_key = m46_find_shop_npc(&project).expect("shop NPC with a shop link");
    let target = RecordRef::new("npcs", npc_key.clone());
    let old_behavior = value(&h, &target, "behavior_id");
    let Value::Ref(RefValue::Key(shop_key)) = &old_behavior else {
        panic!("shop NPC behavior_id is a shop reference: {old_behavior:?}");
    };
    let shop_id = project
        .lock
        .table("shops")
        .and_then(|lock| lock.id_of(shop_key))
        .expect("shop has a locked id");
    let variants: Vec<String> = project
        .schema("npcs")
        .unwrap()
        .enum_def("NpcType")
        .map(|definition| definition.values.keys().cloned().collect())
        .unwrap_or_default();
    let passive_row = variants
        .iter()
        .position(|variant| variant == "Passive")
        .expect("NpcType has Passive");
    let npc_name = display::record_name(&project, "npcs", &npc_key);

    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::BulkEdit,
        node_key: "table:npcs".to_owned(),
    }));
    settle(&mut h);
    h.send(Msg::Bulk(BulkMsg::Filter(npc_name)));
    settle(&mut h);
    let row = {
        let dialog = h.app().bulk_edit_dialog.as_ref().expect("bulk dialog");
        dialog
            .shown
            .iter()
            .position(|&index| dialog.records[index].0 == npc_key)
            .expect("shop NPC shown by filter")
    };
    h.send(Msg::Bulk(BulkMsg::ToggleRow { row, checked: true }));
    settle(&mut h);
    h.send(Msg::Bulk(BulkMsg::Enum {
        path: FieldPath::new("type"),
        row: Some(passive_row),
    }));
    settle(&mut h);
    h.send(Msg::Bulk(BulkMsg::Apply));
    settle(&mut h);

    assert_eq!(
        value(&h, &target, "type"),
        Value::Enum("Passive".to_owned())
    );
    assert_eq!(
        value(&h, &target, "behavior_id"),
        Value::Int(i64::from(shop_id)),
        "bulk type change converts the polymorphic reference like the editor does"
    );
    let command = h
        .app()
        .project_undo
        .undo_command()
        .cloned()
        .expect("bulk edit is one undo step");
    match command {
        Command::Composite(commands) => assert!(
            commands
                .iter()
                .any(|command| matches!(command, Command::SetValue { path, .. } if path.as_str() == "behavior_id")),
            "dependent change is in the same undo step: {commands:?}"
        ),
        other => panic!("expected one composite undo step, got {other:?}"),
    }

    h.focus_widget(h.app().project_tree);
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert_eq!(
        value(&h, &target, "type"),
        Value::Enum("Shop".to_owned()),
        "one undo restores the type"
    );
    assert_eq!(
        value(&h, &target, "behavior_id"),
        old_behavior,
        "one undo restores the dependent reference too"
    );
}

#[test]
fn r2_edit_schema_detail_boxes_keep_typed_text_and_caret() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r2-edit-schema-boxes") else {
        eprintln!("skipping r2_edit_schema_detail_boxes_keep_typed_text_and_caret: data missing");
        return;
    };
    let schema_doc = DocKey::Schema("items".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(schema_doc.clone())));
    settle(&mut h);
    let row = {
        let state = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == schema_doc)
            .and_then(|document| document.schema_doc.as_ref())
            .expect("schema doc");
        state
            .field_rows
            .iter()
            .position(|meta| meta.path.to_string() == "name")
            .expect("name field row")
    };
    h.send(Msg::Schema(SchemaMsg::SelectField {
        doc: schema_doc.clone(),
        row,
    }));
    settle(&mut h);
    let columns_edit = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == schema_doc)
        .and_then(|document| document.schema_doc.as_ref())
        .expect("schema doc")
        .detail_edits[2];
    h.focus_widget(columns_edit);
    h.ui()[columns_edit].select_all();
    h.type_text("Alpha, ");
    settle(&mut h);
    assert_eq!(
        h.ui()[columns_edit].text(),
        "Alpha, ",
        "typing a trailing comma/space does not rewrite the focused box"
    );
    assert_eq!(
        h.ui()[columns_edit].caret(),
        "Alpha, ".chars().count(),
        "the caret stays at the end while typing"
    );

    // An invalid partial condition also stays in its focused box.
    let applies_row = project
        .schema("items")
        .unwrap()
        .fields
        .iter()
        .position(|field| field.hints.applies.is_some())
        .expect("an item field with applies");
    let row = {
        let state = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == schema_doc)
            .and_then(|document| document.schema_doc.as_ref())
            .expect("schema doc");
        state
            .field_rows
            .iter()
            .position(|meta| {
                meta.path.segments().first().map(String::as_str)
                    == project
                        .schema("items")
                        .unwrap()
                        .fields
                        .get(applies_row)
                        .map(|field| field.name.as_str())
            })
            .expect("applies field row")
    };
    h.send(Msg::Schema(SchemaMsg::SelectField {
        doc: schema_doc.clone(),
        row,
    }));
    settle(&mut h);
    let applies_edit = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == schema_doc)
        .and_then(|document| document.schema_doc.as_ref())
        .expect("schema doc")
        .detail_edits[3];
    h.focus_widget(applies_edit);
    h.ui()[applies_edit].select_all();
    h.type_text("x");
    settle(&mut h);
    assert_eq!(
        h.ui()[applies_edit].text(),
        "x",
        "an invalid condition stays in the focused box for correction"
    );
    assert_eq!(h.ui()[applies_edit].caret(), 1);
    // The message is still an error and the schema keeps the previous condition.
    assert!(
        status_message(&mut h).contains("Invalid"),
        "the invalid condition is reported: {:?}",
        status_message(&mut h)
    );
}

#[test]
fn r2_edit_paint_layers_and_palette_pass_shortcuts_and_tool_keys() {
    let Some((mut h, _temp, _hooks, _project)) = g1_import_project("r2-edit-paint-keys") else {
        eprintln!(
            "skipping r2_edit_paint_layers_and_palette_pass_shortcuts_and_tool_keys: data missing"
        );
        return;
    };
    let paint_doc = DocKey::GfxPaint {
        file: "gfx024".to_owned(),
        id: 1,
    };
    h.send(Msg::Document(DocumentMsg::Open(paint_doc.clone())));
    settle(&mut h);
    let (layers, palette) = {
        let index = doc_index(&h, &paint_doc);
        let paint = h.app().documents[index].paint.as_ref().expect("paint doc");
        (paint.layers_canvas, paint.palette_canvas)
    };

    h.focus_widget(layers);
    h.press_key(InputKey::Char('s'), command_modifiers());
    settle(&mut h);
    assert_eq!(
        status_message(&mut h),
        "Project saved",
        "Ctrl+S works from the paint layers list"
    );
    h.press_key(InputKey::Char('b'), Modifiers::NONE);
    settle(&mut h);
    assert_eq!(
        h.app().documents[doc_index(&h, &paint_doc)]
            .paint
            .as_ref()
            .unwrap()
            .tool,
        PaintTool::Brush,
        "tool letters reach the paint handler from the layers list"
    );

    // An undoable edit, then Ctrl+Z from the layers list.
    h.send(Msg::Paint(PaintMsg::Action {
        doc: paint_doc.clone(),
        action: PaintAction::ClearLayer,
    }));
    settle(&mut h);
    assert!(
        h.app().documents[doc_index(&h, &paint_doc)].undo.can_undo(),
        "clear layer is undoable"
    );
    h.focus_widget(layers);
    h.press_key(InputKey::Char('z'), command_modifiers());
    settle(&mut h);
    assert!(
        h.app().documents[doc_index(&h, &paint_doc)].undo.can_redo(),
        "Ctrl+Z from the layers list undoes the paint edit"
    );

    // Palette: tool letter, Ctrl+Z and Ctrl+S.
    h.send(Msg::Paint(PaintMsg::Action {
        doc: paint_doc.clone(),
        action: PaintAction::ClearLayer,
    }));
    settle(&mut h);
    h.focus_widget(palette);
    h.press_key(InputKey::Char('e'), Modifiers::NONE);
    settle(&mut h);
    assert_eq!(
        h.app().documents[doc_index(&h, &paint_doc)]
            .paint
            .as_ref()
            .unwrap()
            .tool,
        PaintTool::Eraser,
        "tool letters reach the paint handler from the palette"
    );
    // ClearLayer changed the tool? no; apply another edit for palette undo.
    h.send(Msg::Paint(PaintMsg::Action {
        doc: paint_doc.clone(),
        action: PaintAction::ClearLayer,
    }));
    settle(&mut h);
    let can_undo = h.app().documents[doc_index(&h, &paint_doc)].undo.can_undo();
    if can_undo {
        h.focus_widget(palette);
        h.press_key(InputKey::Char('z'), command_modifiers());
        settle(&mut h);
        assert!(
            h.app().documents[doc_index(&h, &paint_doc)].undo.can_redo(),
            "Ctrl+Z from the palette undoes the paint edit"
        );
    }
    h.focus_widget(palette);
    h.press_key(InputKey::Char('s'), command_modifiers());
    settle(&mut h);
    assert_eq!(
        status_message(&mut h),
        "Project saved",
        "Ctrl+S works from the palette"
    );

    // Ctrl+W closes the paint tab from both the layers list and palette.
    h.focus_widget(layers);
    h.press_key(InputKey::Char('w'), command_modifiers());
    settle(&mut h);
    assert!(
        !h.app().documents.iter().any(|doc| doc.key == paint_doc),
        "Ctrl+W closes the paint tab from the layers list"
    );
    h.send(Msg::Document(DocumentMsg::Open(paint_doc.clone())));
    settle(&mut h);
    let palette = h.app().documents[doc_index(&h, &paint_doc)]
        .paint
        .as_ref()
        .unwrap()
        .palette_canvas;
    h.focus_widget(palette);
    h.press_key(InputKey::Char('w'), command_modifiers());
    settle(&mut h);
    assert!(
        !h.app().documents.iter().any(|doc| doc.key == paint_doc),
        "Ctrl+W closes the paint tab from the palette"
    );
}

#[test]
fn r2_edit_sheet_frame_grid_passes_shortcuts() {
    let Some((mut h, _temp, _hooks, _project)) = g1_import_project("r2-edit-sheet-keys") else {
        eprintln!("skipping r2_edit_sheet_frame_grid_passes_shortcuts: data missing");
        return;
    };
    let sheet_doc = DocKey::GfxSheet {
        file: "gfx024".to_owned(),
        id: 1,
    };
    h.send(Msg::Document(DocumentMsg::Open(sheet_doc.clone())));
    settle(&mut h);
    let canvas = h.app().documents[doc_index(&h, &sheet_doc)]
        .sheet
        .as_ref()
        .unwrap()
        .canvas;
    h.focus_widget(canvas);
    h.press_key(InputKey::Char('w'), command_modifiers());
    settle(&mut h);
    assert!(
        !h.app().documents.iter().any(|doc| doc.key == sheet_doc),
        "Ctrl+W closes the sheet tab from the frame grid"
    );

    // Reopen, select a frame, clear it, then Ctrl+Z and Ctrl+S from the grid.
    h.send(Msg::Document(DocumentMsg::Open(sheet_doc.clone())));
    settle(&mut h);
    let canvas = h.app().documents[doc_index(&h, &sheet_doc)]
        .sheet
        .as_ref()
        .unwrap()
        .canvas;
    h.focus_widget(canvas);
    h.send(Msg::Gfx(GfxMsg::SheetKey {
        doc: sheet_doc.clone(),
        event: KeyEvent::press(InputKey::Home, Modifiers::NONE),
    }));
    settle(&mut h);
    h.send(Msg::Gfx(GfxMsg::SheetAction {
        doc: sheet_doc.clone(),
        action: GfxSheetAction::Clear,
    }));
    settle(&mut h);
    assert!(
        h.app().documents[doc_index(&h, &sheet_doc)].undo.can_undo(),
        "clearing a frame is undoable"
    );
    h.focus_widget(canvas);
    h.press_key(InputKey::Char('z'), command_modifiers());
    settle(&mut h);
    assert!(
        h.app().documents[doc_index(&h, &sheet_doc)].undo.can_redo(),
        "Ctrl+Z from the frame grid undoes the frame edit"
    );
    h.press_key(InputKey::Char('s'), command_modifiers());
    settle(&mut h);
    assert_eq!(status_message(&mut h), "Project saved");
}

fn click_button(h: &mut Harness<App>, caption: &str) -> bool {
    let Some(button) = h.find::<Button<Msg>>(caption) else {
        return false;
    };
    h.click_widget(button);
    settle(h);
    true
}

fn second_npc_with_hp(project: &Project, first: &Key) -> Key {
    let hp_field = project
        .schema("npcs")
        .and_then(|schema| schema.field("hp"))
        .expect("NPC hp field");
    m47_v1_sorted_keys(project, "npcs")
        .into_iter()
        .find(|key| {
            key != first
                && project
                    .tables
                    .get("npcs")
                    .and_then(|records| records.get(key))
                    .is_some_and(|record| record.contains_key("hp") && hp_field.applies_to(record))
        })
        .expect("a second NPC with hp")
}

fn open_npc(
    h: &mut Harness<App>,
    key: &Key,
) -> (
    DocKey,
    Handle<bevel::SpinEdit<Msg>>,
    Handle<bevel::Edit<Msg>>,
) {
    let doc = m47_v1_open_record(h, "npcs", key);
    select_doc_tab(h, &doc, "Combat");
    let editor = w2_editor(h, &doc);
    let hp = match editor.fields.get(&FieldPath::new("hp")) {
        Some(FieldBinding::IntSpin { widget }) => *widget,
        other => panic!("hp binding: {other:?}"),
    };
    let name = match editor.fields.get(&FieldPath::new("name")) {
        Some(FieldBinding::Str { widget }) => *widget,
        other => panic!("name binding: {other:?}"),
    };
    (doc, hp, name)
}

fn make_hp_invalid(h: &mut Harness<App>, _doc: &DocKey, hp: Handle<bevel::SpinEdit<Msg>>) {
    h.focus_widget(hp);
    h.type_text("abc");
    h.press_key(InputKey::Char('s'), command_modifiers());
    settle(h);
    assert_eq!(h.ui()[hp].text(), "abc", "typed invalid text is kept");
}

fn field_has_error(h: &Harness<App>, doc: &DocKey, path: &str) -> bool {
    w2_editor(h, doc)
        .field_errors
        .contains_key(&FieldPath::new(path))
}

#[test]
fn r2_edit_invalid_focused_field_undo_restores_and_other_tabs_are_ignored() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r2-edit-invalid-undo") else {
        eprintln!(
            "skipping r2_edit_invalid_focused_field_undo_restores_and_other_tabs_are_ignored: data missing"
        );
        return;
    };
    let key_a = npc_with_drops(&project).expect("NPC A with drops");
    let key_b = second_npc_with_hp(&project, &key_a);
    let target_a = RecordRef::new("npcs", key_a.clone());
    let old_hp = match value(&h, &target_a, "hp") {
        Value::Int(number) => number.to_string(),
        other => panic!("hp is an int: {other:?}"),
    };
    let (doc_a, hp_a, name_a) = open_npc(&mut h, &key_a);
    h.send(Msg::Editor(EditorMsg::Str {
        doc: doc_a.clone(),
        path: FieldPath::new("name"),
        value: "Alpha Edited".to_owned(),
        coalesce: false,
    }));
    settle(&mut h);

    // Undo with invalid text in the focused spin restores that field's last valid
    // text and stops; it does not undo the earlier valid edit.
    make_hp_invalid(&mut h, &doc_a, hp_a);
    assert!(field_has_error(&h, &doc_a, "hp"));
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert_eq!(h.ui()[hp_a].text(), old_hp, "invalid text is restored");
    assert!(!field_has_error(&h, &doc_a, "hp"));
    assert_eq!(
        value(&h, &target_a, "name"),
        Value::Str("Alpha Edited".to_owned()),
        "nothing else is undone"
    );

    // Redo does the same and stops without redoing an earlier command.
    h.send(Msg::Editor(EditorMsg::Str {
        doc: doc_a.clone(),
        path: FieldPath::new("name"),
        value: "Alpha Two".to_owned(),
        coalesce: false,
    }));
    settle(&mut h);
    h.focus_widget(name_a);
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert_eq!(
        value(&h, &target_a, "name"),
        Value::Str("Alpha Edited".to_owned())
    );
    let (_, hp_a, _name_a) = open_npc(&mut h, &key_a);
    make_hp_invalid(&mut h, &doc_a, hp_a);
    h.send(Msg::Menu(MenuMsg::Redo));
    settle(&mut h);
    assert_eq!(h.ui()[hp_a].text(), old_hp, "redo restores invalid text");
    assert_eq!(
        value(&h, &target_a, "name"),
        Value::Str("Alpha Edited".to_owned()),
        "redo stops instead of redoing the older name edit"
    );

    // Invalid text in another tab is ignored by Undo in this tab.
    let (doc_b, hp_b, _) = open_npc(&mut h, &key_b);
    make_hp_invalid(&mut h, &doc_b, hp_b);
    h.send(Msg::Document(DocumentMsg::Open(doc_a.clone())));
    settle(&mut h);
    let (_, _, name_a) = open_npc(&mut h, &key_a);
    h.focus_widget(name_a);
    h.send(Msg::Editor(EditorMsg::Str {
        doc: doc_a.clone(),
        path: FieldPath::new("name"),
        value: "Alpha Three".to_owned(),
        coalesce: false,
    }));
    settle(&mut h);
    h.focus_widget(name_a);
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert_eq!(
        value(&h, &target_a, "name"),
        Value::Str("Alpha Edited".to_owned()),
        "invalid field in another tab does not block Undo"
    );
    assert!(field_has_error(&h, &doc_b, "hp"));
}

#[test]
fn r2_edit_close_tab_prompts_for_invalid_tab_only() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r2-edit-close-invalid") else {
        eprintln!("skipping r2_edit_close_tab_prompts_for_invalid_tab_only: data missing");
        return;
    };
    let key_a = npc_with_drops(&project).expect("NPC A with drops");
    let key_b = second_npc_with_hp(&project, &key_a);
    let (doc_a, hp_a, name_a) = open_npc(&mut h, &key_a);
    make_hp_invalid(&mut h, &doc_a, hp_a);
    h.focus_widget(name_a);
    h.send(Msg::Dock(DockMsg::CloseRequested(doc_a.panel_id())));
    settle(&mut h);
    assert!(
        h.find::<Button<Msg>>("Save").is_some(),
        "an invalid field in the closing tab asks Save / Don't Save / Cancel"
    );
    assert!(h.find::<Button<Msg>>("Don't Save").is_some());
    assert!(click_button(&mut h, "Save"));
    assert!(
        h.app().documents.iter().any(|doc| doc.key == doc_a),
        "Save keeps the tab open"
    );
    assert!(h.has_focus(hp_a), "Save goes to the invalid field");
    assert_eq!(h.ui()[hp_a].text(), "abc");
    assert!(status_message(&mut h).contains("Fix the highlighted"));

    h.send(Msg::Dock(DockMsg::CloseRequested(doc_a.panel_id())));
    settle(&mut h);
    assert!(click_button(&mut h, "Don't Save"));
    assert!(
        !h.app().documents.iter().any(|doc| doc.key == doc_a),
        "Don't Save closes the invalid tab"
    );

    // A clean tab closes without prompting even when another tab is invalid.
    let (doc_b, hp_b, _) = open_npc(&mut h, &key_b);
    make_hp_invalid(&mut h, &doc_b, hp_b);
    let (doc_a, _, name_a) = open_npc(&mut h, &key_a);
    h.focus_widget(name_a);
    h.send(Msg::Dock(DockMsg::CloseRequested(doc_a.panel_id())));
    settle(&mut h);
    assert!(
        h.find::<Button<Msg>>("Save").is_none(),
        "closing a clean tab ignores invalid fields in other tabs"
    );
    assert!(!h.app().documents.iter().any(|doc| doc.key == doc_a));
    assert!(h.app().documents.iter().any(|doc| doc.key == doc_b));

    h.send(Msg::Dock(DockMsg::CloseRequested(doc_b.panel_id())));
    settle(&mut h);
    assert!(h.find::<Button<Msg>>("Save").is_some());
    assert!(click_button(&mut h, "Don't Save"));
    assert!(!h.app().documents.iter().any(|doc| doc.key == doc_b));
}

#[test]
fn r2_edit_close_project_switch_and_exit_prompt_for_invalid_fields() {
    let Some((mut h, temp, _hooks, project)) = g1_import_project("r2-edit-close-app-invalid")
    else {
        eprintln!(
            "skipping r2_edit_close_project_switch_and_exit_prompt_for_invalid_fields: data missing"
        );
        return;
    };
    let key_a = npc_with_drops(&project).expect("NPC A with drops");
    let key_b = second_npc_with_hp(&project, &key_a);
    let project_a = h.app().open.as_ref().unwrap().path.clone();

    // Close Project with an invalid focused spin in the active tab: prompt appears
    // and Don't Save closes.
    let (doc_a, hp_a, _) = open_npc(&mut h, &key_a);
    make_hp_invalid(&mut h, &doc_a, hp_a);
    h.send(Msg::Menu(MenuMsg::CloseProject));
    settle(&mut h);
    assert!(h.find::<Button<Msg>>("Save").is_some());
    assert!(h.find::<Button<Msg>>("Don't Save").is_some());
    assert!(click_button(&mut h, "Don't Save"));
    assert!(h.app().open.is_none(), "Don't Save closes the project");

    // Switch with an invalid spin in the active tab: prompt appears and Don't Save
    // switches to the other project.
    h.send(Msg::Menu(MenuMsg::OpenRecent(project_a.clone())));
    wait_project_open(&mut h, Instant::now() + Duration::from_secs(60));
    let (doc_b, hp_b, _) = open_npc(&mut h, &key_b);
    make_hp_invalid(&mut h, &doc_b, hp_b);
    let project_b = temp.path.join("project_b_invalid");
    fs::create_dir_all(&project_b).expect("project B dir");
    let mut other = Project::from_preset("0.3.x", "Project B Invalid").expect("preset");
    other
        .save(&NativeFs, &project_b.to_string_lossy())
        .expect("save project B");
    h.send(Msg::Menu(MenuMsg::OpenRecent(project_b)));
    settle(&mut h);
    assert!(h.find::<Button<Msg>>("Save").is_some());
    assert!(h.find::<Button<Msg>>("Don't Save").is_some());
    assert!(click_button(&mut h, "Don't Save"));
    let deadline = Instant::now() + Duration::from_secs(60);
    while !h
        .app()
        .open
        .as_ref()
        .is_some_and(|open| open.project.manifest.name == "Project B Invalid")
    {
        assert!(Instant::now() < deadline, "switch to project B timed out");
        let _ = h.wait_for_message(Duration::from_millis(50));
        let _ = h.render();
    }
    settle(&mut h);

    // Exit with an invalid spin in another tab: prompt appears and Don't Save works.
    h.send(Msg::Menu(MenuMsg::OpenRecent(project_a.clone())));
    wait_project_open(&mut h, Instant::now() + Duration::from_secs(60));
    let (doc_b, hp_b, _) = open_npc(&mut h, &key_b);
    make_hp_invalid(&mut h, &doc_b, hp_b);
    let (doc_a, _, name_a) = open_npc(&mut h, &key_a);
    h.focus_widget(name_a);
    h.send(Msg::Menu(MenuMsg::Exit));
    settle(&mut h);
    assert!(h.find::<Button<Msg>>("Save").is_some());
    assert!(h.find::<Button<Msg>>("Don't Save").is_some());
    assert!(click_button(&mut h, "Don't Save"));
    assert!(h.find::<Button<Msg>>("Save").is_none());
    let _ = doc_a;
}

#[test]
fn r2_edit_quest_tab_redo_replays_project_command() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r2-edit-quest-redo") else {
        eprintln!("skipping r2_edit_quest_tab_redo_replays_project_command: data missing");
        return;
    };
    let Some(old_key) = project.quests.keys().next().cloned() else {
        eprintln!(
            "skipping r2_edit_quest_tab_redo_replays_project_command: no quests in test data"
        );
        return;
    };
    let new_key = Key::new(format!("{}_redo", old_key.as_str())).expect("valid quest key");
    let doc = DocKey::Quest(old_key.clone());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    settle(&mut h);
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::RenameKey,
        node_key: format!("quest:{}", old_key.as_str()),
    }));
    settle(&mut h);
    h.send(Msg::Tree(TreeMsg::RenameKeyText(
        new_key.as_str().to_owned(),
    )));
    settle(&mut h);
    h.send(Msg::Tree(TreeMsg::RenameKeyResult(ModalResult::Ok)));
    settle(&mut h);
    assert!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .quests
            .contains_key(&new_key)
    );

    // Undo the rename from the tree, leaving it on the project redo stack.
    h.focus_widget(h.app().project_tree);
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .quests
            .contains_key(&old_key)
    );
    assert!(
        !h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .quests
            .contains_key(&new_key)
    );

    // Redo from the quest tab must replay the project rename.
    let memo = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.quest.as_ref())
        .map(|quest| quest.memo)
        .expect("quest doc open after rename undo");
    h.focus_widget(memo);
    h.send(Msg::Menu(MenuMsg::Redo));
    settle(&mut h);
    assert!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .quests
            .contains_key(&new_key),
        "Redo in a quest tab replays the undone project rename"
    );
    assert!(
        !h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .quests
            .contains_key(&old_key)
    );
}

#[test]
fn r2_edit_undo_labels_are_plain_and_match_the_menu() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r2-edit-labels") else {
        eprintln!("skipping r2_edit_undo_labels_are_plain_and_match_the_menu: data missing");
        return;
    };
    let key = npc_with_drops(&project).expect("NPC with drops");
    let doc = m47_v1_open_record(&mut h, "npcs", &key);
    select_doc_tab(&mut h, &doc, "Combat");
    let name = display::record_name(&project, "npcs", &key);
    h.send(Msg::Editor(EditorMsg::Int {
        doc: doc.clone(),
        path: FieldPath::new("hp"),
        value: 123,
    }));
    settle(&mut h);
    let hp = match w2_editor(&h, &doc).fields.get(&FieldPath::new("hp")) {
        Some(FieldBinding::IntSpin { widget }) => *widget,
        other => panic!("hp binding: {other:?}"),
    };
    h.focus_widget(hp);
    h.press_key(InputKey::Char('e'), Modifiers::ALT);
    let items = h.menu_items();
    assert!(
        items.iter().any(|(caption, enabled)| {
            caption.replace('&', "") == format!("Undo Change HP of {name}") && *enabled
        }),
        "Edit menu caption matches the status text: {items:?}"
    );
    m47_v1_close_menus(&mut h);
    h.focus_widget(hp);
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert_eq!(
        status_message(&mut h),
        format!("Undid: Change HP of {name}")
    );

    // Create map / Create quest say Create, never Duplicate.
    let Some((mut h, _temp, _hooks, _project)) = g1_import_project("r2-edit-labels-create") else {
        return;
    };
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::New,
        node_key: "table:quests".to_owned(),
    }));
    settle(&mut h);
    h.send(Msg::Tree(TreeMsg::NewQuestResult(ModalResult::Ok)));
    settle(&mut h);
    h.focus_widget(h.app().project_tree);
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert_eq!(status_message(&mut h), "Undid: Create quest New Quest");

    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::New,
        node_key: "table:maps".to_owned(),
    }));
    settle(&mut h);
    h.send(Msg::Tree(TreeMsg::NewMapResult(ModalResult::Ok)));
    settle(&mut h);
    h.focus_widget(h.app().project_tree);
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert_eq!(status_message(&mut h), "Undid: Create map New Map");

    // Bulk edit with dependent changes counts records and names the field the
    // user changed.
    let project = h.app().open.as_ref().unwrap().project.clone();
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::BulkEdit,
        node_key: "table:npcs".to_owned(),
    }));
    settle(&mut h);
    h.send(Msg::Bulk(BulkMsg::SelectAll));
    settle(&mut h);
    let passive_row = project
        .schema("npcs")
        .unwrap()
        .enum_def("NpcType")
        .map(|definition| {
            definition
                .values
                .keys()
                .position(|variant| variant == "Passive")
                .expect("NpcType Passive")
        })
        .expect("NpcType enum");
    let offset = {
        let dialog = h.app().bulk_edit_dialog.as_ref().expect("bulk dialog");
        dialog
            .fields
            .iter()
            .find(|row| row.path.as_str() == "type")
            .and_then(|row| match &row.widget {
                crate::dialogs::bulk_edit::BulkWidget::Enum { offset, .. } => Some(offset.get()),
                _ => None,
            })
            .unwrap_or(0)
    };
    h.send(Msg::Bulk(BulkMsg::Enum {
        path: FieldPath::new("type"),
        row: Some(offset + passive_row),
    }));
    settle(&mut h);
    h.send(Msg::Bulk(BulkMsg::Apply));
    settle(&mut h);
    let changed_records = match h
        .app()
        .project_undo
        .undo_command()
        .expect("bulk edit undo command")
    {
        Command::Composite(commands) => commands
            .iter()
            .filter_map(|command| match command {
                Command::SetValue { target, .. } => {
                    Some((target.table.clone(), target.key.clone()))
                }
                _ => None,
            })
            .collect::<BTreeSet<_>>()
            .len(),
        _ => panic!("bulk edit is a composite"),
    };
    h.focus_widget(h.app().project_tree);
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert_eq!(
        status_message(&mut h),
        format!("Undid: Change Type of {changed_records} NPCs")
    );

    // Graphics and client-file commands use display names, not raw files/paths.
    let sheet_doc = DocKey::GfxSheet {
        file: "gfx024".to_owned(),
        id: 1,
    };
    h.send(Msg::Document(DocumentMsg::Open(sheet_doc.clone())));
    settle(&mut h);
    let canvas = h.app().documents[doc_index(&h, &sheet_doc)]
        .sheet
        .as_ref()
        .unwrap()
        .canvas;
    h.focus_widget(canvas);
    h.send(Msg::Gfx(GfxMsg::SheetKey {
        doc: sheet_doc.clone(),
        event: KeyEvent::press(InputKey::Home, Modifiers::NONE),
    }));
    settle(&mut h);
    h.send(Msg::Gfx(GfxMsg::SheetAction {
        doc: sheet_doc.clone(),
        action: GfxSheetAction::Clear,
    }));
    settle(&mut h);
    let project = h.app().open.as_ref().unwrap().project.clone();
    let gfx_title = display::gfx_sheet_title(Some(&project), "gfx024", 1);
    h.focus_widget(canvas);
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert_eq!(
        status_message(&mut h),
        format!("Undid: Replace {gfx_title}")
    );
    assert!(!status_message(&mut h).contains("gfx024"));

    let Some((help_doc, memo, help_file)) = open_help_file(&mut h) else {
        return;
    };
    let original = h.ui()[memo].text().to_owned();
    h.send(Msg::HelpDoc(HelpDocMsg::TextChanged {
        doc: help_doc,
        text: format!("{original}Z"),
    }));
    settle(&mut h);
    let project = h.app().open.as_ref().unwrap().project.clone();
    let help_title = display::client_file_title_in(Some(&project), &help_file);
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert_eq!(status_message(&mut h), format!("Undid: Edit {help_title}"));
    assert!(!status_message(&mut h).contains("client/"));
    assert!(!status_message(&mut h).contains(".txt"));
}

#[test]
fn r2_edit_guarded_undo_that_changed_nothing_reports_it() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r2-edit-skipped-undo") else {
        eprintln!("skipping r2_edit_guarded_undo_that_changed_nothing_reports_it: data missing");
        return;
    };
    let key = npc_with_drops(&project).expect("NPC with drops");
    let target = RecordRef::new("npcs", key.clone());
    let name = display::record_name(&project, "npcs", &key);
    let old_hp = match value(&h, &target, "hp") {
        Value::Int(number) => number,
        other => panic!("hp is an int: {other:?}"),
    };

    // Project command (bulk edit) on one NPC, then a newer document edit.
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::BulkEdit,
        node_key: "table:npcs".to_owned(),
    }));
    settle(&mut h);
    h.send(Msg::Bulk(BulkMsg::Filter(name.clone())));
    settle(&mut h);
    let row = {
        let dialog = h.app().bulk_edit_dialog.as_ref().expect("bulk dialog");
        dialog
            .shown
            .iter()
            .position(|&index| dialog.records[index].0 == key)
            .expect("NPC shown by filter")
    };
    h.send(Msg::Bulk(BulkMsg::ToggleRow { row, checked: true }));
    settle(&mut h);
    h.send(Msg::Bulk(BulkMsg::IntText {
        path: FieldPath::new("hp"),
        text: (old_hp + 20).to_string(),
    }));
    settle(&mut h);
    h.send(Msg::Bulk(BulkMsg::Apply));
    settle(&mut h);

    let doc = m47_v1_open_record(&mut h, "npcs", &key);
    select_doc_tab(&mut h, &doc, "Combat");
    h.send(Msg::Editor(EditorMsg::Int {
        doc: doc.clone(),
        path: FieldPath::new("hp"),
        value: old_hp + 40,
    }));
    settle(&mut h);

    // With the tree focused Undo picks the older project command, whose value
    // was replaced by the newer document edit.
    h.focus_widget(h.app().project_tree);
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert_eq!(value(&h, &target, "hp"), Value::Int(old_hp + 40));
    assert_eq!(
        status_message(&mut h),
        format!("Nothing to undo: HP of {name} was changed again later")
    );
}

// ---------------------------------------------------------------------------
// r4-texts: typing work per key in the four text editors with the full project.
// ---------------------------------------------------------------------------

#[test]
#[ignore = "perf: typing in the four text editors with the full project open"]
fn perf_r4_typing_under_8ms_per_key_with_the_full_project() {
    let Some((mut h, _temp, _hooks, _project)) = open_review_project("r4-perf-typing", 1920, 1080)
    else {
        eprintln!("skipping perf_r4_typing_under_8ms_per_key_with_the_full_project: data missing");
        return;
    };
    let measure = |label: &str, times: Vec<f64>| {
        let max = times.iter().copied().fold(0.0, f64::max);
        let median = {
            let mut sorted = times.clone();
            sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            sorted.get(sorted.len() / 2).copied().unwrap_or(0.0)
        };
        eprintln!("perf r4 typing {label}: {times:?} median {median:.3} ms max {max:.3} ms");
        perf_budget(&format!("r4 typing {label}"), max, 8.0, true);
    };

    // Formulas: one typed character in the expression.
    h.send(Msg::Document(DocumentMsg::Open(DocKey::Formulas)));
    settle(&mut h);
    let mut times = Vec::new();
    for _ in 0..5 {
        let current = h
            .app()
            .open
            .as_ref()
            .unwrap()
            .project
            .formulas
            .get(&eostudio_core::formulas::FormulaField::Named(
                "hit_rate".into(),
            ))
            .unwrap_or("")
            .to_owned();
        let started = Instant::now();
        h.send(Msg::Formula(crate::msg::FormulaMsg::ExpressionChanged {
            doc: DocKey::Formulas,
            text: format!("{current}1"),
        }));
        times.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    measure("formulas", times);

    // Client Strings: one typed character in the detail editor.
    let strings_doc = DocKey::Text("strings/dat001.toml".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(strings_doc.clone())));
    settle(&mut h);
    h.send(Msg::Strings(crate::msg::StringsMsg::SelectLine {
        doc: strings_doc.clone(),
        row: 1,
    }));
    settle(&mut h);
    let mut times = Vec::new();
    for _ in 0..5 {
        let current = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == strings_doc)
            .and_then(|document| document.strings.as_ref())
            .map(|strings| strings.detail_editor)
            .map(|editor| h.ui()[editor].text().to_owned())
            .unwrap_or_default();
        let started = Instant::now();
        h.send(Msg::Strings(crate::msg::StringsMsg::DetailChanged {
            doc: strings_doc.clone(),
            text: format!("{current}x"),
        }));
        times.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    measure("client strings", times);

    // Help Pages: one typed character in the source editor.
    let help_doc = DocKey::Text("help/index.txt".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(help_doc.clone())));
    settle(&mut h);
    let mut times = Vec::new();
    for _ in 0..5 {
        let current = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == help_doc)
            .and_then(|document| document.help.as_ref())
            .map(|help| help.memo)
            .map(|memo| h.ui()[memo].text().to_owned())
            .unwrap_or_default();
        let started = Instant::now();
        h.send(Msg::HelpDoc(HelpDocMsg::TextChanged {
            doc: help_doc.clone(),
            text: format!("{current}x"),
        }));
        times.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    measure("help pages", times);

    // Schema Editor: one typed character in the description box.
    let schema_doc = DocKey::Schema("items".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(schema_doc.clone())));
    settle(&mut h);
    let mut times = Vec::new();
    for _ in 0..5 {
        let current = h
            .app()
            .open
            .as_ref()
            .unwrap()
            .project
            .schema("items")
            .and_then(|schema| schema.description.clone())
            .unwrap_or_default();
        let started = Instant::now();
        h.send(Msg::Schema(SchemaMsg::Description {
            doc: schema_doc.clone(),
            text: format!("{current}x"),
        }));
        times.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    measure("schema fields", times);

    // Schema Editor: one typed character in a field hint box.
    h.send(Msg::Schema(SchemaMsg::SelectField {
        doc: schema_doc.clone(),
        row: 0,
    }));
    settle(&mut h);
    let mut times = Vec::new();
    for _ in 0..5 {
        let current = h
            .app()
            .open
            .as_ref()
            .unwrap()
            .project
            .schema("items")
            .and_then(|schema| schema.field("name"))
            .and_then(|field| field.hints.help.clone())
            .unwrap_or_default();
        let started = Instant::now();
        h.send(Msg::Schema(SchemaMsg::FieldDetail {
            doc: schema_doc.clone(),
            key: crate::msg::SchemaDetailKey::Help,
            text: format!("{current}x"),
        }));
        times.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    measure("schema hints", times);
}
