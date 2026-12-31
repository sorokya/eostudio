//! Imports only take files EO Studio parses; unknown files are reported, never
//! copied. Old projects with files under `passthrough/` keep opening and
//! building without losing or rewriting them.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use eostudio_core::keys::Key;
use eostudio_core::project::{NativeFs, Project};
use eostudio_core::record::{Value, default_record, refs_to_ids};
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
            "eostudio-cli-private-{label}-{}-{nanos}-{counter}",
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

fn run(args: &[&str]) -> Output {
    Command::new(binary())
        .args(args)
        .output()
        .expect("run eostudio-cli")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn write_file(root: &Path, relative: &str, bytes: &[u8]) {
    let path = root.join(relative);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent folder");
    }
    fs::write(path, bytes).expect("write fixture file");
}

fn read_tree(root: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for entry in fs::read_dir(dir).expect("read tree") {
            let path = entry.expect("tree entry").path();
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                let relative = path.strip_prefix(root).expect("relative path");
                let key = relative
                    .components()
                    .map(|part| part.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/");
                out.insert(key, fs::read(&path).expect("read fixture"));
            }
        }
    }
    let mut out = BTreeMap::new();
    if root.is_dir() {
        walk(root, root, &mut out);
    }
    out
}

fn items_pub_bytes() -> Vec<u8> {
    let project = Project::from_preset("0.3.x", "Fixture").expect("project");
    let schema = project.schema("items").expect("items schema");
    let blank = default_record(schema);
    let lookup = |_: &str, _: &Key| None;
    let mut record = refs_to_ids(&blank, schema, &lookup).expect("blank record");
    record.insert("name".into(), Value::Str("Private Files Item".into()));
    let header = Header {
        magic: Some("EIF".into()),
        checksums: vec![1, 2],
        record_count: None,
        version: Some(0),
    };
    encode(schema, "vanilla", &header, &[record]).expect("encode items")
}

fn deep_shop_bytes() -> Vec<u8> {
    let project = Project::from_preset("0.3.x", "Fixture").expect("project");
    let schema = project.schema("shops").expect("shops schema").clone();
    let mut record = deep::blank_record(&schema);
    record.insert("behavior_id".into(), Value::Int(3));
    record.insert("name".into(), Value::Str("Shop".into()));
    record.insert("max_level".into(), Value::Int(252));
    let header = Header {
        magic: Some("ESF".into()),
        checksums: vec![1234, 5678],
        record_count: None,
        version: Some(2),
    };
    encode(&schema, "deep", &header, &[record]).expect("encode deep shop")
}

const ARENAS_RON: &[u8] = b"// Arena rounds\r\n(\r\n  arenas: [\r\n    (\r\n      map: 46,\r\n      rate: 90,\r\n      block: 4,\r\n      spawns: [ ( from: ( x: 11, y: 44 ), to: ( x: 12, y: 24 ) ) ],\r\n    ),\r\n  ]\r\n)\r\n";
const EOSERV_SHOPS: &[u8] =
    b"# Shop information\nVersion = 2\n3.name = Potion Shop\n3.trade = 2,100,50\n";

fn add_unknown_files(source: &Path) {
    write_file(source, "accounts.db", b"SQLite format 3\0accounts");
    write_file(source, "config.ini", b"password = secret");
    write_file(source, ".env", b"TOKEN=secret");
    write_file(source, ".git/HEAD", b"ref: refs/heads/main\n");
    write_file(source, "sound.wav", b"RIFF-wave");
    write_file(source, "notes/readme.txt", b"readme");
}

fn assert_no_unknown_files_in_project(project: &Path, context: &str) {
    assert!(
        !project.join("passthrough").exists(),
        "{context}: nothing is stored under passthrough"
    );
    let mut files = read_tree(project);
    // The project's own git folder is created by the command line import.
    files.retain(|path, _| !path.starts_with(".git/") && !path.starts_with(".git\\"));
    for key in files.keys() {
        let lower = key.to_ascii_lowercase();
        for forbidden in [
            "accounts.db",
            "config.ini",
            ".env",
            "sound.wav",
            "readme.txt",
        ] {
            assert!(
                !lower.contains(forbidden),
                "{context}: forbidden `{forbidden}` was written as {key}"
            );
        }
    }
}

#[test]
fn all_formats_leave_out_unknown_files_with_made_up_files() {
    let valid_files: [(&str, &str, &[u8]); 5] = [
        ("vanilla", "pub/dat001.eif", &[]),
        ("client", "pub/dat001.eif", &[]),
        ("eoserv", "shops.ini", EOSERV_SHOPS),
        ("deep", "pub/serv_shops.epf", &[]),
        ("reoserv", "config/Arenas.ron", ARENAS_RON),
    ];
    for (format, valid_path, valid_bytes) in valid_files {
        let temp = TempDir::new(format);
        let source = temp.path.join("source");
        let owned;
        let bytes = if valid_bytes.is_empty() {
            if format == "deep" {
                owned = deep_shop_bytes();
                owned.as_slice()
            } else {
                owned = items_pub_bytes();
                owned.as_slice()
            }
        } else {
            valid_bytes
        };
        write_file(&source, valid_path, bytes);
        if format == "reoserv" {
            write_file(&source, "data/pub/dat001.eif", &items_pub_bytes());
        }
        add_unknown_files(&source);
        if format == "reoserv" {
            write_file(&source, "src/main.rs", b"fn main() {}");
        }
        let project = temp.path.join("project");
        let output = run(&[
            "import",
            format,
            &source.to_string_lossy(),
            &project.to_string_lossy(),
        ]);
        let out = stdout(&output);
        let err = stderr(&output);
        assert!(
            output.status.success(),
            "{format} import failed:\n{out}\n{err}"
        );
        assert_no_unknown_files_in_project(&project, format);
        assert!(
            out.contains("files were not imported because EO Studio doesn't edit them."),
            "{format}: plain not-imported message missing:\n{out}"
        );
        for name in ["accounts.db", "config.ini", ".env", "sound.wav"] {
            assert!(
                out.lines().any(|line| line == format!("  {name}")),
                "{format}: name {name} missing from list:\n{out}"
            );
        }
        assert!(
            !out.contains(".git") && !out.contains("HEAD"),
            "{format}: hidden folders are not walked or listed:\n{out}"
        );
        if format == "reoserv" {
            assert!(out.contains("  src/main.rs"), "{out}");
        }
    }
}

#[test]
fn cli_not_imported_names_are_cut_after_twenty_and_show_no_contents() {
    let temp = TempDir::new("twenty");
    let source = temp.path.join("source");
    write_file(&source, "pub/dat001.eif", &items_pub_bytes());
    for index in 0..25 {
        write_file(&source, &format!("file{index:02}.log"), b"SECRET-CONTENT");
    }
    let project = temp.path.join("project");
    let output = run(&[
        "import",
        "vanilla",
        &source.to_string_lossy(),
        &project.to_string_lossy(),
    ]);
    let out = stdout(&output);
    assert!(output.status.success(), "{out}\n{}", stderr(&output));
    assert!(
        out.contains("25 files were not imported because EO Studio doesn't edit them."),
        "{out}"
    );
    for index in 0..20 {
        assert!(
            out.lines()
                .any(|line| line == format!("  file{index:02}.log")),
            "missing name {index}:\n{out}"
        );
    }
    assert!(!out.contains("file20.log"), "{out}");
    assert!(out.contains("  and 5 more"), "{out}");
    assert!(!out.contains("SECRET-CONTENT"), "{out}");
}

#[test]
fn hidden_folders_are_not_walked_and_unknown_files_are_not_read() {
    let temp = TempDir::new("no-walk");
    let source = temp.path.join("source");
    write_file(&source, "pub/dat001.eif", &items_pub_bytes());
    write_file(&source, ".git/objects/pack/huge.bin", b"not read");
    write_file(&source, ".git/HEAD", b"ref");
    write_file(&source, "Nested/.SVN/entries", b"vcs");
    write_file(&source, ".env", b"TOKEN=x");
    write_file(&source, "mystery.bin", b"plain unknown game file");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::os::unix::fs::symlink(source.join(".git"), source.join(".git/loop"));
        let _ = fs::set_permissions(source.join(".git/HEAD"), fs::Permissions::from_mode(0o000));
    }
    let project = temp.path.join("project");
    let output = run(&[
        "import",
        "vanilla",
        &source.to_string_lossy(),
        &project.to_string_lossy(),
    ]);
    let out = stdout(&output);
    assert!(output.status.success(), "{out}\n{}", stderr(&output));
    assert_no_unknown_files_in_project(&project, "no-walk");
    assert!(out.contains("  .env"), "{out}");
    assert!(out.contains("  mystery.bin"), "{out}");
    assert!(!out.contains("huge.bin") && !out.contains("HEAD"), "{out}");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(source.join(".git/HEAD"), fs::Permissions::from_mode(0o644));
    }
}

#[test]
fn old_project_with_passthrough_files_opens_builds_and_reports_once() {
    let temp = TempDir::new("old-project");
    let source = temp.path.join("source");
    write_file(&source, "pub/dat001.eif", &items_pub_bytes());
    let project = temp.path.join("project");
    let output = run(&[
        "import",
        "vanilla",
        &source.to_string_lossy(),
        &project.to_string_lossy(),
    ]);
    assert!(output.status.success(), "{}", stdout(&output));
    // Simulate a project made with 0.1.0: other files and old templates.
    let leftovers = [
        (
            "passthrough/server/accounts.db",
            b"SQLite format 3\0accounts".as_slice(),
        ),
        ("passthrough/server/config.ini", b"password = x".as_slice()),
        ("passthrough/server/.git/config", b"[core]".as_slice()),
        (
            "passthrough/eoserv/shops.ini",
            b"# old template\nVersion = 2\n".as_slice(),
        ),
    ];
    for (path, bytes) in leftovers {
        write_file(&project, path, bytes);
    }
    let before = read_tree(&project);
    let root = project.to_string_lossy().into_owned();

    let validate = run(&["validate", &root]);
    let combined = format!("{}\n{}", stdout(&validate), stderr(&validate));
    assert!(
        validate.status.success(),
        "a warning should not fail validate:\n{combined}"
    );
    assert_eq!(
        combined.matches("unused-passthrough").count(),
        1,
        "one project warning:\n{combined}"
    );
    assert!(
        combined.contains("This project holds 4 files that EO Studio no longer uses."),
        "{combined}"
    );
    for name in [
        "accounts.db",
        "config.ini",
        ".git/config",
        "eoserv/shops.ini",
    ] {
        assert!(combined.contains(name), "warning names {name}:\n{combined}");
    }
    assert!(
        combined.contains("Delete them from the passthrough folder")
            && combined.contains("account databases and settings first")
            && combined.contains("Git history"),
        "advice missing:\n{combined}"
    );

    // Loading and saving keeps the files and loads no bytes of them.
    let loaded = Project::load(&NativeFs, &root).expect("load old project");
    assert_eq!(loaded.legacy_passthrough.len(), 4);
    let mut loaded = loaded;
    loaded.save(&NativeFs, &root).expect("save old project");
    for (path, bytes) in leftovers {
        assert_eq!(fs::read(project.join(path)).expect(path), bytes, "{path}");
    }

    for command in ["build", "export"] {
        let out_dir = temp.path.join(format!("out-{command}"));
        let loss_json = temp.path.join(format!("loss-{command}.json"));
        let args: Vec<String> = if command == "build" {
            vec!["build".to_owned(), root.clone(), "vanilla".to_owned()]
        } else {
            vec![
                "export".to_owned(),
                "vanilla".to_owned(),
                root.clone(),
                out_dir.to_string_lossy().into_owned(),
                "--loss-json".to_owned(),
                loss_json.to_string_lossy().into_owned(),
            ]
        };
        let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let output = run(&arg_refs);
        let out = stdout(&output);
        let err = stderr(&output);
        assert!(output.status.success(), "{command} failed:\n{out}\n{err}");
        assert_eq!(
            out.matches("unused-passthrough").count(),
            1,
            "{command}: one loss entry:\n{out}\n{err}"
        );
        let written = if command == "build" {
            read_tree(&project.join("build/vanilla"))
        } else {
            read_tree(&out_dir)
        };
        assert!(
            !written.keys().any(|path| {
                let lower = path.to_ascii_lowercase();
                lower.contains("accounts.db")
                    || lower.contains("config.ini")
                    || lower.contains(".git")
                    || lower.contains("shops.ini")
            }),
            "{command}: leftover file was written: {:?}",
            written.keys().collect::<Vec<_>>()
        );
        if command == "export" {
            let loss: serde_json::Value =
                serde_json::from_str(&fs::read_to_string(&loss_json).expect("loss json"))
                    .expect("json");
            let entries = loss["issues"].as_array().expect("issues");
            assert_eq!(
                entries
                    .iter()
                    .filter(|entry| entry["code"] == "unused-passthrough")
                    .count(),
                1,
                "{loss}"
            );
        }
    }
    let after = read_tree(&project);
    for (path, bytes) in leftovers {
        assert_eq!(
            after.get(path),
            Some(&bytes.to_vec()),
            "{path} changed or deleted"
        );
    }
    let _ = before;
}

#[test]
fn eoserv_roundtrip_compares_ini_data_not_comments() {
    let temp = TempDir::new("eoserv-data");
    let source = temp.path.join("source");
    // Same data as the fresh export, with different comments and key order.
    write_file(
        &source,
        "shops.ini",
        b"# my own comment\r\nVersion = 2\r\n3.trade = 2, 100, 50\r\n# shop comment\r\n3.name = Potion Shop\r\n",
    );
    write_file(&source, "skills.ini", b"Version = 2\n");
    write_file(&source, "drops.ini", b"");
    write_file(&source, "home.ini", b"Version = 2\n");
    write_file(&source, "speech.ini", b"");
    write_file(&source, "formulas.ini", b"");
    write_file(&source, "arenas.ini", b"");
    let output = run(&["roundtrip", "eoserv", &source.to_string_lossy()]);
    let out = stdout(&output);
    let err = stderr(&output);
    assert!(
        output.status.success(),
        "roundtrip eoserv failed:\n{out}\n{err}"
    );
    assert!(out.contains("0 differing/missing/extra"), "{out}");
    assert!(out.contains("| shops.ini | identical |"), "{out}");
}

#[test]
fn reoserv_roundtrip_compares_ron_data_not_comments() {
    let temp = TempDir::new("reoserv-data");
    let source = temp.path.join("source");
    write_file(&source, "config/Arenas.ron", ARENAS_RON);
    let output = run(&["roundtrip", "reoserv", &source.to_string_lossy()]);
    let out = stdout(&output);
    let err = stderr(&output);
    assert!(
        output.status.success(),
        "roundtrip reoserv failed:\n{out}\n{err}"
    );
    assert!(out.contains("0 differing/missing/extra"), "{out}");
    assert!(out.contains("| config/Arenas.ron | identical |"), "{out}");
}
