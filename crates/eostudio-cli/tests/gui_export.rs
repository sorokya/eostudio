//! CLI `gui-export` tests.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn temp_dir(label: &str) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!(
        "eostudio-gui-export-{label}-{}-{nanos}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn gui_export_builtin_json_writes_the_export_folder() {
    let dir = temp_dir("json");
    let out = dir.join("out");
    let status = Command::new(env!("CARGO_BIN_EXE_eostudio-cli"))
        .args(["gui-export", "--builtin"])
        .arg(&out)
        .args(["--format", "json"])
        .output()
        .expect("run cli");
    assert!(
        status.status.success(),
        "{}",
        String::from_utf8_lossy(&status.stderr)
    );
    for name in [
        "gui.json",
        "gui.schema.json",
        "gui.xsd",
        "GUIDE.md",
        "LICENSE.txt",
        "example/index.html",
        "example/viewer.js",
        "example/gui.js",
    ] {
        assert!(out.join(name).is_file(), "missing {name}");
    }
    assert!(out.join("gui.json").is_file());
    // Second run gives the same bytes.
    let out2 = dir.join("out2");
    let status = Command::new(env!("CARGO_BIN_EXE_eostudio-cli"))
        .args(["gui-export", "--builtin"])
        .arg(&out2)
        .args(["--format", "json"])
        .output()
        .expect("run cli again");
    assert!(status.status.success());
    assert_eq!(
        fs::read(out.join("gui.json")).expect("first"),
        fs::read(out2.join("gui.json")).expect("second")
    );
    let value: serde_json::Value =
        serde_json::from_slice(&fs::read(out.join("gui.json")).expect("read gui.json"))
            .expect("parse gui.json");
    let kinds: Vec<&str> = value["pictures"]
        .as_object()
        .expect("pictures")
        .values()
        .filter_map(|picture| picture["kind"].as_str())
        .collect();
    assert!(kinds.contains(&"figure"), "figures are exported");
    assert!(
        kinds.contains(&"item-icon"),
        "sample item pictures are always exported"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn gui_export_builtin_xml_and_pictures_with_real_client_data() {
    let Some(testdata) = eostudio_testdata::path() else {
        println!("skipping CLI gui-export real data test: test data is missing");
        return;
    };
    let client = testdata.join("client-0.3.29k");
    if !client.is_dir() {
        println!("skipping CLI gui-export real data test: client-0.3.29k is missing");
        return;
    }
    let dir = temp_dir("xml");
    let out = dir.join("out");
    let status = Command::new(env!("CARGO_BIN_EXE_eostudio-cli"))
        .args(["gui-export", "--builtin"])
        .arg(&out)
        .args([
            "--format",
            "xml",
            "--pictures",
            "parts",
            "--include-pictures",
            "--client",
        ])
        .arg(&client)
        .output()
        .expect("run cli");
    assert!(
        status.status.success(),
        "{}",
        String::from_utf8_lossy(&status.stderr)
    );
    assert!(out.join("gui/shared.xml").is_file());
    assert!(out.join("gui/shop.xml").is_file());
    assert!(!out.join("gui.json").exists());
    let sprite_count = fs::read_dir(out.join("sprites"))
        .expect("sprites folder")
        .count();
    assert!(sprite_count > 10, "expected real sprite PNGs");
    let picture_count = fs::read_dir(out.join("pictures"))
        .expect("pictures folder")
        .count();
    assert!(picture_count > 0, "expected real sample picture PNGs");
    let stdout = String::from_utf8_lossy(&status.stdout);
    assert!(
        stdout.contains("picture files ("),
        "picture file count and size are shown: {stdout}"
    );
    // Real text words came from dat006.edf.
    let shared = fs::read_to_string(out.join("gui/shared.xml")).expect("shared XML");
    assert!(
        shared.contains("See Inventory") || shared.contains("Buy Item") || shared.contains("Shop")
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn gui_export_accepts_the_0_0_28_preset() {
    let dir = temp_dir("preset-0028");
    let out = dir.join("out");
    let status = Command::new(env!("CARGO_BIN_EXE_eostudio-cli"))
        .args(["gui-export", "--builtin"])
        .arg(&out)
        .args(["--preset", "0.0.28", "--previews"])
        .output()
        .expect("run cli");
    assert!(
        status.status.success(),
        "{}",
        String::from_utf8_lossy(&status.stderr)
    );
    let json = fs::read_to_string(out.join("gui.json")).expect("read gui.json");
    let value: serde_json::Value = serde_json::from_str(&json).expect("JSON");
    assert_eq!(value["screens"].as_object().expect("screens").len(), 59);
    assert!(out.join("GUIDE.md").is_file());
    assert!(out.join("read_export.py").is_file());
    let stdout = String::from_utf8_lossy(&status.stdout);
    assert!(stdout.contains("exported 59 screens"), "{stdout}");
    let _ = fs::remove_dir_all(&dir);
}
