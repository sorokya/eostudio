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

#[test]
fn gui_compare_does_not_worsen_past_baseline() {
    let Some(testdata) = eostudio_testdata::path() else {
        eprintln!("skipping gui_compare_does_not_worsen_past_baseline: test data missing");
        return;
    };
    let reference = testdata
        .parent()
        .expect("testdata has a parent")
        .join("gui-reference");
    let gfx = testdata.join("client-0.3.29k/gfx");
    if !reference.join("index.json").is_file() || !gfx.is_dir() {
        eprintln!(
            "skipping gui_compare_does_not_worsen_past_baseline: {} or {} missing",
            reference.display(),
            gfx.display()
        );
        return;
    }
    let temp = TempDir::new("compare");
    let output = Command::new(binary())
        .args(["gui-compare"])
        .arg(&reference)
        .arg("--gfx")
        .arg(&gfx)
        .arg("--out")
        .arg(&temp.0)
        .output()
        .expect("run gui-compare");
    assert!(
        output.status.success(),
        "gui-compare failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let report_path = temp.0.join("report.json");
    let report: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&report_path).expect("read report.json"))
            .expect("valid report.json");
    assert!(
        report["missing_previews"]
            .as_array()
            .is_some_and(Vec::is_empty),
        "missing previews: {}",
        report["missing_previews"]
    );
    let captures = report["captures"].as_array().expect("captures array");
    assert_eq!(captures.len(), 469, "reference capture count changed");
    // Small baseline table: (screen, max reference-only, max model-only, minimum pixel share).
    // Every screen not in this table must have no differences and a 100% pixel share.
    let baseline = [
        ("barber", 3usize, 0usize, 0.9791f64),
        ("chest", 2, 0, 0.9485),
        ("crafter", 0, 0, 0.9972),
        ("hotkeys", 0, 0, 0.9916),
        ("inventory-tooltip", 0, 0, 0.9978),
        ("learn", 8, 0, 0.9782),
        ("main", 0, 2, 0.9701),
        ("memo", 1, 0, 0.9778),
        ("paperdoll", 0, 0, 0.9887),
        ("quest", 4, 0, 0.9681),
        ("report", 2, 0, 0.9773),
        ("trade", 8, 0, 0.9652),
    ];
    let mut per_screen: std::collections::BTreeMap<&str, (usize, usize, f64)> =
        std::collections::BTreeMap::new();
    for capture in captures {
        let screen = capture["screen"].as_str().expect("screen");
        let entry = per_screen.entry(screen).or_insert((0, 0, 1.0));
        entry.0 += capture["reference_only"].as_u64().expect("reference_only") as usize;
        entry.1 += capture["model_only"].as_u64().expect("model_only") as usize;
        let share = capture["pixel_share"].as_f64().expect("pixel_share");
        entry.2 = entry.2.min(share);
    }
    for (screen, (reference_only, model_only, pixel_share)) in &per_screen {
        let (_, max_ref, max_model, floor) = baseline
            .iter()
            .copied()
            .find(|(name, ..)| name == screen)
            .unwrap_or((*screen, 0, 0, 1.0 - 1e-9));
        assert!(
            *reference_only <= max_ref,
            "{screen}: reference-only {reference_only} worse than baseline {max_ref}"
        );
        assert!(
            *model_only <= max_model,
            "{screen}: model-only {model_only} worse than baseline {max_model}"
        );
        assert!(
            *pixel_share + 1e-12 >= floor,
            "{screen}: pixel share {pixel_share:.6} worse than baseline {floor:.6}"
        );
    }
    let total_ref: usize = per_screen.values().map(|entry| entry.0).sum();
    let total_model: usize = per_screen.values().map(|entry| entry.1).sum();
    assert!(total_ref <= 28, "reference-only total {total_ref} > 28");
    assert!(total_model <= 2, "model-only total {total_model} > 2");

    // The comparison document must keep a table row for every recording.
    let docs = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/gui/comparison.md");
    let comparison = fs::read_to_string(&docs)
        .unwrap_or_else(|error| panic!("reading {}: {error}", docs.display()));
    for capture in captures {
        let file = capture["file"].as_str().expect("file");
        let stem = file.trim_end_matches(".json");
        assert!(
            comparison.contains(&format!("`{stem}`")),
            "comparison.md is missing recording `{stem}`"
        );
    }
}

#[test]
fn gui_compare_028_does_not_worsen_past_baseline() {
    let Some(testdata) = eostudio_testdata::path() else {
        eprintln!("skipping gui_compare_028_does_not_worsen_past_baseline: test data missing");
        return;
    };
    let reference = testdata
        .parent()
        .expect("testdata has a parent")
        .join("gui-reference-0.0.28");
    let gfx = testdata.join("client/gfx");
    if !reference.join("index.json").is_file() || !gfx.is_dir() {
        eprintln!(
            "skipping gui_compare_028_does_not_worsen_past_baseline: {} or {} missing",
            reference.display(),
            gfx.display()
        );
        return;
    }
    let temp = TempDir::new("compare-028");
    let output = Command::new(binary())
        .args(["gui-compare", "--preset", "0.0.28"])
        .arg(&reference)
        .arg("--gfx")
        .arg(&gfx)
        .arg("--out")
        .arg(&temp.0)
        .output()
        .expect("run gui-compare 0.0.28");
    assert!(
        output.status.success(),
        "gui-compare 0.0.28 failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let report_path = temp.0.join("report.json");
    let report: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&report_path).expect("read report.json"))
            .expect("valid report.json");
    assert!(
        report["missing_previews"]
            .as_array()
            .is_some_and(Vec::is_empty),
        "missing previews: {}",
        report["missing_previews"]
    );
    let captures = report["captures"].as_array().expect("captures array");
    assert_eq!(
        captures.len(),
        405,
        "0.0.28 reference capture count changed"
    );
    // Small baseline table: (screen, max reference-only, max model-only, minimum pixel share).
    // Every screenshot not in this table must have no differences and a 100% pixel share.
    let baseline = [
        ("account-name-grid", 0usize, 4usize, 0.9979f64),
        ("create-account", 0, 60, 0.9884),
        ("input-form", 152, 152, 0.6952),
        ("large-message-box", 39, 39, 0.7407),
        ("login", 0, 16, 0.9963),
        ("message-box", 18, 18, 0.8043),
        ("quest", 4, 0, 0.9681),
    ];
    let mut per_screen: std::collections::BTreeMap<&str, (usize, usize, f64)> =
        std::collections::BTreeMap::new();
    for capture in captures {
        let screen = capture["screen"].as_str().expect("screen");
        let entry = per_screen.entry(screen).or_insert((0, 0, 1.0));
        entry.0 += capture["reference_only"].as_u64().expect("reference_only") as usize;
        entry.1 += capture["model_only"].as_u64().expect("model_only") as usize;
        let share = capture["pixel_share"].as_f64().expect("pixel_share");
        entry.2 = entry.2.min(share);
    }
    for (screen, (reference_only, model_only, pixel_share)) in &per_screen {
        let (_, max_ref, max_model, floor) = baseline
            .iter()
            .copied()
            .find(|(name, ..)| name == screen)
            .unwrap_or((*screen, 0, 0, 1.0 - 1e-9));
        assert!(
            *reference_only <= max_ref,
            "0.0.28 {screen}: reference-only {reference_only} worse than baseline {max_ref}"
        );
        assert!(
            *model_only <= max_model,
            "0.0.28 {screen}: model-only {model_only} worse than baseline {max_model}"
        );
        assert!(
            *pixel_share + 1e-12 >= floor,
            "0.0.28 {screen}: pixel share {pixel_share:.6} worse than baseline {floor:.6}"
        );
    }
    let total_ref: usize = per_screen.values().map(|entry| entry.0).sum();
    let total_model: usize = per_screen.values().map(|entry| entry.1).sum();
    assert!(
        total_ref <= 213,
        "0.0.28 reference-only total {total_ref} > 213"
    );
    assert!(
        total_model <= 289,
        "0.0.28 model-only total {total_model} > 289"
    );

    let docs = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/gui/comparison.md");
    let comparison = fs::read_to_string(&docs)
        .unwrap_or_else(|error| panic!("reading {}: {error}", docs.display()));
    for capture in captures {
        let file = capture["file"].as_str().expect("file");
        let stem = file.trim_end_matches(".json");
        assert!(
            comparison.contains(&format!("`{stem}`")),
            "comparison.md is missing 0.0.28 recording `{stem}`"
        );
    }
}
