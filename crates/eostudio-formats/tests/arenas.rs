use eostudio_core::edit::new_project_map;
use eostudio_core::keys::Key;
use eostudio_core::project::{Fs, MemoryFs, Project};
use eostudio_core::record::{RefValue, Value};
use eostudio_formats::arenas::{self, ArenaSpec, Place};
use eostudio_formats::codec::{Header, encode};
use eostudio_formats::{eoserv, reoserv, vanilla};

fn add_map(project: &mut Project, key: &str, name: &str, id: u32, width: i32, height: i32) -> Key {
    let key = Key::new(key).expect("map key");
    let map = new_project_map(project, name, width, height);
    project.insert_map_document(key.clone(), map);
    project
        .lock
        .insert_if_missing("maps", key.clone(), id)
        .expect("map lock");
    key
}

fn arena_project() -> (Project, Key) {
    let mut project = Project::from_preset("0.3.x", "Arenas").expect("preset");
    let map_key = add_map(&mut project, "pvp_main_arena", "PvP Main Arena", 46, 40, 50);
    let schema = project.schema("arenas").expect("schema").clone();
    let spec = ArenaSpec {
        map_id: 46,
        enabled: true,
        time_ticks: 1500, // 60 original ticks = 93.75 s
        fighters: 4,
        places: vec![
            Place {
                from_x: 11,
                from_y: 44,
                to_x: 12,
                to_y: 24,
            },
            Place {
                from_x: 13,
                from_y: 44,
                to_x: 12,
                to_y: 17,
            },
        ],
    };
    let record = arenas::build_record(
        &schema,
        &spec,
        Value::Ref(eostudio_core::record::RefValue::Key(map_key.clone())),
    );
    project.insert_record("arenas", map_key.clone(), record);
    (project, map_key)
}

#[test]
fn eaf_round_trip_keeps_bytes_and_time() {
    let (mut project, _map_key) = arena_project();
    let exported = vanilla::export_with_losses(&mut project).expect("export");
    let eaf = exported
        .files
        .iter()
        .find(|file| file.path == "pub/dta001.eaf")
        .expect("EAF file");
    assert_eq!(&eaf.bytes[..3], b"EAF");

    let mut imported = Project::from_preset("0.3.x", "Imported").expect("preset");
    let files: Vec<vanilla::VanillaFile> = exported
        .files
        .iter()
        .map(|file| vanilla::VanillaFile {
            path: file.path.clone(),
            bytes: file.bytes.clone(),
        })
        .collect();
    let report = vanilla::import(&files, &mut imported).expect("import");
    assert_eq!(report.counts["arenas"], 1);
    let schema = imported.schema("arenas").expect("schema").clone();
    let (key, record) = imported
        .tables
        .get("arenas")
        .and_then(|records| records.iter().next())
        .expect("arena record");
    assert_eq!(key.as_str(), "pvp_main_arena");
    let spec = arenas::extract(&schema, record, 46);
    assert_eq!(spec.time_ticks, 1500);
    assert_eq!(spec.fighters, 4);
    assert_eq!(spec.places.len(), 2);
    assert_eq!(spec.places[0].from_y, 44);
    assert_eq!(spec.places[1].to_y, 17);

    let again = vanilla::export(&mut imported).expect("re-export");
    let again_eaf = again
        .iter()
        .find(|file| file.path == "pub/dta001.eaf")
        .expect("EAF again");
    assert_eq!(again_eaf.bytes, eaf.bytes);
}

#[test]
fn eaf_refuses_the_adf_tag() {
    let (mut project, _) = arena_project();
    let exported = vanilla::export(&mut project).expect("export");
    let mut eaf = exported
        .into_iter()
        .find(|file| file.path == "pub/dta001.eaf")
        .expect("EAF")
        .bytes;
    eaf[..3].copy_from_slice(b"ADF");
    let mut fresh = Project::from_preset("0.3.x", "ADF").expect("preset");
    let error = vanilla::import(
        &[vanilla::VanillaFile {
            path: "pub/dta001.eaf".into(),
            bytes: eaf,
        }],
        &mut fresh,
    )
    .unwrap_err()
    .to_string();
    assert!(error.contains("ADF"), "{error}");
    assert!(fresh.tables["arenas"].is_empty());
}

#[test]
fn eoserv_arenas_ini_round_trip_keeps_comments_and_reports_bad_spawns() {
    let ini = b"# Arena spawn information\n46.enabled = yes\n46.time = 30\n46.block = 2\n46.spawns = 11,44, 12,24, 13,44, 12,17\n47.enabled = yes\n47.time = 30\n47.block = 2\n47.spawns = 1,2,3\n";
    let mut project = Project::from_preset("0.3.x", "EOSERV Arenas").expect("preset");
    add_map(&mut project, "pvp_main_arena", "PvP Main Arena", 46, 40, 50);
    add_map(&mut project, "second_arena", "Second Arena", 47, 40, 50);
    let report = eoserv::import(
        &[eoserv::EoservFile {
            path: "arenas.ini".into(),
            bytes: ini.to_vec(),
        }],
        &mut project,
    )
    .expect("import arenas.ini");
    assert_eq!(report.counts["arenas"], 1);
    assert!(
        report.warnings.iter().any(|warning| {
            warning.contains("arenas.ini:9") && warning.contains("not whole groups of 4")
        }),
        "{:?}",
        report.warnings
    );
    let schema = project.schema("arenas").expect("schema").clone();
    let record = project.tables["arenas"]
        .values()
        .next()
        .expect("arena record");
    let spec = arenas::extract(&schema, record, 46);
    assert_eq!(spec.time_ticks, 30 * 16);
    assert_eq!(spec.fighters, 2);
    assert_eq!(spec.places.len(), 2);

    let exported = eoserv::export(&mut project).expect("export");
    let file = exported
        .files
        .iter()
        .find(|file| file.path == "arenas.ini")
        .expect("arenas.ini out");
    let text = String::from_utf8(file.bytes.clone()).expect("utf8");
    assert!(text.starts_with("# Arena spawn information"), "{text}");
    assert!(
        text.contains("# PvP Main Arena\n46.enabled = yes\n"),
        "{text}"
    );
    assert!(text.contains("46.time = 30"), "{text}");
    assert!(
        text.contains("46.spawns = 11,44,12,24,13,44,12,17"),
        "{text}"
    );

    // Re-import the exported file into a clean project with the same map and
    // export it again: the section for map 46 keeps its bytes; the removed
    // map 47 arena keys are dropped from the managed lines.
    let mut again = Project::from_preset("0.3.x", "EOSERV Again").expect("preset");
    add_map(&mut again, "pvp_main_arena", "PvP Main Arena", 46, 40, 50);
    eoserv::import(
        &[eoserv::EoservFile {
            path: "arenas.ini".into(),
            bytes: file.bytes.clone(),
        }],
        &mut again,
    )
    .expect("import exported");
    let second = eoserv::export(&mut again).expect("re-export");
    let second_file = second
        .files
        .iter()
        .find(|file| file.path == "arenas.ini")
        .expect("arenas.ini second");
    assert_eq!(second_file.bytes, file.bytes);
}

#[test]
fn eoserv_conversion_rounds_time_to_whole_seconds_with_a_loss() {
    let ini = b"46.enabled = yes\n46.time = 30\n46.block = 4\n46.spawns = 11,44,12,24\n";
    let mut project = Project::from_preset("0.3.x", "Times").expect("preset");
    add_map(&mut project, "pvp_main_arena", "PvP Main Arena", 46, 40, 50);
    eoserv::import(
        &[eoserv::EoservFile {
            path: "arenas.ini".into(),
            bytes: ini.to_vec(),
        }],
        &mut project,
    )
    .expect("import");
    assert_eq!(project.tables["arenas"].len(), 1);
    let spec = arenas::extract(
        project.schema("arenas").unwrap_or_else(|| panic!("schema")),
        project.tables["arenas"].values().next().expect("record"),
        46,
    );
    assert_eq!(spec.time_ticks, 30 * 16);
    // 30 real seconds is 19.2 original ticks; the EAF rounds to 19 (29.6875 s).
    let exported = vanilla::export_with_losses(&mut project).expect("export eaf");
    assert!(
        exported
            .losses
            .entries()
            .iter()
            .any(|entry| entry.code == "time-rounded" && entry.table == "arenas"),
        "{:?}",
        exported.losses
    );
    let eaf = exported
        .files
        .iter()
        .find(|file| file.path == "pub/dta001.eaf")
        .expect("eaf");
    assert_eq!(eaf.bytes.len(), 10 + 6 + 4);
}

#[test]
fn arena_time_helpers_round_trip_all_three_formats() {
    // EAF 60 = 93.75 s, written back as 60.
    let ticks = arenas::eaf_time_to_ticks(60);
    assert_eq!(ticks, 1500);
    assert_eq!(arenas::seconds_text(ticks), "93.75");
    assert_eq!(arenas::ticks_to_eaf_time(ticks), (60, false));
    // EOSERV/REOSERV 90 s = 1440 ticks.
    let ticks = arenas::real_seconds_to_ticks(90);
    assert_eq!(arenas::seconds_text(ticks), "90");
    assert_eq!(arenas::ticks_to_real_seconds(ticks), (90, false));
    assert_eq!(arenas::parse_seconds_text("140.625"), Some(2250));
    assert_eq!(arenas::seconds_text(2250), "140.625");
    assert_eq!(arenas::eaf_time_to_ticks(90), 2250);
}

#[test]
fn builtin_arenas_import_the_five_original_maps_and_export_to_reoserv() {
    let mut project = Project::from_preset("0.3.x", "Built-in Arenas").expect("preset");
    for (map_id, key, name) in [
        (46, "pvp_main_arena", "PvP Main Arena"),
        (137, "pvp_room_1", "PvP Room #1"),
        (138, "pvp_room_2", "PvP Room #2"),
        (183, "small_arena_1", "Small Arena #1"),
        (184, "small_arena_2", "Small Arena #2"),
    ] {
        add_map(&mut project, key, name, map_id, 40, 50);
    }
    let mut conflicts = eostudio_formats::ConflictCounts::default();
    let mut warnings = Vec::new();
    let mut losses = eostudio_formats::loss::LossReport::new("test", "builtin arenas", "project");
    let count = arenas::import_builtin_arenas(
        &mut project,
        eostudio_formats::ConflictPolicy::Skip,
        &mut conflicts,
        &mut warnings,
        &mut losses,
    );
    assert_eq!(count, 5, "five original arenas");
    assert_eq!(project.tables["arenas"].len(), 5);
    let by_map: std::collections::BTreeMap<i64, usize> = arenas::project_arenas(&project)
        .into_iter()
        .map(|(_, map_id, spec)| (map_id, spec.places.len()))
        .collect();
    assert_eq!(
        by_map,
        [(46, 8), (137, 2), (138, 2), (183, 5), (184, 5)]
            .into_iter()
            .collect()
    );
    let exported = eostudio_formats::reoserv::export(&mut project).expect("reoserv export");
    let ron = exported
        .files
        .iter()
        .find(|file| file.path == "config/Arenas.ron")
        .expect("Arenas.ron");
    let text = String::from_utf8(ron.bytes.clone()).expect("utf8");
    for map_id in [46, 137, 138, 183, 184] {
        assert!(text.contains(&format!("map: {map_id},")), "{text}");
    }
}

#[test]
fn import_flow_offers_builtin_arenas_for_a_vanilla_server_folder() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping built-in arena detection test: test data is missing");
        return;
    };
    let map = std::fs::read(server.join("maps/00001.emf")).expect("map bytes");
    let input = eostudio_formats::import_flow::InputFile {
        path: server.join("maps/00001.emf").to_string_lossy().into_owned(),
        relative: "maps/00001.emf".to_owned(),
        origin: server.to_string_lossy().into_owned(),
        bytes: map,
        modified: None,
    };
    let discovery = eostudio_formats::import_flow::detect(&[input]);
    let row = discovery
        .rows
        .iter()
        .find(|row| row.id == eostudio_formats::import_flow::DataSetId::BuiltinArenas)
        .expect("built-in arenas row");
    assert_eq!(row.label, "Arenas built into the original server");
    assert_eq!(
        row.format,
        eostudio_formats::import_flow::DetectedFormat::BuiltinArenas
    );
    assert!(row.selectable(), "built-in arenas row can be selected");

    // A REOSERV Arenas.ron is detected as the arenas table instead.
    let ron = eostudio_formats::import_flow::InputFile {
        path: "/tmp/reoserv/config/Arenas.ron".to_owned(),
        relative: "config/Arenas.ron".to_owned(),
        origin: "/tmp/reoserv".to_owned(),
        bytes: b"( arenas: [] )\n".to_vec(),
        modified: None,
    };
    let discovery = eostudio_formats::import_flow::detect(&[ron]);
    let row = discovery
        .rows
        .iter()
        .find(|row| row.id == eostudio_formats::import_flow::DataSetId::Table("arenas".to_owned()))
        .expect("reoserv arenas row");
    assert_eq!(
        row.format,
        eostudio_formats::import_flow::DetectedFormat::ReoservData
    );
    assert!(
        !discovery
            .rows
            .iter()
            .any(|row| row.id == eostudio_formats::import_flow::DataSetId::BuiltinArenas),
        "no built-in row when the folder has its own arena file"
    );
}

fn target_with_custom_arena_key() -> (Project, String) {
    let mut target = Project::from_preset("0.3.x", "Target").expect("preset");
    let map_key = add_map(&mut target, "pvp_main_arena", "PvP Main Arena", 46, 40, 50);
    let schema = target.schema("arenas").expect("schema").clone();
    let spec = ArenaSpec {
        map_id: 46,
        enabled: true,
        time_ticks: 160,
        fighters: 1,
        places: Vec::new(),
    };
    let record = arenas::build_record(
        &schema,
        &spec,
        Value::Ref(eostudio_core::record::RefValue::Key(map_key)),
    );
    let custom_key = Key::new("custom_arena").expect("key");
    target.insert_record("arenas", custom_key.clone(), record);
    target
        .lock
        .insert_if_missing("arenas", custom_key.clone(), 99)
        .expect("lock arena");
    (target, custom_key.as_str().to_owned())
}

#[test]
fn overwrite_matches_the_existing_arena_by_map_not_key() {
    use eostudio_formats::ConflictPolicy;
    let (mut source, _) = arena_project();
    let exported = vanilla::export_with_losses(&mut source).expect("vanilla export");
    let files: Vec<vanilla::VanillaFile> = exported
        .files
        .into_iter()
        .filter(|file| file.path == "pub/dta001.eaf")
        .collect();
    let (mut target, _) = target_with_custom_arena_key();
    vanilla::import_with_policy(&files, &mut target, ConflictPolicy::Overwrite).expect("import");
    assert_eq!(target.tables["arenas"].len(), 1, "no duplicate map arena");
    assert!(target.tables["arenas"].contains_key(&Key::new("custom_arena").unwrap()));
    let schema = target.schema("arenas").expect("schema").clone();
    let spec = arenas::extract(
        &schema,
        &target.tables["arenas"][&Key::new("custom_arena").unwrap()],
        46,
    );
    assert_eq!(
        spec.places.len(),
        2,
        "the existing key was overwritten by map"
    );
    assert_eq!(spec.time_ticks, 1500);

    let (mut source, _) = arena_project();
    let exported = eoserv::export(&mut source).expect("eoserv export");
    let files: Vec<eoserv::EoservFile> = exported
        .files
        .into_iter()
        .filter(|file| file.path == "arenas.ini")
        .collect();
    let (mut target, _) = target_with_custom_arena_key();
    eoserv::import_with_policy(&files, &mut target, ConflictPolicy::Overwrite).expect("import");
    assert_eq!(target.tables["arenas"].len(), 1);
    let schema = target.schema("arenas").expect("schema").clone();
    let spec = arenas::extract(
        &schema,
        &target.tables["arenas"][&Key::new("custom_arena").unwrap()],
        46,
    );
    assert_eq!(spec.time_ticks, 1504);
    assert_eq!(spec.places.len(), 2);

    let (mut source, _) = arena_project();
    let exported = eostudio_formats::reoserv::export(&mut source).expect("reoserv export");
    let files: Vec<eostudio_formats::reoserv::ReoservFile> = exported
        .files
        .into_iter()
        .filter(|file| file.path == "config/Arenas.ron")
        .collect();
    let (mut target, _) = target_with_custom_arena_key();
    eostudio_formats::reoserv::import_with_policy(&files, &mut target, ConflictPolicy::Overwrite)
        .expect("import");
    assert_eq!(target.tables["arenas"].len(), 1);
    let schema = target.schema("arenas").expect("schema").clone();
    let spec = arenas::extract(
        &schema,
        &target.tables["arenas"][&Key::new("custom_arena").unwrap()],
        46,
    );
    assert_eq!(spec.time_ticks, 1504);
    assert_eq!(spec.places.len(), 2);

    let (mut source, _) = arena_project();
    let exported = eostudio_formats::deep::export(&mut source).expect("deep export");
    let files: Vec<eostudio_formats::deep::DeepFile> = exported
        .files
        .into_iter()
        .filter(|file| file.path == "pub/dta001.eaf")
        .collect();
    let (mut target, _) = target_with_custom_arena_key();
    eostudio_formats::deep::import_with_policy(&files, &mut target, ConflictPolicy::Overwrite)
        .expect("import");
    assert_eq!(target.tables["arenas"].len(), 1);
    let schema = target.schema("arenas").expect("schema").clone();
    let spec = arenas::extract(
        &schema,
        &target.tables["arenas"][&Key::new("custom_arena").unwrap()],
        46,
    );
    assert_eq!(spec.time_ticks, 1500);
    assert_eq!(spec.places.len(), 2);

    // Skip keeps the existing custom arena untouched.
    let (mut source, _) = arena_project();
    let exported = eoserv::export(&mut source).expect("eoserv export");
    let files: Vec<eoserv::EoservFile> = exported
        .files
        .into_iter()
        .filter(|file| file.path == "arenas.ini")
        .collect();
    let (mut target, _) = target_with_custom_arena_key();
    eoserv::import_with_policy(&files, &mut target, ConflictPolicy::Skip).expect("import");
    let schema = target.schema("arenas").expect("schema").clone();
    let spec = arenas::extract(
        &schema,
        &target.tables["arenas"][&Key::new("custom_arena").unwrap()],
        46,
    );
    assert_eq!(spec.time_ticks, 160, "skip keeps the existing record");
    assert!(spec.places.is_empty());
}

/// An arena is the same one only when it is on the same map. A project arena
/// that was moved to another map keeps its contents, even when the imported
/// arena would get its key.
#[test]
fn overwrite_never_replaces_an_arena_on_another_map() {
    for format in ["vanilla", "eoserv", "builtin"] {
        let (mut source, _) = arena_project();
        let (mut target, key) = arena_project();
        let other = add_map(&mut target, "other_map", "Other Map", 47, 30, 30);
        let schema = target.schema("arenas").expect("schema").clone();
        let moved = arenas::build_record(
            &schema,
            &ArenaSpec {
                map_id: 47,
                enabled: true,
                time_ticks: 800,
                fighters: 2,
                places: Vec::new(),
            },
            Value::Ref(eostudio_core::record::RefValue::Key(other)),
        );
        target.insert_record("arenas", key.clone(), moved.clone());

        let policy = eostudio_formats::ConflictPolicy::Overwrite;
        match format {
            "vanilla" => {
                let files: Vec<vanilla::VanillaFile> = vanilla::export(&mut source)
                    .expect("export")
                    .into_iter()
                    .filter(|file| file.path == "pub/dta001.eaf")
                    .collect();
                assert_eq!(files.len(), 1);
                vanilla::import_with_policy(&files, &mut target, policy).expect("import");
            }
            "eoserv" => {
                let files = [eoserv::EoservFile {
                    path: "arenas.ini".to_owned(),
                    bytes: b"46.enabled = 1\n46.time = 60\n46.block = 4\n46.spawns = 11,44,12,24\n"
                        .to_vec(),
                }];
                eoserv::import_with_policy(&files, &mut target, policy).expect("import");
            }
            _ => {
                arenas::import_builtin_arenas(
                    &mut target,
                    policy,
                    &mut eostudio_formats::ConflictCounts::default(),
                    &mut Vec::new(),
                    &mut eostudio_formats::loss::LossReport::default(),
                );
            }
        }
        assert_eq!(target.tables["arenas"][&key], moved, "{format}");
        let on_map_46 = arenas::project_arenas(&target)
            .into_iter()
            .filter(|(_, map_id, _)| *map_id == 46)
            .count();
        assert_eq!(on_map_46, 1, "{format}");
    }
}

#[test]
fn reoserv_export_reimports_to_the_same_project_content() {
    let mut project = Project::from_preset("0.3.x", "Reoserv Roundtrip").expect("preset");
    let map_key = add_map(&mut project, "pvp_main_arena", "PvP Main Arena", 46, 40, 50);
    let schema = project.schema("arenas").expect("schema").clone();
    let spec = ArenaSpec {
        map_id: 46,
        enabled: true,
        time_ticks: 1504,
        fighters: 4,
        places: vec![
            Place {
                from_x: 11,
                from_y: 44,
                to_x: 12,
                to_y: 24,
            },
            Place {
                from_x: 13,
                from_y: 44,
                to_x: 12,
                to_y: 17,
            },
        ],
    };
    let record = arenas::build_record(
        &schema,
        &spec,
        Value::Ref(eostudio_core::record::RefValue::Key(map_key.clone())),
    );
    project.insert_record("arenas", map_key, record);
    let exported = eostudio_formats::reoserv::export(&mut project).expect("export");
    let mut second = Project::from_preset("0.3.x", "Reoserv Roundtrip").expect("second");
    add_map(&mut second, "pvp_main_arena", "PvP Main Arena", 46, 40, 50);
    eostudio_formats::reoserv::import(&exported.files, &mut second).expect("reimport");
    assert_eq!(project.tables, second.tables);
}

fn empty_eaf_bytes(project: &Project) -> Vec<u8> {
    let schema = project.schema("arenas").expect("arenas schema");
    encode(
        schema,
        "vanilla",
        &Header {
            magic: Some("EAF".into()),
            checksums: vec![0, 0],
            record_count: None,
            version: Some(1),
        },
        &[],
    )
    .expect("encode empty EAF")
}

fn add_arena_record(project: &mut Project, key: &str, spec: &ArenaSpec, map: Value) {
    let schema = project.schema("arenas").expect("schema").clone();
    let record = arenas::build_record(&schema, spec, map);
    project.insert_record("arenas", Key::new(key).expect("key"), record);
}

#[test]
fn eoserv_arenas_ini_is_written_only_for_arenas_or_an_imported_file() {
    // A fresh project with no arenas must not overwrite an existing server's
    // arenas.ini with an empty file.
    let mut fresh = Project::from_preset("0.3.x", "Fresh").expect("preset");
    let exported = eoserv::export(&mut fresh).expect("export");
    assert!(
        !exported.files.iter().any(|file| file.path == "arenas.ini"),
        "no arena file for a project with no arenas"
    );

    // An imported empty file is kept in the output.
    let mut imported = Project::from_preset("0.3.x", "Imported").expect("preset");
    eoserv::import(
        &[eoserv::EoservFile {
            path: "arenas.ini".into(),
            bytes: Vec::new(),
        }],
        &mut imported,
    )
    .expect("import empty arenas.ini");
    assert!(imported.manifest.file_was_imported("arenas.ini"));
    let exported = eoserv::export(&mut imported).expect("export imported");
    let file = exported
        .files
        .iter()
        .find(|file| file.path == "arenas.ini")
        .expect("imported empty arenas.ini round-trips");
    let text = String::from_utf8(file.bytes.clone()).expect("utf8");
    assert!(
        !text
            .lines()
            .any(|line| !line.starts_with('#') && line.contains('=')),
        "no data lines: {text}"
    );

    // Removing the last arena keeps the file after it was imported.
    let (mut project, _) = arena_project();
    let files = eoserv::export(&mut project).expect("export one arena");
    assert!(files.files.iter().any(|file| file.path == "arenas.ini"));
    let mut reloaded = Project::from_preset("0.3.x", "Reloaded").expect("preset");
    add_map(
        &mut reloaded,
        "pvp_main_arena",
        "PvP Main Arena",
        46,
        40,
        50,
    );
    eoserv::import(
        &[eoserv::EoservFile {
            path: "arenas.ini".into(),
            bytes: files
                .files
                .iter()
                .find(|file| file.path == "arenas.ini")
                .expect("arenas.ini")
                .bytes
                .clone(),
        }],
        &mut reloaded,
    )
    .expect("import");
    reloaded.tables.get_mut("arenas").expect("table").clear();
    let exported = eoserv::export(&mut reloaded).expect("export after removal");
    assert!(
        exported.files.iter().any(|file| file.path == "arenas.ini"),
        "the imported file stays after the last arena is removed"
    );

    // An arena that is disabled is still a project arena and keeps the file.
    let mut disabled = Project::from_preset("0.3.x", "Disabled").expect("preset");
    let map_key = add_map(
        &mut disabled,
        "pvp_main_arena",
        "PvP Main Arena",
        46,
        40,
        50,
    );
    add_arena_record(
        &mut disabled,
        "pvp_main_arena",
        &ArenaSpec {
            map_id: 46,
            enabled: false,
            time_ticks: 60 * 16,
            fighters: 4,
            places: Vec::new(),
        },
        Value::Ref(RefValue::Key(map_key)),
    );
    let exported = eoserv::export(&mut disabled).expect("export disabled");
    let text = String::from_utf8(
        exported
            .files
            .iter()
            .find(|file| file.path == "arenas.ini")
            .expect("disabled arena still writes arenas.ini")
            .bytes
            .clone(),
    )
    .expect("utf8");
    assert!(text.contains("46.enabled = no"), "{text}");

    // An arena left out of the target with a loss still counts.
    let mut lost = Project::from_preset("0.3.x", "Lost").expect("preset");
    add_arena_record(
        &mut lost,
        "arena_without_map",
        &ArenaSpec {
            map_id: 0,
            enabled: true,
            time_ticks: 60,
            fighters: 1,
            places: Vec::new(),
        },
        Value::Ref(RefValue::None),
    );
    let exported = eoserv::export(&mut lost).expect("export lost");
    assert!(
        exported
            .losses
            .entries()
            .iter()
            .any(|entry| entry.code == "arena-no-map"),
        "{}",
        exported.losses.to_text()
    );
    let file = exported
        .files
        .iter()
        .find(|file| file.path == "arenas.ini")
        .expect("a dropped arena still writes the file");
    assert!(
        !String::from_utf8_lossy(&file.bytes)
            .lines()
            .any(|line| !line.starts_with('#') && line.contains('=')),
        "no data lines"
    );
}

#[test]
fn reoserv_arenas_file_is_written_only_for_arenas_or_an_imported_file() {
    let mut fresh = Project::from_preset("0.3.x", "Fresh").expect("preset");
    let exported = reoserv::export(&mut fresh).expect("export");
    assert!(
        !exported
            .files
            .iter()
            .any(|file| file.path == "config/Arenas.ron"),
        "no arena file for a project with no arenas"
    );

    let mut imported = Project::from_preset("0.3.x", "Imported").expect("preset");
    reoserv::import(
        &[reoserv::ReoservFile {
            path: "config/Arenas.ron".into(),
            bytes: b"(\n  arenas: []\n)\n".to_vec(),
        }],
        &mut imported,
    )
    .expect("import empty Arenas.ron");
    assert!(imported.manifest.file_was_imported("config/Arenas.ron"));
    let exported = reoserv::export(&mut imported).expect("export imported");
    let file = exported
        .files
        .iter()
        .find(|file| file.path == "config/Arenas.ron")
        .expect("imported empty Arenas.ron round-trips");
    let text = String::from_utf8(file.bytes.clone()).expect("utf8");
    assert!(text.contains("arenas: []"), "{text}");

    // Removing the last arena keeps the file after it was imported.
    let (mut project, _) = arena_project();
    let files = reoserv::export(&mut project).expect("export one arena");
    let mut reloaded = Project::from_preset("0.3.x", "Reloaded").expect("preset");
    add_map(
        &mut reloaded,
        "pvp_main_arena",
        "PvP Main Arena",
        46,
        40,
        50,
    );
    reoserv::import(
        &[reoserv::ReoservFile {
            path: "config/Arenas.ron".into(),
            bytes: files
                .files
                .iter()
                .find(|file| file.path == "config/Arenas.ron")
                .expect("Arenas.ron")
                .bytes
                .clone(),
        }],
        &mut reloaded,
    )
    .expect("import");
    reloaded.tables.get_mut("arenas").expect("table").clear();
    let exported = reoserv::export(&mut reloaded).expect("export after removal");
    let file = exported
        .files
        .iter()
        .find(|file| file.path == "config/Arenas.ron")
        .expect("the imported file stays after the last arena is removed");
    assert!(String::from_utf8_lossy(&file.bytes).contains("arenas: []"));

    // A disabled arena (left out of REOSERV with a loss) still writes the file.
    let mut disabled = Project::from_preset("0.3.x", "Disabled").expect("preset");
    let map_key = add_map(
        &mut disabled,
        "pvp_main_arena",
        "PvP Main Arena",
        46,
        40,
        50,
    );
    add_arena_record(
        &mut disabled,
        "pvp_main_arena",
        &ArenaSpec {
            map_id: 46,
            enabled: false,
            time_ticks: 60 * 16,
            fighters: 4,
            places: Vec::new(),
        },
        Value::Ref(RefValue::Key(map_key)),
    );
    let exported = reoserv::export(&mut disabled).expect("export disabled");
    assert!(
        exported
            .losses
            .entries()
            .iter()
            .any(|entry| entry.code == "disabled-arena-left-out"),
        "{}",
        exported.losses.to_text()
    );
    let file = exported
        .files
        .iter()
        .find(|file| file.path == "config/Arenas.ron")
        .expect("a disabled arena still writes the file");
    assert!(String::from_utf8_lossy(&file.bytes).contains("arenas: []"));
}

#[test]
fn vanilla_eaf_is_written_only_for_arenas_or_an_imported_file() {
    let mut fresh = Project::from_preset("0.3.x", "Fresh").expect("preset");
    let exported = vanilla::export(&mut fresh).expect("export");
    assert!(
        !exported.iter().any(|file| file.path == "pub/dta001.eaf"),
        "no arena file for a project with no arenas"
    );

    // An empty imported EAF round-trips as an empty EAF.
    let mut imported = Project::from_preset("0.3.x", "Imported").expect("preset");
    let bytes = empty_eaf_bytes(&imported);
    vanilla::import(
        &[vanilla::VanillaFile {
            path: "pub/dta001.eaf".into(),
            bytes: bytes.clone(),
        }],
        &mut imported,
    )
    .expect("import empty EAF");
    let exported = vanilla::export(&mut imported).expect("export imported");
    let file = exported
        .iter()
        .find(|file| file.path == "pub/dta001.eaf")
        .expect("imported empty EAF round-trips");
    assert_eq!(file.bytes, bytes);

    // Removing the last arena keeps the file after it was imported.
    let (mut project, _) = arena_project();
    let files = vanilla::export(&mut project).expect("export one arena");
    let eaf = files
        .iter()
        .find(|file| file.path == "pub/dta001.eaf")
        .expect("EAF")
        .bytes
        .clone();
    let mut reloaded = Project::from_preset("0.3.x", "Reloaded").expect("preset");
    add_map(
        &mut reloaded,
        "pvp_main_arena",
        "PvP Main Arena",
        46,
        40,
        50,
    );
    vanilla::import(
        &[vanilla::VanillaFile {
            path: "pub/dta001.eaf".into(),
            bytes: eaf,
        }],
        &mut reloaded,
    )
    .expect("import");
    reloaded.tables.get_mut("arenas").expect("table").clear();
    let exported = vanilla::export(&mut reloaded).expect("export after removal");
    assert!(
        exported.iter().any(|file| file.path == "pub/dta001.eaf"),
        "the imported file stays after the last arena is removed"
    );

    // A project with one (even disabled) arena writes the EAF.
    let mut disabled = Project::from_preset("0.3.x", "Disabled").expect("preset");
    let map_key = add_map(
        &mut disabled,
        "pvp_main_arena",
        "PvP Main Arena",
        46,
        40,
        50,
    );
    add_arena_record(
        &mut disabled,
        "pvp_main_arena",
        &ArenaSpec {
            map_id: 46,
            enabled: false,
            time_ticks: 60 * 16,
            fighters: 4,
            places: Vec::new(),
        },
        Value::Ref(RefValue::Key(map_key)),
    );
    let exported = vanilla::export(&mut disabled).expect("export disabled");
    assert!(
        exported.iter().any(|file| file.path == "pub/dta001.eaf"),
        "a disabled arena still writes pub/dta001.eaf"
    );
}

#[test]
fn old_0_1_0_project_never_gets_an_empty_arena_file() {
    let fs = MemoryFs::new();
    let mut old = Project::from_preset("0.3.x", "Old Project").expect("preset");
    // Release 0.1.0 had no arena table; an imported arena file lived only in
    // the legacy passthrough folder.
    old.schemas.shift_remove("arenas");
    old.tables.shift_remove("arenas");
    old.schema_files.shift_remove("arenas");
    old.save(&fs, "old").expect("save old project");
    for (path, bytes) in [
        (
            "old/passthrough/eoserv/arenas.ini",
            b"46.enabled = yes\n".as_slice(),
        ),
        (
            "old/passthrough/reoserv/config/Arenas.ron",
            b"(\n  arenas: []\n)\n".as_slice(),
        ),
        ("old/passthrough/server/pub/dta001.eaf", b"EAF".as_slice()),
        ("old/passthrough/server/marker.txt", b"marker".as_slice()),
    ] {
        fs.write(path, bytes).expect("write passthrough fixture");
    }
    let mut loaded = Project::load(&fs, "old").expect("0.1.0 project opens");
    assert_eq!(loaded.tables["arenas"].len(), 0);
    assert!(
        !loaded.manifest.file_was_imported("arenas.ini")
            && !loaded.manifest.file_was_imported("config/Arenas.ron"),
        "a 0.1.0 manifest does not claim an arena file was imported"
    );
    let eoserv_export = eoserv::export(&mut loaded).expect("export eoserv");
    assert!(
        !eoserv_export
            .files
            .iter()
            .any(|file| file.path == "arenas.ini"),
        "an old project must not overwrite an EOSERV server's arenas.ini"
    );
    let reoserv_export = reoserv::export(&mut loaded).expect("export reoserv");
    assert!(
        !reoserv_export
            .files
            .iter()
            .any(|file| file.path == "config/Arenas.ron"),
        "an old project must not overwrite a REOSERV server's Arenas.ron"
    );
    let vanilla_export = vanilla::export(&mut loaded).expect("export vanilla");
    assert!(
        !vanilla_export
            .iter()
            .any(|file| file.path == "pub/dta001.eaf"),
        "an old project must not overwrite an existing EAF with an empty one"
    );
}
