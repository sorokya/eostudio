//! Migration generation tests: deterministic MySQL text, and generated SQLite
//! scripts applied twice to temporary databases created from each server's
//! own SQLite schema (skipped with a message when sqlite3 is unavailable).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use eostudio_core::idlock::{IdLock, IdMapping, IdPolicy};
use eostudio_core::project::{ServerSchema, SqlEngine};
use eostudio_formats::migrate::{self, Transform};

static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

struct TempDb {
    path: PathBuf,
    dir: PathBuf,
}

impl TempDb {
    fn new(label: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let counter = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "eostudio-migrate-{label}-{}-{nanos}-{counter}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("temp dir");
        let path = dir.join("db.sqlite");
        Self { path, dir }
    }
}

impl Drop for TempDb {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn sqlite3_available() -> bool {
    Command::new("sqlite3")
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

fn run_sqlite(db: &Path, sql: &str) -> String {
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
    let output = child.wait_with_output().expect("sqlite3 output");
    assert!(
        output.status.success(),
        "sqlite3 failed: {}\nsql:\n{}",
        String::from_utf8_lossy(&output.stderr),
        sql
    );
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

fn drop_triggers(db: &Path) {
    let statements = run_sqlite(
        db,
        "SELECT 'DROP TRIGGER ' || quote(name) || ';' FROM sqlite_master WHERE type = 'trigger';",
    );
    if !statements.is_empty() {
        run_sqlite(db, &statements);
    }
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

#[test]
fn mapping_json_round_trips_with_integer_keys() {
    let mapping = sample_mapping();
    let json = migrate::mapping_json(&mapping);
    assert!(json.contains("\"3\": 1"), "{json}");
    let parsed: IdMapping = serde_json::from_str(&json).expect("parse mapping json");
    assert_eq!(parsed, mapping);
    assert_eq!(
        migrate::migration_id(&mapping),
        migrate::migration_id(&parsed)
    );
}

#[test]
fn compact_id_lock_change_produces_old_to_new_mapping() {
    let mut previous = IdLock::new();
    let a: eostudio_core::keys::Key = "alpha".parse().unwrap();
    let b: eostudio_core::keys::Key = "beta".parse().unwrap();
    let c: eostudio_core::keys::Key = "gamma".parse().unwrap();
    previous.assign("items", &[a.clone(), b.clone(), c.clone()]);
    let mut current = previous.clone();
    current.remove("items", &b);
    current.assign_with_policy("items", &[a.clone(), c.clone()], IdPolicy::Compact);
    let mapping = IdMapping::between(&previous, &current);
    assert_eq!(mapping.table("items").unwrap().get(&3), Some(&2));
    assert!(migrate::generate(ServerSchema::Eoserv, SqlEngine::Mysql, &mapping).is_some());
}

#[test]
fn generated_mysql_scripts_are_deterministic_and_guarded() {
    let mapping = sample_mapping();
    for schema in [
        ServerSchema::EoVerity,
        ServerSchema::Eoserv,
        ServerSchema::Reoserv,
    ] {
        let first = migrate::generate(schema, SqlEngine::Mysql, &mapping).expect("script");
        let second = migrate::generate(schema, SqlEngine::Mysql, &mapping).expect("script");
        assert_eq!(first.sql, second.sql);
        assert_eq!(first.migration_id, second.migration_id);
        assert_eq!(first.path, format!("migrations/{schema}-mysql.sql"));
        let sql = &first.sql;
        assert!(
            sql.contains("CREATE TABLE IF NOT EXISTS `eostudio_migrations`"),
            "{sql}"
        );
        assert!(sql.contains("START TRANSACTION;"), "{sql}");
        assert!(sql.contains("COMMIT;"), "{sql}");
        assert!(
            sql.contains("INSERT IGNORE INTO `eostudio_migrations`"),
            "{sql}"
        );
        assert!(
            sql.contains("WHERE NOT EXISTS (SELECT 1 FROM eostudio_migrations"),
            "{sql}"
        );
        assert!(
            sql.contains("CREATE TEMPORARY TABLE IF NOT EXISTS `eostudio_map_items`"),
            "{sql}"
        );
        assert!(sql.contains("`eostudio_map_items` AS `m`"), "{sql}");
        if schema == ServerSchema::Reoserv {
            assert!(sql.contains("JOIN `eostudio_map_items` AS `m`"), "{sql}");
        }
        if schema != ServerSchema::Reoserv {
            assert!(sql.contains("GROUP_CONCAT("), "{sql}");
        }
        assert!(!sql.contains("2026-"), "no timestamps in generated SQL");
        let snapshot = match schema {
            ServerSchema::EoVerity => include_str!("snapshots/mysql-eo-verity.sql"),
            ServerSchema::Eoserv => include_str!("snapshots/mysql-eoserv.sql"),
            ServerSchema::Reoserv => include_str!("snapshots/mysql-reoserv.sql"),
        };
        assert_eq!(sql, snapshot, "MySQL snapshot drifted for {schema}");
    }
}

#[test]
fn generated_sqlite_migrations_apply_twice_from_each_server_schema() {
    if !sqlite3_available() {
        eprintln!(
            "skipping generated_sqlite_migrations_apply_twice_from_each_server_schema: sqlite3 is not on PATH"
        );
        return;
    }
    let mapping = sample_mapping();
    test_eo_verity(&mapping);
    test_eoserv(&mapping);
    test_reoserv(&mapping);
}

fn apply_script_twice(
    db: &Path,
    schema: ServerSchema,
    mapping: &IdMapping,
    verify: impl Fn(&Path),
) {
    let script = migrate::generate(schema, SqlEngine::Sqlite, mapping).expect("script");
    run_sqlite(db, &script.sql);
    verify(db);
    // Apply again: idempotent guard leaves the database unchanged.
    run_sqlite(db, &script.sql);
    verify(db);
    let count = run_sqlite(db, "SELECT COUNT(*) FROM eostudio_migrations;");
    assert_eq!(count, "1");
}

fn test_eo_verity(mapping: &IdMapping) {
    let Some(schema_path) = server_file("eo-verity/server/sql/schema.sqlite.sql") else {
        eprintln!("skipping eo-verity SQLite migration: ../eo-verity schema is missing");
        return;
    };
    let temp = TempDb::new("eoverity");
    let schema = fs::read_to_string(&schema_path)
        .expect("read schema")
        .replace(" COLLATE MYSQL_CI", "");
    run_sqlite(&temp.path, &schema);
    drop_triggers(&temp.path);
    let item_map = mapping.table("items").unwrap();
    let long_blob = format!("{}4:1:EOF", "3:5:".repeat(70));
    let expected_blob = migrate::rewrite_packed(&long_blob, ':', Transform::ColonPairs, item_map);
    let (blob_a, blob_b) = migrate::split_255(&long_blob);
    let insert = format!(
        "INSERT INTO endl_characters (ident, ident_account, ident_class, citizenship, nav_map, \
         eq_boots, eq_weapon, invblob, invblob2, invblob3, invblob4, skillblob, skillblob2, \
         questcache, questblob, questblob2) VALUES \
         (1, 10, 5, 2, 4, 3, 4, '{blob_a}', '{blob_b}', '3:2:EOF', '', '2:3:', 'EOF', \
          '3:1:2:0:0:0:0:0:EOF', '3:3:', 'EOF');"
    );
    run_sqlite(&temp.path, &insert);
    apply_script_twice(&temp.path, ServerSchema::EoVerity, mapping, |db| {
        assert_eq!(
            run_sqlite(
                db,
                "SELECT ident_class || ',' || citizenship || ',' || nav_map || ',' || eq_boots || ',' || eq_weapon FROM endl_characters WHERE ident = 1;"
            ),
            "1,1,1,1,2"
        );
        let blob = run_sqlite(
            db,
            "SELECT invblob || invblob2 FROM endl_characters WHERE ident = 1;",
        );
        assert_eq!(blob, expected_blob);
        let first_len = run_sqlite(
            db,
            "SELECT length(invblob) FROM endl_characters WHERE ident = 1;",
        );
        assert_eq!(first_len, "255");
        let inv2 = run_sqlite(db, "SELECT invblob2 FROM endl_characters WHERE ident = 1;");
        assert!(!inv2.is_empty());
        assert_eq!(
            run_sqlite(
                db,
                "SELECT invblob3 || invblob4 || '|' || skillblob || skillblob2 || '|' || questblob || questblob2 || '|' || questcache FROM endl_characters WHERE ident = 1;"
            ),
            "1:2:EOF|1:3:EOF|1:1:EOF|1:1:2:0:0:0:0:0:EOF"
        );
    });
}

fn test_eoserv(mapping: &IdMapping) {
    let Some(schema_path) = server_file("etheos/install.sql") else {
        eprintln!("skipping EOSERV SQLite migration: ../etheos install.sql is missing");
        return;
    };
    let temp = TempDb::new("eoserv");
    let schema = fs::read_to_string(&schema_path).expect("read schema");
    run_sqlite(&temp.path, &schema);
    drop_triggers(&temp.path);
    run_sqlite(
        &temp.path,
        "INSERT INTO characters (name, class, map, inventory, bank, paperdoll, spells, quest) \
         VALUES ('hero', 5, 4, '3,5;4,1;', '3,2;', '0,3,4,0,', '2,3;', '3,active,{k=1};');",
    );
    apply_script_twice(&temp.path, ServerSchema::Eoserv, mapping, |db| {
        assert_eq!(
            run_sqlite(
                db,
                "SELECT inventory || '|' || bank || '|' || paperdoll || '|' || spells || '|' || quest || '|' || class || '|' || map FROM characters WHERE name = 'hero';"
            ),
            "1,5;2,1;|1,2;|0,1,2,0,|1,3;|1,active,{k=1};|1|1"
        );
    });
}

fn test_reoserv(mapping: &IdMapping) {
    let Some(schema_path) = server_file("reoserv/data/migrations/0001-bootstrap.sqlite.sql") else {
        eprintln!("skipping REOSERV SQLite migration: ../reoserv migrations are missing");
        return;
    };
    let temp = TempDb::new("reoserv");
    let schema = fs::read_to_string(&schema_path).expect("read schema");
    run_sqlite(&temp.path, &schema);
    drop_triggers(&temp.path);
    run_sqlite(
        &temp.path,
        "INSERT INTO characters (id, account_id, name, map, class, boots, weapon, ring, ring2) \
         VALUES (1, 1, 'hero', 4, 5, 3, 4, 99, 0);\
         INSERT INTO character_inventory (character_id, item_id, quantity) VALUES (1, 3, 1), (1, 9, 2);\
         INSERT INTO character_bank (character_id, item_id, quantity) VALUES (1, 3, 5);\
         INSERT INTO character_auto_pickup (character_id, item_id) VALUES (1, 4);\
         INSERT INTO character_spells (character_id, spell_id, level) VALUES (1, 2, 3);\
         INSERT INTO character_quest_progress (character_id, quest_id, state, npc_kills, player_kills, completions) \
         VALUES (1, 3, 2, '{\"5\":3,\"6\":1}', 0, 0);",
    );
    apply_script_twice(&temp.path, ServerSchema::Reoserv, mapping, |db| {
        assert_eq!(
            run_sqlite(
                db,
                "SELECT map || ',' || class || ',' || boots || ',' || weapon || ',' || ring || ',' || ring2 FROM characters WHERE id = 1;"
            ),
            "1,1,1,2,99,0"
        );
        assert_eq!(
            run_sqlite(
                db,
                "SELECT group_concat(item_id, ',') FROM character_inventory WHERE character_id = 1;"
            ),
            "1,9"
        );
        assert_eq!(
            run_sqlite(
                db,
                "SELECT item_id FROM character_bank WHERE character_id = 1;"
            ),
            "1"
        );
        assert_eq!(
            run_sqlite(
                db,
                "SELECT item_id FROM character_auto_pickup WHERE character_id = 1;"
            ),
            "2"
        );
        assert_eq!(
            run_sqlite(
                db,
                "SELECT spell_id || ',' || level FROM character_spells WHERE character_id = 1;"
            ),
            "1,3"
        );
        assert_eq!(
            run_sqlite(
                db,
                "SELECT quest_id FROM character_quest_progress WHERE character_id = 1;"
            ),
            "1"
        );
    });
}

#[test]
fn rust_fallback_rewriters_match_sql_rules() {
    let mapping = sample_mapping();
    let items = mapping.table("items").unwrap();
    assert_eq!(
        migrate::rewrite_blob_pair("3:5:", "4:1:EOF", ':', Transform::ColonPairs, items),
        ("1:5:2:1:EOF".to_owned(), String::new())
    );
    let spells = mapping.table("spells").unwrap();
    assert_eq!(
        migrate::rewrite_packed("2,3;", ';', Transform::FirstComma, spells),
        "1,3;"
    );
    let npcs = mapping.table("npcs").unwrap();
    assert_eq!(
        migrate::rewrite_npc_kills("{\"5\":3,\"6\":1}", npcs),
        "{\"2\":3,\"6\":1}"
    );
}
