//! CLI tests for `schema-update` (Project > Update schemas from preset).

use std::fs;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use eostudio_core::project::{NativeFs, Project};

static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

struct TempDir {
    path: std::path::PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |duration| duration.as_nanos());
        let counter = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "eostudio-cli-schema-update-{label}-{}-{nanos}-{counter}",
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

fn legacy_project(dir: &std::path::Path) {
    let root = dir.to_string_lossy().into_owned();
    let mut project = Project::from_preset("0.3.x", "CLI Schema Update", "0.3.x").expect("preset");
    let mut items = project.schema("items").expect("items schema").clone();
    items
        .enums
        .get_mut("ItemType")
        .expect("ItemType")
        .attrs
        .clear();
    let source = items.to_toml().into_bytes();
    project.schemas.insert("items".to_owned(), items);
    project.schema_files.insert("items".to_owned(), source);
    project.save(&NativeFs, &root).expect("save project");
}

#[test]
fn cli_schema_update_dry_run_and_apply() {
    let temp = TempDir::new("cli");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&project_dir).expect("project dir");
    legacy_project(&project_dir);

    let dry = Command::new(binary())
        .args(["schema-update"])
        .arg(&project_dir)
        .arg("--dry-run")
        .output()
        .expect("run schema-update --dry-run");
    assert!(
        dry.status.success(),
        "dry run failed:\n{}\n{}",
        String::from_utf8_lossy(&dry.stdout),
        String::from_utf8_lossy(&dry.stderr)
    );
    let stdout = String::from_utf8_lossy(&dry.stdout);
    assert!(
        stdout.contains("Add attribute") && stdout.contains("[x]"),
        "plan lists additive attributes: {stdout}"
    );
    assert!(
        stdout.contains("dry run") && stdout.contains("project not modified"),
        "dry-run summary: {stdout}"
    );
    let root = project_dir.to_string_lossy().into_owned();
    let unchanged = Project::load(&NativeFs, &root).expect("load after dry run");
    assert!(
        unchanged
            .schema("items")
            .unwrap()
            .enum_def("ItemType")
            .unwrap()
            .attrs
            .is_empty(),
        "dry run did not modify the project"
    );

    let apply = Command::new(binary())
        .args(["schema-update"])
        .arg(&project_dir)
        .output()
        .expect("run schema-update");
    assert!(
        apply.status.success(),
        "apply failed:\n{}\n{}",
        String::from_utf8_lossy(&apply.stdout),
        String::from_utf8_lossy(&apply.stderr)
    );
    let stdout = String::from_utf8_lossy(&apply.stdout);
    assert!(stdout.contains("applied"), "apply summary: {stdout}");
    let updated = Project::load(&NativeFs, &root).expect("load after apply");
    let target = eostudio_core::schema::presets::load_table("0.3.x", "items").expect("preset");
    assert_eq!(
        updated.schema("items").unwrap().to_toml(),
        target.to_toml(),
        "items schema updated to the preset"
    );
}
