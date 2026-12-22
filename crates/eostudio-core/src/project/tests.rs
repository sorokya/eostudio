use super::*;
use crate::edit::{Command, RecordRef};
use crate::formulas::{FormulaField, Formulas};
use crate::keys::Key;
use crate::record::Value;
use crate::schema::presets;

fn key(name: &str) -> Key {
    Key::new(name).expect("valid key")
}

#[test]
fn fresh_project_round_trips_through_memory_fs_and_second_save_writes_nothing() {
    let fs = MemoryFs::new();
    let mut project = Project::from_preset("0.3.x", "Test Project").unwrap();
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
fn crlf_checkout_loads_clean_keeps_quest_text_and_rewrites_nothing() {
    let fs = MemoryFs::new();
    let mut project = Project::from_preset("0.3.x", "CRLF Checkout").unwrap();
    let items_schema = project.schema("items").unwrap().clone();
    let mut item = blank_record(&items_schema);
    item.insert("name".into(), Value::Str("Wooden Sword".into()));
    project.insert_record("items", key("wooden_sword"), item);
    project
        .lock
        .insert_if_missing("items", key("wooden_sword"), 1)
        .unwrap();
    project.mark_lock_dirty();
    let map_schema = project.map_schema().unwrap().clone();
    project.insert_map_document(
        key("test_map"),
        crate::map_model::MapDocument::empty(&map_schema),
    );
    project.insert_quest(
        key("intro"),
        QuestSource {
            dialect: QuestDialect::Original,
            text: "state Start\r\n{\r\n}\r\n".to_owned(),
        },
    );
    project.insert_quest(
        key("intro2"),
        QuestSource {
            dialect: QuestDialect::Original,
            text: "state Start\n{\n}\n".to_owned(),
        },
    );
    project.insert_client_file("help/index.txt".to_owned(), b"Hello\r\nWorld\r\n".to_vec());
    project.insert_client_file(
        "help/_meta.toml".to_owned(),
        b"files.\"index.ehf\".encoding = \"cp1252\"\n".to_vec(),
    );
    project.save(&fs, "proj").unwrap();

    // Simulate a Git for Windows checkout with core.autocrlf=true: every text
    // file in the working tree has CRLF line endings.
    for (path, bytes) in fs.snapshot() {
        if path.ends_with(".png") {
            continue;
        }
        let text_file = path.ends_with(".toml")
            || path.ends_with(".txt")
            || path.ends_with(".oqf")
            || path.ends_with(".eqf");
        if !text_file {
            continue;
        }
        let text = String::from_utf8(bytes).expect("text project file");
        if !text.contains("\r\n") {
            fs.write(&path, text.replace('\n', "\r\n").as_bytes())
                .unwrap();
        }
    }

    let writes = fs.write_count();
    let mut loaded = Project::load(&fs, "proj").unwrap();
    assert!(!loaded.is_dirty(), "a CRLF checkout opens clean");
    assert_eq!(
        loaded.tables["items"][&key("wooden_sword")]["name"],
        Value::Str("Wooden Sword".into())
    );
    assert!(loaded.map_documents.contains_key(&key("test_map")));
    assert_eq!(loaded.manifest, project.manifest);
    assert_eq!(loaded.lock, project.lock);
    assert_eq!(loaded.formulas, project.formulas);
    assert_eq!(
        loaded.quests[&key("intro")].text,
        "state Start\r\n{\r\n}\r\n",
        "a quest source keeps its CRLF bytes"
    );
    assert_eq!(
        loaded.quests[&key("intro2")].text,
        "state Start\r\n{\r\n}\r\n",
        "a CRLF-converted quest loads unchanged"
    );
    loaded.save(&fs, "proj").unwrap();
    assert_eq!(
        fs.write_count(),
        writes,
        "load -> save of a CRLF checkout rewrites no file"
    );

    // Opening an existing project must not add a .gitattributes file.
    assert!(!fs.exists("proj/.gitattributes").unwrap());
    let writes = fs.write_count();
    let mut old = Project::load(&fs, "proj").unwrap();
    assert!(!old.is_dirty());
    old.save(&fs, "proj").unwrap();
    assert_eq!(fs.write_count(), writes);
    assert!(!fs.exists("proj/.gitattributes").unwrap());
}

#[test]
fn formulas_toml_is_created_with_defaults_canonical_and_set_formula_undoes() {
    let fs = MemoryFs::new();
    let mut project = Project::from_preset("0.3.x", "Formula Project").unwrap();
    project.save(&fs, "proj").unwrap();
    let path = "proj/formulas.toml";
    assert!(fs.exists(path).unwrap());
    let bytes = fs.read(path).unwrap();
    let text = String::from_utf8(bytes).unwrap();
    assert_eq!(text, Formulas::defaults().to_toml());
    assert!(text.contains("[formulas.hit_rate]"));
    assert!(text.contains("[stat_groups.0]"));

    // Save again does not rewrite the canonical file.
    let writes = fs.write_count();
    let mut loaded = Project::load(&fs, "proj").unwrap();
    assert!(!loaded.is_dirty());
    loaded.save(&fs, "proj").unwrap();
    assert_eq!(fs.write_count(), writes);

    // Editing through the command stack marks the document dirty and undoes.
    let field = FormulaField::Named("hit_rate".into());
    let old = loaded.formulas.get(&field).unwrap().to_owned();
    let mut refs = crate::index::RefIndex::build(&loaded);
    let command = Command::SetFormula {
        field: field.clone(),
        old: old.clone(),
        new: "accuracy + 1".into(),
    };
    command.validate(&loaded).unwrap();
    command.apply(&mut loaded, &mut refs).unwrap();
    assert_eq!(loaded.formulas.get(&field), Some("accuracy + 1"));
    assert!(loaded.is_dirty());
    command.revert(&mut loaded, &mut refs).unwrap();
    assert_eq!(loaded.formulas.get(&field), Some(old.as_str()));

    // A project missing formulas.toml is rejected.
    fs.remove_file(path).unwrap();
    let error = Project::load(&fs, "proj").expect_err("missing formulas.toml is rejected");
    assert!(error.to_string().contains("formulas.toml"), "{error}");
    fs.write(path, Formulas::defaults().to_toml().as_bytes())
        .unwrap();
    let again = Project::load(&fs, "proj").unwrap();
    assert!(!again.is_dirty());
    assert_eq!(again.formulas, Formulas::defaults());

    // Unknown formula fields are rejected by command validation.
    let bad = Command::SetFormula {
        field: FormulaField::Named("nope".into()),
        old: String::new(),
        new: "1".into(),
    };
    assert!(bad.validate(&again).is_err());
    let _ = RecordRef::new("items", Key::new("x").unwrap());
}

#[test]
fn save_writes_only_the_dirty_record_and_deletes_removed_files() {
    let fs = MemoryFs::new();
    let mut project = Project::from_preset("0.3.x", "Dirty").unwrap();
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
    let manifest = Manifest::new("Fresh", "0.0.28");
    create_project_files(&fs, "fresh", &manifest).unwrap();
    assert_eq!(
        fs.read("fresh/eostudio.toml").unwrap(),
        manifest.to_toml().as_bytes()
    );
    assert_eq!(
        fs.read("fresh/.gitattributes").unwrap(),
        project_gitattributes().as_bytes()
    );
    assert!(
        String::from_utf8(fs.read("fresh/.gitattributes").unwrap())
            .unwrap()
            .contains("gfx/**/*.png filter=lfs diff=lfs merge=lfs -text")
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
    assert_eq!(
        fs.read("fresh/formulas.toml").unwrap(),
        Formulas::defaults().to_toml().as_bytes()
    );
    let loaded = Project::load(&fs, "fresh").unwrap();
    assert_eq!(loaded.manifest, manifest);
    assert_eq!(loaded.tables["items"].len(), 0);
    assert_eq!(
        ordered_target_names(&loaded.manifest.targets),
        vec!["client", "vanilla", "eoserv", "deep"]
    );
    assert_eq!(loaded.manifest.target_game_version(), "0.0.28");

    // A manifest passed with no targets still gets the four defaults on creation.
    let mut bare = Manifest::new("Bare", "0.3.x");
    bare.targets.clear();
    create_project_files(&fs, "bare", &bare).unwrap();
    let loaded = Project::load(&fs, "bare").unwrap();
    assert_eq!(
        ordered_target_names(&loaded.manifest.targets),
        vec!["client", "vanilla", "eoserv", "deep"]
    );
}

#[test]
fn manifest_round_trips_with_binary_header_metadata() {
    let mut project = Project::from_preset("0.0.28", "Headers").unwrap();
    project.manifest.files.insert(
        "pub/dat001.eif".into(),
        BinaryFileMeta {
            checksums: vec![11, 22],
            version: Some(1),
            content_hash: hash_bytes(b"abc"),
            order: Some(vec![key("iron_sword"), key("wooden_sword")]),
            eof: None,
        },
    );
    let text = project.manifest.to_toml();
    let parsed = Manifest::from_toml(&text).unwrap();
    assert_eq!(parsed, project.manifest);
    assert!(text.contains("order = [\"iron_sword\", \"wooden_sword\"]"));
}

#[test]
fn graphics_load_lazily_without_reading_pngs_and_save_only_changes() {
    use eostudio_egf::bitmap::{BitmapFormat, Rgba8Image};

    let fs = MemoryFs::new();
    let mut project = Project::from_preset("0.3.x", "Graphics").unwrap();
    let image = Rgba8Image::new(2, 1, vec![1, 2, 3, 255, 4, 5, 6, 255]).unwrap();
    let format = BitmapFormat::default_new();
    project
        .gfx_insert_image("gfx001", 1, &image, format.clone())
        .unwrap();
    project.save(&fs, "p").unwrap();
    assert!(fs.exists("p/gfx/gfx001/1.png").unwrap());
    let meta = String::from_utf8(fs.read("p/gfx/gfx001/_meta.toml").unwrap()).unwrap();
    assert!(meta.contains("[default]"), "{meta}");

    let reads_before = fs.read_paths().len();
    let loaded = Project::load(&fs, "p").unwrap();
    assert_eq!(loaded.gfx_file_names(), vec!["gfx001"]);
    assert_eq!(loaded.gfx_ids("gfx001"), vec![1]);
    assert_eq!(loaded.gfx_format("gfx001", 1), Some(&format));
    let load_reads = fs.read_paths()[reads_before..].to_vec();
    assert!(
        !load_reads.iter().any(|path| path.ends_with(".png")),
        "project load must not read PNGs: {load_reads:?}"
    );

    // Requesting the bitmap reads and decodes the PNG lazily.
    let decoded = loaded.gfx_load_image(&fs, "p", "gfx001", 1).unwrap();
    assert_eq!(decoded, image);
    assert!(
        fs.read_paths()
            .iter()
            .any(|path| path == "p/gfx/gfx001/1.png")
    );

    // Load -> save rewrites nothing.
    let mut loaded = loaded;
    let writes_before = fs.write_count();
    loaded.save(&fs, "p").unwrap();
    assert_eq!(fs.write_count(), writes_before);

    // A format-only edit rewrites only _meta.toml, not the PNG.
    let mut changed_format = format.clone();
    changed_format.bit_depth = 16;
    assert!(loaded.gfx_set_format("gfx001", 1, changed_format.clone()));
    let writes_before = fs.write_count();
    loaded.save(&fs, "p").unwrap();
    assert_eq!(fs.write_count() - writes_before, 1);
    assert_eq!(
        Project::load(&fs, "p").unwrap().gfx_format("gfx001", 1),
        Some(&changed_format)
    );

    // Adding a bitmap writes its PNG and the meta file.
    loaded
        .gfx_insert_image("gfx001", 2, &image, format.clone())
        .unwrap();
    let writes_before = fs.write_count();
    loaded.save(&fs, "p").unwrap();
    assert_eq!(fs.write_count() - writes_before, 2);

    // Removing it deletes the PNG and rewrites the meta file.
    assert!(loaded.gfx_remove_bitmap("gfx001", 2));
    let writes_before = fs.write_count();
    loaded.save(&fs, "p").unwrap();
    assert_eq!(fs.write_count() - writes_before, 1);
    assert!(!fs.exists("p/gfx/gfx001/2.png").unwrap());
}

#[test]
fn gfx_meta_lists_only_real_format_overrides() {
    use eostudio_egf::bitmap::{BitmapFormat, Rgba8Image};

    let fs = MemoryFs::new();
    let mut project = Project::from_preset("0.3.x", "Gfx Meta").unwrap();
    let format = BitmapFormat::default_new();

    // Same format, different dimensions: one default, no overrides.
    let first = Rgba8Image::new(2, 1, vec![1, 2, 3, 255, 4, 5, 6, 255]).unwrap();
    let second = Rgba8Image::new(3, 2, vec![7; 3 * 2 * 4]).unwrap();
    project
        .gfx_insert_image("gfx001", 1, &first, format.clone())
        .unwrap();
    project
        .gfx_insert_image("gfx001", 2, &second, format.clone())
        .unwrap();

    // Only the differing field is stored in the override.
    let mut changed = format.clone();
    changed.bit_depth = 16;
    project
        .gfx_insert_image("gfx001", 3, &first, changed.clone())
        .unwrap();

    project.save(&fs, "p").unwrap();
    let meta = String::from_utf8(fs.read("p/gfx/gfx001/_meta.toml").unwrap()).unwrap();
    assert!(meta.contains("bit_depth = 24"), "{meta}");
    assert!(!meta.contains("[overrides.1]"), "{meta}");
    assert!(!meta.contains("[overrides.2]"), "{meta}");
    let override_3 = meta
        .split("[overrides.3]")
        .nth(1)
        .and_then(|rest| rest.split("\n\n").next())
        .unwrap_or("");
    assert_eq!(
        override_3
            .lines()
            .filter(|line| !line.trim().is_empty())
            .count(),
        1,
        "override 3 should only list bit_depth:\n{meta}"
    );
    assert!(override_3.contains("bit_depth = 16"), "{meta}");

    let loaded = Project::load(&fs, "p").unwrap();
    assert_eq!(loaded.gfx_format("gfx001", 1), Some(&format));
    assert_eq!(loaded.gfx_format("gfx001", 2), Some(&format));
    assert_eq!(loaded.gfx_format("gfx001", 3), Some(&changed));
}

#[test]
fn quest_catalogue_override_is_loaded_and_merged_without_becoming_a_record_schema() {
    let fs = MemoryFs::new();
    let mut project = Project::from_preset("0.3.x", "Quest Catalogue").unwrap();
    project.save(&fs, "proj").unwrap();
    let override_toml = r#"
[[actions]]
name = "AddNpcText"
dialects = ["original", "eqf"]
doc = "Project override doc."
source = "project test"
params = [
  { name = "npc", type = "npc_behavior" },
  { name = "text", type = "string" },
]

[[actions]]
name = "ProjectOnly"
dialects = ["eqf"]
doc = "Project extension."
source = "project test"
params = [{ name = "amount", type = "int" }]
"#;
    fs.write("proj/schema/quests.toml", override_toml.as_bytes())
        .unwrap();

    let loaded = Project::load(&fs, "proj").unwrap();
    assert!(!loaded.schemas.contains_key("quests"));
    assert_eq!(
        loaded.quest_catalog_override.as_deref(),
        Some(override_toml)
    );
    let add = loaded
        .quest_catalog
        .entry(eostudio_quest::CallKind::Action, "AddNpcText")
        .expect("default entry overridden");
    assert_eq!(add.doc, "Project override doc.");
    assert!(
        loaded
            .quest_catalog
            .entry_for(
                eostudio_quest::CallKind::Action,
                "ProjectOnly",
                eostudio_quest::Dialect::EoPlus
            )
            .is_some(),
        "project extension action is merged in"
    );
    assert!(
        loaded
            .quest_catalog
            .entry(eostudio_quest::CallKind::Action, "GiveItem")
            .is_some(),
        "default entries remain"
    );

    // Saving an unchanged project with the override leaves the file alone.
    let writes = fs.write_count();
    let mut loaded = loaded;
    loaded.save(&fs, "proj").unwrap();
    assert_eq!(fs.write_count(), writes);
    assert_eq!(
        fs.read("proj/schema/quests.toml").unwrap(),
        override_toml.as_bytes()
    );

    // An invalid override fails with the file path.
    fs.write("proj/schema/quests.toml", b"[[actions]]\nname = \"Bad\"\n")
        .unwrap();
    let error = Project::load(&fs, "proj").expect_err("invalid override fails");
    assert!(error.to_string().contains("schema/quests.toml"), "{error}");
}
