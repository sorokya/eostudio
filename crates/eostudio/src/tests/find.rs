use super::harness::*;

use crate::msg::FindMsg;
use crate::shell::dock;
use eostudio_core::map_model::{MapDocument, entity_record, set_map_name, set_map_size};
use eostudio_core::project::blank_record;
use eostudio_core::search::{
    self, SearchGroup, SearchJob, SearchLocation, SearchQuery, SearchScope,
};

fn key(name: &str) -> Key {
    Key::new(name).expect("valid key")
}

fn synthetic_find_project() -> Project {
    let mut project = Project::from_preset("0.3.x", "Find Test Project").expect("create preset");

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

    let map_schema = project.map_schema().expect("maps schema").clone();
    let mut map = MapDocument::empty(&map_schema);
    set_map_name(&mut map, &map_schema, "Wraith Hollow");
    set_map_size(&mut map, &map_schema, 30, 30);
    map.entity_layers
        .get_mut("spawns")
        .expect("spawns")
        .push(entity_record(
            &map_schema,
            "spawns",
            &[
                ("x", Value::Int(5)),
                ("y", Value::Int(6)),
                ("npc", Value::Ref(RefValue::Key(key("wraith_guard")))),
            ],
        ));
    map.entity_layers
        .get_mut("chests")
        .expect("chests")
        .push(entity_record(
            &map_schema,
            "chests",
            &[
                ("x", Value::Int(7)),
                ("y", Value::Int(8)),
                ("item", Value::Ref(RefValue::Key(key("wraith_blade")))),
            ],
        ));
    map.entity_layers
        .get_mut("signs")
        .expect("signs")
        .push(entity_record(
            &map_schema,
            "signs",
            &[
                ("x", Value::Int(3)),
                ("y", Value::Int(4)),
                (
                    "string_data",
                    Value::Str("Wraith signTurn back, wraith".into()),
                ),
                ("title_length", Value::Int(11)),
            ],
        ));
    project.insert_map_document(key("wraith_hollow"), map);

    let mut outpost = MapDocument::empty(&map_schema);
    set_map_name(&mut outpost, &map_schema, "Far Outpost");
    set_map_size(&mut outpost, &map_schema, 20, 20);
    let mut to = Record::new();
    to.insert(
        "map".into(),
        Value::Ref(RefValue::Key(key("wraith_hollow"))),
    );
    to.insert("x".into(), Value::Int(1));
    to.insert("y".into(), Value::Int(1));
    outpost
        .entity_layers
        .get_mut("warps")
        .expect("warps")
        .push(entity_record(
            &map_schema,
            "warps",
            &[
                ("x", Value::Int(10)),
                ("y", Value::Int(9)),
                ("to", Value::Struct(to)),
            ],
        ));
    project.insert_map_document(key("far_outpost"), outpost);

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

    // A key hit that repeats the same record's name hit is not listed twice.
    assert!(!results.iter().any(|m| {
        matches!(
            &m.location,
            SearchLocation::Record { table, key: k, path: None }
                if table == "items" && k.as_str() == "wraithblade"
        )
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
                if k.as_str() == "wraith_hollow" && field == "spawns[0].npc"
        ) && m.text == "Wraith Guard"
    }));
    assert!(results.iter().any(|m| {
        matches!(
            &m.location,
            SearchLocation::Map { key: k, x: Some(7), y: Some(8), field }
                if k.as_str() == "wraith_hollow" && field == "chests[0].item"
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
                if k.as_str() == "far_outpost" && field == "warps[0].to.map"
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

#[test]
fn find_keeps_a_key_hit_when_only_the_key_matches() {
    let mut project = synthetic_find_project();
    let items_schema = project.schema("items").expect("items schema").clone();
    let mut charm = blank_record(&items_schema);
    charm.insert("name".into(), Value::Str("Ghost Charm".into()));
    charm.insert("graphic_id".into(), Value::Int(3));
    project.insert_record("items", key("wraith_charm"), charm);

    let results = search::search(
        &project,
        &SearchQuery::new("wraith", SearchScope::all(&project)),
    );
    assert!(
        results.iter().any(|m| {
            matches!(
                &m.location,
                SearchLocation::Record { table, key: k, path: None }
                    if table == "items" && k.as_str() == "wraith_charm"
            ) && m.text == "wraith_charm"
        }),
        "a key-only match is listed: {results:?}"
    );
    assert!(
        !results.iter().any(|m| {
            matches!(
                &m.location,
                SearchLocation::Record { table, key: k, path: None }
                    if table == "items" && k.as_str() == "wraith_blade"
            )
        }),
        "a key hit that duplicates the name hit is suppressed"
    );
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
    h.press_key(InputKey::Char('f'), command_modifiers());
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
    // The Match column shows the matching text plainly, without raw bracket markers.
    let mut shown = false;
    for row in 0..results_len {
        let item = h.ui()[list].item(row);
        let text = item.text(1);
        assert!(
            !text.contains('[') && !text.contains(']'),
            "Match column has no bracket markers: {text:?}"
        );
        if text.to_lowercase().contains("wraith") {
            shown = true;
        }
    }
    assert!(shown, "result rows include the matched text plainly");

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

    // The two columns fill the list width (no header stub after Match).
    let _ = h.render();
    {
        let list = h.app().find.widgets.list;
        let rect = h.widget_rect(list).expect("find list in the dock");
        let total: i32 = h.ui()[list]
            .columns()
            .iter()
            .map(|column| column.get_width())
            .sum();
        let border = h.ui().theme_metrics().field_border.max(0) * 2;
        assert!(
            total <= rect.width - border && total + 16 >= rect.width - border,
            "find columns fill the list: {total} in {}",
            rect.width
        );
    }
    // Screenshot: grouped Find results for "wraith" on the real project.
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
        "map opens centered on the result tile"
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
    h.press_key(InputKey::Char('f'), command_modifiers());
    let _ = h.render();
    h.run_timers();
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

    h.press_key(InputKey::Char('f'), command_modifiers());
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
    assert_eq!(
        h.app().documents[index].key,
        quest_doc,
        "find opens the quest editor document key"
    );
    let quest = h.app().documents[index]
        .quest
        .as_ref()
        .expect("quest editor document is open");
    let memo = quest.memo;
    assert!(h.has_focus(memo), "quest document focuses its memo");
    let expected_text = h
        .app()
        .open
        .as_ref()
        .and_then(|open| open.project.quests.get(&quest_key))
        .map(|source| source.text.replace("\r\n", "\n"))
        .expect("quest source exists");
    let memo_text = h.ui()[memo].text().to_owned();
    assert_eq!(memo_text, expected_text);
    let caret_byte = h.ui()[memo].caret_byte();
    let caret_line = 1 + memo_text
        .as_bytes()
        .iter()
        .take(caret_byte)
        .filter(|byte| **byte == b'\n')
        .count() as u32;
    assert_eq!(caret_line, line, "the matched quest line is the caret line");
    let expected_start = crate::shell::find::line_char_range(&memo_text, line).0;
    assert_eq!(h.ui()[memo].caret(), expected_start);
}

#[test]
fn w4_find_rows_name_records_plain_labels_no_timing_and_screenshots_both_sizes() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping w4_find rows test: server test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping w4_find rows test: client test data is missing");
        return;
    };
    let temp = TempDir::new("w4-find-rows");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&project_dir).expect("create project dir");
    import_test_project_with_client(&server, &client_dir, &project_dir);
    for (width, height) in [(1024, 768), (1920, 1080)] {
        let config = temp.path.join(format!("config-{width}"));
        fs::create_dir_all(&config).expect("create config dir");
        let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
        let mut h = Harness::<App>::new(width, height).expect("a GPU adapter");
        let deadline = Instant::now() + Duration::from_secs(60);
        while h.app().open.is_none() {
            assert!(Instant::now() < deadline, "project load timed out");
            let _ = h.wait_for_message(Duration::from_millis(50));
        }
        let form = h.app().form;
        h.ui().set_form_size(form, width as i32, height as i32);
        let _ = h.render();
        let _ = h.render();
        h.press_key(InputKey::Char('f'), command_modifiers());
        let _ = h.render();
        h.run_timers();
        h.type_text("wraith");
        drive_find(&mut h);
        let _ = h.render();

        let tables_check = h.app().find.widgets.tables;
        let status_label = h.app().find.widgets.status;
        let list = h.app().find.widgets.list;
        assert_eq!(
            h.ui()[tables_check].caption(),
            "&Records",
            "the scope checkbox uses plain Records wording"
        );
        let status = h.ui()[status_label].caption().to_owned();
        assert!(
            !status.contains(" ms") && !status.contains("ms"),
            "Find status has no timing noise: {status:?}"
        );
        assert!(
            h.app()
                .output_lines
                .iter()
                .any(|line| line.starts_with("Find:") && line.contains(" ms")),
            "Find timing goes to Output: {:?}",
            h.app().output_lines
        );
        let results = h.app().find.results.clone();
        assert!(!results.is_empty());
        let mut name_hits = std::collections::BTreeSet::new();
        let mut key_hits = std::collections::BTreeSet::new();
        for (result_index, result) in results.iter().enumerate() {
            let Some(item_row) = h
                .app()
                .find
                .view_rows
                .iter()
                .position(|index| *index == result_index)
            else {
                continue;
            };
            let item = h.ui()[list].item(item_row);
            let caption = item.caption().to_owned();
            assert!(
                !caption.contains("Record key"),
                "Find rows never show 'Record key': {caption:?}"
            );
            if let SearchLocation::Record { table, key, path } = &result.location {
                let project = h.app().open.as_ref().expect("project open").project.clone();
                let name = crate::display::record_name(&project, table, key);
                let table_title = crate::display::table_title(table);
                assert!(
                    caption.contains(&name),
                    "Find result caption shows the record's display name {name:?}: {caption:?}"
                );
                assert!(
                    caption.contains(&table_title),
                    "Find result caption shows the table {table_title:?}: {caption:?}"
                );
                match path {
                    Some(path) if path.as_str() == "name" => {
                        name_hits.insert((table.clone(), key.clone()));
                    }
                    None => {
                        key_hits.insert((table.clone(), key.clone()));
                        assert!(
                            caption.contains("Key"),
                            "a key match names the key field plainly: {caption:?}"
                        );
                        assert!(
                            !item.text(1).contains('_'),
                            "key match text is humanised: {:?}",
                            item.text(1)
                        );
                    }
                    Some(_) => {}
                }
            }
        }
        assert!(!name_hits.is_empty(), "the search includes name hits");
        assert!(
            name_hits.is_disjoint(&key_hits),
            "a record matching by name does not also list its key: key hits {key_hits:?}"
        );
        save_app_screenshot(&mut h, &format!("w4-search-find-{width}.png"));
    }
}

#[test]
fn r2_find_f3_keeps_place_after_an_edit_and_reruns_do_not_log() {
    let temp = TempDir::new("r2-find-place");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config dir");
    let mut project = synthetic_find_project();
    project
        .save(&NativeFs, &project_dir.to_string_lossy())
        .expect("save project");
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    let deadline = Instant::now() + Duration::from_secs(60);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "project load timed out");
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
    let _ = h.render();

    h.press_key(InputKey::Char('f'), command_modifiers());
    let _ = h.render();
    h.run_timers();
    h.type_text("Wraith");
    drive_find(&mut h);
    let result_count = h.app().find.results.len();
    assert!(
        result_count > 3,
        "enough results for position: {result_count}"
    );
    h.send(Msg::Find(FindMsg::Activate(0)));
    let _ = h.render();
    assert_eq!(h.app().find.current, Some(0));
    let first_location = {
        let result_index = h.app().find.view_rows[0];
        h.app().find.results[result_index].location.clone()
    };
    let find_log_count = |h: &Harness<App>| {
        h.app()
            .output_lines
            .iter()
            .filter(|line| line.starts_with("Find:"))
            .count()
    };
    let logs_before = find_log_count(&h);
    assert!(logs_before >= 1, "the first search logs its summary");

    // Edit a record that is not the current match; the list refreshes in place and
    // the current match is found again by its location.
    let npc_key = key("wraith_guard");
    let npc_doc = m47_v1_open_record(&mut h, "npcs", &npc_key);
    h.send(Msg::Editor(EditorMsg::Str {
        doc: npc_doc,
        path: FieldPath::new("name"),
        value: "Guard".to_owned(),
        coalesce: false,
    }));
    let _ = h.render();
    drive_find(&mut h);
    let current = h.app().find.current.expect("current match kept");
    let current_location = &h.app().find.results[h.app().find.view_rows[current]].location;
    assert_eq!(
        current_location, &first_location,
        "the current match is found again by location"
    );
    assert_eq!(
        find_log_count(&h),
        logs_before,
        "reruns after edits do not add a Find summary line"
    );
    assert_eq!(h.app().find.current, Some(0));

    // F3 continues from that match instead of restarting at the first result.
    h.press_key(InputKey::F(3), Modifiers::NONE);
    let _ = h.render();
    assert_eq!(
        h.app().find.current,
        Some(1),
        "F3 advances from the kept match"
    );
}
