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
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../etheos/data");
    path.is_dir().then_some(path)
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
    assert_eq!(value["result"], "ok", "{json}");
    assert_eq!(value["summary"]["total"], 0, "{json}");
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
    assert!(project.join("passthrough/eoserv/shops.ini").is_file());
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
    assert_eq!(
        fs::read(out.join("shops.ini")).expect("exported shops"),
        shops
    );
    let export_json: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&loss).expect("export loss")).expect("json");
    assert_eq!(export_json["mode"], "export");
}
