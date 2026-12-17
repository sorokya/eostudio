use super::harness::*;
use bevel::ModalResult;
use eostudio_core::project::blank_record;

fn build_schema_project(dir: &std::path::Path) -> (Key, Key) {
    fs::create_dir_all(dir).expect("create project dir");
    let root = dir.to_string_lossy().into_owned();
    let mut project =
        Project::from_preset("0.3.x", "M5 C2 Schema Editor", "0.3.x").expect("preset");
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
    let problems = &h.app().problem_state.all;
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
    assert!(
        h.app()
            .documents
            .iter()
            .any(|document| document.key == schema_doc && document.schema_doc.is_some()),
        "tree node opens the schema document"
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
