use super::harness::*;

use crate::msg::FindMsg;
use crate::shell::dock;
use eostudio_core::map::{MapGraphicLayer, MapHeader, MapItem, MapSign, MapSpawn, ProjectMap};
use eostudio_core::project::blank_record;
use eostudio_core::search::{
    self, SearchGroup, SearchJob, SearchLocation, SearchQuery, SearchScope,
};

fn key(name: &str) -> Key {
    Key::new(name).expect("valid key")
}

fn synthetic_find_project() -> Project {
    let mut project =
        Project::from_preset("0.3.x", "Find Test Project", "0.3.x").expect("create preset");

    let classes_schema = project.schema("classes").expect("classes schema").clone();
    let mut warrior = blank_record(&classes_schema);
    warrior.insert("name".into(), Value::Str("Warrior".into()));
    project.insert_record("classes", key("warrior"), warrior);

    let items_schema = project.schema("items").expect("items schema").clone();
    let mut blade = blank_record(&items_schema);
    blade.insert("name".into(), Value::Str("Wraith Blade".into()));
    blade.insert("type".into(), Value::Enum("Weapon".into()));
    blade.insert(
        "class_requirement".into(),
        Value::Ref(RefValue::Key(key("warrior"))),
    );
    blade.insert("graphic_id".into(), Value::Int(1));
    project.insert_record("items", key("wraith_blade"), blade);

    let mut blade2 = blank_record(&items_schema);
    blade2.insert("name".into(), Value::Str("Wraithblade".into()));
    blade2.insert("graphic_id".into(), Value::Int(2));
    project.insert_record("items", key("wraithblade"), blade2);

    let npcs_schema = project.schema("npcs").expect("npcs schema").clone();
    let mut guard = blank_record(&npcs_schema);
    guard.insert("name".into(), Value::Str("Wraith Guard".into()));
    guard.insert("type".into(), Value::Enum("Friendly".into()));
    guard.insert("graphic_id".into(), Value::Int(3));
    project.insert_record("npcs", key("wraith_guard"), guard);

    let drops_schema = project.schema("drops").expect("drops schema").clone();
    let mut drops = blank_record(&drops_schema);
    drops.insert(
        "npc_id".into(),
        Value::Ref(RefValue::Key(key("wraith_guard"))),
    );
    let mut row = Record::new();
    row.insert(
        "item_id".into(),
        Value::Ref(RefValue::Key(key("wraith_blade"))),
    );
    row.insert("min_amount".into(), Value::Int(1));
    row.insert("max_amount".into(), Value::Int(1));
    row.insert("rate".into(), Value::Int(100));
    drops.insert("drops".into(), Value::List(vec![Value::Struct(row)]));
    project.push_attached("drops", &key("wraith_guard"), drops);

    let talk_schema = project.schema("talk").expect("talk schema").clone();
    let mut talk = blank_record(&talk_schema);
    talk.insert(
        "npc_id".into(),
        Value::Ref(RefValue::Key(key("wraith_guard"))),
    );
    let mut message = Record::new();
    message.insert("message".into(), Value::Str("Beware the wraith".into()));
    talk.insert("messages".into(), Value::List(vec![Value::Struct(message)]));
    project.push_attached("talk", &key("wraith_guard"), talk);

    let map = ProjectMap {
        header: MapHeader {
            rid: [0, 0],
            name: "Wraith Hollow".into(),
            map_type: 0,
            timed_effect: 0,
            music_id: 0,
            music_control: 0,
            ambient_sound_id: 0,
            width: 30,
            height: 30,
            fill_tile: 0,
            map_available: true,
            can_scroll: true,
            relog_x: 0,
            relog_y: 0,
            reserved_header_byte: 0,
        },
        npcs: vec![MapSpawn {
            x: 5,
            y: 6,
            npc: RefValue::Key(key("wraith_guard")),
            spawn_type: 0,
            spawn_time: 0,
            amount: 1,
        }],
        legacy_door_keys: Vec::new(),
        items: vec![MapItem {
            x: 7,
            y: 8,
            key: 0,
            chest_slot: 0,
            item: RefValue::Key(key("wraith_blade")),
            spawn_time: 0,
            amount: 1,
        }],
        tile_spec_rows: Vec::new(),
        warp_rows: Vec::new(),
        graphic_layers: std::array::from_fn(|_| MapGraphicLayer { rows: Vec::new() }),
        signs: vec![MapSign {
            x: 3,
            y: 4,
            title: "Wraith sign".into(),
            message: "Turn back, wraith".into(),
            raw: None,
        }],
    };
    project.insert_map(key("wraith_hollow"), map);

    let outpost = ProjectMap {
        header: MapHeader {
            rid: [0, 0],
            name: "Far Outpost".into(),
            map_type: 0,
            timed_effect: 0,
            music_id: 0,
            music_control: 0,
            ambient_sound_id: 0,
            width: 20,
            height: 20,
            fill_tile: 0,
            map_available: true,
            can_scroll: true,
            relog_x: 0,
            relog_y: 0,
            reserved_header_byte: 0,
        },
        npcs: Vec::new(),
        legacy_door_keys: Vec::new(),
        items: Vec::new(),
        tile_spec_rows: Vec::new(),
        warp_rows: vec![eostudio_core::map::MapWarpRow {
            y: 9,
            tiles: vec![eostudio_core::map::MapWarpRowTile {
                x: 10,
                warp: eostudio_core::map::MapWarp {
                    destination_map: RefValue::Key(key("wraith_hollow")),
                    destination_x: 1,
                    destination_y: 1,
                    level_required: 0,
                    door: 0,
                },
            }],
        }],
        graphic_layers: std::array::from_fn(|_| MapGraphicLayer { rows: Vec::new() }),
        signs: Vec::new(),
    };
    project.insert_map(key("far_outpost"), outpost);

    let edf = "encoding = \"plain\"\nlines = [\n  \"Hello Wraith\",\n  \"Nothing here\",\n]\ntrailing_newline = true\n";
    project.insert_client_file("strings/dat001.toml".into(), edf.as_bytes().to_vec());
    let help = "<normal noicon>Wraith help page\nSecond line\n";
    project.insert_client_file("help/wraith_guide.txt".into(), help.as_bytes().to_vec());
    project
}

#[test]
fn find_core_synthetic_project_covers_schema_walk_options_and_cancel() {
    let project = synthetic_find_project();
    let scope = SearchScope::all(&project);
    let query = SearchQuery::new("Wraith", scope.clone());
    let results = search::search(&project, &query);
    assert!(!results.is_empty());

    // Every result carries the query ranges inside its text.
    for result in &results {
        assert!(!result.ranges.is_empty());
        for range in &result.ranges {
            assert!(range.start < range.end && range.end <= result.text.len());
            assert_eq!(result.text[range.clone()].to_lowercase(), "wraith");
        }
    }

    let has_record_field = |table: &str, key_name: &str, path: &str, text: &str| {
        results.iter().any(|m| {
            matches!(
                &m.location,
                SearchLocation::Record { table: t, key: k, path: Some(p) }
                    if t == table && k.as_str() == key_name && p.as_str() == path
            ) && m.text == text
        })
    };
    assert!(has_record_field(
        "items",
        "wraith_blade",
        "name",
        "Wraith Blade"
    ));
    assert!(has_record_field(
        "npcs",
        "wraith_guard",
        "name",
        "Wraith Guard"
    ));

    // Record key match has no field path.
    assert!(results.iter().any(|m| {
        matches!(
            &m.location,
            SearchLocation::Record { table, key: k, path: None }
                if table == "items" && k.as_str() == "wraithblade"
        ) && m.text == "wraithblade"
    }));

    // Attached list string.
    assert!(results.iter().any(|m| {
        matches!(
            &m.location,
            SearchLocation::Attached { owner_table, owner_key, table, index, path: Some(p) }
                if owner_table == "npcs"
                    && owner_key.as_str() == "wraith_guard"
                    && table == "talk"
                    && *index == 0
                    && p.as_str() == "messages[0].message"
        ) && m.text == "Beware the wraith"
    }));
    // Attached list reference display name (the dropped item's name).
    assert!(results.iter().any(|m| {
        matches!(
            &m.location,
            SearchLocation::Attached { table, index, path: Some(p), .. }
                if table == "drops"
                    && *index == 0
                    && p.as_str() == "drops[0].item_id"
        ) && m.text == "Wraith Blade"
    }));

    // Map name, sign title/message, NPC and item spawn names.
    assert!(results.iter().any(|m| {
        matches!(
            &m.location,
            SearchLocation::Map { key: k, x: None, y: None, field }
                if k.as_str() == "wraith_hollow" && field == "name"
        ) && m.text == "Wraith Hollow"
    }));
    assert!(results.iter().any(|m| {
        matches!(
            &m.location,
            SearchLocation::Map { key: k, x: Some(3), y: Some(4), field }
                if k.as_str() == "wraith_hollow" && field == "signs[0].title"
        ) && m.text == "Wraith sign"
    }));
    assert!(results.iter().any(|m| {
        matches!(
            &m.location,
            SearchLocation::Map { key: k, x: Some(3), y: Some(4), field }
                if k.as_str() == "wraith_hollow" && field == "signs[0].message"
        ) && m.text == "Turn back, wraith"
    }));
    assert!(results.iter().any(|m| {
        matches!(
            &m.location,
            SearchLocation::Map { key: k, x: Some(5), y: Some(6), field }
                if k.as_str() == "wraith_hollow" && field == "npcs[0].npc"
        ) && m.text == "Wraith Guard"
    }));
    assert!(results.iter().any(|m| {
        matches!(
            &m.location,
            SearchLocation::Map { key: k, x: Some(7), y: Some(8), field }
                if k.as_str() == "wraith_hollow" && field == "items[0].item"
        ) && m.text == "Wraith Blade"
    }));

    // EDF line and EHF help page visible line.
    assert!(results.iter().any(|m| {
        matches!(
            &m.location,
            SearchLocation::ClientText { file, line }
                if file == "strings/dat001.toml" && *line == 1
        ) && m.text == "Hello Wraith"
    }));
    assert!(results.iter().any(|m| {
        matches!(
            &m.location,
            SearchLocation::HelpPage { file, line }
                if file == "help/wraith_guide.txt" && *line == 1
        ) && m.text == "Wraith help page"
    }));

    // Enum label and reference display name are found through the schema.
    let enum_results = search::search(&project, &SearchQuery::new("Weapon", scope.clone()));
    assert!(enum_results.iter().any(|m| {
        matches!(
            &m.location,
            SearchLocation::Record { table, key: k, path: Some(p) }
                if table == "items" && k.as_str() == "wraith_blade" && p.as_str() == "type"
        ) && m.text == "Weapon"
    }));
    let ref_results = search::search(&project, &SearchQuery::new("Warrior", scope.clone()));
    assert!(ref_results.iter().any(|m| {
        matches!(
            &m.location,
            SearchLocation::Record { table, key: k, path: Some(p) }
                if table == "items"
                    && k.as_str() == "wraith_blade"
                    && p.as_str() == "class_requirement"
        ) && m.text == "Warrior"
    }));

    // Warp destination map name, including the destination tile.
    let warp_results = search::search(&project, &SearchQuery::new("Wraith Hollow", scope.clone()));
    assert!(warp_results.iter().any(|m| {
        matches!(
            &m.location,
            SearchLocation::Map { key: k, x: Some(10), y: Some(9), field }
                if k.as_str() == "far_outpost" && field == "warps[0][0].destination_map"
        ) && m.text == "Wraith Hollow"
    }));

    // Case sensitivity: lowercase query with match_case skips the capitalised names.
    let mut case_query = SearchQuery::new("wraith", scope.clone());
    case_query.match_case = true;
    let case_results = search::search(&project, &case_query);
    assert!(case_results.iter().any(|m| m.text == "Beware the wraith"));
    assert!(!case_results.iter().any(|m| m.text.contains("Wraith")));

    // Whole word excludes Wraithblade but keeps Wraith Blade.
    let mut word_query = SearchQuery::new("wraith", scope.clone());
    word_query.whole_word = true;
    let word_results = search::search(&project, &word_query);
    assert!(word_results.iter().any(|m| m.text == "Wraith Blade"));
    assert!(!word_results.iter().any(|m| m.text == "Wraithblade"));

    // Incremental stepping and cancellation.
    let mut job = SearchJob::new(&project, SearchQuery::new("Wraith", scope.clone()));
    assert!(job.remaining_tasks() > 1);
    assert!(!job.is_done());
    let first = job.step(&project).expect("first task");
    assert!(first.is_empty() || first.iter().all(|m| !m.ranges.is_empty()));
    assert!(!job.is_done());
    job.cancel();
    assert!(job.is_done());
    assert!(job.step(&project).is_none());
    let fresh = SearchJob::new(&project, SearchQuery::new("Wraith", scope)).run_all(&project);
    assert_eq!(fresh.len(), results.len());
}

fn find_real_project(label: &str) -> Option<(Project, TempDir)> {
    let server = eostudio_testdata::server()?;
    let client_dir = eostudio_testdata::client()?;
    let temp = TempDir::new(label);
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config dir");
    let project = import_test_project_with_client(&server, &client_dir, &project_dir);
    Some((project, temp))
}

#[test]
fn find_real_project_full_search() {
    let Some((project, _temp)) = find_real_project("m5b-find-search") else {
        eprintln!("skipping find_real_project_full_search: test data is missing");
        return;
    };
    let query = SearchQuery::new("wraith", SearchScope::all(&project));
    let results = search::search(&project, &query);
    assert!(!results.is_empty(), "the real project has wraith matches");
}

fn find_result_groups(results: &[eostudio_core::search::SearchMatch]) -> BTreeMap<String, usize> {
    let mut groups = BTreeMap::<String, usize>::new();
    for m in results {
        let group = match m.group() {
            SearchGroup::Table(t) => t,
            SearchGroup::Map => "maps".to_owned(),
            SearchGroup::ClientText => "strings".to_owned(),
            SearchGroup::Help => "help".to_owned(),
            SearchGroup::Quest => "quests".to_owned(),
        };
        *groups.entry(group).or_default() += 1;
    }
    groups
}

#[test]
#[ignore = "perf: run with cargo xtask perf"]
fn perf_find_real_project_full_search() {
    let Some((project, _temp)) = find_real_project("m5b-find-perf") else {
        eprintln!("skipping perf_find_real_project_full_search: test data is missing");
        return;
    };
    let query = SearchQuery::new("wraith", SearchScope::all(&project));
    let start = Instant::now();
    let results = search::search(&project, &query);
    let elapsed = start.elapsed();
    let groups = find_result_groups(&results);
    eprintln!(
        "perf find real-project search for `wraith`: {} matches; groups: {groups:?}",
        results.len()
    );
    assert!(!results.is_empty(), "the real project has wraith matches");
    perf_budget(
        "find full real-project search",
        elapsed.as_secs_f64() * 1000.0,
        10_000.0,
        false,
    );
}

fn drive_find(h: &mut Harness<App>) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let done = {
            let find = &h.app().find;
            !find.is_searching() && find.finished
        };
        if done {
            break;
        }
        assert!(Instant::now() < deadline, "find search timed out");
        h.run_timers();
    }
    let thumb_deadline = Instant::now() + Duration::from_secs(30);
    while h.app().find.pending_count() > 0 {
        assert!(
            Instant::now() < thumb_deadline,
            "thumbnail messages did not arrive"
        );
        let _ = h.wait_for_message(Duration::from_millis(100));
    }
}

fn find_row_for(
    h: &Harness<App>,
    predicate: impl Fn(&eostudio_core::search::SearchMatch) -> bool,
) -> Option<(usize, usize)> {
    let find = &h.app().find;
    let result_index = find.results.iter().position(predicate)?;
    let item_row = find
        .view_rows
        .iter()
        .position(|index| *index == result_index)?;
    Some((item_row, result_index))
}

#[test]
fn find_ctrl_f_groups_results_activates_field_and_map_and_f3() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping find UI test: server test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping find UI test: client test data is missing");
        return;
    };
    let temp = TempDir::new("m5b-find-ui");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    import_tree_test_project(&server, &client_dir, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(
            h.wait_for_message(Duration::from_secs(30)),
            "project load did not deliver a message"
        );
    }

    // Ctrl+F opens and activates the Find results panel and focuses the query.
    h.press_key(InputKey::Char('f'), Modifiers::CTRL);
    let _ = h.render();
    h.run_timers();
    let dock_handle = h.app().dock;
    assert_eq!(
        h.ui()[dock_handle].is_panel_closed(dock::FIND_ID),
        Some(false)
    );
    assert_eq!(
        h.ui()[dock_handle].is_panel_active(dock::FIND_ID),
        Some(true)
    );
    let query = h.app().find.widgets.query;
    assert!(h.has_focus(query), "Ctrl+F focuses the Find query box");

    h.type_text("wraith");
    drive_find(&mut h);

    let results_len = h.app().find.results.len();
    assert!(results_len > 0, "wraith search found results");
    let list = h.app().find.widgets.list;
    let groups = h.ui()[list].group_list().to_vec();
    let titles: Vec<String> = groups
        .iter()
        .map(|group| group.title().to_owned())
        .collect();
    eprintln!("M5-B wraith result groups: {titles:?}");
    assert!(
        titles.iter().any(|title| title.starts_with("Items (")),
        "Items group with a count is shown: {titles:?}"
    );
    assert!(
        titles.iter().any(|title| title.starts_with("NPCs (")),
        "NPCs group with a count is shown: {titles:?}"
    );
    assert!(
        titles.iter().any(|title| title.starts_with("Maps (")),
        "Maps group with a count is shown: {titles:?}"
    );
    assert_eq!(
        groups.iter().map(|group| group.len()).sum::<usize>(),
        results_len,
        "group row counts add up to the result count"
    );
    // The matched substring is bracketed in the Match column.
    let mut highlighted = false;
    for row in 0..results_len {
        let item = h.ui()[list].item(row);
        if item.text(1).contains('[') && item.text(1).to_lowercase().contains("wraith") {
            highlighted = true;
            break;
        }
    }
    assert!(highlighted, "result rows bracket the matched text");

    // Scope checkbox: turning maps off reruns the search without map results.
    h.send(Msg::Find(FindMsg::SetMaps(false)));
    drive_find(&mut h);
    assert!(
        !h.app()
            .find
            .results
            .iter()
            .any(|m| matches!(m.group(), SearchGroup::Map)),
        "unchecking Maps removes map results"
    );
    h.send(Msg::Find(FindMsg::SetMaps(true)));
    drive_find(&mut h);
    assert_eq!(h.app().find.results.len(), results_len);

    // Screenshot: grouped Find results for "wraith" on the real project.
    let _ = h.render();
    save_app_screenshot(&mut h, "m5-b-find-results.png");

    // Activate an NPC name result: opens the record and focuses+selects the field.
    let (record_row, record_result) = find_row_for(&h, |m| {
        matches!(
            &m.location,
            SearchLocation::Record { table, path: Some(path), .. }
                if table == "npcs" && path.as_str() == "name"
        )
    })
    .expect("an NPC name result");
    let (npc_key, expected_name) = {
        let m = &h.app().find.results[record_result];
        let SearchLocation::Record { key, .. } = &m.location else {
            unreachable!();
        };
        (key.clone(), m.text.clone())
    };
    h.send(Msg::Find(FindMsg::Activate(record_row)));
    let record_doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: npc_key.clone(),
    };
    let record_index = doc_index(&h, &record_doc);
    let name_widget = {
        let editor = h.app().documents[record_index]
            .editor
            .as_ref()
            .expect("NPC editor");
        match editor.fields.get(&FieldPath::new("name")) {
            Some(FieldBinding::Str { widget }) => *widget,
            other => panic!("NPC name binding: {other:?}"),
        }
    };
    assert!(
        h.has_focus(name_widget),
        "activating the result focuses the Name field"
    );
    assert_eq!(
        h.ui()[name_widget].selected_text(),
        expected_name,
        "activating the result selects the field text"
    );
    assert_eq!(h.app().find.current, Some(record_row));
    let _ = h.render();
    save_app_screenshot(&mut h, "m5-b-focused-field.png");

    // Activate a map sign/spawn result: opens the map centred on the tile with highlight.
    let (map_row, map_result) = find_row_for(&h, |m| {
        matches!(
            &m.location,
            SearchLocation::Map {
                x: Some(_),
                y: Some(_),
                ..
            }
        )
    })
    .expect("a map entity result");
    let (map_key, tile) = {
        let m = &h.app().find.results[map_result];
        let SearchLocation::Map { key, x, y, .. } = &m.location else {
            unreachable!();
        };
        (key.clone(), (x.unwrap_or(0), y.unwrap_or(0)))
    };
    h.send(Msg::Find(FindMsg::Activate(map_row)));
    let map_doc_key = DocKey::Map(map_key.clone());
    let map_index = doc_index(&h, &map_doc_key);
    let map_state = h.app().documents[map_index]
        .map
        .as_ref()
        .expect("map document");
    assert_eq!(
        map_state.center, tile,
        "map opens centred on the result tile"
    );
    assert_eq!(
        map_state.highlight,
        Some(tile),
        "result tile is highlighted on the map"
    );
    assert_eq!(h.app().find.current, Some(map_row));

    // F3 advances to the next result; Shift+F3 returns to the previous one.
    let next_row = (map_row + 1) % results_len;
    let prev_row = (map_row + results_len - 1) % results_len;
    h.press_key(InputKey::F(3), Modifiers::NONE);
    assert_eq!(
        h.app().find.current,
        Some(next_row),
        "F3 goes to the next result"
    );
    h.press_key(InputKey::F(3), Modifiers::SHIFT);
    assert_eq!(
        h.app().find.current,
        Some(map_row),
        "Shift+F3 goes back to the previous result"
    );
    assert_eq!(h.app().find.current, Some(map_row));
    let _ = prev_row;

    // A help page result opens a read-only text document selected at the matched line.
    h.press_key(InputKey::Char('f'), Modifiers::CTRL);
    h.type_text("admins");
    drive_find(&mut h);
    let (help_row, help_result) = find_row_for(&h, |m| {
        matches!(&m.location, SearchLocation::HelpPage { .. })
    })
    .expect("a help page result for `admins`");
    let help_file = {
        let m = &h.app().find.results[help_result];
        let SearchLocation::HelpPage { file, .. } = &m.location else {
            unreachable!();
        };
        file.clone()
    };
    h.send(Msg::Find(FindMsg::Activate(help_row)));
    let text_doc = DocKey::Text(help_file.clone());
    let text_index = doc_index(&h, &text_doc);
    let memo = h.app().documents[text_index]
        .text
        .expect("text document has a memo");
    assert!(h.has_focus(memo), "text document focuses its memo");
    let (start, end) = h.ui()[memo].selection();
    assert!(start < end, "matched help line is selected");
}

#[test]
fn find_quest_result_opens_quest_at_the_matched_line() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!(
            "skipping find_quest_result_opens_quest_at_the_matched_line: server test data is missing"
        );
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!(
            "skipping find_quest_result_opens_quest_at_the_matched_line: client test data is missing"
        );
        return;
    };
    let temp = TempDir::new("m8-b-find-quest");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    import_tree_test_project(&server, &client_dir, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(
            h.wait_for_message(Duration::from_secs(30)),
            "project load did not deliver a message"
        );
    }

    h.press_key(InputKey::Char('f'), Modifiers::CTRL);
    let _ = h.render();
    h.run_timers();
    h.type_text("Pjedro");
    drive_find(&mut h);
    let (row, result_index) =
        find_row_for(&h, |m| matches!(&m.location, SearchLocation::Quest { .. }))
            .expect("a quest source result");
    let (quest_key, line) = {
        let m = &h.app().find.results[result_index];
        let SearchLocation::Quest { key, line } = &m.location else {
            unreachable!();
        };
        (key.clone(), *line)
    };
    h.send(Msg::Find(FindMsg::Activate(row)));
    let _ = h.render();
    let quest_doc = DocKey::Quest(quest_key.clone());
    let index = doc_index(&h, &quest_doc);
    let memo = h.app().documents[index]
        .text
        .expect("quest document has a memo");
    assert!(h.has_focus(memo), "quest document focuses its memo");
    let expected_text = h
        .app()
        .open
        .as_ref()
        .and_then(|open| open.project.quests.get(&quest_key))
        .map(|source| source.text.clone())
        .expect("quest source exists");
    let memo_text = h.ui()[memo].text().to_owned();
    assert_eq!(memo_text, expected_text.replace("\r\n", "\n"));
    let (start, end) = h.ui()[memo].selection();
    let (expected_start, expected_end) = crate::shell::find::line_char_range(&memo_text, line);
    assert_eq!((start, end), (expected_start, expected_end));
    assert!(start < end, "the matched quest line is selected");
}
