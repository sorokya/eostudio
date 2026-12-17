use eolib::data::EoWriter;
use eostudio_core::record::{Record, Value};
use eostudio_core::schema::presets;
use eostudio_core::schema::{DefaultValue, Field, FieldType, Header as SchemaHeader, Schema};

use super::{CodecError, Header, decode, detect, encode};

fn load_schema(preset: &str, table: &str) -> Schema {
    presets::load_table(preset, table).expect("preset table")
}

fn default_from_default_value(value: &DefaultValue) -> Value {
    match value {
        DefaultValue::Int(v) => Value::Int(*v),
        DefaultValue::String(v) => Value::Str(v.clone()),
        DefaultValue::Bool(v) => Value::Bool(*v),
        DefaultValue::Enum(v) => Value::Enum(v.clone()),
        DefaultValue::List(v) => Value::List(v.iter().map(default_from_default_value).collect()),
        DefaultValue::Struct(v) => {
            let mut record = Record::new();
            for (name, value) in v {
                record.insert(name.clone(), default_from_default_value(value));
            }
            Value::Struct(record)
        }
    }
}

fn default_for_field(field: &Field) -> Value {
    if let Some(default) = &field.default {
        return default_from_default_value(default);
    }
    default_for_type(&field.ty)
}

fn default_for_type(ty: &FieldType) -> Value {
    match ty {
        FieldType::Int { min, max } => {
            if *min <= 0 && 0 <= *max {
                Value::Int(0)
            } else {
                Value::Int(*min)
            }
        }
        FieldType::String { .. } => Value::Str(String::new()),
        FieldType::Bool => Value::Bool(false),
        FieldType::Enum { name } => Value::Enum(name.clone()),
        FieldType::List {
            item,
            min_items,
            max_items,
        } => {
            let count = (*min_items).min(*max_items);
            Value::List((0..count).map(|_| default_for_type(item)).collect())
        }
        FieldType::Struct(fields) => Value::Struct(default_record_of(fields)),
    }
}

fn default_record_of(fields: &[Field]) -> Record {
    let mut record = Record::new();
    for field in fields {
        record.insert(field.name.clone(), default_for_field(field));
    }
    record
}

fn full_record(schema: &Schema) -> Record {
    default_record_of(&schema.fields)
}

fn make_struct(schema: &Schema, field_name: &str, nested: &[&str]) -> Record {
    let mut fields = &schema.field(field_name).expect("field").ty;
    if let FieldType::List { item, .. } = fields {
        fields = item;
    }
    for name in nested {
        let FieldType::Struct(subfields) = fields else {
            panic!("{field_name} is not a struct before {name}");
        };
        fields = &subfields
            .iter()
            .find(|field| field.name == *name)
            .expect("nested field")
            .ty;
        if let FieldType::List { item, .. } = fields {
            fields = item;
        }
    }
    match fields {
        FieldType::Struct(fields) => default_record_of(fields),
        _ => panic!("{field_name} {nested:?} is not a struct"),
    }
}

fn make_list_struct(schema: &Schema, field_name: &str) -> Record {
    let field = schema.field(field_name).expect("field");
    let FieldType::List { item, .. } = &field.ty else {
        panic!("{field_name} is not a list");
    };
    match item.as_ref() {
        FieldType::Struct(fields) => default_record_of(fields),
        _ => panic!("{field_name} is not a list of structs"),
    }
}

fn read_file(relative: &str) -> Option<Vec<u8>> {
    let root = eostudio_testdata::path()?;
    std::fs::read(root.join(relative)).ok()
}

#[test]
fn every_0028_pub_round_trips_byte_identically() {
    let files = [
        ("server/pub/dat001.eif", "items", "EIF"),
        ("server/pub/dtn001.enf", "npcs", "ENF"),
        ("server/pub/dsl001.esf", "spells", "ESF"),
        ("server/pub/dat001.ecf", "classes", "ECF"),
        ("server/pub/dts001.esf", "shops", "ESF shop"),
        ("server/pub/dsm001.emf", "skill_masters", "EMF"),
        ("server/pub/dtd001.edf", "drops", "EDF"),
        ("server/pub/din001.eid", "inns", "EID"),
        ("server/pub/ttd001.etf", "talk", "ETF"),
        ("client/pub/dat001.eif", "items", "EIF client"),
        ("client/pub/dtn001.enf", "npcs", "ENF client"),
        ("client/pub/dsl001.esf", "spells", "ESF client"),
        ("client/pub/dat001.ecf", "classes", "ECF client"),
    ];
    let mut checked = 0usize;
    println!("| File | Table | Preset | Records | Bytes | Byte-identical |");
    println!("|---|---|---|---:|---:|---|");
    for preset in ["0.0.28", "0.3.x"] {
        for (relative, table, label) in files {
            let Some(bytes) = read_file(relative) else {
                continue;
            };
            let schema = load_schema(preset, table);
            let (header, records) = decode(&schema, "vanilla", &bytes)
                .unwrap_or_else(|error| panic!("{relative} ({preset}): {error}"));
            let encoded = encode(&schema, "vanilla", &header, &records)
                .unwrap_or_else(|error| panic!("{relative} ({preset}) encode: {error}"));
            let identical = encoded == bytes;
            println!(
                "| {relative} | {table} ({label}) | {preset} | {} | {} | {} |",
                records.len(),
                bytes.len(),
                if identical { "yes" } else { "NO" }
            );
            assert!(
                identical,
                "{relative} with preset {preset} is not byte-identical"
            );
            checked += 1;
        }
    }
    if checked == 0 {
        eprintln!("skipping: test data is missing");
        return;
    }
    assert_eq!(checked, 26, "both presets should check 13 files");
}

#[test]
fn deep_layouts_round_trip_hand_built_records() {
    // Shops.
    let schema = load_schema("0.3.x", "shops");
    let mut shop = full_record(&schema);
    shop.insert("behavior_id".into(), Value::Int(7));
    shop.insert("name".into(), Value::Str("General Store".into()));
    shop.insert("min_level".into(), Value::Int(2));
    shop.insert("max_level".into(), Value::Int(90));
    shop.insert("class_requirement".into(), Value::Int(1));
    let mut trade = make_list_struct(&schema, "trades");
    trade.insert("item_id".into(), Value::Int(10));
    trade.insert("buy_price".into(), Value::Int(100));
    trade.insert("sell_price".into(), Value::Int(50));
    trade.insert("max_amount".into(), Value::Int(5));
    shop.insert("trades".into(), Value::List(vec![Value::Struct(trade)]));
    let mut craft = make_list_struct(&schema, "crafts");
    craft.insert("item_id".into(), Value::Int(20));
    let mut ingredients = Vec::new();
    for (item_id, amount) in [(30, 1), (0, 0), (0, 0), (0, 0)] {
        let mut ingredient = make_struct(&schema, "crafts", &["ingredients"]);
        ingredient.insert("item_id".into(), Value::Int(item_id));
        ingredient.insert("amount".into(), Value::Int(amount));
        ingredients.push(Value::Struct(ingredient));
    }
    craft.insert("ingredients".into(), Value::List(ingredients));
    shop.insert("crafts".into(), Value::List(vec![Value::Struct(craft)]));
    deep_roundtrip(&schema, "shops", shop, 1);

    // Skill masters.
    let schema = load_schema("0.3.x", "skill_masters");
    let mut master = full_record(&schema);
    master.insert("behavior_id".into(), Value::Int(3));
    master.insert("name".into(), Value::Str("Trainer".into()));
    master.insert("min_level".into(), Value::Int(1));
    master.insert("max_level".into(), Value::Int(99));
    let mut skill = make_list_struct(&schema, "skills");
    skill.insert("skill_id".into(), Value::Int(5));
    skill.insert("level_requirement".into(), Value::Int(12));
    skill.insert("class_requirement".into(), Value::Int(2));
    skill.insert("price".into(), Value::Int(1000));
    skill.insert(
        "skill_requirements".into(),
        Value::List(vec![
            Value::Int(1),
            Value::Int(2),
            Value::Int(0),
            Value::Int(0),
        ]),
    );
    skill.insert("str_requirement".into(), Value::Int(10));
    skill.insert("int_requirement".into(), Value::Int(11));
    skill.insert("wis_requirement".into(), Value::Int(12));
    skill.insert("agi_requirement".into(), Value::Int(13));
    skill.insert("con_requirement".into(), Value::Int(14));
    skill.insert("cha_requirement".into(), Value::Int(15));
    master.insert("skills".into(), Value::List(vec![Value::Struct(skill)]));
    deep_roundtrip(&schema, "skill_masters", master, 1);

    // Drops, including the 1/10000 <-> 1/64000 rate scale.
    let schema = load_schema("0.3.x", "drops");
    let mut drop_group = full_record(&schema);
    drop_group.insert("npc_id".into(), Value::Int(7));
    let mut drop = make_list_struct(&schema, "drops");
    drop.insert("item_id".into(), Value::Int(10));
    drop.insert("min_amount".into(), Value::Int(5));
    drop.insert("max_amount".into(), Value::Int(10));
    drop.insert("rate".into(), Value::Int(6400));
    drop_group.insert("drops".into(), Value::List(vec![Value::Struct(drop)]));
    deep_roundtrip(&schema, "drops", drop_group, 1);

    // Inns (a single question pair).
    let schema = load_schema("0.3.x", "inns");
    let mut inn = full_record(&schema);
    inn.insert("behavior_id".into(), Value::Int(7));
    inn.insert("name".into(), Value::Str("Inn".into()));
    inn.insert("sleep_cost".into(), Value::Int(300));
    inn.insert("spawn_map".into(), Value::Int(2));
    inn.insert("spawn_x".into(), Value::Int(7));
    inn.insert("spawn_y".into(), Value::Int(8));
    inn.insert("sleep_map".into(), Value::Int(1));
    inn.insert("sleep_x".into(), Value::Int(5));
    inn.insert("sleep_y".into(), Value::Int(6));
    inn.insert("alternate_spawn_level".into(), Value::Int(10));
    inn.insert("alternate_spawn_map".into(), Value::Int(3));
    inn.insert("alternate_spawn_x".into(), Value::Int(9));
    inn.insert("alternate_spawn_y".into(), Value::Int(10));
    let mut question = make_list_struct(&schema, "questions");
    question.insert("question".into(), Value::Str("Q?".into()));
    question.insert("answer".into(), Value::Str("A!".into()));
    inn.insert(
        "questions".into(),
        Value::List(vec![Value::Struct(question)]),
    );
    deep_roundtrip(&schema, "inns", inn, 1);

    // Talk (including the deep-only reserved byte).
    let schema = load_schema("0.3.x", "talk");
    let mut talk = full_record(&schema);
    talk.insert("npc_id".into(), Value::Int(3));
    talk.insert("reserved_talk_byte".into(), Value::Int(2));
    talk.insert("rate".into(), Value::Int(50));
    let mut message = make_list_struct(&schema, "messages");
    message.insert("message".into(), Value::Str("hi".into()));
    talk.insert("messages".into(), Value::List(vec![Value::Struct(message)]));
    deep_roundtrip(&schema, "talk", talk, 1);
}

fn deep_roundtrip(schema: &Schema, table: &str, record: Record, record_count: usize) {
    let header = Header {
        magic: schema.layout("deep").and_then(|l| l.header.magic.clone()),
        checksums: vec![11, 22],
        record_count: Some(record_count as i64),
        version: Some(1),
    };
    let records = vec![record];
    let bytes = encode(schema, "deep", &header, &records)
        .unwrap_or_else(|error| panic!("deep encode {table}: {error}"));
    let (decoded_header, decoded) = decode(schema, "deep", &bytes)
        .unwrap_or_else(|error| panic!("deep decode {table}: {error}"));
    assert_eq!(decoded_header.checksums, vec![11, 22]);
    assert_eq!(decoded_header.version, Some(1));
    assert_eq!(decoded, records, "deep record differs for {table}");
    let reencoded = encode(schema, "deep", &decoded_header, &decoded).expect("deep re-encode");
    assert_eq!(bytes, reencoded, "deep bytes differ for {table}");
}

#[test]
fn skill_master_int_wis_fields_map_to_each_runtime_offsets() {
    // Original server and 0.3.29K client wire order after STR:
    // offset +18 holds the WIS check and offset +20 holds the INT check
    // (Learnvalues.cpp:66-68, Packets.cpp:5570-5572, Packetproces.cpp:4368-4376).
    let vanilla = Builder::new()
        .magic("EMF")
        .short(3)
        .string("Trainer")
        .char(1)
        .char(99)
        .char(0)
        .short(1)
        .short(5)
        .char(12)
        .char(2)
        .int(1000)
        .short(1)
        .short(2)
        .short(0)
        .short(0)
        .short(10) // str_requirement at +16
        .short(11) // +18: runtime WIS requirement
        .short(12) // +20: runtime INT requirement
        .short(13)
        .short(14)
        .short(15)
        .finish();
    let schema = load_schema("0.3.x", "skill_masters");
    let (header, records) =
        decode(&schema, "vanilla", &vanilla).expect("decode vanilla skill master");
    let Value::List(skills) = &records[0]["skills"] else {
        panic!("skills");
    };
    let Value::Struct(skill) = &skills[0] else {
        panic!("skill");
    };
    assert_eq!(skill["str_requirement"], Value::Int(10));
    assert_eq!(skill["wis_requirement"], Value::Int(11));
    assert_eq!(skill["int_requirement"], Value::Int(12));
    assert_eq!(skill["agi_requirement"], Value::Int(13));
    assert_eq!(
        encode(&schema, "vanilla", &header, &records).unwrap(),
        vanilla
    );

    // Deep/reoserv checks INT against +18 and WIS against +20, so its layout
    // binds int_requirement first even though the canonical field order is
    // int, wis.
    let deep = Builder::new()
        .magic("ETF")
        .header(0, 0, 1, 1)
        .short(3)
        .string("Trainer")
        .short(1)
        .short(99)
        .char(0)
        .short(1)
        .short(5)
        .short(12)
        .char(2)
        .three(1000)
        .short(1)
        .short(2)
        .short(0)
        .short(0)
        .short(10) // str_requirement
        .short(11) // +18: Deep INT requirement
        .short(12) // +20: Deep WIS requirement
        .short(13)
        .short(14)
        .short(15)
        .finish();
    let (header, records) = decode(&schema, "deep", &deep).expect("decode deep skill master");
    let Value::List(skills) = &records[0]["skills"] else {
        panic!("skills");
    };
    let Value::Struct(skill) = &skills[0] else {
        panic!("skill");
    };
    assert_eq!(skill["int_requirement"], Value::Int(11));
    assert_eq!(skill["wis_requirement"], Value::Int(12));
    assert_eq!(encode(&schema, "deep", &header, &records).unwrap(), deep);
}

struct Builder {
    writer: EoWriter,
}

impl Builder {
    fn new() -> Self {
        Self {
            writer: EoWriter::new(),
        }
    }

    fn magic(mut self, magic: &str) -> Self {
        self.writer.add_bytes(magic.as_bytes());
        self
    }

    fn header(self, checksum_1: i32, checksum_2: i32, count: i32, version: i32) -> Self {
        self.short(checksum_1)
            .short(checksum_2)
            .short(count)
            .char(version)
    }

    fn char(mut self, value: i32) -> Self {
        self.writer.add_char(value).expect("char");
        self
    }

    fn int(mut self, value: i32) -> Self {
        self.writer.add_int(value).expect("int");
        self
    }

    fn short(mut self, value: i32) -> Self {
        self.writer.add_short(value).expect("short");
        self
    }

    fn three(mut self, value: i32) -> Self {
        self.writer.add_three(value).expect("three");
        self
    }

    fn string(mut self, value: &str) -> Self {
        self.writer.add_char(value.len() as i32).expect("char");
        self.writer.add_bytes(value.as_bytes());
        self
    }

    fn finish(self) -> Vec<u8> {
        self.writer.to_byte_array().to_vec()
    }
}

#[test]
fn deep_hand_assembled_bytes_decode_like_reoserv() {
    // Shops, reoserv src/utils/load_shop_file.rs:81-152.
    let bytes = Builder::new()
        .magic("ESF")
        .header(0, 0, 1, 1)
        .short(7)
        .string("Test")
        .short(2)
        .short(90)
        .char(1)
        .short(1)
        .char(1)
        .short(10)
        .three(100)
        .three(50)
        .char(5)
        .short(20)
        .short(30)
        .char(1)
        .short(0)
        .char(0)
        .short(0)
        .char(0)
        .short(0)
        .char(0)
        .finish();
    let schema = load_schema("0.3.x", "shops");
    let (header, records) = decode(&schema, "deep", &bytes).expect("deep shops decode");
    assert_eq!(header.record_count, Some(1));
    let shop = &records[0];
    assert_eq!(shop["behavior_id"], Value::Int(7));
    assert_eq!(shop["name"], Value::Str("Test".into()));
    assert_eq!(shop["min_level"], Value::Int(2));
    assert_eq!(shop["max_level"], Value::Int(90));
    assert_eq!(shop["class_requirement"], Value::Int(1));
    let Value::List(trades) = &shop["trades"] else {
        panic!("trades");
    };
    assert_eq!(trades.len(), 1);
    let Value::Struct(trade) = &trades[0] else {
        panic!("trade");
    };
    assert_eq!(trade["item_id"], Value::Int(10));
    assert_eq!(trade["buy_price"], Value::Int(100));
    assert_eq!(trade["sell_price"], Value::Int(50));
    assert_eq!(trade["max_amount"], Value::Int(5));
    let Value::List(crafts) = &shop["crafts"] else {
        panic!("crafts");
    };
    let Value::Struct(craft) = &crafts[0] else {
        panic!("craft");
    };
    assert_eq!(craft["item_id"], Value::Int(20));

    // Skill masters, reoserv src/utils/load_skill_master_file.rs:75-139.
    let bytes = Builder::new()
        .magic("ETF")
        .header(0, 0, 1, 1)
        .short(3)
        .string("Trainer")
        .short(1)
        .short(99)
        .char(0)
        .short(1)
        .short(5)
        .short(12)
        .char(2)
        .three(1000)
        .short(1)
        .short(2)
        .short(0)
        .short(0)
        .short(10)
        .short(11)
        .short(12)
        .short(13)
        .short(14)
        .short(15)
        .finish();
    let schema = load_schema("0.3.x", "skill_masters");
    let (_, records) = decode(&schema, "deep", &bytes).expect("deep skill masters decode");
    let master = &records[0];
    assert_eq!(master["behavior_id"], Value::Int(3));
    assert_eq!(master["name"], Value::Str("Trainer".into()));
    assert_eq!(master["min_level"], Value::Int(1));
    assert_eq!(master["max_level"], Value::Int(99));
    let Value::List(skills) = &master["skills"] else {
        panic!("skills");
    };
    let Value::Struct(skill) = &skills[0] else {
        panic!("skill");
    };
    assert_eq!(skill["skill_id"], Value::Int(5));
    assert_eq!(skill["level_requirement"], Value::Int(12));
    assert_eq!(skill["class_requirement"], Value::Int(2));
    assert_eq!(skill["price"], Value::Int(1000));
    assert_eq!(
        skill["skill_requirements"],
        Value::List(vec![
            Value::Int(1),
            Value::Int(2),
            Value::Int(0),
            Value::Int(0)
        ])
    );
    // Deep/reoserv reads offset +18 as int_requirement and checks INT against
    // it, and offset +20 as wis_requirement and checks WIS (learn_skill.rs:66-68).
    assert_eq!(skill["int_requirement"], Value::Int(11));
    assert_eq!(skill["wis_requirement"], Value::Int(12));
    assert_eq!(skill["str_requirement"], Value::Int(10));
    assert_eq!(skill["cha_requirement"], Value::Int(15));

    // Drops, reoserv src/utils/load_drop_file.rs:57-100: stored 1000 in
    // 1/10000 becomes rate 6400 in 1/64000.
    let bytes = Builder::new()
        .magic("EDF")
        .header(0, 0, 1, 1)
        .short(7)
        .short(1)
        .short(10)
        .three(5)
        .three(10)
        .short(1000)
        .finish();
    let schema = load_schema("0.3.x", "drops");
    let (_, records) = decode(&schema, "deep", &bytes).expect("deep drops decode");
    let group = &records[0];
    assert_eq!(group["npc_id"], Value::Int(7));
    let Value::List(drops) = &group["drops"] else {
        panic!("drops");
    };
    let Value::Struct(drop) = &drops[0] else {
        panic!("drop");
    };
    assert_eq!(drop["item_id"], Value::Int(10));
    assert_eq!(drop["min_amount"], Value::Int(5));
    assert_eq!(drop["max_amount"], Value::Int(10));
    assert_eq!(drop["rate"], Value::Int(6400));
    // Re-encoding the decoded record reproduces reoserv's bytes.
    let (header, decoded) = decode(&schema, "deep", &bytes).expect("decode");
    assert_eq!(
        encode(&schema, "deep", &header, &decoded).expect("encode"),
        bytes
    );

    // Inns, reoserv src/utils/load_inn_file.rs:95-157.
    let bytes = Builder::new()
        .magic("EID")
        .header(0, 0, 1, 1)
        .short(7)
        .string("Inn")
        .three(300)
        .short(1)
        .char(5)
        .char(6)
        .short(2)
        .char(7)
        .char(8)
        .short(10)
        .short(3)
        .char(9)
        .char(10)
        .char(1)
        .string("Q?")
        .string("A!")
        .finish();
    let schema = load_schema("0.3.x", "inns");
    let (_, records) = decode(&schema, "deep", &bytes).expect("deep inns decode");
    let inn = &records[0];
    assert_eq!(inn["behavior_id"], Value::Int(7));
    assert_eq!(inn["name"], Value::Str("Inn".into()));
    assert_eq!(inn["sleep_cost"], Value::Int(300));
    assert_eq!(inn["sleep_map"], Value::Int(1));
    assert_eq!(inn["sleep_x"], Value::Int(5));
    assert_eq!(inn["sleep_y"], Value::Int(6));
    assert_eq!(inn["spawn_map"], Value::Int(2));
    assert_eq!(inn["spawn_x"], Value::Int(7));
    assert_eq!(inn["spawn_y"], Value::Int(8));
    assert_eq!(inn["alternate_spawn_level"], Value::Int(10));
    assert_eq!(inn["alternate_spawn_map"], Value::Int(3));
    assert_eq!(inn["alternate_spawn_x"], Value::Int(9));
    assert_eq!(inn["alternate_spawn_y"], Value::Int(10));
    let Value::List(questions) = &inn["questions"] else {
        panic!("questions");
    };
    assert_eq!(questions.len(), 1);
    let Value::Struct(question) = &questions[0] else {
        panic!("question");
    };
    assert_eq!(question["question"], Value::Str("Q?".into()));
    assert_eq!(question["answer"], Value::Str("A!".into()));
    let (header, decoded) = decode(&schema, "deep", &bytes).expect("decode");
    assert_eq!(
        encode(&schema, "deep", &header, &decoded).expect("encode"),
        bytes
    );

    // Talk, reoserv src/utils/load_talk_file.rs:55-101: extra char before rate.
    let bytes = Builder::new()
        .magic("ETF")
        .header(0, 0, 1, 1)
        .short(3)
        .char(2)
        .char(50)
        .char(1)
        .string("hi")
        .finish();
    let schema = load_schema("0.3.x", "talk");
    let (_, records) = decode(&schema, "deep", &bytes).expect("deep talk decode");
    let talk = &records[0];
    assert_eq!(talk["npc_id"], Value::Int(3));
    assert_eq!(talk["reserved_talk_byte"], Value::Int(2));
    assert_eq!(talk["rate"], Value::Int(50));
    let Value::List(messages) = &talk["messages"] else {
        panic!("messages");
    };
    let Value::Struct(message) = &messages[0] else {
        panic!("message");
    };
    assert_eq!(message["message"], Value::Str("hi".into()));
    let (header, decoded) = decode(&schema, "deep", &bytes).expect("decode");
    assert_eq!(
        encode(&schema, "deep", &header, &decoded).expect("encode"),
        bytes
    );
}

#[test]
fn random_bytes_and_every_truncation_are_errors() {
    // Every truncation of a real pub file with a header record count is an
    // error (0..len-1); the full file is the only clean decode.
    if let Some(bytes) = read_file("server/pub/dat001.ecf") {
        let schema = load_schema("0.0.28", "classes");
        for length in 0..bytes.len() {
            let truncated = &bytes[..length];
            assert!(
                decode(&schema, "vanilla", truncated).is_err(),
                "truncation at {length} decoded cleanly"
            );
        }
    } else {
        eprintln!("skipping truncation test: test data is missing");
    }

    // Random bytes (deterministic LCG), with and without a valid pub magic
    // so the decoder goes past the magic check too.
    let schema = load_schema("0.0.28", "items");
    let mut state = 0x1234_5678_9abc_def0u64;
    let mut next = || {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (state >> 33) as u8
    };
    for iteration in 0..400 {
        let len = (next() as usize) % 192;
        let mut bytes: Vec<u8> = (0..len).map(|_| next()).collect();
        if iteration % 2 == 0 && bytes.len() >= 3 {
            // Start with EIF magic plus random bytes to fuzz record decoding.
            bytes[0] = b'E';
            bytes[1] = b'I';
            bytes[2] = b'F';
        }
        let result = decode(&schema, "vanilla", &bytes);
        if iteration % 2 == 1 {
            assert!(result.is_err(), "random bytes decoded cleanly");
        }
        // Even when a synthetic header happens to be valid, no panic and
        // re-encoding a clean decode gives the same bytes.
        if let Ok((header, records)) = result {
            let encoded = encode(&schema, "vanilla", &header, &records)
                .expect("re-encode of decoded random bytes");
            assert_eq!(encoded, bytes);
        }
    }
}

#[test]
fn item_str_requirement_round_trips_aligned() {
    let schema = load_schema("0.3.x", "items");
    let mut record = full_record(&schema);
    record.insert("class_requirement".into(), Value::Int(3));
    record.insert("str_requirement".into(), Value::Int(4660));
    record.insert("int_requirement".into(), Value::Int(21));
    record.insert("wis_requirement".into(), Value::Int(22));
    record.insert("level_requirement".into(), Value::Int(253));
    let bytes = encode(&schema, "vanilla", &Header::default(), &[record.clone()])
        .expect("encode aligned item");
    let (header, decoded) = decode(&schema, "vanilla", &bytes).expect("decode aligned item");
    assert_eq!(decoded[0]["class_requirement"], Value::Int(3));
    assert_eq!(decoded[0]["str_requirement"], Value::Int(4660));
    assert_eq!(decoded[0]["int_requirement"], Value::Int(21));
    assert_eq!(decoded[0]["wis_requirement"], Value::Int(22));
    assert_eq!(decoded[0]["level_requirement"], Value::Int(253));
    assert_eq!(
        encode(&schema, "vanilla", &header, &decoded).unwrap(),
        bytes
    );
}

#[test]
fn semantic_out_of_range_values_round_trip_byte_identically() {
    // talk.rate is 0..=100 in game but the char encoding holds 0..=252;
    // a file value outside the game range must still decode and encode.
    let schema = load_schema("0.3.x", "talk");
    let mut record = full_record(&schema);
    record.insert("npc_id".into(), Value::Int(1));
    record.insert("rate".into(), Value::Int(200));
    let header = Header::default();
    let bytes = encode(&schema, "vanilla", &header, &[record]).expect("encode out-of-range rate");
    let (decoded_header, decoded) = decode(&schema, "vanilla", &bytes).expect("decode");
    assert_eq!(decoded[0]["rate"], Value::Int(200));
    assert_eq!(
        encode(&schema, "vanilla", &decoded_header, &decoded).expect("re-encode"),
        bytes
    );

    // A value beyond the encoding capacity is still rejected.
    let mut too_wide = full_record(&schema);
    too_wide.insert("rate".into(), Value::Int(253));
    let error = encode(&schema, "vanilla", &header, &[too_wide]).expect_err("char capacity");
    assert!(error.to_string().contains("does not fit char"), "{error}");
}

#[test]
fn errors_carry_offset_record_and_field_path() {
    let schema = load_schema("0.3.x", "shops");
    let mut record = full_record(&schema);
    record.insert("min_level".into(), Value::Int(999));
    let header = Header::default();
    let error: CodecError =
        encode(&schema, "vanilla", &header, &[record]).expect_err("out of range min_level");
    assert!(error.field.starts_with("min_level"), "{error}");
    assert_eq!(error.record, Some(0));
    assert!(error.offset > 0);
    let text = error.to_string();
    assert!(text.contains("offset"), "{text}");
    assert!(text.contains("record 0"), "{text}");
    assert!(text.contains("min_level"), "{text}");

    let schema = load_schema("0.3.x", "items");
    let mut record = full_record(&schema);
    record.insert("type".into(), Value::Enum("NotAType".into()));
    let error = encode(&schema, "vanilla", &Header::default(), &[record]).expect_err("enum");
    assert_eq!(error.record, Some(0));
    assert!(error.field.starts_with("type"), "{error}");

    // Truncated real file gives offset and field path.
    if let Some(bytes) = read_file("server/pub/dat001.eif") {
        let schema = load_schema("0.0.28", "items");
        let error = decode(&schema, "vanilla", &bytes[..20]).expect_err("truncated");
        assert!(error.offset > 0);
        assert!(error.record.is_some());
        assert!(!error.field.is_empty());
    }
}

#[test]
fn detect_reports_clean_layouts() {
    if let Some(bytes) = read_file("server/pub/dat001.eif") {
        let all = presets::load_all();
        let matches = detect(&all, &bytes, "items");
        assert!(matches.contains(&("0.3.x".to_owned(), "vanilla".to_owned())));
        assert!(matches.contains(&("0.0.28".to_owned(), "vanilla".to_owned())));
        let by_name = detect(&["0.0.28", "0.3.x"], &bytes, "items");
        assert_eq!(by_name.len(), 2);
    } else {
        eprintln!("skipping detect test: test data is missing");
    }

    // Deep shop bytes are detected only by the deep layout.
    let schema = load_schema("0.3.x", "shops");
    let record = full_record(&schema);
    let deep = encode(&schema, "deep", &Header::default(), &[record]).expect("deep");
    let matches = detect(&presets::load_all(), &deep, "shops");
    assert!(matches.contains(&("0.3.x".to_owned(), "deep".to_owned())));
    assert!(matches.contains(&("0.0.28".to_owned(), "deep".to_owned())));
}

#[allow(dead_code)]
fn _assert_schema_header_type(_: SchemaHeader) {}

#[test]
fn sample_encoding_matches_codec_and_ranges_for_real_item_and_npc() {
    for (relative, table) in [
        ("server/pub/dat001.eif", "items"),
        ("server/pub/dtn001.enf", "npcs"),
    ] {
        let Some(bytes) = read_file(relative) else {
            eprintln!("skipping {relative}: test data is missing");
            continue;
        };
        let schema = load_schema("0.3.x", table);
        let (_header, records) = decode(&schema, "vanilla", &bytes)
            .unwrap_or_else(|error| panic!("{relative}: {error}"));
        let record = records.first().expect("at least one record");
        let expected = super::encode_record(&schema, "vanilla", record).expect("codec encode");
        let sample = eostudio_core::schema_edit::encode_sample(&schema, "vanilla", record)
            .expect("sample encode");
        assert_eq!(
            sample.bytes, expected,
            "{relative} sample bytes match codec"
        );

        let top_items: Vec<_> = sample
            .items
            .iter()
            .filter(|item| item.path.len() == 1)
            .collect();
        assert_eq!(
            top_items.len(),
            schema.layout("vanilla").expect("vanilla").items.len()
        );
        let mut cursor = 0usize;
        for item in &top_items {
            assert_eq!(item.range.start, cursor, "{relative} {item:?}");
            assert!(item.range.end > item.range.start, "{relative} {item:?}");
            cursor = item.range.end;
        }
        assert_eq!(
            cursor,
            sample.bytes.len(),
            "{relative} ranges cover all bytes"
        );

        let name_range = sample
            .fields
            .iter()
            .find(|range| range.path == "name")
            .expect("name range");
        let decoded_name =
            eostudio_core::text::decode_cp1252(&sample.bytes[name_range.range.clone()]);
        let Value::Str(name) = record.get("name").expect("name field") else {
            panic!("name is a string");
        };
        assert_eq!(&decoded_name, name, "{relative} name range");
        for range in &sample.fields {
            assert!(
                range.range.start < range.range.end && range.range.end <= sample.bytes.len(),
                "{relative} field range {range:?}"
            );
        }
    }
}
