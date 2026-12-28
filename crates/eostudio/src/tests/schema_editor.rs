use super::harness::*;
use bevel::ModalResult;
use eostudio_core::project::blank_record;

fn build_schema_project(dir: &std::path::Path) -> (Key, Key) {
    fs::create_dir_all(dir).expect("create project dir");
    let root = dir.to_string_lossy().into_owned();
    let mut project = Project::from_preset("0.3.x", "M5 C2 Schema Editor").expect("preset");
    let schema = project.schema("items").expect("items schema").clone();
    let mut teleport = blank_record(&schema);
    teleport.insert("name".into(), Value::Str("Teleport Scroll".into()));
    teleport.insert("graphic_id".into(), Value::Int(1));
    teleport.insert("type".into(), Value::Enum("Teleport".into()));
    teleport.insert("spec2".into(), Value::Int(10));
    teleport.insert("spec3".into(), Value::Int(20));
    let mut armor = blank_record(&schema);
    armor.insert("name".into(), Value::Str("Armor Plate".into()));
    armor.insert("graphic_id".into(), Value::Int(2));
    armor.insert("type".into(), Value::Enum("Armor".into()));
    armor.insert("spec2".into(), Value::Int(1));
    let teleport_key = Key::new("teleport_scroll").expect("key");
    let armor_key = Key::new("armor_plate").expect("key");
    project.insert_record("items", teleport_key.clone(), teleport);
    project.insert_record("items", armor_key.clone(), armor);
    project.save(&NativeFs, &root).expect("save project");
    (teleport_key, armor_key)
}

fn launch(dir: std::path::PathBuf, width: i32, height: i32) -> (TestHooks, Harness<App>) {
    let config = dir.parent().expect("project parent").join("config");
    fs::create_dir_all(&config).expect("create config dir");
    let hooks = TestHooks::set(Some(config), Some(dir));
    let mut h = Harness::<App>::new(width as u32, height as u32).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let main_form = h.app().form;
    h.ui().set_form_size(main_form, width, height);
    let _ = h.render();
    let _ = h.render();
    (hooks, h)
}

fn open_schema(h: &mut Harness<App>) -> DocKey {
    let doc = DocKey::Schema("items".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    let _ = h.render();
    doc
}

fn schema_state<'a>(h: &'a Harness<App>, doc: &DocKey) -> &'a crate::schema_doc::SchemaDoc {
    h.app()
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .and_then(|document| document.schema_doc.as_ref())
        .expect("schema document open")
}

fn field_row(h: &Harness<App>, doc: &DocKey, path: &str) -> usize {
    schema_state(h, doc)
        .field_rows
        .iter()
        .position(|meta| meta.path.to_string() == path)
        .unwrap_or_else(|| panic!("field row {path}"))
}

fn send_schema(h: &mut Harness<App>, message: crate::msg::SchemaMsg) {
    h.send(Msg::Schema(message));
    let _ = h.render();
    let _ = h.render();
}

fn tab(h: &mut Harness<App>, doc: &DocKey, index: usize) {
    send_schema(
        h,
        crate::msg::SchemaMsg::TabSelected {
            doc: doc.clone(),
            index,
        },
    );
}

#[test]
fn m5_c2_add_field_appears_in_open_item_editor_and_every_record() {
    let temp = TempDir::new("m5-c2-add");
    let project_dir = temp.path.join("project");
    let (teleport_key, armor_key) = build_schema_project(&project_dir);
    let (_guard, mut h) = launch(project_dir.clone(), 1600, 900);
    let item_doc = DocKey::Record {
        table: "items".to_owned(),
        key: teleport_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(item_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    let schema_doc = open_schema(&mut h);
    send_schema(
        &mut h,
        crate::msg::SchemaMsg::AddField {
            doc: schema_doc.clone(),
            name: Some("m5_added".into()),
        },
    );
    {
        let open = h.app().open.as_ref().expect("open project");
        let schema = open.project.schema("items").expect("items schema");
        assert!(schema.field("m5_added").is_some());
        for records in [open.project.tables.get("items").expect("items table")] {
            for (key, record) in records {
                assert!(record.contains_key("m5_added"), "{} missing m5_added", key);
            }
            assert!(records.contains_key(&teleport_key));
            assert!(records.contains_key(&armor_key));
        }
    }
    let editor = w2_editor(&h, &item_doc);
    assert!(
        editor.fields.contains_key(&FieldPath::new("m5_added")),
        "rebuilt item editor has the added field"
    );
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    for file in [teleport_key.as_str(), armor_key.as_str()] {
        let text = fs::read_to_string(project_dir.join(format!("items/{file}.toml")))
            .expect("record toml");
        assert!(text.contains("m5_added"), "{file}.toml: {text}");
    }
    tab(&mut h, &schema_doc, 0);
    let row = field_row(&h, &schema_doc, "m5_added");
    send_schema(
        &mut h,
        crate::msg::SchemaMsg::SelectField {
            doc: schema_doc.clone(),
            row,
        },
    );
    let state = schema_state(&h, &schema_doc);
    assert_eq!(
        state.selected_field.as_ref().map(ToString::to_string),
        Some("m5_added".to_owned())
    );
    let _ = schema_doc;
}

#[test]
fn m5_c2_rename_and_undo() {
    let temp = TempDir::new("m5-c2-rename");
    let project_dir = temp.path.join("project");
    let (teleport_key, _) = build_schema_project(&project_dir);
    let (_guard, mut h) = launch(project_dir, 1100, 720);
    let schema_doc = open_schema(&mut h);
    let row = field_row(&h, &schema_doc, "weight");
    send_schema(
        &mut h,
        crate::msg::SchemaMsg::FieldCell {
            doc: schema_doc.clone(),
            row,
            col: crate::schema_doc::FIELD_COL_NAME,
            text: "mass".into(),
        },
    );
    {
        let open = h.app().open.as_ref().expect("open project");
        let schema = open.project.schema("items").expect("schema");
        assert!(schema.field("mass").is_some());
        assert!(schema.field("weight").is_none());
        let record = &open.project.tables["items"][&teleport_key];
        assert!(record.contains_key("mass"));
        assert!(!record.contains_key("weight"));
        let source = String::from_utf8(open.project.schema_files["items"].clone()).unwrap();
        assert!(source.contains("name = \"mass\""), "{source}");
    }
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    let _ = h.render();
    {
        let open = h.app().open.as_ref().expect("open project");
        let schema = open.project.schema("items").expect("schema");
        assert!(schema.field("weight").is_some());
        assert!(schema.field("mass").is_none());
        assert!(open.project.tables["items"][&teleport_key].contains_key("weight"));
    }
    h.send(Msg::Menu(MenuMsg::Redo));
    let _ = h.render();
    let _ = h.render();
    assert!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .schema("items")
            .unwrap()
            .field("mass")
            .is_some()
    );
}

#[test]
fn m5_c2_remove_field_asks_and_keeps_backup() {
    let temp = TempDir::new("m5-c2-remove");
    let project_dir = temp.path.join("project");
    let (teleport_key, _) = build_schema_project(&project_dir);
    let (_guard, mut h) = launch(project_dir.clone(), 1100, 720);
    let schema_doc = open_schema(&mut h);
    let row = field_row(&h, &schema_doc, "special");
    send_schema(
        &mut h,
        crate::msg::SchemaMsg::SelectField {
            doc: schema_doc.clone(),
            row,
        },
    );
    send_schema(
        &mut h,
        crate::msg::SchemaMsg::RemoveField {
            doc: schema_doc.clone(),
        },
    );
    assert!(
        schema_state(&h, &schema_doc).dialog_form.is_some(),
        "remove field asks first"
    );
    assert!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .schema("items")
            .unwrap()
            .field("special")
            .is_some(),
        "not removed before confirmation"
    );
    send_schema(
        &mut h,
        crate::msg::SchemaMsg::DialogResult {
            doc: schema_doc.clone(),
            result: ModalResult::Ok,
        },
    );
    {
        let open = h.app().open.as_ref().expect("open project");
        assert!(
            open.project
                .schema("items")
                .unwrap()
                .field("special")
                .is_none()
        );
        assert!(!open.project.tables["items"][&teleport_key].contains_key("special"));
        assert!(!open.project.schema_backups.is_empty());
        let backup = open
            .project
            .schema_backups
            .values()
            .next()
            .expect("backup staged");
        let text = String::from_utf8(backup.clone()).unwrap();
        assert!(text.contains("removed"), "{text}");
    }
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    let backup_dir = project_dir.join(".eostudio/backup");
    assert!(backup_dir.exists(), "backup written on save");
    let entries: Vec<_> = fs::read_dir(&backup_dir).unwrap().collect();
    assert!(!entries.is_empty());
    // Undo restores the field and its values.
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    let _ = h.render();
    let open = h.app().open.as_ref().unwrap();
    assert!(
        open.project
            .schema("items")
            .unwrap()
            .field("special")
            .is_some()
    );
    assert!(open.project.tables["items"][&teleport_key].contains_key("special"));
}

#[test]
fn m5_c2_type_change_refused_with_failing_records() {
    let temp = TempDir::new("m5-c2-type");
    let project_dir = temp.path.join("project");
    build_schema_project(&project_dir);
    let (_guard, mut h) = launch(project_dir, 1100, 720);
    let schema_doc = open_schema(&mut h);
    let row = field_row(&h, &schema_doc, "weight");
    send_schema(
        &mut h,
        crate::msg::SchemaMsg::FieldCell {
            doc: schema_doc.clone(),
            row,
            col: crate::schema_doc::FIELD_COL_TYPE,
            text: "bool".into(),
        },
    );
    let state = schema_state(&h, &schema_doc);
    assert!(state.dialog_form.is_some(), "failure dialog lists failures");
    assert!(state.pending.is_none(), "refused change is not pending");
    let open = h.app().open.as_ref().unwrap();
    assert!(
        matches!(
            &open
                .project
                .schema("items")
                .unwrap()
                .field("weight")
                .unwrap()
                .ty,
            FieldType::Int { .. }
        ),
        "type change refused, schema unchanged"
    );
    assert!(
        h.app()
            .output_lines
            .iter()
            .any(|line| line.contains("Change refused")),
        "refusal logged: {:?}",
        h.app().output_lines
    );
}

#[test]
fn schema_error_text_change_with_same_count_refreshes_start_page() {
    let temp = TempDir::new("r5-schema-problem-refresh");
    let project_dir = temp.path.join("project");
    build_schema_project(&project_dir);
    let (_guard, mut h) = launch(project_dir, 1100, 720);
    let schema_doc = open_schema(&mut h);
    let row = field_row(&h, &schema_doc, "special");
    h.send(Msg::Menu(MenuMsg::ShowStartPage));
    let _ = h.render();
    let _ = h.render();
    h.run_timers_after(Duration::from_millis(400));
    let _ = h.render();
    let refreshes = h.app().start_refresh_count;

    send_schema(
        &mut h,
        crate::msg::SchemaMsg::FieldCell {
            doc: schema_doc.clone(),
            row,
            col: crate::schema_doc::FIELD_COL_REF,
            text: "missing_table".into(),
        },
    );
    h.run_timers_after(Duration::from_millis(300));
    let _ = h.render();
    let count = h.app().problem_state.all().len();
    let schema_errors = |h: &Harness<App>| -> Vec<String> {
        h.app()
            .problem_state
            .all()
            .iter()
            .filter(|problem| problem.code == "schema-error")
            .map(|problem| problem.message.clone())
            .collect()
    };
    let first = schema_errors(&h);
    assert_eq!(first.len(), 1, "one schema error after the first edit");
    let after_first = h.app().start_refresh_count;
    assert_eq!(
        after_first,
        refreshes + 1,
        "a schema error refreshes the Start page"
    );

    send_schema(
        &mut h,
        crate::msg::SchemaMsg::FieldCell {
            doc: schema_doc.clone(),
            row,
            col: crate::schema_doc::FIELD_COL_REF,
            text: "other_missing_table".into(),
        },
    );
    h.run_timers_after(Duration::from_millis(300));
    let _ = h.render();
    let second = schema_errors(&h);
    assert_eq!(
        h.app().problem_state.all().len(),
        count,
        "the total problem count is unchanged"
    );
    assert_eq!(second.len(), 1, "still one schema error");
    assert_ne!(first, second, "the schema error text changed");
    assert_eq!(
        h.app().start_refresh_count,
        after_first + 1,
        "the schema editor problem mutation refreshes the Start page"
    );
    assert!(
        h.app().start_state.model.problem_rows.iter().any(|row| row
            .message
            .to_ascii_lowercase()
            .contains("other missing table")),
        "the Start page shows the new schema error text: {:?}",
        h.app()
            .start_state
            .model
            .problem_rows
            .iter()
            .map(|row| &row.message)
            .collect::<Vec<_>>()
    );
}

#[test]
fn m5_c2_schema_error_in_problems_marks_row() {
    let temp = TempDir::new("m5-c2-error");
    let project_dir = temp.path.join("project");
    build_schema_project(&project_dir);
    let (_guard, mut h) = launch(project_dir, 1100, 720);
    let schema_doc = open_schema(&mut h);
    let row = field_row(&h, &schema_doc, "special");
    send_schema(
        &mut h,
        crate::msg::SchemaMsg::SelectField {
            doc: schema_doc.clone(),
            row,
        },
    );
    send_schema(
        &mut h,
        crate::msg::SchemaMsg::FieldCell {
            doc: schema_doc.clone(),
            row,
            col: crate::schema_doc::FIELD_COL_REF,
            text: "missing_table".into(),
        },
    );
    let problems = h.app().problem_state.all();
    let schema_problem = problems
        .iter()
        .find(|problem| problem.code == "schema-error")
        .expect("schema error in Problems");
    match &schema_problem.location {
        Location::File { path } => {
            assert!(path.starts_with("schema/items.toml:"), "{path}");
            assert!(path.chars().any(|ch| ch.is_ascii_digit()), "{path}");
        }
        other => panic!("expected file location, got {other:?}"),
    }
    let (error_fields, fields_grid) = {
        let state = schema_state(&h, &schema_doc);
        (state.error_fields.clone(), state.fields_grid)
    };
    assert!(error_fields.iter().any(|field| field == "special"));
    let color = h.ui()[fields_grid].cell_color(row, 0);
    assert_eq!(color, Some(TextColor::Role(ColorRole::ErrorText)));
    let open = h.app().open.as_ref().unwrap();
    assert!(
        open.project
            .schema("items")
            .unwrap()
            .field("special")
            .unwrap()
            .reference
            .is_none(),
        "project unchanged after schema error"
    );
}

#[test]
fn m5_c2_enum_value_rename_and_used_remove_lists_users() {
    let temp = TempDir::new("m5-c2-enum");
    let project_dir = temp.path.join("project");
    let (teleport_key, _) = build_schema_project(&project_dir);
    let (_guard, mut h) = launch(project_dir, 1100, 720);
    let schema_doc = open_schema(&mut h);
    let enum_row = schema_state(&h, &schema_doc)
        .enum_names
        .iter()
        .position(|name| name == "ItemType")
        .expect("ItemType enum");
    send_schema(
        &mut h,
        crate::msg::SchemaMsg::SelectEnum {
            doc: schema_doc.clone(),
            row: enum_row,
        },
    );
    let value_row = schema_state(&h, &schema_doc)
        .enum_values
        .iter()
        .position(|(label, _)| label == "Teleport")
        .expect("Teleport value");
    send_schema(
        &mut h,
        crate::msg::SchemaMsg::SelectEnumValue {
            doc: schema_doc.clone(),
            row: value_row,
        },
    );
    send_schema(
        &mut h,
        crate::msg::SchemaMsg::EnumValueCell {
            doc: schema_doc.clone(),
            row: value_row,
            col: 0,
            text: "Warp".into(),
        },
    );
    {
        let open = h.app().open.as_ref().unwrap();
        let schema = open.project.schema("items").unwrap();
        assert!(schema.enum_def("ItemType").unwrap().value("Warp").is_some());
        assert!(
            schema
                .enum_def("ItemType")
                .unwrap()
                .value("Teleport")
                .is_none()
        );
        assert_eq!(
            open.project.tables["items"][&teleport_key].get("type"),
            Some(&Value::Enum("Warp".into()))
        );
    }
    // Try removing a value used by Armor Plate: users are listed and it refuses.
    let armor_row = schema_state(&h, &schema_doc)
        .enum_values
        .iter()
        .position(|(label, _)| label == "Armor")
        .expect("Armor value");
    send_schema(
        &mut h,
        crate::msg::SchemaMsg::SelectEnumValue {
            doc: schema_doc.clone(),
            row: armor_row,
        },
    );
    send_schema(
        &mut h,
        crate::msg::SchemaMsg::RemoveEnumValue {
            doc: schema_doc.clone(),
        },
    );
    let state = schema_state(&h, &schema_doc);
    assert!(state.dialog_form.is_some(), "users dialog opens");
    assert!(state.pending.is_none(), "used value is not pending removal");
    assert!(
        h.app()
            .output_lines
            .iter()
            .any(|line| line.contains("Cannot remove ItemType.Armor")),
        "{:?}",
        h.app().output_lines
    );
    assert!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .schema("items")
            .unwrap()
            .enum_def("ItemType")
            .unwrap()
            .value("Armor")
            .is_some()
    );
}

#[test]
fn m5_c2_layout_move_changes_sample_bytes_and_highlight() {
    let temp = TempDir::new("m5-c2-layout");
    let project_dir = temp.path.join("project");
    let (teleport_key, _) = build_schema_project(&project_dir);
    let (_guard, mut h) = launch(project_dir, 1100, 720);
    let schema_doc = open_schema(&mut h);
    let record_row = schema_state(&h, &schema_doc)
        .sample_record_rows
        .iter()
        .position(|row| row.key == teleport_key)
        .expect("teleport sample row");
    send_schema(
        &mut h,
        crate::msg::SchemaMsg::SelectSampleRecord {
            doc: schema_doc.clone(),
            row: record_row,
        },
    );
    let layout_row = schema_state(&h, &schema_doc)
        .layout_names
        .iter()
        .position(|name| name == "vanilla")
        .expect("vanilla layout");
    send_schema(
        &mut h,
        crate::msg::SchemaMsg::SelectLayout {
            doc: schema_doc.clone(),
            row: layout_row,
        },
    );
    let item_row = schema_state(&h, &schema_doc)
        .layout_rows
        .iter()
        .position(|meta| meta.field.as_deref() == Some("spec2") && meta.depth == 0)
        .expect("spec2 layout item");
    send_schema(
        &mut h,
        crate::msg::SchemaMsg::SelectLayoutItem {
            doc: schema_doc.clone(),
            row: item_row,
        },
    );
    let (before_bytes, before_highlight) = {
        let state = schema_state(&h, &schema_doc);
        (
            state.sample_encoding.as_ref().unwrap().bytes.clone(),
            state.sample_highlight.clone().expect("item highlight"),
        )
    };
    send_schema(
        &mut h,
        crate::msg::SchemaMsg::LayoutMove {
            doc: schema_doc.clone(),
            row: item_row,
            delta: 1,
        },
    );
    let (after_bytes, after_highlight, after_path) = {
        let state = schema_state(&h, &schema_doc);
        (
            state.sample_encoding.as_ref().unwrap().bytes.clone(),
            state
                .sample_highlight
                .clone()
                .expect("moved item highlight"),
            state
                .selected_layout_item
                .clone()
                .expect("selected item path"),
        )
    };
    assert_ne!(
        before_bytes, after_bytes,
        "moving an item changes sample bytes"
    );
    assert_ne!(
        before_highlight, after_highlight,
        "highlight follows the moved item"
    );
    {
        let state = schema_state(&h, &schema_doc);
        let sample = state.sample_encoding.as_ref().unwrap();
        let item = sample
            .items
            .iter()
            .find(|item| item.path == after_path)
            .expect("moved item range");
        assert_eq!(after_highlight, item.range);
    }
    // Layout undo restores bytes and highlight.
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    let _ = h.render();
    let state = schema_state(&h, &schema_doc);
    assert_eq!(state.sample_encoding.as_ref().unwrap().bytes, before_bytes);
}

#[test]
fn m5_c2_per_case_bounds_label_on_teleport_vs_armor() {
    let temp = TempDir::new("m5-c2-bounds");
    let project_dir = temp.path.join("project");
    let (teleport_key, armor_key) = build_schema_project(&project_dir);
    let (_guard, mut h) = launch(project_dir, 1600, 900);
    let teleport_doc = DocKey::Record {
        table: "items".to_owned(),
        key: teleport_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(teleport_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    {
        let editor = w2_editor(&h, &teleport_doc);
        let spec2 = editor
            .range_label(&FieldPath::new("spec2"))
            .expect("Teleport spec2 range label");
        assert_eq!(h.ui()[spec2].caption(), "0\u{2013}249");
        let spec3 = editor
            .range_label(&FieldPath::new("spec3"))
            .expect("Teleport spec3 range label");
        assert_eq!(h.ui()[spec3].caption(), "0\u{2013}249");
        let FieldBinding::IntSpin { widget } = editor.fields[&FieldPath::new("spec2")] else {
            panic!("Teleport spec2 is a spin edit");
        };
        assert!(
            h.ui()[widget].hint_text().contains("Range 0\u{2013}249"),
            "{}",
            h.ui()[widget].hint_text()
        );
    }
    // 250 is outside the Teleport case range and marks the field in error colour.
    h.send(Msg::Editor(EditorMsg::Int {
        doc: teleport_doc.clone(),
        path: FieldPath::new("spec2"),
        value: 250,
    }));
    let _ = h.render();
    let _ = h.render();
    {
        let editor = w2_editor(&h, &teleport_doc);
        let spec2 = editor.range_label(&FieldPath::new("spec2")).unwrap();
        assert_eq!(h.ui()[spec2].caption(), "0\u{2013}249");
        let FieldBinding::IntSpin { widget } = editor.fields[&FieldPath::new("spec2")] else {
            panic!("Teleport spec2 spin");
        };
        assert!(
            h.ui()[widget]
                .hint_text()
                .contains("outside the usual range 0\u{2013}249"),
            "{}",
            h.ui()[widget].hint_text()
        );
    }
    let armor_doc = DocKey::Record {
        table: "items".to_owned(),
        key: armor_key,
    };
    h.send(Msg::Document(DocumentMsg::Open(armor_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    let editor = w2_editor(&h, &armor_doc);
    assert!(
        editor.range_label(&FieldPath::new("spec2")).is_none(),
        "Armor spec2 is the Gender choice"
    );
    let FieldBinding::Choice { widget, .. } = editor.fields[&FieldPath::new("spec2")] else {
        panic!("Armor spec2 is a choice");
    };
    assert!(
        h.ui()[widget].hint_text().contains("Range 0\u{2013}252"),
        "{}",
        h.ui()[widget].hint_text()
    );
}

#[test]
fn m5_c2_tree_schemas_node_opens_schema_document() {
    let temp = TempDir::new("m5-c2-tree");
    let project_dir = temp.path.join("project");
    build_schema_project(&project_dir);
    let (_guard, mut h) = launch(project_dir, 1100, 720);
    let tree = h.app().project_tree;
    let section = h.ui()[tree]
        .find("table:schemas")
        .expect("Schemas section node");
    h.send(Msg::Tree(TreeMsg::Expand(section)));
    let _ = h.render();
    let _ = h.render();
    let row = h.ui()[tree]
        .find("schema:items")
        .expect("schema/items.toml node");
    h.send(Msg::Tree(TreeMsg::Activate(row)));
    let _ = h.render();
    let _ = h.render();
    let schema_doc = DocKey::Schema("items".to_owned());
    let document = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == schema_doc && document.schema_doc.is_some())
        .expect("tree node opens the schema document");
    let panel = document.panel;
    assert_eq!(
        h.ui()[panel].title(),
        "Schema: Items",
        "the schema tab uses the display table name"
    );
    assert_eq!(
        h.ui()[panel].hint_text(),
        "schema/items.toml",
        "the raw schema file stays in the tab tooltip"
    );
}

#[test]
fn m5_c2_screenshots() {
    let temp = TempDir::new("m5-c2-shots");
    let project_dir = temp.path.join("project");
    let (teleport_key, _) = build_schema_project(&project_dir);
    let (_guard, mut h) = launch(project_dir.clone(), 1600, 900);
    let schema_doc = open_schema(&mut h);
    // Fields tab with spec2 selected (its Teleport case and case overrides visible).
    tab(&mut h, &schema_doc, 0);
    let spec2_row = field_row(&h, &schema_doc, "spec2");
    send_schema(
        &mut h,
        crate::msg::SchemaMsg::SelectField {
            doc: schema_doc.clone(),
            row: spec2_row,
        },
    );
    save_app_screenshot(&mut h, "m5-c2-fields.png");

    // Enums tab: ItemType with flags and the Armor value's attributes.
    tab(&mut h, &schema_doc, 2);
    let enum_row = schema_state(&h, &schema_doc)
        .enum_names
        .iter()
        .position(|name| name == "ItemType")
        .unwrap();
    send_schema(
        &mut h,
        crate::msg::SchemaMsg::SelectEnum {
            doc: schema_doc.clone(),
            row: enum_row,
        },
    );
    let armor_row = schema_state(&h, &schema_doc)
        .enum_values
        .iter()
        .position(|(label, _)| label == "Armor")
        .unwrap();
    send_schema(
        &mut h,
        crate::msg::SchemaMsg::SelectEnumValue {
            doc: schema_doc.clone(),
            row: armor_row,
        },
    );
    save_app_screenshot(&mut h, "m5-c2-enums.png");

    // Layouts tab: vanilla layout with spec2 selected.
    tab(&mut h, &schema_doc, 3);
    let item_row = schema_state(&h, &schema_doc)
        .layout_rows
        .iter()
        .position(|meta| meta.field.as_deref() == Some("name") && meta.depth == 0)
        .unwrap();
    send_schema(
        &mut h,
        crate::msg::SchemaMsg::SelectLayoutItem {
            doc: schema_doc.clone(),
            row: item_row,
        },
    );
    save_app_screenshot(&mut h, "m5-c2-layouts.png");

    // Sample tab with the Teleport record and spec2 highlighted.
    tab(&mut h, &schema_doc, 4);
    let record_row = schema_state(&h, &schema_doc)
        .sample_record_rows
        .iter()
        .position(|row| row.key == teleport_key)
        .unwrap();
    send_schema(
        &mut h,
        crate::msg::SchemaMsg::SelectSampleRecord {
            doc: schema_doc.clone(),
            row: record_row,
        },
    );
    tab(&mut h, &schema_doc, 0);
    let name_row = field_row(&h, &schema_doc, "name");
    send_schema(
        &mut h,
        crate::msg::SchemaMsg::SelectField {
            doc: schema_doc.clone(),
            row: name_row,
        },
    );
    tab(&mut h, &schema_doc, 4);
    let sample_row = schema_state(&h, &schema_doc)
        .sample_field_ranges
        .iter()
        .position(|range| range.path == "name")
        .unwrap();
    send_schema(
        &mut h,
        crate::msg::SchemaMsg::SelectSampleField {
            doc: schema_doc.clone(),
            row: sample_row,
        },
    );
    assert!(
        schema_state(&h, &schema_doc).sample_highlight.is_some(),
        "sample range highlighted"
    );
    save_app_screenshot(&mut h, "m5-c2-sample.png");

    // 900x700: a real 900x700 harness, Fields tab stacked and scrollable.
    drop(h);
    set_startup_path_for_test(Some(project_dir.clone()));
    let mut small = Harness::<App>::new(900, 700).expect("a GPU adapter");
    while small.app().open.is_none() {
        assert!(
            small.wait_for_message(Duration::from_secs(30)),
            "small project load"
        );
    }
    let form = small.app().form;
    small.ui().set_form_size(form, 900, 700);
    let _ = small.render();
    let _ = small.render();
    let small_schema_doc = open_schema(&mut small);
    tab(&mut small, &small_schema_doc, 3);
    let small_item_row = schema_state(&small, &small_schema_doc)
        .layout_rows
        .iter()
        .position(|meta| meta.field.as_deref() == Some("name") && meta.depth == 0)
        .unwrap();
    send_schema(
        &mut small,
        crate::msg::SchemaMsg::SelectLayoutItem {
            doc: small_schema_doc.clone(),
            row: small_item_row,
        },
    );
    let _ = small.render();
    let _ = small.render();
    save_app_screenshot(&mut small, "m5-c2-layouts-900.png");
}

#[test]
fn m5_f_schema_undo_on_project_stack_menu_and_record_undo_pruning() {
    let temp = TempDir::new("m5-f-schema-undo");
    let project_dir = temp.path.join("project");
    let (teleport_key, _) = build_schema_project(&project_dir);
    let (_guard, mut h) = launch(project_dir, 1600, 900);
    let item_doc = DocKey::Record {
        table: "items".to_owned(),
        key: teleport_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(item_doc.clone())));
    let _ = h.render();
    let _ = h.render();

    // Two record edits on the item document: one unrelated field, one that
    // the schema rename below will touch.
    h.send(Msg::Editor(EditorMsg::Str {
        doc: item_doc.clone(),
        path: FieldPath::new("name"),
        value: "Renamed Scroll".to_owned(),
        coalesce: false,
    }));
    let _ = h.render();
    h.send(Msg::Editor(EditorMsg::Int {
        doc: item_doc.clone(),
        path: FieldPath::new("weight"),
        value: 42,
    }));
    let _ = h.render();
    let item_undo_len = |h: &Harness<App>| {
        h.app()
            .documents
            .iter()
            .find(|document| document.key == item_doc)
            .map(|document| document.undo.len())
            .unwrap()
    };
    assert_eq!(item_undo_len(&h), 2, "two record undo steps");

    let schema_doc = open_schema(&mut h);
    let row = field_row(&h, &schema_doc, "weight");
    send_schema(
        &mut h,
        crate::msg::SchemaMsg::FieldCell {
            doc: schema_doc.clone(),
            row,
            col: crate::schema_doc::FIELD_COL_NAME,
            text: "mass".into(),
        },
    );
    assert_eq!(
        h.app().project_undo.undo_command().map(Command::label),
        Some("Rename field weight to mass".to_owned()),
        "schema edit is one project undo command"
    );
    assert_eq!(
        item_undo_len(&h),
        1,
        "only the undo entry touching the renamed field is dropped"
    );
    let status = h.app().status;
    let message = h.ui()[status]
        .text(crate::shell::status::MESSAGE)
        .unwrap_or_default()
        .to_owned();
    assert!(
        message.contains("Removed 1 undo step"),
        "status reports dropped entry: {message}"
    );
    assert!(
        h.app()
            .documents
            .iter()
            .find(|document| document.key == item_doc)
            .is_some_and(|document| document.dirty),
        "the record editor kept its remaining dirty undo state"
    );

    // The Edit menu names the schema action while the schema document is active.
    h.press_key(InputKey::Char('e'), Modifiers::ALT);
    let items = h.menu_items();
    assert!(
        items.iter().any(|(caption, enabled)| {
            caption.replace('&', "") == "Undo Rename field weight to mass" && *enabled
        }),
        "Edit menu schema undo caption: {items:?}"
    );
    save_app_screenshot(&mut h, "m5-f-schema-undo-menu.png");
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();

    // Undo/redo go to the project stack and rebuild the schema and record editors.
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    let _ = h.render();
    {
        let open = h.app().open.as_ref().unwrap();
        assert!(
            open.project
                .schema("items")
                .unwrap()
                .field("weight")
                .is_some()
        );
        assert!(
            open.project
                .schema("items")
                .unwrap()
                .field("mass")
                .is_none()
        );
    }
    assert!(
        schema_state(&h, &schema_doc)
            .field_rows
            .iter()
            .any(|meta| meta.path.to_string() == "weight"),
        "schema document rebuilt after undo"
    );
    assert_eq!(
        item_undo_len(&h),
        1,
        "unrelated record undo entry survived undo"
    );
    h.send(Msg::Menu(MenuMsg::Redo));
    let _ = h.render();
    let _ = h.render();
    assert!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .schema("items")
            .unwrap()
            .field("mass")
            .is_some()
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    let _ = h.render();

    // The preserved record undo entry still reverts the unrelated edit.
    h.send(Msg::Document(DocumentMsg::Activate(item_doc.clone())));
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    let record = &h.app().open.as_ref().unwrap().project.tables["items"][&teleport_key];
    assert_eq!(
        record.get("name"),
        Some(&Value::Str("Teleport Scroll".into()))
    );
}

#[test]
fn m5_f_layout_binding_reserved_defaults_and_other_schema_parts() {
    let temp = TempDir::new("m5-f-schema-parts");
    let project_dir = temp.path.join("project");
    build_schema_project(&project_dir);
    let (_guard, mut h) = launch(project_dir, 1600, 900);
    let schema_doc = open_schema(&mut h);

    // Top-level description.
    send_schema(
        &mut h,
        crate::msg::SchemaMsg::Description {
            doc: schema_doc.clone(),
            text: "M5 F updated description".into(),
        },
    );
    assert_eq!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .schema("items")
            .unwrap()
            .description
            .as_deref(),
        Some("M5 F updated description")
    );

    // Field reserved toggle and missing hints (tab, order, labels).
    let special_row = field_row(&h, &schema_doc, "special");
    send_schema(
        &mut h,
        crate::msg::SchemaMsg::FieldCell {
            doc: schema_doc.clone(),
            row: special_row,
            col: crate::schema_doc::FIELD_COL_RESERVED,
            text: "true".into(),
        },
    );
    assert!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .schema("items")
            .unwrap()
            .field("special")
            .unwrap()
            .reserved
    );
    send_schema(
        &mut h,
        crate::msg::SchemaMsg::SelectField {
            doc: schema_doc.clone(),
            row: special_row,
        },
    );
    for (key, text) in [
        (crate::msg::SchemaDetailKey::Tab, "General"),
        (crate::msg::SchemaDetailKey::Order, "42"),
        (crate::msg::SchemaDetailKey::Labels, "Alpha, Beta"),
    ] {
        send_schema(
            &mut h,
            crate::msg::SchemaMsg::FieldDetail {
                doc: schema_doc.clone(),
                key,
                text: text.into(),
            },
        );
    }
    {
        let open = h.app().open.as_ref().unwrap();
        let field = open
            .project
            .schema("items")
            .unwrap()
            .field("special")
            .unwrap();
        assert_eq!(field.hints.tab.as_deref(), Some("General"));
        assert_eq!(field.hints.order, Some(42));
        assert_eq!(field.hints.labels, vec!["Alpha", "Beta"]);
    }

    // Layout item binding: select spec2, unbind to a reserved/raw item, undo,
    // rebind to another field, undo, then toggle reserved.
    tab(&mut h, &schema_doc, 3);
    let layout_row = schema_state(&h, &schema_doc)
        .layout_names
        .iter()
        .position(|name| name == "vanilla")
        .unwrap();
    send_schema(
        &mut h,
        crate::msg::SchemaMsg::SelectLayout {
            doc: schema_doc.clone(),
            row: layout_row,
        },
    );
    let spec2_row = schema_state(&h, &schema_doc)
        .layout_rows
        .iter()
        .position(|meta| meta.field.as_deref() == Some("spec2") && meta.depth == 0)
        .unwrap();
    send_schema(
        &mut h,
        crate::msg::SchemaMsg::SelectLayoutItem {
            doc: schema_doc.clone(),
            row: spec2_row,
        },
    );
    send_schema(
        &mut h,
        crate::msg::SchemaMsg::LayoutCell {
            doc: schema_doc.clone(),
            row: spec2_row,
            col: crate::schema_doc::LAYOUT_COL_FIELD,
            text: String::new(),
        },
    );
    {
        let open = h.app().open.as_ref().unwrap();
        let schema = open.project.schema("items").unwrap();
        let item = schema.layout("vanilla").unwrap().items.iter().find(|item| {
            item.field.is_none() && matches!(item.encoding, eostudio_core::schema::Encoding::Char)
        });
        assert!(item.is_some(), "unbound spec2 became a raw/reserved item");
        assert!(
            schema_state(&h, &schema_doc)
                .layout_rows
                .iter()
                .any(|meta| meta.raw && meta.reserved),
            "unbound row is shown as reserved/raw"
        );
    }
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    let _ = h.render();
    assert!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .schema("items")
            .unwrap()
            .layout("vanilla")
            .unwrap()
            .items
            .iter()
            .any(|item| item.field.as_deref() == Some("spec2"))
    );
    let spec2_row = schema_state(&h, &schema_doc)
        .layout_rows
        .iter()
        .position(|meta| meta.field.as_deref() == Some("spec2") && meta.depth == 0)
        .unwrap();
    send_schema(
        &mut h,
        crate::msg::SchemaMsg::LayoutCell {
            doc: schema_doc.clone(),
            row: spec2_row,
            col: crate::schema_doc::LAYOUT_COL_FIELD,
            text: "weight".into(),
        },
    );
    assert!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .schema("items")
            .unwrap()
            .layout("vanilla")
            .unwrap()
            .items
            .iter()
            .any(|item| item.field.as_deref() == Some("weight"))
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    let _ = h.render();
    let spec2_row = schema_state(&h, &schema_doc)
        .layout_rows
        .iter()
        .position(|meta| meta.field.as_deref() == Some("spec2") && meta.depth == 0)
        .unwrap();
    send_schema(
        &mut h,
        crate::msg::SchemaMsg::SelectLayoutItem {
            doc: schema_doc.clone(),
            row: spec2_row,
        },
    );
    send_schema(
        &mut h,
        crate::msg::SchemaMsg::LayoutCell {
            doc: schema_doc.clone(),
            row: spec2_row,
            col: crate::schema_doc::LAYOUT_COL_RESERVED,
            text: "true".into(),
        },
    );
    assert!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .schema("items")
            .unwrap()
            .field("spec2")
            .unwrap()
            .reserved
    );

    // Layout header magic and header items.
    tab(&mut h, &schema_doc, 3);
    send_schema(
        &mut h,
        crate::msg::SchemaMsg::LayoutHeaderMagic {
            doc: schema_doc.clone(),
            text: "EIF".into(),
        },
    );
    assert_eq!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .schema("items")
            .unwrap()
            .layout("vanilla")
            .unwrap()
            .header
            .magic
            .as_deref(),
        Some("EIF")
    );
    let header_len = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .schema("items")
        .unwrap()
        .layout("vanilla")
        .unwrap()
        .header
        .items
        .len();
    send_schema(
        &mut h,
        crate::msg::SchemaMsg::HeaderAdd {
            doc: schema_doc.clone(),
        },
    );
    assert_eq!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .schema("items")
            .unwrap()
            .layout("vanilla")
            .unwrap()
            .header
            .items
            .len(),
        header_len + 1
    );
    let new_row = header_len;
    send_schema(
        &mut h,
        crate::msg::SchemaMsg::HeaderCell {
            doc: schema_doc.clone(),
            row: new_row,
            col: 0,
            text: "version".into(),
        },
    );
    send_schema(
        &mut h,
        crate::msg::SchemaMsg::HeaderCell {
            doc: schema_doc.clone(),
            row: new_row,
            col: 1,
            text: "byte".into(),
        },
    );
    send_schema(
        &mut h,
        crate::msg::SchemaMsg::HeaderCell {
            doc: schema_doc.clone(),
            row: new_row,
            col: 2,
            text: "extra".into(),
        },
    );
    {
        let open = h.app().open.as_ref().unwrap();
        let item = &open
            .project
            .schema("items")
            .unwrap()
            .layout("vanilla")
            .unwrap()
            .header
            .items[new_row];
        assert_eq!(item.role, eostudio_core::schema::HeaderRole::Version);
        assert_eq!(item.encoding, eostudio_core::schema::ScalarEncoding::Byte);
        assert_eq!(item.name.as_deref(), Some("extra"));
    }

    // List default edited as TOML in the detail form; parse errors are shown.
    let shops_doc = DocKey::Schema("shops".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(shops_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    tab(&mut h, &shops_doc, 0);
    let trades_row = field_row(&h, &shops_doc, "trades");
    send_schema(
        &mut h,
        crate::msg::SchemaMsg::SelectField {
            doc: shops_doc.clone(),
            row: trades_row,
        },
    );
    send_schema(
        &mut h,
        crate::msg::SchemaMsg::FieldDetail {
            doc: shops_doc.clone(),
            key: crate::msg::SchemaDetailKey::Default,
            text: "[{ item_id = 0, buy_price = 10, sell_price = 5, max_amount = 3 }]".into(),
        },
    );
    {
        let open = h.app().open.as_ref().unwrap();
        let field = open
            .project
            .schema("shops")
            .unwrap()
            .field("trades")
            .unwrap();
        let Some(eostudio_core::schema::DefaultValue::List(rows)) = &field.default else {
            panic!("list default set: {:?}", field.default);
        };
        assert_eq!(rows.len(), 1);
    }
    let default_edit =
        schema_state(&h, &shops_doc).detail_edits[crate::schema_doc::DETAIL_EDIT_DEFAULT];
    let before_text = h.ui()[default_edit].text().to_owned();
    assert!(
        before_text.contains("item_id = 0"),
        "full TOML default shown"
    );
    send_schema(
        &mut h,
        crate::msg::SchemaMsg::FieldDetail {
            doc: shops_doc.clone(),
            key: crate::msg::SchemaDetailKey::Default,
            text: "[".into(),
        },
    );
    let status = h.app().status;
    let message = h.ui()[status]
        .text(crate::shell::status::MESSAGE)
        .unwrap_or_default()
        .to_owned();
    assert!(
        message.contains("Invalid value") && message.contains("TOML"),
        "parse error shown: {message}"
    );

    // Restore a valid default so the status bar is clean for the screenshot.
    send_schema(
        &mut h,
        crate::msg::SchemaMsg::FieldDetail {
            doc: shops_doc.clone(),
            key: crate::msg::SchemaDetailKey::Default,
            text: "[]".into(),
        },
    );

    // Screenshot: Layouts tab with header editor and spec2 selected/reserved.
    h.send(Msg::Document(DocumentMsg::Activate(schema_doc.clone())));
    let _ = h.render();
    tab(&mut h, &schema_doc, 3);
    let spec2_row = schema_state(&h, &schema_doc)
        .layout_rows
        .iter()
        .position(|meta| meta.field.as_deref() == Some("spec2") && meta.depth == 0)
        .unwrap();
    send_schema(
        &mut h,
        crate::msg::SchemaMsg::SelectLayoutItem {
            doc: schema_doc.clone(),
            row: spec2_row,
        },
    );
    save_app_screenshot(&mut h, "m5-f-layout-binding.png");
    assert!(schema_state(&h, &schema_doc).selected_layout_item.is_some());
}

fn build_legacy_attrs_project(dir: &std::path::Path) {
    fs::create_dir_all(dir).expect("create project dir");
    let root = dir.to_string_lossy().into_owned();
    let mut project = Project::from_preset("0.3.x", "Schema Update Dialog").expect("preset");
    let mut items = project.schema("items").expect("items schema").clone();
    items
        .enums
        .get_mut("ItemType")
        .expect("ItemType enum")
        .attrs
        .clear();
    let source = items.to_toml().into_bytes();
    let schema = items.clone();
    project.schemas.insert("items".to_owned(), items);
    project.schema_files.insert("items".to_owned(), source);
    let mut blade = blank_record(&schema);
    blade.insert("name".into(), Value::Str("Legacy Blade".into()));
    blade.insert("type".into(), Value::Enum("Weapon".into()));
    let key = Key::new("legacy_blade").expect("key");
    project.insert_record("items", key, blade);
    project.save(&NativeFs, &root).expect("save project");
}

#[test]
fn fb_import_schema_update_dialog_applies_and_undoes() {
    let temp = TempDir::new("fb-schema-update-dialog");
    let project_dir = temp.path.join("project");
    build_legacy_attrs_project(&project_dir);
    let (_guard, mut h) = launch(project_dir, 1100, 720);
    let _ = h.render();

    h.send(Msg::Menu(crate::msg::MenuMsg::UpdateSchemas));
    let _ = h.render();
    let _ = h.render();
    let (ok, preset_combo, summary_handle, attrs_count) = {
        let dialog = h
            .app()
            .schema_update_dialog
            .as_ref()
            .expect("Schema update dialog opens");
        let attrs = dialog
            .plan
            .items
            .iter()
            .filter(|item| item.category == "Attributes" && item.additive)
            .count();
        (dialog.ok, dialog.preset_combo, dialog.summary, attrs)
    };
    let summary = h.ui()[summary_handle].caption().to_owned();
    assert!(
        attrs_count >= 10,
        "item type attributes listed: {attrs_count}"
    );
    assert!(
        summary.contains("changes selected in Items") && summary.contains("EO 0.3.x (default)"),
        "summary reports selected changes with the preset label: {summary}"
    );
    assert!(h.ui()[preset_combo].is_enabled(), "preset combo is usable");
    let target = eostudio_core::schema::presets::load_table("0.3.x", "items").expect("preset");
    let expected_toml = target.to_toml();
    save_app_screenshot(&mut h, "fb-import-schema-update.png");
    assert!(h.ui()[ok].is_enabled(), "Apply Selected enabled");
    h.click_widget(ok);
    let _ = h.render();
    let _ = h.render();
    assert!(
        h.app().schema_update_dialog.is_none(),
        "dialog closes after applying"
    );
    {
        let open = h.app().open.as_ref().expect("project open");
        let items = open.project.schema("items").expect("items schema");
        assert_eq!(items.to_toml(), expected_toml, "schema updated from preset");
        let record = open
            .project
            .tables
            .get("items")
            .and_then(|records| records.values().next())
            .expect("legacy item record");
        assert_eq!(
            record.get("type"),
            Some(&Value::Enum("Weapon".into())),
            "record preserved through schema update"
        );
    }
    assert!(
        h.app().output_lines.iter().any(|line| {
            line.contains("Updated Items schema from EO 0.3.x (default)")
                && line.contains("changes selected")
        }),
        "schema update logged to Output"
    );
    h.send(Msg::Menu(crate::msg::MenuMsg::Undo));
    let _ = h.render();
    let _ = h.render();
    {
        let open = h.app().open.as_ref().expect("project open after undo");
        let items = open.project.schema("items").expect("items schema");
        assert!(
            items
                .enum_def("ItemType")
                .expect("ItemType")
                .attrs
                .is_empty(),
            "undo restores the old schema"
        );
    }
}

#[test]
fn fb5_schema_update_check_all_uncheck_all_and_apply_all_in_one_undo() {
    let temp = TempDir::new("fb5-schema-update-all");
    let project_dir = temp.path.join("project");
    build_legacy_attrs_project(&project_dir);
    let (_guard, mut h) = launch(project_dir, 1100, 720);
    let _ = h.render();

    h.send(Msg::Menu(crate::msg::MenuMsg::UpdateSchemas));
    let _ = h.render();
    let _ = h.render();
    let (check_all, uncheck_all, apply_all, total, first_check, summary) = {
        let dialog = h
            .app()
            .schema_update_dialog
            .as_ref()
            .expect("Schema update dialog opens");
        let first_check = *dialog.checks.first().expect("at least one check box");
        (
            dialog.check_all,
            dialog.uncheck_all,
            dialog.apply_all,
            dialog.plan.items.len(),
            first_check,
            dialog.summary,
        )
    };
    assert!(
        total >= 10,
        "legacy project has many pending changes: {total}"
    );
    assert!(h.ui()[check_all].is_enabled());
    assert!(h.ui()[uncheck_all].is_enabled());
    assert!(h.ui()[apply_all].is_enabled());

    h.click_widget(uncheck_all);
    let _ = h.render();
    let (all_unchecked, handles, ok, apply_all_now) = {
        let dialog = h
            .app()
            .schema_update_dialog
            .as_ref()
            .expect("dialog stays open");
        (
            dialog.selected.iter().all(|selected| !*selected),
            dialog.checks.clone(),
            dialog.ok,
            dialog.apply_all,
        )
    };
    assert!(all_unchecked);
    assert!(
        handles.iter().all(|check| !h.ui()[*check].is_checked()),
        "Uncheck All clears every check box"
    );
    let text = h.ui()[summary].caption().to_owned();
    assert!(text.starts_with(&format!("0 of {total}")), "{text}");
    assert!(!h.ui()[ok].is_enabled(), "Apply Selected disabled");
    assert!(
        h.ui()[apply_all_now].is_enabled(),
        "Apply All stays enabled"
    );

    h.click_widget(check_all);
    let _ = h.render();
    let (all_checked, handles, ok) = {
        let dialog = h
            .app()
            .schema_update_dialog
            .as_ref()
            .expect("dialog stays open");
        (
            dialog.selected.iter().all(|selected| *selected),
            dialog.checks.clone(),
            dialog.ok,
        )
    };
    assert!(all_checked);
    assert!(
        handles.iter().all(|check| h.ui()[*check].is_checked()),
        "Check All checks every check box"
    );
    let text = h.ui()[summary].caption().to_owned();
    assert!(text.starts_with(&format!("{total} of {total}")), "{text}");
    assert!(h.ui()[ok].is_enabled());
    let _ = first_check;

    // Uncheck one change, then Apply All: every pending change is applied in
    // one step and one undo reverts all of them.
    h.send(Msg::Work(
        crate::dialogs::messages::WorkMsg::SchemaUpdateToggle(0, false),
    ));
    let _ = h.render();
    {
        let dialog = h
            .app()
            .schema_update_dialog
            .as_ref()
            .expect("dialog stays open");
        assert!(!dialog.selected[0], "one change is unchecked");
    }
    h.click_widget(apply_all);
    let _ = h.render();
    let _ = h.render();
    assert!(
        h.app().schema_update_dialog.is_none(),
        "dialog closes after Apply All"
    );
    let target = eostudio_core::schema::presets::load_table("0.3.x", "items").expect("preset");
    {
        let open = h.app().open.as_ref().expect("project open");
        let items = open.project.schema("items").expect("items schema");
        assert_eq!(
            items.to_toml(),
            target.to_toml(),
            "Apply All applied every change"
        );
        let record = open
            .project
            .tables
            .get("items")
            .and_then(|records| records.values().next())
            .expect("legacy item record");
        assert_eq!(record.get("type"), Some(&Value::Enum("Weapon".into())));
    }
    h.send(Msg::Menu(crate::msg::MenuMsg::Undo));
    let _ = h.render();
    let _ = h.render();
    {
        let open = h.app().open.as_ref().expect("project open after one undo");
        let items = open.project.schema("items").expect("items schema");
        assert!(
            items
                .enum_def("ItemType")
                .expect("ItemType")
                .attrs
                .is_empty(),
            "one undo reverts the whole Apply All operation"
        );
    }
}

#[test]
fn fb5_nosim_schema_update_plain_descriptions_and_tooltips() {
    let temp = TempDir::new("fb5-nosim-schema-plain");
    let project_dir = temp.path.join("project");
    build_legacy_attrs_project(&project_dir);
    let (_guard, mut h) = launch(project_dir, 1100, 720);
    let _ = h.render();

    h.send(Msg::Menu(crate::msg::MenuMsg::UpdateSchemas));
    let _ = h.render();
    let _ = h.render();
    let (checks, headings) = {
        let dialog = h
            .app()
            .schema_update_dialog
            .as_ref()
            .expect("Schema update dialog opens");
        (dialog.checks.clone(), dialog.headings.clone())
    };
    let heading_texts: Vec<String> = headings
        .iter()
        .map(|handle| h.ui()[*handle].caption().to_owned())
        .collect();
    assert_eq!(
        heading_texts,
        vec!["Items".to_owned(), "Settings".to_owned()],
        "changes are grouped by table and kind with plain headings"
    );
    let captions: Vec<String> = checks
        .iter()
        .map(|handle| h.ui()[*handle].caption().to_owned())
        .collect();
    let expected = "Item type Accessory: new setting Equipment slot = Accessory";
    let index = captions
        .iter()
        .position(|caption| caption == expected)
        .unwrap_or_else(|| panic!("plain attribute description missing: {captions:?}"));
    let hint = h.ui()[checks[index]].hint_text().to_owned();
    assert!(
        hint.contains("Add attribute `Accessory.equip_slot` (accessory) on enum `ItemType`"),
        "row tooltip keeps the raw detail: {hint}"
    );
    for caption in &captions {
        assert!(
            !caption.contains('`')
                && !caption.contains("ItemType")
                && !caption.contains("equip_slot"),
            "caption is plain language without code identifiers: {caption}"
        );
    }
}

#[test]
fn fb5_nosim_fresh_import_schema_update_has_no_changes() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!(
            "skipping fb5_nosim_fresh_import_schema_update_has_no_changes: test data is missing"
        );
        return;
    };
    let temp = TempDir::new("fb5-nosim-fresh-schema");
    let project_dir = temp.path.join("project");
    real_import_test_project(&server, &project_dir);
    let (_guard, mut h) = launch(project_dir, 1100, 720);
    let _ = h.render();
    h.send(Msg::Menu(crate::msg::MenuMsg::UpdateSchemas));
    let _ = h.render();
    let _ = h.render();
    let (items_len, summary_handle) = {
        let dialog = h
            .app()
            .schema_update_dialog
            .as_ref()
            .expect("Schema update dialog opens");
        assert!(
            dialog.plan.items.is_empty(),
            "fresh import has no pending changes vs its own preset: {:?}",
            dialog.plan.items
        );
        (dialog.plan.items.len(), dialog.summary)
    };
    assert_eq!(items_len, 0);
    let summary = h.ui()[summary_handle].caption().to_owned();
    assert!(
        summary.contains("No differences from EO 0.0.28 (vanilla)"),
        "empty dialog summary: {summary}"
    );
}

#[test]
#[ignore = "fb5-nosim screen review screenshots (run with --ignored)"]
fn fb5_nosim_schema_update_screenshots() {
    for (width, height) in [(1024, 768), (1920, 1080)] {
        let temp = TempDir::new(&format!("fb5-nosim-schema-shots-{width}"));
        let project_dir = temp.path.join("project");
        build_legacy_attrs_project(&project_dir);
        let (_guard, mut h) = launch(project_dir, width, height);
        let _ = h.render();
        h.send(Msg::Menu(crate::msg::MenuMsg::UpdateSchemas));
        let _ = h.render();
        let _ = h.render();
        save_app_screenshot(
            &mut h,
            &format!("fb5-nosim-schema-update-{width}x{height}.png"),
        );
    }
}

#[test]
#[ignore = "fb5 records feedback screenshots (writes PNGs to target/review; run with --ignored)"]
fn fb5_records_schema_update_screenshots() {
    for (width, height) in [(1024, 768), (1920, 1080)] {
        let temp = TempDir::new(&format!("fb5-records-schema-shots-{width}"));
        let project_dir = temp.path.join("project");
        build_legacy_attrs_project(&project_dir);
        let (_guard, mut h) = launch(project_dir, width, height);
        let _ = h.render();
        h.send(Msg::Menu(crate::msg::MenuMsg::UpdateSchemas));
        let _ = h.render();
        let _ = h.render();
        let check_all = h
            .app()
            .schema_update_dialog
            .as_ref()
            .expect("dialog open")
            .check_all;
        h.click_widget(check_all);
        let _ = h.render();
        save_app_screenshot(
            &mut h,
            &format!("fb5-records-schema-update-{width}x{height}.png"),
        );
    }
}

#[test]
fn w3_schema_update_plain_wording_warnings_and_values() {
    let temp = TempDir::new("w3-schema-update");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&project_dir).expect("create project dir");
    let root = project_dir.to_string_lossy().into_owned();
    let mut project = Project::from_preset("0.3.x", "W3 Schema").expect("preset");
    let mut spells = project.schema("spells").expect("spells schema").clone();
    // Missing from the project: the preset adds Discover (3).
    spells
        .enums
        .get_mut("SkillType")
        .expect("SkillType")
        .values
        .shift_remove("Discover");
    // Extra in the project: the preset removes it.
    spells
        .enums
        .get_mut("SkillType")
        .expect("SkillType")
        .values
        .insert("LegacyOnly".to_owned(), 9);
    // Harmless label change.
    if let Some(field) = spells.fields.iter_mut().find(|field| field.name == "type") {
        field.hints.label = Some("Old Type".to_owned());
    }
    let source = spells.to_toml().into_bytes();
    project.schemas.insert("spells".to_owned(), spells);
    project.schema_files.insert("spells".to_owned(), source);
    project.save(&NativeFs, &root).expect("save project");

    let (_guard, mut h) = launch(project_dir, 1100, 720);
    let _ = h.render();
    h.send(Msg::Menu(crate::msg::MenuMsg::UpdateSchemas));
    let _ = h.render();
    let _ = h.render();
    let (preset_combo, summary, checks, headings) = {
        let dialog = h
            .app()
            .schema_update_dialog
            .as_ref()
            .expect("Schema update dialog opens");
        (
            dialog.preset_combo,
            dialog.summary,
            dialog.checks.clone(),
            dialog.headings.clone(),
        )
    };
    assert_eq!(h.ui()[preset_combo].text(), "EO 0.3.x (default)");
    let summary_text = h.ui()[summary].caption().to_owned();
    assert!(
        summary_text.contains("changes selected in Spells")
            && summary_text.contains("EO 0.3.x (default)"),
        "preset name is consistent and plurals are correct: {summary_text}"
    );
    assert!(
        !summary_text.contains("(s)"),
        "no '(s)' plurals in summary: {summary_text}"
    );
    let captions: Vec<String> = checks
        .iter()
        .map(|check| h.ui()[*check].caption().to_owned())
        .collect();
    let discover = captions
        .iter()
        .position(|caption| caption == "Skill type: new choice Discover")
        .unwrap_or_else(|| panic!("plain new-choice caption missing: {captions:?}"));
    assert!(
        !captions[discover].contains("(3)"),
        "raw enum value moves to the tooltip: {:?}",
        captions[discover]
    );
    let hints = captions
        .iter()
        .position(|caption| caption.starts_with("Update labels and help for "))
        .unwrap_or_else(|| panic!("hints caption missing: {captions:?}"));
    assert!(
        h.ui()[checks[hints]].is_checked(),
        "a label/help change is checked by default"
    );
    assert!(
        !captions[hints].contains("remove") && !captions[hints].contains("alter"),
        "a label change has no data-loss warning: {:?}",
        captions[hints]
    );
    let remove = captions
        .iter()
        .position(|caption| caption.contains("remove choice"))
        .unwrap_or_else(|| panic!("remove-choice caption missing: {captions:?}"));
    assert!(
        captions[remove].contains("removes a choice records may use"),
        "a real removal carries an accurate data warning: {:?}",
        captions[remove]
    );
    assert!(
        !h.ui()[checks[remove]].is_checked(),
        "a removal is unchecked by default"
    );
    let _ = headings;
    let mut visible_buttons: Vec<String> = Vec::new();
    for button in h.widgets::<Button<Msg>>() {
        if h.widget_rect(button).is_some() {
            visible_buttons.push(h.ui()[button].caption().replace('&', ""));
        }
    }
    assert!(
        visible_buttons
            .iter()
            .any(|caption| caption == "Apply Selected"),
        "Apply Selected is present: {visible_buttons:?}"
    );
    assert!(
        visible_buttons.iter().any(|caption| caption == "Cancel"),
        "Cancel is present: {visible_buttons:?}"
    );
    let _ = (preset_combo, summary, checks, headings);
}

// ---------------------------------------------------------------------------
// W8: schema editor tabs fit 1024x768 and 1920x1080, stretch their grids,
// keep Add/Remove with their grids, list enum flags, and show plain encoding
// descriptions with raw syntax in tooltips.
// ---------------------------------------------------------------------------

fn schema_grid_visible_rows(
    h: &mut Harness<App>,
    grid: bevel::Handle<bevel::Grid<crate::msg::Msg>>,
    rect: bevel::Rect,
) -> i32 {
    let metrics = h.ui().theme_metrics();
    let border = metrics.field_border.max(0) * 2;
    let row_h = h.ui()[grid].get_row_height(0).max(1);
    let inner = (rect.height - border).max(0);
    ((inner - row_h).max(0) / row_h).max(0)
}

fn assert_schema_grid_fits(
    h: &mut Harness<App>,
    label: &str,
    grid: bevel::Handle<bevel::Grid<crate::msg::Msg>>,
    rect: bevel::Rect,
) {
    let metrics = h.ui().theme_metrics();
    let border = metrics.field_border.max(0) * 2;
    let rows = h.ui()[grid].rows() as i32;
    let row_h = h.ui()[grid].get_row_height(0).max(1);
    assert_eq!(
        row_h,
        crate::list_style::TEXT_ROW_HEIGHT,
        "{label}: schema grids share the single-line text row height"
    );
    let inner_h = (rect.height - border).max(0);
    let vbar = rows * row_h > (inner_h - row_h).max(0);
    let usable = rect.width
        - border
        - if vbar {
            metrics.scrollbar_size.max(0)
        } else {
            0
        };
    let columns: Vec<(String, i32)> = h.ui()[grid]
        .columns()
        .iter()
        .map(|column| (column.caption().to_owned(), column.get_width()))
        .collect();
    let mut total = 0;
    for (index, (caption, width)) in columns.iter().enumerate() {
        let needed = h.ui().text_size(caption, false).width + 13;
        assert!(
            *width >= needed,
            "{label}: column {index} {caption:?} header is clipped: {width} < {needed}"
        );
        total += *width;
    }
    let widths: Vec<i32> = columns.iter().map(|(_, width)| *width).collect();
    assert!(
        total <= usable + 1,
        "{label}: grid has a horizontal scrollbar: {total} > {usable} ({widths:?})"
    );
    assert!(
        total + 1 >= usable,
        "{label}: grid columns do not stretch to the pane: {total} < {usable} ({widths:?})"
    );
}

fn assert_widget_in_scroll(label: &str, handle_rect: bevel::Rect, scroll_rect: bevel::Rect) {
    assert!(
        handle_rect.x >= scroll_rect.x
            && handle_rect.y >= scroll_rect.y
            && handle_rect.right() <= scroll_rect.right()
            && handle_rect.bottom() <= scroll_rect.bottom(),
        "{label}: {handle_rect:?} is outside the tab scroll box {scroll_rect:?}"
    );
}

fn assert_grid_buttons_with_grid(
    label: &str,
    grid_rect: bevel::Rect,
    button_rects: &[bevel::Rect],
) {
    for (index, button_rect) in button_rects.iter().enumerate() {
        let gap = grid_rect.y - button_rect.bottom();
        assert!(
            (0..=44).contains(&gap),
            "{label}: button {index} {button_rect:?} is not next to its grid {grid_rect:?}"
        );
        assert!(
            button_rect.x >= grid_rect.x - 8 && button_rect.right() <= grid_rect.right() + 8,
            "{label}: button {index} {button_rect:?} is not horizontally with its grid {grid_rect:?}"
        );
    }
}

#[test]
fn w8_schema_tabs_fit_with_rows_and_plain_labels_at_both_sizes() {
    for (width, height) in [(1024i32, 768i32), (1920, 1080)] {
        let label = format!("{width}x{height}");
        let temp = TempDir::new(&format!("w8-schema-{width}"));
        let project_dir = temp.path.join("project");
        build_schema_project(&project_dir);
        let (_guard, mut h) = launch(project_dir, width, height);
        let doc = open_schema(&mut h);

        // ---- Fields tab ----
        tab(&mut h, &doc, 0);
        let spec2_row = field_row(&h, &doc, "spec2");
        send_schema(
            &mut h,
            crate::msg::SchemaMsg::SelectField {
                doc: doc.clone(),
                row: spec2_row,
            },
        );
        let (
            scroll,
            scroll_rect,
            fields_grid,
            grid_rect,
            add_btn,
            remove_btn,
            desc_edit,
            detail_scroll,
            cases_label,
            cases_grid,
        ) = {
            let state = schema_state(&h, &doc);
            (
                state.scrolls[crate::schema_doc::TAB_FIELDS],
                h.widget_rect(state.scrolls[crate::schema_doc::TAB_FIELDS])
                    .expect("fields scroll visible"),
                state.fields_grid,
                h.widget_rect(state.fields_grid)
                    .expect("fields grid visible"),
                state.add_field_btn,
                state.remove_field_btn,
                state.description_edit,
                state.detail_scroll,
                state.cases_label,
                state.cases_grid,
            )
        };
        let _ = scroll;
        let visible = schema_grid_visible_rows(&mut h, fields_grid, grid_rect);
        if width == 1024 {
            assert!(
                visible >= 8,
                "{label}: Fields grid shows {visible} rows, expected at least 8 ({grid_rect:?})"
            );
        } else {
            assert!(
                visible > 8,
                "{label}: Fields grid stretches at 1920: only {visible} rows ({grid_rect:?})"
            );
        }
        assert_schema_grid_fits(&mut h, &format!("{label} fields"), fields_grid, grid_rect);
        if width == 1024 {
            assert!(
                grid_rect.width >= scroll_rect.width - 32,
                "{label}: Fields grid does not stretch: {grid_rect:?} in {scroll_rect:?}"
            );
        } else {
            let detail_rect = h.widget_rect(detail_scroll).expect("detail scroll");
            assert!(
                grid_rect.width >= scroll_rect.width / 2 && detail_rect.x > grid_rect.right(),
                "{label}: Fields grid stretches beside the details: {grid_rect:?} / {detail_rect:?}"
            );
        }
        let add_rect = h.widget_rect(add_btn).expect("Add Field");
        let remove_rect = h.widget_rect(remove_btn).expect("Remove Field");
        let desc_rect = h.widget_rect(desc_edit).expect("Description");
        assert_grid_buttons_with_grid(label.as_str(), grid_rect, &[add_rect, remove_rect]);
        for (name, rect) in [
            ("Add Field", add_rect),
            ("Remove Field", remove_rect),
            ("Description", desc_rect),
            ("Fields grid", grid_rect),
            (
                "Field details",
                h.widget_rect(detail_scroll).expect("detail scroll"),
            ),
        ] {
            assert_widget_in_scroll(&format!("{label} {name}"), rect, scroll_rect);
        }
        assert_eq!(
            h.ui()[cases_label].caption(),
            "Cases of spec2 (2)",
            "{label}: cases caption names the selected field"
        );
        save_app_screenshot(
            &mut h,
            &format!("w8-editors-schema-fields-{width}x{height}.png"),
        );
        // Cases are reachable inside the field-details scroller at 1024 too.
        h.ui()[detail_scroll].scroll_to(bevel::Point::new(0, 100_000));
        let _ = h.render();
        let detail_rect = h.widget_rect(detail_scroll).expect("detail scroll");
        let cases_label_rect = h.widget_rect(cases_label).expect("cases label");
        let cases_grid_rect = h.widget_rect(cases_grid).expect("cases grid");
        assert!(
            cases_label_rect.y >= detail_rect.y
                && cases_label_rect.bottom() <= detail_rect.bottom(),
            "{label}: cases caption is reachable in the details scroller: {cases_label_rect:?} in {detail_rect:?}"
        );
        assert!(
            cases_grid_rect.bottom() <= detail_rect.bottom() + 2
                && cases_grid_rect.y >= detail_rect.y,
            "{label}: cases grid is reachable in the details scroller: {cases_grid_rect:?} in {detail_rect:?}"
        );
        h.ui()[detail_scroll].scroll_to(bevel::Point::new(0, 0));
        let _ = h.render();

        // ---- Enums tab ----
        tab(&mut h, &doc, 2);
        let item_type_row = schema_state(&h, &doc)
            .enum_names
            .iter()
            .position(|name| name == "ItemType")
            .expect("ItemType choice list");
        send_schema(
            &mut h,
            crate::msg::SchemaMsg::SelectEnum {
                doc: doc.clone(),
                row: item_type_row,
            },
        );
        let armor_row = schema_state(&h, &doc)
            .enum_values
            .iter()
            .position(|(name, _)| name == "Armor")
            .expect("Armor value");
        send_schema(
            &mut h,
            crate::msg::SchemaMsg::SelectEnumValue {
                doc: doc.clone(),
                row: armor_row,
            },
        );
        let (
            scroll,
            scroll_rect,
            values_grid,
            grid_rect,
            flags_list,
            flags_label,
            add_value,
            remove_value,
            add_flag,
            remove_flag,
            add_attr,
            remove_attr,
            attrs_grid,
        ) = {
            let state = schema_state(&h, &doc);
            (
                state.scrolls[crate::schema_doc::TAB_ENUMS],
                h.widget_rect(state.scrolls[crate::schema_doc::TAB_ENUMS])
                    .expect("enums scroll visible"),
                state.values_grid,
                h.widget_rect(state.values_grid)
                    .expect("values grid visible"),
                state.flags_list,
                state.flags_label,
                state.add_value_btn,
                state.remove_value_btn,
                state.add_flag_btn,
                state.remove_flag_btn,
                state.add_attr_btn,
                state.remove_attr_btn,
                state.attrs_grid,
            )
        };
        let _ = scroll;
        let visible = schema_grid_visible_rows(&mut h, values_grid, grid_rect);
        if width == 1024 {
            assert!(
                visible >= 8,
                "{label}: Enums values grid shows {visible} rows, expected at least 8 ({grid_rect:?})"
            );
        } else {
            assert!(
                visible > 8,
                "{label}: Enums values grid stretches at 1920: only {visible} rows"
            );
        }
        assert_schema_grid_fits(
            &mut h,
            &format!("{label} enum values"),
            values_grid,
            grid_rect,
        );
        assert!(
            grid_rect.width >= scroll_rect.width - 32,
            "{label}: Enums values grid does not stretch: {grid_rect:?} in {scroll_rect:?}"
        );
        let flags_rect = h.widget_rect(flags_list).expect("flags list");
        let flags_label_rect = h.widget_rect(flags_label).expect("flags label");
        let attrs_rect = h.widget_rect(attrs_grid).expect("attributes grid");
        let add_value_rect = h.widget_rect(add_value).expect("Add Value");
        let remove_value_rect = h.widget_rect(remove_value).expect("Remove Value");
        let add_flag_rect = h.widget_rect(add_flag).expect("Add Flag");
        let remove_flag_rect = h.widget_rect(remove_flag).expect("Remove Flag");
        let add_attr_rect = h.widget_rect(add_attr).expect("Add Attribute");
        let remove_attr_rect = h.widget_rect(remove_attr).expect("Remove Attribute");
        assert_grid_buttons_with_grid(
            &format!("{label} enum values"),
            grid_rect,
            &[add_value_rect, remove_value_rect],
        );
        // Flag controls sit under the list of existing flags.
        for (name, rect) in [
            ("flags list", flags_rect),
            ("Add Flag", add_flag_rect),
            ("Remove Flag", remove_flag_rect),
        ] {
            assert!(
                rect.y >= flags_label_rect.y && rect.bottom() <= scroll_rect.bottom(),
                "{label}: {name} {rect:?} is below/above the flags section in {scroll_rect:?}"
            );
        }
        assert!(
            add_flag_rect.y >= flags_rect.bottom() && add_flag_rect.y - flags_rect.bottom() <= 24,
            "{label}: Add Flag is not next to the flag list: {add_flag_rect:?} / {flags_rect:?}"
        );
        assert!(
            add_attr_rect.y >= attrs_rect.bottom() - 1
                && remove_attr_rect.y >= attrs_rect.bottom() - 1,
            "{label}: attribute buttons are not with the attributes grid: {add_attr_rect:?} {attrs_rect:?}"
        );
        for (name, rect) in [
            ("Values grid", grid_rect),
            ("Flags list", flags_rect),
            ("Attributes grid", attrs_rect),
            ("Add Value", add_value_rect),
            ("Remove Value", remove_value_rect),
            ("Add Flag", add_flag_rect),
            ("Remove Flag", remove_flag_rect),
            ("Add Attribute", add_attr_rect),
            ("Remove Attribute", remove_attr_rect),
        ] {
            assert_widget_in_scroll(&format!("{label} {name}"), rect, scroll_rect);
        }
        let flag_items = h.ui()[flags_list].len();
        assert_eq!(flag_items, 2, "{label}: ItemType lists its existing flags");
        let flag_texts: Vec<String> = (0..flag_items)
            .map(|row| h.ui()[flags_list].text(row))
            .collect();
        assert!(
            flag_texts.iter().any(|text| text == "equippable")
                && flag_texts.iter().any(|text| text == "key"),
            "{label}: flag list names existing flags: {flag_texts:?}"
        );
        assert_eq!(
            h.ui()[flags_label].caption(),
            "Flags (2)",
            "{label}: flags caption counts existing flags"
        );
        let armor_value_row = schema_state(&h, &doc)
            .enum_values
            .iter()
            .position(|(name, _)| name == "Armor")
            .expect("Armor value row");
        assert_eq!(
            h.ui()[values_grid].cell(armor_value_row, 2),
            "true",
            "{label}: flag checkbox columns stay usable next to the flag list"
        );
        save_app_screenshot(
            &mut h,
            &format!("w8-editors-schema-enums-{width}x{height}.png"),
        );
        // Add a flag through the controls, list it, select it, and remove it.
        send_schema(
            &mut h,
            crate::msg::SchemaMsg::NewFlag {
                doc: doc.clone(),
                text: "w8_test_flag".into(),
            },
        );
        send_schema(
            &mut h,
            crate::msg::SchemaMsg::AddEnumFlag { doc: doc.clone() },
        );
        assert_eq!(
            h.ui()[flags_list].len(),
            3,
            "{label}: adding a flag updates the visible flag list"
        );
        assert_eq!(
            schema_state(&h, &doc).selected_flag.as_deref(),
            Some("w8_test_flag"),
            "{label}: the added flag is selected in the list"
        );
        send_schema(
            &mut h,
            crate::msg::SchemaMsg::RemoveEnumFlag { doc: doc.clone() },
        );
        assert_eq!(
            h.ui()[flags_list].len(),
            2,
            "{label}: removing the selected flag updates the list"
        );

        // ---- File Layouts tab ----
        tab(&mut h, &doc, 3);
        let spec2_layout_row = schema_state(&h, &doc)
            .layout_rows
            .iter()
            .position(|meta| meta.field.as_deref() == Some("spec2") && meta.depth == 0)
            .expect("spec2 layout row");
        send_schema(
            &mut h,
            crate::msg::SchemaMsg::SelectLayoutItem {
                doc: doc.clone(),
                row: spec2_layout_row,
            },
        );
        let (
            scroll,
            scroll_rect,
            layout_grid,
            grid_rect,
            header_grid,
            header_rect,
            combo,
            summary,
            up_btn,
            down_btn,
            insert_btn,
            remove_layout_btn,
            add_header_btn,
            remove_header_btn,
            magic_edit,
            header_label,
        ) = {
            let state = schema_state(&h, &doc);
            (
                state.scrolls[crate::schema_doc::TAB_LAYOUTS],
                h.widget_rect(state.scrolls[crate::schema_doc::TAB_LAYOUTS])
                    .expect("layouts scroll visible"),
                state.layout_grid,
                h.widget_rect(state.layout_grid)
                    .expect("layout grid visible"),
                state.layout_header_grid,
                h.widget_rect(state.layout_header_grid)
                    .expect("header grid visible"),
                state.layout_combo,
                state.layout_summary,
                state.layout_up_btn,
                state.layout_down_btn,
                state.layout_insert_btn,
                state.layout_remove_btn,
                state.layout_header_add_btn,
                state.layout_header_remove_btn,
                state.layout_header_magic_edit,
                state.layout_header_label,
            )
        };
        let _ = scroll;
        let visible = schema_grid_visible_rows(&mut h, layout_grid, grid_rect);
        if width == 1024 {
            assert!(
                visible >= 8,
                "{label}: File Layouts grid shows {visible} rows, expected at least 8 ({grid_rect:?})"
            );
        } else {
            assert!(
                visible > 8,
                "{label}: File Layouts grid stretches at 1920: only {visible} rows"
            );
        }
        let header_visible = schema_grid_visible_rows(&mut h, header_grid, header_rect);
        assert!(
            header_visible >= 4,
            "{label}: File Header grid shows {header_visible} rows, expected at least 4 ({header_rect:?})"
        );
        assert_schema_grid_fits(
            &mut h,
            &format!("{label} file layouts"),
            layout_grid,
            grid_rect,
        );
        assert_schema_grid_fits(
            &mut h,
            &format!("{label} file header"),
            header_grid,
            header_rect,
        );
        assert!(
            grid_rect.width >= scroll_rect.width - 32,
            "{label}: File Layouts grid does not stretch: {grid_rect:?} in {scroll_rect:?}"
        );
        assert_eq!(
            h.ui()[combo].text(),
            "Vanilla (EO 0.0.28)",
            "{label}: layout picker shows a plain display name"
        );
        let summary_text = h.ui()[summary].caption().to_owned();
        assert!(
            !summary_text.contains("(s)")
                && !summary_text.contains("magic")
                && summary_text.contains("layout entries")
                && summary_text.contains("header entries"),
            "{label}: layout summary is plain and plural: {summary_text:?}"
        );
        assert_eq!(h.ui()[header_label].caption(), "File Header");
        let up_rect = h.widget_rect(up_btn).expect("Up");
        let down_rect = h.widget_rect(down_btn).expect("Down");
        let insert_rect = h.widget_rect(insert_btn).expect("Insert");
        let remove_rect = h.widget_rect(remove_layout_btn).expect("Remove layout");
        let add_header_rect = h.widget_rect(add_header_btn).expect("Add Header");
        let remove_header_rect = h.widget_rect(remove_header_btn).expect("Remove Header");
        let magic_rect = h.widget_rect(magic_edit).expect("Magic edit");
        assert_grid_buttons_with_grid(
            &format!("{label} layouts"),
            grid_rect,
            &[up_rect, down_rect, insert_rect, remove_rect],
        );
        assert!(
            add_header_rect.bottom() <= header_rect.y
                && header_rect.y - add_header_rect.bottom() <= 32
                && remove_header_rect.bottom() <= header_rect.y
                && magic_rect.right() <= scroll_rect.right() - 2,
            "{label}: header controls sit with the File Header grid: {header_rect:?} / {add_header_rect:?} / {magic_rect:?}"
        );
        for (name, rect) in [
            ("File Layouts grid", grid_rect),
            ("File Header grid", header_rect),
            ("Up", up_rect),
            ("Down", down_rect),
            ("Insert", insert_rect),
            ("Remove layout", remove_rect),
            ("Add Header", add_header_rect),
            ("Remove Header", remove_header_rect),
            ("Magic", magic_rect),
        ] {
            assert_widget_in_scroll(&format!("{label} {name}"), rect, scroll_rect);
        }
        // Visible encoding cells are plain; raw syntax lives in the tooltip.
        let layout_cells: Vec<(usize, String, String, Option<String>)> = (0..h.ui()[layout_grid]
            .rows())
            .map(|row| {
                let text = h.ui()[layout_grid].cell(row, crate::schema_doc::LAYOUT_COL_ENCODING);
                let hint = h.ui()[layout_grid]
                    .cell_hint(row, crate::schema_doc::LAYOUT_COL_ENCODING)
                    .map(str::to_owned);
                (row, text, hint.clone().unwrap_or_default(), hint)
            })
            .collect();
        for (row, text, _hint, hint) in &layout_cells {
            assert!(
                !text.contains("string(")
                    && !text.contains("length `")
                    && !text.contains("fixed_string")
                    && !text.contains('`'),
                "{label}: layout encoding cell {row} shows code syntax: {text:?}"
            );
            let shows_syntax = hint
                .as_deref()
                .is_some_and(|hint| !hint.is_empty() && hint != text);
            assert!(
                shows_syntax,
                "{label}: layout encoding cell {row} has no syntax tooltip: {hint:?}"
            );
        }
        let name_layout_row = schema_state(&h, &doc)
            .layout_rows
            .iter()
            .position(|meta| meta.field.as_deref() == Some("name") && meta.depth == 0)
            .expect("name layout item");
        assert_eq!(
            h.ui()[layout_grid].cell(name_layout_row, crate::schema_doc::LAYOUT_COL_ENCODING),
            "Text, length from name_length",
            "{label}: a string encoding reads as a plain description"
        );
        assert_eq!(
            h.ui()[layout_grid].cell_hint(name_layout_row, crate::schema_doc::LAYOUT_COL_ENCODING),
            Some("string(length `name_length`)"),
            "{label}: the encoding tooltip carries the raw syntax"
        );
        let name_header_row = 0;
        let header_role = h.ui()[header_grid].cell(name_header_row, 0);
        let header_encoding = h.ui()[header_grid].cell(name_header_row, 1);
        assert!(
            !header_role.contains('_') && header_encoding.to_lowercase().contains("number"),
            "{label}: header cells are plain: {header_role:?}, {header_encoding:?}"
        );
        save_app_screenshot(
            &mut h,
            &format!("w8-editors-schema-layouts-{width}x{height}.png"),
        );
    }
}

// ---------------------------------------------------------------------------
// r4-texts: Add Field dialog, dropdown cells, stored-in marker and retained
// invalid entries with their reason.
// ---------------------------------------------------------------------------

#[test]
fn r4_schema_add_field_dialog_dropdowns_not_exported_and_invalid_cells() {
    let temp = TempDir::new("r4-schema-add-field");
    let project_dir = temp.path.join("project");
    build_schema_project(&project_dir);
    let (_guard, mut h) = launch(project_dir, 1200, 780);
    let schema_doc = open_schema(&mut h);
    let fields_grid = schema_state(&h, &schema_doc).fields_grid;
    for (caption, index) in [
        ("Type", crate::schema_doc::FIELD_COL_TYPE),
        ("Group", crate::schema_doc::FIELD_COL_GROUP),
        ("Ref", crate::schema_doc::FIELD_COL_REF),
        ("Store in File", crate::schema_doc::FIELD_COL_STORED),
    ] {
        let column = &h.ui()[fields_grid].columns()[index];
        assert_eq!(column.caption(), caption);
        assert!(
            matches!(column.get_edit(), bevel::GridEdit::Combo(_)),
            "{caption} cells are drop-downs"
        );
    }

    let add_button = schema_state(&h, &schema_doc).add_field_btn;
    h.click_widget(add_button);
    let _ = h.render();
    let (
        label_edit,
        name_edit,
        type_combo,
        ok,
        store_warning,
        type_options,
        store_options,
        parent_options,
    ) = {
        let dialog = schema_state(&h, &schema_doc)
            .add_field_dialog
            .as_ref()
            .expect("Add Field dialog opens");
        let labels: Vec<&str> = dialog
            .type_options
            .iter()
            .map(|(_, label)| label.as_str())
            .collect();
        for label in [
            "Whole number (0 to 252)",
            "Whole number (0 to 64,008)",
            "Whole number (0 to 16,194,276)",
            "Whole number (up to 4 billion)",
            "Yes / No",
        ] {
            assert!(labels.contains(&label), "offers {label}: {labels:?}");
        }
        assert!(
            dialog
                .ref_options
                .iter()
                .any(|(_, label)| label == "Spells")
        );
        assert!(
            dialog
                .group_options
                .iter()
                .any(|(_, label)| label == "Stats")
        );
        assert!(
            dialog
                .store_options
                .iter()
                .any(|(value, _)| value == "vanilla"),
            "the target layouts are offered: {:?}",
            dialog.store_options
        );
        assert_eq!(
            dialog
                .store_options
                .first()
                .map(|(_, label)| label.as_str()),
            Some("Not exported"),
            "the first store choice is Not exported"
        );
        assert!(dialog.store_value.is_empty());
        assert_eq!(
            dialog
                .parent_options
                .first()
                .map(|(_, label)| label.as_str()),
            Some("The record itself")
        );
        (
            dialog.label_edit,
            dialog.name_edit,
            dialog.type_combo,
            dialog.ok,
            dialog.store_warning,
            dialog.type_options.clone(),
            dialog.store_options.clone(),
            dialog.parent_options.clone(),
        )
    };
    let _ = (type_options, store_options, parent_options);
    assert!(
        !h.ui()[store_warning].is_visible(),
        "no layout warning while Not exported is chosen"
    );
    assert!(!h.ui()[ok].is_enabled(), "a field needs a label and a name");
    h.focus_widget(label_edit);
    h.type_text("Mana Regen");
    let _ = h.render();
    assert_eq!(
        h.ui()[name_edit].text(),
        "mana_regen",
        "the name is made from the label"
    );
    assert!(h.ui()[ok].is_enabled());
    h.send(Msg::Schema(crate::msg::SchemaMsg::AddFieldOption {
        doc: schema_doc.clone(),
        key: crate::msg::AddFieldOption::Type,
        value: "string".into(),
    }));
    h.send(Msg::Schema(crate::msg::SchemaMsg::AddFieldOption {
        doc: schema_doc.clone(),
        key: crate::msg::AddFieldOption::Ref,
        value: "spells".into(),
    }));
    h.send(Msg::Schema(crate::msg::SchemaMsg::AddFieldOption {
        doc: schema_doc.clone(),
        key: crate::msg::AddFieldOption::Group,
        value: "Stats".into(),
    }));
    h.send(Msg::Schema(crate::msg::SchemaMsg::AddFieldOption {
        doc: schema_doc.clone(),
        key: crate::msg::AddFieldOption::Store,
        value: "vanilla".into(),
    }));
    let _ = h.render();
    assert!(
        h.ui()[store_warning].is_visible(),
        "choosing a layout shows the compatibility warning"
    );
    assert_eq!(
        h.ui()[store_warning].caption(),
        "Only a client and server that know this field can read the file."
    );
    // A table reference forces a whole number holding a record number and greys Type.
    assert!(
        !h.ui()[type_combo].is_enabled(),
        "Type is greyed while Refers to names a table"
    );
    let dialog = schema_state(&h, &schema_doc)
        .add_field_dialog
        .as_ref()
        .expect("dialog still open");
    assert_eq!(dialog.type_value, "int:short");
    h.send(Msg::Schema(crate::msg::SchemaMsg::AddFieldOption {
        doc: schema_doc.clone(),
        key: crate::msg::AddFieldOption::Type,
        value: "string".into(),
    }));
    let _ = h.render();
    assert_eq!(
        schema_state(&h, &schema_doc)
            .add_field_dialog
            .as_ref()
            .unwrap()
            .type_value,
        "int:short",
        "typing cannot contradict the reference type"
    );
    h.click_widget(ok);
    let _ = h.render();
    let _ = h.render();
    assert!(
        schema_state(&h, &schema_doc).add_field_dialog.is_none(),
        "dialog closes after adding the field"
    );
    {
        let open = h.app().open.as_ref().unwrap();
        let schema = open.project.schema("items").unwrap();
        let field = schema.field("mana_regen").expect("new field exists");
        assert_eq!(
            field.ty,
            eostudio_core::schema::FieldType::Int {
                min: 0,
                max: eostudio_core::schema::EO_SHORT_MAX
            },
            "a reference is a whole number that holds a record number"
        );
        assert_eq!(
            field.reference,
            Some(eostudio_core::schema::FieldRef::Table("spells".into()))
        );
        assert!(field.roles.contains(&eostudio_core::schema::Role::Ref));
        assert_eq!(field.hints.label.as_deref(), Some("Mana Regen"));
        assert_eq!(field.hints.group.as_deref(), Some("Stats"));
        assert!(
            schema
                .layout("vanilla")
                .unwrap()
                .items
                .iter()
                .any(|item| item.field.as_deref() == Some("mana_regen")
                    && item.encoding == eostudio_core::schema::Encoding::Short),
            "the field is stored in the chosen file layout with the matching encoding"
        );
    }
    let row = field_row(&h, &schema_doc, "mana_regen");
    let fields_grid = schema_state(&h, &schema_doc).fields_grid;
    assert!(
        h.ui()[fields_grid]
            .cell(row, crate::schema_doc::FIELD_COL_STORED)
            .contains("Vanilla"),
        "the table shows where the field is stored"
    );

    // A field that no layout stores is marked not exported.
    send_schema(
        &mut h,
        crate::msg::SchemaMsg::AddField {
            doc: schema_doc.clone(),
            name: Some("hidden_custom".into()),
        },
    );
    let hidden_row = field_row(&h, &schema_doc, "hidden_custom");
    let fields_grid = schema_state(&h, &schema_doc).fields_grid;
    assert_eq!(
        h.ui()[fields_grid].cell(hidden_row, crate::schema_doc::FIELD_COL_STORED),
        "Not exported"
    );

    // An invalid entry stays in its cell with its reason.
    send_schema(
        &mut h,
        crate::msg::SchemaMsg::FieldCell {
            doc: schema_doc.clone(),
            row,
            col: crate::schema_doc::FIELD_COL_TYPE,
            text: "not a type".into(),
        },
    );
    let fields_grid = schema_state(&h, &schema_doc).fields_grid;
    assert_eq!(
        h.ui()[fields_grid].cell(row, crate::schema_doc::FIELD_COL_TYPE),
        "not a type",
        "invalid typed text stays in the cell"
    );
    let hint = h.ui()[fields_grid]
        .cell_hint(row, crate::schema_doc::FIELD_COL_TYPE)
        .unwrap_or_default()
        .to_owned();
    assert!(
        hint.contains("Invalid type") || hint.contains("Whole number"),
        "the cell carries the reason: {hint:?}"
    );
    assert_eq!(
        h.ui()[fields_grid].cell_color(row, crate::schema_doc::FIELD_COL_TYPE),
        Some(TextColor::Role(ColorRole::ErrorText))
    );
    assert_eq!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .schema("items")
            .unwrap()
            .field("mana_regen")
            .unwrap()
            .ty,
        eostudio_core::schema::FieldType::Int {
            min: 0,
            max: eostudio_core::schema::EO_SHORT_MAX
        }
    );
    send_schema(
        &mut h,
        crate::msg::SchemaMsg::FieldCell {
            doc: schema_doc.clone(),
            row,
            col: crate::schema_doc::FIELD_COL_TYPE,
            text: "int:short".into(),
        },
    );
    let fields_grid = schema_state(&h, &schema_doc).fields_grid;
    assert_eq!(
        h.ui()[fields_grid].cell(row, crate::schema_doc::FIELD_COL_TYPE),
        "Whole number"
    );
    assert_eq!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .schema("items")
            .unwrap()
            .field("mana_regen")
            .unwrap()
            .ty,
        eostudio_core::schema::FieldType::Int {
            min: 0,
            max: eostudio_core::schema::EO_SHORT_MAX
        }
    );
    assert!(
        h.ui()[fields_grid]
            .cell_hint(row, crate::schema_doc::FIELD_COL_TYPE)
            .unwrap_or_default()
            .is_empty()
    );
    send_schema(
        &mut h,
        crate::msg::SchemaMsg::FieldCell {
            doc: schema_doc.clone(),
            row,
            col: crate::schema_doc::FIELD_COL_REF,
            text: "Nowhere Table".into(),
        },
    );
    let fields_grid = schema_state(&h, &schema_doc).fields_grid;
    assert_eq!(
        h.ui()[fields_grid].cell(row, crate::schema_doc::FIELD_COL_REF),
        "Nowhere Table"
    );
    assert!(
        h.ui()[fields_grid]
            .cell_hint(row, crate::schema_doc::FIELD_COL_REF)
            .unwrap_or_default()
            .contains("No table named")
    );
}

#[test]
fn r4_schema_add_field_reference_size_uses_examples_and_layout() {
    let temp = TempDir::new("r4-schema-ref-size");
    let project_dir = temp.path.join("project");
    build_schema_project(&project_dir);
    let (_guard, mut h) = launch(project_dir, 1200, 780);
    let items_doc = open_schema(&mut h);

    // No direct reference example in items; a non-game layout can use 4 billion.
    h.send(Msg::Schema(crate::msg::SchemaMsg::AddField {
        doc: items_doc.clone(),
        name: None,
    }));
    let _ = h.render();
    h.send(Msg::Schema(crate::msg::SchemaMsg::AddFieldOption {
        doc: items_doc.clone(),
        key: crate::msg::AddFieldOption::Ref,
        value: "maps".into(),
    }));
    let _ = h.render();
    assert_eq!(
        schema_state(&h, &items_doc)
            .add_field_dialog
            .as_ref()
            .unwrap()
            .type_value,
        "int:int",
        "no example and Not exported uses a 4 billion reference"
    );
    // A game-file layout uses the game's 16-bit record reference range.
    h.send(Msg::Schema(crate::msg::SchemaMsg::AddFieldOption {
        doc: items_doc.clone(),
        key: crate::msg::AddFieldOption::Store,
        value: "vanilla".into(),
    }));
    let _ = h.render();
    assert_eq!(
        schema_state(&h, &items_doc)
            .add_field_dialog
            .as_ref()
            .unwrap()
            .type_value,
        "int:short",
        "a game-file layout uses 0..64,008 for references"
    );
    h.send(Msg::Schema(crate::msg::SchemaMsg::AddFieldResult {
        doc: items_doc,
        result: bevel::ModalResult::Cancel,
    }));
    let _ = h.render();

    // In classes, parent_type is an existing reference to classes (0..252).
    let classes_doc = DocKey::Schema("classes".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(classes_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    h.send(Msg::Schema(crate::msg::SchemaMsg::AddField {
        doc: classes_doc.clone(),
        name: None,
    }));
    let _ = h.render();
    h.send(Msg::Schema(crate::msg::SchemaMsg::AddFieldOption {
        doc: classes_doc.clone(),
        key: crate::msg::AddFieldOption::Label,
        value: "Parent Class".into(),
    }));
    h.send(Msg::Schema(crate::msg::SchemaMsg::AddFieldOption {
        doc: classes_doc.clone(),
        key: crate::msg::AddFieldOption::Ref,
        value: "classes".into(),
    }));
    let _ = h.render();
    let dialog = schema_state(&h, &classes_doc)
        .add_field_dialog
        .as_ref()
        .expect("Add Field dialog");
    assert_eq!(
        dialog.type_value, "int:char",
        "the schema's other class reference uses 0..252"
    );
    let ok = dialog.ok;
    h.click_widget(ok);
    let _ = h.render();
    let _ = h.render();
    {
        let open = h.app().open.as_ref().unwrap();
        let field = open
            .project
            .schema("classes")
            .unwrap()
            .field("parent_class")
            .expect("new class reference field");
        assert_eq!(
            field.ty,
            eostudio_core::schema::FieldType::Int {
                min: 0,
                max: eostudio_core::schema::EO_CHAR_MAX
            }
        );
        assert_eq!(
            field.reference,
            Some(eostudio_core::schema::FieldRef::Table("classes".into()))
        );
    }
}

#[test]
fn r4_schema_review_whole_number_sizes_and_list_row_parent() {
    let temp = TempDir::new("r4-schema-review-sizes");
    let project_dir = temp.path.join("project");
    build_schema_project(&project_dir);
    let (_guard, mut h) = launch(project_dir, 1200, 780);
    let items_doc = open_schema(&mut h);
    let add_button = schema_state(&h, &items_doc).add_field_btn;
    h.click_widget(add_button);
    let _ = h.render();
    let (label_edit, type_combo, store_combo, ok) = {
        let dialog = schema_state(&h, &items_doc)
            .add_field_dialog
            .as_ref()
            .expect("Add Field dialog");
        (
            dialog.label_edit,
            dialog.type_combo,
            dialog.store_combo,
            dialog.ok,
        )
    };
    h.focus_widget(label_edit);
    h.type_text("Short Number");
    h.send(Msg::Schema(crate::msg::SchemaMsg::AddFieldOption {
        doc: items_doc.clone(),
        key: crate::msg::AddFieldOption::Type,
        value: "int:short".into(),
    }));
    h.send(Msg::Schema(crate::msg::SchemaMsg::AddFieldOption {
        doc: items_doc.clone(),
        key: crate::msg::AddFieldOption::Store,
        value: "vanilla".into(),
    }));
    let _ = h.render();
    assert!(h.ui()[type_combo].is_enabled());
    let _ = store_combo;
    h.click_widget(ok);
    let _ = h.render();
    let _ = h.render();
    {
        let open = h.app().open.as_ref().unwrap();
        let schema = open.project.schema("items").unwrap();
        let field = schema.field("short_number").expect("short number field");
        assert_eq!(
            field.ty,
            eostudio_core::schema::FieldType::Int {
                min: 0,
                max: eostudio_core::schema::EO_SHORT_MAX
            }
        );
        assert!(
            schema
                .layout("vanilla")
                .unwrap()
                .items
                .iter()
                .any(|item| item.field.as_deref() == Some("short_number")
                    && item.encoding == eostudio_core::schema::Encoding::Short),
            "short choice uses the short encoding in the layout"
        );
    }

    // Selecting a field inside a list row presets Add to that list, and the
    // new field is added inside the list row and its layout array items.
    let drops_doc = DocKey::Schema("drops".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(drops_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    let row = field_row(&h, &drops_doc, "drops.rate");
    send_schema(
        &mut h,
        crate::msg::SchemaMsg::SelectField {
            doc: drops_doc.clone(),
            row,
        },
    );
    send_schema(
        &mut h,
        crate::msg::SchemaMsg::AddField {
            doc: drops_doc.clone(),
            name: None,
        },
    );
    {
        let dialog = schema_state(&h, &drops_doc)
            .add_field_dialog
            .as_ref()
            .expect("Add Field dialog for drops");
        assert!(
            dialog
                .parent_options
                .iter()
                .any(|(value, label)| value == "drops" && label == "Drops"),
            "lists are offered: {:?}",
            dialog.parent_options
        );
        assert_eq!(
            dialog.parent_value, "drops",
            "Add to is preset from the selected list row field"
        );
        assert_eq!(dialog.store_value, "", "safe Not exported default");
    }
    h.send(Msg::Schema(crate::msg::SchemaMsg::AddFieldOption {
        doc: drops_doc.clone(),
        key: crate::msg::AddFieldOption::Label,
        value: "Extra Drop".into(),
    }));
    h.send(Msg::Schema(crate::msg::SchemaMsg::AddFieldOption {
        doc: drops_doc.clone(),
        key: crate::msg::AddFieldOption::Type,
        value: "int:three".into(),
    }));
    h.send(Msg::Schema(crate::msg::SchemaMsg::AddFieldOption {
        doc: drops_doc.clone(),
        key: crate::msg::AddFieldOption::Store,
        value: "vanilla".into(),
    }));
    let _ = h.render();
    let ok = schema_state(&h, &drops_doc)
        .add_field_dialog
        .as_ref()
        .unwrap()
        .ok;
    h.click_widget(ok);
    let _ = h.render();
    let _ = h.render();
    {
        let open = h.app().open.as_ref().unwrap();
        let schema = open.project.schema("drops").unwrap();
        let drops_field = schema.field("drops").expect("drops list");
        let eostudio_core::schema::FieldType::List { item, .. } = &drops_field.ty else {
            panic!("drops is a list");
        };
        let eostudio_core::schema::FieldType::Struct(rows) = item.as_ref() else {
            panic!("drops rows are a struct");
        };
        let extra = rows
            .iter()
            .find(|field| field.name == "extra_drop")
            .expect("field added inside the list row");
        assert_eq!(
            extra.ty,
            eostudio_core::schema::FieldType::Int {
                min: 0,
                max: eostudio_core::schema::EO_THREE_MAX
            }
        );
        let array = schema
            .layout("vanilla")
            .unwrap()
            .items
            .iter()
            .find(|item| item.field.as_deref() == Some("drops"))
            .expect("drops array layout item");
        let eostudio_core::schema::Encoding::Array { items, .. } = &array.encoding else {
            panic!("drops layout is an array");
        };
        assert!(
            items
                .iter()
                .any(|item| item.field.as_deref() == Some("extra_drop")
                    && item.encoding == eostudio_core::schema::Encoding::Three),
            "the new row field is stored in the list's layout array: {items:?}"
        );
    }
}

#[test]
fn r4_schema_text_boxes_undo_by_words() {
    let temp = TempDir::new("r4-schema-undo-words");
    let project_dir = temp.path.join("project");
    build_schema_project(&project_dir);
    let (_guard, mut h) = launch(project_dir, 1100, 720);
    let schema_doc = open_schema(&mut h);
    let description = schema_state(&h, &schema_doc).description_edit;
    let original_description = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .schema("items")
        .unwrap()
        .description
        .clone();
    h.focus_widget(description);
    h.type_text("one two");
    let _ = h.render();
    let current_description = |h: &Harness<App>| -> Option<String> {
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .schema("items")
            .unwrap()
            .description
            .clone()
    };
    assert_eq!(current_description(&h).as_deref(), Some("one two"));
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(
        current_description(&h).as_deref(),
        Some("one"),
        "undo removes the last word, not one letter or the whole session"
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(
        current_description(&h),
        original_description,
        "a second undo removes the first word"
    );
}
