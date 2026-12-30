//! Synthetic tests for import recognition, case handling and failed imports.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use eostudio_core::keys::Key;
use eostudio_core::map_model::{MapDocument, set_map_name, set_map_size};
use eostudio_core::project::Project;
use eostudio_core::record::{Value, default_record, refs_to_ids};
use eostudio_egf::bitmap::{BitmapFormat, Rgba8Image, encode_dib};
use eostudio_egf::{EgfWriteOptions, write_egf};
use eostudio_formats::codec::{Header, encode};
use eostudio_formats::deep;
use eostudio_formats::edf::{EdfEncoding, EdfFile};
use eostudio_formats::emf::{EMF_LAYOUT, encode_map};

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
            "eostudio-cli-import-{label}-{}-{nanos}-{counter}",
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

fn items_pub_bytes_named(name: &str) -> Vec<u8> {
    let project = Project::from_preset("0.3.x", "Fixture").expect("project");
    let schema = project.schema("items").expect("items schema");
    let blank = default_record(schema);
    let lookup = |_: &str, _: &Key| None;
    let mut record = refs_to_ids(&blank, schema, &lookup).expect("blank record");
    record.insert("name".into(), Value::Str(name.into()));
    let header = Header {
        magic: Some("EIF".into()),
        checksums: vec![1, 2],
        record_count: None,
        version: Some(0),
    };
    encode(schema, "vanilla", &header, &[record]).expect("encode items")
}

fn items_pub_bytes() -> Vec<u8> {
    items_pub_bytes_named("Case Item")
}

fn map_bytes() -> Vec<u8> {
    let project = Project::from_preset("0.3.x", "Fixture").expect("project");
    let schema = project.schema("maps").expect("maps schema");
    let mut map = MapDocument::empty(schema);
    set_map_name(&mut map, schema, "Case Map");
    set_map_size(&mut map, schema, 10, 10);
    encode_map(schema, EMF_LAYOUT, "maps/00005.emf", &map).expect("encode map")
}

fn deep_shop_bytes_named(name: &str) -> Vec<u8> {
    let project = Project::from_preset("0.3.x", "Fixture").expect("project");
    let schema = project.schema("shops").expect("shops schema").clone();
    let mut record = deep::blank_record(&schema);
    record.insert("behavior_id".into(), Value::Int(3));
    record.insert("name".into(), Value::Str(name.into()));
    record.insert("max_level".into(), Value::Int(252));
    let header = Header {
        magic: Some("ESF".into()),
        checksums: vec![1234, 5678],
        record_count: None,
        version: Some(2),
    };
    encode(&schema, "deep", &header, &[record]).expect("encode deep shops")
}

fn deep_shop_bytes() -> Vec<u8> {
    deep_shop_bytes_named("Case Shop")
}

fn egf_bytes() -> Vec<u8> {
    let image = Rgba8Image::new(1, 1, vec![255, 0, 0, 255]).expect("1x1 image");
    let dib = encode_dib(&image, &BitmapFormat::default()).expect("encode DIB");
    write_egf(&[(1, dib)], EgfWriteOptions::default()).expect("write EGF")
}

fn edf_bytes() -> Vec<u8> {
    EdfFile {
        encoding: EdfEncoding::Plain,
        lines: vec!["Case credit".to_owned()],
        trailing_newline: true,
    }
    .encode()
    .expect("encode EDF")
}

const ORIGINAL_QUEST: &[u8] = b"state Start\n{\n\taction\tEnd()\n}\n";
const EOPLUS_QUEST: &[u8] = b"// fixture quest\nmain\n{\n\tquestname \"Fixture\"\n\tversion 1\n}\n\nstate begin\n{\n\taction ShowHint(\"hello\")\n\trule Always() goto begin\n}\n";
const EOSERV_SHOPS: &[u8] =
    b"# Shop information\nVersion = 2\n3.name = Potion Shop\n3.trade = 2,100,50\n";
const EHF_PAGE: &[u8] = b"<title>Case Help</title>\r\n<bold>Read me</bold>\r\n";

#[test]
fn vanilla_import_recognizes_uppercase_paths_and_keeps_unknown_spelling() {
    let temp = TempDir::new("vanilla-case");
    let source = temp.path.join("source");
    write_file(&source, "PUB/DAT001.EIF", &items_pub_bytes());
    write_file(&source, "Maps/00005.EMF", &map_bytes());
    write_file(&source, "Quests/00007.TXT", ORIGINAL_QUEST);
    write_file(&source, "SOUNDS/Theme.WAV", b"RIFF-case");
    write_file(&source, "Docs/ReadMe.TXT", b"notes");
    let project = temp.path.join("project");
    let output = run(&[
        "import",
        "vanilla",
        &source.to_string_lossy(),
        &project.to_string_lossy(),
    ]);
    let out = stdout(&output);
    assert!(
        output.status.success(),
        "import failed:\n{out}\n{}",
        stderr(&output)
    );
    assert!(out.contains("items=1"), "{out}");
    assert!(out.contains("maps=1"), "{out}");
    assert!(out.contains("quests=1"), "{out}");
    assert!(out.contains("2 other files kept unchanged"), "{out}");
    assert!(
        out.lines().any(|line| line == "  SOUNDS/Theme.WAV"),
        "other file list should show only the path with two-space indent:\n{out}"
    );
    assert!(out.lines().any(|line| line == "  Docs/ReadMe.TXT"), "{out}");
    assert!(!out.contains("  passthrough "), "{out}");
    assert!(!out.contains("passthrough files"), "{out}");
    let manifest = fs::read_to_string(project.join("eostudio.toml")).expect("manifest");
    assert!(manifest.contains("pub/dat001.eif"), "{manifest}");
    assert!(!manifest.contains("PUB/DAT001.EIF"), "{manifest}");
    assert!(
        project
            .join("passthrough/server/SOUNDS/Theme.WAV")
            .is_file(),
        "unknown files keep their original spelling"
    );

    let exported = temp.path.join("exported");
    let output = run(&[
        "export",
        "vanilla",
        &project.to_string_lossy(),
        &exported.to_string_lossy(),
    ]);
    assert!(
        output.status.success(),
        "export failed:\n{}\n{}",
        stdout(&output),
        stderr(&output)
    );
    let tree = read_tree(&exported);
    assert!(tree.contains_key("pub/dat001.eif"), "{:?}", tree.keys());
    assert!(tree.contains_key("maps/00005.emf"), "{:?}", tree.keys());
    assert!(tree.contains_key("quests/00007.txt"), "{:?}", tree.keys());
    assert!(tree.contains_key("SOUNDS/Theme.WAV"), "{:?}", tree.keys());
    assert!(tree.contains_key("Docs/ReadMe.TXT"), "{:?}", tree.keys());
    assert!(
        !tree.keys().any(|path| path == "PUB/DAT001.EIF"
            || path == "Maps/00005.EMF"
            || path == "Quests/00007.TXT"),
        "exports must use the standard names: {:?}",
        tree.keys()
    );
}

#[test]
fn client_import_recognizes_uppercase_paths_and_keeps_unknown_spelling() {
    let temp = TempDir::new("client-case");
    let source = temp.path.join("source");
    write_file(&source, "PUB/DAT001.EIF", &items_pub_bytes());
    write_file(&source, "GFX/gfx001.EGF", &egf_bytes());
    write_file(&source, "DATA/DAT001.EDF", &edf_bytes());
    write_file(&source, "HELP/Index.EHF", EHF_PAGE);
    write_file(&source, "SFX/MySound.WAV", b"wave-case");
    let project = temp.path.join("project");
    let output = run(&[
        "import",
        "client",
        &source.to_string_lossy(),
        &project.to_string_lossy(),
    ]);
    let out = stdout(&output);
    assert!(
        output.status.success(),
        "import failed:\n{out}\n{}",
        stderr(&output)
    );
    assert!(out.contains("1 other file kept unchanged"), "{out}");
    assert!(
        out.lines().any(|line| line == "  SFX/MySound.WAV"),
        "client import should list other files:\n{out}"
    );
    assert!(!out.contains("passthrough files"), "{out}");
    assert!(project.join("client/strings/dat001.toml").is_file());
    assert!(project.join("client/help/Index.txt").is_file());
    assert!(
        project.join("passthrough/client/SFX/MySound.WAV").is_file(),
        "unknown files keep their original spelling"
    );

    let exported = temp.path.join("exported");
    let output = run(&[
        "export",
        "client",
        &project.to_string_lossy(),
        &exported.to_string_lossy(),
    ]);
    assert!(
        output.status.success(),
        "export failed:\n{}\n{}",
        stdout(&output),
        stderr(&output)
    );
    let tree = read_tree(&exported);
    assert!(tree.contains_key("pub/dat001.eif"), "{:?}", tree.keys());
    assert!(tree.contains_key("gfx/gfx001.egf"), "{:?}", tree.keys());
    assert!(tree.contains_key("data/dat001.edf"), "{:?}", tree.keys());
    assert!(tree.contains_key("help/Index.ehf"), "{:?}", tree.keys());
    assert!(tree.contains_key("SFX/MySound.WAV"), "{:?}", tree.keys());
    assert!(
        !tree.keys().any(|path| path == "PUB/DAT001.EIF"
            || path == "GFX/gfx001.EGF"
            || path == "DATA/DAT001.EDF"
            || path == "HELP/Index.EHF"),
        "exports must use the standard names: {:?}",
        tree.keys()
    );
}

#[test]
fn eoserv_import_recognizes_uppercase_paths_and_keeps_unknown_spelling() {
    let temp = TempDir::new("eoserv-case");
    let source = temp.path.join("source");
    write_file(&source, "PUB/DAT001.EIF", &items_pub_bytes());
    write_file(&source, "Maps/00005.EMF", &map_bytes());
    write_file(&source, "Quests/00007.EQF", EOPLUS_QUEST);
    write_file(&source, "Shops.ini", EOSERV_SHOPS);
    write_file(&source, "Extra/ReadMe.TXT", b"notes");
    let project = temp.path.join("project");
    let output = run(&[
        "import",
        "eoserv",
        &source.to_string_lossy(),
        &project.to_string_lossy(),
    ]);
    let out = stdout(&output);
    assert!(
        output.status.success(),
        "import failed:\n{out}\n{}",
        stderr(&output)
    );
    assert!(out.contains("1 other file kept unchanged"), "{out}");
    assert!(
        out.lines().any(|line| line == "  Extra/ReadMe.TXT"),
        "EOSERV import should list other files:\n{out}"
    );
    assert!(!out.contains("passthrough files"), "{out}");
    assert!(project.join("shops").is_dir());
    assert!(
        project
            .join("passthrough/eoserv/Extra/ReadMe.TXT")
            .is_file(),
        "unknown files keep their original spelling"
    );

    let exported = temp.path.join("exported");
    let output = run(&[
        "export",
        "eoserv",
        &project.to_string_lossy(),
        &exported.to_string_lossy(),
    ]);
    assert!(
        output.status.success(),
        "export failed:\n{}\n{}",
        stdout(&output),
        stderr(&output)
    );
    let tree = read_tree(&exported);
    assert!(tree.contains_key("pub/dat001.eif"), "{:?}", tree.keys());
    assert!(tree.contains_key("maps/00005.emf"), "{:?}", tree.keys());
    assert!(tree.contains_key("quests/00007.eqf"), "{:?}", tree.keys());
    assert!(tree.contains_key("shops.ini"), "{:?}", tree.keys());
    assert!(tree.contains_key("Extra/ReadMe.TXT"), "{:?}", tree.keys());
    assert!(
        !tree.keys().any(|path| path == "PUB/DAT001.EIF"
            || path == "Maps/00005.EMF"
            || path == "Quests/00007.EQF"
            || path == "Shops.ini"),
        "exports must use the standard names: {:?}",
        tree.keys()
    );
}

#[test]
fn deep_import_recognizes_uppercase_paths_and_keeps_unknown_spelling() {
    let temp = TempDir::new("deep-case");
    let source = temp.path.join("source");
    write_file(&source, "PUB/DAT001.EIF", &items_pub_bytes());
    write_file(&source, "Maps/00005.EMF", &map_bytes());
    write_file(&source, "Quests/00007.EQF", EOPLUS_QUEST);
    write_file(&source, "PUB/SERV_SHOPS.EPF", &deep_shop_bytes());
    write_file(&source, "Other/Note.TXT", b"note");
    let project = temp.path.join("project");
    let output = run(&[
        "import",
        "deep",
        &source.to_string_lossy(),
        &project.to_string_lossy(),
    ]);
    let out = stdout(&output);
    assert!(
        output.status.success(),
        "import failed:\n{out}\n{}",
        stderr(&output)
    );
    assert!(out.contains("shops=1"), "{out}");
    assert!(out.contains("1 other file kept unchanged"), "{out}");
    assert!(
        out.lines().any(|line| line == "  Other/Note.TXT"),
        "Deep import should list other files:\n{out}"
    );
    assert!(!out.contains("passthrough files"), "{out}");
    assert!(
        project.join("passthrough/deep/Other/Note.TXT").is_file(),
        "unknown files keep their original spelling"
    );

    let exported = temp.path.join("exported");
    let output = run(&[
        "export",
        "deep",
        &project.to_string_lossy(),
        &exported.to_string_lossy(),
    ]);
    assert!(
        output.status.success(),
        "export failed:\n{}\n{}",
        stdout(&output),
        stderr(&output)
    );
    let tree = read_tree(&exported);
    assert!(tree.contains_key("pub/dat001.eif"), "{:?}", tree.keys());
    assert!(tree.contains_key("maps/00005.emf"), "{:?}", tree.keys());
    assert!(tree.contains_key("quests/00007.eqf"), "{:?}", tree.keys());
    assert!(tree.contains_key("pub/serv_shops.epf"), "{:?}", tree.keys());
    assert!(tree.contains_key("Other/Note.TXT"), "{:?}", tree.keys());
    assert!(
        !tree.keys().any(|path| path == "PUB/DAT001.EIF"
            || path == "Maps/00005.EMF"
            || path == "Quests/00007.EQF"
            || path == "PUB/SERV_SHOPS.EPF"),
        "exports must use the standard names: {:?}",
        tree.keys()
    );
}

#[test]
fn eoserv_copies_outside_pub_are_other_files_and_pub_with_root_conflicts() {
    let temp = TempDir::new("eoserv-copies");
    let main_items = items_pub_bytes_named("Main Item");
    let copy_items = items_pub_bytes_named("Copy Item");

    for (label, copy_path) in [
        ("backup", "backup/dat001.eif"),
        ("pub-old", "pub/old/dat001.eif"),
        ("Pub-upper-old", "PUB/old/DAT001.EIF"),
    ] {
        let source = temp.path.join(label);
        write_file(&source, "pub/dat001.eif", &main_items);
        write_file(&source, copy_path, &copy_items);
        let project = temp.path.join(format!("{label}-project"));
        let output = run(&[
            "import",
            "eoserv",
            &source.to_string_lossy(),
            &project.to_string_lossy(),
        ]);
        let out = stdout(&output);
        assert!(
            output.status.success(),
            "{copy_path} failed:\n{out}\n{}",
            stderr(&output)
        );
        assert!(out.contains("items=1"), "{copy_path}: {out}");
        assert!(
            out.contains("1 other file kept unchanged"),
            "{copy_path}: {out}"
        );
        assert!(
            project.join("passthrough/eoserv").join(copy_path).is_file(),
            "{copy_path}: copy was not kept"
        );
        let exported = temp.path.join(format!("{label}-exported"));
        let output = run(&[
            "export",
            "eoserv",
            &project.to_string_lossy(),
            &exported.to_string_lossy(),
        ]);
        assert!(
            output.status.success(),
            "export {copy_path} failed:\n{}\n{}",
            stdout(&output),
            stderr(&output)
        );
        assert_eq!(
            fs::read(exported.join(copy_path)).expect("exported copy"),
            copy_items,
            "{copy_path}: copy bytes changed"
        );
    }

    for (label, root_relative, pub_relative) in [
        ("pub-root", "dat001.eif", "pub/dat001.eif"),
        ("pub-root-upper", "DAT001.EIF", "PUB/dat001.eif"),
        ("dst-root", "dtn001.enf", "pub/dtn001.enf"),
    ] {
        let source = temp.path.join(label);
        if label == "dst-root" {
            let npc = |name: &str| -> Vec<u8> {
                let project = Project::from_preset("0.3.x", "Fixture").expect("project");
                let schema = project.schema("npcs").expect("npcs schema");
                let blank = default_record(schema);
                let lookup = |_: &str, _: &Key| None;
                let mut record = refs_to_ids(&blank, schema, &lookup).expect("blank");
                record.insert("name".into(), Value::Str(name.into()));
                let header = Header {
                    magic: Some("ENF".into()),
                    checksums: vec![1, 2],
                    record_count: None,
                    version: Some(0),
                };
                encode(schema, "vanilla", &header, &[record]).expect("encode npcs")
            };
            write_file(&source, pub_relative, &npc("Main NPC"));
            write_file(&source, root_relative, &npc("Root NPC"));
        } else {
            write_file(&source, pub_relative, &main_items);
            write_file(&source, root_relative, &copy_items);
        }
        let project = temp.path.join(format!("{label}-project"));
        let output = run(&[
            "import",
            "eoserv",
            &source.to_string_lossy(),
            &project.to_string_lossy(),
        ]);
        assert_eq!(
            output.status.code(),
            Some(1),
            "{label} should fail:\n{}\n{}",
            stdout(&output),
            stderr(&output)
        );
        let message = stderr(&output);
        assert!(message.contains(pub_relative), "{label}: {message}");
        assert!(
            message.contains(&format!("`{root_relative}`")),
            "{label}: {message}"
        );
        assert!(!project.exists(), "{label}: project was created");
    }
}

#[test]
fn deep_copies_outside_pub_are_other_files_and_pub_with_root_conflicts() {
    let temp = TempDir::new("deep-copies");
    let main_items = items_pub_bytes_named("Main Item");
    let copy_items = items_pub_bytes_named("Copy Item");
    let main_shops = deep_shop_bytes_named("Main Shop");
    let copy_shops = deep_shop_bytes_named("Copy Shop");

    for (label, copy_dir) in [
        ("backup", "backup"),
        ("pub-old", "pub/old"),
        ("Pub-upper-old", "PUB/old"),
    ] {
        let source = temp.path.join(label);
        write_file(&source, "pub/dat001.eif", &main_items);
        write_file(&source, "pub/serv_shops.epf", &main_shops);
        let item_copy = format!("{copy_dir}/dat001.eif");
        let shop_copy = format!("{copy_dir}/serv_shops.epf");
        write_file(&source, &item_copy, &copy_items);
        write_file(&source, &shop_copy, &copy_shops);
        let project = temp.path.join(format!("{label}-project"));
        let output = run(&[
            "import",
            "deep",
            &source.to_string_lossy(),
            &project.to_string_lossy(),
        ]);
        let out = stdout(&output);
        assert!(
            output.status.success(),
            "{copy_dir} failed:\n{out}\n{}",
            stderr(&output)
        );
        assert!(out.contains("items=1"), "{copy_dir}: {out}");
        assert!(out.contains("shops=1"), "{copy_dir}: {out}");
        assert!(
            out.contains("2 other files kept unchanged"),
            "{copy_dir}: {out}"
        );
        let exported = temp.path.join(format!("{label}-exported"));
        let output = run(&[
            "export",
            "deep",
            &project.to_string_lossy(),
            &exported.to_string_lossy(),
        ]);
        assert!(
            output.status.success(),
            "export {copy_dir} failed:\n{}\n{}",
            stdout(&output),
            stderr(&output)
        );
        assert_eq!(
            fs::read(exported.join(&item_copy)).expect("exported item copy"),
            copy_items,
            "{item_copy}: copy bytes changed"
        );
        assert_eq!(
            fs::read(exported.join(&shop_copy)).expect("exported shop copy"),
            copy_shops,
            "{shop_copy}: copy bytes changed"
        );
    }

    for (label, relative, pub_relative, bytes, pub_bytes) in [
        (
            "deep-pub-root",
            "dat001.eif",
            "pub/dat001.eif",
            copy_items.clone(),
            main_items.clone(),
        ),
        (
            "deep-server-root",
            "serv_shops.epf",
            "pub/serv_shops.epf",
            copy_shops.clone(),
            main_shops.clone(),
        ),
    ] {
        let source = temp.path.join(label);
        write_file(&source, pub_relative, &pub_bytes);
        write_file(&source, relative, &bytes);
        let project = temp.path.join(format!("{label}-project"));
        let output = run(&[
            "import",
            "deep",
            &source.to_string_lossy(),
            &project.to_string_lossy(),
        ]);
        assert_eq!(
            output.status.code(),
            Some(1),
            "{label} should fail:\n{}\n{}",
            stdout(&output),
            stderr(&output)
        );
        let message = stderr(&output);
        assert!(message.contains(pub_relative), "{label}: {message}");
        assert!(
            message.contains(&format!("`{relative}`")),
            "{label}: {message}"
        );
        assert!(!project.exists(), "{label}: project was created");
    }
}

#[test]
fn import_with_no_recognized_data_writes_nothing_and_suggests_what_to_do() {
    let temp = TempDir::new("no-data");
    for format in ["vanilla", "client", "eoserv", "deep", "reoserv"] {
        let source = temp.path.join(format!("source-{format}"));
        write_file(&source, "docs/readme.txt", b"not game data");
        write_file(&source, "Notes.md", b"still not data");
        let project = temp.path.join(format!("project-{format}"));
        let output = run(&[
            "import",
            format,
            &source.to_string_lossy(),
            &project.to_string_lossy(),
        ]);
        assert_eq!(
            output.status.code(),
            Some(1),
            "{format} should fail:\n{}\n{}",
            stdout(&output),
            stderr(&output)
        );
        let message = stderr(&output);
        assert!(message.contains("no "), "{format}: {message}");
        assert!(message.contains("data files found"), "{format}: {message}");
        assert!(message.contains("expected"), "{format}: {message}");
        assert!(
            message.contains("--help") || message.contains("expected"),
            "{format}: {message}"
        );
        assert!(
            !project.exists(),
            "{format}: a failed import left the project folder behind"
        );
    }

    // A subfolder holding the requested format is named in the suggestion.
    let nested = temp.path.join("etheos");
    write_file(&nested, "data/shops.ini", EOSERV_SHOPS);
    write_file(&nested, "README.md", b"root file");
    let project = temp.path.join("nested-project");
    let output = run(&[
        "import",
        "eoserv",
        &nested.to_string_lossy(),
        &project.to_string_lossy(),
    ]);
    assert_eq!(output.status.code(), Some(1));
    let message = stderr(&output);
    assert!(message.contains("Found EOSERV data in"), "{message}");
    assert!(message.contains("etheos/data"), "{message}");
    assert!(message.contains("import that folder instead"), "{message}");
    assert!(!project.exists());

    // A nested pub folder does not count as root data either.
    let eoserv_nested = temp.path.join("eoserv-tree");
    write_file(&eoserv_nested, "data/pub/dat001.eif", &items_pub_bytes());
    write_file(&eoserv_nested, "data/shops.ini", EOSERV_SHOPS);
    let project = temp.path.join("eoserv-tree-project");
    let output = run(&[
        "import",
        "eoserv",
        &eoserv_nested.to_string_lossy(),
        &project.to_string_lossy(),
    ]);
    assert_eq!(output.status.code(), Some(1), "{}", stdout(&output));
    let message = stderr(&output);
    assert!(message.contains("Found EOSERV data in"), "{message}");
    assert!(message.contains("eoserv-tree/data"), "{message}");
    assert!(!project.exists());

    let deep_nested = temp.path.join("deep-tree");
    write_file(&deep_nested, "data/pub/dat001.eif", &items_pub_bytes());
    write_file(&deep_nested, "data/pub/serv_shops.epf", &deep_shop_bytes());
    let project = temp.path.join("deep-tree-project");
    let output = run(&[
        "import",
        "deep",
        &deep_nested.to_string_lossy(),
        &project.to_string_lossy(),
    ]);
    assert_eq!(output.status.code(), Some(1), "{}", stdout(&output));
    let message = stderr(&output);
    assert!(message.contains("Found Deep data in"), "{message}");
    assert!(message.contains("deep-tree/data"), "{message}");
    assert!(!project.exists());

    // Data of another format is suggested by name.
    let client_like = temp.path.join("client-like");
    write_file(&client_like, "GFX/gfx001.egf", &egf_bytes());
    let project = temp.path.join("client-like-project");
    let output = run(&[
        "import",
        "vanilla",
        &client_like.to_string_lossy(),
        &project.to_string_lossy(),
    ]);
    assert_eq!(output.status.code(), Some(1));
    let message = stderr(&output);
    assert!(
        message.contains("This looks like a client folder: use `import client`."),
        "{message}"
    );
    assert!(!project.exists());
}

#[test]
fn no_recognized_data_leaves_an_existing_project_unchanged() {
    let temp = TempDir::new("no-data-existing");
    let project = temp.path.join("project");
    let output = run(&["new", &project.to_string_lossy()]);
    assert!(output.status.success(), "{}", stderr(&output));
    let before = read_tree(&project);
    let source = temp.path.join("source");
    write_file(&source, "readme.txt", b"not data");
    for format in ["vanilla", "client", "eoserv", "deep"] {
        let output = run(&[
            "import",
            format,
            &source.to_string_lossy(),
            &project.to_string_lossy(),
        ]);
        assert_eq!(
            output.status.code(),
            Some(1),
            "{format}: {}",
            stderr(&output)
        );
    }
    assert_eq!(read_tree(&project), before);
}

#[test]
fn damaged_import_does_not_create_or_change_a_project() {
    let temp = TempDir::new("damaged");
    let items = items_pub_bytes();
    let egf = egf_bytes();
    let deep_shop = deep_shop_bytes();
    let damaged_cases: &[(&str, &str, Vec<u8>)] = &[
        (
            "vanilla",
            "pub/dat001.eif",
            items[..items.len() / 2].to_vec(),
        ),
        ("client", "gfx/gfx001.egf", egf[..egf.len() / 2].to_vec()),
        (
            "eoserv",
            "pub/dat001.eif",
            items[..items.len() / 2].to_vec(),
        ),
        (
            "deep",
            "pub/serv_shops.epf",
            deep_shop[..deep_shop.len() / 2].to_vec(),
        ),
    ];
    for (format, relative, bytes) in damaged_cases {
        let source = temp.path.join(format!("source-{format}"));
        write_file(&source, relative, bytes);
        let project = temp.path.join(format!("project-{format}"));
        let output = run(&[
            "import",
            format,
            &source.to_string_lossy(),
            &project.to_string_lossy(),
        ]);
        assert_eq!(
            output.status.code(),
            Some(1),
            "{format} damaged import should fail:\n{}\n{}",
            stdout(&output),
            stderr(&output)
        );
        assert!(
            !project.exists(),
            "{format}: a failed import left a new project folder behind"
        );

        // The same damaged import into an existing project writes nothing.
        let existing = temp.path.join(format!("existing-{format}"));
        let created = run(&["new", &existing.to_string_lossy()]);
        assert!(created.status.success(), "{}", stderr(&created));
        let before = read_tree(&existing);
        let output = run(&[
            "import",
            format,
            &source.to_string_lossy(),
            &existing.to_string_lossy(),
        ]);
        assert_eq!(
            output.status.code(),
            Some(1),
            "{format}: {}",
            stderr(&output)
        );
        assert_eq!(
            read_tree(&existing),
            before,
            "{format}: existing project changed"
        );
    }
}

#[test]
fn vanilla_duplicate_map_and_quest_ids_are_errors_naming_both_files() {
    let temp = TempDir::new("vanilla-duplicate-ids");
    let map = map_bytes();
    let source = temp.path.join("maps");
    write_file(&source, "maps/00005.emf", &map);
    write_file(&source, "maps/5.emf", &map);
    let project = temp.path.join("maps-project");
    let output = run(&[
        "import",
        "vanilla",
        &source.to_string_lossy(),
        &project.to_string_lossy(),
    ]);
    assert_eq!(
        output.status.code(),
        Some(1),
        "vanilla duplicate maps should fail:\n{}\n{}",
        stdout(&output),
        stderr(&output)
    );
    let message = stderr(&output);
    assert!(message.contains("duplicate map id 5"), "{message}");
    assert!(message.contains("`maps/00005.emf`"), "{message}");
    assert!(message.contains("`maps/5.emf`"), "{message}");
    assert!(!project.exists());

    let source = temp.path.join("quests");
    write_file(&source, "quests/00007.txt", ORIGINAL_QUEST);
    write_file(&source, "quests/7.txt", ORIGINAL_QUEST);
    let project = temp.path.join("quests-project");
    let output = run(&[
        "import",
        "vanilla",
        &source.to_string_lossy(),
        &project.to_string_lossy(),
    ]);
    assert_eq!(
        output.status.code(),
        Some(1),
        "vanilla duplicate quests should fail:\n{}\n{}",
        stdout(&output),
        stderr(&output)
    );
    let message = stderr(&output);
    assert!(message.contains("duplicate quest id 7"), "{message}");
    assert!(message.contains("`quests/00007.txt`"), "{message}");
    assert!(message.contains("`quests/7.txt`"), "{message}");
    assert!(!project.exists());
}

#[test]
fn duplicate_map_and_quest_ids_name_both_real_files() {
    let temp = TempDir::new("duplicate-ids");
    let map = map_bytes();
    for format in ["eoserv", "deep"] {
        let source = temp.path.join(format!("{format}-maps"));
        write_file(&source, "maps/00005.emf", &map);
        write_file(&source, "maps/5.emf", &map);
        let project = temp.path.join(format!("{format}-maps-project"));
        let output = run(&[
            "import",
            format,
            &source.to_string_lossy(),
            &project.to_string_lossy(),
        ]);
        assert_eq!(
            output.status.code(),
            Some(1),
            "{format} maps should fail:\n{}\n{}",
            stdout(&output),
            stderr(&output)
        );
        let message = stderr(&output);
        assert!(
            message.contains("duplicate map id 5"),
            "{format}: {message}"
        );
        assert!(message.contains("`maps/00005.emf`"), "{format}: {message}");
        assert!(message.contains("`maps/5.emf`"), "{format}: {message}");
        assert!(!project.exists());

        let source = temp.path.join(format!("{format}-quests"));
        write_file(&source, "quests/00007.eqf", EOPLUS_QUEST);
        write_file(&source, "quests/7.eqf", EOPLUS_QUEST);
        let project = temp.path.join(format!("{format}-quests-project"));
        let output = run(&[
            "import",
            format,
            &source.to_string_lossy(),
            &project.to_string_lossy(),
        ]);
        assert_eq!(
            output.status.code(),
            Some(1),
            "{format} quests should fail:\n{}\n{}",
            stdout(&output),
            stderr(&output)
        );
        let message = stderr(&output);
        assert!(
            message.contains("duplicate quest id 7"),
            "{format}: {message}"
        );
        assert!(
            message.contains("`quests/00007.eqf`"),
            "{format}: {message}"
        );
        assert!(message.contains("`quests/7.eqf`"), "{format}: {message}");
        assert!(!project.exists());
    }
}

#[test]
fn import_errors_show_the_users_own_paths() {
    let temp = TempDir::new("error-paths");
    let items = items_pub_bytes();
    let cut_items = &items[..items.len() / 2];
    let map = map_bytes();
    let cut_map = &map[..map.len() / 2];
    let deep_shop = deep_shop_bytes();
    let cut_deep_shop = &deep_shop[..deep_shop.len() / 2];
    let egf = egf_bytes();
    let cut_egf = &egf[..egf.len() / 2];

    let cases: &[(&str, &str, &str, &[u8])] = &[
        ("vanilla-map", "vanilla", "MAPS/00005.EMF", cut_map),
        ("vanilla-pub", "vanilla", "PUB/DAT001.EIF", cut_items),
        ("client-gfx", "client", "GFX/gfx001.EGF", cut_egf),
        ("client-pub", "client", "PUB/DAT001.EIF", cut_items),
        ("eoserv-map", "eoserv", "MAPS/00005.EMF", cut_map),
        ("eoserv-pub", "eoserv", "PUB/DAT001.EIF", cut_items),
        ("eoserv-ini", "eoserv", "Shops.ini", b"not an ini line\n"),
        ("deep-map", "deep", "MAPS/00005.EMF", cut_map),
        ("deep-pub", "deep", "PUB/DAT001.EIF", cut_items),
        ("deep-server", "deep", "PUB/SERV_SHOPS.EPF", cut_deep_shop),
    ];
    for (label, format, relative, bytes) in cases {
        let source = temp.path.join(label);
        write_file(&source, relative, bytes);
        let project = temp.path.join(format!("{label}-project"));
        let output = run(&[
            "import",
            format,
            &source.to_string_lossy(),
            &project.to_string_lossy(),
        ]);
        assert_eq!(
            output.status.code(),
            Some(1),
            "{label} should fail:\n{}\n{}",
            stdout(&output),
            stderr(&output)
        );
        let message = stderr(&output);
        assert!(
            message.contains(relative),
            "{label}: message does not show `{relative}`:\n{message}"
        );
        let canonical = relative.to_ascii_lowercase();
        if canonical != *relative {
            assert!(
                !message.contains(&canonical),
                "{label}: message shows canonical `{canonical}` instead of `{relative}`:\n{message}"
            );
        }
        assert!(!project.exists(), "{label}: project was created");
    }

    let source = temp.path.join("client-skip");
    let project = temp.path.join("client-skip-project");
    write_file(&source, "PUB/DAT001.EIF", &items);
    write_file(&source, "CONFIG/SETUP.INI", b"[setup]\n");
    let output = run(&[
        "import",
        "client",
        &source.to_string_lossy(),
        &project.to_string_lossy(),
    ]);
    let out = stdout(&output);
    assert!(
        output.status.success(),
        "client skip import failed:\n{out}\n{}",
        stderr(&output)
    );
    assert!(
        out.contains("skipped CONFIG/SETUP.INI"),
        "skipped file should show the user's path:\n{out}"
    );
}

#[test]
fn other_file_summary_is_absent_when_empty_and_cut_with_and_more() {
    let temp = TempDir::new("other-summary");
    let items = items_pub_bytes();
    let walk = [
        ("vanilla", "PUB/DAT001.EIF", items.clone()),
        ("client", "PUB/DAT001.EIF", items.clone()),
        ("eoserv", "Shops.ini", EOSERV_SHOPS.to_vec()),
        ("deep", "PUB/SERV_SHOPS.EPF", deep_shop_bytes()),
    ];
    for (format, relative, bytes) in walk {
        let source = temp.path.join(format!("zero-{format}"));
        write_file(&source, relative, &bytes);
        let project = temp.path.join(format!("zero-{format}-project"));
        let output = run(&[
            "import",
            format,
            &source.to_string_lossy(),
            &project.to_string_lossy(),
        ]);
        let out = stdout(&output);
        assert!(
            output.status.success(),
            "{format} failed:\n{out}\n{}",
            stderr(&output)
        );
        assert!(
            !out.contains("other file"),
            "{format}: nothing should be printed for no other files:\n{out}"
        );
        assert!(!out.contains("passthrough files"), "{format}: {out}");
    }

    let source = temp.path.join("many");
    write_file(&source, "PUB/DAT001.EIF", &items);
    for index in 0..25 {
        write_file(&source, &format!("Extra/File{index:02}.txt"), b"extra");
    }
    let project = temp.path.join("many-project");
    let output = run(&[
        "import",
        "vanilla",
        &source.to_string_lossy(),
        &project.to_string_lossy(),
    ]);
    let out = stdout(&output);
    assert!(
        output.status.success(),
        "import with many other files failed:\n{out}\n{}",
        stderr(&output)
    );
    assert!(out.contains("25 other files kept unchanged"), "{out}");
    for index in 0..20 {
        assert!(
            out.lines()
                .any(|line| line == format!("  Extra/File{index:02}.txt")),
            "missing listed path {index}:\n{out}"
        );
    }
    assert!(
        !out.lines().any(|line| line == "  Extra/File20.txt"),
        "list should stop at its limit:\n{out}"
    );
    assert!(
        out.lines().any(|line| line == "  and 5 more"),
        "cut list should say how many more:\n{out}"
    );
    assert!(!out.contains("passthrough files"), "{out}");
}

#[test]
fn real_testdata_import_results_stay_the_same() {
    let server = eostudio_testdata::server();
    let client = eostudio_testdata::client();
    if server.is_none() && client.is_none() {
        eprintln!("skipping real_testdata_import_results_stay_the_same: test data is missing");
        return;
    }
    let temp = TempDir::new("real-data");

    if let Some(server) = server {
        let project = temp.path.join("vanilla");
        let output = run(&[
            "import",
            "vanilla",
            &server.to_string_lossy(),
            &project.to_string_lossy(),
            "--preset",
            "0.0.28",
        ]);
        let out = stdout(&output);
        assert!(
            output.status.success(),
            "real vanilla import failed:\n{out}\n{}",
            stderr(&output)
        );
        assert!(
            out.contains(
                "items=490, maps=282, npcs=302, quests=36, shops=41, skill_masters=4, spells=31, talk=85"
            ) || (out.contains("items=490")
                && out.contains("maps=282")
                && out.contains("npcs=302")
                && out.contains("quests=36")),
            "{out}"
        );
        assert!(out.contains("10 other files kept unchanged"), "{out}");
    }

    if let Some(client) = client {
        let project = temp.path.join("client");
        let output = run(&[
            "import",
            "client",
            &client.to_string_lossy(),
            &project.to_string_lossy(),
        ]);
        let out = stdout(&output);
        assert!(
            output.status.success(),
            "real client import failed:\n{out}\n{}",
            stderr(&output)
        );
        assert!(out.contains("items=483"), "{out}");
        assert!(out.contains("passthrough=227"), "{out}");
        assert!(out.contains("227 other files kept unchanged"), "{out}");
        assert!(out.contains("  and 207 more"), "{out}");
        assert!(!out.contains("passthrough files"), "{out}");
        assert!(out.contains("skipped files: 1"), "{out}");
    }
}

#[test]
fn roundtrip_with_no_recognized_data_reports_the_same_error() {
    let temp = TempDir::new("roundtrip-empty");
    let source = temp.path.join("source");
    write_file(&source, "notes/readme.txt", b"not game data");
    for format in ["vanilla", "client", "eoserv", "deep", "reoserv"] {
        let loss = temp.path.join(format!("{format}-loss.json"));
        let output = if format == "eoserv" || format == "deep" || format == "reoserv" {
            run(&[
                "roundtrip",
                format,
                &source.to_string_lossy(),
                "--loss-json",
                &loss.to_string_lossy(),
            ])
        } else {
            run(&["roundtrip", format, &source.to_string_lossy()])
        };
        assert_eq!(
            output.status.code(),
            Some(1),
            "{format} roundtrip should fail:\n{}\n{}",
            stdout(&output),
            stderr(&output)
        );
        let message = stderr(&output);
        assert!(message.contains("data files found"), "{format}: {message}");
        assert!(
            !stdout(&output).contains("identical"),
            "{format} roundtrip must not claim identical:\n{}",
            stdout(&output)
        );
        assert!(!loss.exists(), "{format}: loss file was written");
    }
}

fn custom_project_with_pets(path: &Path) {
    use eostudio_core::project::NativeFs;
    use eostudio_core::schema::Schema;
    let source = r#"
table = "pets"
label = "Pets"
singular = "Pet"
icon = "npcs"

[[fields]]
name = "name"
type = "string"
max_length = 32
default = ""
roles = ["name"]

[[fields]]
name = "graphic_id"
type = "int"
min = 0
max = 64008
default = 0

[layouts.vanilla]
file = "pub/dpt001.epf"
split = 900
builds = ["server", "client", "eoserv", "deep"]

[layouts.vanilla.header]
magic = "EPT"

[[layouts.vanilla.header.items]]
name = "checksum_1"
role = "checksum"
encoding = "short"

[[layouts.vanilla.header.items]]
name = "checksum_2"
role = "checksum"
encoding = "short"

[[layouts.vanilla.header.items]]
name = "record_count"
role = "record_count"
encoding = "short"

[[layouts.vanilla.header.items]]
name = "version"
role = "version"
encoding = "char"

[[layouts.vanilla.items]]
length = "name_length"
encoding = "char"

[[layouts.vanilla.items]]
field = "name"
encoding = "string"
length = "name_length"

[[layouts.vanilla.items]]
field = "graphic_id"
encoding = "short"
"#;
    let mut project = Project::from_preset("0.3.x", "Pets Project").expect("preset");
    let mut known: Vec<String> = project.schemas.keys().cloned().collect();
    known.push("pets".to_owned());
    let known_refs: Vec<&str> = known.iter().map(String::as_str).collect();
    let schema = Schema::parse("schema/pets.toml", source, &known_refs).expect("pets schema");
    project.set_schema("pets", schema, source.as_bytes().to_vec());
    let root = path.to_string_lossy().into_owned();
    project.save(&NativeFs, &root).expect("save project");
}

fn custom_pet_bytes(name: &str, graphic: i64) -> Vec<u8> {
    use eostudio_core::schema::Schema;
    let source = r#"
table = "pets"
label = "Pets"
singular = "Pet"
icon = "npcs"

[[fields]]
name = "name"
type = "string"
max_length = 32
default = ""
roles = ["name"]

[[fields]]
name = "graphic_id"
type = "int"
min = 0
max = 64008
default = 0

[layouts.vanilla]
file = "pub/dpt001.epf"
split = 900
builds = ["server", "client", "eoserv", "deep"]

[layouts.vanilla.header]
magic = "EPT"

[[layouts.vanilla.header.items]]
name = "checksum_1"
role = "checksum"
encoding = "short"

[[layouts.vanilla.header.items]]
name = "checksum_2"
role = "checksum"
encoding = "short"

[[layouts.vanilla.header.items]]
name = "record_count"
role = "record_count"
encoding = "short"

[[layouts.vanilla.header.items]]
name = "version"
role = "version"
encoding = "char"

[[layouts.vanilla.items]]
length = "name_length"
encoding = "char"

[[layouts.vanilla.items]]
field = "name"
encoding = "string"
length = "name_length"

[[layouts.vanilla.items]]
field = "graphic_id"
encoding = "short"
"#;
    let mut known: Vec<String> = Project::from_preset("0.3.x", "Fixture")
        .expect("preset")
        .schemas
        .keys()
        .cloned()
        .collect();
    known.push("pets".to_owned());
    let known_refs: Vec<&str> = known.iter().map(String::as_str).collect();
    let schema = Schema::parse("schema/pets.toml", source, &known_refs).expect("schema");
    let record = default_record(&schema);
    let mut record = refs_to_ids(&record, &schema, &|_, _| None).expect("blank");
    record.insert("name".into(), Value::Str(name.into()));
    record.insert("graphic_id".into(), Value::Int(graphic));
    let header = Header {
        magic: Some("EPT".into()),
        checksums: vec![44, 55],
        record_count: None,
        version: Some(3),
    };
    encode(&schema, "vanilla", &header, &[record]).expect("encode pet")
}

#[test]
fn cli_imports_and_exports_a_custom_table_into_two_projects_with_same_bytes() {
    let temp = TempDir::new("custom-table");
    let project1 = temp.path.join("project1");
    custom_project_with_pets(&project1);
    let source = temp.path.join("source");
    write_file(&source, "pub/dpt001.epf", &custom_pet_bytes("Rex", 10));
    let output = run(&[
        "import",
        "vanilla",
        &source.to_string_lossy(),
        &project1.to_string_lossy(),
    ]);
    let out = stdout(&output);
    assert!(
        output.status.success(),
        "custom import failed:\n{out}\n{}",
        stderr(&output)
    );
    assert!(out.contains("pets=1"), "{out}");

    let exported1 = temp.path.join("exported1");
    let output = run(&[
        "export",
        "vanilla",
        &project1.to_string_lossy(),
        &exported1.to_string_lossy(),
    ]);
    assert!(
        output.status.success(),
        "custom export failed:\n{}\n{}",
        stdout(&output),
        stderr(&output)
    );
    let first = read_tree(&exported1);
    let pet_bytes = first.get("pub/dpt001.epf").expect("exported custom file");
    assert_eq!(pet_bytes, &custom_pet_bytes("Rex", 10));

    let project2 = temp.path.join("project2");
    custom_project_with_pets(&project2);
    let output = run(&[
        "import",
        "vanilla",
        &exported1.to_string_lossy(),
        &project2.to_string_lossy(),
    ]);
    assert!(
        output.status.success(),
        "second custom import failed:\n{}\n{}",
        stdout(&output),
        stderr(&output)
    );
    let exported2 = temp.path.join("exported2");
    let output = run(&[
        "export",
        "vanilla",
        &project2.to_string_lossy(),
        &exported2.to_string_lossy(),
    ]);
    assert!(
        output.status.success(),
        "second custom export failed:\n{}\n{}",
        stdout(&output),
        stderr(&output)
    );
    let second = read_tree(&exported2);
    assert_eq!(second.get("pub/dpt001.epf"), Some(pet_bytes));
}

#[test]
fn cli_export_reports_unreadable_records_and_allow_errors_writes_all_formats() {
    use eostudio_core::project::NativeFs;
    let temp = TempDir::new("export-unreadable-record");
    let project_dir = temp.path.join("project");
    custom_project_with_pets(&project_dir);
    let root = project_dir.to_string_lossy().into_owned();
    let mut project = Project::load(&NativeFs, &root).expect("load project");
    let schema = project.schema("pets").expect("pets schema").clone();
    let mut record = default_record(&schema);
    record.insert("name".into(), Value::Str("Mia".into()));
    record.insert("graphic_id".into(), Value::Int(1));
    project.insert_record("pets", Key::new("mia").expect("key"), record);
    project.save(&NativeFs, &root).expect("save project");
    write_file(&project_dir, "pets/rex.toml", b"name = 5\ngraphic_id = 1\n");

    for format in ["vanilla", "client", "eoserv", "deep"] {
        let out = temp.path.join(format!("out-{format}"));
        let output = run(&[
            "export",
            format,
            &project_dir.to_string_lossy(),
            &out.to_string_lossy(),
        ]);
        let text = stdout(&output);
        assert_eq!(
            output.status.code(),
            Some(1),
            "{format} export with an unreadable record exits 1:\nstdout:\n{text}\nstderr:\n{}",
            stderr(&output)
        );
        assert!(
            text.contains("left out: 1 record"),
            "{format} reports the count:\n{text}"
        );
        let errors = stderr(&output);
        assert!(
            errors.contains("1 record couldn't be read and was left out"),
            "{format} uses singular wording:\n{errors}"
        );
        assert!(
            !errors.contains("were left out"),
            "{format} must not use plural wording for one record:\n{errors}"
        );
        assert!(
            text.contains("pets/rex.toml"),
            "{format} names the unreadable file:\n{text}"
        );
        assert!(
            text.trim_end().ends_with("pets/rex.toml"),
            "{format} lists left-out records on its last lines:\n{text}"
        );
        let exported = read_tree(&out);
        assert!(
            !exported.is_empty(),
            "{format} still writes its output files:\n{text}"
        );

        let allowed = temp.path.join(format!("allowed-{format}"));
        let output = run(&[
            "export",
            format,
            &project_dir.to_string_lossy(),
            &allowed.to_string_lossy(),
            "--allow-errors",
        ]);
        let allowed_text = stdout(&output);
        assert!(
            output.status.success(),
            "{format} --allow-errors succeeds:\n{allowed_text}\n{}",
            stderr(&output)
        );
        assert!(
            allowed_text.contains("left out: 1 record") && allowed_text.contains("pets/rex.toml"),
            "{format} --allow-errors still reports the record:\n{allowed_text}"
        );
        assert_eq!(
            read_tree(&allowed),
            exported,
            "{format} writes the same files with and without --allow-errors"
        );
    }
}
