//! CLI tests for the EOSERV import/export/round-trip commands (M9 task A).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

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
            "eostudio-cli-eoserv-{label}-{}-{nanos}-{counter}",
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

fn etheos_data_dir() -> Option<PathBuf> {
    let base = Path::new(env!("CARGO_MANIFEST_DIR"));
    [
        base.join("../../../etheos/data"),
        base.join("../../../../etheos/data"),
    ]
    .into_iter()
    .find(|path| path.is_dir())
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
fn roundtrip_eoserv_etheos_data_writes_loss_json_and_keeps_source() {
    let Some(source) = etheos_data_dir() else {
        eprintln!("skipping: ../etheos/data is missing");
        return;
    };
    let temp = TempDir::new("etheos");
    let copy = temp.path.join("data");
    copy_tree(&source, &copy);
    let before = read_tree(&copy);
    let loss_json = temp.path.join("loss.json");
    let output = Command::new(binary())
        .arg("roundtrip")
        .arg("eoserv")
        .arg(&copy)
        .arg("--loss-json")
        .arg(&loss_json)
        .output()
        .expect("run eostudio-cli roundtrip eoserv");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "roundtrip failed:\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    assert!(stdout.contains("0 differing/missing/extra"), "{stdout}");
    assert!(stdout.contains("loss report: roundtrip"), "{stdout}");
    let json = fs::read_to_string(&loss_json).expect("loss json");
    let value: serde_json::Value = serde_json::from_str(&json).expect("valid json");
    assert_eq!(value["result"], "loss", "{json}");
    let issues = value["issues"].as_array().expect("issues");
    assert!(!issues.is_empty(), "{json}");
    assert!(
        issues
            .iter()
            .all(|issue| { issue["code"] == "formula-conversion" && issue["action"] == "dropped" }),
        "fresh export reports formulas EOSERV has no key for: {json}"
    );
    assert_eq!(
        value["summary"]["total"].as_u64(),
        Some(issues.len() as u64),
        "{json}"
    );
    assert_eq!(read_tree(&copy), before, "source directory was modified");
}

#[test]
fn import_and_export_eoserv_round_trip_a_synthetic_folder() {
    let temp = TempDir::new("synthetic");
    let source = temp.path.join("source");
    fs::create_dir_all(&source).expect("mkdir");
    let shops = b"# Shop information\nVersion = 2\n3.name = Potion Shop\n3.trade = 2,100,50\n";
    fs::write(source.join("shops.ini"), shops).expect("write shops");
    let project = temp.path.join("project");
    let out = temp.path.join("out");
    let loss = temp.path.join("loss.json");

    let output = Command::new(binary())
        .arg("import")
        .arg("eoserv")
        .arg(&source)
        .arg(&project)
        .arg("--loss-json")
        .arg(&loss)
        .output()
        .expect("run import eoserv");
    assert!(
        output.status.success(),
        "import failed:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(project.join("eostudio.toml").is_file());
    assert!(
        !project.join("passthrough").exists(),
        "EOSERV INI files are parsed, not kept as templates"
    );
    let import_json: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&loss).expect("import loss")).expect("json");
    assert_eq!(import_json["mode"], "import");

    let output = Command::new(binary())
        .arg("export")
        .arg("eoserv")
        .arg(&project)
        .arg(&out)
        .arg("--loss-json")
        .arg(&loss)
        .output()
        .expect("run export eoserv");
    assert!(
        output.status.success(),
        "export failed:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let exported = fs::read_to_string(out.join("shops.ini")).expect("exported shops");
    assert!(
        exported.starts_with("# "),
        "export has a format comment: {exported}"
    );
    assert!(exported.contains("Version = 2"), "{exported}");
    assert!(exported.contains("3.name = Potion Shop"), "{exported}");
    assert!(exported.contains("3.trade = 2,100,50"), "{exported}");
    assert!(
        exported.contains("# Potion Shop"),
        "group comment names the shop: {exported}"
    );
    let export_json: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&loss).expect("export loss")).expect("json");
    assert_eq!(export_json["mode"], "export");
}

fn sample_numeric_map() -> Option<Vec<u8>> {
    let server = eostudio_testdata::server()?;
    let bytes = fs::read(server.join("maps/00001.emf")).ok()?;
    Some(bytes)
}

const FIXTURE_EQF: &[u8] = b"// fixture quest\nmain\n{\n\tquestname \"Fixture\"\n\tversion 1\n}\n\nstate begin\n{\n\taction ShowHint(\"hello\")\n\trule Always() goto begin\n}\n";

#[test]
fn eoserv_maps_and_quests_round_trip_byte_identically() {
    let Some(map_bytes) = sample_numeric_map() else {
        eprintln!("skipping: server test data is missing");
        return;
    };
    let temp = TempDir::new("maps-quests");
    let source = temp.path.join("source");
    fs::create_dir_all(source.join("maps")).expect("mkdir maps");
    fs::create_dir_all(source.join("quests")).expect("mkdir quests");
    fs::write(source.join("maps/00001.emf"), &map_bytes).expect("write map");
    fs::write(source.join("quests/00000.eqf"), FIXTURE_EQF).expect("write quest 0");
    fs::write(source.join("quests/00002.eqf"), FIXTURE_EQF).expect("write quest 2");

    let project = temp.path.join("project");
    let out = temp.path.join("out");
    let loss = temp.path.join("loss.json");
    let output = Command::new(binary())
        .arg("import")
        .arg("eoserv")
        .arg(&source)
        .arg(&project)
        .arg("--loss-json")
        .arg(&loss)
        .output()
        .expect("run import eoserv");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "import failed:\n{stdout}\n{stderr}"
    );
    assert!(stdout.contains("maps=1"), "{stdout}");
    assert!(stdout.contains("quests=2"), "{stdout}");
    assert!(
        !stdout.contains("not imported"),
        "no not-imported line should be printed when all files are used:\n{stdout}"
    );
    assert!(project.join("maps").is_dir());
    assert!(project.join("quests").is_dir());

    let output = Command::new(binary())
        .arg("export")
        .arg("eoserv")
        .arg(&project)
        .arg(&out)
        .arg("--loss-json")
        .arg(&loss)
        .output()
        .expect("run export eoserv");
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
        FIXTURE_EQF
    );
    assert_eq!(
        fs::read(out.join("quests/00002.eqf")).expect("exported quest 2"),
        FIXTURE_EQF
    );
    let export_json: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&loss).expect("loss")).expect("json");
    assert!(
        export_json["issues"].as_array().is_some_and(|issues| {
            issues
                .iter()
                .all(|issue| issue["table"] != "maps" && issue["table"] != "quests")
        }),
        "{export_json}"
    );

    let copy = temp.path.join("copy");
    copy_tree(&out, &copy);
    let rt_json = temp.path.join("rt-loss.json");
    let output = Command::new(binary())
        .arg("roundtrip")
        .arg("eoserv")
        .arg(&copy)
        .arg("--loss-json")
        .arg(&rt_json)
        .output()
        .expect("run roundtrip eoserv");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "roundtrip failed:\n{stdout}\n{stderr}"
    );
    assert!(stdout.contains("0 differing/missing/extra"), "{stdout}");
    let rt: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&rt_json).expect("rt loss")).expect("json");
    assert!(
        rt["issues"].as_array().is_some_and(|issues| {
            issues
                .iter()
                .all(|issue| issue["table"] != "maps" && issue["table"] != "quests")
        }),
        "{rt}"
    );
}

#[test]
fn export_eoserv_translates_original_quests_with_deterministic_losses() {
    let temp = TempDir::new("translate");
    let source = temp.path.join("source");
    fs::create_dir_all(source.join("quests")).expect("mkdir");
    let original = b"state Start\n{\n\taction\tEnd()\n}\n";
    fs::write(source.join("quests/00001.txt"), original).expect("write quest");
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

    let out_a = temp.path.join("out-a");
    let out_b = temp.path.join("out-b");
    let loss_a = temp.path.join("loss-a.json");
    let loss_b = temp.path.join("loss-b.json");
    for (out, loss) in [(&out_a, &loss_a), (&out_b, &loss_b)] {
        let output = Command::new(binary())
            .arg("export")
            .arg("eoserv")
            .arg(&project)
            .arg(out)
            .arg("--loss-json")
            .arg(loss)
            .output()
            .expect("run export eoserv");
        assert!(
            output.status.success(),
            "export failed:\n{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let quest_a = fs::read(out_a.join("quests/00001.eqf")).expect("translated quest");
    let quest_b = fs::read(out_b.join("quests/00001.eqf")).expect("translated quest");
    assert_eq!(quest_a, quest_b, "translation is deterministic");
    let text = String::from_utf8_lossy(&quest_a);
    assert!(text.contains("state begin"), "{text}");
    assert!(text.contains("state Start"), "{text}");
    let json_a = fs::read_to_string(&loss_a).expect("loss a");
    let json_b = fs::read_to_string(&loss_b).expect("loss b");
    assert_eq!(json_a, json_b, "loss report is deterministic");
    let value: serde_json::Value = serde_json::from_str(&json_a).expect("json");
    assert_eq!(value["result"], "loss", "{value}");
    let issues = value["issues"].as_array().expect("issues");
    let begin = issues
        .iter()
        .find(|issue| issue["code"] == "begin-state-added")
        .unwrap_or_else(|| panic!("no begin-state-added issue: {json_a}"));
    assert_eq!(begin["file"], "quests/00001.eqf", "{json_a}");
    assert_eq!(begin["line"], 1, "{json_a}");
    assert_eq!(begin["table"], "quests", "{json_a}");
}
