//! R12: schema edits on an imported project through the app, including the
//! stored trailing `eof` manifest record, and undo restoring the old bytes.

use super::harness::*;
use crate::msg::{AddFieldOption, SchemaMsg};
use bevel::ModalResult;
use eostudio_core::project::{NativeFs, Project, blank_record};
use eostudio_formats::codec;
use eostudio_formats::vanilla;

fn wait_until(h: &mut Harness<App>, label: &str, mut done: impl FnMut(&App) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(300);
    while !done(h.app()) {
        assert!(Instant::now() < deadline, "timed out waiting for {label}");
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
}

fn build_and_wait(h: &mut Harness<App>, built_before: usize) -> Vec<u8> {
    h.send(Msg::Menu(MenuMsg::BuildTarget("vanilla".to_owned())));
    h.paint();
    wait_until(h, "vanilla build", |app| {
        app.build_state.active_token.is_none()
            && app
                .output_lines
                .iter()
                .filter(|line| line.starts_with("Built Vanilla Server:"))
                .count()
                > built_before
    });
    h.paint();
    h.paint();
    let output = h
        .app()
        .open
        .as_ref()
        .expect("open project")
        .path
        .join("build/vanilla/pub/dat001.eif");
    fs::read(output).expect("read built item file")
}

#[test]
fn imported_project_add_field_build_read_back_and_undo_restores_bytes() {
    let temp = TempDir::new("r12-eof-app");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config dir");

    // Import a small synthetic vanilla server folder into a project folder.
    let mut source = Project::from_preset("0.3.x", "Source").expect("preset");
    let schema = source.schema("items").expect("items").clone();
    let mut sword = blank_record(&schema);
    sword.insert("name".into(), Value::Str("Sword".into()));
    source.insert_record("items", Key::new("sword").unwrap(), sword);
    let server_files = vanilla::export(&mut source).expect("export source");
    let mut imported = Project::from_preset("0.3.x", "Imported").expect("preset");
    vanilla::import(&server_files, &mut imported).expect("import source");
    let root = project_dir.to_string_lossy().into_owned();
    imported
        .save(&NativeFs, &root)
        .expect("save imported project");
    assert!(
        imported.manifest.files["pub/dat001.eif"].eof.is_some(),
        "import keeps the trailing eof record in the manifest"
    );

    let hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1280, 800).expect("a GPU adapter");
    wait_until(&mut h, "project load", |app| app.open.is_some());
    h.paint();
    h.paint();

    let baseline = build_and_wait(&mut h, 0);

    let doc = DocKey::Schema("items".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    h.paint();
    h.paint();
    h.send(Msg::Schema(SchemaMsg::AddField {
        doc: doc.clone(),
        name: None,
    }));
    h.paint();
    h.send(Msg::Schema(SchemaMsg::AddFieldOption {
        doc: doc.clone(),
        key: AddFieldOption::Label,
        value: "Mana Regen".to_owned(),
    }));
    h.send(Msg::Schema(SchemaMsg::AddFieldOption {
        doc: doc.clone(),
        key: AddFieldOption::Store,
        value: "vanilla".to_owned(),
    }));
    h.paint();
    h.send(Msg::Schema(SchemaMsg::AddFieldResult {
        doc: doc.clone(),
        result: ModalResult::Ok,
    }));
    h.paint();
    h.paint();
    {
        let open = h.app().open.as_ref().expect("open project");
        let schema = open.project.schema("items").expect("items schema");
        let field = schema.field("mana_regen").expect("new field");
        assert!(
            schema
                .layout("vanilla")
                .unwrap()
                .items
                .iter()
                .any(|item| item.field.as_deref() == Some("mana_regen"))
        );
        assert_eq!(field.default, None);
        let eof = open.project.manifest.files["pub/dat001.eif"]
            .eof
            .as_ref()
            .expect("stored eof");
        assert_eq!(
            eof.get("mana_regen").and_then(toml::Value::as_integer),
            Some(0),
            "the schema change migrates the stored eof record"
        );
    }

    let changed = build_and_wait(&mut h, 1);
    {
        let open = h.app().open.as_ref().expect("open project");
        let schema = open.project.schema("items").expect("items").clone();
        let (_header, records) =
            codec::decode(&schema, "vanilla", &changed).expect("read built items back");
        let eof_record = records.last().expect("trailing eof");
        assert_eq!(eof_record.get("mana_regen"), Some(&Value::Int(0)));
        assert!(
            records
                .iter()
                .any(|record| record.get("mana_regen") == Some(&Value::Int(0))),
            "regular records also have the new field"
        );
    }

    h.send(Msg::Menu(MenuMsg::Undo));
    h.paint();
    h.paint();
    {
        let open = h.app().open.as_ref().expect("open project");
        let schema = open.project.schema("items").expect("items schema");
        assert!(schema.field("mana_regen").is_none());
        let eof = open.project.manifest.files["pub/dat001.eif"]
            .eof
            .as_ref()
            .expect("stored eof");
        assert!(eof.get("mana_regen").is_none());
    }

    let after_undo = build_and_wait(&mut h, 2);
    assert_eq!(
        after_undo, baseline,
        "undo then rebuild gives the same bytes as before the schema change"
    );
    let _ = hooks;
}
