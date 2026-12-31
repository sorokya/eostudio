//! EOSERV import/export/round-trip tests (M9 task A).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use eostudio_core::keys::Key;
use eostudio_core::project::{NativeFs, Project};
use eostudio_core::record::{Record, RefValue, Value, default_record};
use eostudio_core::schema::Role;
use eostudio_formats::codec::{Header, encode};
use eostudio_formats::eoserv::{self, EoservFile};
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
            "eostudio-eoserv-{label}-{}-{nanos}-{counter}",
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

fn etheos_data_dir() -> Option<PathBuf> {
    let base = Path::new(env!("CARGO_MANIFEST_DIR"));
    [
        base.join("../../../etheos/data"),
        base.join("../../../../etheos/data"),
    ]
    .into_iter()
    .find(|path| path.is_dir())
}

fn read_tree(root: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for entry in fs::read_dir(dir).expect("read dir") {
            let entry = entry.expect("entry");
            let path = entry.path();
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                let relative = path.strip_prefix(root).expect("relative");
                let key = relative
                    .components()
                    .map(|part| part.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/");
                out.insert(key, fs::read(&path).expect("read file"));
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

fn write_tree(root: &Path, files: &[EoservFile]) {
    fs::create_dir_all(root).expect("create dir");
    for file in files {
        let path = root.join(&file.path);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create parent");
        }
        fs::write(path, &file.bytes).expect("write file");
    }
}

fn assert_same_project_content(left: &Project, right: &Project) {
    assert_eq!(left.tables, right.tables, "tables");
    assert_eq!(left.attached, right.attached, "attached tables");
    assert_eq!(left.map_documents, right.map_documents, "maps");
    assert_eq!(left.quests, right.quests, "quests");
    // Formula text may be normalised by the RPN conversion; their results are
    // compared separately with sample values.
    assert_eq!(left.lock, right.lock, "id lock");
    assert_eq!(left.client_files, right.client_files, "client files");
}

fn sample_formula_results(formulas: &eostudio_core::formulas::Formulas) -> Vec<(String, String)> {
    use eostudio_core::formula::{BorlandRng, Value, Vars, eval_str};
    let mut results = Vec::new();
    let mut vars = Vars::new();
    for (name, value) in [
        ("level", 35.0),
        ("base_hp", 100.0),
        ("base_tp", 80.0),
        ("base_sp", 60.0),
        ("equip_bonus_hp", 15.0),
        ("equip_bonus_tp", 10.0),
        ("equip_bonus_sp", 5.0),
        ("adj_str", 25.0),
        ("adj_int", 19.0),
        ("adj_wis", 17.0),
        ("adj_agi", 21.0),
        ("adj_con", 23.0),
        ("adj_cha", 15.0),
        ("str", 25.0),
        ("int", 19.0),
        ("wis", 17.0),
        ("agi", 21.0),
        ("con", 23.0),
        ("cha", 15.0),
        ("weight", 120.0),
    ] {
        vars.insert(name.to_owned(), Value::Number(value));
    }
    for (name, def) in &formulas.formulas {
        let mut rng = BorlandRng::seeded(42);
        let result = match eval_str(&def.expr, &vars, &mut rng) {
            Ok(value) => format!("{value:?}"),
            Err(error) => format!("error: {error}"),
        };
        results.push((name.clone(), result));
    }
    for (id, group) in &formulas.stat_groups {
        for (label, expr) in [
            ("damage", &group.damage),
            ("accuracy", &group.accuracy),
            ("evade", &group.evade),
            ("armor", &group.armor),
        ] {
            let mut rng = BorlandRng::seeded(42);
            let result = match eval_str(expr, &vars, &mut rng) {
                Ok(value) => format!("{value:?}"),
                Err(error) => format!("error: {error}"),
            };
            results.push((format!("class.{id}.{label}"), result));
        }
    }
    results
}

fn etheos_files(src: &Path) -> Vec<EoservFile> {
    read_tree(src)
        .into_iter()
        .map(|(path, bytes)| EoservFile { path, bytes })
        .collect()
}

#[test]
fn etheos_data_round_trips_through_saved_projects_and_formulas_keep_results() {
    let Some(source) = etheos_data_dir() else {
        eprintln!("skipping: ../etheos/data is missing");
        return;
    };
    let temp = TempDir::new("roundtrip");
    let files = etheos_files(&source);
    let mut project = Project::from_preset("0.3.x", "roundtrip").expect("project");
    let _report = eoserv::import(&files, &mut project).expect("import");
    assert!(project.legacy_passthrough.is_empty());
    let exported = eoserv::export(&mut project).expect("export");
    let mut second = Project::from_preset("0.3.x", "roundtrip").expect("second project");
    eoserv::import(&exported.files, &mut second).expect("re-import export");
    assert_same_project_content(&project, &second);
    assert_eq!(
        sample_formula_results(&project.formulas),
        sample_formula_results(&second.formulas),
        "formulas give the same results after a round trip"
    );

    // The source folder is never modified; comments are written anew.
    let out = temp.path.join("out");
    write_tree(&out, &exported.files);
    let exported_shops = fs::read_to_string(out.join("shops.ini")).expect("exported shops");
    assert!(exported_shops.starts_with("# "), "{exported_shops}");
    assert!(exported_shops.contains("Version = 2"), "{exported_shops}");
    assert!(
        !exported_shops.contains("M4.5 F6"),
        "export comments are plain: {exported_shops}"
    );
    let exported_formulas =
        fs::read_to_string(out.join("formulas.ini")).expect("exported formulas");
    assert!(exported_formulas.starts_with("# "), "{exported_formulas}");
    assert!(
        !exported_formulas.contains("M4.5 F6"),
        "formula export comments are plain: {exported_formulas}"
    );
}

fn make_npc(project: &mut Project, key: &str, id: u32, name: &str) {
    let schema = project.schema("npcs").expect("npcs schema").clone();
    let mut record = default_record(&schema);
    record.insert("name".into(), Value::Str(name.to_owned()));
    project.insert_record("npcs", Key::new(key).unwrap(), record);
    project
        .lock
        .insert_if_missing("npcs", Key::new(key).unwrap(), id)
        .unwrap();
}

#[test]
fn vanilla_project_export_reports_losses_and_field_mappings() {
    let mut project = Project::from_preset("0.3.x", "Vanilla").expect("project");
    make_npc(&mut project, "rat", 1, "Rat");

    // A shop with non-zero level limits (EOSERV stores 0) and a trade whose
    // max_amount is not the EOSERV MaxShopBuy default.
    let shop_schema = project.schema("shops").unwrap().clone();
    let mut shop = default_record(&shop_schema);
    shop.insert("behavior_id".into(), Value::Int(1));
    shop.insert("name".into(), Value::Str("Potion Shop".into()));
    shop.insert("min_level".into(), Value::Int(5));
    shop.insert("max_level".into(), Value::Int(50));
    let mut trade = Record::new();
    trade.insert("item_id".into(), Value::Ref(RefValue::Dangling(10)));
    trade.insert("buy_price".into(), Value::Int(100));
    trade.insert("sell_price".into(), Value::Int(50));
    trade.insert("max_amount".into(), Value::Int(100));
    shop.insert("trades".into(), Value::List(vec![Value::Struct(trade)]));
    project.insert_record("shops", Key::new("potion_shop").unwrap(), shop);
    project
        .lock
        .insert_if_missing("shops", Key::new("potion_shop").unwrap(), 1)
        .unwrap();

    // A drop list whose second row loses 6,000 rolls to the 64,000 cap.
    let drop_schema = project.schema("drops").unwrap().clone();
    let mut drops = default_record(&drop_schema);
    drops.insert(
        "npc_id".into(),
        Value::Ref(RefValue::Key(Key::new("rat").unwrap())),
    );
    let row = |item: i64, min: i64, max: i64, rate: i64| {
        let mut row = Record::new();
        row.insert(
            "item_id".into(),
            Value::Ref(RefValue::Dangling(item as u32)),
        );
        row.insert("min_amount".into(), Value::Int(min));
        row.insert("max_amount".into(), Value::Int(max));
        row.insert("rate".into(), Value::Int(rate));
        Value::Struct(row)
    };
    drops.insert(
        "drops".into(),
        Value::List(vec![row(10, 1, 3, 50_000), row(11, 1, 1, 20_000)]),
    );
    project.set_attached("drops", &Key::new("rat").unwrap(), vec![drops]);

    let export = eoserv::export(&mut project).expect("export");
    let files: BTreeMap<&str, &[u8]> = export
        .files
        .iter()
        .map(|file| (file.path.as_str(), file.bytes.as_slice()))
        .collect();
    let drops_text = String::from_utf8(files["drops.ini"].to_vec()).expect("utf8");
    assert!(
        drops_text.contains("1 = 10,1,3,78.125,11,1,1,21.875"),
        "{drops_text}"
    );
    let shops_text = String::from_utf8(files["shops.ini"].to_vec()).expect("utf8");
    assert!(shops_text.contains("1.name = Potion Shop"), "{shops_text}");
    assert!(shops_text.contains("1.trade = 10,100,50"), "{shops_text}");

    let issues = export.losses.entries();
    assert!(
        issues.iter().any(|issue| {
            issue.action == LossAction::Normalised
                && issue.table == "drops"
                && issue.field == "rate"
                && issue.old == "20000/64000"
                && issue.new == "14000/64000"
        }),
        "{}",
        export.losses.to_text()
    );
    assert!(
        issues.iter().any(|issue| {
            issue.action == LossAction::Normalised && issue.table == "shops" && issue.old == "5"
        }),
        "{}",
        export.losses.to_text()
    );
    assert!(
        issues.iter().any(|issue| {
            issue.action == LossAction::Normalised
                && issue.table == "shops"
                && issue.old == "100"
                && issue.new == "4"
        }),
        "{}",
        export.losses.to_text()
    );
    assert!(
        issues.iter().any(|issue| {
            issue.action == LossAction::Dropped
                && issue.table == "formulas"
                && issue.field.contains("exp_to_level")
        }),
        "{}",
        export.losses.to_text()
    );
    let json = export.losses.to_json();
    assert!(json.contains("\"issues\""));
    assert!(json.contains("\"action\": \"normalised\""));
}

#[test]
fn missing_schema_role_is_a_loss_entry_not_a_panic() {
    let mut project = Project::from_preset("0.3.x", "Missing").expect("project");
    let schema = project.schemas.get_mut("shops").expect("shops");
    for field in &mut schema.fields {
        if field.name == "name" {
            field.roles.retain(|role| *role != Role::Name);
        }
    }
    let schema = project.schema("shops").unwrap().clone();
    let mut shop = default_record(&schema);
    shop.insert("behavior_id".into(), Value::Int(1));
    shop.insert("name".into(), Value::Str("Nameless".into()));
    project.insert_record("shops", Key::new("nameless").unwrap(), shop);
    project
        .lock
        .insert_if_missing("shops", Key::new("nameless").unwrap(), 1)
        .unwrap();
    let export = eoserv::export(&mut project).expect("export");
    assert!(
        export.losses.entries().iter().any(|issue| {
            issue.code == "missing-role" && issue.field == "role:name" && issue.table == "shops"
        }),
        "{}",
        export.losses.to_text()
    );

    // Import also reports a missing role instead of panicking.
    let mut project = Project::from_preset("0.3.x", "ImportMissing").expect("project");
    let schema = project.schemas.get_mut("shops").expect("shops");
    for field in &mut schema.fields {
        if field.name == "trades" {
            field.roles.retain(|role| *role != Role::TradeList);
        }
    }
    let report = eoserv::import(
        &[EoservFile {
            path: "shops.ini".into(),
            bytes: b"1.name = Test\n1.trade = 2,10,5\n".to_vec(),
        }],
        &mut project,
    )
    .expect("import");
    assert!(
        report.losses.entries().iter().any(|issue| {
            issue.code == "missing-role"
                && issue.field == "role:trade_list"
                && issue.table == "shops"
        }),
        "{}",
        report.losses.to_text()
    );
}

#[test]
fn malformed_ini_lines_report_file_and_line() {
    let mut project = Project::from_preset("0.3.x", "Bad").expect("project");
    let error = eoserv::import(
        &[EoservFile {
            path: "shops.ini".into(),
            bytes: b"# comment\nVersion = 2\nthis line has no equals\n".to_vec(),
        }],
        &mut project,
    )
    .expect_err("malformed line");
    let message = error.to_string();
    assert!(
        message.starts_with("shops.ini:3:"),
        "unexpected error: {message}"
    );

    let error = eoserv::import(
        &[EoservFile {
            path: "shops.ini".into(),
            bytes: b"Version = 2\n1.trade = 2,10\n".to_vec(),
        }],
        &mut project,
    )
    .expect_err("bad trade group");
    let message = error.to_string();
    assert!(message.contains("shops.ini:2:"), "{message}");

    let error = eoserv::import(
        &[EoservFile {
            path: "drops.ini".into(),
            bytes: b"1 = 2,1,1\n".to_vec(),
        }],
        &mut project,
    )
    .expect_err("bad drop group");
    let message = error.to_string();
    assert!(message.contains("drops.ini:1:"), "{message}");
}

#[test]
fn drop_rate_conversion_cases() {
    assert_eq!(eoserv::drops::percent_to_rate(100.0), 64_000);
    assert_eq!(eoserv::drops::percent_to_rate(0.5), 320);
    assert_eq!(eoserv::drops::percent_to_rate(12.5), 8_000);
    assert_eq!(eoserv::drops::percent_to_rate(12.34), 7_898);
    assert_eq!(eoserv::drops::percent_to_rate(-1.0), 0);
    assert_eq!(eoserv::drops::percent_to_rate(200.0), 64_000);
    assert_eq!(eoserv::drops::rate_to_percent_string(320), "0.5");
    assert_eq!(eoserv::drops::rate_to_percent_string(8_000), "12.5");
    assert_eq!(eoserv::drops::rate_to_percent_string(50_000), "78.125");
    assert_eq!(eoserv::drops::rate_to_percent_string(1), "0.0015625");
    assert_eq!(eoserv::drops::rate_to_percent_string(0), "0");
    assert_eq!(eoserv::drops::rate_to_percent_string(64_000), "100");

    // Import stores percentages * 640 and reports rounding; export writes a
    // fresh file with the same rates.
    let mut project = Project::from_preset("0.3.x", "Drops").expect("project");
    let source = b"# drops\n1 = 10,1,2,12.34, 11,2,2,0.5\n";
    let report = eoserv::import(
        &[EoservFile {
            path: "drops.ini".into(),
            bytes: source.to_vec(),
        }],
        &mut project,
    )
    .expect("import");
    assert!(
        report.losses.entries().iter().any(|issue| {
            issue.table == "drops" && issue.field == "rate" && issue.old == "12.34%"
        }),
        "{}",
        report.losses.to_text()
    );
    let records = project.tables.get("drops").expect("drops table");
    assert_eq!(records.len(), 1, "NPC not present: kept standalone");
    let record = records.values().next().expect("record");
    let drops = match record.get("drops") {
        Some(Value::List(rows)) => rows,
        other => panic!("expected list, got {other:?}"),
    };
    let rates: Vec<i64> = drops
        .iter()
        .map(|row| match row {
            Value::Struct(row) => match row.get("rate") {
                Some(Value::Int(rate)) => *rate,
                other => panic!("rate: {other:?}"),
            },
            other => panic!("row: {other:?}"),
        })
        .collect();
    assert_eq!(rates, vec![7_898, 320]);
    let export = eoserv::export(&mut project).expect("export");
    let file = export
        .files
        .iter()
        .find(|file| file.path == "drops.ini")
        .expect("drops.ini");
    let exported_text = String::from_utf8(file.bytes.clone()).expect("utf8");
    assert!(exported_text.starts_with("# "), "{exported_text}");
    assert!(
        exported_text.contains("1 = 10,1,2,12.340625,11,2,2,0.5"),
        "{exported_text}"
    );

    // Effective rates apply on export when a project list exceeds 64,000.
    let mut project = Project::from_preset("0.3.x", "Effective").expect("project");
    make_npc(&mut project, "rat", 1, "Rat");
    let schema = project.schema("drops").unwrap().clone();
    let mut record = default_record(&schema);
    record.insert(
        "npc_id".into(),
        Value::Ref(RefValue::Key(Key::new("rat").unwrap())),
    );
    let mut rows = Vec::new();
    for (item, rate) in [(10, 40_000), (11, 30_000), (12, 10_000)] {
        let mut row = Record::new();
        row.insert("item_id".into(), Value::Ref(RefValue::Dangling(item)));
        row.insert("min_amount".into(), Value::Int(1));
        row.insert("max_amount".into(), Value::Int(1));
        row.insert("rate".into(), Value::Int(rate));
        rows.push(Value::Struct(row));
    }
    record.insert("drops".into(), Value::List(rows));
    project.set_attached("drops", &Key::new("rat").unwrap(), vec![record]);
    let export = eoserv::export(&mut project).expect("export");
    let file = export
        .files
        .iter()
        .find(|file| file.path == "drops.ini")
        .expect("drops.ini");
    let text = String::from_utf8(file.bytes.clone()).expect("utf8");
    assert!(
        text.contains("1 = 10,1,1,62.5,11,1,1,37.5,12,1,1,0"),
        "{text}"
    );
    let changed: Vec<_> = export
        .losses
        .entries()
        .iter()
        .filter(|issue| issue.code == "drop-rate-normalised" && issue.table == "drops")
        .collect();
    assert_eq!(changed.len(), 2, "{}", export.losses.to_text());
    assert!(
        changed
            .iter()
            .any(|issue| issue.old == "30000/64000" && issue.new == "24000/64000")
    );
    assert!(
        changed
            .iter()
            .any(|issue| issue.old == "10000/64000" && issue.new == "0/64000")
    );
}

#[test]
fn eoserv_pub_single_file_round_trips() {
    let mut project = Project::from_preset("0.3.x", "Pubs").expect("project");
    let schema = project.schema("items").unwrap().clone();
    let mut records = Vec::new();
    for name in ["Sword", "Shield"] {
        let mut record = default_record(&schema);
        // Convert defaults to numeric ids for the codec.
        for field in &schema.fields {
            if field.reference.is_some() && matches!(record.get(&field.name), Some(Value::Ref(_))) {
                record.insert(field.name.clone(), Value::Int(0));
            }
        }
        record.insert("name".into(), Value::Str(name.into()));
        records.push(record);
    }
    let header = Header {
        magic: Some("EIF".into()),
        checksums: vec![1234, 5678],
        record_count: None,
        version: Some(3),
    };
    let bytes = encode(&schema, "vanilla", &header, &records).expect("encode");
    let mut project_files = vec![EoservFile {
        path: "pub/dat001.eif".into(),
        bytes: bytes.clone(),
    }];
    let report = eoserv::import(&project_files, &mut project).expect("import pubs");
    assert_eq!(report.counts["items"], 2);
    let export = eoserv::export(&mut project).expect("export pubs");
    let file = export
        .files
        .iter()
        .find(|file| file.path == "pub/dat001.eif")
        .expect("pub/dat001.eif");
    // The trailing synthetic eof record is appended for a project without
    // source metadata, so check the first bytes/header and record round-trip
    // separately; re-importing is stable.
    let mut project2 = Project::from_preset("0.3.x", "Pubs2").expect("project");
    let report2 = eoserv::import(&export.files, &mut project2).expect("reimport");
    assert_eq!(report2.counts["items"], 2);
    let export2 = eoserv::export(&mut project2).expect("re-export");
    let file2 = export2
        .files
        .iter()
        .find(|file| file.path == "pub/dat001.eif")
        .unwrap();
    assert_eq!(file.bytes, file2.bytes);
    // A file that came from an EOSERV export (with or without trailing eof)
    // is reproduced byte for byte.
    project_files.clear();
    let _ = project_files;
    let mut project3 = Project::from_preset("0.3.x", "Pubs3").expect("project");
    eoserv::import(
        &[EoservFile {
            path: "pub/dat001.eif".into(),
            bytes: file.bytes.clone(),
        }],
        &mut project3,
    )
    .expect("import exported pub");
    let export3 = eoserv::export(&mut project3).expect("re-export imported pub");
    let file3 = export3
        .files
        .iter()
        .find(|file| file.path == "pub/dat001.eif")
        .unwrap();
    assert_eq!(file3.bytes, file.bytes);
}

#[test]
fn non_empty_ini_tables_round_trip_and_map_fields() {
    let source = TempDir::new("tables");
    let files = vec![
        EoservFile {
            path: "shops.ini".into(),
            bytes: b"# Shop information\nVersion = 2\n\n3.name = Potion Shop\n3.trade = 2,100,50, 3,200,100\n3.craft = 4,2,5,3,1,0,0,0,0\n".to_vec(),
        },
        EoservFile {
            path: "skills.ini".into(),
            bytes: b"# Skill master information\nVersion = 2\n2.name = Anundo Skill Master\n2.learn = 3,2000,5,2,7,0,0,0,0,12,4,0,0,0\n".to_vec(),
        },
        EoservFile {
            path: "drops.ini".into(),
            bytes: b"# NPC drop information\n10 = 2,3,4,0.5, 1,1,10,100\n".to_vec(),
        },
        EoservFile {
            path: "home.ini".into(),
            bytes: b"# Innkeeper/spawn point information\nVersion = 2\nnewbland.name = Wanderer\nnewbland.location = 1, 3,4\nnewbland.sleep = 1, 5, 6\nnewbland.innkeeper = 7\nnewbland.question1 = Who?\nnewbland.answer1 = Me\nlevel.0 = newbland\n".to_vec(),
        },
        EoservFile {
            path: "speech.ini".into(),
            bytes: b"# NPC Speech information\n7.frequency = 60s\n7.chance = 90%\n7.speech.1 = Beh\n7.speech.2 = Behhhh\n".to_vec(),
        },
        EoservFile {
            path: "formulas.ini".into(),
            bytes: b"# Formulas\nhp = 10 2.5 level * 2.5 con * + +\nclass.0.damage = 3 str /\n".to_vec(),
        },
    ];
    let root = source.path.join("project");
    let root_text = root.to_string_lossy().into_owned();
    let mut project = Project::from_preset("0.3.x", "Tables").expect("project");
    let report = eoserv::import(&files, &mut project).expect("import");
    // The level.0 tier and speech frequency are reported losses.
    assert!(
        report
            .losses
            .entries()
            .iter()
            .any(|issue| { issue.table == "inns" && issue.field == "level.0" }),
        "{}",
        report.losses.to_text()
    );
    assert!(
        report
            .losses
            .entries()
            .iter()
            .any(|issue| { issue.table == "talk" && issue.field == "frequency" }),
        "{}",
        report.losses.to_text()
    );
    let imported = project.clone();
    project.save(&NativeFs, &root_text).expect("save");
    let mut loaded = Project::load(&NativeFs, &root_text).expect("load");
    let export = eoserv::export(&mut loaded).expect("export");
    let out = source.path.join("out");
    write_tree(&out, &export.files);
    let mut second = Project::from_preset("0.3.x", "Tables").expect("second project");
    eoserv::import(&export.files, &mut second).expect("import exported files");
    assert_same_project_content(&imported, &second);
    assert_eq!(
        sample_formula_results(&imported.formulas),
        sample_formula_results(&second.formulas)
    );
    let exported_shops = fs::read_to_string(out.join("shops.ini")).expect("shops");
    assert!(exported_shops.starts_with("# "), "{exported_shops}");
    assert!(
        exported_shops.contains("# Potion Shop"),
        "record name comment: {exported_shops}"
    );
    let exported_home = fs::read_to_string(out.join("home.ini")).expect("home");
    assert!(exported_home.contains("Version = 2"), "{exported_home}");
    assert!(
        exported_home.contains("# Wanderer") || exported_home.contains("# newbland"),
        "home comment names the record: {exported_home}"
    );
    // Check the project model holds the role-mapped values.
    let shop = loaded.tables["shops"].values().next().expect("shop record");
    assert_eq!(shop.get("name"), Some(&Value::Str("Potion Shop".into())));
    let trades = match shop.get("trades") {
        Some(Value::List(rows)) => rows,
        other => panic!("trades: {other:?}"),
    };
    assert_eq!(trades.len(), 2);
    let talk = loaded
        .attached
        .get("talk")
        .and_then(|owners| owners.values().next())
        .and_then(|records| records.first())
        .or_else(|| {
            loaded
                .tables
                .get("talk")
                .and_then(|records| records.values().next())
        })
        .expect("talk record");
    assert_eq!(talk.get("rate"), Some(&Value::Int(90)));
    let talk_messages = match talk.get("messages") {
        Some(Value::List(rows)) => rows,
        other => panic!("talk messages: {other:?}"),
    };
    assert_eq!(talk_messages.len(), 2);
    let inns = loaded.tables["inns"].values().next().expect("inn record");
    assert_eq!(inns.get("name"), Some(&Value::Str("Wanderer".into())));
}

#[test]
fn loss_report_json_is_canonical() {
    let mut report = eostudio_formats::loss::LossReport::new("export", "project", "eoserv");
    report.push(
        eostudio_formats::loss::LossEntry::new(
            "field-dropped",
            LossAction::Dropped,
            "shops.ini",
            "shops",
            "1",
            "name",
            "no field",
        )
        .old("x"),
    );
    assert_eq!(report.to_json(), report.clone().to_json());
}
