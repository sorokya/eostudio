//! R12: manifest metadata (the stored trailing `eof` record and friends) must
//! follow schema changes and must not break projects made by 0.1.0.

use std::collections::BTreeMap;

use eostudio_core::edit::new_project_map;
use eostudio_core::index::RefIndex;
use eostudio_core::keys::Key;
use eostudio_core::project::{BinaryFileMeta, Fs, MemoryFs, Project, Target, TargetFormat};
use eostudio_core::record::{Record, RefValue, Value, default_record, record_to_toml_table};
use eostudio_core::schema::{
    BuildKind, DefaultValue, EditorHints, Field, FieldType, HeaderItem, HeaderRole, Role,
    ScalarEncoding, Schema, presets,
};
use eostudio_core::schema_edit::{
    HintPatch, LayoutFileSettings, SchemaCommand, TableMetadataPatch,
};
use eostudio_formats::arenas::{self, ArenaSpec};
use eostudio_formats::build::{self, BuildOptions};
use eostudio_formats::codec;
use eostudio_formats::{client, deep, eoserv, reoserv, vanilla};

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
builds = ["server", "client", "eoserv", "deep", "reoserv"]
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

fn key(name: &str) -> Key {
    Key::new(name).expect("valid key")
}

fn int_field(name: &str, min: i64, max: i64, default: i64) -> Field {
    Field {
        name: name.to_owned(),
        ty: FieldType::Int { min, max },
        reserved: false,
        roles: Vec::new(),
        reference: None,
        element_reference: None,
        hints: EditorHints {
            label: Some(name.to_owned()),
            ..Default::default()
        },
        default: Some(DefaultValue::Int(default)),
        span: None,
    }
}

fn add_pets_schema(project: &mut Project) {
    let mut known: Vec<String> = presets::TABLE_NAMES
        .iter()
        .map(|name| (*name).to_owned())
        .collect();
    known.push("pets".to_owned());
    known.push("quests".to_owned());
    let known_refs: Vec<&str> = known.iter().map(String::as_str).collect();
    let schema = Schema::parse("schema/pets.toml", PETS, &known_refs).expect("pets schema");
    project.set_schema("pets", schema, PETS.as_bytes().to_vec());
    project.ensure_schema_table("pets");
}

fn insert_named(project: &mut Project, table: &str, record_key: &str) -> Key {
    let schema = project.schema(table).expect("schema").clone();
    let mut record = default_record(&schema);
    if let Some(name_field) = schema.fields.iter().find(|field| field.role(&Role::Name)) {
        record.insert(name_field.name.clone(), Value::Str(format!("Test {table}")));
    }
    let k = key(record_key);
    project.insert_record(table, k.clone(), record);
    k
}

/// A small project with one record in every built-in table, a custom table
/// with its own file and a map for the arena record.
fn synthetic_source() -> Project {
    let mut project = Project::from_preset("0.3.x", "Synthetic Source").expect("preset");
    add_pets_schema(&mut project);

    let map_key = key("test_map");
    let map = new_project_map(&project, "Test Map", 20, 20);
    project.insert_map_document(map_key.clone(), map);
    project
        .lock
        .insert_if_missing("maps", map_key.clone(), 1)
        .expect("map lock");

    for table in [
        "items",
        "npcs",
        "spells",
        "classes",
        "shops",
        "skill_masters",
        "inns",
        "pets",
    ] {
        insert_named(&mut project, table, &format!("test_{table}"));
    }
    let npc_key = key("test_npcs");
    for attached in ["drops", "talk"] {
        let schema = project.schema(attached).expect("attached schema").clone();
        let mut record = default_record(&schema);
        let owner_field = schema
            .attach_to
            .as_ref()
            .map(|attachment| attachment.owner_field.clone())
            .unwrap_or_else(|| "npc_id".to_owned());
        record.insert(owner_field, Value::Ref(RefValue::Key(npc_key.clone())));
        project.set_attached(attached, &npc_key, vec![record]);
    }

    let arena_schema = project.schema("arenas").expect("arenas schema").clone();
    let arena = arenas::build_record(
        &arena_schema,
        &ArenaSpec {
            map_id: 1,
            enabled: true,
            time_ticks: 75,
            fighters: 2,
            places: vec![arenas::Place {
                from_x: 1,
                from_y: 1,
                to_x: 2,
                to_y: 2,
            }],
        },
        Value::Ref(RefValue::Key(map_key)),
    );
    let arena_key = key("test_arena");
    project.insert_record("arenas", arena_key.clone(), arena);
    project
        .lock
        .insert_if_missing("arenas", arena_key, 1)
        .expect("arena lock");
    project.mark_lock_dirty();
    project
}

fn target(format: TargetFormat) -> Target {
    Target::default_for(format)
}

fn imported_vanilla(source: &Project) -> Project {
    let mut source = source.clone();
    let exported = vanilla::export_with_losses(&mut source).expect("export source");
    let files: Vec<vanilla::VanillaFile> = exported
        .files
        .into_iter()
        .map(|file| vanilla::VanillaFile {
            path: file.path,
            bytes: file.bytes,
        })
        .collect();
    let mut imported = Project::from_preset("0.3.x", "Imported").expect("preset");
    add_pets_schema(&mut imported);
    vanilla::import(&files, &mut imported).expect("import synthetic vanilla");
    imported
}

fn imported_for(format: TargetFormat, source: &Project) -> Project {
    let mut source = source.clone();
    let mut project = Project::from_preset("0.3.x", "Imported").expect("preset");
    add_pets_schema(&mut project);
    match format {
        TargetFormat::Vanilla => {
            let files = vanilla::export(&mut source).expect("export vanilla");
            vanilla::import(&files, &mut project).expect("import vanilla");
        }
        TargetFormat::Eoserv => {
            let export = eoserv::export(&mut source).expect("export eoserv");
            eoserv::import(&export.files, &mut project).expect("import eoserv");
        }
        TargetFormat::Deep => {
            let export = deep::export(&mut source).expect("export deep");
            deep::import(&export.files, &mut project).expect("import deep");
        }
        TargetFormat::Reoserv => {
            let export = reoserv::export(&mut source).expect("export reoserv");
            reoserv::import(&export.files, &mut project).expect("import reoserv");
        }
        TargetFormat::Client => {
            let files = vanilla::export_client_pubs(&mut source).expect("export client pubs");
            let files: Vec<client::ClientFile> = files
                .into_iter()
                .map(|file| client::ClientFile {
                    path: file.path,
                    bytes: file.bytes,
                })
                .collect();
            client::import(&files, &mut project).expect("import client");
        }
    }
    project
}

fn build_kind_for(format: TargetFormat) -> BuildKind {
    match format {
        TargetFormat::Client => BuildKind::Client,
        TargetFormat::Vanilla => BuildKind::Server,
        TargetFormat::Eoserv => BuildKind::Eoserv,
        TargetFormat::Deep => BuildKind::Deep,
        TargetFormat::Reoserv => BuildKind::Reoserv,
    }
}

fn build_files(project: &mut Project, format: TargetFormat) -> BTreeMap<String, Vec<u8>> {
    let fs = MemoryFs::new();
    let mut options = BuildOptions::new(&fs, "proj");
    options.allow_errors = true;
    let result = build::run(project, &target(format), &options).expect("build succeeds");
    result
        .files
        .into_iter()
        .map(|file| (file.path, file.bytes))
        .collect()
}

fn target_file_path(format: TargetFormat, path: &str) -> String {
    match format {
        TargetFormat::Reoserv => format!("data/{path}"),
        _ => path.to_owned(),
    }
}

fn eligible_tables(project: &Project, build: BuildKind) -> Vec<String> {
    let mut out: Vec<String> = project
        .schemas
        .values()
        .filter(|schema| !matches!(schema.table.as_str(), "maps" | "strings" | "quests"))
        .filter(|schema| eostudio_core::schema::file_for_build(schema, build).is_some())
        .map(|schema| schema.table.clone())
        .collect();
    out.sort();
    out
}

#[test]
fn legacy_eof_metadata_missing_unknown_and_bad_values_exports_with_defaults_and_losses() {
    let source = synthetic_source();
    let mut project = imported_vanilla(&source);
    let mut refs = RefIndex::build(&project);

    let command = SchemaCommand::add_field_with_layout(
        &project,
        "items",
        "",
        project.schema("items").unwrap().fields.len(),
        int_field("mana_regen", 0, 252, 5),
        Some(DefaultValue::Int(5)),
        Some("vanilla".to_owned()),
    )
    .expect("add field");
    command.apply(&mut project, &mut refs).expect("apply");

    // Simulate a 0.1.0 project: the schema has the field, but the stored eof
    // record was never migrated. Also carry an unknown entry and a value that
    // no longer fits.
    let schema = project.schema("items").unwrap().clone();
    let eof = project
        .manifest
        .files
        .get_mut("pub/dat001.eif")
        .and_then(|meta| meta.eof.as_mut())
        .expect("stored eof");
    eof.remove("mana_regen");
    eof.insert("legacy_note".to_owned(), toml::Value::Integer(99));
    eof.insert("weight".to_owned(), toml::Value::String("heavy".to_owned()));
    eof.insert(
        "special".to_owned(),
        toml::Value::String("RenamedAway".to_owned()),
    );

    let export = vanilla::export_with_losses(&mut project).expect("legacy project exports");
    let file = export
        .files
        .iter()
        .find(|file| file.path == "pub/dat001.eif")
        .expect("items part");
    let (_header, records) = codec::decode(&schema, "vanilla", &file.bytes).expect("decode items");
    let eof_record = records.last().expect("trailing eof");
    assert_eq!(eof_record.get("mana_regen"), Some(&Value::Int(5)));
    assert_eq!(eof_record.get("weight"), Some(&Value::Int(0)));
    assert_eq!(
        eof_record.get("special"),
        Some(&Value::Enum("Normal".to_owned()))
    );
    assert_eq!(records[0].get("mana_regen"), Some(&Value::Int(5)));

    for field in ["weight", "special"] {
        assert!(
            export.losses.entries().iter().any(|entry| {
                entry.file == "pub/dat001.eif" && entry.field == field && entry.table == "items"
            }),
            "missing loss for {field}: {}",
            export.losses.to_text()
        );
    }
    // The unknown entry is ignored on export and stays in the manifest.
    let stored = project.manifest.files["pub/dat001.eif"]
        .eof
        .as_ref()
        .expect("stored eof kept");
    assert_eq!(
        stored.get("legacy_note").and_then(toml::Value::as_integer),
        Some(99)
    );
}

#[test]
fn legacy_project_folder_with_added_field_builds_and_keeps_unknown_manifest_entries() {
    let source = synthetic_source();
    let mut project = imported_vanilla(&source);
    let mut refs = RefIndex::build(&project);
    let command = SchemaCommand::add_field_with_layout(
        &project,
        "items",
        "",
        project.schema("items").unwrap().fields.len(),
        int_field("mana_regen", 0, 252, 5),
        Some(DefaultValue::Int(5)),
        Some("vanilla".to_owned()),
    )
    .expect("add field");
    command.apply(&mut project, &mut refs).expect("apply");
    let eof = project
        .manifest
        .files
        .get_mut("pub/dat001.eif")
        .and_then(|meta| meta.eof.as_mut())
        .expect("stored eof");
    eof.remove("mana_regen");
    eof.insert("legacy_note".to_owned(), toml::Value::Integer(77));

    let fs = MemoryFs::new();
    project.mark_all_dirty();
    project.save(&fs, "p").expect("save 0.1.0 folder");
    let manifest_before = String::from_utf8(fs.read("p/eostudio.toml").unwrap()).unwrap();
    assert!(manifest_before.contains("legacy_note"), "{manifest_before}");

    let mut loaded = Project::load(&fs, "p").expect("load 0.1.0 folder");
    let files = build_files(&mut loaded, TargetFormat::Vanilla);
    let schema = loaded.schema("items").unwrap().clone();
    let items_bytes = files.get("pub/dat001.eif").expect("items file");
    let (_header, records) =
        codec::decode(&schema, "vanilla", items_bytes).expect("decode built items");
    assert_eq!(
        records.last().and_then(|record| record.get("mana_regen")),
        Some(&Value::Int(5))
    );
    assert!(
        loaded.manifest.files["pub/dat001.eif"]
            .eof
            .as_ref()
            .and_then(|eof| eof.get("legacy_note"))
            .is_some()
    );
}

fn apply_and_check_undo(
    project: &mut Project,
    command: &SchemaCommand,
    check: impl FnOnce(&Project),
) {
    let mut refs = RefIndex::build(project);
    let before_files = project.manifest.files.clone();
    let before_sources = project.schema_files.clone();
    command.apply(project, &mut refs).expect("apply command");
    check(project);
    command.revert(project, &mut refs).expect("revert command");
    assert_eq!(project.manifest.files, before_files);
    assert_eq!(project.schema_files, before_sources);
    command.apply(project, &mut refs).expect("redo command");
    check_redo(project);
    command.revert(project, &mut refs).expect("revert redo");
    assert_eq!(project.manifest.files, before_files);
}

fn check_redo(_project: &Project) {}

#[test]
fn schema_commands_migrate_eof_with_exact_undo_and_redo() {
    let source = synthetic_source();
    let mut project = imported_vanilla(&source);
    {
        let eof = project
            .manifest
            .files
            .get_mut("pub/dat001.eif")
            .and_then(|meta| meta.eof.as_mut())
            .expect("eof");
        eof.insert("weight".to_owned(), toml::Value::Integer(200));
        eof.insert("special".to_owned(), toml::Value::String("Rare".to_owned()));
    }

    // Add a field.
    let before = project.manifest.files.clone();
    let command = SchemaCommand::add_field_with_layout(
        &project,
        "items",
        "",
        project.schema("items").unwrap().fields.len(),
        int_field("mana_regen", 0, 252, 5),
        Some(DefaultValue::Int(5)),
        Some("vanilla".to_owned()),
    )
    .expect("add field");
    let mut refs = RefIndex::build(&project);
    command.apply(&mut project, &mut refs).expect("apply add");
    assert_eq!(
        project.manifest.files["pub/dat001.eif"]
            .eof
            .as_ref()
            .unwrap()
            .get("mana_regen")
            .and_then(toml::Value::as_integer),
        Some(5)
    );
    command.revert(&mut project, &mut refs).expect("undo add");
    assert_eq!(project.manifest.files, before);
    command.apply(&mut project, &mut refs).expect("redo add");
    assert_eq!(
        project.manifest.files["pub/dat001.eif"]
            .eof
            .as_ref()
            .unwrap()
            .get("mana_regen")
            .and_then(toml::Value::as_integer),
        Some(5)
    );
    command
        .revert(&mut project, &mut refs)
        .expect("undo redo add");
    assert_eq!(project.manifest.files, before);

    // Rename a field (value kept).
    let command = SchemaCommand::rename_field(&project, "items", "weight", "mass").unwrap();
    apply_and_check_undo(&mut project, &command, |project| {
        let eof = project.manifest.files["pub/dat001.eif"]
            .eof
            .as_ref()
            .unwrap();
        assert_eq!(eof.get("mass").and_then(toml::Value::as_integer), Some(200));
        assert!(eof.get("weight").is_none());
    });

    // Remove a field.
    let command = SchemaCommand::remove_field(&project, "items", "weight").unwrap();
    apply_and_check_undo(&mut project, &command, |project| {
        let eof = project.manifest.files["pub/dat001.eif"]
            .eof
            .as_ref()
            .unwrap();
        assert!(eof.get("weight").is_none());
    });

    // Change bounds: records fit, the stored eof value no longer fits and gets
    // the field default.
    let command = SchemaCommand::change_bounds(&project, "items", "weight", 0, 100).unwrap();
    apply_and_check_undo(&mut project, &command, |project| {
        let eof = project.manifest.files["pub/dat001.eif"]
            .eof
            .as_ref()
            .unwrap();
        assert_eq!(eof.get("weight").and_then(toml::Value::as_integer), Some(0));
    });

    // Change type (int -> int with tighter bounds) also normalizes the eof.
    let command = SchemaCommand::change_type(
        &project,
        "items",
        "weight",
        FieldType::Int { min: 0, max: 100 },
        None,
    )
    .unwrap();
    apply_and_check_undo(&mut project, &command, |project| {
        let eof = project.manifest.files["pub/dat001.eif"]
            .eof
            .as_ref()
            .unwrap();
        assert_eq!(eof.get("weight").and_then(toml::Value::as_integer), Some(0));
    });

    // Change default: existing stored value stays.
    let command =
        SchemaCommand::set_default(&project, "items", "weight", Some(DefaultValue::Int(9)))
            .unwrap();
    apply_and_check_undo(&mut project, &command, |project| {
        let eof = project.manifest.files["pub/dat001.eif"]
            .eof
            .as_ref()
            .unwrap();
        assert_eq!(
            eof.get("weight").and_then(toml::Value::as_integer),
            Some(200)
        );
    });

    // Rename an enum value used by the eof record.
    let command =
        SchemaCommand::rename_enum_value(&project, "items", "ItemSpecial", "Rare", "RareItem")
            .unwrap();
    apply_and_check_undo(&mut project, &command, |project| {
        let eof = project.manifest.files["pub/dat001.eif"]
            .eof
            .as_ref()
            .unwrap();
        assert_eq!(
            eof.get("special").and_then(toml::Value::as_str),
            Some("RareItem")
        );
    });

    // Removing an enum value used only by the stored eof is refused like a
    // record using it.
    {
        let eof = project
            .manifest
            .files
            .get_mut("pub/dat001.eif")
            .and_then(|meta| meta.eof.as_mut())
            .unwrap();
        eof.insert(
            "special".to_owned(),
            toml::Value::String("Unique".to_owned()),
        );
    }
    let command =
        SchemaCommand::remove_enum_value(&project, "items", "ItemSpecial", "Unique").unwrap();
    let mut refs = RefIndex::build(&project);
    let error = command
        .apply(&mut project, &mut refs)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("pub/dat001.eif") && error.contains("special"),
        "{error}"
    );

    // Add an enum value leaves stored eof values alone.
    let command =
        SchemaCommand::add_enum_value(&project, "items", "ItemSpecial", "Fresh", 77).unwrap();
    apply_and_check_undo(&mut project, &command, |_| {});
}

#[test]
fn schema_commands_migrate_nested_struct_and_list_eof_values() {
    let source = synthetic_source();
    let mut project = imported_for(TargetFormat::Vanilla, &source);
    let schema = project.schema("shops").expect("shops schema").clone();
    let mut shop = default_record(&schema);
    shop.insert("name".to_owned(), Value::Str("Store".to_owned()));
    let trade_fields = match &schema.field("trades").unwrap().ty {
        FieldType::List { item, .. } => match item.as_ref() {
            FieldType::Struct(fields) => fields.clone(),
            _ => panic!("trades struct"),
        },
        _ => panic!("trades list"),
    };
    let mut trade = default_record_for_fields(&trade_fields, &schema);
    trade.insert("item_id".to_owned(), Value::Int(3));
    trade.insert("buy_price".to_owned(), Value::Int(10));
    shop.insert("trades".to_owned(), Value::List(vec![Value::Struct(trade)]));
    let eof = record_to_toml_table(&shop);
    project.manifest.files.insert(
        "pub/dts001.esf".to_owned(),
        BinaryFileMeta {
            checksums: Vec::new(),
            version: None,
            content_hash: String::new(),
            order: None,
            eof: Some(eof),
        },
    );

    let command = SchemaCommand::add_field_with_layout(
        &project,
        "shops",
        "trades",
        4,
        int_field("extra_price", 0, 100, 12),
        Some(DefaultValue::Int(12)),
        Some("vanilla".to_owned()),
    )
    .expect("add nested field");
    apply_and_check_undo(&mut project, &command, |project| {
        let eof = project.manifest.files["pub/dts001.esf"]
            .eof
            .as_ref()
            .unwrap();
        let trades = eof.get("trades").and_then(toml::Value::as_array).unwrap();
        let row = trades[0].as_table().unwrap();
        assert_eq!(
            row.get("extra_price").and_then(toml::Value::as_integer),
            Some(12)
        );
    });

    let command =
        SchemaCommand::rename_field(&project, "shops", "trades.item_id", "product_id").unwrap();
    apply_and_check_undo(&mut project, &command, |project| {
        let eof = project.manifest.files["pub/dts001.esf"]
            .eof
            .as_ref()
            .unwrap();
        let row = eof.get("trades").unwrap().as_array().unwrap()[0]
            .as_table()
            .unwrap();
        assert_eq!(
            row.get("product_id").and_then(toml::Value::as_integer),
            Some(3)
        );
        assert!(row.get("item_id").is_none());
    });

    let command = SchemaCommand::remove_field(&project, "shops", "trades.max_amount").unwrap();
    apply_and_check_undo(&mut project, &command, |project| {
        let eof = project.manifest.files["pub/dts001.esf"]
            .eof
            .as_ref()
            .unwrap();
        let row = eof.get("trades").unwrap().as_array().unwrap()[0]
            .as_table()
            .unwrap();
        assert!(row.get("max_amount").is_none());
    });
}

fn default_record_for_fields(fields: &[Field], schema: &Schema) -> Record {
    // Reuse the canonical record default builder via a temporary schema field.
    let mut record = Record::new();
    for field in fields {
        let value = match &field.default {
            Some(DefaultValue::Int(value)) => Value::Int(*value),
            Some(DefaultValue::String(value)) => Value::Str(value.clone()),
            Some(DefaultValue::Enum(value)) => Value::Enum(value.clone()),
            Some(DefaultValue::Bool(value)) => Value::Bool(*value),
            _ => match &field.ty {
                FieldType::Int { min, max } => {
                    Value::Int(if *min <= 0 && 0 <= *max { 0 } else { *min })
                }
                FieldType::String { .. } => Value::Str(String::new()),
                FieldType::Bool => Value::Bool(false),
                FieldType::Enum { name } => Value::Enum(
                    schema
                        .enum_def(name)
                        .and_then(|definition| definition.values.keys().next().cloned())
                        .unwrap_or_default(),
                ),
                FieldType::List { .. } => Value::List(Vec::new()),
                FieldType::Struct(sub) => Value::Struct(default_record_for_fields(sub, schema)),
            },
        };
        record.insert(field.name.clone(), value);
    }
    record
}

#[test]
fn update_schemas_from_preset_and_schema_reload_migrate_stored_eof() {
    let source = synthetic_source();
    let mut project = imported_vanilla(&source);
    // Remove `weight` from the project schema (and its layout binding), leaving
    // the stored eof record with its old value.
    let mut schema = project.schema("items").unwrap().clone();
    schema.fields.retain(|field| field.name != "weight");
    for layout in schema.layouts.values_mut() {
        layout
            .items
            .retain(|item| item.field.as_deref() != Some("weight"));
    }
    let source_bytes = schema.to_toml().into_bytes();
    project.set_schema("items", schema, source_bytes);

    let plan = eostudio_core::schema_update::plan(&project, "0.3.x").expect("plan");
    let selection = plan.default_selection();
    let mut refs = RefIndex::build(&project);
    let commands =
        eostudio_core::schema_update::apply_plan(&mut project, &mut refs, &plan, &selection)
            .expect("apply preset plan");
    assert!(project.schema("items").unwrap().field("weight").is_some());
    assert_eq!(
        project.manifest.files["pub/dat001.eif"]
            .eof
            .as_ref()
            .unwrap()
            .get("weight")
            .and_then(toml::Value::as_integer),
        Some(0)
    );
    for command in commands.iter().rev() {
        command
            .revert(&mut project, &mut refs)
            .expect("undo preset");
    }
    assert!(project.schema("items").unwrap().field("weight").is_none());

    // Git-style reload: an external schema edit adds a field; reloading the
    // schema migrates the stored eof record like reloaded records.
    let fs = MemoryFs::new();
    project.mark_all_dirty();
    project.save(&fs, "p").expect("save");
    let mut editor_project = Project::load(&fs, "p").expect("load");
    let mut refs = RefIndex::build(&editor_project);
    let command = SchemaCommand::add_field_with_layout(
        &editor_project,
        "items",
        "",
        editor_project.schema("items").unwrap().fields.len(),
        int_field("reload_field", 0, 252, 6),
        Some(DefaultValue::Int(6)),
        Some("vanilla".to_owned()),
    )
    .expect("add field for reload");
    command
        .apply(&mut editor_project, &mut refs)
        .expect("apply field for reload");
    let new_schema_source = editor_project.schema_files["items"].clone();
    let mut reloaded = Project::load(&fs, "p").expect("load before external schema edit");
    fs.write("p/schema/items.toml", &new_schema_source).unwrap();

    let report = reloaded.reload_changed(&fs, "p", &["schema/items.toml".to_owned()]);
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert_eq!(
        reloaded.manifest.files["pub/dat001.eif"]
            .eof
            .as_ref()
            .unwrap()
            .get("reload_field")
            .and_then(toml::Value::as_integer),
        Some(6)
    );
}

#[test]
fn all_pub_tables_and_formats_survive_schema_change_build_read_and_undo() {
    let source = synthetic_source();
    for format in [
        TargetFormat::Vanilla,
        TargetFormat::Eoserv,
        TargetFormat::Deep,
        TargetFormat::Reoserv,
        TargetFormat::Client,
    ] {
        let build_kind = build_kind_for(format);
        let mut project = imported_for(format, &source);
        let baseline = build_files(&mut project, format);
        assert!(!baseline.is_empty(), "{format}: baseline build wrote files");

        let tables = eligible_tables(&project, build_kind);
        assert!(!tables.is_empty(), "{format}: has tables");
        assert!(
            tables.iter().any(|table| table == "pets"),
            "{format}: custom table included: {tables:?}"
        );

        let mut commands = Vec::new();
        for table in &tables {
            let schema = project.schema(table).expect("schema").clone();
            let Some((layout_name, _)) =
                eostudio_core::schema::layout_for_build(&schema, build_kind)
            else {
                continue;
            };
            let field = int_field("r12_extra", 0, 100, 7);
            let command = SchemaCommand::add_field_with_layout(
                &project,
                table,
                "",
                schema.fields.len(),
                field,
                Some(DefaultValue::Int(7)),
                Some(layout_name.to_owned()),
            )
            .unwrap_or_else(|error| panic!("{format}/{table}: add field command: {error}"));
            let mut refs = RefIndex::build(&project);
            command
                .apply(&mut project, &mut refs)
                .unwrap_or_else(|error| panic!("{format}/{table}: apply: {error}"));
            commands.push(command);
        }

        let changed = build_files(&mut project, format);
        for table in &tables {
            let schema = project.schema(table).expect("schema").clone();
            let Some(entry) = eostudio_core::schema::file_for_build(&schema, build_kind) else {
                continue;
            };
            let path = target_file_path(format, &entry.file);
            let bytes = changed
                .get(&path)
                .unwrap_or_else(|| panic!("{format}/{table}: missing built file {path}"));
            let (_header, records) = codec::decode(&schema, &entry.layout, bytes)
                .unwrap_or_else(|error| panic!("{format}/{table}: decode {}: {error}", entry.file));
            assert!(!records.is_empty(), "{format}/{table}: records exported");
            assert!(
                records
                    .iter()
                    .all(|record| record.get("r12_extra") == Some(&Value::Int(7))),
                "{format}/{table}: read back added field on every record (including eof) in {}",
                entry.file
            );
        }

        for command in commands.iter().rev() {
            let mut refs = RefIndex::build(&project);
            command
                .revert(&mut project, &mut refs)
                .unwrap_or_else(|error| panic!("{format}: undo: {error}"));
        }
        let after_undo = build_files(&mut project, format);
        assert_eq!(
            after_undo, baseline,
            "{format}: build bytes after undo must match the baseline"
        );
    }
}

fn run_cmd(
    project: &mut Project,
    refs: &mut RefIndex,
    build: impl FnOnce(&Project) -> SchemaCommand,
) {
    let command = build(project);
    command
        .apply(project, refs)
        .unwrap_or_else(|error| panic!("{}: {error}", command.label()));
}

#[test]
fn general_schema_edits_on_imported_project_then_build_all_targets() {
    let source = synthetic_source();
    let mut project = imported_vanilla(&source);
    let mut refs = RefIndex::build(&project);

    // Metadata and hints.
    run_cmd(&mut project, &mut refs, |prj| {
        SchemaCommand::set_description(prj, "items", Some("Edited".to_owned())).unwrap()
    });
    run_cmd(&mut project, &mut refs, |prj| {
        SchemaCommand::set_metadata(
            prj,
            "items",
            TableMetadataPatch {
                label: Some(Some("Things".to_owned())),
                singular: Some(Some("Thing".to_owned())),
                icon: Some(Some("items".to_owned())),
            },
        )
        .unwrap()
    });
    run_cmd(&mut project, &mut refs, |prj| {
        SchemaCommand::set_hints(
            prj,
            "items",
            "weight",
            HintPatch {
                label: Some(Some("Mass".to_owned())),
                order: Some(Some(2)),
                ..HintPatch::default()
            },
        )
        .unwrap()
    });
    run_cmd(&mut project, &mut refs, |prj| {
        SchemaCommand::set_group(prj, "items", "R12 Group", Some(Default::default())).unwrap()
    });
    run_cmd(&mut project, &mut refs, |prj| {
        SchemaCommand::rename_group(prj, "items", "R12 Group", "R12 Renamed").unwrap()
    });
    run_cmd(&mut project, &mut refs, |prj| {
        SchemaCommand::set_group(prj, "items", "R12 Renamed", None).unwrap()
    });
    run_cmd(&mut project, &mut refs, |prj| {
        SchemaCommand::set_roles(prj, "items", "weight", vec![Role::Amount]).unwrap()
    });
    run_cmd(&mut project, &mut refs, |prj| {
        SchemaCommand::set_field_reserved(prj, "items", "weight", true).unwrap()
    });
    run_cmd(&mut project, &mut refs, |prj| {
        SchemaCommand::set_ref(
            prj,
            "items",
            "spec1",
            Some(eostudio_core::schema::FieldRef::Table("items".to_owned())),
        )
        .unwrap()
    });
    run_cmd(&mut project, &mut refs, |prj| {
        SchemaCommand::set_field_reserved(prj, "items", "weight", false).unwrap()
    });
    run_cmd(&mut project, &mut refs, |prj| {
        SchemaCommand::set_roles(prj, "items", "weight", Vec::new()).unwrap()
    });

    // Enums, flags, attributes and labels.
    run_cmd(&mut project, &mut refs, |prj| {
        SchemaCommand::add_enum(
            prj,
            "items",
            "R12Enum",
            [("One".to_owned(), 0), ("Two".to_owned(), 1)]
                .into_iter()
                .collect(),
        )
        .unwrap()
    });
    run_cmd(&mut project, &mut refs, |prj| {
        SchemaCommand::add_enum_value(prj, "items", "R12Enum", "Three", 2).unwrap()
    });
    run_cmd(&mut project, &mut refs, |prj| {
        SchemaCommand::rename_enum(prj, "items", "R12Enum", "R12Renamed").unwrap()
    });
    run_cmd(&mut project, &mut refs, |prj| {
        SchemaCommand::rename_enum_value(prj, "items", "R12Renamed", "Three", "Third").unwrap()
    });
    run_cmd(&mut project, &mut refs, |prj| {
        SchemaCommand::set_enum_value(prj, "items", "R12Renamed", "Third", 3).unwrap()
    });
    run_cmd(&mut project, &mut refs, |prj| {
        SchemaCommand::set_enum_flag(
            prj,
            "items",
            "R12Renamed",
            "r12_flag",
            Some(vec!["One".to_owned(), "Two".to_owned()]),
        )
        .unwrap()
    });
    run_cmd(&mut project, &mut refs, |prj| {
        SchemaCommand::set_enum_attr(
            prj,
            "items",
            "R12Renamed",
            "One",
            "r12_attr",
            Some(eostudio_core::schema::EnumAttrValue::Int(4)),
        )
        .unwrap()
    });
    run_cmd(&mut project, &mut refs, |prj| {
        SchemaCommand::remove_enum_value(prj, "items", "R12Renamed", "Third").unwrap()
    });
    run_cmd(&mut project, &mut refs, |prj| {
        SchemaCommand::remove_enum(prj, "items", "R12Renamed").unwrap()
    });

    // Layout header and item edits.
    run_cmd(&mut project, &mut refs, |prj| {
        SchemaCommand::set_layout_header_magic(prj, "items", "vanilla", Some("EIF".to_owned()))
            .unwrap()
    });
    run_cmd(&mut project, &mut refs, |prj| {
        SchemaCommand::insert_layout_header_item(
            prj,
            "items",
            "vanilla",
            4,
            HeaderItem {
                name: Some("extra_header".to_owned()),
                role: HeaderRole::Checksum,
                encoding: ScalarEncoding::Char,
            },
        )
        .unwrap()
    });
    run_cmd(&mut project, &mut refs, |prj| {
        SchemaCommand::change_layout_header_item(
            prj,
            "items",
            "vanilla",
            4,
            HeaderItem {
                name: Some("extra_header".to_owned()),
                role: HeaderRole::Checksum,
                encoding: ScalarEncoding::Short,
            },
        )
        .unwrap()
    });
    run_cmd(&mut project, &mut refs, |prj| {
        SchemaCommand::remove_layout_header_item(prj, "items", "vanilla", 4).unwrap()
    });

    // File settings on the custom table: rename its file and keep the stored
    // eof metadata attached to it.
    run_cmd(&mut project, &mut refs, |prj| {
        SchemaCommand::set_layout_file_settings(
            prj,
            "pets",
            "vanilla",
            LayoutFileSettings {
                file: Some("pub/dpt002.epf".to_owned()),
                split: Some(2),
                builds: None,
            },
        )
        .unwrap()
    });
    assert!(project.manifest.files.contains_key("pub/dpt002.epf"));
    assert!(!project.manifest.files.contains_key("pub/dpt001.epf"));

    // Add a field to items, then build every target.
    run_cmd(&mut project, &mut refs, |prj| {
        SchemaCommand::add_field_with_layout(
            prj,
            "items",
            "",
            prj.schema("items").unwrap().fields.len(),
            int_field("r12_final", 0, 100, 8),
            Some(DefaultValue::Int(8)),
            Some("vanilla".to_owned()),
        )
        .unwrap()
    });

    for format in [
        TargetFormat::Client,
        TargetFormat::Vanilla,
        TargetFormat::Eoserv,
        TargetFormat::Deep,
        TargetFormat::Reoserv,
    ] {
        let files = build_files(&mut project, format);
        assert!(!files.is_empty(), "{format}: build produced files");
    }
}

#[test]
fn importing_files_with_or_without_extra_field_never_produces_garbage() {
    let source = synthetic_source();
    let exported = {
        let mut source = source.clone();
        vanilla::export(&mut source).expect("export source")
    };
    let items_file = exported
        .iter()
        .find(|file| file.path == "pub/dat001.eif")
        .expect("items file")
        .clone();

    // Project already has an extra field at the end of the vanilla layout.
    let mut base = Project::from_preset("0.3.x", "With Field").expect("preset");
    let mut refs = RefIndex::build(&base);
    let command = SchemaCommand::add_field_with_layout(
        &base,
        "items",
        "",
        base.schema("items").unwrap().fields.len(),
        int_field("mana_regen", 0, 252, 5),
        Some(DefaultValue::Int(5)),
        Some("vanilla".to_owned()),
    )
    .expect("add field");
    command.apply(&mut base, &mut refs).expect("apply");

    // Source file WITH the extra field: import succeeds and has the value.
    let layout = base
        .schema("items")
        .unwrap()
        .layout("vanilla")
        .unwrap()
        .clone();
    let mut extra_field = int_field("mana_regen", 0, 252, 5);
    extra_field.default = Some(DefaultValue::Int(5));
    let mut with_schema = base.schema("items").unwrap().clone();
    // Export a file using the schema with the extra field by building a source
    // project with the same field.
    let mut with_source = source.clone();
    let mut with_refs = RefIndex::build(&with_source);
    SchemaCommand::add_field_with_layout(
        &with_source,
        "items",
        "",
        with_source.schema("items").unwrap().fields.len(),
        int_field("mana_regen", 0, 252, 5),
        Some(DefaultValue::Int(5)),
        Some("vanilla".to_owned()),
    )
    .unwrap()
    .apply(&mut with_source, &mut with_refs)
    .expect("apply to source");
    let with_export = {
        let mut with_source = with_source;
        vanilla::export(&mut with_source).expect("export with field")
    };
    let with_file = with_export
        .iter()
        .find(|file| file.path == "pub/dat001.eif")
        .expect("with items")
        .bytes
        .clone();
    let mut imported_with = base.clone();
    let report = vanilla::import(
        &[vanilla::VanillaFile {
            path: "pub/dat001.eif".into(),
            bytes: with_file,
        }],
        &mut imported_with,
    )
    .expect("import file with extra field");
    assert!(report.counts["items"] > 0);
    let record = imported_with.tables["items"]
        .values()
        .next()
        .expect("item record");
    assert!(record.contains_key("mana_regen"));

    // Source file WITHOUT the extra field: either a clear error or a correct
    // import with the default value, never shifted garbage records.
    let mut imported_without = base.clone();
    let result = vanilla::import(
        &[vanilla::VanillaFile {
            path: "pub/dat001.eif".into(),
            bytes: items_file.bytes,
        }],
        &mut imported_without,
    );
    match result {
        Ok(report) => {
            assert!(report.counts["items"] > 0);
            let schema = imported_without.schema("items").unwrap().clone();
            let record = imported_without.tables["items"]
                .values()
                .next()
                .expect("item record");
            assert_eq!(record.get("mana_regen"), Some(&Value::Int(5)));
            assert!(record.get("name").is_some());
            let _ = (&layout, &mut with_schema, &extra_field, &schema);
        }
        Err(error) => {
            let text = error.to_string();
            assert!(
                text.contains("pub/dat001.eif") && !text.is_empty(),
                "{text}"
            );
        }
    }
}

#[test]
fn import_direction_all_pub_tables_with_and_without_extra_field() {
    let source = synthetic_source();
    let tables = [
        "arenas",
        "classes",
        "drops",
        "inns",
        "items",
        "npcs",
        "pets",
        "shops",
        "skill_masters",
        "spells",
        "talk",
    ];
    for table in tables {
        let mut base_source = source.clone();
        let base_files = vanilla::export(&mut base_source).expect("export base");
        let with_schema_source = {
            let schema = source.schema(table).expect("schema").clone();
            let mut p = source.clone();
            let mut refs = RefIndex::build(&p);
            let command = SchemaCommand::add_field_with_layout(
                &p,
                table,
                "",
                schema.fields.len(),
                int_field("mana_regen", 0, 252, 7),
                Some(DefaultValue::Int(7)),
                Some("vanilla".to_owned()),
            )
            .unwrap_or_else(|error| panic!("{table}: add command: {error}"));
            command.apply(&mut p, &mut refs).expect("apply extra");
            p
        };
        let mut with_source = with_schema_source.clone();
        let with_files = vanilla::export(&mut with_source).expect("export with extra");
        let schema = source.schema(table).expect("schema").clone();
        let entry = eostudio_core::schema::file_for_build(&schema, BuildKind::Server)
            .unwrap_or_else(|| panic!("{table}: server file"));
        let filter = |files: &[vanilla::VanillaFile]| -> Vec<vanilla::VanillaFile> {
            files
                .iter()
                .filter(|file| entry.matches_path(&file.path).is_some())
                .cloned()
                .collect()
        };
        let base_table_files = filter(&base_files);
        let with_table_files = filter(&with_files);
        assert!(!base_table_files.is_empty(), "{table}: base files");
        assert!(!with_table_files.is_empty(), "{table}: with files");

        let mut project_with_extra =
            Project::from_preset("0.3.x", "Import Direction").expect("preset");
        add_pets_schema(&mut project_with_extra);
        let mut refs = RefIndex::build(&project_with_extra);
        let command = SchemaCommand::add_field_with_layout(
            &project_with_extra,
            table,
            "",
            project_with_extra.schema(table).unwrap().fields.len(),
            int_field("mana_regen", 0, 252, 7),
            Some(DefaultValue::Int(7)),
            Some("vanilla".to_owned()),
        )
        .unwrap();
        command
            .apply(&mut project_with_extra, &mut refs)
            .expect("apply to import target");

        let mut imported_with = project_with_extra.clone();
        let with_report = vanilla::import(&with_table_files, &mut imported_with)
            .unwrap_or_else(|error| panic!("{table}: import with extra: {error}"));
        assert_eq!(with_report.counts[table], 1, "{table}: with count");

        let mut imported_without = project_with_extra.clone();
        match vanilla::import(&base_table_files, &mut imported_without) {
            Ok(report) => {
                assert_eq!(
                    report.counts[table], 1,
                    "{table}: without extra accepted with wrong record count"
                );
                let schema = imported_without.schema(table).unwrap().clone();
                let name_field = schema
                    .fields
                    .iter()
                    .find(|field| field.role(&Role::Name))
                    .map(|field| field.name.clone());
                let records: Vec<&Record> = match schema.attach_to {
                    Some(_) => imported_without
                        .attached
                        .get(table)
                        .into_iter()
                        .flat_map(|owners| owners.values())
                        .flatten()
                        .collect(),
                    None => imported_without
                        .tables
                        .get(table)
                        .map(|records| records.values().collect())
                        .unwrap_or_default(),
                };
                assert_eq!(records.len(), 1, "{table}: without extra records");
                for record in records {
                    assert_eq!(record.get("mana_regen"), Some(&Value::Int(7)));
                    if let Some(name_field) = &name_field {
                        assert_eq!(
                            record.get(name_field),
                            Some(&Value::Str(format!("Test {table}"))),
                            "{table}: without extra name must not be shifted"
                        );
                    }
                }
            }
            Err(error) => {
                let text = error.to_string();
                assert!(
                    text.contains(table) || text.contains(&entry.file),
                    "{table}: clear import error names the file or table: {text}"
                );
            }
        }
    }
}

#[test]
fn import_file_with_extra_into_project_without_field_is_error_or_correct() {
    let source = synthetic_source();
    let tables = [
        "arenas",
        "classes",
        "drops",
        "inns",
        "items",
        "npcs",
        "pets",
        "shops",
        "skill_masters",
        "spells",
        "talk",
    ];
    for table in tables {
        let schema = source.schema(table).expect("schema").clone();
        let entry = eostudio_core::schema::file_for_build(&schema, BuildKind::Server)
            .unwrap_or_else(|| panic!("{table}: server file"));
        let mut with_source = source.clone();
        let mut refs = RefIndex::build(&with_source);
        SchemaCommand::add_field_with_layout(
            &with_source,
            table,
            "",
            schema.fields.len(),
            int_field("mana_regen", 0, 252, 7),
            Some(DefaultValue::Int(7)),
            Some("vanilla".to_owned()),
        )
        .unwrap()
        .apply(&mut with_source, &mut refs)
        .expect("apply extra");
        let with_files = vanilla::export(&mut with_source).expect("export with extra");
        let table_files: Vec<vanilla::VanillaFile> = with_files
            .into_iter()
            .filter(|file| entry.matches_path(&file.path).is_some())
            .collect();

        let mut project = Project::from_preset("0.3.x", "No Extra").expect("preset");
        add_pets_schema(&mut project);
        match vanilla::import(&table_files, &mut project) {
            Ok(report) => {
                assert_eq!(
                    report.counts[table], 1,
                    "{table}: file with extra accepted as wrong record count"
                );
                let schema = project.schema(table).unwrap().clone();
                let name_field = schema
                    .fields
                    .iter()
                    .find(|field| field.role(&Role::Name))
                    .map(|field| field.name.clone());
                let records: Vec<&Record> = match schema.attach_to {
                    Some(_) => project
                        .attached
                        .get(table)
                        .into_iter()
                        .flat_map(|owners| owners.values())
                        .flatten()
                        .collect(),
                    None => project
                        .tables
                        .get(table)
                        .map(|records| records.values().collect())
                        .unwrap_or_default(),
                };
                assert_eq!(records.len(), 1, "{table}: wrong record count");
                if let Some(name_field) = &name_field {
                    assert_eq!(
                        records[0].get(name_field),
                        Some(&Value::Str(format!("Test {table}"))),
                        "{table}: file with extra parsed as shifted garbage"
                    );
                }
            }
            Err(error) => {
                let text = error.to_string();
                assert!(
                    text.contains(table) || text.contains(&entry.file),
                    "{table}: clear error: {text}"
                );
            }
        }
    }
}

const DEEP_PETS: &str = r#"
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

[layouts.deep]
file = "pub/serv_pets.epf"
builds = ["deep"]
eof = true

[layouts.deep.header]
magic = "EPT"

[[layouts.deep.header.items]]
name = "checksum_1"
role = "checksum"
encoding = "short"

[[layouts.deep.header.items]]
name = "checksum_2"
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
field = "graphic_id"
encoding = "short"
"#;

#[test]
fn custom_deep_layout_eof_migrates_and_round_trips() {
    let mut known: Vec<String> = presets::TABLE_NAMES
        .iter()
        .map(|name| (*name).to_owned())
        .collect();
    known.push("pets".to_owned());
    known.push("quests".to_owned());
    let known_refs: Vec<&str> = known.iter().map(String::as_str).collect();
    let make_project = || {
        let mut project = Project::from_preset("0.3.x", "Deep Pets").expect("preset");
        let schema =
            Schema::parse("schema/pets.toml", DEEP_PETS, &known_refs).expect("pets schema");
        project.set_schema("pets", schema, DEEP_PETS.as_bytes().to_vec());
        project.ensure_schema_table("pets");
        let schema = project.schema("pets").unwrap().clone();
        let mut pet = default_record(&schema);
        pet.insert("name".into(), Value::Str("Rex".into()));
        pet.insert("graphic_id".into(), Value::Int(3));
        project.insert_record("pets", key("rex"), pet);
        project
    };
    let mut source = make_project();
    let exported = deep::export(&mut source).expect("deep export");
    let mut target = make_project();
    target.ensure_schema_table("pets");
    target.tables.get_mut("pets").unwrap().clear();
    deep::import(&exported.files, &mut target).expect("deep import");
    let meta = target
        .manifest
        .files
        .get("pub/serv_pets.epf")
        .expect("manifest");
    assert!(meta.eof.is_some(), "custom deep eof stored in manifest");

    let baseline = build_files(&mut target, TargetFormat::Deep);
    let schema = target.schema("pets").unwrap().clone();
    let mut refs = RefIndex::build(&target);
    let command = SchemaCommand::add_field_with_layout(
        &target,
        "pets",
        "",
        schema.fields.len(),
        int_field("mana_regen", 0, 252, 4),
        Some(DefaultValue::Int(4)),
        Some("deep".to_owned()),
    )
    .expect("add field");
    command.apply(&mut target, &mut refs).expect("apply");
    assert_eq!(
        target.manifest.files["pub/serv_pets.epf"]
            .eof
            .as_ref()
            .unwrap()
            .get("mana_regen")
            .and_then(toml::Value::as_integer),
        Some(4)
    );
    let changed = build_files(&mut target, TargetFormat::Deep);
    let schema = target.schema("pets").unwrap().clone();
    let (_header, records) =
        codec::decode(&schema, "deep", &changed["pub/serv_pets.epf"]).expect("decode deep pets");
    assert_eq!(records.len(), 2);
    assert_eq!(records[1].get("mana_regen"), Some(&Value::Int(4)));

    command.revert(&mut target, &mut refs).expect("undo");
    let after_undo = build_files(&mut target, TargetFormat::Deep);
    assert_eq!(after_undo, baseline);
}
