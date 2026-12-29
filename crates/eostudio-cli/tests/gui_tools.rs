//! Integration tests for the `gui-check` command.

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |duration| duration.as_nanos());
        let path = std::env::temp_dir().join(format!(
            "eostudio-gui-{label}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create temp folder");
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_eostudio-cli")
}

#[test]
fn gui_check_reads_a_project_folder_and_strict_reports_findings() {
    let temp = TempDir::new("check");
    let screens = temp.0.join("gui").join("screens");
    fs::create_dir_all(&screens).expect("create screens folder");
    fs::write(
        screens.join("demo.toml"),
        r##"key = "demo"
name = "Demo"
kind = "screen"
rect = [0, 0, 640, 480]
layer = 200

[[element]]
id = "broken-picture"
name = "Broken"
kind = "image"
rect = [0, 0, 10, 10]
sprite = "missing.sprite"
"##,
    )
    .expect("write screen");

    let output = Command::new(binary())
        .args(["gui-check", "--no-bitmaps", "--strict"])
        .arg(&temp.0)
        .output()
        .expect("run gui-check");
    assert!(
        !output.status.success(),
        "strict mode should fail on findings"
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("gui-check"), "{stdout}");
    assert!(stdout.contains("broken-picture"), "{stdout}");
    assert!(stdout.contains("missing-sprite"), "{stdout}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("finding"), "{stderr}");

    let output = Command::new(binary())
        .args(["gui-check", "--no-bitmaps"])
        .arg(&temp.0)
        .output()
        .expect("run gui-check");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("summary:"));
}

#[test]
fn gui_check_reports_a_parse_error_for_a_broken_file() {
    let temp = TempDir::new("parse");
    let screens = temp.0.join("gui").join("screens");
    fs::create_dir_all(&screens).expect("create screens folder");
    fs::write(screens.join("demo.toml"), "not = [valid").expect("write bad screen");
    let output = Command::new(binary())
        .args(["gui-check", "--no-bitmaps"])
        .arg(&temp.0)
        .output()
        .expect("run gui-check");
    assert!(!output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("parse error"), "{stdout}");
    assert!(stdout.contains("demo.toml"), "{stdout}");
}
