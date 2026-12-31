//! Deep import/export/round-trip tests (M9 task B).

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use eostudio_core::keys::Key;
use eostudio_core::project::{NativeFs, Project};
use eostudio_core::record::{Record, RefValue, Value, default_record};
use eostudio_core::schema::Role;
use eostudio_formats::codec::{Header, encode};
use eostudio_formats::deep::{self, DeepError, DeepFile};
use eostudio_formats::loss::LossAction;

static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |duration| duration.as_nanos());
        let counter = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "eostudio-deep-{label}-{}-{nanos}-{counter}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn insert(project: &mut Project, table: &str, key: &str, id: u32, record: Record) {
    let key = Key::new(key).expect("valid key");
    project.insert_record(table, key.clone(), record);
    project
        .lock
        .insert_if_missing(table, key, id)
        .expect("insert lock");
}

fn make_named(project: &Project, table: &str, name: &str) -> Record {
    let schema = project.schema(table).expect("schema");
    let mut record = default_record(schema);
    record.insert("name".into(), Value::Str(name.to_owned()));
    record
}

fn file_map(files: &[DeepFile]) -> BTreeMap<String, Vec<u8>> {
    files
        .iter()
        .map(|file| (file.path.clone(), file.bytes.clone()))
        .collect()
}

fn sample_project() -> Project {
    let mut project = Project::from_preset("0.3.x", "Deep sample").expect("project");

    // Client pub records so Deep's shared single-file pubs are exercised too.
    let potion = make_named(&project, "items", "Potion");
    insert(&mut project, "items", "potion", 1, potion);
    let rat = make_named(&project, "npcs", "Rat");
    insert(&mut project, "npcs", "rat", 1, rat);

    // Two shops with ids out of ascending order in the source file below.
    for (key, id, name) in [
        ("beta_shop", 5, "Beta Shop"),
        ("alpha_shop", 2, "Alpha Shop"),
    ] {
        let schema = project.schema("shops").expect("shops schema").clone();
        let mut shop = default_record(&schema);
        shop.insert("name".into(), Value::Str(name.into()));
        shop.insert("min_level".into(), Value::Int(3));
        shop.insert("max_level".into(), Value::Int(80));
        let mut trade = Record::new();
        trade.insert(
            "item_id".into(),
            Value::Ref(RefValue::Key(Key::new("potion").unwrap())),
        );
        trade.insert("buy_price".into(), Value::Int(100));
        trade.insert("sell_price".into(), Value::Int(50));
        trade.insert("max_amount".into(), Value::Int(100));
        shop.insert("trades".into(), Value::List(vec![Value::Struct(trade)]));
        insert(&mut project, "shops", key, id, shop);
    }

    let schema = project
        .schema("skill_masters")
        .expect("skill_masters schema")
        .clone();
    let mut master = default_record(&schema);
    master.insert("name".into(), Value::Str("Trainer".into()));
    master.insert("min_level".into(), Value::Int(1));
    master.insert("max_level".into(), Value::Int(252));
    let mut skill = Record::new();
    skill.insert("skill_id".into(), Value::Ref(RefValue::Dangling(3)));
    skill.insert("level_requirement".into(), Value::Int(10));
    skill.insert("class_requirement".into(), Value::Int(0));
    skill.insert("price".into(), Value::Int(500));
    skill.insert(
        "skill_requirements".into(),
        Value::List(vec![Value::Int(0); 4]),
    );
    master.insert("skills".into(), Value::List(vec![Value::Struct(skill)]));
    insert(&mut project, "skill_masters", "trainer", 1, master);

    let schema = project.schema("drops").expect("drops schema").clone();
    let mut drops = default_record(&schema);
    drops.insert(
        "npc_id".into(),
        Value::Ref(RefValue::Key(Key::new("rat").unwrap())),
    );
    let mut row = Record::new();
    row.insert(
        "item_id".into(),
        Value::Ref(RefValue::Key(Key::new("potion").unwrap())),
    );
    row.insert("min_amount".into(), Value::Int(1));
    row.insert("max_amount".into(), Value::Int(2));
    // 12346 is not representable in Deep's 1/10000 units; Deep reads 12345.
    row.insert("rate".into(), Value::Int(12_346));
    drops.insert("drops".into(), Value::List(vec![Value::Struct(row)]));
    project.set_attached("drops", &Key::new("rat").unwrap(), vec![drops]);

    let schema = project.schema("inns").expect("inns schema").clone();
    let mut inn = default_record(&schema);
    inn.insert("name".into(), Value::Str("Wanderer".into()));
    inn.insert("sleep_cost".into(), Value::Int(300));
    inn.insert("spawn_map".into(), Value::Int(1));
    inn.insert("spawn_x".into(), Value::Int(10));
    inn.insert("spawn_y".into(), Value::Int(20));
    inn.insert("alternate_spawn_level".into(), Value::Int(30));
    let mut question = Record::new();
    question.insert("question".into(), Value::Str("Who?".into()));
    question.insert("answer".into(), Value::Str("Me".into()));
    inn.insert(
        "questions".into(),
        Value::List(vec![Value::Struct(question)]),
    );
    insert(&mut project, "inns", "wanderer", 1, inn);

    let schema = project.schema("talk").expect("talk schema").clone();
    let mut talk = default_record(&schema);
    talk.insert(
        "npc_id".into(),
        Value::Ref(RefValue::Key(Key::new("rat").unwrap())),
    );
    talk.insert("reserved_talk_byte".into(), Value::Int(7));
    talk.insert("rate".into(), Value::Int(50));
    let mut message = Record::new();
    message.insert("message".into(), Value::Str("Beh".into()));
    talk.insert("messages".into(), Value::List(vec![Value::Struct(message)]));
    project.set_attached("talk", &Key::new("rat").unwrap(), vec![talk]);

    project
}

#[test]
fn deep_export_import_round_trips_byte_identically_through_a_saved_project() {
    let mut project = sample_project();
    let first = deep::export(&mut project).expect("export");
    let paths: Vec<&str> = first.files.iter().map(|file| file.path.as_str()).collect();
    assert!(paths.contains(&"pub/serv_shops.epf"), "{paths:?}");
    assert!(paths.contains(&"pub/serv_trainers.epf"), "{paths:?}");
    assert!(paths.contains(&"pub/serv_drops.epf"), "{paths:?}");
    assert!(paths.contains(&"pub/serv_inns.epf"), "{paths:?}");
    assert!(paths.contains(&"pub/serv_chats.epf"), "{paths:?}");
    assert!(paths.contains(&"pub/dat001.eif"), "{paths:?}");
    assert!(
        !paths.contains(&"notes.txt"),
        "unknown files are not exported: {paths:?}"
    );
    // Exporting the vanilla rate 12346 to Deep reports the rate change.
    assert!(
        first.losses.entries().iter().any(|issue| {
            issue.action == LossAction::Normalised
                && issue.table == "drops"
                && issue.old == "12346/64000"
                && issue.new == "12345/64000"
        }),
        "{}",
        first.losses.to_text()
    );

    let temp = TempDir::new("roundtrip");
    let root = temp.path.join("project");
    let root_text = root.to_string_lossy().into_owned();
    let mut second_project = Project::from_preset("0.3.x", "Deep roundtrip").expect("project2");
    let report = deep::import(&first.files, &mut second_project).expect("import");
    assert!(report.losses.is_empty(), "{}", report.losses.to_text());
    assert_eq!(report.counts["shops"], 2);
    assert_eq!(report.counts["skill_masters"], 1);
    assert_eq!(report.counts["drops"], 1);
    assert_eq!(report.counts["inns"], 1);
    assert_eq!(report.counts["talk"], 1);
    second_project
        .save(&NativeFs, &root_text)
        .expect("save project");
    let mut loaded = Project::load(&NativeFs, &root_text).expect("load project");
    let second = deep::export(&mut loaded).expect("export again");
    // Re-importing the fresh export gives the same project content.
    let mut third = Project::from_preset("0.3.x", "Deep roundtrip 2").expect("project3");
    deep::import(&second.files, &mut third).expect("reimport deep");
    assert_eq!(second_project.tables, third.tables);
    assert_eq!(second_project.attached, third.attached);
    assert_eq!(second_project.map_documents, third.map_documents);
    assert_eq!(second_project.quests, third.quests);
    assert_eq!(
        file_map(&first.files),
        file_map(&second.files),
        "Deep round trip changed bytes\n{}",
        second.losses.to_text()
    );
    assert!(
        second.losses.is_empty(),
        "unexpected second export losses:\n{}",
        second.losses.to_text()
    );
}

#[test]
fn deep_import_preserves_source_file_order_and_non_ascending_ids() {
    let schema = Project::from_preset("0.3.x", "Order")
        .expect("project")
        .schema("shops")
        .expect("shops")
        .clone();
    let mut records = Vec::new();
    for (id, name) in [(5u32, "Five"), (2u32, "Two")] {
        let mut raw = deep::blank_record(&schema);
        raw.insert("behavior_id".into(), Value::Int(i64::from(id)));
        raw.insert("name".into(), Value::Str(name.into()));
        raw.insert("max_level".into(), Value::Int(252));
        records.push(raw);
    }
    let header = Header {
        magic: Some("ESF".into()),
        checksums: vec![111, 222],
        record_count: None,
        version: Some(4),
    };
    let bytes = encode(&schema, "deep", &header, &records).expect("encode deep shops");
    let source = vec![DeepFile {
        path: "pub/serv_shops.epf".into(),
        bytes: bytes.clone(),
    }];

    let mut project = Project::from_preset("0.3.x", "Order import").expect("project");
    let report = deep::import(&source, &mut project).expect("import");
    assert!(report.losses.is_empty(), "{}", report.losses.to_text());
    let export = deep::export(&mut project).expect("export");
    let shops = export
        .files
        .iter()
        .find(|file| file.path == "pub/serv_shops.epf")
        .expect("serv_shops.epf");
    assert_eq!(shops.bytes, bytes, "source order and header not preserved");
}

#[test]
fn deep_attached_records_round_trip_out_of_order_and_with_orphans() {
    let fixture = Project::from_preset("0.3.x", "Attached").expect("project");
    let schema = fixture.schema("drops").expect("drops").clone();
    let mut records = Vec::new();
    for npc_id in [2i64, 1, 99] {
        let mut raw = deep::blank_record(&schema);
        raw.insert("npc_id".into(), Value::Int(npc_id));
        raw.insert("drops".into(), Value::List(Vec::new()));
        records.push(raw);
    }
    let header = Header {
        magic: Some("EDF".into()),
        checksums: vec![10, 20],
        record_count: None,
        version: Some(1),
    };
    let bytes = encode(&schema, "deep", &header, &records).expect("encode deep drops");

    let mut project = Project::from_preset("0.3.x", "Attached import").expect("project");
    let alpha = make_named(&project, "npcs", "Alpha");
    insert(&mut project, "npcs", "alpha", 1, alpha);
    let beta = make_named(&project, "npcs", "Beta");
    insert(&mut project, "npcs", "beta", 2, beta);
    let report = deep::import(
        &[DeepFile {
            path: "pub/serv_drops.epf".into(),
            bytes: bytes.clone(),
        }],
        &mut project,
    )
    .expect("import");
    assert_eq!(report.counts["drops"], 3);
    assert!(
        report.losses.entries().iter().any(|issue| {
            issue.code == "owner-missing"
                && issue.table == "drops"
                && issue.record == "99"
                && issue.action == LossAction::Defaulted
        }),
        "{}",
        report.losses.to_text()
    );
    let export = deep::export(&mut project).expect("export");
    let drops = export
        .files
        .iter()
        .find(|file| file.path == "pub/serv_drops.epf")
        .expect("serv_drops.epf");
    assert_eq!(drops.bytes, bytes, "attached order/orphan not preserved");
}

#[test]
fn deep_import_clamps_wider_deep_fields_with_loss_entries() {
    let schema = Project::from_preset("0.3.x", "Clamp")
        .expect("project")
        .schema("shops")
        .expect("shops")
        .clone();
    let mut raw = deep::blank_record(&schema);
    raw.insert("behavior_id".into(), Value::Int(1));
    raw.insert("name".into(), Value::Str("Huge".into()));
    raw.insert("min_level".into(), Value::Int(1000));
    raw.insert("max_level".into(), Value::Int(1000));
    let header = Header {
        magic: Some("ESF".into()),
        checksums: vec![1, 2],
        record_count: None,
        version: Some(1),
    };
    let bytes = encode(&schema, "deep", &header, &[raw]).expect("encode deep shops");

    let mut project = Project::from_preset("0.3.x", "Clamp import").expect("project");
    let report = deep::import(
        &[DeepFile {
            path: "pub/serv_shops.epf".into(),
            bytes,
        }],
        &mut project,
    )
    .expect("import");
    let clamped: Vec<_> = report
        .losses
        .entries()
        .iter()
        .filter(|issue| issue.code == "value-clamped" && issue.table == "shops")
        .collect();
    assert_eq!(clamped.len(), 2, "{}", report.losses.to_text());
    let shop = project.tables["shops"].values().next().expect("shop");
    assert_eq!(shop.get("min_level"), Some(&Value::Int(252)));
    assert_eq!(shop.get("max_level"), Some(&Value::Int(252)));
}

#[test]
fn deep_export_reports_missing_schema_roles_as_losses() {
    let mut project = Project::from_preset("0.3.x", "Missing roles").expect("project");
    let schema = project.schemas.get_mut("shops").expect("shops");
    for field in &mut schema.fields {
        if field.name == "name" {
            field.roles.retain(|role| *role != Role::Name);
        }
        if field.name == "trades" {
            field.roles.retain(|role| *role != Role::TradeList);
        }
    }
    let export = deep::export(&mut project).expect("export");
    assert!(
        export.losses.entries().iter().any(|issue| {
            issue.code == "missing-role" && issue.table == "shops" && issue.field == "role:name"
        }),
        "{}",
        export.losses.to_text()
    );
    assert!(
        export.losses.entries().iter().any(|issue| {
            issue.code == "missing-role"
                && issue.table == "shops"
                && issue.field == "role:trade_list"
        }),
        "{}",
        export.losses.to_text()
    );
}

#[test]
fn malformed_deep_epf_error_carries_file_and_offset() {
    let schema = Project::from_preset("0.3.x", "Bad")
        .expect("project")
        .schema("shops")
        .expect("shops")
        .clone();
    let mut raw = deep::blank_record(&schema);
    raw.insert("behavior_id".into(), Value::Int(1));
    raw.insert("name".into(), Value::Str("Test".into()));
    let header = Header {
        magic: Some("ESF".into()),
        checksums: vec![1, 2],
        record_count: None,
        version: Some(1),
    };
    let bytes = encode(&schema, "deep", &header, &[raw]).expect("encode");
    let mut truncated = bytes.clone();
    truncated.truncate(truncated.len().saturating_sub(2));

    let mut project = Project::from_preset("0.3.x", "Bad import").expect("project");
    let error = deep::import(
        &[DeepFile {
            path: "pub/serv_shops.epf".into(),
            bytes: truncated.clone(),
        }],
        &mut project,
    )
    .expect_err("truncated EPF must fail");
    match &error {
        DeepError::Codec { path, source } => {
            assert_eq!(path, "pub/serv_shops.epf");
            assert!(source.offset() > 0, "offset should point into the file");
        }
        other => panic!("expected codec error, got {other:?}"),
    }
    let message = error.to_string();
    assert!(message.contains("pub/serv_shops.epf"), "{message}");
    assert!(message.contains("offset 0x"), "{message}");

    // --detect also reports the file and offset for a broken layout.
    let detect = deep::detect(&[DeepFile {
        path: "pub/serv_shops.epf".into(),
        bytes: truncated,
    }])
    .expect_err("detect must fail");
    let detect_message = detect.to_string();
    assert!(
        detect_message.contains("pub/serv_shops.epf"),
        "{detect_message}"
    );
    assert!(detect_message.contains("offset 0x"), "{detect_message}");

    let ok = deep::detect(&[DeepFile {
        path: "pub/serv_shops.epf".into(),
        bytes,
    }])
    .expect("detect valid");
    assert_eq!(ok.preset, "0.3.x");
}
