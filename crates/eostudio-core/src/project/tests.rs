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

    // A missing formulas.toml no longer blocks the project: it is reported as
    // a broken file and is never written over until fixed.
    fs.remove_file(path).unwrap();
    let broken = Project::load(&fs, "proj").expect("broken formulas.toml does not block open");
    assert!(
        broken.broken_file("formulas.toml").is_some(),
        "missing formulas.toml is listed as broken"
    );
    assert!(!broken.is_dirty());
    fs.write(path, Formulas::defaults().to_toml().as_bytes())
        .unwrap();
    let mut again = Project::load(&fs, "proj").unwrap();
    assert!(!again.is_dirty());
    assert!(again.broken_file("formulas.toml").is_none());
    assert_eq!(again.formulas, Formulas::defaults());
    again.recompute_dirty();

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
        vec!["client", "vanilla", "eoserv", "deep", "reoserv"]
    );
    assert_eq!(loaded.manifest.target_game_version(), "0.0.28");

    // A manifest passed with no targets still gets the five defaults on creation.
    let mut bare = Manifest::new("Bare", "0.3.x");
    bare.targets.clear();
    create_project_files(&fs, "bare", &bare).unwrap();
    let loaded = Project::load(&fs, "bare").unwrap();
    assert_eq!(
        ordered_target_names(&loaded.manifest.targets),
        vec!["client", "vanilla", "eoserv", "deep", "reoserv"]
    );
}

#[test]
fn existing_project_keeps_its_old_targets_without_adding_reoserv() {
    let fs = MemoryFs::new();
    let mut project = Project::from_preset("0.3.x", "Old Targets").unwrap();
    project.manifest.targets.remove("reoserv");
    project.mark_manifest_dirty();
    project.save(&fs, "old").unwrap();
    let manifest_before = fs.read("old/eostudio.toml").unwrap();
    let writes_before = fs.write_count();
    let mut loaded = Project::load(&fs, "old").expect("old project opens");
    assert_eq!(
        ordered_target_names(&loaded.manifest.targets),
        vec!["client", "vanilla", "eoserv", "deep"],
        "an existing project keeps its four targets"
    );
    assert!(!loaded.manifest.targets.contains_key("reoserv"));
    assert!(
        !loaded.is_dirty(),
        "loading does not add a target or dirty the project"
    );
    assert_eq!(fs.write_count(), writes_before, "loading writes nothing");
    loaded.save(&fs, "old").unwrap();
    assert_eq!(
        fs.read("old/eostudio.toml").unwrap(),
        manifest_before,
        "saving the old project does not add a target"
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
    let mut project = Project::from_preset("0.3.x", "Quest Catalog").unwrap();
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

struct FailingFs {
    inner: MemoryFs,
    fail_at: std::sync::Mutex<u64>,
    writes: std::sync::Mutex<u64>,
}

impl FailingFs {
    fn new() -> Self {
        Self {
            inner: MemoryFs::new(),
            fail_at: std::sync::Mutex::new(u64::MAX),
            writes: std::sync::Mutex::new(0),
        }
    }
    fn fail_after(&self, extra: u64) {
        let writes = self.writes.lock().unwrap_or_else(|e| e.into_inner());
        *self.fail_at.lock().unwrap_or_else(|e| e.into_inner()) = *writes + extra;
    }
    fn stop_failing(&self) {
        *self.fail_at.lock().unwrap_or_else(|e| e.into_inner()) = u64::MAX;
    }
}

impl Fs for FailingFs {
    fn read(&self, path: &str) -> Result<Vec<u8>, FsError> {
        self.inner.read(path)
    }
    fn write(&self, path: &str, bytes: &[u8]) -> Result<(), FsError> {
        let mut writes = self.writes.lock().unwrap_or_else(|e| e.into_inner());
        *writes += 1;
        if *writes == *self.fail_at.lock().unwrap_or_else(|e| e.into_inner()) {
            return Err(FsError::other(path, "disk full"));
        }
        self.inner.write(path, bytes)
    }
    fn create_dir_all(&self, path: &str) -> Result<(), FsError> {
        self.inner.create_dir_all(path)
    }
    fn list_dir(&self, path: &str) -> Result<Vec<DirEntry>, FsError> {
        self.inner.list_dir(path)
    }
    fn exists(&self, path: &str) -> Result<bool, FsError> {
        self.inner.exists(path)
    }
    fn remove_file(&self, path: &str) -> Result<(), FsError> {
        self.inner.remove_file(path)
    }
}

#[test]
fn save_failure_writes_earlier_files_keeps_failed_and_later_items_dirty() {
    let fs = FailingFs::new();
    let mut project = Project::from_preset("0.3.x", "Save Failure").unwrap();
    let schema = project.schema("items").unwrap().clone();
    for name in ["alpha", "beta"] {
        let mut record = blank_record(&schema);
        record.insert("name".into(), Value::Str(name.to_owned()));
        project.insert_record("items", key(name), record);
    }
    project.save(&fs, "proj").unwrap();
    let mut project = Project::load(&fs, "proj").unwrap();
    for name in ["alpha", "beta"] {
        project
            .record_mut("items", &key(name))
            .unwrap()
            .insert("name".into(), Value::Str(format!("{name} edited")));
    }
    // The first dirty record writes, the second fails.
    fs.fail_after(2);
    let error = project.save(&fs, "proj").expect_err("second write fails");
    let message = error.to_string();
    assert!(message.contains("items/beta.toml"), "{message}");
    assert!(message.contains("disk full"), "{message}");
    let on_disk = String::from_utf8(fs.read("proj/items/alpha.toml").unwrap()).unwrap();
    assert!(on_disk.contains("alpha edited"), "{on_disk}");
    assert_eq!(
        project.tables["items"][&key("alpha")]["name"],
        Value::Str("alpha edited".into())
    );
    // The file that failed stays unsaved; the one written does not.
    assert!(!project.has_unsaved_path("items/alpha.toml"));
    assert!(project.has_unsaved_path("items/beta.toml"));
    assert!(project.is_dirty());
    let beta_on_disk = String::from_utf8(fs.read("proj/items/beta.toml").unwrap()).unwrap();
    assert!(beta_on_disk.contains("name = \"beta\""), "{beta_on_disk}");

    // Without the failure, the remaining item saves.
    fs.stop_failing();
    project.save(&fs, "proj").unwrap();
    assert!(!project.is_dirty());
    let beta_on_disk = String::from_utf8(fs.read("proj/items/beta.toml").unwrap()).unwrap();
    assert!(beta_on_disk.contains("beta edited"), "{beta_on_disk}");
}

#[test]
fn open_removes_temporary_files_left_by_a_crash() {
    let fs = MemoryFs::new();
    let mut project = Project::from_preset("0.3.x", "Temp Cleanup").unwrap();
    project.save(&fs, "proj").unwrap();
    fs.write("proj/.eostudio-tmp-123-0", b"partial").unwrap();
    fs.write("proj/items/.eostudio-tmp-99-4", b"partial")
        .unwrap();
    fs.write("proj/schema/.eostudio-tmp-7-2", b"partial")
        .unwrap();
    // Nothing in .git is touched.
    fs.write("proj/.git/.eostudio-tmp-keep", b"keep").unwrap();
    let loaded = Project::load(&fs, "proj").unwrap();
    assert!(!fs.exists("proj/.eostudio-tmp-123-0").unwrap());
    assert!(!fs.exists("proj/items/.eostudio-tmp-99-4").unwrap());
    assert!(!fs.exists("proj/schema/.eostudio-tmp-7-2").unwrap());
    assert!(fs.exists("proj/.git/.eostudio-tmp-keep").unwrap());
    assert!(
        loaded
            .load_notes
            .iter()
            .any(|note| note.contains("Removed 3 temporary file")),
        "{:?}",
        loaded.load_notes
    );
    assert!(
        crate::project::project_gitignore().contains(".eostudio-tmp-*"),
        "new projects ignore temporary save files"
    );
}

#[test]
fn broken_record_loads_without_blocking_and_is_never_saved_or_deleted() {
    let fs = MemoryFs::new();
    let mut project = Project::from_preset("0.3.x", "Broken File").unwrap();
    let schema = project.schema("items").unwrap().clone();
    for name in ["good", "bad"] {
        let mut record = blank_record(&schema);
        record.insert("name".into(), Value::Str(name.to_owned()));
        project.insert_record("items", key(name), record);
    }
    project.save(&fs, "proj").unwrap();
    let conflict = "<<<<<<< HEAD\nname = \"a\"\n=======\nname = \"b\"\n>>>>>>> other\n";
    fs.write("proj/items/bad.toml", b"this is not toml = = =\n")
        .unwrap();
    let mut loaded = Project::load(&fs, "proj").unwrap();
    assert!(loaded.tables["items"].contains_key(&key("good")));
    assert!(!loaded.tables["items"].contains_key(&key("bad")));
    let broken = loaded.broken_file("items/bad.toml").expect("broken listed");
    assert!(!broken.merge_conflict);
    assert!(broken.message.contains("TOML") || !broken.message.is_empty());
    assert!(
        !loaded
            .pending_save_paths()
            .iter()
            .any(|p| p == "items/bad.toml")
    );

    // Editing and removing other records never touches the broken file.
    loaded
        .record_mut("items", &key("good"))
        .unwrap()
        .insert("name".into(), Value::Str("Updated".into()));
    loaded.remove_record("items", &key("good"));
    loaded.save(&fs, "proj").unwrap();
    assert_eq!(
        fs.read("proj/items/bad.toml").unwrap(),
        b"this is not toml = = =\n"
    );
    assert!(!fs.exists("proj/items/good.toml").unwrap());

    // Conflict markers are reported as a merge conflict.
    fs.write("proj/items/bad.toml", conflict.as_bytes())
        .unwrap();
    let loaded = Project::load(&fs, "proj").unwrap();
    let broken = loaded.broken_file("items/bad.toml").expect("broken listed");
    assert!(broken.merge_conflict);
    assert_eq!(broken.reason(), "has a merge conflict");

    // Fixing the file reloads it and clears the broken entry.
    let fixed = String::from_utf8({
        let mut clean = Project::from_preset("0.3.x", "Clean").unwrap();
        let schema = clean.schema("items").unwrap().clone();
        let mut record = blank_record(&schema);
        record.insert("name".into(), Value::Str("Bad".into()));
        clean.insert_record("items", key("bad"), record);
        clean.save(&fs, "clean").unwrap();
        fs.read("clean/items/bad.toml").unwrap()
    })
    .unwrap();
    fs.write("proj/items/bad.toml", fixed.as_bytes()).unwrap();
    let mut loaded = loaded;
    let report = loaded.reload_changed(&fs, "proj", &["items/bad.toml".to_owned()]);
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert!(loaded.broken_file("items/bad.toml").is_none());
    assert!(loaded.tables["items"].contains_key(&key("bad")));
}

#[test]
fn recovery_restore_applies_unsaved_edits_and_keeps_disk_conflict_baseline() {
    let fs = MemoryFs::new();
    let mut project = Project::from_preset("0.3.x", "Recovery").unwrap();
    let schema = project.schema("items").unwrap().clone();
    let mut record = blank_record(&schema);
    record.insert("name".into(), Value::Str("Saved".into()));
    project.insert_record("items", key("sword"), record);
    project.save(&fs, "proj").unwrap();
    let mut live = Project::load(&fs, "proj").unwrap();
    live.record_mut("items", &key("sword"))
        .unwrap()
        .insert("name".into(), Value::Str("Unsaved".into()));
    let mem = MemoryFs::new();
    let mut scratch = live.clone();
    scratch.save(&mem, "").unwrap();
    let bytes = mem.snapshot().get("items/sword.toml").cloned().unwrap();
    let base = live.disk_baseline_hash("items/sword.toml");

    // Disk changed since the snapshot was taken.
    let disk_changed = String::from_utf8(fs.read("proj/items/sword.toml").unwrap())
        .unwrap()
        .replace("Saved", "Disk Changed");
    fs.write("proj/items/sword.toml", disk_changed.as_bytes())
        .unwrap();

    let mut reopened = Project::load(&fs, "proj").unwrap();
    let report = reopened.restore_recovery(
        &fs,
        "proj",
        &[crate::project::RecoveryRestoreItem {
            path: "items/sword.toml".to_owned(),
            bytes: Some(bytes),
            base_hash: base,
            utf8: false,
        }],
    );
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert_eq!(
        reopened.tables["items"][&key("sword")]["name"],
        Value::Str("Unsaved".into())
    );
    assert!(reopened.is_dirty());
    assert!(reopened.has_unsaved_path("items/sword.toml"));
    // Nothing was written to disk by the restore.
    let disk = String::from_utf8(fs.read("proj/items/sword.toml").unwrap()).unwrap();
    assert!(disk.contains("Disk Changed"), "{disk}");
    // Saving asks first because the disk version changed since recovery.
    assert_eq!(
        reopened.save_conflicts(&fs, "proj"),
        vec!["items/sword.toml".to_owned()]
    );
}

#[test]
fn recovery_restore_keeps_disk_baseline_for_failed_items() {
    let fs = MemoryFs::new();
    let mut project = Project::from_preset("0.3.x", "Recovery Baseline").unwrap();
    let schema = project.schema("items").unwrap().clone();
    for name in ["good", "bad"] {
        let mut record = blank_record(&schema);
        record.insert("name".into(), Value::Str(name.to_owned()));
        project.insert_record("items", key(name), record);
    }
    project.save(&fs, "proj").unwrap();
    let mut reopened = Project::load(&fs, "proj").unwrap();
    let original_bad = reopened.disk_baseline_hash("items/bad.toml");
    assert!(original_bad.is_some());

    let good_bytes = fs.read("proj/items/good.toml").expect("good file bytes");
    let good_text = String::from_utf8(good_bytes)
        .unwrap()
        .replace("name = \"good\"", "name = \"recovered\"");
    let report = reopened.restore_recovery(
        &fs,
        "proj",
        &[
            crate::project::RecoveryRestoreItem {
                path: "items/good.toml".to_owned(),
                bytes: Some(good_text.into_bytes()),
                base_hash: Some("recovered-good-base".to_owned()),
                utf8: false,
            },
            crate::project::RecoveryRestoreItem {
                path: "items/bad.toml".to_owned(),
                bytes: Some(b"name = [broken\n".to_vec()),
                base_hash: Some("recovered-bad-base".to_owned()),
                utf8: false,
            },
        ],
    );
    assert_eq!(report.errors.len(), 1, "{:?}", report.errors);
    assert_eq!(report.errors[0].path, "items/bad.toml");
    assert_eq!(
        reopened.disk_baseline_hash("items/good.toml").as_deref(),
        Some("recovered-good-base")
    );
    assert_eq!(
        reopened.disk_baseline_hash("items/bad.toml"),
        original_bad,
        "a failed restore leaves the disk baseline untouched"
    );
}

#[test]
fn recovery_keeps_and_restores_unencodable_quest_text_as_utf8() {
    let fs = MemoryFs::new();
    let mut project = Project::from_preset("0.3.x", "Recovery Quest").unwrap();
    let quest_key = key("intro");
    project.insert_quest(
        quest_key.clone(),
        QuestSource {
            dialect: QuestDialect::Original,
            text: "state Start\n{\n}\n".to_owned(),
        },
    );
    project.save(&fs, "proj").unwrap();
    let mut live = Project::load(&fs, "proj").unwrap();
    let unicode = "state Start\n{\n\taction ShowHint(\"arrow \u{2192} emoji \u{1F600}\")\n}\n";
    live.insert_quest(
        quest_key.clone(),
        QuestSource {
            dialect: QuestDialect::Original,
            text: unicode.to_owned(),
        },
    );
    // Save cannot encode the quest, but the snapshot keeps its UTF-8 text.
    assert!(
        live.save(&fs, "proj").is_err(),
        "CP1252 cannot encode arrow or emoji"
    );
    let recovery = live.recovery_files();
    assert!(recovery.warnings.is_empty(), "{:?}", recovery.warnings);
    let item = recovery
        .items
        .iter()
        .find(|item| item.path == "quests/intro.oqf")
        .expect("quest item in recovery");
    assert!(item.utf8, "quest text stored as UTF-8");
    assert_eq!(item.bytes.as_deref(), Some(unicode.as_bytes()));

    let mut reopened = Project::load(&fs, "proj").unwrap();
    let report = reopened.restore_recovery(&fs, "proj", &recovery.items);
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert_eq!(reopened.quests[&quest_key].text, unicode);
    assert!(reopened.has_unsaved_path("quests/intro.oqf"));
    let restored = reopened.recovery_files();
    let item = restored
        .items
        .iter()
        .find(|item| item.path == "quests/intro.oqf")
        .expect("restored quest still in recovery");
    assert!(item.utf8);
    assert_eq!(item.bytes.as_deref(), Some(unicode.as_bytes()));
}

#[test]
fn native_fs_write_is_atomic_and_keeps_permissions() {
    let dir = std::env::temp_dir().join(format!(
        "eostudio-core-native-fs-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join("record.toml");
    let target = path.to_string_lossy().into_owned();
    NativeFs.write(&target, b"old").expect("first write");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).expect("set mode");
    }
    NativeFs.write(&target, b"new").expect("replace");
    assert_eq!(std::fs::read(&path).unwrap(), b"new");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "existing permissions are preserved");
    }
    let leftovers: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| crate::project::is_temp_file_name(name))
        .collect();
    assert!(
        leftovers.is_empty(),
        "temporary files cleaned up: {leftovers:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn native_fs_write_many_replaces_files_atomically() {
    let dir = std::env::temp_dir().join(format!(
        "eostudio-core-native-many-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let first = dir.join("first.toml");
    let second = dir.join("second.toml");
    std::fs::write(&first, b"old").expect("seed first");
    let first_text = first.to_string_lossy().into_owned();
    let second_text = second.to_string_lossy().into_owned();
    let results = NativeFs.write_many(&[(&first_text, b"new"), (&second_text, b"created")]);
    assert_eq!(results.len(), 2);
    assert!(results.iter().all(Result::is_ok), "{results:?}");
    assert_eq!(std::fs::read(&first).unwrap(), b"new");
    assert_eq!(std::fs::read(&second).unwrap(), b"created");
    let leftovers: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| crate::project::is_temp_file_name(name))
        .collect();
    assert!(
        leftovers.is_empty(),
        "temporary files cleaned up: {leftovers:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "timing probe (run with --ignored --nocapture)"]
fn timing_native_fs_sync_and_batch() {
    use std::time::Instant;
    let dir = std::env::temp_dir().join(format!(
        "eostudio-core-native-timing-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    const COUNT: usize = 500;
    let paths: Vec<String> = (0..COUNT)
        .map(|index| {
            dir.join(format!("file-{index:04}.toml"))
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    let body = b"name = \"Timing Probe\"\nvalue = 1234567890\n";
    for path in &paths {
        std::fs::write(path, b"old").expect("seed");
    }
    let single = Instant::now();
    for path in &paths {
        NativeFs.write(path, body).expect("single write");
    }
    let single_elapsed = single.elapsed();
    let pairs: Vec<(&str, &[u8])> = paths
        .iter()
        .map(|path| (path.as_str(), &body[..]))
        .collect();
    let batch = Instant::now();
    let results = NativeFs.write_many(&pairs);
    let batch_elapsed = batch.elapsed();
    assert!(results.iter().all(Result::is_ok), "{results:?}");
    eprintln!(
        "timing native_fs: {COUNT} small files, single sync {:.1} ms ({:.2} ms/file), batch {:.1} ms ({:.2} ms/file)",
        single_elapsed.as_secs_f64() * 1000.0,
        single_elapsed.as_secs_f64() * 1000.0 / COUNT as f64,
        batch_elapsed.as_secs_f64() * 1000.0,
        batch_elapsed.as_secs_f64() * 1000.0 / COUNT as f64
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn broken_lock_and_graphics_meta_do_not_block_open_or_get_overwritten() {
    let fs = MemoryFs::new();
    let mut project = Project::from_preset("0.3.x", "Broken Others").unwrap();
    let schema = project.schema("items").unwrap().clone();
    let mut record = blank_record(&schema);
    record.insert("name".into(), Value::Str("Sword".into()));
    project.insert_record("items", key("sword"), record);
    project
        .lock
        .insert_if_missing("items", key("sword"), 1)
        .unwrap();
    project.mark_lock_dirty();
    project.save(&fs, "proj").unwrap();
    fs.write("proj/ids.lock.toml", b"[items]\nsword = \"not a number\"\n")
        .unwrap();
    fs.write("proj/gfx/gfx001/1.png", b"not a real png yet")
        .unwrap();
    fs.write("proj/gfx/gfx001/_meta.toml", b"this is not meta = =")
        .unwrap();
    let mut loaded = Project::load(&fs, "proj").unwrap();
    assert!(loaded.tables["items"].contains_key(&key("sword")));
    assert!(loaded.broken_file("ids.lock.toml").is_some());
    assert!(loaded.broken_file("gfx/gfx001/_meta.toml").is_some());
    assert!(loaded.lock.is_empty());
    loaded
        .record_mut("items", &key("sword"))
        .unwrap()
        .insert("name".into(), Value::Str("Changed".into()));
    loaded.save(&fs, "proj").unwrap();
    assert_eq!(
        fs.read("proj/ids.lock.toml").unwrap(),
        b"[items]\nsword = \"not a number\"\n"
    );
    assert_eq!(
        fs.read("proj/gfx/gfx001/_meta.toml").unwrap(),
        b"this is not meta = ="
    );
}

#[test]
fn crash_during_save_leaves_partial_disk_but_recovery_restores_what_was_unsaved() {
    let fs = FailingFs::new();
    let mut project = Project::from_preset("0.3.x", "Crash Save").unwrap();
    let schema = project.schema("items").unwrap().clone();
    for name in ["alpha", "beta"] {
        let mut record = blank_record(&schema);
        record.insert("name".into(), Value::Str(name.to_owned()));
        project.insert_record("items", key(name), record);
    }
    project.save(&fs, "proj").unwrap();
    let mut project = Project::load(&fs, "proj").unwrap();
    for name in ["alpha", "beta"] {
        project
            .record_mut("items", &key(name))
            .unwrap()
            .insert("name".into(), Value::Str(format!("{name} edited")));
    }
    let recovery = project.recovery_files().items;
    assert_eq!(recovery.len(), 2, "{recovery:?}");
    // Fail on the second record write: alpha is written, beta is not.
    fs.fail_after(2);
    project
        .save(&fs, "proj")
        .expect_err("save stops on the failing write");
    fs.stop_failing();

    // The project still opens after the crash, and the recovery snapshot puts
    // both unsaved edits back (alpha as unsaved again, beta never reached disk).
    let mut reopened = Project::load(&fs, "proj").expect("opens after failed save");
    let report = reopened.restore_recovery(&fs, "proj", &recovery);
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert_eq!(
        reopened.tables["items"][&key("alpha")]["name"],
        Value::Str("alpha edited".into())
    );
    assert_eq!(
        reopened.tables["items"][&key("beta")]["name"],
        Value::Str("beta edited".into())
    );
    assert!(reopened.has_unsaved_path("items/alpha.toml"));
    assert!(reopened.has_unsaved_path("items/beta.toml"));
    let beta_disk = String::from_utf8(fs.read("proj/items/beta.toml").unwrap()).unwrap();
    assert!(beta_disk.contains("name = \"beta\""), "{beta_disk}");
}

#[test]
fn native_fs_only_removes_stale_temp_files_and_bulk_writes_atomically() {
    let dir = std::env::temp_dir().join(format!(
        "eostudio-core-native-temp-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let temp = dir.join(".eostudio-tmp-fresh");
    let temp_text = temp.to_string_lossy().into_owned();
    std::fs::write(&temp, b"partial").expect("temp file");
    assert!(
        !NativeFs
            .remove_temp_if_stale(&temp_text, crate::project::STALE_TEMP_AGE)
            .unwrap(),
        "fresh temporary file from another window is left alone"
    );
    assert!(temp.exists());
    std::thread::sleep(std::time::Duration::from_millis(5));
    assert!(
        NativeFs
            .remove_temp_if_stale(&temp_text, std::time::Duration::from_millis(1))
            .unwrap(),
        "old temporary file is cleaned"
    );
    assert!(!temp.exists());

    let bulk = dir.join("bulk.bin");
    let bulk_text = bulk.to_string_lossy().into_owned();
    NativeFs
        .write_bulk(&bulk_text, b"first")
        .expect("bulk write");
    NativeFs
        .write_bulk(&bulk_text, b"second")
        .expect("bulk replace");
    assert_eq!(std::fs::read(&bulk).unwrap(), b"second");

    #[cfg(unix)]
    {
        let target = dir.join("target.toml");
        std::fs::write(&target, b"old").expect("target");
        let link = dir.join("link.toml");
        std::os::unix::fs::symlink(&target, &link).expect("symlink");
        let link_text = link.to_string_lossy().into_owned();
        NativeFs
            .write(&link_text, b"new")
            .expect("write through link");
        assert!(
            std::fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink(),
            "the link stays a link"
        );
        assert_eq!(std::fs::read(&target).unwrap(), b"new");
        assert_eq!(std::fs::read(&link).unwrap(), b"new");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------
// r5-look review: edits made while a background save is held stay dirty
// ---------------------------------------------------------------------------

fn r5_background_save_base() -> (MemoryFs, Project) {
    use crate::gfx_layers::{GfxFrameLayers, GfxLayer, GfxLayerKey};
    use crate::gfx_sheet::SheetRect;
    use crate::map_model::MapDocument;
    use eostudio_egf::bitmap::{BitmapFormat, Rgba8Image};
    use eostudio_egf::png::encode_png;

    let fs = MemoryFs::new();
    let mut project = Project::from_preset("0.3.x", "Background Save").unwrap();
    let items_schema = project.schema("items").unwrap().clone();
    let mut item = blank_record(&items_schema);
    item.insert("name".into(), Value::Str("Old Item".into()));
    project.insert_record("items", key("test_item"), item);
    let map_schema = project.map_schema().unwrap().clone();
    project.insert_map_document(key("test_map"), MapDocument::empty(&map_schema));
    project.insert_quest(
        key("test_quest"),
        QuestSource {
            dialect: QuestDialect::Original,
            text: "state Start\n{\n}\n".to_owned(),
        },
    );
    project.set_quest_meta(
        key("test_quest"),
        Some(QuestMeta {
            title: "Old Title".to_owned(),
        }),
    );
    project.insert_quest(
        key("test_quest_plain"),
        QuestSource {
            dialect: QuestDialect::Original,
            text: "state Start\n{\n}\n".to_owned(),
        },
    );
    project.insert_client_file("help/readme.txt".to_owned(), b"Old text".to_vec());
    let image = Rgba8Image::new(2, 2, [255, 0, 0, 255].repeat(4)).unwrap();
    let png = encode_png(&image).unwrap();
    project.gfx_insert_png("gfx001", 1, png.clone(), BitmapFormat::default_new());
    project.gfx_insert_png("gfx002", 1, png.clone(), BitmapFormat::default_new());
    project.gfx_insert_png("gfx003", 1, png, BitmapFormat::default_new());
    let layer_key = GfxLayerKey::new("gfx001", 1, 1, 0);
    project.set_gfx_frame_layers(
        layer_key,
        Some(GfxFrameLayers {
            rect: SheetRect::new(0, 0, 2, 2),
            layers: vec![
                GfxLayer {
                    name: "Base".to_owned(),
                    visible: true,
                    image: image.clone(),
                },
                GfxLayer {
                    name: "Top".to_owned(),
                    visible: true,
                    image,
                },
            ],
        }),
    );
    project.save(&fs, "proj").unwrap();
    let project = Project::load(&fs, "proj").unwrap();
    assert!(!project.is_dirty(), "base project is clean");
    (fs, project)
}

fn r5_assert_disk_matches_model(project: &mut Project, fs: &MemoryFs, label: &str) {
    project.save(fs, "proj").unwrap();
    let loaded = Project::load(fs, "proj").unwrap();
    assert_eq!(
        project.canonical_snapshot(),
        loaded.canonical_snapshot(),
        "{label}: loaded project equals the model after the second save"
    );
    assert_eq!(
        project.graphics.files.len(),
        loaded.graphics.files.len(),
        "{label}: graphics files match after reload"
    );
    for (file, gfx) in &project.graphics.files {
        let loaded_gfx = loaded
            .graphics
            .files
            .get(file)
            .unwrap_or_else(|| panic!("{label}: loaded has {file}"));
        assert_eq!(
            gfx.bitmaps.keys().collect::<Vec<_>>(),
            loaded_gfx.bitmaps.keys().collect::<Vec<_>>(),
            "{label}: bitmap ids match in {file}"
        );
        for (id, bitmap) in &gfx.bitmaps {
            let loaded_bitmap = &loaded_gfx.bitmaps[id];
            assert_eq!(
                bitmap.format, loaded_bitmap.format,
                "{label}: format matches for {file}/{id}"
            );
            assert_eq!(
                project.gfx_png_bytes(fs, "proj", file, *id).unwrap(),
                loaded.gfx_png_bytes(fs, "proj", file, *id).unwrap(),
                "{label}: PNG bytes match for {file}/{id}"
            );
        }
    }
}

fn r5_run_save_scenario(
    label: &str,
    start: impl FnOnce(&mut Project),
    during: impl FnOnce(&mut Project),
) {
    let (fs, mut project) = r5_background_save_base();
    start(&mut project);
    assert!(project.is_dirty(), "{label}: starting change is dirty");
    let ops = project.prepare_save_excluding(&BTreeSet::new());
    let report = crate::project::run_save_ops(&fs, "proj", &ops, false);
    assert!(report.failures.is_empty(), "{label}: save ran");
    during(&mut project);
    project.finish_save("proj", &ops, report).unwrap();
    assert!(
        project.is_dirty(),
        "{label}: change made while the save was held stays dirty"
    );
    r5_assert_disk_matches_model(&mut project, &fs, label);
}

#[test]
fn changes_made_while_a_background_save_is_held_stay_dirty_for_every_kind() {
    use crate::gfx_layers::{GfxFrameLayers, GfxLayer, GfxLayerKey};
    use crate::gfx_sheet::SheetRect;
    use eostudio_egf::bitmap::{BitmapFormat, Rgba8Image};

    let edit_item = |project: &mut Project, name: &str| {
        project
            .record_mut("items", &key("test_item"))
            .unwrap()
            .insert("name".into(), Value::Str(name.into()));
    };
    let edit_map = |project: &mut Project, name: &str| {
        project
            .map_documents
            .get_mut(&key("test_map"))
            .unwrap()
            .header
            .insert("name".into(), Value::Str(name.into()));
        project.mark_map_dirty(&key("test_map"));
    };
    let edit_quest = |project: &mut Project, text: &str| {
        project.quests.get_mut(&key("test_quest")).unwrap().text = text.to_owned();
        project.mark_quest_dirty(&key("test_quest"));
    };
    let edit_quest_meta = |project: &mut Project, title: &str| {
        project.set_quest_meta(
            key("test_quest"),
            Some(QuestMeta {
                title: title.to_owned(),
            }),
        );
    };
    let edit_schema = |project: &mut Project, comment: &str| {
        let bytes = project.schema_files.get_mut("items").unwrap();
        bytes.extend_from_slice(comment.as_bytes());
        project.mark_schema_dirty("items");
    };
    let edit_formulas = |project: &mut Project, expression: &str| {
        project
            .formulas
            .set(&FormulaField::named("hit_rate"), expression.to_owned());
        project.dirty.formulas = true;
        project.touch();
    };
    let edit_client = |project: &mut Project, text: &[u8]| {
        project.insert_client_file("help/readme.txt".to_owned(), text.to_vec());
    };
    let edit_png = |project: &mut Project, color: [u8; 4]| {
        let image = Rgba8Image::new(2, 2, color.repeat(4)).unwrap();
        let png = eostudio_egf::png::encode_png(&image).unwrap();
        project.gfx_insert_png("gfx002", 1, png, BitmapFormat::default_new());
    };
    let edit_layers = |project: &mut Project, name: &str, color: [u8; 4]| {
        let image = Rgba8Image::new(2, 2, color.repeat(4)).unwrap();
        project
            .gfx_insert_image("gfx001", 1, &image, BitmapFormat::default_new())
            .unwrap();
        project.set_gfx_frame_layers(
            GfxLayerKey::new("gfx001", 1, 1, 0),
            Some(GfxFrameLayers {
                rect: SheetRect::new(0, 0, 2, 2),
                layers: vec![
                    GfxLayer {
                        name: name.to_owned(),
                        visible: true,
                        image: image.clone(),
                    },
                    GfxLayer {
                        name: "Top".to_owned(),
                        visible: true,
                        image,
                    },
                ],
            }),
        );
    };
    let edit_meta = |project: &mut Project, depth: u16| {
        project.gfx_set_format(
            "gfx003",
            1,
            BitmapFormat {
                bit_depth: depth,
                compression: 0,
                masks: None,
            },
        );
    };

    let base_map_name = {
        let (_, base) = r5_background_save_base();
        let schema = base.map_schema().unwrap();
        crate::map_model::map_name(&base.map_documents[&key("test_map")], schema).to_owned()
    };

    // Record: edited, deleted and undone back while the save runs.
    r5_run_save_scenario(
        "record edited again",
        |p| edit_item(p, "Saved Item"),
        |p| edit_item(p, "During Save"),
    );
    r5_run_save_scenario(
        "record deleted",
        |p| edit_item(p, "Saved Item"),
        |p| {
            p.remove_record("items", &key("test_item"));
        },
    );
    r5_run_save_scenario(
        "record undone to old",
        |p| edit_item(p, "Saved Item"),
        |p| edit_item(p, "Old Item"),
    );

    // Map: edited, deleted and undone back.
    r5_run_save_scenario(
        "map edited again",
        |p| edit_map(p, "Saved Map"),
        |p| edit_map(p, "During Save"),
    );
    r5_run_save_scenario(
        "map deleted",
        |p| edit_map(p, "Saved Map"),
        |p| {
            p.remove_map_document(&key("test_map"));
        },
    );
    r5_run_save_scenario(
        "map undone to old",
        |p| edit_map(p, "Saved Map"),
        |p| edit_map(p, &base_map_name),
    );

    // Quest source: edited, deleted and undone back.
    r5_run_save_scenario(
        "quest source edited again",
        |p| edit_quest(p, "state Saved\n{\n}\n"),
        |p| edit_quest(p, "state During\n{\n}\n"),
    );
    r5_run_save_scenario(
        "quest source deleted",
        |p| edit_quest(p, "state Saved\n{\n}\n"),
        |p| {
            p.remove_quest(&key("test_quest"));
        },
    );
    r5_run_save_scenario(
        "quest source undone to old",
        |p| edit_quest(p, "state Saved\n{\n}\n"),
        |p| edit_quest(p, "state Start\n{\n}\n"),
    );

    // Quest metadata title: edited, deleted and undone back.
    r5_run_save_scenario(
        "quest title edited again",
        |p| edit_quest_meta(p, "Saved Title"),
        |p| edit_quest_meta(p, "During Title"),
    );
    r5_run_save_scenario(
        "quest title deleted",
        |p| edit_quest_meta(p, "Saved Title"),
        |p| p.set_quest_meta(key("test_quest"), None),
    );
    r5_run_save_scenario(
        "quest title undone to old",
        |p| edit_quest_meta(p, "Saved Title"),
        |p| edit_quest_meta(p, "Old Title"),
    );

    // Schema and formulas: edited and undone back.
    r5_run_save_scenario(
        "schema edited again",
        |p| edit_schema(p, "\n# saved\n"),
        |p| edit_schema(p, "\n# during\n"),
    );
    r5_run_save_scenario(
        "schema undone to old",
        |p| edit_schema(p, "\n# saved\n"),
        |p| {
            let bytes = p.schema_files.get_mut("items").unwrap();
            let saved = b"\n# saved\n";
            assert!(bytes.ends_with(saved));
            bytes.truncate(bytes.len() - saved.len());
            p.mark_schema_dirty("items");
        },
    );
    r5_run_save_scenario(
        "formulas edited again",
        |p| edit_formulas(p, "accuracy + 1"),
        |p| edit_formulas(p, "accuracy + 2"),
    );
    r5_run_save_scenario(
        "formulas undone to old",
        |p| edit_formulas(p, "accuracy + 1"),
        |p| {
            edit_formulas(
                p,
                Formulas::defaults()
                    .get(&FormulaField::named("hit_rate"))
                    .unwrap(),
            )
        },
    );

    // Client text: edited, deleted and undone back.
    r5_run_save_scenario(
        "client text edited again",
        |p| edit_client(p, b"Saved text"),
        |p| edit_client(p, b"During save"),
    );
    r5_run_save_scenario(
        "client text deleted",
        |p| edit_client(p, b"Saved text"),
        |p| {
            p.remove_client_file("help/readme.txt");
        },
    );
    r5_run_save_scenario(
        "client text undone to old",
        |p| edit_client(p, b"Saved text"),
        |p| edit_client(p, b"Old text"),
    );

    // PNG: edited, deleted and undone back.
    r5_run_save_scenario(
        "png edited again",
        |p| edit_png(p, [0, 0, 255, 255]),
        |p| edit_png(p, [255, 255, 0, 255]),
    );
    r5_run_save_scenario(
        "png deleted",
        |p| edit_png(p, [0, 0, 255, 255]),
        |p| {
            p.gfx_remove_bitmap("gfx002", 1);
        },
    );
    r5_run_save_scenario(
        "png undone to old",
        |p| edit_png(p, [0, 0, 255, 255]),
        |p| edit_png(p, [255, 0, 0, 255]),
    );

    // Layer files: painted again, deleted and undone back.
    r5_run_save_scenario(
        "layers edited again",
        |p| edit_layers(p, "Saved Layer", [0, 255, 0, 255]),
        |p| edit_layers(p, "During Layer", [0, 0, 255, 255]),
    );
    r5_run_save_scenario(
        "layers deleted",
        |p| edit_layers(p, "Saved Layer", [0, 255, 0, 255]),
        |p| {
            p.set_gfx_frame_layers(GfxLayerKey::new("gfx001", 1, 1, 0), None);
        },
    );
    r5_run_save_scenario(
        "layers undone to old",
        |p| edit_layers(p, "Saved Layer", [0, 255, 0, 255]),
        |p| edit_layers(p, "Base", [255, 0, 0, 255]),
    );

    // Metadata: edited, deleted with the file and undone back.
    r5_run_save_scenario(
        "meta edited again",
        |p| edit_meta(p, 32),
        |p| edit_meta(p, 24),
    );
    r5_run_save_scenario(
        "meta deleted",
        |p| edit_meta(p, 32),
        |p| {
            p.gfx_remove_file("gfx003");
        },
    );
    r5_run_save_scenario(
        "meta undone to old",
        |p| edit_meta(p, 32),
        |p| edit_meta(p, 24),
    );
}

#[derive(Clone, Copy)]
enum R5UndoEnd {
    Undo,
    UndoRedo,
}

type R5UndoCase<'a> = (&'a str, Box<dyn Fn(&Project, &MemoryFs) -> Command + 'a>);

fn r5_layer_snapshot(frame: &crate::gfx_layers::GfxFrameLayers) -> crate::edit::GfxLayersSnapshot {
    use crate::edit::GfxLayerSnapshot;
    crate::edit::GfxLayersSnapshot {
        rect: frame.rect,
        layers: frame
            .layers
            .iter()
            .map(|layer| GfxLayerSnapshot {
                name: layer.name.clone(),
                visible: layer.visible,
                png: eostudio_egf::png::encode_png(&layer.image).expect("layer png"),
            })
            .collect(),
    }
}

fn r5_real_undo_scenario(
    label: &str,
    end: R5UndoEnd,
    make_command: impl FnOnce(&Project, &MemoryFs) -> Command,
) {
    let (fs, mut project) = r5_background_save_base();
    let mut refs = crate::index::RefIndex::build(&project);
    let mut stack = crate::edit::UndoStack::new();
    let mut command = make_command(&project, &fs);
    command.capture_gfx_layers(&project).unwrap();
    command
        .validate(&project)
        .unwrap_or_else(|error| panic!("{label}: command validates: {error}"));
    command
        .apply(&mut project, &mut refs)
        .unwrap_or_else(|error| panic!("{label}: command applies: {error}"));
    stack.push(command, false);
    assert!(project.is_dirty(), "{label}: starting change is dirty");
    let ops = project.prepare_save_excluding(&BTreeSet::new());
    assert!(
        !ops.is_empty(),
        "{label}: starting change prepares save ops"
    );
    let report = crate::project::run_save_ops(&fs, "proj", &ops, false);
    assert!(report.failures.is_empty(), "{label}: save ran");
    match end {
        R5UndoEnd::Undo => {
            assert!(
                stack.undo(&mut project, &mut refs).unwrap(),
                "{label}: undo changes the project"
            );
        }
        R5UndoEnd::UndoRedo => {
            assert!(
                stack.undo(&mut project, &mut refs).unwrap(),
                "{label}: undo changes the project"
            );
            assert!(
                stack.redo(&mut project, &mut refs).unwrap(),
                "{label}: redo changes the project"
            );
        }
    }
    project.finish_save("proj", &ops, report).unwrap();
    match end {
        R5UndoEnd::Undo => {
            assert!(
                project.is_dirty(),
                "{label}: undone change is dirty against the newer disk file"
            );
            assert!(
                !project.pending_save_paths().is_empty(),
                "{label}: undone change stays scheduled for save"
            );
            r5_assert_disk_matches_model(&mut project, &fs, label);
            for file in project.graphics.files.keys() {
                assert!(
                    fs.exists(&format!("proj/gfx/{file}/_meta.toml")).unwrap(),
                    "{label}: _meta.toml for {file} exists after the follow-up save"
                );
            }
        }
        R5UndoEnd::UndoRedo => {
            assert!(
                !project.is_dirty(),
                "{label}: undo then redo matches the saved disk state"
            );
            let loaded = Project::load(&fs, "proj").unwrap();
            assert_eq!(
                project.canonical_snapshot(),
                loaded.canonical_snapshot(),
                "{label}: disk already equals the model after undo+redo"
            );
            let writes = fs.write_count();
            project.save(&fs, "proj").unwrap();
            assert_eq!(
                fs.write_count(),
                writes,
                "{label}: undo+redo leaves nothing to save"
            );
        }
    }
}

#[test]
fn real_undo_while_save_is_held_is_not_lost_for_any_kind() {
    use crate::edit::{
        Command, FieldPath, GfxLayersSnapshot, GfxSnapshot, RecordRef, create_named_map_command,
        create_named_quest_command, create_named_record_command, delete_map_command,
        delete_quest_command, delete_record_command, set_quest_meta_command,
        set_quest_source_command,
    };
    use crate::formulas::FormulaField;
    use crate::gfx_layers::GfxLayerKey;
    use crate::map_model::map_name;
    use crate::project::QuestMeta;
    use crate::schema_edit::SchemaCommand;
    use eostudio_egf::bitmap::{BitmapFormat, Rgba8Image};

    let item_target = || RecordRef::new("items", key("test_item"));
    let item_edit = |p: &Project, _fs: &MemoryFs| {
        let _ = p;
        Command::SetValue {
            target: item_target(),
            path: FieldPath::new("name"),
            old: Value::Str("Old Item".into()),
            new: Value::Str("Saved Item".into()),
        }
    };
    let item_create = |p: &Project, _fs: &MemoryFs| {
        create_named_record_command(p, "items", "Created Item").unwrap()
    };
    let item_delete =
        |p: &Project, _fs: &MemoryFs| delete_record_command(p, "items", &key("test_item")).unwrap();

    let map_edit = |p: &Project, _fs: &MemoryFs| {
        let schema = p.map_schema().unwrap();
        let old = map_name(&p.map_documents[&key("test_map")], schema).to_owned();
        Command::SetMapHeader {
            map: key("test_map"),
            path: FieldPath::new("name"),
            old: Value::Str(old),
            new: Value::Str("Saved Map".into()),
        }
    };
    let map_create =
        |p: &Project, _fs: &MemoryFs| create_named_map_command(p, "Created Map", 5, 5).unwrap();
    let map_delete = |p: &Project, _fs: &MemoryFs| delete_map_command(p, &key("test_map")).unwrap();

    let quest_edit = |p: &Project, _fs: &MemoryFs| {
        set_quest_source_command(
            p,
            &key("test_quest"),
            QuestSource {
                dialect: QuestDialect::Original,
                text: "state Saved\n{\n}\n".to_owned(),
            },
        )
        .unwrap()
    };
    let quest_create = |p: &Project, _fs: &MemoryFs| {
        create_named_quest_command(p, QuestDialect::Original, "Created Quest").unwrap()
    };
    let quest_delete =
        |p: &Project, _fs: &MemoryFs| delete_quest_command(p, &key("test_quest")).unwrap();

    let quest_title_edit = |p: &Project, _fs: &MemoryFs| {
        set_quest_meta_command(
            p,
            &key("test_quest"),
            Some(QuestMeta {
                title: "Saved Title".to_owned(),
            }),
        )
        .unwrap()
    };
    let quest_title_create = |p: &Project, _fs: &MemoryFs| {
        set_quest_meta_command(
            p,
            &key("test_quest_plain"),
            Some(QuestMeta {
                title: "Created Title".to_owned(),
            }),
        )
        .unwrap()
    };
    let quest_title_delete =
        |p: &Project, _fs: &MemoryFs| set_quest_meta_command(p, &key("test_quest"), None).unwrap();

    let schema_edit = |p: &Project, _fs: &MemoryFs| {
        Command::Schema(Box::new(
            SchemaCommand::set_description(p, "items", Some("Saved description".to_owned()))
                .unwrap(),
        ))
    };
    let formula_edit = |p: &Project, _fs: &MemoryFs| {
        let field = FormulaField::named("hit_rate");
        let old = p.formulas.get(&field).unwrap().to_owned();
        Command::SetFormula {
            field,
            old,
            new: "accuracy + 1".to_owned(),
        }
    };

    let client_edit = |_p: &Project, _fs: &MemoryFs| Command::SetClientFile {
        path: "client/help/readme.txt".to_owned(),
        before: Some(b"Old text".to_vec()),
        after: Some(b"Saved text".to_vec()),
    };
    let client_create = |_p: &Project, _fs: &MemoryFs| Command::SetClientFile {
        path: "client/help/created.txt".to_owned(),
        before: None,
        after: Some(b"Created text".to_vec()),
    };
    let client_delete = |_p: &Project, _fs: &MemoryFs| Command::SetClientFile {
        path: "client/help/readme.txt".to_owned(),
        before: Some(b"Old text".to_vec()),
        after: None,
    };

    let new_png = || {
        let image = Rgba8Image::new(2, 2, [0, 0, 255, 255].repeat(4)).unwrap();
        eostudio_egf::png::encode_png(&image).unwrap()
    };
    let png_snapshot = |p: &Project, fs: &MemoryFs, file: &str, id: u32| GfxSnapshot {
        png: p.gfx_png_bytes(fs, "proj", file, id).unwrap(),
        format: p.gfx_format(file, id).unwrap().clone(),
    };
    let png_edit = |p: &Project, fs: &MemoryFs| {
        let before = png_snapshot(p, fs, "gfx002", 1);
        Command::SetGfxBitmap {
            file: "gfx002".to_owned(),
            id: 1,
            before: Some(before.clone()),
            after: Some(GfxSnapshot {
                png: new_png(),
                format: before.format,
            }),
            layers_before: Vec::new(),
        }
    };
    let png_create = |_p: &Project, _fs: &MemoryFs| Command::SetGfxBitmap {
        file: "gfx099".to_owned(),
        id: 1,
        before: None,
        after: Some(GfxSnapshot {
            png: new_png(),
            format: BitmapFormat::default_new(),
        }),
        layers_before: Vec::new(),
    };
    let png_delete = |p: &Project, fs: &MemoryFs| {
        let before = png_snapshot(p, fs, "gfx002", 1);
        Command::SetGfxBitmap {
            file: "gfx002".to_owned(),
            id: 1,
            before: Some(before),
            after: None,
            layers_before: Vec::new(),
        }
    };

    let gfx_layer_key = GfxLayerKey::new("gfx001", 1, 1, 0);
    let layers_edit = |p: &Project, fs: &MemoryFs| {
        let before_bitmap = png_snapshot(p, fs, "gfx001", 1);
        let before_layers = r5_layer_snapshot(p.gfx_frame_layers(&gfx_layer_key).unwrap());
        let mut after_layers = before_layers.clone();
        after_layers.layers[0].name = "Saved Layer".to_owned();
        let bitmap_after = GfxSnapshot {
            png: eostudio_egf::png::encode_png(
                &eostudio_egf::png::decode_png(&before_bitmap.png).unwrap(),
            )
            .unwrap(),
            format: before_bitmap.format.clone(),
        };
        Command::SetGfxFrame {
            file: "gfx001".to_owned(),
            entry_id: 1,
            resource: 1,
            slice: 0,
            bitmap_before: Some(before_bitmap),
            bitmap_after: Some(bitmap_after),
            layers_before: Some(before_layers),
            layers_after: Some(after_layers),
        }
    };
    let layers_create = |p: &Project, fs: &MemoryFs| {
        let before_bitmap = png_snapshot(p, fs, "gfx002", 1);
        let image = eostudio_egf::png::decode_png(&before_bitmap.png).unwrap();
        let after_layers = GfxLayersSnapshot {
            rect: crate::gfx_sheet::SheetRect::new(0, 0, 2, 2),
            layers: vec![
                crate::edit::GfxLayerSnapshot {
                    name: "Base".to_owned(),
                    visible: true,
                    png: eostudio_egf::png::encode_png(&image).unwrap(),
                },
                crate::edit::GfxLayerSnapshot {
                    name: "Top".to_owned(),
                    visible: true,
                    png: eostudio_egf::png::encode_png(&image).unwrap(),
                },
            ],
        };
        Command::SetGfxFrame {
            file: "gfx002".to_owned(),
            entry_id: 1,
            resource: 1,
            slice: 0,
            bitmap_before: Some(before_bitmap.clone()),
            bitmap_after: Some(before_bitmap),
            layers_before: None,
            layers_after: Some(after_layers),
        }
    };
    let layers_delete = |p: &Project, fs: &MemoryFs| {
        let before_bitmap = png_snapshot(p, fs, "gfx001", 1);
        let before_layers = r5_layer_snapshot(p.gfx_frame_layers(&gfx_layer_key).unwrap());
        let bitmap_after = GfxSnapshot {
            png: eostudio_egf::png::encode_png(
                &eostudio_egf::png::decode_png(&before_bitmap.png).unwrap(),
            )
            .unwrap(),
            format: before_bitmap.format.clone(),
        };
        Command::SetGfxFrame {
            file: "gfx001".to_owned(),
            entry_id: 1,
            resource: 1,
            slice: 0,
            bitmap_before: Some(before_bitmap),
            bitmap_after: Some(bitmap_after),
            layers_before: Some(before_layers),
            layers_after: None,
        }
    };

    let meta_edit = |p: &Project, fs: &MemoryFs| {
        let before = png_snapshot(p, fs, "gfx003", 1);
        let mut format = before.format.clone();
        format.bit_depth = if format.bit_depth == 32 { 24 } else { 32 };
        Command::SetGfxBitmap {
            file: "gfx003".to_owned(),
            id: 1,
            before: Some(before.clone()),
            after: Some(GfxSnapshot {
                png: before.png,
                format,
            }),
            layers_before: Vec::new(),
        }
    };
    let meta_delete = |p: &Project, fs: &MemoryFs| {
        let before = png_snapshot(p, fs, "gfx003", 1);
        Command::SetGfxBitmap {
            file: "gfx003".to_owned(),
            id: 1,
            before: Some(before),
            after: None,
            layers_before: Vec::new(),
        }
    };

    let cases: Vec<R5UndoCase<'_>> = vec![
        ("record edit", Box::new(item_edit)),
        ("record create", Box::new(item_create)),
        ("record delete", Box::new(item_delete)),
        ("map edit", Box::new(map_edit)),
        ("map create", Box::new(map_create)),
        ("map delete", Box::new(map_delete)),
        ("quest source edit", Box::new(quest_edit)),
        ("quest source create", Box::new(quest_create)),
        ("quest source delete", Box::new(quest_delete)),
        ("quest title edit", Box::new(quest_title_edit)),
        ("quest title create", Box::new(quest_title_create)),
        ("quest title delete", Box::new(quest_title_delete)),
        ("schema edit", Box::new(schema_edit)),
        ("formulas edit", Box::new(formula_edit)),
        ("client edit", Box::new(client_edit)),
        ("client create", Box::new(client_create)),
        ("client delete", Box::new(client_delete)),
        ("png edit", Box::new(png_edit)),
        ("png create", Box::new(png_create)),
        ("png delete", Box::new(png_delete)),
        ("layers edit", Box::new(layers_edit)),
        ("layers create", Box::new(layers_create)),
        ("layers delete", Box::new(layers_delete)),
        ("meta edit", Box::new(meta_edit)),
        ("meta delete", Box::new(meta_delete)),
    ];
    for (label, make) in &cases {
        r5_real_undo_scenario(&format!("{label} + undo"), R5UndoEnd::Undo, |p, fs| {
            make(p, fs)
        });
    }
    for (label, make) in &cases {
        r5_real_undo_scenario(
            &format!("{label} + undo+redo"),
            R5UndoEnd::UndoRedo,
            |p, fs| make(p, fs),
        );
    }
}

#[test]
fn newly_created_defaults_serialize_canonically_for_every_preset_table_and_map() {
    use crate::edit::create_record_command;
    use crate::index::RefIndex;
    use crate::map_model::MapDocument;

    for preset in crate::schema::presets::preset_names() {
        let fs = MemoryFs::new();
        let mut project = Project::from_preset(preset, "Canonical Defaults").unwrap();
        let mut refs = RefIndex::build(&project);
        let tables: Vec<String> = project
            .schemas
            .values()
            .filter(|schema| schema.table != "maps" && schema.attach_to.is_none())
            .map(|schema| schema.table.clone())
            .collect();
        for table in &tables {
            let mut command = create_record_command(&project, table)
                .unwrap_or_else(|error| panic!("{preset}/{table}: build default record: {error}"));
            command.capture_gfx_layers(&project).unwrap();
            command
                .validate(&project)
                .unwrap_or_else(|error| panic!("{preset}/{table}: validate: {error}"));
            command
                .apply(&mut project, &mut refs)
                .unwrap_or_else(|error| panic!("{preset}/{table}: create: {error}"));
        }
        for attached in ["drops", "talk"] {
            assert!(
                project
                    .attached
                    .get(attached)
                    .is_some_and(|owners| !owners.is_empty()),
                "{preset}: creating a default NPC also creates default attached {attached} records"
            );
        }
        if let Some(map_schema) = project.map_schema().cloned() {
            project.insert_map_document(
                key("canonical_default_map"),
                MapDocument::empty(&map_schema),
            );
        }

        project.save(&fs, "proj").unwrap();
        let before_bytes = fs.snapshot();
        let before_serialized = project.canonical_snapshot();
        let mut loaded = Project::load(&fs, "proj").unwrap();
        assert!(
            !loaded.is_dirty(),
            "{preset}: a loaded default project is clean"
        );
        assert_eq!(
            loaded.canonical_snapshot(),
            before_serialized,
            "{preset}: loading and serializing defaults gives the same bytes"
        );
        loaded.mark_all_dirty();
        loaded.save(&fs, "proj").unwrap();
        assert_eq!(
            fs.snapshot(),
            before_bytes,
            "{preset}: writing the loaded project again gives identical files"
        );
    }
}

struct TrackingFs {
    inner: MemoryFs,
    tracker: crate::project::SeenContentTracker,
    fail: String,
    saw_before_write: std::sync::Mutex<Vec<String>>,
}

impl crate::project::Fs for TrackingFs {
    fn read(&self, path: &str) -> Result<Vec<u8>, crate::project::FsError> {
        self.inner.read(path)
    }
    fn write(&self, path: &str, bytes: &[u8]) -> Result<(), crate::project::FsError> {
        let relative = path.strip_prefix("proj/").unwrap_or(path);
        assert_eq!(
            self.tracker.value(relative),
            Some(Some(hash_bytes(bytes))),
            "worker records the expected hash before replacing {relative}"
        );
        self.saw_before_write
            .lock()
            .unwrap()
            .push(relative.to_owned());
        if relative == self.fail {
            return Err(crate::project::FsError::other(path, "simulated busy disk"));
        }
        self.inner.write(path, bytes)
    }
    fn create_dir_all(&self, path: &str) -> Result<(), crate::project::FsError> {
        self.inner.create_dir_all(path)
    }
    fn list_dir(
        &self,
        path: &str,
    ) -> Result<Vec<crate::project::DirEntry>, crate::project::FsError> {
        self.inner.list_dir(path)
    }
    fn exists(&self, path: &str) -> Result<bool, crate::project::FsError> {
        self.inner.exists(path)
    }
    fn remove_file(&self, path: &str) -> Result<(), crate::project::FsError> {
        self.inner.remove_file(path)
    }
}

#[test]
fn background_save_records_seen_content_before_each_write_and_restores_failures() {
    let fs = MemoryFs::new();
    let mut project = Project::from_preset("0.3.x", "Seen Save").unwrap();
    let schema = project.schema("items").unwrap().clone();
    for name in ["first", "second"] {
        let mut item = blank_record(&schema);
        item.insert("name".into(), Value::Str(name.into()));
        project.insert_record("items", key(name), item);
    }
    project.save(&fs, "proj").unwrap();
    let tracker = project.seen_content_tracker();
    let old_first = tracker.value("items/first.toml");
    let old_second = tracker.value("items/second.toml");
    for name in ["first", "second"] {
        project
            .record_mut("items", &key(name))
            .unwrap()
            .insert("name".into(), Value::Str(format!("{name} changed")));
    }
    let ops = project.prepare_save_excluding(&BTreeSet::new());
    let tracking = TrackingFs {
        inner: fs,
        tracker: tracker.clone(),
        fail: "items/second.toml".to_owned(),
        saw_before_write: std::sync::Mutex::new(Vec::new()),
    };
    let report =
        crate::project::run_save_ops_tracking(&tracking, "proj", &ops, false, Some(&tracker));
    assert_eq!(
        *tracking.saw_before_write.lock().unwrap(),
        ["items/first.toml", "items/second.toml"]
    );
    let new_first = ops
        .iter()
        .find(|op| op.path == "items/first.toml")
        .and_then(|op| match &op.action {
            SaveAction::Write(bytes) => Some(hash_bytes(bytes)),
            _ => None,
        })
        .expect("first write op");
    assert_eq!(
        tracker.value("items/first.toml"),
        Some(Some(new_first)),
        "successful write keeps the new expected hash"
    );
    assert_eq!(
        tracker.value("items/second.toml"),
        old_second,
        "failed write restores the previous expected hash"
    );
    assert!(
        old_first.is_some(),
        "first path had a previous tracked value"
    );
    let _ = report;
}

#[test]
fn two_tables_may_not_share_a_file_or_split_part() {
    let fs = MemoryFs::new();
    let mut project = Project::from_preset("0.3.x", "Clash").unwrap();
    for (table, file) in [("pets", "pub/dpt001.epf"), ("mounts", "pub/dpt002.epf")] {
        let source = format!(
            "table = \"{table}\"\n[[fields]]\nname = \"name\"\ntype = \"string\"\nmax_length = 8\n[layouts.vanilla]\nfile = \"{file}\"\nsplit = 900\n"
        );
        let schema = crate::schema::Schema::parse(
            &format!("schema/{table}.toml"),
            &source,
            &["pets", "mounts"],
        )
        .expect("single schema is valid");
        project.set_schema(table, schema, source.into_bytes());
    }
    project.save(&fs, "proj").unwrap();
    let error = Project::load(&fs, "proj").unwrap_err().to_string();
    assert!(
        error.contains("schema/pets.toml:") || error.contains("schema/mounts.toml:"),
        "{error}"
    );
    assert!(error.contains("clashes"), "{error}");
    assert!(
        error.contains("pets") && error.contains("mounts"),
        "{error}"
    );
}

#[test]
fn release_0_1_0_schemas_open_unchanged_without_a_schema_update_suggestion() {
    let fs = MemoryFs::new();
    let mut project = Project::from_preset("0.3.x", "Old Project").unwrap();
    // Release 0.1.0 schemas are exactly the preset sources: no table label,
    // singular, icon, file, split or builds keys.
    for schema in project.schemas.values() {
        assert!(schema.label.is_none() && schema.singular.is_none() && schema.icon.is_none());
        for layout in schema.layouts.values() {
            assert!(layout.file.is_none());
            assert!(layout.split.is_none());
            assert!(layout.builds.is_none());
        }
    }
    project.save(&fs, "proj").unwrap();
    let loaded = Project::load(&fs, "proj").expect("old project opens");
    assert!(
        crate::schema_update::plan(&loaded, "0.3.x")
            .expect("plan")
            .is_empty(),
        "no schema changes are suggested for an unchanged release 0.1.0 project"
    );
    let map = crate::schema::FileMap::for_project(&loaded);
    let shop = map
        .entry_for("shops", crate::schema::BuildKind::Deep)
        .expect("legacy deep shop file");
    assert_eq!(shop.file, "pub/serv_shops.epf");
    let drops = map
        .entry_for("drops", crate::schema::BuildKind::Server)
        .expect("legacy attached table file");
    assert_eq!(drops.file, "pub/dtd001.edf");
}
