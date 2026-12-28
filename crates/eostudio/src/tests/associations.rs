use super::harness::*;

use crate::editor::associations::reference_groups;
use crate::editor::stat_curve::CurveAllocation;
use eostudio_core::combat::{Character, CharacterInput, ClassInfo, Stats};
use eostudio_core::formulas::{FormulaField, StatField};
use eostudio_core::index::Source;
use eostudio_core::schema::Stat;

fn test_display_name(project: &Project, table: &str, key: &Key) -> String {
    if table == "maps" {
        return project
            .map_documents
            .get(key)
            .and_then(|map| {
                let schema = project.map_schema()?;
                Some(map_display_name(key, map, schema))
            })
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
    let Some(schema) = project.map_schema() else {
        return out;
    };
    for site in refs.refs_to("npcs", npc_key) {
        if let Source::Map {
            key: map_key,
            site: map_site,
        } = &site.source
            && let Some(map) = project.map_documents.get(map_key)
            && let Some(layer) = schema.entity_layer(&map_site.layer)
            && layer.role.as_deref() == Some("npc_spawn")
            && let Some(record) = entity_layer_records(map, &layer.key).get(map_site.index)
            && let Some((x, y)) = entity_coord(&layer.fields, record)
        {
            out.push((
                map_key.clone(),
                x,
                y,
                map_model::entity_amount(layer, record).max(1),
            ));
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

fn references_groups(h: &Harness<App>, doc: &DocKey) -> (Vec<String>, Vec<String>) {
    let editor = w2_editor(h, doc);
    (
        editor.references.group_captions.clone(),
        editor.references.captions.clone(),
    )
}

#[test]
fn m5_d_reference_groups_and_links() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping m5_d_reference_groups_and_links: server test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping m5_d_reference_groups_and_links: client test data is missing");
        return;
    };
    let temp = TempDir::new("m5-d-references");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let initial = import_test_project_with_client(&server, &client_dir, &project_dir);
    let refs = RefIndex::build(&initial);
    let (npc_key, behavior_target, spawn_rows) = choose_association_npc(&initial, &refs);
    assert!(
        !spawn_rows.is_empty(),
        "the chosen reference NPC has map spawns: {npc_key}"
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
    let count_specs = reference_groups(&initial, &refs, "npcs", &count_npc);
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

    // NPC references: spawn maps with tile/count grouped, no outgoing Shop row.
    let npc_doc = m47_v1_open_record(&mut h, "npcs", &npc_key);
    w2_settle_thumbs(&mut h);
    w2_scroll_top(&mut h, &npc_doc);
    let _ = h.render();
    let (npc_groups, npc_captions) = references_groups(&h, &npc_doc);
    let expected_heading = format!("Spawns on ({})", spawn_rows.len());
    assert!(
        npc_groups.contains(&expected_heading),
        "NPC reference groups: {npc_groups:?}"
    );
    assert!(
        !npc_groups
            .iter()
            .any(|caption| caption.starts_with(&format!("{behavior_group_caption} ("))),
        "outgoing behaviour ref is not listed: {npc_groups:?}"
    );
    assert!(
        !npc_captions.contains(&behavior_target_name) || spawn_rows.contains(&behavior_target_name),
        "outgoing behaviour target is not repeated in references"
    );
    assert_eq!(
        npc_captions, spawn_rows,
        "NPC spawn references aggregate per map and tile with counts"
    );
    let npc_editor = w2_editor(&h, &npc_doc);
    assert!(
        h.ui()[npc_editor.references.heading]
            .caption()
            .starts_with(&format!("Referenced by ({})", spawn_rows.len())),
        "references heading: {}",
        h.ui()[npc_editor.references.heading].caption()
    );
    let heading_labels = npc_editor.references.group_headings.clone();
    assert!(
        heading_labels.is_empty(),
        "a single reference group does not repeat the count as a nested heading"
    );
    let violations = npc_editor.layout_violations(h.ui(), 4);
    assert!(
        violations.is_empty(),
        "NPC reference layout: {violations:#?}"
    );
    save_app_screenshot(&mut h, "m5-d-npc-references.png");

    // Clicking a spawn row opens the map viewer centred on the spawn tile.
    let spawn_source = reference_groups(&initial, &refs, "npcs", &npc_key)
        .into_iter()
        .find(|group| group.caption == "Spawns on")
        .and_then(|group| group.rows.into_iter().next())
        .expect("first spawn row source")
        .source;
    let (map_key, tile) = match spawn_source {
        Source::Map { key, site } => {
            let map = &initial.map_documents[&key];
            let schema = initial.map_schema().expect("maps schema");
            let tile = map_model::entity_record_coord(map, schema, &site.layer, site.index)
                .expect("spawn row");
            (key, tile)
        }
        other => panic!("spawn row source is a map spawn: {other:?}"),
    };
    let spawn_link = npc_editor.references.links[0];
    h.click_widget(spawn_link);
    let _ = h.render();
    let _ = h.render();
    let map_doc = DocKey::Map(map_key);
    let opened_map = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == map_doc)
        .and_then(|document| document.map.as_ref())
        .expect("clicking a spawn row opens the map");
    assert_eq!(opened_map.center, tile, "map opens centred on the tile");
    assert_eq!(opened_map.highlight, Some(tile), "spawn tile highlighted");

    // A real item fallback group: "Used by" keeps the readable source captions.
    let item_key = m47_v1_sorted_keys(&initial, "items")
        .into_iter()
        .find(|key| !refs.refs_to("items", key).is_empty())
        .expect("a referenced item");
    let item_ref_count = refs.count_refs_to("items", &item_key);
    let item_doc = m47_v1_open_record(&mut h, "items", &item_key);
    w2_scroll_top(&mut h, &item_doc);
    let _ = h.render();
    let (item_groups, item_captions) = references_groups(&h, &item_doc);
    let used_heading = format!("Used by ({item_ref_count})");
    assert!(
        item_groups.contains(&used_heading),
        "item fallback group: {item_groups:?}"
    );
    assert_eq!(item_captions.len(), item_ref_count);
    assert!(
        item_captions.iter().all(|caption| !caption.contains('#')),
        "fallback captions have no raw list index: {item_captions:?}"
    );

    // Shop hosts: Hosted by lists the NPC whose behaviour id points at it.
    w2_close_all(&mut h);
    let shop_doc = m47_v1_open_record(&mut h, "shops", &shop_key);
    w2_settle_thumbs(&mut h);
    w2_scroll_top(&mut h, &shop_doc);
    let _ = h.render();
    let (shop_groups, shop_captions) = references_groups(&h, &shop_doc);
    let shop_host_name = test_display_name(&initial, "npcs", &shop_host_key);
    assert!(
        shop_groups.contains(&"Hosted by (1)".to_owned()),
        "shop Hosted by heading: {shop_groups:?}"
    );
    assert_eq!(shop_captions, vec![shop_host_name.clone()]);
    let shop_violations = w2_editor(&h, &shop_doc).layout_violations(h.ui(), 4);
    assert!(
        shop_violations.is_empty(),
        "shop host references layout: {shop_violations:#?}"
    );
    save_app_screenshot(&mut h, "m5-d-shop-references.png");
    let hosted_link = w2_editor(&h, &shop_doc).references.links[0];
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
    let (inn_groups, inn_captions) = references_groups(&h, &inn_doc);
    assert!(
        inn_groups.contains(&"Hosted by (1)".to_owned()),
        "inn Hosted by heading: {inn_groups:?}"
    );
    assert_eq!(
        inn_captions,
        vec![test_display_name(&initial, "npcs", &inn_host_key)]
    );
    let inn_violations = w2_editor(&h, &inn_doc).layout_violations(h.ui(), 4);
    assert!(
        inn_violations.is_empty(),
        "inn host references layout: {inn_violations:#?}"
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
    {
        let editor = w2_editor(&h, &class_doc);
        assert_eq!(
            editor.tab_captions(),
            vec!["General".to_owned(), "Stat Curve".to_owned()],
            "class editor tabs"
        );
        assert!(editor.preview.is_none(), "class preview box is removed");
    }
    select_doc_tab(&mut h, &class_doc, "Stat Curve");
    let _ = h.render();

    let canvas = {
        let editor = w2_editor(&h, &class_doc);
        let curve = editor
            .stat_curve
            .as_ref()
            .expect("class Stat Curve tab has a curve");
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
        let curve = editor.stat_curve.as_ref().expect("class curve");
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
    let (canvas_rect, plot_width) = {
        let editor = w2_editor(&h, &class_doc);
        let curve = editor.stat_curve.as_ref().expect("class curve");
        (
            h.widget_rect(canvas).expect("curve canvas visible"),
            curve.canvas_width.get() - 54 - 64,
        )
    };
    let hover_x = 54 + (((100 - 1) as f64 / 252.0) * plot_width as f64).round() as i32;
    h.pointer_move(Point::new(canvas_rect.x + hover_x, canvas_rect.y + 80));
    let _ = h.render();
    let (curve_canvas, curve_container) = {
        let editor = w2_editor(&h, &class_doc);
        let curve = editor.stat_curve.as_ref().expect("class curve");
        assert_eq!(curve.hover_level.get(), Some(100), "hover readout level");
        let container = editor
            .tab_layouts
            .iter()
            .find(|tab| tab.caption == "Stat Curve")
            .expect("Stat Curve tab")
            .container;
        (curve.canvas, container)
    };
    let canvas_rect = h.widget_rect(curve_canvas).expect("curve canvas visible");
    let container_rect = h.widget_rect(curve_container).expect("curve page visible");
    assert!(
        canvas_rect.x >= container_rect.x
            && canvas_rect.right() <= container_rect.right()
            && canvas_rect.y >= container_rect.y
            && canvas_rect.bottom() <= container_rect.bottom(),
        "curve canvas {canvas_rect:?} inside tab page {container_rect:?}"
    );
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
        let curve = editor.stat_curve.as_ref().expect("class curve");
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
        let curve = editor.stat_curve.as_ref().expect("class curve");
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
        let curve = editor.stat_curve.as_ref().expect("class curve");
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
        let curve = editor.stat_curve.as_ref().expect("class curve");
        let series = curve.series.borrow().clone();
        let point = series.point(253).unwrap();
        // The class stat edits are still applied to the record, so compare
        // with the current record's class info.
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
    select_doc_tab(&mut h, &class_doc, "Stat Curve");
    let _ = h.render();
    let _ = h.render();
    let editor = w2_editor(&h, &class_doc);
    assert!(
        editor.preview.is_none(),
        "class preview box stays gone at 900"
    );
    let violations = editor.layout_violations(h.ui(), 4);
    assert!(
        violations.is_empty(),
        "class curve 900 layout: {violations:#?}"
    );
    let curve = editor.stat_curve.as_ref().expect("class curve at 900");
    let canvas = curve.canvas;
    let readout = curve.readout_label;
    let container = editor
        .tab_layouts
        .iter()
        .find(|tab| tab.caption == "Stat Curve")
        .expect("Stat Curve tab")
        .container;
    let container_rect = h.widget_rect(container).expect("curve page visible");
    let canvas_rect = h.widget_rect(canvas).expect("curve canvas visible");
    let readout_rect = h.widget_rect(readout).expect("curve readout visible");
    assert!(
        canvas_rect.x >= container_rect.x
            && canvas_rect.right() <= container_rect.right()
            && canvas_rect.y >= container_rect.y
            && canvas_rect.bottom() <= container_rect.bottom(),
        "curve canvas {canvas_rect:?} inside tab page {container_rect:?}"
    );
    assert!(
        readout_rect.y >= canvas_rect.bottom() && readout_rect.bottom() <= container_rect.bottom(),
        "readout {readout_rect:?} sits below canvas {canvas_rect:?} inside {container_rect:?}"
    );
    let plot_width = curve.canvas_width.get() - 54 - 64;
    let hover_x = 54 + (((100 - 1) as f64 / 252.0) * plot_width as f64).round() as i32;
    h.pointer_move(Point::new(
        canvas_rect.x + hover_x,
        canvas_rect.y + canvas_rect.height / 2,
    ));
    let _ = h.render();
    let _ = h.render();
    save_app_screenshot(&mut h, "m5-d-class-curve-900.png");
}

#[test]
fn m5_f_references_refresh_after_edit_in_another_document() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!(
            "skipping m5_f_references_refresh_after_edit_in_another_document: test data is missing"
        );
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!(
            "skipping m5_f_references_refresh_after_edit_in_another_document: client data is missing"
        );
        return;
    };
    let temp = TempDir::new("m5-f-references");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config");
    let project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let refs = RefIndex::build(&project);

    // Pick an item referenced by a normal record field (shop trade or similar)
    // and another item to repoint that reference at.
    let mut picked = None;
    for item_key in m47_v1_sorted_keys(&project, "items") {
        if refs.count_refs_to("items", &item_key) < 4 {
            continue;
        }
        for site in refs.refs_to("items", &item_key) {
            let Source::Record { table, key } = &site.source else {
                continue;
            };
            if table == "items" {
                continue;
            }
            let Some(schema) = project.schema(table) else {
                continue;
            };
            if schema.attach_to.is_some() {
                continue;
            }
            let target = RecordRef::new(table.clone(), key.clone());
            let Ok(old) = edit::value_at(&project, &target, &site.path) else {
                continue;
            };
            if !matches!(old, Value::Ref(RefValue::Key(_))) {
                continue;
            }
            let Some(other_item) = m47_v1_sorted_keys(&project, "items")
                .into_iter()
                .find(|candidate| candidate != &item_key)
            else {
                continue;
            };
            picked = Some((item_key.clone(), target, site.path.clone(), old, other_item));
            break;
        }
        if picked.is_some() {
            break;
        }
    }
    let (item_key, source_target, source_path, old_value, other_item) =
        picked.expect("a record field references an item");

    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1600, 900).expect("a GPU adapter");
    assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    let main_form = h.app().form;
    h.ui().set_form_size(main_form, 1600, 900);
    let _ = h.render();
    let _ = h.render();

    let item_doc = m47_v1_open_record(&mut h, "items", &item_key);
    w2_scroll_top(&mut h, &item_doc);
    let _ = h.render();
    let before_count = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .refs
        .count_refs_to("items", &item_key);
    let before_captions = w2_editor(&h, &item_doc).references.captions.clone();
    assert!(!before_captions.is_empty());
    let source_doc = DocKey::Record {
        table: source_target.table.clone(),
        key: source_target.key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(source_doc.clone())));
    let _ = h.render();
    let _ = h.render();

    // Edit the referencing record in another document.
    let command = Command::SetValue {
        target: source_target.clone(),
        path: source_path.clone(),
        old: old_value.clone(),
        new: Value::Ref(RefValue::Key(other_item.clone())),
    };
    h.send(Msg::Command(CommandMsg::Apply {
        doc: source_doc.clone(),
        command,
        coalesce: false,
    }));
    let _ = h.render();
    let after_count = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .refs
        .count_refs_to("items", &item_key);
    assert_eq!(after_count, before_count - 1, "reference index updated");
    let editor = w2_editor(&h, &item_doc);
    let after_captions = editor.references.captions.clone();
    assert_ne!(
        after_captions, before_captions,
        "open item editor references list refreshed live"
    );
    assert_eq!(
        h.ui()[editor.references.heading].caption(),
        format!("Referenced by ({after_count})"),
        "references heading count updated"
    );
    let expected: Vec<String> = {
        let open = h.app().open.as_ref().unwrap();
        reference_groups(&open.project, &open.refs, "items", &item_key)
            .into_iter()
            .flat_map(|group| group.rows.into_iter().map(|row| row.caption))
            .collect()
    };
    assert_eq!(
        after_captions, expected,
        "references rows match the new index"
    );

    // Show the refreshed list in the item document for the screenshot.
    h.send(Msg::Document(DocumentMsg::Activate(item_doc.clone())));
    w2_settle_thumbs(&mut h);
    let _ = h.render();
    let _ = h.render();
    let heading = w2_editor(&h, &item_doc).references.heading;
    assert!(
        h.ui()[heading].caption().starts_with("Referenced by ("),
        "references panel still lists remaining references"
    );
    save_app_screenshot(&mut h, "m5-f-references.png");

    // Undo the edit in the source document; the item's references come back.
    h.send(Msg::Document(DocumentMsg::Activate(source_doc.clone())));
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    let _ = h.render();
    assert_eq!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .refs
            .count_refs_to("items", &item_key),
        before_count,
        "undo restores the reference"
    );
    assert_eq!(
        w2_editor(&h, &item_doc).references.captions,
        before_captions,
        "undo refreshes the references list too"
    );
}

#[test]
#[ignore = "perf: run with cargo xtask perf"]
fn perf_reference_list_refresh_real_project() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping perf_reference_list_refresh_real_project: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping perf_reference_list_refresh_real_project: client data is missing");
        return;
    };
    let temp = TempDir::new("m5-f-ref-perf");
    let project_dir = temp.path.join("project");
    let project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let refs = RefIndex::build(&project);
    let targets: Vec<(String, Key)> = m47_v1_sorted_keys(&project, "items")
        .into_iter()
        .filter(|key| !refs.refs_to("items", key).is_empty())
        .take(12)
        .map(|key| ("items".to_owned(), key))
        .collect();
    assert!(!targets.is_empty(), "referenced items in test data");
    let iterations = 50usize;
    let start = Instant::now();
    let mut total_rows = 0usize;
    for _ in 0..iterations {
        for (table, key) in &targets {
            let groups = reference_groups(&project, &refs, table, key);
            total_rows += groups.iter().map(|group| group.rows.len()).sum::<usize>();
        }
    }
    let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
    let per_refresh = elapsed_ms / (iterations * targets.len()) as f64;
    eprintln!(
        "perf references list rebuild: {per_refresh:.4} ms per open editor ({total_rows} rows total)"
    );
    perf_budget(
        "reference list rebuild per open record editor",
        per_refresh,
        5.0,
        false,
    );
}

fn pick_item_record_reference(
    project: &Project,
    refs: &RefIndex,
    min_refs: usize,
) -> Option<(Key, RecordRef, FieldPath, Value, Key)> {
    for item_key in m47_v1_sorted_keys(project, "items") {
        if refs.count_refs_to("items", &item_key) < min_refs {
            continue;
        }
        for site in refs.refs_to("items", &item_key) {
            let Source::Record { table, key } = &site.source else {
                continue;
            };
            if table == "items" {
                continue;
            }
            let Some(schema) = project.schema(table) else {
                continue;
            };
            if schema.attach_to.is_some() {
                continue;
            }
            let target = RecordRef::new(table.clone(), key.clone());
            let Ok(old) = edit::value_at(project, &target, &site.path) else {
                continue;
            };
            if !matches!(old, Value::Ref(RefValue::Key(_))) {
                continue;
            }
            let other_item = m47_v1_sorted_keys(project, "items")
                .into_iter()
                .find(|candidate| candidate != &item_key)?;
            return Some((item_key, target, site.path.clone(), old, other_item));
        }
    }
    None
}

#[derive(Debug, PartialEq, Eq)]
struct ReferenceListLayout {
    rows: Vec<(bool, i32, i32, i32, i32)>,
    scroll: (i32, i32, i32, i32),
    visible_links: usize,
    max_scroll: i32,
}

fn reference_row_rects(h: &mut Harness<App>, doc: &DocKey) -> ReferenceListLayout {
    let editor = w2_editor(h, doc);
    let scroll = editor.references.scroll;
    let mut rows = Vec::new();
    for row_kind in &editor.references.row_kinds {
        let (is_link, rect) = match *row_kind {
            crate::editor::record::ReferenceListRow::Heading(index) => (
                false,
                h.widget_rect(editor.references.group_headings[index])
                    .expect("group heading visible"),
            ),
            crate::editor::record::ReferenceListRow::Link(index) => (
                true,
                h.widget_rect(editor.references.links[index])
                    .expect("reference row visible"),
            ),
        };
        rows.push((is_link, rect.x, rect.y, rect.width, rect.height));
    }
    let scroll_rect = h.widget_rect(scroll).expect("references scroll visible");
    let visible_links = rows
        .iter()
        .filter(|(is_link, x, y, w, h)| {
            *is_link
                && *y >= scroll_rect.y
                && *y + *h <= scroll_rect.bottom()
                && *x >= scroll_rect.x
                && *x + *w <= scroll_rect.right()
        })
        .count();
    h.ui()[scroll].scroll_to(Point::new(0, 10_000));
    let _ = h.render();
    let max_scroll = h.ui()[scroll].position().y;
    h.ui()[scroll].scroll_to(Point::new(0, 0));
    let _ = h.render();
    ReferenceListLayout {
        rows,
        scroll: (
            scroll_rect.x,
            scroll_rect.y,
            scroll_rect.width,
            scroll_rect.height,
        ),
        visible_links,
        max_scroll,
    }
}

#[test]
fn m5_f_refreshed_references_layout_matches_fresh_editor_and_count_shrinks() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!(
            "skipping m5_f_refreshed_references_layout_matches_fresh_editor_and_count_shrinks: test data is missing"
        );
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!(
            "skipping m5_f_refreshed_references_layout_matches_fresh_editor_and_count_shrinks: client data is missing"
        );
        return;
    };
    let temp = TempDir::new("m5-f-ref-layout");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config");
    let project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let refs = RefIndex::build(&project);
    let (item_key, source_target, source_path, old_value, other_item) =
        pick_item_record_reference(&project, &refs, 4)
            .expect("an item with at least four record references");

    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1600, 900).expect("a GPU adapter");
    assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    let main_form = h.app().form;
    h.ui().set_form_size(main_form, 1600, 900);
    let _ = h.render();
    let _ = h.render();

    let item_doc = m47_v1_open_record(&mut h, "items", &item_key);
    w2_scroll_top(&mut h, &item_doc);
    let _ = h.render();
    let before_editor = w2_editor(&h, &item_doc);
    let before_count = before_editor.references.links.len();
    let old_headings = before_editor.references.group_headings.clone();
    let old_links = before_editor.references.links.clone();
    assert!(before_count >= 4, "enough rows to exercise scrolling");

    // Edit a referencing record in another document; the item's list refreshes
    // while its tab is in the background.
    let source_doc = DocKey::Record {
        table: source_target.table.clone(),
        key: source_target.key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(source_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    let command = Command::SetValue {
        target: source_target.clone(),
        path: source_path,
        old: old_value,
        new: Value::Ref(RefValue::Key(other_item)),
    };
    h.send(Msg::Command(CommandMsg::Apply {
        doc: source_doc.clone(),
        command,
        coalesce: false,
    }));
    let _ = h.render();
    for heading in old_headings {
        assert!(
            h.ui().get(heading).is_none(),
            "old group heading widget removed"
        );
    }
    for link in old_links {
        assert!(h.ui().get(link).is_none(), "old row widget removed");
    }
    assert_eq!(
        w2_editor(&h, &item_doc).references.links.len(),
        before_count - 1,
        "refreshed row count shrinks by one"
    );
    assert_eq!(
        w2_editor(&h, &item_doc).references.row_kinds.len(),
        before_count - 1,
        "single-group list rows shrink by one without a duplicate heading"
    );

    h.send(Msg::Document(DocumentMsg::Activate(item_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    let refreshed = reference_row_rects(&mut h, &item_doc);
    assert_eq!(
        w2_editor(&h, &item_doc).references.links.len(),
        before_count - 1
    );

    // Save the edit, close all tabs and reopen the item for a fresh layout to
    // compare against the refreshed list.
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    w2_close_all(&mut h);
    let _ = h.render();
    let fresh_doc = m47_v1_open_record(&mut h, "items", &item_key);
    w2_scroll_top(&mut h, &fresh_doc);
    let _ = h.render();
    let _ = h.render();
    let fresh = reference_row_rects(&mut h, &fresh_doc);
    assert_eq!(
        refreshed.rows, fresh.rows,
        "refreshed row rects match a freshly opened editor"
    );
    assert_eq!(
        refreshed.scroll, fresh.scroll,
        "refreshed scroll box rect matches a freshly opened editor"
    );
    assert_eq!(
        refreshed.visible_links, fresh.visible_links,
        "refreshed visible row count matches a freshly opened editor"
    );
    assert!(
        refreshed.max_scroll > 0,
        "the list scrolls after rows are rebuilt"
    );
    assert_eq!(
        refreshed.max_scroll, fresh.max_scroll,
        "refreshed scroll content height matches a freshly opened editor"
    );
}

#[test]
fn r5_reference_heading_and_attach_button_do_not_overlap_narrow() {
    let Some((mut h, _temp, _hooks, project)) = open_review_project("r5-refs-narrow", 1024, 768)
    else {
        eprintln!(
            "skipping r5_reference_heading_and_attach_button_do_not_overlap_narrow: test data is missing"
        );
        return;
    };
    let filler_key = m47_v1_sorted_keys(&project, "items")
        .into_iter()
        .next()
        .expect("an item");
    let check = |h: &mut Harness<App>, doc: &DocKey, label: &str| -> bool {
        let Some(editor) = h
            .app()
            .documents
            .iter()
            .find(|document| &document.key == doc)
            .and_then(|document| document.editor.as_ref())
        else {
            return false;
        };
        let Some(button) = editor.references.attach_button else {
            return false;
        };
        let heading = editor.references.heading;
        let Some(heading_rect) = h.widget_rect(heading) else {
            return false;
        };
        let Some(button_rect) = h.widget_rect(button) else {
            return false;
        };
        assert!(
            heading_rect.right() <= button_rect.x,
            "{label}: heading {heading_rect:?} must not overlap Attach button {button_rect:?}"
        );
        let heading_caption = h.ui()[heading].caption().to_owned();
        assert!(
            h.ui().text_size(&heading_caption, false).width <= heading_rect.width,
            "{label}: heading caption {heading_caption:?} fits its {heading_rect:?}"
        );
        let button_caption = h.ui()[button].caption().to_owned();
        assert!(
            h.ui().text_size(&button_caption, false).width <= button_rect.width,
            "{label}: button caption {button_caption:?} fits its {button_rect:?}"
        );
        true
    };
    let mut checked = 0;
    for table in ["inns", "shops", "skill_masters"] {
        let key = m47_v1_sorted_keys(&project, table)
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("a {table} record"));
        // Normal width at 1024x768.
        h.send(Msg::Document(DocumentMsg::CloseAll));
        let _ = h.render();
        let doc = m47_v1_open_record(&mut h, table, &key);
        w2_settle_thumbs(&mut h);
        let _ = h.render();
        let _ = h.render();
        if check(&mut h, &doc, &format!("{table} at 1024")) {
            checked += 1;
        }
        // Narrow split group: the record sits in the left half.
        let filler = m47_v1_open_record(&mut h, "items", &filler_key);
        let _ = h.render();
        let _ = h.render();
        h.send(Msg::Menu(MenuMsg::SplitEditor));
        let _ = h.render();
        let _ = h.render();
        let dock = h.app().dock;
        assert!(h.ui()[dock].is_document_area_split());
        assert!(
            check(&mut h, &doc, &format!("{table} in a split view")),
            "{table}: references panel visible in split view"
        );
        h.send(Msg::Menu(MenuMsg::CloseSplit));
        let _ = h.render();
        let _ = (filler, doc);
        checked += 1;
    }
    assert_eq!(
        checked, 6,
        "inns, shops and skill masters checked normally and split"
    );
}

#[test]
fn r5_short_record_box_references_use_the_free_width() {
    let Some((mut h, _temp, _hooks, project)) =
        open_review_project("r5-short-record-refs", 1024, 768)
    else {
        eprintln!(
            "skipping r5_short_record_box_references_use_the_free_width: test data is missing"
        );
        return;
    };
    let key = m47_v1_sorted_keys(&project, "classes")
        .into_iter()
        .find(|key| {
            crate::editor::associations::reference_groups(
                &project,
                &h.app().open.as_ref().expect("open").refs,
                "classes",
                key,
            )
            .iter()
            .any(|group| !group.rows.is_empty())
        })
        .expect("a class with references");
    let doc = m47_v1_open_record(&mut h, "classes", &key);
    w2_settle_thumbs(&mut h);
    let _ = h.render();
    let _ = h.render();
    let editor = w2_editor(&h, &doc);
    let group_rect = h
        .widget_rect(editor.record_group())
        .expect("class Record group");
    let refs_rect = h
        .widget_rect(editor.references.panel)
        .expect("class references panel");
    assert!(
        refs_rect.width >= 300,
        "Referenced by grows into the free Record width: {refs_rect:?} in {group_rect:?}"
    );
    for (link, full) in editor
        .references
        .links
        .iter()
        .zip(&editor.references.captions)
    {
        assert_eq!(
            h.ui()[*link].caption(),
            full.as_str(),
            "each reference row shows its full caption instead of an ellipsis"
        );
    }
}
