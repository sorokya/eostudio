//! Multi-record bulk editor regression tests (S13, content-tools P8).

use super::harness::*;

use crate::dialogs::bulk_edit::BulkWidget;
use crate::display;
use crate::msg::BulkMsg;
use bevel::{Edit, Label};

fn settle(h: &mut Harness<App>) {
    h.paint();
    h.paint();
}

fn open_project(
    label: &str,
    width: i32,
    height: i32,
) -> Option<(Harness<App>, TempDir, TestHooks)> {
    let server = eostudio_testdata::server()?;
    let client_dir = eostudio_testdata::client()?;
    let temp = TempDir::new(label);
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config");
    import_test_project_with_client(&server, &client_dir, &project_dir);
    let hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(width as u32, height as u32).expect("a GPU adapter");
    let deadline = Instant::now() + Duration::from_secs(60);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "project load timed out");
        let _ = h.wait_for_message(Duration::from_millis(100));
    }
    let form = h.app().form;
    {
        let __r = h.ui().form_rect(form).unwrap_or_default();
        h.ui().set_form_bounds(form, __r.x, __r.y, width, height)
    };
    settle(&mut h);
    Some((h, temp, hooks))
}

fn open_bulk(h: &mut Harness<App>, table: &str) {
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::BulkEdit,
        node_key: format!("table:{table}"),
    }));
    settle(h);
    assert!(
        h.app().bulk_edit_dialog.is_some(),
        "bulk editor opens for {table}"
    );
}

fn int_field_handles(
    h: &mut Harness<App>,
    name: &str,
) -> (Handle<Edit<Msg>>, Handle<Label>, Handle<Label>, String) {
    let dialog = h.app().bulk_edit_dialog.as_ref().expect("bulk dialog open");
    let row = dialog
        .fields
        .iter()
        .find(|row| row.path.as_str() == name)
        .unwrap_or_else(|| panic!("bulk field {name} exists"));
    let BulkWidget::Int { edit } = &row.widget else {
        panic!("bulk field {name} uses an int edit: {:?}", row.widget);
    };
    let (edit, state, error, label) = (*edit, row.state, row.error, row.label);
    (edit, state, error, h.ui()[label].caption().to_owned())
}

fn str_field_handles(
    h: &mut Harness<App>,
    name: &str,
) -> (Handle<Edit<Msg>>, Handle<Label>, Handle<Label>, String) {
    let dialog = h.app().bulk_edit_dialog.as_ref().expect("bulk dialog open");
    let row = dialog
        .fields
        .iter()
        .find(|row| row.path.as_str() == name)
        .unwrap_or_else(|| panic!("bulk field {name} exists"));
    let BulkWidget::Str { edit } = &row.widget else {
        panic!("bulk field {name} uses a string edit: {:?}", row.widget);
    };
    let (edit, state, error, label) = (*edit, row.state, row.error, row.label);
    (edit, state, error, h.ui()[label].caption().to_owned())
}

fn select_record_by_keyboard(h: &mut Harness<App>, key: &Key) {
    let (filter, list, query) = {
        let dialog = h.app().bulk_edit_dialog.as_ref().expect("dialog");
        let query = dialog
            .records
            .iter()
            .find(|(record_key, _)| record_key == key)
            .map(|(_, name)| name.clone())
            .expect("record in dialog");
        (dialog.filter, dialog.list, query)
    };
    h.focus_widget(filter);
    h.ui()[filter].select_all();
    if query.is_empty() {
        h.press_key(InputKey::Backspace, Modifiers::NONE);
    } else {
        h.type_text(&query);
    }
    h.paint();
    let target_row = {
        let dialog = h.app().bulk_edit_dialog.as_ref().expect("dialog");
        let record_index = dialog
            .records
            .iter()
            .position(|(record_key, _)| record_key == key)
            .expect("record index");
        dialog
            .shown
            .iter()
            .position(|&shown| shown == record_index)
            .expect("filtered record is shown")
    };
    h.press_key(InputKey::Tab, Modifiers::NONE);
    h.paint();
    assert!(h.has_focus(list), "Tab reaches the record check list");
    h.press_key(InputKey::Home, Modifiers::NONE);
    for _ in 0..target_row {
        h.press_key(InputKey::Down, Modifiers::NONE);
    }
    h.press_key(InputKey::Space, Modifiers::NONE);
    h.paint();
    let dialog = h.app().bulk_edit_dialog.as_ref().expect("dialog");
    let index = dialog
        .records
        .iter()
        .position(|(record_key, _)| record_key == key)
        .expect("record index");
    assert!(
        dialog.selected.contains(&index),
        "Space checks the filtered record"
    );
}

#[test]
fn bulk_edit_selection_mixed_values_validation_apply_undo_redo() {
    let Some((mut h, _temp, _hooks)) = open_project("bulk-edit-core", 1024, 768) else {
        eprintln!(
            "skipping bulk_edit_selection_mixed_values_validation_apply_undo_redo: test data is missing"
        );
        return;
    };
    let project = h.app().open.as_ref().unwrap().project.clone();
    let classes = project.tables.get("classes").expect("classes table");
    let keys = m47_v1_sorted_keys(&project, "classes");
    let mut pair: Option<(Key, Key)> = None;
    for (i, first) in keys.iter().enumerate() {
        for second in keys.iter().skip(i + 1) {
            let a = classes
                .get(first)
                .and_then(|record| record.get("str"))
                .cloned();
            let b = classes
                .get(second)
                .and_then(|record| record.get("str"))
                .cloned();
            if a != b {
                pair = Some((first.clone(), second.clone()));
                break;
            }
        }
        if pair.is_some() {
            break;
        }
    }
    let (key1, key2) = pair.expect("two classes with different STR");
    let old1 = classes[&key1].get("str").cloned().expect("str");
    let old2 = classes[&key2].get("str").cloned().expect("str");
    let name1 = classes[&key1].get("name").cloned().expect("name");
    let name2 = classes[&key2].get("name").cloned().expect("name");
    assert_ne!(name1, name2, "picked classes have different names");

    // Keep a record document open so its editor must refresh after the batch.
    let doc = m47_v1_open_record(&mut h, "classes", &key1);
    settle(&mut h);
    open_bulk(&mut h, "classes");
    {
        let (form, filter) = {
            let dialog = h.app().bulk_edit_dialog.as_ref().expect("dialog");
            (dialog.form, dialog.filter)
        };
        assert_eq!(h.ui().form_caption(form), Some("Edit Multiple Classes"));
        assert!(
            h.has_focus(filter),
            "the record filter takes the initial focus"
        );
    }

    // Keyboard selection: type a name in the filter, Tab to the check list,
    // Home/arrows to the row and Space to check it.
    select_record_by_keyboard(&mut h, &key1);
    select_record_by_keyboard(&mut h, &key2);
    {
        let (count_label, selected_count) = {
            let dialog = h.app().bulk_edit_dialog.as_ref().expect("dialog");
            assert_eq!(dialog.selected.len(), 2);
            assert!(
                dialog.selected.contains(
                    &dialog
                        .records
                        .iter()
                        .position(|(key, _)| key == &key1)
                        .unwrap()
                )
            );
            assert!(
                dialog.selected.contains(
                    &dialog
                        .records
                        .iter()
                        .position(|(key, _)| key == &key2)
                        .unwrap()
                )
            );
            (dialog.count_label, dialog.selected.len())
        };
        assert_eq!(selected_count, 2);
        assert_eq!(
            h.ui()[count_label].caption(),
            "2 of 8 selected",
            "selection count summarizes chosen records"
        );
    }

    // Mixed-value indication is shown for both labels and controls.
    let (str_edit, str_state, str_error, str_label) = int_field_handles(&mut h, "str");
    assert_eq!(str_label, "STR:");
    assert_eq!(
        h.ui()[str_state].caption(),
        "(multiple values)",
        "differing values show a mixed marker"
    );
    assert_eq!(
        h.ui()[str_edit].placeholder(),
        "(multiple values)",
        "the edit shows a mixed placeholder distinct from an empty value"
    );
    assert_eq!(h.ui()[str_edit].text(), "");
    let (name_edit, name_state, _, name_label) = str_field_handles(&mut h, "name");
    assert_eq!(name_label, "Name:");
    assert_eq!(h.ui()[name_state].caption(), "(multiple values)");
    assert_eq!(h.ui()[name_edit].text(), "");
    assert_eq!(h.ui()[name_edit].placeholder(), "(multiple values)");

    // Invalid input stays visible with a plain inline error and blocks Apply.
    let (ok, message_label) = {
        let dialog = h.app().bulk_edit_dialog.as_ref().expect("dialog");
        (dialog.ok_button, dialog.message)
    };
    h.focus_widget(str_edit);
    h.ui()[str_edit].select_all();
    h.type_text("abc");
    settle(&mut h);
    assert_eq!(h.ui()[str_edit].text(), "abc");
    assert!(
        h.ui()[str_error].is_visible(),
        "invalid input shows an inline error"
    );
    assert!(
        h.ui()[str_error].caption().contains("not a whole number"),
        "plain validation message: {}",
        h.ui()[str_error].caption()
    );
    assert!(!h.ui()[ok].is_enabled(), "Apply is disabled while invalid");
    assert!(
        h.ui()[message_label]
            .caption()
            .contains("Fix the highlighted field")
    );

    // Out-of-range input is refused the same way.
    h.ui()[str_edit].select_all();
    h.type_text("999999");
    settle(&mut h);
    assert!(h.ui()[str_error].is_visible());
    assert!(
        h.ui()[str_error]
            .caption()
            .contains("outside the encoding capacity"),
        "out-of-range message: {}",
        h.ui()[str_error].caption()
    );
    assert!(!h.ui()[ok].is_enabled());

    // A valid edit enables Apply; untouched mixed fields are not written back.
    h.ui()[str_edit].select_all();
    h.type_text("1234");
    settle(&mut h);
    assert!(!h.ui()[str_error].is_visible());
    assert!(h.ui()[ok].is_enabled());
    assert!(
        h.ui()[message_label]
            .caption()
            .contains("Apply 1 field across 2 records in one undo step"),
        "summary: {}",
        h.ui()[message_label].caption()
    );
    // Touching a field whose value already matches the selection adds no
    // write-back for that field.
    let uniform_field = {
        let dialog = h.app().bulk_edit_dialog.as_ref().expect("dialog");
        dialog
            .fields
            .iter()
            .find(|row| {
                let values: Vec<Option<Value>> = [&key1, &key2]
                    .iter()
                    .map(|key| {
                        classes
                            .get(*key)
                            .and_then(|record| record.get(&row.field.name))
                            .cloned()
                    })
                    .collect();
                values[0].is_some()
                    && values[0] == values[1]
                    && matches!(
                        (&row.widget, values[0].as_ref()),
                        (BulkWidget::Int { .. }, Some(Value::Int(_)))
                    )
            })
            .map(|row| {
                let value = classes
                    .get(&key1)
                    .and_then(|record| record.get(&row.field.name))
                    .cloned()
                    .unwrap();
                let Value::Int(number) = value else {
                    unreachable!()
                };
                row.path.as_str().to_owned() + "=" + &number.to_string()
            })
    };
    if let Some(spec) = uniform_field {
        let (name, number) = spec.split_once('=').expect("spec");
        h.send(Msg::Bulk(BulkMsg::IntText {
            path: FieldPath::new(name),
            text: number.to_owned(),
        }));
        settle(&mut h);
        let message_label = h.app().bulk_edit_dialog.as_ref().expect("dialog").message;
        assert!(
            h.ui()[message_label]
                .caption()
                .contains("Apply 1 field across 2 records in one undo step"),
            "unchanged touched field is not counted: {}",
            h.ui()[message_label].caption()
        );
    }

    // Enter in the field applies through the default button.
    h.focus_widget(str_edit);
    h.press_key(InputKey::Enter, Modifiers::NONE);
    settle(&mut h);
    assert!(
        h.app().bulk_edit_dialog.is_none(),
        "Enter applies and closes"
    );
    {
        let open = h.app().open.as_ref().expect("project");
        let records = open.project.tables.get("classes").expect("classes");
        assert_eq!(records[&key1].get("str"), Some(&Value::Int(1234)));
        assert_eq!(records[&key2].get("str"), Some(&Value::Int(1234)));
        assert_eq!(
            records[&key1].get("name"),
            Some(&name1),
            "mixed name field untouched"
        );
        assert_eq!(
            records[&key2].get("name"),
            Some(&name2),
            "mixed name field untouched"
        );
    }
    // One composite undo step with only the two changed field values.
    {
        let command = h
            .app()
            .project_undo
            .undo_command()
            .expect("bulk edit pushed one project undo step");
        match command {
            Command::Composite(commands) => {
                assert_eq!(
                    commands.len(),
                    2,
                    "only changed values are written: {commands:?}"
                );
                assert!(
                    commands.iter().all(|command| matches!(
                        command,
                        Command::SetValue { path, .. } if path.as_str() == "str"
                    )),
                    "unchanged fields excluded: {commands:?}"
                );
            }
            other => panic!("expected one composite bulk undo step, got {other:?}"),
        }
    }
    // The open record editor refreshed to the new value.
    let spin = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .and_then(|editor| editor.fields.get(&FieldPath::new("str")))
        .and_then(|binding| match binding {
            FieldBinding::IntSpin { widget } => Some(*widget),
            _ => None,
        })
        .expect("class STR spin");
    assert_eq!(h.ui()[spin].value(), 1234);

    // Focus inside the open record document and undo: it falls back to the
    // project-wide bulk step, restoring both records and the open editor.
    let focus_target = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .and_then(|editor| match editor.fields.get(&FieldPath::new("name")) {
            Some(FieldBinding::Str { widget }) => Some(*widget),
            _ => None,
        })
        .expect("class name edit");
    h.focus_widget(focus_target);
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    {
        let open = h.app().open.as_ref().expect("project");
        let records = open.project.tables.get("classes").expect("classes");
        assert_eq!(records[&key1].get("str"), Some(&old1));
        assert_eq!(records[&key2].get("str"), Some(&old2));
    }
    let spin = class_str_spin(&h, &doc);
    assert_eq!(h.ui()[spin].value(), old1_number(&old1));
    h.send(Msg::Menu(MenuMsg::Redo));
    settle(&mut h);
    {
        let open = h.app().open.as_ref().expect("project");
        let records = open.project.tables.get("classes").expect("classes");
        assert_eq!(records[&key1].get("str"), Some(&Value::Int(1234)));
        assert_eq!(records[&key2].get("str"), Some(&Value::Int(1234)));
    }
    let spin = class_str_spin(&h, &doc);
    assert_eq!(h.ui()[spin].value(), 1234);
}

fn class_str_spin(h: &Harness<App>, doc: &DocKey) -> Handle<bevel::SpinEdit<Msg>> {
    h.app()
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .and_then(|editor| editor.fields.get(&FieldPath::new("str")))
        .and_then(|binding| match binding {
            FieldBinding::IntSpin { widget } => Some(*widget),
            _ => None,
        })
        .expect("class STR spin")
}

fn old1_number(value: &Value) -> i32 {
    match value {
        Value::Int(number) => *number as i32,
        other => panic!("expected int, got {other:?}"),
    }
}

#[test]
fn bulk_edit_text_enum_reference_and_cancel() {
    let Some((mut h, _temp, _hooks)) = open_project("bulk-edit-types", 1024, 768) else {
        eprintln!("skipping bulk_edit_text_enum_reference_and_cancel: test data is missing");
        return;
    };
    let project = h.app().open.as_ref().unwrap().project.clone();
    let items = project.tables.get("items").expect("items");
    let keys = m47_v1_sorted_keys(&project, "items");
    let key1 = keys[0].clone();
    let key2 = keys[1].clone();
    let class_key = m47_v1_sorted_keys(&project, "classes")
        .into_iter()
        .next()
        .expect("class");
    let class_name = display::record_name(&project, "classes", &class_key);

    open_bulk(&mut h, "items");
    h.send(Msg::Bulk(BulkMsg::Filter("".to_owned())));
    settle(&mut h);
    h.send(Msg::Bulk(BulkMsg::SelectAll));
    settle(&mut h);
    {
        let dialog = h.app().bulk_edit_dialog.as_ref().expect("dialog");
        assert_eq!(dialog.selected.len(), items.len());
    }
    // Limit the selection to two known records using the filter and row toggles.
    h.send(Msg::Bulk(BulkMsg::ClearSelection));
    h.send(Msg::Bulk(BulkMsg::Filter(display::record_name(
        &project, "items", &key1,
    ))));
    settle(&mut h);
    let row1 = {
        let dialog = h.app().bulk_edit_dialog.as_ref().expect("dialog");
        let index = dialog
            .records
            .iter()
            .position(|(key, _)| key == &key1)
            .unwrap();
        dialog
            .shown
            .iter()
            .position(|&shown| shown == index)
            .unwrap()
    };
    h.send(Msg::Bulk(BulkMsg::ToggleRow {
        row: row1,
        checked: true,
    }));
    h.send(Msg::Bulk(BulkMsg::Filter(display::record_name(
        &project, "items", &key2,
    ))));
    settle(&mut h);
    let row2 = {
        let dialog = h.app().bulk_edit_dialog.as_ref().expect("dialog");
        let index = dialog
            .records
            .iter()
            .position(|(key, _)| key == &key2)
            .unwrap();
        dialog
            .shown
            .iter()
            .position(|&shown| shown == index)
            .unwrap()
    };
    h.send(Msg::Bulk(BulkMsg::ToggleRow {
        row: row2,
        checked: true,
    }));
    settle(&mut h);
    {
        let dialog = h.app().bulk_edit_dialog.as_ref().expect("dialog");
        assert_eq!(dialog.selected.len(), 2);
    }

    // String field: mixed placeholder, then set the same name on both records.
    let (name_edit, name_state, _, _) = str_field_handles(&mut h, "name");
    assert_eq!(h.ui()[name_state].caption(), "(multiple values)");
    h.focus_widget(name_edit);
    h.ui()[name_edit].select_all();
    h.type_text("Bulk Item");
    settle(&mut h);
    assert_eq!(h.ui()[name_edit].text(), "Bulk Item");

    // Enum field: mixed state shows the placeholder item, then pick a variant.
    let (enum_combo, enum_state, enum_variants) = {
        let dialog = h.app().bulk_edit_dialog.as_ref().expect("dialog");
        let field = dialog
            .fields
            .iter()
            .find(|row| row.path.as_str() == "special")
            .expect("special field");
        let BulkWidget::Enum {
            combo,
            variants,
            offset,
            ..
        } = &field.widget
        else {
            panic!("special is an enum");
        };
        (*combo, field.state, (variants.clone(), offset.get()))
    };
    let some_item_special = items[&key1].get("special").cloned();
    let other_special = items[&key2].get("special").cloned();
    if some_item_special != other_special {
        assert_eq!(h.ui()[enum_state].caption(), "(multiple values)");
        assert_eq!(h.ui()[enum_combo].selected(), Some(0));
        assert_eq!(
            h.ui()[enum_combo].text(),
            "(multiple values)",
            "enum combo shows the mixed placeholder"
        );
    }
    let variant = "Rare";
    let variant_index = enum_variants
        .0
        .iter()
        .position(|candidate| candidate == variant)
        .expect("Rare variant");
    h.send(Msg::Bulk(BulkMsg::Enum {
        path: FieldPath::new("special"),
        row: Some(variant_index + enum_variants.1),
    }));
    settle(&mut h);
    assert_eq!(
        h.ui()[enum_combo].text(),
        "Rare",
        "chosen enum value is shown"
    );

    // Reference field: Choose opens the searchable picker, Enter picks a class.
    let (_ref_button, ref_value) = {
        let dialog = h.app().bulk_edit_dialog.as_ref().expect("dialog");
        let field = dialog
            .fields
            .iter()
            .find(|row| row.path.as_str() == "class_requirement")
            .expect("class_requirement field");
        let BulkWidget::Ref { value, button, .. } = &field.widget else {
            panic!("class_requirement is a reference field");
        };
        (*button, *value)
    };
    h.send(Msg::Bulk(BulkMsg::OpenRef {
        path: FieldPath::new("class_requirement"),
    }));
    settle(&mut h);
    let pick = h.app().bulk_edit_dialog.as_ref().unwrap().ref_pick;
    assert!(h.ui()[pick].is_open(), "reference picker opens");
    h.type_text(class_name.split_whitespace().next().unwrap_or(&class_name));
    h.paint();
    h.press_key(InputKey::Enter, Modifiers::NONE);
    settle(&mut h);
    let (message_label, ok) = {
        let dialog = h.app().bulk_edit_dialog.as_ref().expect("dialog");
        (dialog.message, dialog.ok_button)
    };
    assert_eq!(h.ui()[ref_value].caption(), class_name);
    assert!(
        h.ui()[message_label]
            .caption()
            .contains("Apply 3 fields across 2 records"),
        "summary counts touched fields: {}",
        h.ui()[message_label].caption()
    );
    h.focus_widget(ok);
    h.press_key(InputKey::Space, Modifiers::NONE);
    settle(&mut h);
    assert!(h.app().bulk_edit_dialog.is_none(), "Space activates Apply");
    {
        let open = h.app().open.as_ref().expect("project");
        let items = open.project.tables.get("items").expect("items");
        for key in [&key1, &key2] {
            assert_eq!(
                items[key].get("name"),
                Some(&Value::Str("Bulk Item".to_owned()))
            );
            assert_eq!(
                items[key].get("special"),
                Some(&Value::Enum("Rare".to_owned()))
            );
            assert_eq!(
                items[key].get("class_requirement"),
                Some(&Value::Ref(RefValue::Key(class_key.clone())))
            );
        }
    }

    // Esc cancels without changing anything.
    let snapshot = h.app().open.as_ref().unwrap().project.clone();
    open_bulk(&mut h, "classes");
    h.send(Msg::Bulk(BulkMsg::SelectAll));
    settle(&mut h);
    h.send(Msg::Bulk(BulkMsg::IntText {
        path: FieldPath::new("str"),
        text: "55".to_owned(),
    }));
    settle(&mut h);
    h.focus_widget(h.app().bulk_edit_dialog.as_ref().unwrap().filter);
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);
    assert!(h.app().bulk_edit_dialog.is_none(), "Esc closes the dialog");
    let after = h.app().open.as_ref().unwrap().project.clone();
    let before_classes = snapshot.tables.get("classes").expect("classes");
    let after_classes = after.tables.get("classes").expect("classes");
    for key in before_classes.keys() {
        assert_eq!(
            before_classes[key].get("str"),
            after_classes[key].get("str"),
            "Esc leaves records unchanged"
        );
    }
}

#[test]
fn bulk_edit_screenshots_fit_both_sizes() {
    for (width, height) in [(1024, 768), (1920, 1080)] {
        let Some((mut h, _temp, _hooks)) =
            open_project(&format!("bulk-edit-shot-{width}"), width, height)
        else {
            eprintln!("skipping bulk_edit_screenshots_fit_both_sizes: test data is missing");
            return;
        };
        let project = h.app().open.as_ref().unwrap().project.clone();
        let keys = m47_v1_sorted_keys(&project, "classes");
        let (key1, key2) = (keys[0].clone(), keys[1].clone());
        open_bulk(&mut h, "classes");
        // Select the first two records with the UI check boxes.
        h.send(Msg::Bulk(BulkMsg::Filter("".to_owned())));
        settle(&mut h);
        let shown = {
            let dialog = h.app().bulk_edit_dialog.as_ref().unwrap();
            dialog
                .records
                .iter()
                .enumerate()
                .filter(|(_, (key, _))| key == &key1 || key == &key2)
                .filter_map(|(index, _)| dialog.shown.iter().position(|&shown| shown == index))
                .collect::<Vec<_>>()
        };
        for row in shown {
            h.send(Msg::Bulk(BulkMsg::ToggleRow { row, checked: true }));
        }
        settle(&mut h);
        // Show a mixed field and a pending edit in the screenshot.
        let (str_edit, _, _, _, new_str) = {
            let (edit, state, error, label) = int_field_handles(&mut h, "str");
            let classes = project.tables.get("classes").expect("classes");
            let avoid: Vec<i64> = [&key1, &key2]
                .iter()
                .filter_map(|key| {
                    classes
                        .get(*key)
                        .and_then(|record| record.get("str"))
                        .and_then(|value| match value {
                            Value::Int(number) => Some(*number),
                            _ => None,
                        })
                })
                .collect();
            let mut value = 77i64;
            while avoid.contains(&value) {
                value += 1;
            }
            (edit, state, error, label, value)
        };
        let _ = str_edit;
        h.focus_widget(str_edit);
        h.ui()[str_edit].select_all();
        h.type_text(&new_str.to_string());
        settle(&mut h);
        let (filter_handle, list_handle, ok_handle, message_label) = {
            let dialog = h.app().bulk_edit_dialog.as_ref().expect("dialog");
            (dialog.filter, dialog.list, dialog.ok_button, dialog.message)
        };
        assert!(h.widget_rect(filter_handle).is_some());
        assert!(h.widget_rect(list_handle).is_some());
        assert!(h.widget_rect(ok_handle).is_some());
        let label = h.ui()[message_label].caption().to_owned();
        assert!(
            label.contains("Apply"),
            "dialog summary is visible at {width}x{height}: {label}"
        );
        save_app_screenshot(&mut h, &format!("bulk-edit-{width}x{height}.png"));
        h.focus_widget(filter_handle);
        h.press_key(InputKey::Escape, Modifiers::NONE);
        settle(&mut h);
        assert!(h.app().bulk_edit_dialog.is_none());
    }
}
