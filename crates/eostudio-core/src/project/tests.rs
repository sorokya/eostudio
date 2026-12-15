use super::*;
use crate::keys::Key;
use crate::record::Value;
use crate::schema::presets;

fn key(name: &str) -> Key {
    Key::new(name).expect("valid key")
}

#[test]
fn fresh_project_round_trips_through_memory_fs_and_second_save_writes_nothing() {
    let fs = MemoryFs::new();
    let mut project = Project::from_preset("0.3.x", "Test Project", "0.3.x").unwrap();
    let items_schema = project.schema("items").unwrap().clone();
    let mut item = blank_record(&items_schema);
    item.insert("name".into(), Value::Str("Wooden Sword".into()));
    project.insert_record("items", key("wooden_sword"), item);
    project
        .lock
        .insert_if_missing("items", key("wooden_sword"), 1)
        .unwrap();
    project.mark_lock_dirty();
    project.save(&fs, "proj").unwrap();
    let writes_after_first = fs.write_count();
    assert!(writes_after_first > 10);

    let loaded = Project::load(&fs, "proj").unwrap();
    assert_eq!(loaded.manifest, project.manifest);
    assert_eq!(loaded.tables["items"].len(), 1);
    assert_eq!(
        loaded.tables["items"][&key("wooden_sword")]["name"],
        Value::Str("Wooden Sword".into())
    );
    assert_eq!(loaded.lock, project.lock);
    assert_eq!(loaded.schemas.len(), presets::TABLE_NAMES.len());

    let mut loaded = loaded;
    loaded.save(&fs, "proj").unwrap();
    assert_eq!(
        fs.write_count(),
        writes_after_first,
        "load -> save must not rewrite any file"
    );
}

#[test]
fn save_writes_only_the_dirty_record_and_deletes_removed_files() {
    let fs = MemoryFs::new();
    let mut project = Project::from_preset("0.3.x", "Dirty", "0.3.x").unwrap();
    let items_schema = project.schema("items").unwrap().clone();
    for (name, key_name) in [("Sword", "sword"), ("Shield", "shield")] {
        let mut item = blank_record(&items_schema);
        item.insert("name".into(), Value::Str(name.into()));
        project.insert_record("items", key(key_name), item);
    }
    project.save(&fs, "p").unwrap();

    let mut loaded = Project::load(&fs, "p").unwrap();
    let before = fs.write_count();
    loaded
        .record_mut("items", &key("sword"))
        .unwrap()
        .insert("name".into(), Value::Str("Sharp Sword".into()));
    loaded.save(&fs, "p").unwrap();
    assert_eq!(
        fs.write_count() - before,
        1,
        "only the edited record's file is written"
    );

    let before_delete = fs.write_count();
    loaded.remove_record("items", &key("shield"));
    loaded.save(&fs, "p").unwrap();
    assert_eq!(
        fs.write_count(),
        before_delete,
        "removing a file is not a write"
    );
    assert!(!fs.exists("p/items/shield.toml").unwrap());
    assert!(fs.exists("p/items/sword.toml").unwrap());
}

#[test]
fn new_project_files_include_schema_manifest_and_git_metadata() {
    let fs = MemoryFs::new();
    let manifest = Manifest::new("Fresh", "0.0.28", "0.0.28");
    create_project_files(&fs, "fresh", &manifest).unwrap();
    assert_eq!(
        fs.read("fresh/eostudio.toml").unwrap(),
        manifest.to_toml().as_bytes()
    );
    assert_eq!(
        fs.read("fresh/.gitattributes").unwrap(),
        format!("{}\n", idlock::gitattributes_line()).as_bytes()
    );
    assert_eq!(
        fs.read("fresh/.gitignore").unwrap(),
        project_gitignore().as_bytes()
    );
    for table in presets::TABLE_NAMES {
        assert!(
            fs.exists(&format!("fresh/schema/{table}.toml")).unwrap(),
            "missing schema/{table}.toml"
        );
    }
    assert!(fs.exists("fresh/ids.lock.toml").unwrap());
    let loaded = Project::load(&fs, "fresh").unwrap();
    assert_eq!(loaded.manifest, manifest);
    assert_eq!(loaded.tables["items"].len(), 0);
}

#[test]
fn manifest_round_trips_with_binary_header_metadata() {
    let mut project = Project::from_preset("0.0.28", "Headers", "0.0.28").unwrap();
    project.manifest.files.insert(
        "pub/dat001.eif".into(),
        BinaryFileMeta {
            checksums: vec![11, 22],
            version: Some(1),
            content_hash: hash_bytes(b"abc"),
            order: Some(vec![key("iron_sword"), key("wooden_sword")]),
        },
    );
    let text = project.manifest.to_toml();
    let parsed = Manifest::from_toml(&text).unwrap();
    assert_eq!(parsed, project.manifest);
    assert!(text.contains("order = [\"iron_sword\", \"wooden_sword\"]"));
}
