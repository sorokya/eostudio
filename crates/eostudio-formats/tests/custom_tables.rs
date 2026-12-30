use std::collections::BTreeMap;

use eostudio_core::keys::Key;
use eostudio_core::project::{MemoryFs, Project};
use eostudio_core::record::{Record, Value, default_record};
use eostudio_core::schema::{Schema, presets};
use eostudio_formats::codec::{self, Header};
use eostudio_formats::import_flow::{
    self, DataSetId, DetectedFormat, InputFile, SelectedDataset, SelectedFile,
};
use eostudio_formats::{client, deep, eoserv, vanilla};

fn known_tables(extra: &[&str]) -> Vec<String> {
    let mut names: Vec<String> = presets::TABLE_NAMES
        .iter()
        .map(|name| (*name).to_owned())
        .collect();
    names.extend(extra.iter().map(|name| (*name).to_owned()));
    names.push("quests".to_owned());
    names
}

fn project_with_schema(table: &str, source: &str) -> Project {
    let mut project = Project::from_preset("0.3.x", "Custom").expect("preset");
    let known_owned = known_tables(&[table]);
    let known: Vec<&str> = known_owned.iter().map(String::as_str).collect();
    let schema = Schema::parse(&format!("schema/{table}.toml"), source, &known).expect("schema");
    project.set_schema(table, schema, source.as_bytes().to_vec());
    project
}

fn record(schema: &Schema, values: &[(&str, Value)]) -> Record {
    let mut record = default_record(schema);
    for (name, value) in values {
        record.insert((*name).to_owned(), value.clone());
    }
    record
}

fn header(checksums: Vec<i64>, version: i64) -> Header {
    Header {
        magic: None,
        checksums,
        record_count: None,
        version: Some(version),
    }
}

const PETS: &str = r#"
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

[[fields]]
name = "graphic_id"
type = "int"
min = 0
max = 64008
default = 0

[layouts.vanilla]
file = "pub/dpt001.epf"
split = 2
builds = ["server", "client", "eoserv", "deep"]
eof = true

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

[[layouts.vanilla.items]]
field = "graphic_id"
encoding = "short"
"#;

fn pets_source() -> String {
    PETS.to_owned()
}

fn encode_part(schema: &Schema, checksums: [i64; 2], version: i64, records: &[Record]) -> Vec<u8> {
    let mut header = header(checksums.to_vec(), version);
    header.magic = Some("EPT".to_owned());
    codec::encode(schema, "vanilla", &header, records).expect("encode pet part")
}

#[test]
fn vanilla_custom_pets_split_round_trips_bytes_and_keeps_header_and_eof() {
    let source = pets_source();
    let mut project = project_with_schema("pets", &source);
    let schema = project.schema("pets").expect("pets").clone();

    let a = record(
        &schema,
        &[
            ("name", Value::Str("Rex".into())),
            ("graphic_id", Value::Int(10)),
        ],
    );
    let b = record(
        &schema,
        &[
            ("name", Value::Str("Mia".into())),
            ("graphic_id", Value::Int(11)),
        ],
    );
    let c = record(
        &schema,
        &[
            ("name", Value::Str("Bolt".into())),
            ("graphic_id", Value::Int(12)),
        ],
    );
    let mut eof = default_record(&schema);
    eof.insert("name".into(), Value::Str("eof".into()));
    eof.insert("graphic_id".into(), Value::Int(7));

    let part1 = encode_part(&schema, [111, 222], 5, &[a, b]);
    let part2 = encode_part(&schema, [333, 444], 6, &[c, eof]);

    let report = vanilla::import(
        &[
            vanilla::VanillaFile {
                path: "pub/dpt001.epf".into(),
                bytes: part1.clone(),
            },
            vanilla::VanillaFile {
                path: "pub/dpt002.epf".into(),
                bytes: part2.clone(),
            },
        ],
        &mut project,
    )
    .expect("import custom pets");
    assert_eq!(report.counts["pets"], 3);
    assert!(!project.tables["pets"].contains_key(&Key::new("eof").unwrap()));
    let exported = vanilla::export(&mut project).expect("export custom pets");
    let exported_map: BTreeMap<&str, &[u8]> = exported
        .iter()
        .map(|file| (file.path.as_str(), file.bytes.as_slice()))
        .collect();
    assert_eq!(
        exported_map.get("pub/dpt001.epf").copied(),
        Some(part1.as_slice())
    );
    assert_eq!(
        exported_map.get("pub/dpt002.epf").copied(),
        Some(part2.as_slice())
    );
}

#[test]
fn custom_table_without_eof_flag_keeps_a_trailing_record_named_eof() {
    let source = PETS.replace("eof = true\n", "");
    assert!(!source.contains("eof = true"));
    let mut project = project_with_schema("pets", &source);
    let schema = project.schema("pets").expect("pets").clone();
    let rex = record(
        &schema,
        &[
            ("name", Value::Str("Rex".into())),
            ("graphic_id", Value::Int(10)),
        ],
    );
    let eof = record(
        &schema,
        &[
            ("name", Value::Str("eof".into())),
            ("graphic_id", Value::Int(7)),
        ],
    );
    let bytes = encode_part(&schema, [111, 222], 5, &[rex, eof]);
    let report = vanilla::import(
        &[vanilla::VanillaFile {
            path: "pub/dpt001.epf".into(),
            bytes: bytes.clone(),
        }],
        &mut project,
    )
    .expect("import custom pets");
    assert_eq!(report.counts["pets"], 2);
    assert!(project.tables["pets"].contains_key(&Key::new("eof").unwrap()));
    assert!(project.manifest.files["pub/dpt001.epf"].eof.is_none());
    let exported = vanilla::export(&mut project).expect("export custom pets");
    let file = exported
        .iter()
        .find(|file| file.path == "pub/dpt001.epf")
        .expect("pets file");
    assert_eq!(file.bytes, bytes);
}

#[test]
fn custom_id_table_keeps_file_order_and_checksums_through_import_export() {
    let source = r#"
table = "pets"
label = "Pets"

[[fields]]
name = "pet_id"
type = "int"
min = 0
max = 64008
default = 0
roles = ["id"]

[[fields]]
name = "name"
type = "string"
max_length = 32
default = ""
roles = ["name"]

[layouts.vanilla]
file = "pub/dpt001.epf"
split = 900
builds = ["server", "client", "eoserv", "deep"]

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
name = "version"
role = "version"
encoding = "char"

[[layouts.vanilla.items]]
field = "pet_id"
encoding = "short"

[[layouts.vanilla.items]]
length = "name_length"
encoding = "char"

[[layouts.vanilla.items]]
field = "name"
encoding = "string"
length = "name_length"
"#;
    let mut project = project_with_schema("pets", source);
    let schema = project.schema("pets").expect("pets").clone();
    let first = record(
        &schema,
        &[
            ("pet_id", Value::Int(5)),
            ("name", Value::Str("Rex".into())),
        ],
    );
    let second = record(
        &schema,
        &[
            ("pet_id", Value::Int(2)),
            ("name", Value::Str("Mia".into())),
        ],
    );
    let mut header = header(vec![901, 902], 4);
    header.magic = Some("EPT".into());
    let bytes = codec::encode(&schema, "vanilla", &header, &[first, second]).expect("encode");
    vanilla::import(
        &[vanilla::VanillaFile {
            path: "pub/dpt001.epf".into(),
            bytes: bytes.clone(),
        }],
        &mut project,
    )
    .expect("import id pets");
    assert_eq!(project.tables["pets"].len(), 2);
    let exported = vanilla::export(&mut project).expect("export id pets");
    let file = exported
        .iter()
        .find(|file| file.path == "pub/dpt001.epf")
        .expect("pets file");
    assert_eq!(file.bytes, bytes);
}

#[test]
fn attached_custom_table_exports_and_imports_with_its_file() {
    let pets_source = r#"
table = "pets"
label = "Pets"
[[fields]]
name = "name"
type = "string"
max_length = 32
default = ""
roles = ["name"]
[layouts.vanilla]
file = "pub/dpt001.epf"
builds = ["server"]
[layouts.vanilla.header]
magic = "EPT"
[[layouts.vanilla.items]]
length = "name_length"
encoding = "char"
[[layouts.vanilla.items]]
field = "name"
encoding = "string"
length = "name_length"
"#;
    let toys_source = r#"
table = "pet_toys"
label = "Pet Toys"
singular = "Pet Toy"
attach_to = "pets"
owner_field = "pet_id"
[[fields]]
name = "pet_id"
type = "int"
min = 0
max = 64008
default = 0
roles = ["owner", "ref"]
ref = "pets"
[[fields]]
name = "toy"
type = "string"
max_length = 32
default = ""
[layouts.vanilla]
file = "pub/dtt001.epf"
builds = ["server"]
[layouts.vanilla.header]
magic = "ETT"
[[layouts.vanilla.items]]
field = "pet_id"
encoding = "short"
[[layouts.vanilla.items]]
length = "toy_length"
encoding = "char"
[[layouts.vanilla.items]]
field = "toy"
encoding = "string"
length = "toy_length"
"#;
    let mut project = Project::from_preset("0.3.x", "Toys").expect("preset");
    let known_owned = known_tables(&["pets", "pet_toys"]);
    let known: Vec<&str> = known_owned.iter().map(String::as_str).collect();
    let pets = Schema::parse("schema/pets.toml", pets_source, &known).expect("pets");
    project.set_schema("pets", pets, pets_source.as_bytes().to_vec());
    let known2: Vec<&str> = known_owned.iter().map(String::as_str).collect();
    let toys = Schema::parse("schema/pet_toys.toml", toys_source, &known2).expect("toys");
    project.set_schema("pet_toys", toys, toys_source.as_bytes().to_vec());

    let pets_schema = project.schema("pets").unwrap().clone();
    for (name, id) in [("Rex", 1u32), ("Mia", 2u32)] {
        let key = Key::new(name.to_lowercase()).unwrap();
        let pet = record(&pets_schema, &[("name", Value::Str(name.into()))]);
        project.insert_record("pets", key.clone(), pet);
        project.lock.insert_if_missing("pets", key, id).unwrap();
    }
    let pets_keys: Vec<Key> = project.tables["pets"].keys().cloned().collect();
    let toys_schema = project.schema("pet_toys").unwrap().clone();
    for (index, owner) in pets_keys.iter().enumerate() {
        let toy = record(
            &toys_schema,
            &[
                (
                    "pet_id",
                    Value::Ref(eostudio_core::record::RefValue::Key(owner.clone())),
                ),
                ("toy", Value::Str(format!("Ball {}", index + 1))),
            ],
        );
        project.push_attached("pet_toys", owner, toy);
    }
    project.mark_lock_dirty();
    let exported = vanilla::export(&mut project).expect("export attached custom");
    let toys_file = exported
        .iter()
        .find(|file| file.path == "pub/dtt001.epf")
        .expect("toys file");
    assert!(!toys_file.bytes.is_empty());

    let mut imported = Project::from_preset("0.3.x", "Toys 2").expect("preset");
    let pets = Schema::parse("schema/pets.toml", pets_source, &known).expect("pets");
    imported.set_schema("pets", pets, pets_source.as_bytes().to_vec());
    let toys = Schema::parse("schema/pet_toys.toml", toys_source, &known2).expect("toys");
    imported.set_schema("pet_toys", toys, toys_source.as_bytes().to_vec());
    let report = vanilla::import(
        &[
            vanilla::VanillaFile {
                path: "pub/dpt001.epf".into(),
                bytes: exported
                    .iter()
                    .find(|file| file.path == "pub/dpt001.epf")
                    .unwrap()
                    .bytes
                    .clone(),
            },
            vanilla::VanillaFile {
                path: "pub/dtt001.epf".into(),
                bytes: toys_file.bytes.clone(),
            },
        ],
        &mut imported,
    )
    .expect("import attached custom");
    assert_eq!(report.counts["pet_toys"], 2);
    assert_eq!(
        imported
            .attached
            .get("pet_toys")
            .map(|owners| owners.values().map(Vec::len).sum::<usize>())
            .unwrap_or(0),
        2
    );
}

#[test]
fn eoserv_deep_and_client_export_and_import_custom_tables_and_report_missing_files() {
    let source = pets_source();
    // EOSERV pub
    let mut project = project_with_schema("pets", &source);
    let schema = project.schema("pets").expect("pets").clone();
    let pet = record(
        &schema,
        &[
            ("name", Value::Str("Rex".into())),
            ("graphic_id", Value::Int(5)),
        ],
    );
    project.insert_record("pets", Key::new("rex").unwrap(), pet);
    let exported_report = eoserv::export(&mut project).expect("eoserv export");
    let eoserv_file = exported_report
        .files
        .iter()
        .find(|file| file.path == "pub/dpt001.epf")
        .expect("pets eoserv file");
    assert!(!eoserv_file.bytes.is_empty());

    let mut imported = project_with_schema("pets", &source);
    eoserv::import(
        &[eoserv::EoservFile {
            path: "pub/dpt001.epf".into(),
            bytes: eoserv_file.bytes.clone(),
        }],
        &mut imported,
    )
    .expect("eoserv import");
    assert_eq!(imported.tables["pets"].len(), 1);
    let again = eoserv::export(&mut imported).expect("eoserv re-export");
    let again_file = again
        .files
        .iter()
        .find(|file| file.path == "pub/dpt001.epf")
        .expect("pets re-export file");
    assert_eq!(again_file.bytes, eoserv_file.bytes);
    // Client pub export/import.
    let exported_client =
        client::export(&mut project, &MemoryFs::new(), "").expect("client export");
    let client_file = exported_client
        .iter()
        .find(|file| file.path == "pub/dpt001.epf")
        .expect("pets client file");
    let mut imported_client = project_with_schema("pets", &source);
    client::import(
        &[client::ClientFile {
            path: "pub/dpt001.epf".into(),
            bytes: client_file.bytes.clone(),
        }],
        &mut imported_client,
    )
    .expect("client import");
    assert_eq!(imported_client.tables["pets"].len(), 1);
    let again_client =
        client::export(&mut imported_client, &MemoryFs::new(), "").expect("client re-export");
    let again_client_file = again_client
        .iter()
        .find(|file| file.path == "pub/dpt001.epf")
        .expect("pets client re-export file");
    assert_eq!(again_client_file.bytes, client_file.bytes);

    // Deep server file with its own layout.
    let deep_source = r#"
table = "pets"
label = "Pets"
[[fields]]
name = "name"
type = "string"
max_length = 32
default = ""
roles = ["name"]
[[fields]]
name = "level"
type = "int"
min = 0
max = 252
default = 1
[layouts.deep]
file = "pub/serv_pets.epf"
builds = ["deep"]
[layouts.deep.header]
magic = "EPT"
[[layouts.deep.header.items]]
name = "checksum_1"
role = "checksum"
encoding = "short"
[[layouts.deep.header.items]]
name = "record_count"
role = "record_count"
encoding = "short"
[[layouts.deep.header.items]]
name = "version"
role = "version"
encoding = "char"
[[layouts.deep.items]]
length = "name_length"
encoding = "char"
[[layouts.deep.items]]
field = "name"
encoding = "string"
length = "name_length"
[[layouts.deep.items]]
field = "level"
encoding = "char"
"#;
    let mut deep_project = project_with_schema("pets", deep_source);
    let deep_schema = deep_project.schema("pets").unwrap().clone();
    let pet = record(
        &deep_schema,
        &[("name", Value::Str("Rex".into())), ("level", Value::Int(3))],
    );
    let mut deep_header = header(vec![77], 2);
    deep_header.magic = Some("EPT".into());
    let bytes = codec::encode(&deep_schema, "deep", &deep_header, &[pet]).expect("encode deep");
    deep::import(
        &[deep::DeepFile {
            path: "pub/serv_pets.epf".into(),
            bytes: bytes.clone(),
        }],
        &mut deep_project,
    )
    .expect("deep import");
    assert_eq!(deep_project.tables["pets"].len(), 1);
    let deep_export = deep::export(&mut deep_project).expect("deep export");
    let deep_file = deep_export
        .files
        .iter()
        .find(|file| file.path == "pub/serv_pets.epf")
        .expect("pets deep file");
    assert_eq!(deep_file.bytes, bytes);

    // A custom table without a file in a build is named in the loss report.
    let server_only = r#"
table = "pets"
label = "Pets"
[[fields]]
name = "name"
type = "string"
max_length = 8
default = ""
[layouts.vanilla]
file = "pub/dpt001.epf"
builds = ["server"]
[layouts.vanilla.header]
magic = "EPT"
[[layouts.vanilla.items]]
length = "name_length"
encoding = "char"
[[layouts.vanilla.items]]
field = "name"
encoding = "string"
length = "name_length"
"#;
    let mut server_only_project = project_with_schema("pets", server_only);
    let eoserv_export = eoserv::export(&mut server_only_project).expect("eoserv export");
    assert!(
        eoserv_export
            .losses
            .entries()
            .iter()
            .any(|entry| entry.table == "pets" && entry.code == "missing-file"),
        "{:?}",
        eoserv_export.losses
    );
    let deep_export = deep::export(&mut server_only_project).expect("deep export");
    assert!(
        deep_export
            .losses
            .entries()
            .iter()
            .any(|entry| entry.table == "pets" && entry.code == "missing-file"),
        "{:?}",
        deep_export.losses
    );
}

#[test]
fn import_dialog_recognizes_open_projects_custom_file_with_its_label_and_imports_it() {
    let source = pets_source();
    let mut project = project_with_schema("pets", &source);
    let schema = project.schema("pets").unwrap().clone();
    let pet = record(
        &schema,
        &[
            ("name", Value::Str("Rex".into())),
            ("graphic_id", Value::Int(4)),
        ],
    );
    let mut byte_header = header(vec![12, 34], 1);
    byte_header.magic = Some("EPT".into());
    let bytes = codec::encode(&schema, "vanilla", &byte_header, &[pet]).expect("encode");

    let input = InputFile {
        path: "/tmp/source/pub/dpt001.epf".into(),
        relative: "pub/dpt001.epf".into(),
        origin: "/tmp/source".into(),
        bytes: bytes.clone(),
        modified: None,
    };
    let discovery = import_flow::detect_in_project(&[input], &project);
    let row = discovery
        .rows
        .iter()
        .find(|row| row.id == DataSetId::Table("pets".to_owned()))
        .expect("pets row");
    assert_eq!(row.label, "Pets");
    assert_eq!(row.candidates.len(), 1);

    let selection = SelectedDataset {
        id: DataSetId::Table("pets".into()),
        label: row.label.clone(),
        format: DetectedFormat::VanillaPub,
        replace_existing: false,
        files: row.candidates[0]
            .files
            .iter()
            .map(|file| SelectedFile {
                source_path: file.source_path.clone(),
                import_path: file.import_path.clone(),
                bytes: bytes.clone(),
            })
            .collect(),
    };
    let mut progress = |_: &str, _: i32| {};
    let report =
        import_flow::import_selected(&[selection], &mut project, &mut progress).expect("import");
    assert_eq!(report.counts.get("pets"), Some(&1));
    assert_eq!(project.tables["pets"].len(), 1);
}
