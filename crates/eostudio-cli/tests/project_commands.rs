//! Integration tests for `new` and the Vanilla round trip.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use eostudio_core::idlock::{GIT_CONFIG_DRIVER_KEY, GIT_CONFIG_DRIVER_VALUE};
use eostudio_core::project::{NativeFs, Project, project_gitattributes};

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
            "eostudio-cli-{label}-{}-{nanos}-{counter}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create temp test directory");
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn git_available() -> bool {
    Command::new("git")
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success())
}

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_eostudio-cli")
}

#[test]
fn new_creates_project_files_and_configures_git_when_available() {
    let temp = TempDir::new("new");
    let project = temp.path.join("project");
    let output = Command::new(binary())
        .arg("new")
        .arg(&project)
        .args(["--preset", "0.0.28", "--name", "Harbor"])
        .output()
        .expect("run eostudio-cli new");
    assert!(
        output.status.success(),
        "new failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let manifest = fs::read_to_string(project.join("eostudio.toml")).expect("manifest");
    assert!(manifest.contains("name = \"Harbor\""), "{manifest}");
    assert!(manifest.contains("preset = \"0.0.28\""), "{manifest}");
    assert!(!manifest.contains("target_game_version"), "{manifest}");
    assert!(manifest.contains("[targets]"), "{manifest}");
    for target in ["client", "vanilla", "eoserv", "deep", "reoserv"] {
        assert!(
            manifest.contains(&format!("[targets.{target}]")),
            "missing default target {target}: {manifest}"
        );
    }
    for table in [
        "items",
        "npcs",
        "spells",
        "classes",
        "shops",
        "skill_masters",
        "drops",
        "inns",
        "talk",
    ] {
        assert!(
            project.join(format!("schema/{table}.toml")).is_file(),
            "missing schema/{table}.toml"
        );
    }
    assert!(project.join(".gitignore").is_file());
    let attributes = fs::read_to_string(project.join(".gitattributes")).expect("gitattributes");
    assert_eq!(attributes, project_gitattributes());
    assert!(attributes.contains("ids.lock.toml merge=eostudio-ids"));
    assert!(attributes.contains("gfx/**/*.png filter=lfs diff=lfs merge=lfs -text"));
    assert!(attributes.contains("* text=auto eol=lf"));

    if git_available() {
        assert!(project.join(".git").is_dir(), "git init was not run");
        let driver = Command::new("git")
            .args([
                "-C",
                project.to_str().unwrap(),
                "config",
                "--local",
                GIT_CONFIG_DRIVER_KEY,
            ])
            .output()
            .expect("git config");
        assert!(driver.status.success());
        assert_eq!(
            String::from_utf8_lossy(&driver.stdout).trim(),
            GIT_CONFIG_DRIVER_VALUE
        );
    } else {
        eprintln!("skipping git assertions: git is not on PATH");
    }

    // A non-empty directory is refused.
    let occupied = temp.path.join("occupied");
    fs::create_dir_all(&occupied).unwrap();
    fs::write(occupied.join("keep.txt"), b"x").unwrap();
    let refused = Command::new(binary())
        .arg("new")
        .arg(&occupied)
        .output()
        .expect("run eostudio-cli new on non-empty");
    assert!(
        !refused.status.success(),
        "new should refuse a non-empty dir"
    );
}

fn read_tree(root: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        let mut entries: Vec<PathBuf> = fs::read_dir(dir)
            .expect("read directory")
            .map(|entry| entry.expect("entry").path())
            .collect();
        entries.sort();
        for path in entries {
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                let relative = path
                    .strip_prefix(root)
                    .unwrap()
                    .components()
                    .map(|part| part.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/");
                out.insert(relative, fs::read(&path).expect("read file"));
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

#[test]
fn roundtrip_vanilla_server_reports_every_file_identical() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!(
            "skipping roundtrip_vanilla_server_reports_every_file_identical: test data is missing"
        );
        return;
    };
    let output = Command::new(binary())
        .args(["roundtrip", "vanilla"])
        .arg(&server)
        .output()
        .expect("run eostudio-cli roundtrip");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "roundtrip failed:\nstdout tail:\n{}\nstderr:\n{stderr}",
        stdout.lines().rev().take(20).collect::<Vec<_>>().join("\n")
    );
    assert!(
        stdout.contains("0 differing/missing/extra"),
        "roundtrip summary did not report all files identical:\n{stdout}"
    );
    // Every source file appears with an identical status.
    let mut count = 0usize;
    let mut walk = |dir: &Path| {
        fn visit(dir: &Path, count: &mut usize) {
            for entry in fs::read_dir(dir).expect("read source dir") {
                let path = entry.expect("entry").path();
                if path.is_dir() {
                    visit(&path, count);
                } else {
                    *count += 1;
                }
            }
        }
        visit(dir, &mut count);
    };
    walk(&server);
    let identical = stdout
        .lines()
        .filter(|line| line.ends_with("| identical |"))
        .count();
    assert_eq!(
        identical, count,
        "roundtrip table should list every source file as identical"
    );
}

#[test]
fn import_save_load_save_on_disk_rewrites_nothing() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping import_save_load_save_on_disk_rewrites_nothing: test data is missing");
        return;
    };
    let temp = TempDir::new("disk-save");
    let project_dir = temp.path.join("project");
    let output = Command::new(binary())
        .arg("import")
        .args(["vanilla"])
        .arg(&server)
        .arg(&project_dir)
        .args(["--preset", "0.0.28"])
        .output()
        .expect("run eostudio-cli import");
    assert!(
        output.status.success(),
        "import failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let before_bytes = read_tree(&project_dir);
    let before_times: BTreeMap<String, SystemTime> = read_tree(&project_dir)
        .keys()
        .map(|relative| {
            (
                relative.clone(),
                fs::metadata(project_dir.join(relative))
                    .expect("metadata")
                    .modified()
                    .expect("modified"),
            )
        })
        .collect();
    let root = project_dir.to_string_lossy().into_owned();
    let mut project = Project::load(&NativeFs, &root).expect("load project");
    project.save(&NativeFs, &root).expect("save project");
    let after_bytes = read_tree(&project_dir);
    assert_eq!(before_bytes, after_bytes, "load -> save changed file bytes");
    for (relative, before) in before_times {
        let after = fs::metadata(project_dir.join(&relative))
            .expect("metadata")
            .modified()
            .expect("modified");
        assert_eq!(before, after, "load -> save rewrote {relative}");
    }

    let baseline_export_dir = temp.path.join("export-lf");
    let output = Command::new(binary())
        .args(["export", "vanilla"])
        .arg(&project_dir)
        .arg(&baseline_export_dir)
        .output()
        .expect("run eostudio-cli export vanilla");
    assert!(
        output.status.success(),
        "baseline export failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let baseline_export = read_tree(&baseline_export_dir);

    // Simulate a CRLF checkout on Windows: every TOML file in the project gets
    // CRLF line endings. Opening, saving and exporting must leave it unchanged
    // and produce the same exported bytes.
    for (relative, bytes) in &before_bytes {
        if !relative.ends_with(".toml") {
            continue;
        }
        let text = String::from_utf8(bytes.clone()).expect("UTF-8 project TOML");
        if text.contains("\r\n") {
            continue;
        }
        fs::write(project_dir.join(relative), text.replace('\n', "\r\n"))
            .expect("write CRLF project file");
    }
    let crlf_bytes = read_tree(&project_dir);
    let crlf_times: BTreeMap<String, SystemTime> = crlf_bytes
        .keys()
        .map(|relative| {
            (
                relative.clone(),
                fs::metadata(project_dir.join(relative))
                    .expect("metadata")
                    .modified()
                    .expect("modified"),
            )
        })
        .collect();
    let root = project_dir.to_string_lossy().into_owned();
    let mut crlf_project = Project::load(&NativeFs, &root).expect("load CRLF project");
    assert!(!crlf_project.is_dirty(), "a CRLF checkout opens clean");
    crlf_project
        .save(&NativeFs, &root)
        .expect("save CRLF project");
    assert_eq!(
        read_tree(&project_dir),
        crlf_bytes,
        "load -> save changed a CRLF checkout"
    );
    for (relative, before) in crlf_times {
        let after = fs::metadata(project_dir.join(&relative))
            .expect("metadata")
            .modified()
            .expect("modified");
        assert_eq!(before, after, "load -> save rewrote CRLF {relative}");
    }
    let export_dir = temp.path.join("export");
    let output = Command::new(binary())
        .args(["export", "vanilla"])
        .arg(&project_dir)
        .arg(&export_dir)
        .output()
        .expect("run eostudio-cli export vanilla");
    assert!(
        output.status.success(),
        "export failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let crlf_export = read_tree(&export_dir);
    let differing: Vec<&String> = baseline_export
        .keys()
        .chain(crlf_export.keys())
        .filter(|path| baseline_export.get(*path) != crlf_export.get(*path))
        .collect();
    assert!(
        differing.is_empty(),
        "exporting a CRLF checkout changed the exported bytes: {differing:?}"
    );
}

#[test]
fn new_always_sets_up_git_lfs_and_rejects_the_removed_flag() {
    let temp = TempDir::new("new-lfs");
    let project = temp.path.join("project");
    let output = Command::new(binary())
        .arg("new")
        .arg(&project)
        .args(["--preset", "0.0.28"])
        .output()
        .expect("run eostudio-cli new");
    assert!(
        output.status.success(),
        "new failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let attributes = fs::read_to_string(project.join(".gitattributes")).expect("gitattributes");
    assert_eq!(attributes, project_gitattributes());
    assert!(attributes.contains("ids.lock.toml merge=eostudio-ids"));
    assert!(attributes.contains("gfx/**/*.png filter=lfs diff=lfs merge=lfs -text"));
    assert!(attributes.contains("* text=auto eol=lf"));
    let rejected = Command::new(binary())
        .arg("new")
        .arg(temp.path.join("other"))
        .arg("--lfs")
        .output()
        .expect("run eostudio-cli new --lfs");
    assert!(!rejected.status.success(), "--lfs option was removed");
}

#[test]
fn roundtrip_client_reports_every_file_identical() {
    let Some(client) = eostudio_testdata::client() else {
        eprintln!("skipping roundtrip_client_reports_every_file_identical: test data is missing");
        return;
    };
    let output = Command::new(binary())
        .args(["roundtrip", "client"])
        .arg(&client)
        .output()
        .expect("run eostudio-cli roundtrip client");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "client roundtrip failed:\nstdout tail:\n{}\nstderr:\n{stderr}",
        stdout.lines().rev().take(20).collect::<Vec<_>>().join("\n")
    );
    assert!(
        stdout.contains("0 differing/missing/extra"),
        "client roundtrip summary did not report all files identical:\n{stdout}"
    );
    assert!(
        stdout.contains("| config/setup.ini | skipped (not tracked) |"),
        "client roundtrip did not mark setup.ini as skipped:\n{stdout}"
    );
    assert!(
        stdout.contains("15580 bitmaps identical"),
        "client roundtrip did not verify all EGF bitmaps:\n{stdout}"
    );
}

#[test]
fn import_client_into_server_project_reports_pub_differences_without_changing_records() {
    let Some(root) = eostudio_testdata::path() else {
        eprintln!(
            "skipping import_client_into_server_project_reports_pub_differences_without_changing_records: test data is missing"
        );
        return;
    };
    let server = root.join("server");
    let client = root.join("client");
    if !server.is_dir() || !client.is_dir() {
        eprintln!("skipping: server or client test data is missing");
        return;
    }
    let temp = TempDir::new("server-client");
    let project = temp.path.join("project");
    let imported_server = Command::new(binary())
        .arg("import")
        .args(["vanilla"])
        .arg(&server)
        .arg(&project)
        .args(["--preset", "0.0.28"])
        .output()
        .expect("run eostudio-cli import vanilla");
    assert!(
        imported_server.status.success(),
        "server import failed:\n{}\n{}",
        String::from_utf8_lossy(&imported_server.stdout),
        String::from_utf8_lossy(&imported_server.stderr)
    );
    let before = read_tree(&project);

    let imported_client = Command::new(binary())
        .arg("import")
        .args(["client"])
        .arg(&client)
        .arg(&project)
        .output()
        .expect("run eostudio-cli import client");
    let stdout = String::from_utf8_lossy(&imported_client.stdout);
    let stderr = String::from_utf8_lossy(&imported_client.stderr);
    assert!(
        imported_client.status.success(),
        "client import failed:\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    assert!(
        stdout.contains("client 483 records, project 490 records"),
        "items difference was not reported:\n{stdout}"
    );
    assert!(stdout.contains("project unchanged"), "{stdout}");
    assert!(
        stdout.contains("skipped config/setup.ini (per-user client configuration, not tracked)"),
        "setup.ini skip was not reported:\n{stdout}"
    );

    // Records, manifest and id lock are unchanged by the non-empty pub comparisons.
    let after = read_tree(&project);
    for table in [
        "items",
        "npcs",
        "spells",
        "classes",
        "shops",
        "skill_masters",
        "drops",
        "inns",
        "talk",
    ] {
        let prefix = format!("{table}/");
        let before_files: BTreeMap<_, _> = before
            .iter()
            .filter(|(path, _)| path.starts_with(&prefix))
            .collect();
        let after_files: BTreeMap<_, _> = after
            .iter()
            .filter(|(path, _)| path.starts_with(&prefix))
            .collect();
        assert_eq!(before_files, after_files, "table {table} changed");
    }
    assert_eq!(before.get("eostudio.toml"), after.get("eostudio.toml"));
    assert_eq!(before.get("ids.lock.toml"), after.get("ids.lock.toml"));
    assert!(
        after.contains_key("passthrough/server/pub/dbb001.ebf"),
        "server passthrough should be under passthrough/server/"
    );
    assert!(
        after.contains_key("passthrough/client/sfx/sfx001.wav"),
        "client passthrough should be under passthrough/client/"
    );
    assert!(
        !after.contains_key("client/config/setup.ini")
            && !after.contains_key("client/config/_meta.toml")
            && !after.contains_key("passthrough/client/config/setup.ini"),
        "setup.ini must not be stored in the project"
    );
    assert!(
        !after
            .keys()
            .any(|path| path.starts_with("passthrough/client/config/")),
        "config/ setup.ini must not be stored in passthrough"
    );
}
