//! CLI tests for the Deep import/export/round-trip commands (M9 task B).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use eostudio_core::project::Project;
use eostudio_core::record::Value;
use eostudio_formats::codec::{Header, encode};
use eostudio_formats::deep;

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
            "eostudio-cli-deep-{label}-{}-{nanos}-{counter}",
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

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_eostudio-cli")
}

fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).expect("mkdir");
    for entry in fs::read_dir(from).expect("read dir") {
        let entry = entry.expect("entry");
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), &target).expect("copy file");
        }
    }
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

#[test]
fn roundtrip_deep_exported_from_vanilla_data_keeps_source() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping: server test data is missing");
        return;
    };
    let temp = TempDir::new("real");
    let project = temp.path.join("project");
    let deep_dir = temp.path.join("deep");
    let loss_json = temp.path.join("export-loss.json");

    let output = Command::new(binary())
        .arg("import")
        .arg("vanilla")
        .arg(&server)
        .arg(&project)
        .args(["--preset", "0.0.28"])
        .output()
        .expect("run import vanilla");
    assert!(
        output.status.success(),
        "vanilla import failed:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let output = Command::new(binary())
        .arg("export")
        .arg("deep")
        .arg(&project)
        .arg(&deep_dir)
        .arg("--loss-json")
        .arg(&loss_json)
        .output()
        .expect("run export deep");
    assert!(
        output.status.success(),
        "deep export failed:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    for name in [
        "pub/serv_shops.epf",
        "pub/serv_trainers.epf",
        "pub/serv_drops.epf",
        "pub/serv_inns.epf",
        "pub/serv_chats.epf",
    ] {
        assert!(deep_dir.join(name).is_file(), "{name} was not exported");
    }
    let export_json: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&loss_json).expect("export loss"))
            .expect("valid json");
    assert_eq!(export_json["mode"], "export");
    assert_eq!(export_json["target"], "deep");

    let copy = temp.path.join("copy");
    copy_tree(&deep_dir, &copy);
    let before = read_tree(&copy);
    let rt_json = temp.path.join("roundtrip-loss.json");
    let output = Command::new(binary())
        .arg("roundtrip")
        .arg("deep")
        .arg(&copy)
        .arg("--loss-json")
        .arg(&rt_json)
        .output()
        .expect("run roundtrip deep");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "roundtrip failed:\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    assert!(stdout.contains("0 differing/missing/extra"), "{stdout}");
    assert!(stdout.contains("loss report: roundtrip"), "{stdout}");
    let rt: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&rt_json).expect("roundtrip loss"))
            .expect("valid json");
    assert_eq!(rt["mode"], "roundtrip");
    assert_eq!(rt["target"], "deep");
    assert_eq!(read_tree(&copy), before, "source directory was modified");
}

fn deep_shop_bytes() -> Vec<u8> {
    let project = Project::from_preset("0.3.x", "Fixture").expect("project");
    let schema = project.schema("shops").expect("shops schema").clone();
    let mut record = deep::blank_record(&schema);
    record.insert("behavior_id".into(), Value::Int(3));
    record.insert("name".into(), Value::Str("Fixture Shop".into()));
    record.insert("max_level".into(), Value::Int(252));
    let header = Header {
        magic: Some("ESF".into()),
        checksums: vec![1234, 5678],
        record_count: None,
        version: Some(2),
    };
    encode(&schema, "deep", &header, &[record]).expect("encode deep shops")
}

#[test]
fn import_detect_and_export_deep_synthetic_folder() {
    let temp = TempDir::new("synthetic");
    let source = temp.path.join("source");
    let file = source.join("pub/serv_shops.epf");
    fs::create_dir_all(file.parent().expect("parent")).expect("mkdir");
    let shops = deep_shop_bytes();
    fs::write(&file, &shops).expect("write shops");
    let project = temp.path.join("project");
    let out = temp.path.join("out");
    let loss = temp.path.join("loss.json");

    let output = Command::new(binary())
        .arg("import")
        .arg("deep")
        .arg(&source)
        .arg(&project)
        .arg("--detect")
        .arg("--loss-json")
        .arg(&loss)
        .output()
        .expect("run import deep");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "import failed:\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    assert!(stdout.contains("shops=1"), "{stdout}");
    assert!(project.join("eostudio.toml").is_file());
    let import_json: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&loss).expect("import loss")).expect("valid json");
    assert_eq!(import_json["mode"], "import");
    assert_eq!(import_json["result"], "ok", "{import_json}");

    let output = Command::new(binary())
        .arg("export")
        .arg("deep")
        .arg(&project)
        .arg(&out)
        .arg("--loss-json")
        .arg(&loss)
        .output()
        .expect("run export deep");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "export failed:\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    assert_eq!(
        fs::read(out.join("pub/serv_shops.epf")).expect("exported shops"),
        shops
    );
    let export_json: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&loss).expect("export loss")).expect("valid json");
    assert_eq!(export_json["mode"], "export");
}

#[test]
fn import_deep_detect_reports_file_and_offset_for_malformed_epf() {
    let temp = TempDir::new("malformed");
    let source = temp.path.join("source");
    fs::create_dir_all(source.join("pub")).expect("mkdir");
    let mut bad = deep_shop_bytes();
    bad.truncate(bad.len().saturating_sub(2));
    fs::write(source.join("pub/serv_shops.epf"), bad).expect("write bad epf");
    let project = temp.path.join("project");

    let output = Command::new(binary())
        .arg("import")
        .arg("deep")
        .arg(&source)
        .arg(&project)
        .arg("--detect")
        .output()
        .expect("run import deep --detect");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{stderr}");
    assert!(stderr.contains("pub/serv_shops.epf"), "{stderr}");
    assert!(stderr.contains("offset 0x"), "{stderr}");
}

#[test]
fn missing_role_loss_is_emitted_by_deep_export() {
    let temp = TempDir::new("missing-role");
    let project_dir = temp.path.join("project");
    let output = Command::new(binary())
        .arg("new")
        .arg(&project_dir)
        .output()
        .expect("run new");
    assert!(output.status.success(), "new failed");

    // Remove the name role from the project's shops schema.
    let schema_path = project_dir.join("schema/shops.toml");
    let text = fs::read_to_string(&schema_path).expect("read schema");
    let text = text.replace("roles = [\"name\"]", "roles = []");
    fs::write(&schema_path, text).expect("write schema");

    let out = temp.path.join("out");
    let loss = temp.path.join("loss.json");
    let output = Command::new(binary())
        .arg("export")
        .arg("deep")
        .arg(&project_dir)
        .arg(&out)
        .arg("--loss-json")
        .arg(&loss)
        .output()
        .expect("run export deep");
    assert!(
        output.status.success(),
        "export failed:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let json: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&loss).expect("loss json")).expect("json");
    assert!(
        json["issues"]
            .as_array()
            .is_some_and(|issues| issues.iter().any(|issue| {
                issue["code"] == "missing-role"
                    && issue["table"] == "shops"
                    && issue["field"] == "role:name"
            })),
        "{json}"
    );
}

fn deep_sample_map() -> Option<Vec<u8>> {
    let server = eostudio_testdata::server()?;
    let bytes = fs::read(server.join("maps/00001.emf")).ok()?;
    Some(bytes)
}

const DEEP_FIXTURE_EQF: &[u8] = b"// deep fixture\nmain\n{\n\tquestname \"Deep Fixture\"\n\tversion 1\n}\n\nstate begin\n{\n\taction ShowHint(\"hello\")\n\trule Always() goto begin\n}\n";

#[test]
fn deep_maps_and_quests_round_trip_byte_identically() {
    let Some(map_bytes) = deep_sample_map() else {
        eprintln!("skipping: server test data is missing");
        return;
    };
    let temp = TempDir::new("maps-quests");
    let source = temp.path.join("source");
    fs::create_dir_all(source.join("maps")).expect("mkdir maps");
    fs::create_dir_all(source.join("quests")).expect("mkdir quests");
    fs::write(source.join("maps/00001.emf"), &map_bytes).expect("write map");
    fs::write(source.join("quests/00000.eqf"), DEEP_FIXTURE_EQF).expect("write quest 0");
    fs::write(source.join("quests/00002.eqf"), DEEP_FIXTURE_EQF).expect("write quest 2");

    let project = temp.path.join("project");
    let out = temp.path.join("out");
    let loss = temp.path.join("loss.json");
    let output = Command::new(binary())
        .arg("import")
        .arg("deep")
        .arg(&source)
        .arg(&project)
        .arg("--loss-json")
        .arg(&loss)
        .output()
        .expect("run import deep");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "import failed:\n{stdout}\n{stderr}"
    );
    assert!(stdout.contains("maps=1"), "{stdout}");
    assert!(stdout.contains("quests=2"), "{stdout}");
    assert!(
        !stdout.contains("other files kept unchanged"),
        "no other-file line should be printed when there are none:\n{stdout}"
    );
    assert!(!stdout.contains("passthrough files"), "{stdout}");

    let output = Command::new(binary())
        .arg("export")
        .arg("deep")
        .arg(&project)
        .arg(&out)
        .arg("--loss-json")
        .arg(&loss)
        .output()
        .expect("run export deep");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "export failed:\n{stdout}\n{stderr}"
    );
    let mut exported_map = fs::read(out.join("maps/00001.emf")).expect("exported map");
    let mut original_map = map_bytes.clone();
    eostudio_formats::emf::normalize_name_padding(&mut exported_map);
    eostudio_formats::emf::normalize_name_padding(&mut original_map);
    assert_eq!(exported_map, original_map);
    assert_eq!(
        fs::read(out.join("quests/00000.eqf")).expect("exported quest 0"),
        DEEP_FIXTURE_EQF
    );
    assert_eq!(
        fs::read(out.join("quests/00002.eqf")).expect("exported quest 2"),
        DEEP_FIXTURE_EQF
    );

    let copy = temp.path.join("copy");
    copy_tree(&out, &copy);
    let rt_json = temp.path.join("rt-loss.json");
    let output = Command::new(binary())
        .arg("roundtrip")
        .arg("deep")
        .arg(&copy)
        .arg("--loss-json")
        .arg(&rt_json)
        .output()
        .expect("run roundtrip deep");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "roundtrip failed:\n{stdout}\n{stderr}"
    );
    assert!(stdout.contains("0 differing/missing/extra"), "{stdout}");
    let rt: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&rt_json).expect("rt loss")).expect("json");
    assert_eq!(rt["result"], "ok", "{rt}");
}

#[test]
fn export_deep_translates_original_quests_with_losses() {
    let temp = TempDir::new("translate");
    let source = temp.path.join("source");
    fs::create_dir_all(source.join("quests")).expect("mkdir");
    fs::write(
        source.join("quests/00001.txt"),
        b"state Start\n{\n\taction\tEnd()\n}\n",
    )
    .expect("write quest");
    let project = temp.path.join("project");
    let output = Command::new(binary())
        .arg("import")
        .arg("vanilla")
        .arg(&source)
        .arg(&project)
        .output()
        .expect("run import vanilla");
    assert!(
        output.status.success(),
        "import failed:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let out = temp.path.join("out");
    let loss = temp.path.join("loss.json");
    let output = Command::new(binary())
        .arg("export")
        .arg("deep")
        .arg(&project)
        .arg(&out)
        .arg("--loss-json")
        .arg(&loss)
        .output()
        .expect("run export deep");
    assert!(
        output.status.success(),
        "export failed:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let quest = fs::read(out.join("quests/00001.eqf")).expect("translated quest");
    let text = String::from_utf8_lossy(&quest);
    assert!(text.contains("state begin"), "{text}");
    let value: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&loss).expect("loss")).expect("json");
    assert!(
        value["issues"]
            .as_array()
            .is_some_and(|issues| issues.iter().any(|issue| {
                issue["code"] == "begin-state-added"
                    && issue["file"] == "quests/00001.eqf"
                    && issue["line"] == 1
            })),
        "{value}"
    );
}
