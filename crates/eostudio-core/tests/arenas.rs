use eostudio_core::project::{Fs, MemoryFs, Project};
use eostudio_core::schema::Role;

#[test]
fn release_0_1_0_project_without_arena_schema_opens_unchanged_and_writes_it_with_first_arena() {
    let fs = MemoryFs::new();
    let mut project = Project::from_preset("0.3.x", "Old").expect("preset");
    // Simulate a 0.1.0 project: no schema/arenas.toml on disk.
    project.save(&fs, "p").expect("save");
    fs.remove_file("p/schema/arenas.toml")
        .expect("remove arena schema");
    let writes_before = fs.write_count();

    let mut loaded = Project::load(&fs, "p").expect("load old project");
    assert!(
        loaded.schema("arenas").is_some(),
        "built-in arenas table is there"
    );
    assert!(
        loaded
            .tables
            .get("arenas")
            .is_some_and(|records| records.is_empty()),
        "the arena table starts empty"
    );
    assert!(!loaded.is_dirty(), "opening changed nothing");
    assert_eq!(fs.write_count(), writes_before, "no file written on open");

    // The first arena writes both its record file and the schema file.
    let schema = loaded.schema("arenas").expect("arenas schema").clone();
    let record = eostudio_core::record::default_record(&schema);
    loaded.insert_record(
        "arenas",
        eostudio_core::keys::Key::new("home").unwrap(),
        record,
    );
    loaded.save(&fs, "p").expect("save first arena");
    assert!(fs.exists("p/arenas/home.toml").unwrap());
    assert!(fs.exists("p/schema/arenas.toml").unwrap());
}

#[test]
fn own_arenas_table_is_kept_and_nothing_is_overwritten() {
    let fs = MemoryFs::new();
    let mut project = Project::from_preset("0.3.x", "Own").expect("preset");
    project.save(&fs, "p").expect("save");
    let custom = r#"
table = "arenas"
label = "My Arenas"

[[fields]]
name = "name"
type = "string"
max_length = 20
default = ""

[layouts.vanilla]
file = "pub/dta001.eaf"
builds = ["server"]
[[layouts.vanilla.items]]
field = "name"
encoding = "string"
prefix = "char"
"#;
    fs.write("p/schema/arenas.toml", custom.as_bytes()).unwrap();
    let loaded = Project::load(&fs, "p").expect("own arenas table loads");
    let schema = loaded.schema("arenas").expect("schema");
    assert_eq!(schema.label.as_deref(), Some("My Arenas"));
    assert!(schema.fields.iter().any(|field| field.name == "name"));
    assert!(
        !schema
            .fields
            .iter()
            .any(|field| field.role(&Role::ArenaMap))
    );
}

#[test]
fn new_record_type_file_check_refuses_the_arena_files() {
    for file in ["arenas.ini", "config/Arenas.ron", "pub/dta001.eaf"] {
        let clash = eostudio_core::schema::built_in_file_clash("pets", file);
        assert!(clash.is_some(), "{file} should clash with a built-in file");
    }
    assert!(eostudio_core::schema::built_in_file_clash("arenas", "pub/dta001.eaf").is_none());
}

#[test]
fn old_project_with_a_custom_table_on_the_eaf_file_still_opens() {
    let fs = MemoryFs::new();
    let mut project = Project::from_preset("0.3.x", "Legacy").expect("preset");
    project.save(&fs, "p").expect("save");
    fs.remove_file("p/schema/arenas.toml").unwrap();
    let custom = r#"
table = "pets"
label = "Pets"
singular = "Pet"
icon = "npcs"

[[fields]]
name = "name"
type = "string"
max_length = 8
default = ""
roles = ["name"]

[layouts.vanilla]
file = "pub/dta001.eaf"
builds = ["server"]
[[layouts.vanilla.items]]
field = "name"
encoding = "string"
prefix = "char"
"#;
    fs.write("p/schema/pets.toml", custom.as_bytes()).unwrap();
    let loaded = Project::load(&fs, "p").expect("legacy table on the EAF file opens");
    let schema = loaded.schema("pets").expect("pets schema");
    assert_eq!(
        schema
            .layout("vanilla")
            .and_then(|layout| layout.file.as_deref()),
        Some("pub/dta001.eaf")
    );
    assert!(
        loaded.schema("arenas").is_none(),
        "built-in arenas are not added over a custom table that uses its file"
    );
}
