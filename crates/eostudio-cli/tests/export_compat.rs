//! Release 0.1.0 export compatibility tests (taken from master's CLI).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use eostudio_core::edit;
use eostudio_core::keys::Key;
use eostudio_core::project::{NativeFs, Project, QuestDialect, QuestSource, blank_record};
use eostudio_core::record::{RefValue, Value};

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
            "eostudio-cli-compat-{label}-{}-{nanos}-{counter}",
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

fn assert_success(output: &Output, label: &str) {
    assert!(
        output.status.success(),
        "{label} failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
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
                out.insert(key, fs::read(&path).expect("read file"));
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

fn tree_digest(files: &BTreeMap<String, Vec<u8>>) -> String {
    let mut text = String::new();
    for (path, bytes) in files {
        text.push_str(path);
        text.push('\0');
        text.push_str(&hash(bytes));
        text.push('\n');
    }
    hash(text.as_bytes())
}

// FNV-1a 64, matching eostudio_core::project::hash_bytes.
fn hash(bytes: &[u8]) -> String {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

fn key(name: &str) -> Key {
    Key::new(name).expect("key")
}

fn synthetic_project() -> Project {
    let mut project = Project::from_preset("0.3.x", "Compat").expect("preset");

    let item_key = key("sword");
    let mut item = blank_record(project.schema("items").unwrap());
    item.insert("name".into(), Value::Str("Sword".into()));
    item.insert("graphic_id".into(), Value::Int(1));
    project.insert_record("items", item_key.clone(), item);

    let npc_key = key("guard");
    let mut npc = blank_record(project.schema("npcs").unwrap());
    npc.insert("name".into(), Value::Str("Guard".into()));
    npc.insert("graphic_id".into(), Value::Int(1));
    npc.insert("type".into(), Value::Enum("Friendly".into()));
    project.insert_record("npcs", npc_key.clone(), npc);

    for (table, name) in [
        ("spells", "Heal"),
        ("classes", "Warrior"),
        ("shops", "Shop"),
        ("skill_masters", "Trainer"),
        ("inns", "Inn"),
    ] {
        let schema = project.schema(table).unwrap().clone();
        let mut record = blank_record(&schema);
        if let Some(field) = schema
            .fields
            .iter()
            .find(|field| field.role(&eostudio_core::schema::Role::Name))
        {
            record.insert(field.name.clone(), Value::Str(name.into()));
        }
        project.insert_record(table, key(table), record);
    }

    let drops_schema = project.schema("drops").unwrap().clone();
    let mut drops = blank_record(&drops_schema);
    drops.insert("npc_id".into(), Value::Ref(RefValue::Key(npc_key.clone())));
    project.set_attached("drops", &npc_key, vec![drops]);

    let talk_schema = project.schema("talk").unwrap().clone();
    let mut talk = blank_record(&talk_schema);
    talk.insert("npc_id".into(), Value::Ref(RefValue::Key(npc_key.clone())));
    project.set_attached("talk", &npc_key.clone(), vec![talk]);

    let map_key = key("home");
    let map = edit::new_project_map(&project, "Home", 8, 8);
    project.insert_map_document(map_key.clone(), map);
    project.lock.insert_if_missing("maps", map_key, 1).unwrap();

    let quest_key = key("intro");
    project.insert_quest(
        quest_key.clone(),
        QuestSource {
            dialect: QuestDialect::Original,
            text: "state Begin\n{\n}\n".to_owned(),
        },
    );
    project
        .lock
        .insert_if_missing("quests", quest_key, 1)
        .unwrap();
    project.mark_lock_dirty();
    project
}

fn export_all(project_dir: &Path, temp: &TempDir) -> BTreeMap<String, (String, usize)> {
    let mut out = BTreeMap::new();
    for format in ["vanilla", "client", "eoserv", "deep"] {
        let dir = temp.path.join(format!("out-{format}"));
        let output = run(&[
            "export",
            format,
            &project_dir.to_string_lossy(),
            &dir.to_string_lossy(),
        ]);
        assert_success(&output, &format!("export {format}"));
        let files = read_tree(&dir);
        out.insert(format.to_owned(), (tree_digest(&files), files.len()));
    }
    out
}

#[test]
fn synthetic_all_builtin_exports_match_release_0_1_0_reference() {
    let temp = TempDir::new("synthetic");
    let project_dir = temp.path.join("project");
    synthetic_project()
        .save(&NativeFs, &project_dir.to_string_lossy())
        .expect("save synthetic project");
    let actual = export_all(&project_dir, &temp);
    // Compared with the released 0.1.0 CLI on the same project:
    // - vanilla, client and deep are byte-identical to 0.1.0 (same hashes).
    // - EOSERV files are written fresh, so the six .ini files differ in
    //   comments only; their sorted data lines match 0.1.0 exactly and every
    //   other file is byte-identical. The project has no arenas, so
    //   arenas.ini is no longer written (12 files, as in 0.1.0).
    let expected: BTreeMap<&str, (&str, usize)> = BTreeMap::from([
        ("vanilla", ("3131e5510f317b78", 11)),
        ("client", ("7dfe7303a9f2ef19", 4)),
        ("eoserv", ("3639067b7348686d", 12)),
        ("deep", ("b2ece40ccc55b048", 11)),
    ]);
    assert_eq!(actual.len(), expected.len());
    for (format, (digest, count)) in &actual {
        let (want_digest, want_count) = expected[format.as_str()];
        assert_eq!(*count, want_count, "{format} file count");
        assert_eq!(digest, want_digest, "{format} exported tree hash");
    }
}

#[test]
fn real_server_exports_match_release_0_1_0_reference() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!(
            "skipping real_server_exports_match_release_0_1_0_reference: test data is missing"
        );
        return;
    };
    let temp = TempDir::new("real");
    let project_dir = temp.path.join("project");
    let output = run(&[
        "import",
        "vanilla",
        &server.to_string_lossy(),
        &project_dir.to_string_lossy(),
    ]);
    assert_success(&output, "import vanilla server data");
    let actual = export_all(&project_dir, &temp);
    // Compared with the released 0.1.0 CLI on the same server data:
    // - vanilla: 0.1.0 exported 337 files because its importer copied 10
    //   unparsed passthrough files (7 maps, pub/dbb001.ebf, pub/dvf001.evf and
    //   quests/tobeusedinhauntedhouse.txt2). The current importer only keeps
    //   parsed data, so the export has 327 files; every remaining file is
    //   byte-identical to 0.1.0.
    // - client and deep are byte-identical to 0.1.0.
    // - EOSERV: the six .ini files differ in comments only (written fresh by
    //   design); their sorted data lines match 0.1.0 exactly and every other
    //   file is byte-identical. The project has no arenas, so arenas.ini is no
    //   longer written (328 files, matching 0.1.0).
    let expected: BTreeMap<&str, (&str, usize)> = BTreeMap::from([
        ("vanilla", ("b1955758672a1289", 327)),
        ("client", ("a207c9d32f880216", 4)),
        ("eoserv", ("b07c227a0b5924f5", 328)),
        ("deep", ("7de76a72462bd23b", 327)),
    ]);
    assert_eq!(actual.len(), expected.len());
    for (format, (digest, count)) in &actual {
        let (want_digest, want_count) = expected[format.as_str()];
        assert_eq!(*count, want_count, "{format} file count");
        assert_eq!(digest, want_digest, "{format} exported tree hash");
    }
}
