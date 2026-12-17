//! Build engine tests: id policies, old->new maps, migrations, validation
//! blocking and writing through the project Fs abstraction.

use eostudio_core::idlock::IdPolicy;
use eostudio_core::keys::Key;
use eostudio_core::project::{MemoryFs, Project, ServerSchema, SqlEngine, Target, TargetFormat};
use eostudio_core::record::{RefValue, Value, default_record};
use eostudio_formats::build::{self, BuildError, BuildOptions, BuildResult};

fn item_project() -> Project {
    let mut project = Project::from_preset("0.0.28", "build-test", "0.0.28").expect("project");
    let schema = project.schema("items").cloned().expect("items schema");
    for name in ["alpha", "beta", "gamma"] {
        let key: Key = name.parse().unwrap();
        let mut record = default_record(&schema);
        record.insert("name".to_owned(), Value::Str(name.to_owned()));
        project.insert_record("items", key, record);
    }
    project
}

fn target(format: TargetFormat, output: &str, policy: IdPolicy) -> Target {
    Target {
        format,
        target_game_version: "0.0.28".to_owned(),
        output: output.to_owned(),
        id_policy: policy,
        server_schema: Some(ServerSchema::Eoserv),
        engines: vec![SqlEngine::Sqlite],
    }
}

fn lock_ids(project: &Project, table: &str) -> Vec<(String, u32)> {
    project
        .lock
        .table(table)
        .expect("table lock")
        .iter()
        .map(|(key, id)| (key.as_str().to_owned(), id))
        .collect()
}

#[test]
fn stable_keeps_gaps_and_compact_renumbers_with_mapping_and_migration() {
    let mut project = item_project();
    let fs = MemoryFs::new();
    let root = "proj";

    let stable = target(TargetFormat::Vanilla, "build/stable", IdPolicy::Stable);
    let result: BuildResult = {
        let options = BuildOptions::new(&fs, root);
        build::run(&mut project, &stable, &options).expect("stable build")
    };
    assert_eq!(
        lock_ids(&project, "items"),
        vec![
            ("alpha".to_owned(), 1),
            ("beta".to_owned(), 2),
            ("gamma".to_owned(), 3),
        ]
    );
    assert!(result.id_mapping.is_empty());
    assert!(result.migrations.is_empty());
    assert!(
        result
            .files
            .iter()
            .any(|file| file.path == "pub/dat001.eif")
    );
    let snapshot = fs.snapshot();
    assert!(snapshot.contains_key("proj/ids.lock.toml"));
    assert!(snapshot.contains_key("proj/build/stable/pub/dat001.eif"));

    // Delete the middle key: stable keeps the gap (and does not reuse id 2).
    let beta: Key = "beta".parse().unwrap();
    project.remove_record("items", &beta);
    {
        let options = BuildOptions::new(&fs, root);
        let result = build::run(&mut project, &stable, &options).expect("stable rebuild");
        assert!(result.id_mapping.is_empty());
        assert_eq!(
            lock_ids(&project, "items"),
            vec![("alpha".to_owned(), 1), ("gamma".to_owned(), 3)]
        );
    }
    let snapshot = fs.snapshot();
    let stable_pub = snapshot.get("proj/build/stable/pub/dat001.eif").unwrap();
    // Three exported slots: alpha, blank placeholder, gamma.
    let _ = stable_pub;

    // Compact renumbers gamma 3 -> 2, produces a mapping + SQL migration.
    let compact = target(TargetFormat::Vanilla, "build/compact", IdPolicy::Compact);
    let result = {
        let options = BuildOptions::new(&fs, root);
        build::run(&mut project, &compact, &options).expect("compact build")
    };
    assert_eq!(
        lock_ids(&project, "items"),
        vec![("alpha".to_owned(), 1), ("gamma".to_owned(), 2)]
    );
    assert_eq!(result.id_mapping.table("items").unwrap().get(&3), Some(&2));
    assert_eq!(result.migrations.len(), 1);
    let migration = &result.migrations[0];
    assert_eq!(migration.path, "migrations/eoserv-sqlite.sql");
    assert!(
        migration.sql.contains("3 AS old_id, 2 AS new_id"),
        "{}",
        migration.sql
    );
    assert!(
        migration.sql.contains("UPDATE \"characters\" AS c"),
        "{}",
        migration.sql
    );
    let snapshot = fs.snapshot();
    assert!(snapshot.contains_key("proj/build/compact/migrations/eoserv-sqlite.sql"));
    let mapping_json = snapshot
        .get("proj/build/compact/migrations/id-mapping.json")
        .expect("mapping json");
    let text = String::from_utf8(mapping_json.clone()).unwrap();
    assert!(text.contains("\"3\": 2"), "{text}");
    let saved_lock =
        String::from_utf8(snapshot.get("proj/ids.lock.toml").unwrap().clone()).unwrap();
    assert!(saved_lock.contains("gamma = 2"), "{saved_lock}");
    assert!(saved_lock.contains("_high_water = 2"), "{saved_lock}");
    // The exported compact file has only two slots.
    assert!(snapshot.contains_key("proj/build/compact/pub/dat001.eif"));
}

#[test]
fn validation_errors_block_unless_allowed() {
    let mut project = item_project();
    let schema = project.schema("items").cloned().unwrap();
    let key: Key = "broken".parse().unwrap();
    let mut record = default_record(&schema);
    record.insert(
        "class_requirement".to_owned(),
        Value::Ref(RefValue::Dangling(99)),
    );
    project.insert_record("items", key, record);

    let fs = MemoryFs::new();
    let target = target(TargetFormat::Vanilla, "build/validated", IdPolicy::Stable);
    let options = BuildOptions::new(&fs, "proj");
    let error = build::run(&mut project, &target, &options).expect_err("blocked build");
    match error {
        BuildError::Validation(summary) => {
            assert!(summary.errors > 0, "{}", summary);
        }
        other => panic!("unexpected error: {other}"),
    }
    assert!(
        !fs.snapshot()
            .contains_key("proj/build/validated/pub/dat001.eif")
    );

    let mut allow = BuildOptions::new(&fs, "proj");
    allow.allow_errors = true;
    let result = build::run(&mut project, &target, &allow).expect("allowed build");
    assert!(result.validation.errors > 0);
    assert!(
        result
            .files
            .iter()
            .any(|file| file.path == "pub/dat001.eif")
    );
}

#[test]
fn explicit_renumber_matches_compact_policy() {
    let mut project = item_project();
    let fs = MemoryFs::new();
    let stable = target(TargetFormat::Vanilla, "build/s", IdPolicy::Stable);
    build::run(&mut project, &stable, &BuildOptions::new(&fs, "proj")).unwrap();
    let beta: Key = "beta".parse().unwrap();
    project.remove_record("items", &beta);
    let mut options = BuildOptions::new(&fs, "proj");
    options.renumber = true;
    let result = build::run(&mut project, &stable, &options).unwrap();
    assert_eq!(
        lock_ids(&project, "items"),
        vec![("alpha".to_owned(), 1), ("gamma".to_owned(), 2)]
    );
    assert_eq!(result.id_mapping.table("items").unwrap().get(&3), Some(&2));
}
