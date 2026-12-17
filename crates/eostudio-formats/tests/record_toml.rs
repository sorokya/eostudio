use std::collections::HashMap;

use eostudio_core::keys::{Key, KeyAllocator};
use eostudio_core::record::{
    Record, RefValue, Value, ids_to_refs, record_from_toml, record_from_toml_with_owner,
    record_to_toml, refs_to_ids,
};
use eostudio_core::schema::{Role, Schema, presets};
use eostudio_formats::codec::{decode, encode};
use eostudio_formats::emf::{EMF_LAYOUT, decode_map};

const FILES: &[(&str, &str)] = &[
    ("server/pub/dat001.eif", "items"),
    ("server/pub/dtn001.enf", "npcs"),
    ("server/pub/dsl001.esf", "spells"),
    ("server/pub/dat001.ecf", "classes"),
    ("server/pub/dts001.esf", "shops"),
    ("server/pub/dsm001.emf", "skill_masters"),
    ("server/pub/dtd001.edf", "drops"),
    ("server/pub/din001.eid", "inns"),
    ("server/pub/ttd001.etf", "talk"),
];

fn fallback(table: &str) -> &'static str {
    match table {
        "items" => "item",
        "npcs" => "npc",
        "spells" => "spell",
        "classes" => "class",
        "shops" => "shop",
        "skill_masters" => "skill_master",
        "drops" => "drop",
        "inns" => "inn",
        "talk" => "talk",
        "maps" => "map",
        _ => "record",
    }
}

fn record_id(table: &str, index: usize, record: &Record) -> u32 {
    match table {
        "shops" | "skill_masters" | "inns" => match record.get("behavior_id") {
            Some(Value::Int(value)) => u32::try_from(*value).unwrap_or(0),
            _ => (index + 1) as u32,
        },
        _ => (index + 1) as u32,
    }
}

#[test]
fn every_0028_pub_record_toml_round_trips() {
    let Some(root) = eostudio_testdata::path() else {
        eprintln!("skipping: test data is missing");
        return;
    };
    let schemas: Vec<Schema> = presets::load("0.0.28");
    let mut decoded: HashMap<String, Vec<Record>> = HashMap::new();
    let mut found_any = false;
    for (relative, table) in FILES {
        let path = root.join(relative);
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        found_any = true;
        let schema = schemas
            .iter()
            .find(|schema| schema.table == *table)
            .expect("schema table");
        let (_header, records) =
            decode(schema, "vanilla", &bytes).unwrap_or_else(|error| panic!("{relative}: {error}"));
        decoded.insert((*table).to_owned(), records);
    }
    if !found_any {
        eprintln!("skipping: server pub test data is missing");
        return;
    }

    let mut forward: HashMap<(String, u32), Key> = HashMap::new();
    let mut reverse: HashMap<(String, Key), u32> = HashMap::new();
    for schema in &schemas {
        let Some(records) = decoded.get(&schema.table) else {
            continue;
        };
        let mut allocator = KeyAllocator::empty();
        for (index, record) in records.iter().enumerate() {
            let id = record_id(&schema.table, index, record);
            let name = match record.get("name") {
                Some(Value::Str(name)) => name.as_str(),
                _ => "",
            };
            let key = allocator.allocate(name, fallback(&schema.table), id);
            forward.insert((schema.table.clone(), id), key.clone());
            reverse.insert((schema.table.clone(), key), id);
        }
    }

    // Maps too, so inn map references resolve like an importer would.
    let maps_dir = root.join("server/maps");
    if maps_dir.is_dir() {
        let mut allocator = KeyAllocator::empty();
        let mut entries: Vec<_> = std::fs::read_dir(&maps_dir)
            .expect("read maps")
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .filter(|path| {
                path.extension().is_some_and(|ext| ext == "emf")
                    && path
                        .file_stem()
                        .and_then(|stem| stem.to_str())
                        .is_some_and(|stem| {
                            !stem.is_empty() && stem.bytes().all(|b| b.is_ascii_digit())
                        })
            })
            .collect();
        entries.sort();
        for path in entries {
            let id: u32 = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .and_then(|stem| stem.parse().ok())
                .expect("numeric map stem");
            let bytes = std::fs::read(&path).expect("read map");
            let map_schema = schemas
                .iter()
                .find(|schema| schema.table == "maps")
                .expect("maps schema");
            let map = decode_map(map_schema, EMF_LAYOUT, "", &bytes).expect("decode map");
            let name = eostudio_core::map_model::map_name(&map, map_schema).to_owned();
            let key = allocator.allocate(&name, "map", id);
            forward.insert(("maps".to_owned(), id), key.clone());
            reverse.insert(("maps".to_owned(), key), id);
        }
    }

    let lookup_to_key =
        |table: &str, id: u32| -> Option<Key> { forward.get(&(table.to_owned(), id)).cloned() };
    let lookup_to_id = |table: &str, key: &Key| -> Option<u32> {
        reverse.get(&(table.to_owned(), key.clone())).copied()
    };

    let mut total = 0usize;
    let mut dangling = 0usize;
    let mut per_table = Vec::new();
    let mut converted: HashMap<String, Vec<Record>> = HashMap::new();
    for schema in &schemas {
        let Some(records) = decoded.get(&schema.table) else {
            continue;
        };
        let mut converted_records = Vec::with_capacity(records.len());
        let defaults = eostudio_core::record::default_record(schema);
        for (index, record) in records.iter().enumerate() {
            let with_refs = ids_to_refs(record, schema, &lookup_to_key);
            converted_records.push(with_refs.clone());
            dangling += count_dangling_record(&with_refs);
            let text = record_to_toml(schema, &with_refs, &[]);
            let (loaded, attached) = record_from_toml(schema, &text, &[])
                .unwrap_or_else(|error| panic!("{} record {index}: {error}\n{text}", schema.table));
            assert!(attached.is_empty());
            // Own-id fields are omitted from record TOML; the id lock supplies
            // them on export, so a loaded record carries the schema default.
            let mut expected = with_refs.clone();
            for field in &schema.fields {
                if field.role(&Role::Id)
                    && let Some(value) = defaults.get(&field.name)
                {
                    expected.insert(field.name.clone(), value.clone());
                }
            }
            assert_eq!(
                loaded, expected,
                "{} record {index} differs after load\n{text}",
                schema.table
            );
            let text_again = record_to_toml(schema, &loaded, &[]);
            assert_eq!(
                text, text_again,
                "{} record {index} text is not stable",
                schema.table
            );
            // And the codec still accepts the original integer-id form.
            let header = eostudio_formats::codec::Header {
                magic: schema
                    .layout("vanilla")
                    .and_then(|l| l.header.magic.clone()),
                checksums: vec![0, 0],
                record_count: None,
                version: Some(1),
            };
            let encoded = encode(schema, "vanilla", &header, std::slice::from_ref(record))
                .unwrap_or_else(|error| panic!("{} record {index} encode: {error}", schema.table));
            let (_header, reopened) = decode(schema, "vanilla", &encoded)
                .unwrap_or_else(|error| panic!("{} record {index} reopen: {error}", schema.table));
            assert_eq!(&reopened[0], record);
            let round = refs_to_ids(&with_refs, schema, &lookup_to_id)
                .unwrap_or_else(|error| panic!("{} record {index}: {error}", schema.table));
            assert_eq!(
                &round, record,
                "{} record {index} refs_to_ids does not recover the decoded record",
                schema.table
            );
            total += 1;
        }
        converted.insert(schema.table.clone(), converted_records);
        per_table.push(format!("{}={}", schema.table, records.len()));
    }

    // Attach every decoded drops/talk record to its NPC (by npc id -> key)
    // and round-trip the NPC document with its attached sections.
    let npcs_schema = schemas
        .iter()
        .find(|schema| schema.table == "npcs")
        .expect("npcs schema");
    let drops_schema = schemas
        .iter()
        .find(|schema| schema.table == "drops")
        .expect("drops schema");
    let talk_schema = schemas
        .iter()
        .find(|schema| schema.table == "talk")
        .expect("talk schema");
    let decoded_drops = decoded.get("drops").cloned().unwrap_or_default();
    let decoded_talk = decoded.get("talk").cloned().unwrap_or_default();
    let converted_drops = converted.get("drops").cloned().unwrap_or_default();
    let converted_talk = converted.get("talk").cloned().unwrap_or_default();
    let converted_npcs = converted.get("npcs").cloned().unwrap_or_default();
    let decoded_npcs = decoded.get("npcs").cloned().unwrap_or_default();

    let mut drops_by_npc: HashMap<u32, Vec<Record>> = HashMap::new();
    for (index, record) in decoded_drops.iter().enumerate() {
        if let Some(Value::Int(npc_id)) = record.get("npc_id")
            && let Ok(npc_id) = u32::try_from(*npc_id)
        {
            drops_by_npc
                .entry(npc_id)
                .or_default()
                .push(converted_drops[index].clone());
        }
    }
    let mut talk_by_npc: HashMap<u32, Vec<Record>> = HashMap::new();
    for (index, record) in decoded_talk.iter().enumerate() {
        if let Some(Value::Int(npc_id)) = record.get("npc_id")
            && let Ok(npc_id) = u32::try_from(*npc_id)
        {
            talk_by_npc
                .entry(npc_id)
                .or_default()
                .push(converted_talk[index].clone());
        }
    }

    let mut attached_npcs = 0usize;
    let mut attached_sections = 0usize;
    let mut attached_records = 0usize;
    for (index, npc) in converted_npcs.iter().enumerate() {
        let npc_id = (index + 1) as u32;
        let Some(npc_key) = forward.get(&("npcs".to_owned(), npc_id)) else {
            panic!("npcs record {index} has no key");
        };
        let drops = drops_by_npc.get(&npc_id).cloned().unwrap_or_default();
        let talk = talk_by_npc.get(&npc_id).cloned().unwrap_or_default();
        if drops.is_empty() && talk.is_empty() {
            continue;
        }
        let text = record_to_toml(
            npcs_schema,
            npc,
            &[(drops_schema, &drops), (talk_schema, &talk)],
        );
        assert!(
            !text.contains("\nnpc_id = "),
            "attached NPC TOML must omit the owner field:\n{text}"
        );
        let (loaded, attached) =
            record_from_toml_with_owner(npcs_schema, npc_key, &text, &[drops_schema, talk_schema])
                .unwrap_or_else(|error| panic!("npc {index} with attachments: {error}\n{text}"));
        assert_eq!(loaded, *npc, "npc {index} changed after attached load");
        let mut expected_attached = Vec::new();
        if !drops.is_empty() {
            expected_attached.push(("drops".to_owned(), drops.clone()));
        }
        if !talk.is_empty() {
            expected_attached.push(("talk".to_owned(), talk.clone()));
        }
        assert_eq!(
            attached, expected_attached,
            "npc {index} attached records differ after load"
        );
        let loaded_drops = attached
            .iter()
            .find(|(table, _)| table == "drops")
            .map(|(_, records)| records.clone())
            .unwrap_or_default();
        let loaded_talk = attached
            .iter()
            .find(|(table, _)| table == "talk")
            .map(|(_, records)| records.clone())
            .unwrap_or_default();
        let text_again = record_to_toml(
            npcs_schema,
            &loaded,
            &[(drops_schema, &loaded_drops), (talk_schema, &loaded_talk)],
        );
        assert_eq!(text_again, text, "npc {index} attached TOML is not stable");
        attached_npcs += 1;
        attached_sections += usize::from(!drops.is_empty()) + usize::from(!talk.is_empty());
        attached_records += drops.len() + talk.len();
    }
    assert_eq!(
        attached_records,
        decoded_drops.len() + decoded_talk.len(),
        "every decoded drops/talk record should attach to an NPC ({attached_npcs} NPCs checked out of {})",
        decoded_npcs.len()
    );

    println!(
        "record TOML: {total} records across {} tables round-tripped ({}, {dangling} dangling refs); \
         {attached_npcs} NPCs with {attached_sections} attached sections and {attached_records} attached records",
        per_table.len(),
        per_table.join(", ")
    );
    assert!(total > 0);
    assert!(dangling > 0, "test data should exercise dangling refs");
}

fn count_dangling_record(record: &Record) -> usize {
    record.values().map(count_dangling).sum()
}

fn count_dangling(value: &Value) -> usize {
    match value {
        Value::Ref(RefValue::Dangling(_)) => 1,
        Value::List(values) => values.iter().map(count_dangling).sum(),
        Value::Struct(record) => record.values().map(count_dangling).sum(),
        _ => 0,
    }
}

#[test]
fn codec_encode_accepts_only_integer_ids_for_reference_fields() {
    use eostudio_core::schema::presets;
    use eostudio_formats::codec::{CodecErrorKind, Header, encode};

    let schema = presets::load_table("0.0.28", "items").expect("items schema");
    let header = Header {
        magic: Some("EIF".to_owned()),
        checksums: vec![0, 0],
        record_count: None,
        version: Some(1),
    };
    let mut record = eostudio_core::record::Record::new();
    record.insert(
        "class_requirement".to_owned(),
        Value::Ref(RefValue::Key(
            eostudio_core::keys::Key::new("traveler").unwrap(),
        )),
    );
    let error = encode(&schema, "vanilla", &header, &[record]).expect_err("ref must be rejected");
    match error.kind {
        CodecErrorKind::InvalidValue { message } => {
            assert!(
                message.contains("convert references to ids before encoding"),
                "{message}"
            );
        }
        other => panic!("unexpected error: {other:?}"),
    }
    let mut record = eostudio_core::record::Record::new();
    record.insert("class_requirement".to_owned(), Value::Int(1));
    encode(&schema, "vanilla", &header, &[record]).expect("integer id encodes");
}
