use eostudio_core::keys::Key;
use eostudio_core::record::toml::{
    RecordTomlErrorKind, RecordTomlWarningKind, record_from_toml, record_from_toml_with_owner,
    record_from_toml_with_warnings, record_to_toml,
};
use eostudio_core::record::{Record, RefValue, Value, ids_to_refs, refs_to_ids};
use eostudio_core::schema::{DefaultValue, FieldType, Schema, presets};

fn key(name: &str) -> Key {
    Key::new(name).expect("valid test key")
}

fn default_value(value: &DefaultValue) -> Value {
    match value {
        DefaultValue::Int(value) => Value::Int(*value),
        DefaultValue::String(value) => Value::Str(value.clone()),
        DefaultValue::Bool(value) => Value::Bool(*value),
        DefaultValue::Enum(value) => Value::Enum(value.clone()),
        DefaultValue::List(values) => Value::List(values.iter().map(default_value).collect()),
        DefaultValue::Struct(fields) => {
            let mut record = Record::new();
            for (name, value) in fields {
                record.insert(name.clone(), default_value(value));
            }
            Value::Struct(record)
        }
    }
}

fn blank_record(schema: &Schema) -> Record {
    let mut record = Record::new();
    for field in &schema.fields {
        let value = if let Some(default) = &field.default {
            default_value(default)
        } else {
            default_for_type(&field.ty, schema)
        };
        let value = if field.reference.is_some() {
            match value {
                Value::Int(0) => Value::Ref(RefValue::None),
                Value::Int(id) => Value::Ref(RefValue::Dangling(id as u32)),
                other => other,
            }
        } else {
            value
        };
        record.insert(field.name.clone(), value);
    }
    record
}

fn default_for_type(ty: &FieldType, schema: &Schema) -> Value {
    match ty {
        FieldType::Int { min, max } => Value::Int(if *min <= 0 && 0 <= *max { 0 } else { *min }),
        FieldType::String { .. } => Value::Str(String::new()),
        FieldType::Bool => Value::Bool(false),
        FieldType::Enum { name } => Value::Enum(
            schema
                .enum_def(name)
                .and_then(|definition| definition.values.keys().next().cloned())
                .unwrap_or_default(),
        ),
        FieldType::List { .. } => Value::List(Vec::new()),
        FieldType::Struct(fields) => {
            let mut record = Record::new();
            for field in fields {
                record.insert(field.name.clone(), default_for_type(&field.ty, schema));
            }
            Value::Struct(record)
        }
    }
}

fn set(record: &mut Record, name: &str, value: Value) {
    record.insert(name.to_owned(), value);
}

fn item_record() -> (Schema, Record) {
    let schema = presets::load_table("0.0.28", "items").expect("items schema");
    let mut record = blank_record(&schema);
    set(&mut record, "name", Value::Str("Silver Lantern".into()));
    set(&mut record, "graphic_id", Value::Int(42));
    set(&mut record, "type", Value::Enum("General".into()));
    set(&mut record, "subtype", Value::Enum("None".into()));
    set(&mut record, "special", Value::Enum("Normal".into()));
    set(&mut record, "tp", Value::Int(5));
    set(&mut record, "max_damage", Value::Int(1));
    set(&mut record, "accuracy", Value::Int(2));
    set(&mut record, "intl", Value::Int(1));
    set(&mut record, "spec1", Value::Int(7));
    set(&mut record, "level_requirement", Value::Int(1));
    set(
        &mut record,
        "class_requirement",
        Value::Ref(RefValue::Key(key("traveler"))),
    );
    set(&mut record, "weight", Value::Int(10));
    set(&mut record, "size", Value::Enum("Size1x1".into()));
    (schema, record)
}

fn npc_case() -> (Schema, Record, Schema, Record, Schema, Record) {
    let npc_schema = presets::load_table("0.0.28", "npcs").expect("npcs schema");
    let mut npc = blank_record(&npc_schema);
    set(&mut npc, "name", Value::Str("Harbor Guide".into()));
    set(&mut npc, "graphic_id", Value::Int(12));
    set(&mut npc, "race", Value::Int(1));
    set(&mut npc, "type", Value::Enum("Shop".into()));
    set(
        &mut npc,
        "behavior_id",
        Value::Ref(RefValue::Key(key("harbor_store"))),
    );
    set(&mut npc, "hp", Value::Int(100));
    set(&mut npc, "tp", Value::Int(50));
    set(&mut npc, "element", Value::Enum("None".into()));
    set(&mut npc, "element_weakness", Value::Enum("None".into()));
    set(&mut npc, "level", Value::Int(1));

    let drops_schema = presets::load_table("0.0.28", "drops").expect("drops schema");
    let mut drops = blank_record(&drops_schema);
    set(
        &mut drops,
        "npc_id",
        Value::Ref(RefValue::Key(key("harbor_guide"))),
    );
    let mut drop_records = Vec::new();
    for (item, min, max, rate) in [
        ("silver_lantern", 1_i64, 2_i64, 3200_i64),
        ("iron_compass", 1, 1, 1600),
    ] {
        let mut drop = Record::new();
        drop.insert("item_id".into(), Value::Ref(RefValue::Key(key(item))));
        drop.insert("min_amount".into(), Value::Int(min));
        drop.insert("max_amount".into(), Value::Int(max));
        drop.insert("rate".into(), Value::Int(rate));
        drop_records.push(Value::Struct(drop));
    }
    set(&mut drops, "drops", Value::List(drop_records));

    let talk_schema = presets::load_table("0.0.28", "talk").expect("talk schema");
    let mut talk = blank_record(&talk_schema);
    set(
        &mut talk,
        "npc_id",
        Value::Ref(RefValue::Key(key("harbor_guide"))),
    );
    set(&mut talk, "rate", Value::Int(50));
    let mut messages = Vec::new();
    for line in ["Welcome to the harbor!", "Boats leave at dawn."] {
        let mut message = Record::new();
        message.insert("message".into(), Value::Str(line.into()));
        messages.push(Value::Struct(message));
    }
    set(&mut talk, "messages", Value::List(messages));

    (npc_schema, npc, drops_schema, drops, talk_schema, talk)
}

fn shop_record() -> (Schema, Record) {
    let schema = presets::load_table("0.0.28", "shops").expect("shops schema");
    let mut record = blank_record(&schema);
    set(&mut record, "behavior_id", Value::Int(7));
    set(&mut record, "name", Value::Str("Harbor Store".into()));
    set(&mut record, "min_level", Value::Int(1));
    set(&mut record, "max_level", Value::Int(50));
    set(&mut record, "class_requirement", Value::Ref(RefValue::None));

    let mut trades = Vec::new();
    for (item, buy, sell, max) in [
        ("silver_lantern", 120_i64, 60_i64, 5_i64),
        ("iron_compass", 250, 125, 1),
    ] {
        let mut trade = Record::new();
        trade.insert("item_id".into(), Value::Ref(RefValue::Key(key(item))));
        trade.insert("buy_price".into(), Value::Int(buy));
        trade.insert("sell_price".into(), Value::Int(sell));
        trade.insert("max_amount".into(), Value::Int(max));
        trades.push(Value::Struct(trade));
    }
    set(&mut record, "trades", Value::List(trades));

    let mut craft = Record::new();
    craft.insert(
        "item_id".into(),
        Value::Ref(RefValue::Key(key("silk_rope"))),
    );
    let mut ingredients = Vec::new();
    for (item, amount) in [
        (Some("thread"), 2_i64),
        (Some("wax"), 1),
        (None, 0),
        (None, 0),
    ] {
        let mut ingredient = Record::new();
        ingredient.insert(
            "item_id".into(),
            match item {
                Some(item) => Value::Ref(RefValue::Key(key(item))),
                None => Value::Ref(RefValue::None),
            },
        );
        ingredient.insert("amount".into(), Value::Int(amount));
        ingredients.push(Value::Struct(ingredient));
    }
    craft.insert("ingredients".into(), Value::List(ingredients));
    set(
        &mut record,
        "crafts",
        Value::List(vec![Value::Struct(craft)]),
    );

    (schema, record)
}

#[test]
fn golden_item_record() {
    let (schema, record) = item_record();
    let golden = include_str!("golden/item.toml");
    let text = record_to_toml(&schema, &record, &[]);
    assert_eq!(text, golden);
    toml::from_str::<toml::Value>(&text).expect("golden item is valid TOML");
    let (loaded, attached) = record_from_toml(&schema, golden, &[]).expect("load item");
    assert!(attached.is_empty());
    assert_eq!(loaded, record);
    assert_eq!(record_to_toml(&schema, &loaded, &[]), golden);
}

#[test]
fn golden_npc_record_with_drops_and_talk() {
    let (npc_schema, npc, drops_schema, drops, talk_schema, talk) = npc_case();
    let golden = include_str!("golden/npc.toml");
    let text = record_to_toml(
        &npc_schema,
        &npc,
        &[
            (&drops_schema, std::slice::from_ref(&drops)),
            (&talk_schema, std::slice::from_ref(&talk)),
        ],
    );
    assert_eq!(text, golden);
    toml::from_str::<toml::Value>(&text).expect("golden npc is valid TOML");
    // Attached sections omit the owner field; loading fills it from the key.
    assert!(!golden.contains("npc_id"));
    let (loaded, attached) = record_from_toml_with_owner(
        &npc_schema,
        &key("harbor_guide"),
        golden,
        &[&drops_schema, &talk_schema],
    )
    .expect("load npc");
    assert_eq!(loaded, npc);
    assert_eq!(
        attached,
        vec![
            ("drops".to_owned(), vec![drops.clone()]),
            ("talk".to_owned(), vec![talk.clone()]),
        ]
    );
    let text_again = record_to_toml(
        &npc_schema,
        &loaded,
        &[
            (&drops_schema, std::slice::from_ref(&attached[0].1[0])),
            (&talk_schema, std::slice::from_ref(&attached[1].1[0])),
        ],
    );
    assert_eq!(text_again, golden);
    // Sections are omitted when there is no attached record.
    let without = record_to_toml(
        &npc_schema,
        &npc,
        &[(&drops_schema, &[]), (&talk_schema, &[])],
    );
    assert!(!without.contains("[drops]"));
    assert!(!without.contains("[talk]"));
    // The standalone drops/talk form keeps its owner field.
    let standalone_drops = record_to_toml(&drops_schema, &drops, &[]);
    assert!(standalone_drops.contains("npc_id = \"harbor_guide\"\n"));
}

#[test]
fn golden_shop_record() {
    let (schema, record) = shop_record();
    let golden = include_str!("golden/shop.toml");
    let text = record_to_toml(&schema, &record, &[]);
    assert_eq!(text, golden);
    toml::from_str::<toml::Value>(&text).expect("golden shop is valid TOML");
    let (loaded, attached) = record_from_toml(&schema, golden, &[]).expect("load shop");
    assert!(attached.is_empty());
    assert!(
        !golden.contains("behavior_id"),
        "own-id field is not stored"
    );
    let mut expected = record.clone();
    expected.insert("behavior_id".into(), Value::Int(0));
    assert_eq!(loaded, expected);
    assert_eq!(record_to_toml(&schema, &loaded, &[]), golden);
    assert!(golden.contains("class_requirement = \"\""));
}

#[test]
fn strings_round_trip_every_rust_character() {
    let (schema, mut record) = item_record();
    let tricky = "quote \" slash \\ bell \u{0008} tab \t newline \n form \u{000C} cr \r \
                  del \u{007F} cp1252 \u{0081}\u{008D}\u{008F}\u{0090}\u{009D} \
                  café ß €";
    set(&mut record, "name", Value::Str(tricky.into()));
    let text = record_to_toml(&schema, &record, &[]);
    toml::from_str::<toml::Value>(&text).expect("tricky string is valid TOML");
    let (loaded, _) = record_from_toml(&schema, &text, &[]).expect("load tricky string");
    assert_eq!(loaded["name"], Value::Str(tricky.into()));
    assert_eq!(record_to_toml(&schema, &loaded, &[]), text);
}

#[test]
fn unknown_enum_values_render_as_integers() {
    let (schema, mut record) = item_record();
    set(&mut record, "type", Value::Int(55));
    let text = record_to_toml(&schema, &record, &[]);
    assert!(text.contains("\ntype = 55\n"), "{text}");
    let (loaded, _) = record_from_toml(&schema, &text, &[]).expect("load integer enum");
    assert_eq!(loaded["type"], Value::Int(55));
    assert_eq!(record_to_toml(&schema, &loaded, &[]), text);
}

#[test]
fn refs_render_as_empty_string_key_or_dangling_integer() {
    let (schema, mut record) = item_record();
    set(&mut record, "class_requirement", Value::Ref(RefValue::None));
    assert!(record_to_toml(&schema, &record, &[]).contains("class_requirement = \"\"\n"));
    set(
        &mut record,
        "class_requirement",
        Value::Ref(RefValue::Key(key("traveler"))),
    );
    assert!(record_to_toml(&schema, &record, &[]).contains("class_requirement = \"traveler\"\n"));
    set(
        &mut record,
        "class_requirement",
        Value::Ref(RefValue::Dangling(1234)),
    );
    let text = record_to_toml(&schema, &record, &[]);
    assert!(text.contains("class_requirement = 1234\n"));
    let (loaded, _) = record_from_toml(&schema, &text, &[]).expect("load dangling");
    assert_eq!(
        loaded["class_requirement"],
        Value::Ref(RefValue::Dangling(1234))
    );
}

#[test]
fn missing_fields_use_defaults_and_return_warnings() {
    let (schema, _record) = item_record();
    let text = "name = \"Only a name\"\n";
    let (loaded, attached, warnings) =
        record_from_toml_with_warnings(&schema, text, &[]).expect("load partial record");
    assert!(attached.is_empty());
    assert_eq!(loaded["name"], Value::Str("Only a name".into()));
    assert_eq!(loaded.len(), schema.fields.len());
    assert_eq!(warnings.len(), schema.fields.len() - 1);
    assert!(warnings.iter().any(|warning| {
        warning.path == "hp"
            && matches!(
                warning.kind,
                RecordTomlWarningKind::MissingField { ref field } if field == "hp"
            )
    }));
    let (loaded2, _) = record_from_toml(&schema, text, &[]).expect("load partial record");
    assert_eq!(loaded, loaded2);
}

#[test]
fn load_validation_reports_line_column_path_and_kind() {
    let (schema, record) = item_record();
    let golden = record_to_toml(&schema, &record, &[]);

    let unknown = format!("{golden}bogus = 1\n");
    let error = record_from_toml(&schema, &unknown, &[]).expect_err("unknown field");
    assert_eq!(error.path, "bogus");
    assert!(matches!(
        error.kind,
        RecordTomlErrorKind::UnknownField { .. }
    ));
    assert!(error.line.is_some() && error.column.is_some());

    let wrong = golden.replace("graphic_id = 42", "graphic_id = \"forty-two\"");
    let error = record_from_toml(&schema, &wrong, &[]).expect_err("wrong type");
    assert_eq!(error.path, "graphic_id");
    assert!(matches!(error.kind, RecordTomlErrorKind::WrongType { .. }));
    assert!(error.line.is_some() && error.column.is_some());

    let bounds = golden.replace("graphic_id = 42", "graphic_id = 99999");
    let error = record_from_toml(&schema, &bounds, &[]).expect_err("out of bounds");
    assert_eq!(error.path, "graphic_id");
    assert!(matches!(error.kind, RecordTomlErrorKind::OutOfRange { .. }));

    // Values outside the game range but inside the encoding capacity load,
    // and validation reports them as warnings instead of load errors.
    let range = golden.replace("level_requirement = 1", "level_requirement = 300");
    let (loaded, _) = record_from_toml(&schema, &range, &[]).expect("game range value loads");
    assert_eq!(loaded["level_requirement"], Value::Int(300));
    let range = golden.replace("element_damage = 0", "element_damage = 150");
    let (loaded, _) = record_from_toml(&schema, &range, &[]).expect("game range value loads");
    assert_eq!(loaded["element_damage"], Value::Int(150));

    let enum_name = golden.replace("type = \"General\"", "type = \"Nonsense\"");
    let error = record_from_toml(&schema, &enum_name, &[]).expect_err("unknown enum");
    assert_eq!(error.path, "type");
    assert!(matches!(
        error.kind,
        RecordTomlErrorKind::UnknownEnumName { .. }
    ));

    let (shop_schema, shop) = shop_record();
    let shop_text = record_to_toml(&shop_schema, &shop, &[]);
    let nested = shop_text.replacen("item_id = \"silver_lantern\"", "item_id = true", 1);
    let error = record_from_toml(&shop_schema, &nested, &[]).expect_err("nested wrong type");
    assert_eq!(error.path, "trades[0].item_id");
    assert!(matches!(error.kind, RecordTomlErrorKind::WrongType { .. }));
}

#[test]
fn nested_and_attached_values_use_storage_capacity_for_load_bounds() {
    let (npc_schema, npc, drops_schema, drops, talk_schema, talk) = npc_case();
    let npc_key = key("harbor_guide");
    let mut drops = drops.clone();
    if let Some(Value::List(rows)) = drops.get_mut("drops")
        && let Some(Value::Struct(row)) = rows.first_mut()
    {
        row.insert("rate".into(), Value::Int(64_005));
    }
    let mut talk = talk.clone();
    talk.insert("rate".into(), Value::Int(150));
    let text = record_to_toml(
        &npc_schema,
        &npc,
        &[
            (&drops_schema, std::slice::from_ref(&drops)),
            (&talk_schema, std::slice::from_ref(&talk)),
        ],
    );
    let (_loaded, attached) =
        record_from_toml_with_owner(&npc_schema, &npc_key, &text, &[&drops_schema, &talk_schema])
            .expect("out-of-game-range attached values load");
    let drop_rate = match &attached[0].1[0]["drops"] {
        Value::List(rows) => match rows.first() {
            Some(Value::Struct(row)) => row["rate"].clone(),
            _ => panic!("drop row"),
        },
        _ => panic!("drops list"),
    };
    assert_eq!(drop_rate, Value::Int(64_005));
    assert_eq!(attached[1].1[0]["rate"], Value::Int(150));

    // Beyond the short capacity (64008) is still a load error.
    let mut bad_drops = drops.clone();
    if let Some(Value::List(rows)) = bad_drops.get_mut("drops")
        && let Some(Value::Struct(row)) = rows.first_mut()
    {
        row.insert("rate".into(), Value::Int(64_009));
    }
    let bad = record_to_toml(
        &npc_schema,
        &npc,
        &[
            (&drops_schema, std::slice::from_ref(&bad_drops)),
            (&talk_schema, &[]),
        ],
    );
    let error =
        record_from_toml_with_owner(&npc_schema, &npc_key, &bad, &[&drops_schema, &talk_schema])
            .expect_err("beyond encoding capacity");
    assert!(error.to_string().contains("64009"), "{error}");
}

#[test]
fn ref_conversion_handles_nested_and_polymorphic_fields() {
    let (shop_schema, shop) = shop_record();
    let mut to_id: std::collections::HashMap<(String, String), u32> =
        std::collections::HashMap::new();
    for (table, key, id) in [
        ("items", "silver_lantern", 4_u32),
        ("items", "iron_compass", 9),
        ("items", "silk_rope", 15),
        ("items", "thread", 21),
        ("items", "wax", 22),
    ] {
        to_id.insert((table.to_owned(), key.to_owned()), id);
    }
    let lookup_to_id = |table: &str, key: &Key| -> Option<u32> {
        to_id
            .get(&(table.to_owned(), key.as_str().to_owned()))
            .copied()
    };
    let ids = refs_to_ids(&shop, &shop_schema, &lookup_to_id).expect("refs to ids");
    assert_eq!(ids["class_requirement"], Value::Int(0));
    let Value::List(trades) = &ids["trades"] else {
        panic!("trades");
    };
    let Value::Struct(trade) = &trades[1] else {
        panic!("trade");
    };
    assert_eq!(trade["item_id"], Value::Int(9));
    let lookup_to_key = |table: &str, id: u32| -> Option<Key> {
        to_id
            .iter()
            .find_map(|((candidate_table, key), candidate_id)| {
                (*candidate_table == table && *candidate_id == id)
                    .then(|| Key::new(key.clone()).ok())?
            })
    };
    let refs = ids_to_refs(&ids, &shop_schema, &lookup_to_key);
    assert_eq!(refs, shop);

    // Unknown key error names the nested field path.
    let mut broken = shop.clone();
    let Value::List(trades) = broken.get_mut("trades").expect("trades") else {
        panic!("trades");
    };
    let Value::Struct(trade) = &mut trades[1] else {
        panic!("trade");
    };
    trade.insert(
        "item_id".into(),
        Value::Ref(RefValue::Key(key("missing_item"))),
    );
    let error = refs_to_ids(&broken, &shop_schema, &lookup_to_id).expect_err("unknown key");
    assert_eq!(
        error.to_string(),
        "field `trades[1].item_id`: unknown key `missing_item` in table `items`"
    );

    // Polymorphic NPC behaviour: mapped discriminant becomes a ref, unmapped stays Int.
    let npc_schema = presets::load_table("0.0.28", "npcs").expect("npcs schema");
    let mut npc = blank_record(&npc_schema);
    set(&mut npc, "type", Value::Enum("Shop".into()));
    set(&mut npc, "behavior_id", Value::Int(7));
    let resolved = ids_to_refs(&npc, &npc_schema, &|table, id| {
        (table == "shops" && id == 7).then(|| key("harbor_store"))
    });
    assert_eq!(
        resolved["behavior_id"],
        Value::Ref(RefValue::Key(key("harbor_store")))
    );
    set(&mut npc, "type", Value::Enum("Friendly".into()));
    let kept = ids_to_refs(&npc, &npc_schema, &|_, _| None);
    assert_eq!(kept["behavior_id"], Value::Int(7));
    let back = refs_to_ids(&kept, &npc_schema, &|_, _| None).expect("int stays int");
    assert_eq!(back["behavior_id"], Value::Int(7));
}
