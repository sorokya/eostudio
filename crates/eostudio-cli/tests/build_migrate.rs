//! CLI tests for `build` (one target and --all) and the SQLite `migrate-db`
//! fallback (packed player fields and REOSERV npc_kills JSON).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use eostudio_core::idlock::{IdMapping, IdPolicy};
use eostudio_core::keys::Key;
use eostudio_core::project::{
    Manifest, NativeFs, Project, ServerSchema, SqlEngine, Target, TargetFormat,
};
use eostudio_core::record::{Value, default_record};

static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let counter = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "eostudio-cli-build-{label}-{}-{nanos}-{counter}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("temp dir");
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

fn sqlite3_available() -> bool {
    Command::new("sqlite3")
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

fn run_sqlite(db: &Path, sql: &str) {
    let mut child = Command::new("sqlite3")
        .args(["-bail"])
        .arg(db)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn sqlite3");
    {
        use std::io::Write;
        child
            .stdin
            .take()
            .expect("stdin")
            .write_all(sql.as_bytes())
            .expect("write sql");
    }
    let output = child.wait_with_output().expect("sqlite output");
    assert!(
        output.status.success(),
        "sqlite3 failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn query_sqlite(db: &Path, sql: &str) -> String {
    let output = Command::new("sqlite3")
        .args(["-bail"])
        .arg(db)
        .arg(sql)
        .output()
        .expect("sqlite3 query");
    assert!(
        output.status.success(),
        "sqlite3 query failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

fn server_file(relative: &str) -> Option<PathBuf> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .join(relative);
    path.is_file().then_some(path)
}

fn sample_mapping() -> IdMapping {
    fn table(pairs: &[(u32, u32)]) -> BTreeMap<u32, u32> {
        pairs.iter().copied().collect()
    }
    let mut mapping = IdMapping::default();
    mapping
        .tables
        .insert("items".to_owned(), table(&[(3, 1), (4, 2)]));
    mapping.tables.insert("spells".to_owned(), table(&[(2, 1)]));
    mapping
        .tables
        .insert("classes".to_owned(), table(&[(5, 1)]));
    mapping.tables.insert("maps".to_owned(), table(&[(4, 1)]));
    mapping.tables.insert("inns".to_owned(), table(&[(2, 1)]));
    mapping.tables.insert("quests".to_owned(), table(&[(3, 1)]));
    mapping.tables.insert("npcs".to_owned(), table(&[(5, 2)]));
    mapping
}

fn make_project(dir: &Path) {
    let root = dir.to_string_lossy().into_owned();
    let mut project = Project::from_preset("0.0.28", "CLI Build", "0.0.28").expect("preset");
    let schema = project.schema("items").cloned().expect("items");
    for name in ["alpha", "beta", "gamma"] {
        let key: Key = name.parse().unwrap();
        let mut record = default_record(&schema);
        record.insert("name".to_owned(), Value::Str(name.to_owned()));
        project.insert_record("items", key, record);
    }
    let mut manifest = Manifest::new("CLI Build", "0.0.28", "0.0.28");
    manifest.targets.insert(
        "a-stable".to_owned(),
        Target {
            format: TargetFormat::Vanilla,
            target_game_version: "0.0.28".to_owned(),
            output: "build/stable".to_owned(),
            id_policy: IdPolicy::Stable,
            server_schema: Some(ServerSchema::Eoserv),
            engines: vec![SqlEngine::Sqlite],
        },
    );
    manifest.targets.insert(
        "b-compact".to_owned(),
        Target {
            format: TargetFormat::Vanilla,
            target_game_version: "0.0.28".to_owned(),
            output: "build/compact".to_owned(),
            id_policy: IdPolicy::Compact,
            server_schema: Some(ServerSchema::Eoserv),
            engines: vec![SqlEngine::Sqlite],
        },
    );
    manifest.files = project.manifest.files.clone();
    manifest.gfx_names = project.manifest.gfx_names.clone();
    project.manifest = manifest;
    project.mark_manifest_dirty();
    project.save(&NativeFs, &root).expect("save project");
}

#[test]
fn cli_build_single_and_all_targets_updates_lock_and_migrations() {
    let temp = TempDir::new("targets");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&project_dir).unwrap();
    make_project(&project_dir);

    let output = Command::new(binary())
        .args(["build"])
        .arg(&project_dir)
        .arg("a-stable")
        .output()
        .expect("run build a-stable");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "build failed:\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    assert!(stdout.contains("built target `a-stable`"), "{stdout}");
    assert!(project_dir.join("build/stable/pub/dat001.eif").is_file());
    let lock = fs::read_to_string(project_dir.join("ids.lock.toml")).unwrap();
    assert!(lock.contains("alpha = 1\nbeta = 2\ngamma = 3"), "{lock}");

    // Delete the middle item outside the CLI, then Build All runs stable
    // (keeps the gap) followed by compact (renumbers 3 -> 2).
    let root = project_dir.to_string_lossy().into_owned();
    let mut project = Project::load(&NativeFs, &root).expect("load");
    let beta: Key = "beta".parse().unwrap();
    project.remove_record("items", &beta);
    project.save(&NativeFs, &root).expect("save deletion");

    let output = Command::new(binary())
        .args(["build"])
        .arg(&project_dir)
        .args(["--all"])
        .output()
        .expect("run build --all");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "build --all failed:\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    let stable_pos = stdout.find("built target `a-stable`").expect("stable line");
    let compact_pos = stdout
        .find("built target `b-compact`")
        .expect("compact line");
    assert!(stable_pos < compact_pos, "targets run in order:\n{stdout}");
    let compact_migration = project_dir.join("build/compact/migrations/eoserv-sqlite.sql");
    assert!(compact_migration.is_file());
    let sql = fs::read_to_string(&compact_migration).unwrap();
    assert!(sql.contains("3 AS old_id, 2 AS new_id"), "{sql}");
    assert!(sql.contains("UPDATE \"characters\" AS c"), "{sql}");
    let mapping =
        fs::read_to_string(project_dir.join("build/compact/migrations/id-mapping.json")).unwrap();
    assert!(mapping.contains("\"3\": 2"), "{mapping}");
    let lock = fs::read_to_string(project_dir.join("ids.lock.toml")).unwrap();
    assert!(lock.contains("alpha = 1\ngamma = 2"), "{lock}");

    let missing = Command::new(binary())
        .args(["build"])
        .arg(&project_dir)
        .arg("missing")
        .output()
        .expect("run unknown target");
    assert!(!missing.status.success());
}

#[test]
fn cli_migrate_db_rewrites_packed_eoserv_fields_and_is_idempotent() {
    if !sqlite3_available() {
        eprintln!(
            "skipping cli_migrate_db_rewrites_packed_eoserv_fields_and_is_idempotent: sqlite3 is not on PATH"
        );
        return;
    }
    let Some(schema_path) = server_file("etheos/install.sql") else {
        eprintln!("skipping migrate-db: ../etheos install.sql is missing");
        return;
    };
    let temp = TempDir::new("migrate-db");
    let db = temp.path.join("eoserv.sqlite");
    let schema = fs::read_to_string(&schema_path).unwrap();
    run_sqlite(&db, &schema);
    run_sqlite(
        &db,
        "INSERT INTO characters (name, class, map, inventory, bank, paperdoll, spells, quest) \
         VALUES ('hero', 5, 4, '3,5;4,1;', '3,2;', '0,3,4,0,', '2,3;', '3,active,{k=1};');",
    );
    let mapping = sample_mapping();
    let mapping_path = temp.path.join("mapping.json");
    fs::write(
        &mapping_path,
        serde_json::to_string_pretty(&mapping).unwrap(),
    )
    .unwrap();

    for _ in 0..2 {
        let output = Command::new(binary())
            .arg("migrate-db")
            .arg(&db)
            .arg(&mapping_path)
            .output()
            .expect("run migrate-db");
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            output.status.success(),
            "migrate-db failed:\nstdout:\n{stdout}\nstderr:\n{stderr}"
        );
    }
    assert_eq!(
        query_sqlite(
            &db,
            "SELECT inventory || '|' || bank || '|' || paperdoll || '|' || spells || '|' || quest || '|' || class || '|' || map FROM characters WHERE name = 'hero';"
        ),
        "1,5;2,1;|1,2;|0,1,2,0,|1,3;|1,active,{k=1};|1|1"
    );
    assert_eq!(
        query_sqlite(&db, "SELECT COUNT(*) FROM eostudio_migrations;"),
        "1"
    );
}

#[test]
fn cli_migrate_db_rewrites_reoserv_quest_npc_kills_json() {
    if !sqlite3_available() {
        eprintln!(
            "skipping cli_migrate_db_rewrites_reoserv_quest_npc_kills_json: sqlite3 is not on PATH"
        );
        return;
    }
    let Some(schema_path) = server_file("reoserv/data/migrations/0001-bootstrap.sqlite.sql") else {
        eprintln!("skipping migrate-db reoserv: ../reoserv migrations are missing");
        return;
    };
    let temp = TempDir::new("migrate-db-reoserv");
    let db = temp.path.join("reoserv.sqlite");
    let schema = fs::read_to_string(&schema_path).unwrap();
    run_sqlite(&db, &schema);
    run_sqlite(
        &db,
        "INSERT INTO characters (id, account_id, name, map, class, boots, weapon) \
         VALUES (1, 1, 'hero', 4, 5, 3, 4);\
         INSERT INTO character_quest_progress (character_id, quest_id, state, npc_kills, player_kills, completions) \
         VALUES (1, 3, 2, '{\"5\":3,\"6\":1}', 0, 0);",
    );
    let mapping = sample_mapping();
    let mapping_path = temp.path.join("mapping.json");
    fs::write(
        &mapping_path,
        serde_json::to_string_pretty(&mapping).unwrap(),
    )
    .unwrap();
    let output = Command::new(binary())
        .arg("migrate-db")
        .arg(&db)
        .arg(&mapping_path)
        .output()
        .expect("run migrate-db");
    assert!(
        output.status.success(),
        "migrate-db failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        query_sqlite(
            &db,
            "SELECT class || ',' || map || ',' || boots || ',' || weapon FROM characters WHERE id = 1;"
        ),
        "1,1,1,2"
    );
    assert_eq!(
        query_sqlite(
            &db,
            "SELECT quest_id || '|' || npc_kills FROM character_quest_progress WHERE character_id = 1;"
        ),
        "1|{\"2\":3,\"6\":1}"
    );
}
