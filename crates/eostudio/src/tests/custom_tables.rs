use super::harness::*;
use crate::dialogs::record_type::Numbering;
use crate::msg::{AddFieldOption, SchemaMsg};
use bevel::ModalResult;
use eostudio_core::project::blank_record;
use eostudio_core::schema::BuildKind;

fn setup_project(dir: &std::path::Path) -> (Key, Key) {
    fs::create_dir_all(dir).expect("create project dir");
    let root = dir.to_string_lossy().into_owned();
    let mut project = Project::from_preset("0.3.x", "Pets World").expect("preset");
    let npc_schema = project.schema("npcs").expect("npcs schema").clone();
    let mut guard = blank_record(&npc_schema);
    guard.insert("name".into(), Value::Str("Guard".into()));
    guard.insert("type".into(), Value::Enum("Friendly".into()));
    let guard_key = Key::new("guard").expect("key");
    project.insert_record("npcs", guard_key.clone(), guard);
    let mut scout = blank_record(&npc_schema);
    scout.insert("name".into(), Value::Str("Scout".into()));
    scout.insert("type".into(), Value::Enum("Friendly".into()));
    let scout_key = Key::new("scout").expect("key");
    project.insert_record("npcs", scout_key, scout);
    project
        .lock
        .insert_if_missing("npcs", guard_key.clone(), 1)
        .expect("lock guard");
    project
        .lock
        .insert_if_missing("npcs", Key::new("scout").unwrap(), 2)
        .expect("lock scout");
    let item_schema = project.schema("items").expect("items schema").clone();
    let mut item = blank_record(&item_schema);
    item.insert("name".into(), Value::Str("Whistle".into()));
    let item_key = Key::new("whistle").expect("key");
    project.insert_record("items", item_key.clone(), item);
    project
        .lock
        .insert_if_missing("items", item_key.clone(), 1)
        .expect("lock item");
    project.mark_lock_dirty();
    project.save(&NativeFs, &root).expect("save project");
    (guard_key, item_key)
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
    {
        let __r = h.ui().form_rect(main_form).unwrap_or_default();
        h.ui()
            .set_form_bounds(main_form, __r.x, __r.y, width, height)
    };
    h.paint();
    h.paint();
    (hooks, h)
}

fn type_into_edit(h: &mut Harness<App>, handle: Handle<bevel::Edit<Msg>>, text: &str) {
    h.focus_widget(handle);
    h.press_key(InputKey::Char('a'), command_modifiers());
    h.type_text(text);
    h.paint();
}

fn add_field_dialog(
    h: &mut Harness<App>,
    doc: &DocKey,
    label: &str,
    field_type: Option<&str>,
    reference: Option<&str>,
) {
    h.send(Msg::Schema(SchemaMsg::AddField {
        doc: doc.clone(),
        name: None,
    }));
    h.paint();
    let label_edit = h
        .app()
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .and_then(|document| document.schema_doc.as_ref())
        .and_then(|state| state.add_field_dialog.as_ref())
        .map(|dialog| dialog.label_edit)
        .expect("Add Field dialog opens");
    h.focus_widget(label_edit);
    h.type_text(label);
    h.paint();
    if let Some(field_type) = field_type {
        h.send(Msg::Schema(SchemaMsg::AddFieldOption {
            doc: doc.clone(),
            key: AddFieldOption::Type,
            value: field_type.to_owned(),
        }));
    }
    if let Some(reference) = reference {
        h.send(Msg::Schema(SchemaMsg::AddFieldOption {
            doc: doc.clone(),
            key: AddFieldOption::Ref,
            value: reference.to_owned(),
        }));
    }
    h.send(Msg::Schema(SchemaMsg::AddFieldOption {
        doc: doc.clone(),
        key: AddFieldOption::Store,
        value: "vanilla".to_owned(),
    }));
    h.paint();
    let ok = h
        .app()
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .and_then(|document| document.schema_doc.as_ref())
        .and_then(|state| state.add_field_dialog.as_ref())
        .map(|dialog| dialog.ok)
        .expect("dialog ok");
    h.click_widget(ok);
    h.paint();
    h.paint();
}

fn new_record_via_tree(h: &mut Harness<App>, table: &str) -> Key {
    let before: BTreeSet<Key> = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .tables
        .get(table)
        .map(|records| records.keys().cloned().collect())
        .unwrap_or_default();
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::New,
        node_key: format!("table:{table}"),
    }));
    h.paint();
    h.paint();
    let project = &h.app().open.as_ref().unwrap().project;
    project
        .tables
        .get(table)
        .expect("table")
        .keys()
        .find(|key| !before.contains(*key))
        .cloned()
        .expect("new record")
}

fn pick_ref(h: &mut Harness<App>, doc: &DocKey, field: &str, target: &Key) {
    h.send(Msg::Ref(RefMsg::OpenPicker {
        doc: doc.clone(),
        path: FieldPath::new(field),
        filter: None,
    }));
    h.paint();
    let entries = h
        .app()
        .ref_ui
        .picker
        .entries()
        .expect("picker entries")
        .to_vec();
    let row = entries
        .iter()
        .position(|entry| entry.key.as_ref() == Some(target))
        .unwrap_or_else(|| {
            panic!(
                "row for {target}: {:?}",
                entries.iter().map(|e| &e.key).collect::<Vec<_>>()
            )
        });
    h.send(Msg::Ref(RefMsg::Picked(row)));
    h.paint();
    h.paint();
}

#[test]
fn r12_custom_pets_end_to_end_with_ui_build_and_second_project_import() {
    let temp = TempDir::new("r12-custom-pets");
    let project_dir = temp.path.join("project");
    let (guard_key, item_key) = setup_project(&project_dir);
    let (_hooks, mut h) = launch(project_dir.clone(), 1600, 900);

    // Create Pets from the Schemas node with the New Record Type dialog.
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::NewRecordType,
        node_key: "table:schemas".to_owned(),
    }));
    h.paint();
    {
        let dialog = h
            .app()
            .new_record_type_dialog
            .as_ref()
            .expect("New Record Type dialog opens");
        assert_eq!(dialog.builds, [true; 5]);
        assert_eq!(dialog.numbering, Numbering::Positional);
        let name_edit = dialog.name_edit;
        h.focus_widget(name_edit);
        h.type_text("Pets");
        h.paint();
        let dialog = h.app().new_record_type_dialog.as_ref().unwrap();
        assert_eq!(dialog.singular, "Pet");
        assert!(!dialog.file.is_empty());
        let file_edit = dialog.file_edit;
        type_into_edit(&mut h, file_edit, "pub/dpt001.epf");
        let icon_row = h
            .app()
            .new_record_type_dialog
            .as_ref()
            .unwrap()
            .icon_names
            .iter()
            .position(|name| *name == "npcs")
            .expect("NPC icon");
        h.send(Msg::Tree(TreeMsg::NewRecordTypeIcon(icon_row)));
        h.paint();
        let ok = h.app().new_record_type_dialog.as_ref().unwrap().ok;
        h.click_widget(ok);
        h.paint();
        h.paint();
    }
    assert!(h.app().new_record_type_dialog.is_none());
    {
        let open = h.app().open.as_ref().unwrap();
        let schema = open.project.schema("pets").expect("pets schema");
        assert_eq!(schema.label.as_deref(), Some("Pets"));
        assert_eq!(schema.singular.as_deref(), Some("Pet"));
        assert_eq!(schema.icon.as_deref(), Some("npcs"));
        let name = schema.field("name").expect("name field");
        assert_eq!(name.hints.tab.as_deref(), Some("Header"));
        assert_eq!(name.hints.order, Some(1));
        let layout = schema.layout("vanilla").expect("vanilla layout");
        assert_eq!(layout.file.as_deref(), Some("pub/dpt001.epf"));
        assert_eq!(
            layout.builds.as_deref(),
            Some(
                &[
                    BuildKind::Server,
                    BuildKind::Client,
                    BuildKind::Eoserv,
                    BuildKind::Deep,
                    BuildKind::Reoserv
                ][..]
            )
        );
    }
    assert!(
        h.app()
            .documents
            .iter()
            .any(|document| document.key == DocKey::Schema("pets".to_owned())),
        "new schema document opens"
    );

    // Add a picture field and an owner NPC reference through the schema editor.
    let schema_doc = DocKey::Schema("pets".to_owned());
    add_field_dialog(&mut h, &schema_doc, "Picture", Some("int:short"), None);
    add_field_dialog(&mut h, &schema_doc, "Owner", None, Some("npcs"));
    {
        let open = h.app().open.as_ref().unwrap();
        let schema = open.project.schema("pets").expect("pets");
        let picture = schema.field("picture").expect("picture field");
        let owner = schema.field("owner").expect("owner field");
        assert!(owner.roles.contains(&Role::Ref));
        assert_eq!(
            owner.reference,
            Some(eostudio_core::schema::FieldRef::Table("npcs".into()))
        );
        assert!(
            schema
                .layout("vanilla")
                .unwrap()
                .items
                .iter()
                .any(|item| item.field.as_deref() == Some("owner"))
        );
        let _ = picture;
    }
    // The picture field carries the graphic role.
    {
        let state = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == schema_doc)
            .and_then(|document| document.schema_doc.as_ref())
            .expect("schema doc");
        let row = state
            .field_rows
            .iter()
            .position(|meta| meta.path.to_string() == "picture")
            .expect("picture row");
        h.send(Msg::Schema(SchemaMsg::FieldCell {
            doc: schema_doc.clone(),
            row,
            col: crate::schema_doc::FIELD_COL_ROLES,
            text: "graphic:gfx021".to_owned(),
        }));
        h.paint();
        h.paint();
    }

    // Add two pets through the tree New action and fill their fields in the form.
    let pet1 = new_record_via_tree(&mut h, "pets");
    let pet1_doc = DocKey::Record {
        table: "pets".to_owned(),
        key: pet1.clone(),
    };
    h.send(Msg::Editor(EditorMsg::Str {
        doc: pet1_doc.clone(),
        path: FieldPath::new("name"),
        value: "Rex".to_owned(),
        coalesce: false,
    }));
    h.send(Msg::Editor(EditorMsg::Int {
        doc: pet1_doc.clone(),
        path: FieldPath::new("picture"),
        value: 1,
    }));
    pick_ref(&mut h, &pet1_doc, "owner", &guard_key);
    h.paint();
    let pet2 = new_record_via_tree(&mut h, "pets");
    let pet2_doc = DocKey::Record {
        table: "pets".to_owned(),
        key: pet2.clone(),
    };
    h.send(Msg::Editor(EditorMsg::Str {
        doc: pet2_doc.clone(),
        path: FieldPath::new("name"),
        value: "Mia".to_owned(),
        coalesce: false,
    }));
    h.send(Msg::Editor(EditorMsg::Int {
        doc: pet2_doc.clone(),
        path: FieldPath::new("picture"),
        value: 2,
    }));
    pick_ref(&mut h, &pet2_doc, "owner", &guard_key);
    h.paint();
    h.send(Msg::Document(DocumentMsg::Open(pet1_doc.clone())));
    h.paint();
    h.paint();
    {
        let editor = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == pet1_doc)
            .expect("pet record document")
            .editor
            .as_ref()
            .expect("pet record editor")
            .clone();
        let header: Vec<&str> = editor
            .header_cells()
            .iter()
            .map(|cell| cell.field.name.as_str())
            .collect();
        assert_eq!(header, vec!["name", "picture"]);
        assert!(h.ui()[editor.record_group()].is_visible());
    }
    {
        let open = h.app().open.as_ref().unwrap();
        let pets = open.project.tables.get("pets").expect("pets table");
        assert_eq!(pets.len(), 2);
        assert_eq!(pets[&pet1]["name"], Value::Str("Rex".into()));
        assert_eq!(
            pets[&pet1]["owner"],
            Value::Ref(RefValue::Key(guard_key.clone()))
        );
    }

    // Add a pet reference field to Items and choose a pet in the item form.
    let items_schema_doc = DocKey::Schema("items".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(items_schema_doc.clone())));
    h.paint();
    add_field_dialog(&mut h, &items_schema_doc, "Pet", None, Some("pets"));
    let item_doc = DocKey::Record {
        table: "items".to_owned(),
        key: item_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(item_doc.clone())));
    h.paint();
    pick_ref(&mut h, &item_doc, "pet", &pet1);
    h.paint();
    {
        let open = h.app().open.as_ref().unwrap();
        let item = &open.project.tables["items"][&item_key];
        assert_eq!(item["pet"], Value::Ref(RefValue::Key(pet1.clone())));
        // New table is in the tree with its count and label.
        assert_eq!(
            crate::display::table_title_in(Some(&open.project), "pets"),
            "Pets"
        );
        assert_eq!(
            crate::display::table_singular_title_in(Some(&open.project), "pets"),
            "Pet"
        );
    }
    h.send(Msg::Menu(MenuMsg::Save));
    h.paint();
    h.paint();

    // Build server and client with the real targets.
    let root_text = project_dir.to_string_lossy().into_owned();
    let mut loaded = Project::load(&NativeFs, &root_text).expect("reload saved project");
    let mut built_pet_bytes: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for target_name in ["vanilla", "client"] {
        let target = loaded
            .manifest
            .targets
            .get(target_name)
            .cloned()
            .unwrap_or_else(|| panic!("target {target_name}"));
        let options = eostudio_formats::build::BuildOptions::new(&NativeFs, &root_text);
        let result = eostudio_formats::build::run(&mut loaded, &target, &options)
            .unwrap_or_else(|error| panic!("build {target_name}: {error}"));
        let file = result
            .files
            .iter()
            .find(|file| file.path == "pub/dpt001.epf")
            .unwrap_or_else(|| panic!("built {target_name} has the pets file"));
        built_pet_bytes.insert(target_name.to_owned(), file.bytes.clone());
        let output = project_dir
            .join("build")
            .join(target_name)
            .join("pub/dpt001.epf");
        assert_eq!(fs::read(&output).expect("built pet file"), file.bytes);
    }
    assert_eq!(built_pet_bytes["vanilla"], built_pet_bytes["client"]);

    // Import the server build into a second project with the same schema.
    let mut second = Project::from_preset("0.3.x", "Second World").expect("preset");
    for (table, schema) in &loaded.schemas {
        let source = loaded.schema_files.get(table).cloned().unwrap_or_default();
        second.set_schema(table, schema.clone(), source);
    }
    let server_dir = project_dir.join("build/vanilla");
    let mut files = Vec::new();
    for (path, bytes) in read_tree_paths(&server_dir) {
        files.push(VanillaFile { path, bytes });
    }
    eostudio_formats::vanilla::import(&files, &mut second).expect("import server build");
    let exported = eostudio_formats::vanilla::export(&mut second).expect("export second project");
    let again = exported
        .iter()
        .find(|file| file.path == "pub/dpt001.epf")
        .expect("second export has pets");
    assert_eq!(again.bytes, built_pet_bytes["vanilla"]);
}

fn read_tree_paths(root: &Path) -> Vec<(String, Vec<u8>)> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<(String, Vec<u8>)>) {
        for entry in fs::read_dir(dir).expect("read dir") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                let relative = path.strip_prefix(root).expect("relative");
                let key = relative
                    .components()
                    .map(|part| part.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/");
                out.push((key, fs::read(&path).expect("read file")));
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out.sort_by(|left, right| left.0.cmp(&right.0));
    out
}

#[test]
fn r12_record_icons_have_pictures_and_keep_a_hand_written_schema_icon_selectable() {
    let temp = TempDir::new("r12-record-icons");
    let project_dir = temp.path.join("project");
    let (_guard, _item) = setup_project(&project_dir);
    let root = project_dir.to_string_lossy().into_owned();
    let mut project = Project::load(&NativeFs, &root).expect("reload project");
    let source = r#"
table = "pets"
label = "Pets"
singular = "Pet"
icon = "undo"

[[fields]]
name = "name"
type = "string"
max_length = 8
default = ""
roles = ["name"]
"#;
    let mut known: Vec<String> = project.schemas.keys().cloned().collect();
    known.push("pets".to_owned());
    let known_refs: Vec<&str> = known.iter().map(String::as_str).collect();
    let schema = Schema::parse("schema/pets.toml", source, &known_refs).expect("pets schema");
    project.set_schema("pets", schema, source.as_bytes().to_vec());
    project.ensure_schema_table("pets");
    project.save(&NativeFs, &root).expect("save project");

    let (_hooks, mut h) = launch(project_dir, 1024, 768);
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::NewRecordType,
        node_key: "table:schemas".to_owned(),
    }));
    h.paint();
    {
        let dialog = h
            .app()
            .new_record_type_dialog
            .as_ref()
            .expect("New Record Type dialog opens");
        for expected in ["items", "npcs", "maps", "quests", "default"] {
            assert!(
                dialog.icon_names.contains(&expected),
                "record icon {expected} is offered: {:?}",
                dialog.icon_names
            );
        }
        for excluded in ["undo", "align_left", "delete", "save", "zoom_in"] {
            assert!(
                !dialog.icon_names.contains(&excluded),
                "action icon {excluded} is not a record icon: {:?}",
                dialog.icon_names
            );
        }
        let combo = dialog.icon_combo;
        let image = h.ui()[combo].row_image(0).expect("icon row has a picture");
        assert_eq!((image.width(), image.height()), (16, 16));
        h.click_widget(combo);
        h.paint();
        assert!(h.ui()[combo].is_dropped_down());
        h.press_key(InputKey::Escape, Modifiers::NONE);
        h.paint();
    }
    h.send(Msg::Tree(TreeMsg::NewRecordTypeResult(ModalResult::Cancel)));
    h.paint();

    let schema_doc = DocKey::Schema("pets".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(schema_doc.clone())));
    h.paint();
    h.paint();
    let (state_names, combo, selected, row_image) = {
        let state = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == schema_doc)
            .and_then(|document| document.schema_doc.as_ref())
            .expect("schema document");
        let names = state.icon_names.clone();
        let combo = state.icon_combo;
        let selected = h.ui()[combo].selected();
        let row_image = selected
            .and_then(|row| h.ui()[combo].row_image(row))
            .map(|image| (image.width(), image.height()));
        (names, combo, selected, row_image)
    };
    assert!(state_names.contains(&"undo"), "{state_names:?}");
    let expected_selected = state_names.iter().position(|name| *name == "undo").unwrap() + 1;
    assert_eq!(selected, Some(expected_selected));
    assert_eq!(row_image, Some((16, 16)));
    assert!(h.ui()[combo].row_image(1).is_some());
}

#[test]
fn r12_record_without_header_fields_has_no_empty_record_box() {
    let temp = TempDir::new("r12-no-header");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&project_dir).expect("project dir");
    let root = project_dir.to_string_lossy().into_owned();
    let mut project = Project::from_preset("0.3.x", "No Header").expect("preset");
    let source = r#"
table = "notes"
label = "Notes"
singular = "Note"

[[fields]]
name = "body"
type = "string"
max_length = 32
default = ""
group = "General"
"#;
    let mut known: Vec<String> = project.schemas.keys().cloned().collect();
    known.push("notes".to_owned());
    let known_refs: Vec<&str> = known.iter().map(String::as_str).collect();
    let schema = Schema::parse("schema/notes.toml", source, &known_refs).expect("notes schema");
    project.set_schema("notes", schema, source.as_bytes().to_vec());
    project.ensure_schema_table("notes");
    let mut record = blank_record(project.schema("notes").unwrap());
    record.insert("body".into(), Value::Str("Remember the milk".into()));
    let key = Key::new("shopping").expect("key");
    project.insert_record("notes", key.clone(), record);
    project.save(&NativeFs, &root).expect("save project");
    let (_hooks, mut h) = launch(project_dir, 1024, 768);
    let doc = DocKey::Record {
        table: "notes".to_owned(),
        key,
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    h.paint();
    h.paint();
    let editor = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .expect("notes document")
        .editor
        .as_ref()
        .expect("notes editor")
        .clone();
    assert!(editor.header_cells().is_empty());
    assert!(
        !h.ui()[editor.record_group()].is_visible(),
        "no empty Record box when the header has nothing to show"
    );
    assert!(editor.layout_violations(h.ui(), 4).is_empty());
}

#[test]
fn r12_custom_pets_dialog_fields_validation_and_remove_undo() {
    let temp = TempDir::new("r12-custom-remove");
    let project_dir = temp.path.join("project");
    let (_guard, _item) = setup_project(&project_dir);
    let (_hooks, mut h) = launch(project_dir, 1024, 768);
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::NewRecordType,
        node_key: "table:schemas".to_owned(),
    }));
    h.paint();
    // Invalid file names keep the dialog open with a plain error.
    let (name_edit, file_edit, ok) = {
        let dialog = h.app().new_record_type_dialog.as_ref().unwrap();
        (dialog.name_edit, dialog.file_edit, dialog.ok)
    };
    h.focus_widget(name_edit);
    h.type_text("Pets");
    type_into_edit(&mut h, file_edit, "pub/dat001.eif");
    h.click_widget(ok);
    h.paint();
    assert!(h.app().new_record_type_dialog.is_some());
    let error = h.app().new_record_type_dialog.as_ref().unwrap().error;
    assert_eq!(
        h.ui()[error].caption(),
        "This file clashes with the built-in Items file."
    );
    assert!(
        status_message_text(&mut h).contains("built-in")
            || status_message_text(&mut h).contains("clashes"),
        "{}",
        status_message_text(&mut h)
    );
    // Fix the file name and create the table.
    let file_edit = h.app().new_record_type_dialog.as_ref().unwrap().file_edit;
    type_into_edit(&mut h, file_edit, "pub/dpt001.epf");
    let ok = h.app().new_record_type_dialog.as_ref().unwrap().ok;
    h.click_widget(ok);
    h.paint();
    h.paint();
    assert!(h.app().new_record_type_dialog.is_none());
    assert!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .schema("pets")
            .is_some()
    );
    // Undo removes the schema; redo brings it back with its source.
    h.send(Msg::Menu(MenuMsg::Undo));
    h.paint();
    assert!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .schema("pets")
            .is_none()
    );
    h.send(Msg::Menu(MenuMsg::Redo));
    h.paint();
    assert!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .schema("pets")
            .is_some()
    );
    // Add one pet, then remove the record type with confirmation and undo.
    let key = new_record_via_tree(&mut h, "pets");
    let doc = DocKey::Record {
        table: "pets".to_owned(),
        key: key.clone(),
    };
    h.send(Msg::Editor(EditorMsg::Str {
        doc,
        path: FieldPath::new("name"),
        value: "Rex".to_owned(),
        coalesce: false,
    }));
    h.paint();
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::RemoveRecordType,
        node_key: "schema:pets".to_owned(),
    }));
    h.paint();
    assert!(h.app().remove_record_type_dialog.is_some());
    h.send(Msg::Tree(TreeMsg::RemoveRecordTypeResult {
        table: "pets".to_owned(),
        result: ModalResult::Cancel,
    }));
    h.paint();
    assert!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .schema("pets")
            .is_some()
    );
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::RemoveRecordType,
        node_key: "schema:pets".to_owned(),
    }));
    h.paint();
    h.send(Msg::Tree(TreeMsg::RemoveRecordTypeResult {
        table: "pets".to_owned(),
        result: ModalResult::Ok,
    }));
    h.paint();
    h.paint();
    {
        let open = h.app().open.as_ref().unwrap();
        assert!(open.project.schema("pets").is_none());
        assert!(!open.project.tables.contains_key("pets"));
    }
    h.send(Msg::Menu(MenuMsg::Undo));
    h.paint();
    h.paint();
    {
        let open = h.app().open.as_ref().unwrap();
        assert!(open.project.schema("pets").is_some());
        assert_eq!(open.project.tables["pets"].len(), 1);
        assert_eq!(
            open.project.tables["pets"][&key]["name"],
            Value::Str("Rex".into())
        );
    }
}

#[test]
fn r12_schema_editor_edits_label_icon_file_split_and_builds() {
    let temp = TempDir::new("r12-schema-meta");
    let project_dir = temp.path.join("project");
    let (_guard, _item) = setup_project(&project_dir);
    let (_hooks, mut h) = launch(project_dir, 1024, 768);
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::NewRecordType,
        node_key: "table:schemas".to_owned(),
    }));
    h.paint();
    let name_edit = h.app().new_record_type_dialog.as_ref().unwrap().name_edit;
    h.focus_widget(name_edit);
    h.type_text("Pets");
    h.paint();
    let ok = h.app().new_record_type_dialog.as_ref().unwrap().ok;
    h.click_widget(ok);
    h.paint();
    h.paint();
    let doc = DocKey::Schema("pets".to_owned());
    h.send(Msg::Schema(SchemaMsg::Label {
        doc: doc.clone(),
        text: "Creatures".to_owned(),
    }));
    h.send(Msg::Schema(SchemaMsg::Singular {
        doc: doc.clone(),
        text: "Creature".to_owned(),
    }));
    let icon_row = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.schema_doc.as_ref())
        .and_then(|state| state.icon_names.iter().position(|name| *name == "shops"))
        .expect("shops icon")
        + 1;
    h.send(Msg::Schema(SchemaMsg::Icon {
        doc: doc.clone(),
        row: icon_row,
    }));
    h.paint();
    h.paint();
    {
        let open = h.app().open.as_ref().unwrap();
        let schema = open.project.schema("pets").unwrap();
        assert_eq!(schema.label.as_deref(), Some("Creatures"));
        assert_eq!(schema.singular.as_deref(), Some("Creature"));
        assert_eq!(schema.icon.as_deref(), Some("shops"));
        assert_eq!(
            crate::display::table_title_in(Some(&open.project), "pets"),
            "Creatures"
        );
        assert_eq!(
            crate::display::table_singular_title_in(Some(&open.project), "pets"),
            "Creature"
        );
        assert_eq!(
            eostudio::table_icons::table_icon_kind_in(Some(&open.project), "pets"),
            eostudio::icons::Icon::Shops
        );
    }
    h.send(Msg::Schema(SchemaMsg::SelectLayout {
        doc: doc.clone(),
        row: 0,
    }));
    h.paint();
    h.send(Msg::Schema(SchemaMsg::LayoutFile {
        doc: doc.clone(),
        text: "pub/dpt007.epf".to_owned(),
    }));
    h.paint();
    h.send(Msg::Schema(SchemaMsg::LayoutSplit {
        doc: doc.clone(),
        text: "50".to_owned(),
    }));
    h.paint();
    h.send(Msg::Schema(SchemaMsg::TabSelected {
        doc: doc.clone(),
        index: crate::schema_doc::TAB_LAYOUTS,
    }));
    h.paint();
    h.paint();
    let build_checks = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.schema_doc.as_ref())
        .map(|state| state.layout_builds_checks)
        .expect("schema layout build checks");
    h.click_widget(build_checks[2]);
    h.paint();
    h.paint();
    let build_checks = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.schema_doc.as_ref())
        .map(|state| state.layout_builds_checks)
        .expect("schema layout build checks");
    h.click_widget(build_checks[3]);
    h.paint();
    h.paint();
    let build_checks = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.schema_doc.as_ref())
        .map(|state| state.layout_builds_checks)
        .expect("schema layout build checks");
    h.click_widget(build_checks[4]);
    h.paint();
    h.paint();
    {
        let open = h.app().open.as_ref().unwrap();
        let layout = open
            .project
            .schema("pets")
            .unwrap()
            .layout("vanilla")
            .unwrap();
        assert_eq!(layout.file.as_deref(), Some("pub/dpt007.epf"));
        assert_eq!(layout.split, Some(50));
        assert_eq!(
            layout.builds.as_deref(),
            Some(&[BuildKind::Server, BuildKind::Client][..])
        );
    }
    // Undo returns every metadata and layout edit to the created defaults.
    for _ in 0..8 {
        h.send(Msg::Menu(MenuMsg::Undo));
        h.paint();
        h.paint();
    }
    {
        let open = h.app().open.as_ref().unwrap();
        let schema = open.project.schema("pets").unwrap();
        assert_eq!(schema.label.as_deref(), Some("Pets"));
        assert_eq!(schema.singular.as_deref(), Some("Pet"));
        assert_eq!(
            schema.layout("vanilla").unwrap().file.as_deref(),
            Some("pub/pets001.epf")
        );
    }
}

#[test]
fn r12_remove_record_type_save_deletes_schema_and_record_files() {
    let temp = TempDir::new("r12-remove-save");
    let project_dir = temp.path.join("project");
    let (_guard, _item) = setup_project(&project_dir);
    let (_hooks, mut h) = launch(project_dir.clone(), 1024, 768);
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::NewRecordType,
        node_key: "table:schemas".to_owned(),
    }));
    h.paint();
    let name_edit = h.app().new_record_type_dialog.as_ref().unwrap().name_edit;
    h.focus_widget(name_edit);
    h.type_text("Pets");
    h.paint();
    let ok = h.app().new_record_type_dialog.as_ref().unwrap().ok;
    h.click_widget(ok);
    h.paint();
    h.paint();
    let key = new_record_via_tree(&mut h, "pets");
    h.send(Msg::Menu(MenuMsg::Save));
    h.paint();
    h.paint();
    assert!(project_dir.join("schema/pets.toml").is_file());
    assert!(project_dir.join(format!("pets/{key}.toml")).is_file());
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::RemoveRecordType,
        node_key: "schema:pets".to_owned(),
    }));
    h.paint();
    h.send(Msg::Tree(TreeMsg::RemoveRecordTypeResult {
        table: "pets".to_owned(),
        result: ModalResult::Ok,
    }));
    h.paint();
    h.paint();
    h.send(Msg::Menu(MenuMsg::Save));
    h.paint();
    h.paint();
    assert!(!project_dir.join("schema/pets.toml").exists());
    assert!(!project_dir.join(format!("pets/{key}.toml")).exists());
    // Undo brings the schema and record back in the model; saving restores the files.
    h.send(Msg::Menu(MenuMsg::Undo));
    h.paint();
    h.paint();
    h.send(Msg::Menu(MenuMsg::Save));
    h.paint();
    h.paint();
    assert!(project_dir.join("schema/pets.toml").is_file());
    assert!(project_dir.join(format!("pets/{key}.toml")).is_file());
}

fn build_review_project(dir: &Path, client_dir: Option<&Path>) {
    fs::create_dir_all(dir).expect("create review project");
    let root = dir.to_string_lossy().into_owned();
    let mut project = Project::from_preset("0.3.x", "Pets World").expect("preset");
    let npc_schema = project.schema("npcs").expect("npcs schema").clone();
    let mut guard = blank_record(&npc_schema);
    guard.insert("name".into(), Value::Str("Guard".into()));
    guard.insert("type".into(), Value::Enum("Friendly".into()));
    let guard_key = Key::new("guard").expect("key");
    project.insert_record("npcs", guard_key.clone(), guard);
    project
        .lock
        .insert_if_missing("npcs", guard_key.clone(), 1)
        .unwrap();
    let item_schema = project.schema("items").expect("items schema").clone();
    let mut item = blank_record(&item_schema);
    item.insert("name".into(), Value::Str("Whistle".into()));
    let item_key = Key::new("whistle").expect("key");
    project.insert_record("items", item_key.clone(), item);
    project
        .lock
        .insert_if_missing("items", item_key.clone(), 1)
        .unwrap();

    let source = r#"
table = "pets"
label = "Pets"
singular = "Pet"
icon = "npcs"

[[fields]]
name = "name"
type = "string"
max_length = 32
default = ""
roles = ["name"]
label = "Name"
group = "General"
tab = "Header"
order = 1

[layouts.vanilla]
file = "pub/dpt001.epf"
split = 900
builds = ["server", "client"]

[layouts.vanilla.header]
magic = "EPT"

[[layouts.vanilla.header.items]]
name = "checksum_1"
role = "checksum"
encoding = "short"

[[layouts.vanilla.header.items]]
name = "checksum_2"
role = "checksum"
encoding = "short"

[[layouts.vanilla.header.items]]
name = "record_count"
role = "record_count"
encoding = "short"

[[layouts.vanilla.header.items]]
name = "version"
role = "version"
encoding = "char"

[[layouts.vanilla.items]]
length = "name_length"
encoding = "char"

[[layouts.vanilla.items]]
field = "name"
encoding = "string"
length = "name_length"
"#;
    let mut known: Vec<String> = project.schemas.keys().cloned().collect();
    known.push("pets".to_owned());
    let known_refs: Vec<&str> = known.iter().map(String::as_str).collect();
    let schema = Schema::parse("schema/pets.toml", source, &known_refs).expect("pets schema");
    project.set_schema("pets", schema, source.as_bytes().to_vec());
    project.ensure_schema_table("pets");
    let mut refs = RefIndex::build(&project);
    use eostudio_core::schema::{EditorHints, Field, FieldType};
    let picture = Field {
        name: "picture".to_owned(),
        ty: FieldType::Int {
            min: 0,
            max: 64_008,
        },
        reserved: false,
        roles: vec![Role::Graphic(Some("gfx021".to_owned()))],
        reference: None,
        element_reference: None,
        hints: EditorHints {
            label: Some("Picture".to_owned()),
            group: Some("General".to_owned()),
            order: Some(3),
            ..EditorHints::default()
        },
        default: Some(eostudio_core::schema::DefaultValue::Int(0)),
        span: None,
    };
    let owner = Field {
        name: "owner".to_owned(),
        ty: FieldType::Int {
            min: 0,
            max: 64_008,
        },
        reserved: false,
        roles: vec![Role::Ref],
        reference: Some(eostudio_core::schema::FieldRef::Table("npcs".to_owned())),
        element_reference: None,
        hints: EditorHints {
            label: Some("Owner".to_owned()),
            group: Some("General".to_owned()),
            order: Some(4),
            ..EditorHints::default()
        },
        default: None,
        span: None,
    };
    let position = project.schema("pets").unwrap().fields.len();
    eostudio_core::schema_edit::SchemaCommand::add_field_with_layout(
        &project,
        "pets",
        "",
        position,
        picture,
        None,
        Some("vanilla".to_owned()),
    )
    .unwrap()
    .apply(&mut project, &mut refs)
    .unwrap();
    let position = project.schema("pets").unwrap().fields.len();
    eostudio_core::schema_edit::SchemaCommand::add_field_with_layout(
        &project,
        "pets",
        "",
        position,
        owner,
        None,
        Some("vanilla".to_owned()),
    )
    .unwrap()
    .apply(&mut project, &mut refs)
    .unwrap();
    let pet_schema = project.schema("pets").unwrap().clone();
    for (name, pic, id) in [("Rex", 1, 1u32), ("Mia", 2, 2u32)] {
        let mut pet = blank_record(&pet_schema);
        pet.insert("name".into(), Value::Str(name.into()));
        pet.insert("picture".into(), Value::Int(pic));
        pet.insert("owner".into(), Value::Ref(RefValue::Key(guard_key.clone())));
        let key = Key::new(name.to_lowercase()).unwrap();
        project.insert_record("pets", key.clone(), pet);
        project.lock.insert_if_missing("pets", key, id).unwrap();
    }
    let pet_field = eostudio_core::schema::Field {
        name: "pet".to_owned(),
        ty: eostudio_core::schema::FieldType::Int {
            min: 0,
            max: 64_008,
        },
        reserved: false,
        roles: vec![Role::Ref],
        reference: Some(eostudio_core::schema::FieldRef::Table("pets".to_owned())),
        element_reference: None,
        hints: eostudio_core::schema::EditorHints {
            label: Some("Pet".to_owned()),
            group: Some("General".to_owned()),
            order: Some(99),
            ..eostudio_core::schema::EditorHints::default()
        },
        default: None,
        span: None,
    };
    let position = project.schema("items").unwrap().fields.len();
    eostudio_core::schema_edit::SchemaCommand::add_field_with_layout(
        &project,
        "items",
        "",
        position,
        pet_field,
        None,
        Some("vanilla".to_owned()),
    )
    .unwrap()
    .apply(&mut project, &mut refs)
    .unwrap();
    if let Some(item_record) = project
        .tables
        .get_mut("items")
        .and_then(|items| items.get_mut(&item_key))
    {
        item_record.insert(
            "pet".into(),
            Value::Ref(RefValue::Key(Key::new("rex").unwrap())),
        );
    }
    if let Some(client_dir) = client_dir {
        let bytes = fs::read(client_dir.join("gfx/gfx021.egf")).expect("read gfx021.egf");
        eostudio_formats::client::import(
            &[ClientFile {
                path: "gfx/gfx021.egf".to_owned(),
                bytes,
            }],
            &mut project,
        )
        .expect("import real NPC graphics");
    }
    project.mark_lock_dirty();
    project.save(&NativeFs, &root).expect("save review project");
}

#[test]
#[ignore = "custom table review screenshots (run with --ignored)"]
fn r12_tables_review_screenshots() {
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping r12_tables_review_screenshots: client test data is missing");
        return;
    };
    let width = 1024i32;
    let height = 768i32;
    for (label, theme, scheme) in [
        ("Classic", "Classic", "Classic"),
        ("ClassicDark", "Classic", "Classic Dark"),
    ] {
        let temp = TempDir::new(&format!("r12-tables-review-{label}-{width}"));
        let config = temp.path.join("config");
        let project_dir = temp.path.join("project");
        fs::create_dir_all(&config).expect("config dir");
        build_review_project(&project_dir, Some(&client_dir));
        let hooks = TestHooks::set(Some(config), Some(project_dir));
        Settings {
            theme: theme.to_owned(),
            color_scheme: scheme.to_owned(),
            reopen_last_project: true,
            ..Settings::default()
        }
        .save()
        .expect("save review settings");
        let mut h = Harness::<App>::new(width as u32, height as u32).expect("GPU adapter");
        let deadline = Instant::now() + Duration::from_secs(60);
        while h.app().open.is_none() {
            assert!(Instant::now() < deadline, "project load timed out");
            let _ = h.wait_for_message(Duration::from_millis(50));
        }
        let main_form = h.app().form;
        {
            let __r = h.ui().form_rect(main_form).unwrap_or_default();
            h.ui()
                .set_form_bounds(main_form, __r.x, __r.y, width, height)
        };
        h.paint();
        h.paint();
        let prefix = format!("r12-tables-{label}-{width}x{height}");

        // Schemas context menu.
        let tree = h.app().project_tree;
        let schemas = h.ui()[tree]
            .find("table:schemas")
            .expect("Schemas tree node");
        let point = f7_tree_node_point(&mut h, tree, schemas);
        h.right_click(point);
        h.paint();
        h.paint();
        assert!(
            h.menu_items()
                .iter()
                .any(|(caption, _)| caption.contains("New Record Type")),
            "Schemas menu has New Record Type: {:?}",
            h.menu_items()
        );
        save_app_screenshot(&mut h, &format!("{prefix}-schemas-menu.png"));
        m47_v1_close_menus(&mut h);
        h.paint();

        // New Record Type dialog filled in, then with an error.
        h.send(Msg::Tree(TreeMsg::ContextAction {
            action: TreeAction::NewRecordType,
            node_key: "table:schemas".to_owned(),
        }));
        h.paint();
        let name_edit = h
            .app()
            .new_record_type_dialog
            .as_ref()
            .expect("New Record Type dialog opens")
            .name_edit;
        h.focus_widget(name_edit);
        h.type_text("Pets");
        h.paint();
        h.paint();
        save_app_screenshot(&mut h, &format!("{prefix}-new-record-type-filled.png"));
        let file_edit = h.app().new_record_type_dialog.as_ref().unwrap().file_edit;
        type_into_edit(&mut h, file_edit, "pub/dat001.eif");
        let ok = h.app().new_record_type_dialog.as_ref().unwrap().ok;
        h.click_widget(ok);
        h.paint();
        h.paint();
        assert!(h.app().new_record_type_dialog.is_some());
        save_app_screenshot(&mut h, &format!("{prefix}-new-record-type-error.png"));
        h.send(Msg::Tree(TreeMsg::NewRecordTypeResult(ModalResult::Cancel)));
        h.paint();

        // Remove Record Type question.
        h.send(Msg::Tree(TreeMsg::ContextAction {
            action: TreeAction::RemoveRecordType,
            node_key: "schema:pets".to_owned(),
        }));
        h.paint();
        h.paint();
        assert!(h.app().remove_record_type_dialog.is_some());
        save_app_screenshot(&mut h, &format!("{prefix}-remove-record-type.png"));
        h.send(Msg::Tree(TreeMsg::RemoveRecordTypeResult {
            table: "pets".to_owned(),
            result: ModalResult::Cancel,
        }));
        h.paint();

        // Pet record with a real picture from the test graphics file.
        let pet_doc = DocKey::Record {
            table: "pets".to_owned(),
            key: Key::new("rex").unwrap(),
        };
        h.send(Msg::Document(DocumentMsg::Open(pet_doc)));
        w2_settle_thumbs(&mut h);
        h.paint();
        h.paint();
        save_app_screenshot(&mut h, &format!("{prefix}-pet-record-picture.png"));

        // Record picker for a field that refers to pets.
        let item_doc = DocKey::Record {
            table: "items".to_owned(),
            key: Key::new("whistle").unwrap(),
        };
        h.send(Msg::Document(DocumentMsg::Open(item_doc.clone())));
        h.paint();
        h.send(Msg::Ref(RefMsg::OpenPicker {
            doc: item_doc,
            path: FieldPath::new("pet"),
            filter: None,
        }));
        w2_settle_thumbs(&mut h);
        h.paint();
        h.paint();
        assert!(h.app().ref_ui.picker.entries().is_some());
        save_app_screenshot(&mut h, &format!("{prefix}-pet-record-picker.png"));
        h.press_key(InputKey::Escape, Modifiers::NONE);
        h.paint();

        // Schema editor layout settings (build check boxes).
        let schema_doc = DocKey::Schema("pets".to_owned());
        h.send(Msg::Document(DocumentMsg::Open(schema_doc.clone())));
        h.send(Msg::Schema(SchemaMsg::TabSelected {
            doc: schema_doc,
            index: crate::schema_doc::TAB_LAYOUTS,
        }));
        h.paint();
        h.paint();
        save_app_screenshot(&mut h, &format!("{prefix}-schema-layouts.png"));
        drop(hooks);
    }
}

#[test]
fn r12_new_record_type_can_copy_fields_and_use_a_stored_number() {
    let project = Project::from_preset("0.3.x", "Copy Fields").expect("preset");
    let data = crate::dialogs::record_type::NewRecordTypeData {
        table: "pets".to_owned(),
        label: "Pets".to_owned(),
        singular: "Pet".to_owned(),
        icon: "npcs".to_owned(),
        start_from: Some("items".to_owned()),
        file: "pub/dpt001.epf".to_owned(),
        builds: vec![BuildKind::Server, BuildKind::Client],
        numbering: Numbering::Stored,
    };
    let (schema, source) =
        crate::dialogs::record_type::build_record_type_schema(&project, &data).expect("schema");
    assert_eq!(schema.table, "pets");
    assert_eq!(schema.label.as_deref(), Some("Pets"));
    assert!(
        schema.id_field().is_some(),
        "stored numbering adds an id field"
    );
    assert!(schema.fields.iter().any(|field| field.name == "graphic_id"));
    assert!(schema.fields.iter().any(|field| field.name == "name"));
    assert!(source.contains("file = \"pub/dpt001.epf\""));
    assert!(source.contains("builds = [\"server\", \"client\"]"));
    let layout = schema.layout("vanilla").unwrap();
    assert_eq!(
        layout.items.first().and_then(|item| item.field.as_deref()),
        Some("id")
    );
    assert_eq!(layout.file.as_deref(), Some("pub/dpt001.epf"));
}

#[test]
fn r12_custom_table_file_layouts_fit_900x700_and_1024x768() {
    let source = r#"
table = "pets"
label = "Pets"
singular = "Pet"
icon = "npcs"

[[fields]]
name = "name"
type = "string"
max_length = 32
label = "Name"

[layouts.vanilla]
file = "pub/dpt001.epf"
split = 50
builds = ["server", "client"]

[layouts.vanilla.header]
magic = "EPT"
"#;
    for (width, height, label) in [(1024, 768, "1024x768"), (900, 700, "900x700")] {
        let temp = TempDir::new(&format!("r12-custom-layouts-{label}"));
        let project_dir = temp.path.join("project");
        fs::create_dir_all(&project_dir).expect("project dir");
        let root = project_dir.to_string_lossy().into_owned();
        let mut project = Project::from_preset("0.3.x", "Custom Layouts").expect("preset");
        let mut known: Vec<String> = project.schemas.keys().cloned().collect();
        known.push("pets".to_owned());
        let known_refs: Vec<&str> = known.iter().map(String::as_str).collect();
        let schema = Schema::parse("schema/pets.toml", source, &known_refs).expect("pets schema");
        project.set_schema("pets", schema, source.as_bytes().to_vec());
        project.ensure_schema_table("pets");
        project.save(&NativeFs, &root).expect("save project");

        let (_hooks, mut h) = launch(project_dir, width, height);
        let doc = DocKey::Schema("pets".to_owned());
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        h.paint();
        h.paint();
        h.send(Msg::Schema(SchemaMsg::TabSelected {
            doc: doc.clone(),
            index: crate::schema_doc::TAB_LAYOUTS,
        }));
        h.paint();
        h.paint();
        let (
            scroll,
            scroll_rect,
            grid,
            grid_rect,
            header_grid,
            header_rect,
            file_label,
            file_edit,
            split_label,
            split_edit,
            builds_label,
            builds_checks,
            combo,
        ) = {
            let state = h
                .app()
                .documents
                .iter()
                .find(|document| document.key == doc)
                .and_then(|document| document.schema_doc.as_ref())
                .expect("schema document");
            let scroll = state.scrolls[crate::schema_doc::TAB_LAYOUTS];
            (
                scroll,
                h.widget_rect(scroll).expect("File Layouts scroll"),
                state.layout_grid,
                h.widget_rect(state.layout_grid).expect("layout grid"),
                state.layout_header_grid,
                h.widget_rect(state.layout_header_grid)
                    .expect("header grid"),
                state.layout_file_label,
                state.layout_file_edit,
                state.layout_split_label,
                state.layout_split_edit,
                state.layout_builds_label,
                state.layout_builds_checks,
                state.layout_combo,
            )
        };
        assert!(
            !h.ui()[scroll].scroll_bars().1,
            "{label}: custom table File Layouts has no sideways scrollbar"
        );
        for handle in [file_label, split_label, builds_label] {
            assert!(
                h.ui()[handle].is_visible(),
                "{label}: custom table layout file labels stay visible"
            );
        }
        assert!(
            h.ui()[combo].is_visible(),
            "{label}: custom table layout picker stays visible"
        );
        for handle in [file_edit, split_edit] {
            assert!(
                h.ui()[handle].is_visible(),
                "{label}: custom table layout file edits stay visible"
            );
        }
        for handle in builds_checks {
            assert!(
                h.ui()[handle].is_visible(),
                "{label}: custom table build checks stay visible"
            );
        }
        for (name, grid, rect) in [
            ("layout grid", grid, grid_rect),
            ("header grid", header_grid, header_rect),
        ] {
            assert!(
                rect.x >= scroll_rect.x - 1 && rect.right() < scroll_rect.right(),
                "{label}: {name} fits inside the page: {rect:?} vs {scroll_rect:?}"
            );
            let metrics = h.ui().theme_metrics();
            let border = metrics.field_border.max(0) * 2;
            let rows = h.ui()[grid].rows() as i32;
            let row_h = h.ui()[grid].row_height(0).max(1);
            let inner_h = (rect.height - border).max(0);
            let vbar = rows * row_h > (inner_h - row_h).max(0);
            let usable = rect.width
                - border
                - if vbar {
                    metrics.scrollbar_size.max(0)
                } else {
                    0
                };
            let total: i32 = h.ui()[grid]
                .columns()
                .iter()
                .map(|column| column.width())
                .sum();
            assert!(
                total <= usable + 1,
                "{label}: {name} has a horizontal scrollbar: {total} > {usable}"
            );
        }
        save_app_screenshot(
            &mut h,
            &format!("r12-custom-table-file-layouts-{label}.png"),
        );
    }
}
