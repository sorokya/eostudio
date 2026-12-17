use super::harness::*;

use crate::editor::associations::association_groups;
use crate::editor::preview::RecordPreview;
use crate::editor::stat_curve::CurveAllocation;
use eostudio_core::combat::{Character, CharacterInput, ClassInfo, Stats};
use eostudio_core::formulas::{FormulaField, StatField};
use eostudio_core::index::{MapSite, Source};
use eostudio_core::schema::Stat;

fn test_display_name(project: &Project, table: &str, key: &Key) -> String {
    if table == "maps" {
        return project
            .maps
            .get(key)
            .map(|map| map.header.name.trim().to_owned())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| key.to_string());
    }
    if let Some(schema) = project.schema(table)
        && let Some(field) = schema.fields.iter().find(|field| field.role(&Role::Name))
        && let Some(record) = project
            .tables
            .get(table)
            .and_then(|records| records.get(key))
        && let Some(Value::Str(name)) = record.get(&field.name)
        && !name.trim().is_empty()
    {
        return name.clone();
    }
    key.to_string()
}

fn behavior_field_name(project: &Project) -> Option<String> {
    project
        .schema("npcs")?
        .fields
        .iter()
        .find(|field| field.role(&Role::BehaviorId))
        .map(|field| field.name.clone())
}

fn npc_behavior_target(project: &Project, refs: &RefIndex, npc_key: &Key) -> Option<(String, Key)> {
    let field_name = behavior_field_name(project)?;
    refs.refs_from_record("npcs", npc_key)
        .iter()
        .find_map(|edge| {
            if edge.path.as_str() == field_name {
                Some((edge.table.clone(), edge.key.clone()))
            } else {
                None
            }
        })
}

fn npc_spawn_sites(project: &Project, refs: &RefIndex, npc_key: &Key) -> Vec<(Key, i32, i32, i32)> {
    let mut out = Vec::new();
    for site in refs.refs_to("npcs", npc_key) {
        if let Source::Map {
            key: map_key,
            site: MapSite::Spawn { index },
        } = &site.source
            && let Some(spawn) = project
                .maps
                .get(map_key)
                .and_then(|map| map.npcs.get(*index))
        {
            out.push((map_key.clone(), spawn.x, spawn.y, spawn.amount.max(1)));
        }
    }
    out
}

fn expected_spawn_rows(project: &Project, refs: &RefIndex, npc_key: &Key) -> Vec<String> {
    let mut counts: BTreeMap<(Key, i32, i32), i32> = BTreeMap::new();
    for (map_key, x, y, amount) in npc_spawn_sites(project, refs, npc_key) {
        *counts.entry((map_key, x, y)).or_insert(0) += amount;
    }
    counts
        .into_iter()
        .map(|((map_key, x, y), count)| {
            format!(
                "{} ({x},{y}) \u{00d7}{count}",
                test_display_name(project, "maps", &map_key)
            )
        })
        .collect()
}

fn hosted_targets(project: &Project, refs: &RefIndex, table: &str) -> Vec<(Key, Key)> {
    let Some(records) = project.tables.get(table) else {
        return Vec::new();
    };
    let field_name = behavior_field_name(project);
    let mut pairs = Vec::new();
    for target_key in m47_v1_sorted_keys(project, table) {
        if !records.contains_key(&target_key) {
            continue;
        }
        for site in refs.refs_to(table, &target_key) {
            if let Source::Record {
                table: source_table,
                key: source_key,
            } = &site.source
                && source_table == "npcs"
                && field_name
                    .as_ref()
                    .is_some_and(|name| site.path.as_str() == name)
            {
                let pair = (source_key.clone(), target_key.clone());
                if !pairs.contains(&pair) {
                    pairs.push(pair);
                }
            }
        }
    }
    pairs
}

type AssociationNpcChoice = (usize, Key, Option<(String, Key)>, Vec<String>);

fn choose_association_npc(
    project: &Project,
    refs: &RefIndex,
) -> (Key, Option<(String, Key)>, Vec<String>) {
    let mut best: Option<AssociationNpcChoice> = None;
    for key in m47_v1_sorted_keys(project, "npcs") {
        let spawns = expected_spawn_rows(project, refs, &key);
        let behavior = npc_behavior_target(project, refs, &key);
        if spawns.is_empty() && behavior.is_none() {
            continue;
        }
        let mut score = 0usize;
        if !spawns.is_empty() {
            score += 10;
        }
        if let Some((table, target_key)) = &behavior {
            if project
                .tables
                .get(table)
                .is_some_and(|records| records.contains_key(target_key))
            {
                score += 20;
            } else {
                score += 5;
            }
            if table != "quests" {
                score += 5;
            }
        }
        if spawns.len() >= 2 {
            score += 10;
        }
        if spawns
            .iter()
            .any(|caption| caption.contains("\u{00d7}2") || caption.contains("\u{00d7}3"))
        {
            score += 3;
        }
        let better = best.as_ref().is_none_or(|(best_score, best_key, _, _)| {
            score > *best_score || (score == *best_score && key.as_str() < best_key.as_str())
        });
        if better {
            best = Some((score, key, behavior, spawns));
        }
    }
    let (_, key, behavior, spawns) = best.expect("the test data has a spawn or behaviour NPC");
    (key, behavior, spawns)
}

#[test]
fn m5_d_association_groups_and_links() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping m5_d_association_groups_and_links: server test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping m5_d_association_groups_and_links: client test data is missing");
        return;
    };
    let temp = TempDir::new("m5-d-associations");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let initial = import_test_project_with_client(&server, &client_dir, &project_dir);
    let refs = RefIndex::build(&initial);
    let (npc_key, behavior_target, spawn_rows) = choose_association_npc(&initial, &refs);
    assert!(
        !spawn_rows.is_empty(),
        "the chosen association NPC has map spawns: {npc_key}"
    );
    assert!(
        behavior_target.is_some(),
        "the chosen association NPC has a behaviour target: {npc_key}"
    );
    let (behavior_table, behavior_key) = behavior_target.clone().expect("behaviour target");
    let npc_schema = initial.schema("npcs").expect("npcs schema");
    let npc_record = initial.tables["npcs"].get(&npc_key).expect("NPC record");
    let behavior_field = npc_schema
        .fields
        .iter()
        .find(|field| field.role(&Role::BehaviorId))
        .expect("behaviour field");
    let behavior_group_caption = behavior_field
        .presentation_for(npc_record)
        .label
        .filter(|label| !label.is_empty())
        .or_else(|| behavior_field.hints.label.clone())
        .unwrap_or_else(|| "Behaviour".to_owned());
    let behavior_target_name = test_display_name(&initial, &behavior_table, &behavior_key);

    // A real NPC with a spawn stack/amount above one exercises the count suffix.
    let count_npc = m47_v1_sorted_keys(&initial, "npcs")
        .into_iter()
        .find(|key| {
            npc_spawn_sites(&initial, &refs, key)
                .iter()
                .any(|(_, _, _, amount)| *amount > 1)
        })
        .expect("the test data has a real NPC spawned with amount > 1");
    let count_rows = expected_spawn_rows(&initial, &refs, &count_npc);
    assert!(
        count_rows
            .iter()
            .any(|caption| caption.contains("\u{00d7}2") || caption.contains("\u{00d7}3")),
        "spawn count caption: {count_rows:?}"
    );
    let count_specs = association_groups(&initial, &refs, "npcs", &count_npc);
    let count_actual: Vec<String> = count_specs
        .iter()
        .find(|group| group.caption == "Spawns on")
        .map(|group| group.rows.iter().map(|row| row.caption.clone()).collect())
        .unwrap_or_default();
    assert_eq!(count_actual, count_rows, "spawn rows aggregate amounts");

    // Hosted shop and hosted inn from the real data.
    let hosted_shops = hosted_targets(&initial, &refs, "shops");
    let (shop_host_key, shop_key) = hosted_shops
        .iter()
        .find(|(_, shop)| shop.as_str() == "illusion_shop")
        .or_else(|| hosted_shops.first())
        .cloned()
        .expect("a real shop hosted by a Shop NPC");
    let hosted_inns = hosted_targets(&initial, &refs, "inns");
    let (inn_host_key, inn_key) = hosted_inns
        .iter()
        .find(|(_, inn)| inn.as_str() == "citizen_of_aeven")
        .or_else(|| hosted_inns.first())
        .cloned()
        .expect("a real inn hosted by an Inn NPC");

    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1600, 900).expect("a GPU adapter");
    assert!(
        h.wait_for_message(Duration::from_secs(30)),
        "project load did not deliver a message"
    );
    let main_form = h.app().form;
    h.ui().set_form_size(main_form, 1600, 900);
    let _ = h.render();
    let _ = h.render();

    // NPC associations: spawn maps with tile/count and the polymorphic
    // behaviour target.
    let npc_doc = m47_v1_open_record(&mut h, "npcs", &npc_key);
    w2_settle_thumbs(&mut h);
    w2_scroll_top(&mut h, &npc_doc);
    let _ = h.render();
    let (npc_groups, spawn_link, spawn_source, _behavior_link) = {
        let editor = w2_editor(&h, &npc_doc);
        let associations = editor
            .associations
            .as_ref()
            .expect("NPC has an Associations section");
        let groups: Vec<(String, Vec<String>)> = associations
            .groups
            .iter()
            .map(|group| {
                (
                    group.caption.clone(),
                    group
                        .links
                        .iter()
                        .map(|link| link.caption.clone())
                        .collect(),
                )
            })
            .collect();
        let spawns = associations
            .groups
            .iter()
            .find(|group| group.caption == "Spawns on")
            .expect("Spawns on group");
        let spawn_link = spawns.links.first().expect("a spawn map row");
        let behavior_group = associations
            .groups
            .iter()
            .find(|group| {
                group
                    .links
                    .iter()
                    .any(|link| link.caption == behavior_target_name)
            })
            .expect("behaviour target group");
        let behavior_link = behavior_group
            .links
            .iter()
            .find(|link| link.caption == behavior_target_name)
            .expect("behaviour target row");
        (
            groups,
            spawn_link.link,
            spawn_link.source.clone(),
            behavior_link.link,
        )
    };
    assert_eq!(
        npc_groups
            .iter()
            .find(|(caption, _)| caption == "Spawns on")
            .map(|(_, rows)| rows.clone()),
        Some(spawn_rows),
        "Spawns on captions include map, tile and count"
    );
    let behavior_rows = npc_groups
        .iter()
        .find(|(caption, _)| caption == &behavior_group_caption)
        .map(|(_, rows)| rows.clone())
        .expect("behaviour group caption comes from the schema presentation label");
    assert!(
        behavior_rows.contains(&behavior_target_name),
        "behaviour group {behavior_group_caption:?} lists {behavior_target_name}: {behavior_rows:?}"
    );
    let violations = w2_editor(&h, &npc_doc).layout_violations(h.ui(), 4);
    assert!(
        violations.is_empty(),
        "NPC associations layout: {violations:#?}"
    );
    save_app_screenshot(&mut h, "m5-d-npc-associations.png");

    // Clicking a spawn row opens the map viewer centred on the spawn tile.
    let (map_key, tile, site) = match &spawn_source {
        Source::Map {
            key,
            site: MapSite::Spawn { index },
        } => {
            let map = h.app().open.as_ref().unwrap().project.maps[key].clone();
            let spawn = map.npcs.get(*index).expect("spawn row");
            (
                key.clone(),
                (spawn.x, spawn.y),
                MapSite::Spawn { index: *index },
            )
        }
        other => panic!("spawn row source is a map spawn: {other:?}"),
    };
    let _ = site;
    h.click_widget(spawn_link);
    let _ = h.render();
    let _ = h.render();
    let map_doc = DocKey::Map(map_key.clone());
    let opened_map = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == map_doc)
        .and_then(|document| document.map.as_ref())
        .expect("clicking a spawn row opens the map");
    assert_eq!(opened_map.center, tile, "map opens centred on the tile");
    assert_eq!(opened_map.highlight, Some(tile), "spawn tile highlighted");

    // Reactivate the NPC editor and follow its behaviour target.
    m47_v1_open_record(&mut h, "npcs", &npc_key);
    let behavior_link = {
        let editor = w2_editor(&h, &npc_doc);
        editor
            .associations
            .as_ref()
            .unwrap()
            .groups
            .iter()
            .flat_map(|group| group.links.iter())
            .find(|link| link.caption == behavior_target_name)
            .expect("behaviour row")
            .link
    };
    h.click_widget(behavior_link);
    let _ = h.render();
    let _ = h.render();
    let target_doc = DocKey::Record {
        table: behavior_table.clone(),
        key: behavior_key.clone(),
    };
    assert!(
        h.app()
            .documents
            .iter()
            .any(|document| document.key == target_doc),
        "clicking the behaviour row opens {target_doc:?}"
    );

    // Shop hosts: Hosted by lists the NPC whose behaviour id points at it.
    w2_close_all(&mut h);
    let shop_doc = m47_v1_open_record(&mut h, "shops", &shop_key);
    w2_settle_thumbs(&mut h);
    w2_scroll_top(&mut h, &shop_doc);
    let _ = h.render();
    let (shop_groups, hosted_link) = {
        let editor = w2_editor(&h, &shop_doc);
        let associations = editor
            .associations
            .as_ref()
            .expect("shop has an Associations section");
        let groups: Vec<(String, Vec<String>)> = associations
            .groups
            .iter()
            .map(|group| {
                (
                    group.caption.clone(),
                    group
                        .links
                        .iter()
                        .map(|link| link.caption.clone())
                        .collect(),
                )
            })
            .collect();
        let hosted = associations
            .groups
            .iter()
            .find(|group| group.caption == "Hosted by")
            .expect("Hosted by group");
        let link = hosted
            .links
            .iter()
            .find(|link| link.caption == test_display_name(&initial, "npcs", &shop_host_key))
            .expect("host NPC row")
            .link;
        (groups, link)
    };
    assert_eq!(
        shop_groups
            .iter()
            .find(|(caption, _)| caption == "Hosted by")
            .map(|(_, rows)| rows.clone()),
        Some(vec![test_display_name(&initial, "npcs", &shop_host_key)]),
        "shop Hosted by caption"
    );
    let shop_violations = w2_editor(&h, &shop_doc).layout_violations(h.ui(), 4);
    assert!(
        shop_violations.is_empty(),
        "shop hosts layout: {shop_violations:#?}"
    );
    save_app_screenshot(&mut h, "m5-d-shop-hosts.png");
    let before_docs = h.app().documents.len();
    h.click_widget(hosted_link);
    let _ = h.render();
    let _ = h.render();
    assert!(
        h.app().documents.len() > before_docs
            && h.app().documents.iter().any(|document| {
                document.key
                    == DocKey::Record {
                        table: "npcs".to_owned(),
                        key: shop_host_key.clone(),
                    }
            }),
        "clicking Hosted by opens the host NPC record"
    );

    // Inn hosts: same generic Hosted by grouping.
    w2_close_all(&mut h);
    let inn_doc = m47_v1_open_record(&mut h, "inns", &inn_key);
    w2_scroll_top(&mut h, &inn_doc);
    let _ = h.render();
    let inn_groups: Vec<(String, Vec<String>)> = {
        let editor = w2_editor(&h, &inn_doc);
        editor
            .associations
            .as_ref()
            .expect("inn has an Associations section")
            .groups
            .iter()
            .map(|group| {
                (
                    group.caption.clone(),
                    group
                        .links
                        .iter()
                        .map(|link| link.caption.clone())
                        .collect(),
                )
            })
            .collect()
    };
    assert_eq!(
        inn_groups
            .iter()
            .find(|(caption, _)| caption == "Hosted by")
            .map(|(_, rows)| rows.clone()),
        Some(vec![test_display_name(&initial, "npcs", &inn_host_key)]),
        "inn Hosted by caption"
    );
    let inn_violations = w2_editor(&h, &inn_doc).layout_violations(h.ui(), 4);
    assert!(
        inn_violations.is_empty(),
        "inn hosts layout: {inn_violations:#?}"
    );
}

fn class_from_roles(project: &Project, record: &Record) -> (i32, Stats, String) {
    let schema = project.schema("classes").expect("classes schema");
    let stat_field = |wanted: Stat| {
        let field = schema
            .fields
            .iter()
            .find(|field| field.role(&Role::Stat(wanted)))
            .expect("class stat field");
        match record.get(&field.name) {
            Some(Value::Int(value)) => *value as i32,
            _ => 0,
        }
    };
    let group_field = schema
        .fields
        .iter()
        .find(|field| field.role(&Role::StatGroup))
        .expect("stat group field");
    let stat_group = match record.get(&group_field.name) {
        Some(Value::Int(value)) => *value as i32,
        _ => 0,
    };
    let name = schema
        .fields
        .iter()
        .find(|field| field.role(&Role::Name))
        .and_then(|field| match record.get(&field.name) {
            Some(Value::Str(name)) => Some(name.clone()),
            _ => None,
        })
        .unwrap_or_default();
    (
        stat_group,
        Stats::new(
            stat_field(Stat::Str),
            stat_field(Stat::Intl),
            stat_field(Stat::Wis),
            stat_field(Stat::Agi),
            stat_field(Stat::Con),
            stat_field(Stat::Cha),
        ),
        name,
    )
}

fn expected_point(
    project: &Project,
    class: &ClassInfo,
    stat_group: i32,
    level: i32,
    allocation: CurveAllocation,
) -> (i32, i32, i32, i32, i32, i32, i32) {
    // docs/combat.md §1.7 Auto stats: 3 points per level from 2, round-robin
    // in the stat group's main-stat order.
    let main_stats: &[usize] = match stat_group {
        0 | 1 | 3 => &[0, 3, 4],
        2 => &[1, 2, 3, 4],
        _ => &[0, 1, 2, 3, 4, 5],
    };
    let mut stats = Stats::default();
    if allocation == CurveAllocation::Even {
        let points = 3 * (level - 1).max(0);
        for point in 0..points {
            match main_stats[point as usize % main_stats.len()] {
                0 => stats.strength += 1,
                1 => stats.intelligence += 1,
                2 => stats.wisdom += 1,
                3 => stats.agility += 1,
                4 => stats.constitution += 1,
                _ => stats.charisma += 1,
            }
        }
    }
    let character = Character::build(
        &project.formulas,
        CharacterInput {
            class: class.clone(),
            level,
            base_stats: stats,
            base_hp: 10,
            base_tp: 10,
            base_sp: 20,
            ..CharacterInput::default()
        },
    )
    .expect("formula evaluation");
    (
        character.class_damage,
        character.class_accuracy,
        character.class_evasion,
        character.class_armor,
        character.max_hp,
        character.max_tp,
        character.max_sp,
    )
}

fn choose_real_class(project: &Project) -> (Key, ClassInfo, i32) {
    for key in m47_v1_sorted_keys(project, "classes") {
        let record = &project.tables["classes"][&key];
        let (stat_group, stats, name) = class_from_roles(project, record);
        if stats.strength > 0 || stats.agility > 0 || stats.intelligence > 0 {
            let class = ClassInfo {
                key: Some(key.clone()),
                name,
                parent_type: 0,
                stat_group,
                stats,
            };
            return (key, class, stat_group);
        }
    }
    panic!("the test data has a class with stats");
}

#[test]
fn m5_d_class_curve_values_and_recompute() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping m5_d_class_curve_values_and_recompute: server test data is missing");
        return;
    };
    let temp = TempDir::new("m5-d-curve");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    import_test_project(&server, &project_dir);
    let initial = Project::load(&NativeFs, project_dir.to_string_lossy().as_ref())
        .expect("load the imported test project");
    let (class_key, class, stat_group) = choose_real_class(&initial);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1600, 900).expect("a GPU adapter");
    assert!(
        h.wait_for_message(Duration::from_secs(30)),
        "project load did not deliver a message"
    );
    let main_form = h.app().form;
    h.ui().set_form_size(main_form, 1600, 900);
    let _ = h.render();
    let _ = h.render();
    let class_doc = m47_v1_open_record(&mut h, "classes", &class_key);
    w2_scroll_top(&mut h, &class_doc);
    let _ = h.render();

    let canvas = {
        let editor = w2_editor(&h, &class_doc);
        let Some(RecordPreview::Class(curve)) = editor.preview.as_ref() else {
            panic!("class record has a derived-stat curve preview");
        };
        assert_eq!(curve.allocation.get(), CurveAllocation::Even);
        let series = curve.series.borrow().clone();
        assert_eq!(series.max_level, 253);
        assert!(series.error.is_none(), "curve error: {:?}", series.error);
        for level in [1, 100, 253] {
            let point = series.point(level).expect("curve point");
            let expected = expected_point(
                &h.app().open.as_ref().unwrap().project,
                &class,
                stat_group,
                level,
                CurveAllocation::Even,
            );
            assert_eq!(
                (
                    point.damage,
                    point.accuracy,
                    point.evade,
                    point.armor,
                    point.hp.unwrap(),
                    point.tp.unwrap(),
                    point.sp.unwrap(),
                ),
                expected,
                "curve values at level {level} match the formula evaluation"
            );
        }
        assert!(series.show_hp && series.show_tp && series.show_sp);
        curve.canvas
    };

    // Switch to unspent points and check the recomputed curve.
    h.send(Msg::Preview(PreviewMsg::CurveAllocation {
        doc: class_doc.clone(),
        row: 0,
    }));
    let _ = h.render();
    {
        let editor = w2_editor(&h, &class_doc);
        let Some(RecordPreview::Class(curve)) = editor.preview.as_ref() else {
            panic!("class curve");
        };
        assert_eq!(curve.allocation.get(), CurveAllocation::Unspent);
        let series = curve.series.borrow().clone();
        for level in [1, 100, 253] {
            let point = series.point(level).expect("curve point");
            let expected = expected_point(
                &h.app().open.as_ref().unwrap().project,
                &class,
                stat_group,
                level,
                CurveAllocation::Unspent,
            );
            assert_eq!(
                (point.damage, point.accuracy, point.evade, point.armor),
                (expected.0, expected.1, expected.2, expected.3),
                "unspent curve at level {level}"
            );
        }
    }
    h.send(Msg::Preview(PreviewMsg::CurveAllocation {
        doc: class_doc.clone(),
        row: 1,
    }));
    let _ = h.render();

    // Hover readout at level 100 for the screenshot.
    let canvas_rect = h.widget_rect(canvas).expect("curve canvas visible");
    let hover_x = 34 + (((100 - 1) as f64 / 252.0) * (230 - 34) as f64).round() as i32;
    h.pointer_move(Point::new(canvas_rect.x + hover_x, canvas_rect.y + 80));
    let _ = h.render();
    {
        let editor = w2_editor(&h, &class_doc);
        let Some(RecordPreview::Class(curve)) = editor.preview.as_ref() else {
            panic!("class curve");
        };
        assert_eq!(curve.hover_level.get(), Some(100), "hover readout level");
    }
    save_app_screenshot(&mut h, "m5-d-class-curve-1600.png");

    // Editing the class STR stat recomputes the curve.
    let str_field = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .schema("classes")
        .unwrap()
        .fields
        .iter()
        .find(|field| field.role(&Role::Stat(Stat::Str)))
        .unwrap()
        .name
        .clone();
    let old_str = match h.app().open.as_ref().unwrap().project.tables["classes"][&class_key]
        .get(&str_field)
    {
        Some(Value::Int(value)) => *value,
        other => panic!("class STR value: {other:?}"),
    };
    h.send(Msg::Editor(EditorMsg::Int {
        doc: class_doc.clone(),
        path: FieldPath::new(&str_field),
        value: old_str + 10,
    }));
    let _ = h.render();
    {
        let project = h.app().open.as_ref().unwrap().project.clone();
        let record = &project.tables["classes"][&class_key];
        let (new_group, new_stats, new_name) = class_from_roles(&project, record);
        assert_eq!(new_stats.strength, class.stats.strength + 10);
        let new_class = ClassInfo {
            key: Some(class_key.clone()),
            name: new_name,
            parent_type: 0,
            stat_group: new_group,
            stats: new_stats,
        };
        let editor = w2_editor(&h, &class_doc);
        let Some(RecordPreview::Class(curve)) = editor.preview.as_ref() else {
            panic!("class curve");
        };
        let series = curve.series.borrow().clone();
        let point = series.point(253).unwrap();
        let expected = expected_point(&project, &new_class, new_group, 253, CurveAllocation::Even);
        assert_eq!(
            (
                point.damage,
                point.accuracy,
                point.evade,
                point.armor,
                point.hp.unwrap()
            ),
            (expected.0, expected.1, expected.2, expected.3, expected.4),
            "editing STR recomputes the curve"
        );
    }

    // Changing the stat group recomputes with the new group's formulas.
    let group_field = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .schema("classes")
        .unwrap()
        .fields
        .iter()
        .find(|field| field.role(&Role::StatGroup))
        .unwrap()
        .name
        .clone();
    let new_group_value: i64 = if stat_group == 2 { 0 } else { 2 };
    h.send(Msg::Editor(EditorMsg::Int {
        doc: class_doc.clone(),
        path: FieldPath::new(&group_field),
        value: new_group_value,
    }));
    let _ = h.render();
    {
        let project = h.app().open.as_ref().unwrap().project.clone();
        let record = &project.tables["classes"][&class_key];
        let (new_group, new_stats, new_name) = class_from_roles(&project, record);
        assert_eq!(i64::from(new_group), new_group_value);
        let new_class = ClassInfo {
            key: Some(class_key.clone()),
            name: new_name,
            parent_type: 0,
            stat_group: new_group,
            stats: new_stats,
        };
        let editor = w2_editor(&h, &class_doc);
        let Some(RecordPreview::Class(curve)) = editor.preview.as_ref() else {
            panic!("class curve");
        };
        let series = curve.series.borrow().clone();
        let point = series.point(100).unwrap();
        let expected = expected_point(&project, &new_class, new_group, 100, CurveAllocation::Even);
        assert_eq!(
            (
                point.damage,
                point.accuracy,
                point.evade,
                point.armor,
                point.hp.unwrap(),
                point.tp.unwrap(),
                point.sp.unwrap()
            ),
            expected,
            "changing the schema stat_group recomputes the curve"
        );
    }

    // Changing a formula in the Formulas document recomputes the open class
    // curve, and undo restores it.
    let group_id = u32::try_from(new_group_value).expect("stat group id");
    let formula_field = FormulaField::group(group_id, StatField::Damage);
    let old_formula = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .formulas
        .get(&formula_field)
        .unwrap()
        .to_owned();
    let new_formula = "floor(adj_str / 2)".to_owned();
    let items = h.app().open.as_ref().unwrap().project.formulas.items();
    let formula_row = items
        .iter()
        .position(|(field, _)| *field == formula_field)
        .expect("stat group damage formula row");
    let formulas_doc = DocKey::Formulas;
    h.send(Msg::Document(DocumentMsg::Open(formulas_doc.clone())));
    let _ = h.render();
    h.send(Msg::Formula(FormulaMsg::Select {
        doc: formulas_doc.clone(),
        row: formula_row,
    }));
    let _ = h.render();
    h.send(Msg::Formula(FormulaMsg::ExpressionChanged {
        doc: formulas_doc.clone(),
        text: new_formula.clone(),
    }));
    let _ = h.render();
    {
        let project = h.app().open.as_ref().unwrap().project.clone();
        assert_eq!(
            project.formulas.get(&formula_field),
            Some(new_formula.as_str())
        );
        let record = &project.tables["classes"][&class_key];
        let (group, stats, name) = class_from_roles(&project, record);
        let class = ClassInfo {
            key: Some(class_key.clone()),
            name,
            parent_type: 0,
            stat_group: group,
            stats,
        };
        let editor = w2_editor(&h, &class_doc);
        let Some(RecordPreview::Class(curve)) = editor.preview.as_ref() else {
            panic!("class curve");
        };
        let series = curve.series.borrow().clone();
        let point = series.point(253).unwrap();
        let expected = expected_point(&project, &class, group, 253, CurveAllocation::Even);
        assert_eq!(
            point.damage, expected.0,
            "formula edit recomputes the open curve"
        );
    }
    // Undo the formula edit from the Formulas document.
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    {
        let project = h.app().open.as_ref().unwrap().project.clone();
        assert_eq!(
            project.formulas.get(&formula_field),
            Some(old_formula.as_str())
        );
        let editor = w2_editor(&h, &class_doc);
        let Some(RecordPreview::Class(curve)) = editor.preview.as_ref() else {
            panic!("class curve");
        };
        let series = curve.series.borrow().clone();
        let point = series.point(253).unwrap();
        // The class stat edit is still applied to the record, so compare with
        // the current record's class info.
        let record = &project.tables["classes"][&class_key];
        let (group, stats, name) = class_from_roles(&project, record);
        let current = ClassInfo {
            key: Some(class_key.clone()),
            name,
            parent_type: 0,
            stat_group: group,
            stats,
        };
        let expected_current =
            expected_point(&project, &current, group, 253, CurveAllocation::Even);
        assert_eq!(
            point.damage, expected_current.0,
            "undo restores the formula curve"
        );
    }
}

#[test]
fn m5_d_class_curve_900_screenshot() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping m5_d_class_curve_900_screenshot: server test data is missing");
        return;
    };
    let temp = TempDir::new("m5-d-curve-900");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    import_test_project(&server, &project_dir);
    let initial = Project::load(&NativeFs, project_dir.to_string_lossy().as_ref())
        .expect("load the imported test project");
    let (class_key, _, _) = choose_real_class(&initial);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(900, 700).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(
            h.wait_for_message(Duration::from_secs(30)),
            "project load did not deliver a message"
        );
    }
    let main_form = h.app().form;
    h.ui().set_form_size(main_form, 900, 700);
    let _ = h.render();
    let _ = h.render();
    let class_doc = m47_v1_open_record(&mut h, "classes", &class_key);
    w2_scroll_top(&mut h, &class_doc);
    let _ = h.render();
    let _ = h.render();
    let (canvas, group) = {
        let editor = w2_editor(&h, &class_doc);
        let Some(RecordPreview::Class(curve)) = editor.preview.as_ref() else {
            panic!("class curve preview at 900");
        };
        (curve.canvas, curve.group)
    };
    let violations = w2_editor(&h, &class_doc).layout_violations(h.ui(), 4);
    assert!(
        violations.is_empty(),
        "class curve 900 layout: {violations:#?}"
    );
    let group_rect = h.widget_rect(group).expect("curve group visible");
    let canvas_rect = h.widget_rect(canvas).expect("curve canvas visible");
    assert!(
        canvas_rect.x >= group_rect.x
            && canvas_rect.right() <= group_rect.right()
            && canvas_rect.y >= group_rect.y
            && canvas_rect.bottom() <= group_rect.bottom(),
        "curve canvas {canvas_rect:?} inside group {group_rect:?}"
    );
    let scroll = w2_editor(&h, &class_doc).scroll;
    let scroll_rect = h.widget_rect(scroll).expect("class page scroll visible");
    assert!(
        scroll_rect.height > 40,
        "class field page remains visible: {scroll_rect:?}"
    );
    let hover_x = 34 + (((100 - 1) as f64 / 252.0) * (230 - 34) as f64).round() as i32;
    h.pointer_move(Point::new(canvas_rect.x + hover_x, canvas_rect.y + 80));
    let _ = h.render();
    let _ = h.render();
    save_app_screenshot(&mut h, "m5-d-class-curve-900.png");
}
