//! Integration tests for `eostudio-cli export client-drawing`.

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use eostudio_core::client_tables::ClientTables;
use eostudio_formats::client_drawing::read_toml;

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
            "eostudio-cli-drawing-{label}-{}-{nanos}-{counter}",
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

#[test]
fn export_client_drawing_writes_all_formats_and_changed_only() {
    let temp = TempDir::new("export");
    let project = temp.path.join("project");
    let output = Command::new(binary())
        .arg("new")
        .arg(&project)
        .args(["--preset", "0.3.x", "--name", "Drawing"])
        .output()
        .expect("run new");
    assert!(
        output.status.success(),
        "new failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let table_path = project.join("gfx/client_tables.toml");
    let text = fs::read_to_string(&table_path).expect("read project client tables");
    let edited = text.replace("id = 11, x = -15, y = -9", "id = 11, x = -33, y = -9");
    assert_ne!(text, edited);
    fs::write(&table_path, edited).expect("write edited client tables");

    let all_dir = temp.path.join("all");
    let output = Command::new(binary())
        .args(["export", "client-drawing"])
        .arg(&project)
        .arg(&all_dir)
        .args(["--format", "all"])
        .output()
        .expect("run export client-drawing");
    assert!(
        output.status.success(),
        "export failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    for file in [
        "client_drawing.json",
        "client_drawing.ini",
        "client_drawing.toml",
        "client_drawing.h",
        "client_drawing.rs",
    ] {
        assert!(all_dir.join(file).is_file(), "missing {file}");
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("client_drawing.json"));
    assert!(stdout.contains("client_drawing.rs"));

    let changed_dir = temp.path.join("changed");
    let output = Command::new(binary())
        .args(["export", "client-drawing"])
        .arg(&project)
        .arg(&changed_dir)
        .args(["--format", "toml", "--changed-only", "--categories", "npcs"])
        .output()
        .expect("run changed-only export");
    assert!(
        output.status.success(),
        "changed-only export failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let changed = fs::read_to_string(changed_dir.join("client_drawing.toml"))
        .expect("read changed-only TOML");
    assert!(changed.contains("x = -33"), "{changed}");
    assert!(!changed.contains("weapon"), "{changed}");
    let parsed: ClientTables = read_toml(&changed).expect("parse changed-only TOML");
    let mut expected = ClientTables::defaults_03x();
    expected.npc[10].x = -33;
    assert_eq!(parsed, expected);

    let bad = Command::new(binary())
        .args(["export", "client-drawing"])
        .arg(&project)
        .arg(temp.path.join("bad"))
        .args(["--format", "yaml"])
        .output()
        .expect("run bad export");
    assert!(!bad.status.success());
}

#[test]
fn export_client_drawing_default_is_json() {
    let temp = TempDir::new("json");
    let project = temp.path.join("project");
    let output = Command::new(binary())
        .arg("new")
        .arg(&project)
        .args(["--preset", "0.3.x", "--name", "Drawing"])
        .output()
        .expect("run new");
    assert!(output.status.success());
    let out_dir = temp.path.join("out");
    let output = Command::new(binary())
        .args(["export", "client-drawing"])
        .arg(&project)
        .arg(&out_dir)
        .output()
        .expect("run export");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = fs::read_to_string(out_dir.join("client_drawing.json")).expect("JSON export");
    assert!(text.contains("\"preset\": \"0.3.x\""));
    assert!(text.contains("\"format_version\": 1"));
}
