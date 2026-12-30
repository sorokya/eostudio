use super::harness::*;

use crate::map_edit::{entity_list, properties};
use crate::msg::DockMsg;

fn tree_node_point(
    h: &mut Harness<App>,
    tree: Handle<bevel::TreeView<Msg>>,
    target: bevel::NodeId,
) -> Option<Point> {
    let rect = h.widget_rect(tree)?;
    let font = h.ui().font().cloned();
    let metrics = h.ui().theme_metrics();
    for y in (0..rect.height).step_by(2) {
        // Start inside the caption area (past the root line/image glyph),
        // because a tree only selects when the click lands on the label.
        for x in (45..rect.width.saturating_sub(4)).step_by(4) {
            if h.ui()[tree].hit_test(Point::new(x, y), font.as_ref(), &metrics) == Some(target) {
                return Some(Point::new(rect.x + x, rect.y + y));
            }
        }
    }
    None
}

fn wait_project_open(h: &mut Harness<App>) {
    while h.app().open.is_none() {
        assert!(
            h.wait_for_message(Duration::from_secs(30)),
            "project load did not deliver a message"
        );
    }
}

fn town_music_id(project: &Project, map_key: &Key) -> i32 {
    let map = project.map_documents.get(map_key).expect("map");
    let schema = project.map_schema().expect("maps schema");
    let (field, id_field, _) = properties::music_field(schema).expect("music field");
    match map.header.get(&field.name).and_then(|value| match value {
        Value::Struct(record) => record.get(&id_field.name),
        _ => None,
    }) {
        Some(Value::Int(id)) => i32::try_from(*id).unwrap_or(0),
        _ => 0,
    }
}

fn write_music_toml(project_dir: &Path, id: i32, name: &str) {
    let text = format!("# Display names for map music tracks.\n[tracks]\n{id} = \"{name}\"\n");
    let path = project_dir.join("music.toml");
    unshare_file(&path);
    fs::write(&path, text).expect("write music.toml");
}

#[test]
fn r5_entity_list_rows_use_one_format_and_refill_time_shows_seconds() {
    let Some((_h, _temp, _hooks, project)) = open_review_project("r5-entity-format", 1024, 768)
    else {
        eprintln!("skipping r5_entity_list_rows_use_one_format: test data is missing");
        return;
    };
    let schema = project.map_schema().expect("maps schema");
    let chests = schema.entity_layer("chests").expect("chests layer");
    let time = chests
        .fields
        .iter()
        .find(|field| field.name == "time")
        .expect("chest time field");
    let unit = time.hints.unit.as_deref().unwrap_or("");
    assert!(
        unit.contains("periods") && unit.contains("78 s"),
        "Refill time spells out what a period is in seconds: {unit:?}"
    );

    let mut saw_warp = false;
    let mut saw_stack = false;
    for (map_key, map) in &project.map_documents {
        for row in entity_list::collect_entities(&project, map_key, map, schema) {
            if let Some((x, y)) = row.coord {
                assert_eq!(
                    row.detail(),
                    format!("({x}, {y})"),
                    "every Entity List row shows its tile in one format: {:?}",
                    row.caption
                );
            } else {
                assert_eq!(row.detail(), "No tile");
            }
            assert!(
                !row.caption.starts_with('('),
                "no row puts the coordinate in front of the caption: {:?}",
                row.caption
            );
            let is_warp = row.layer_label == "Warps";
            if is_warp {
                saw_warp = true;
                assert!(
                    row.caption.starts_with("Warp"),
                    "warp captions name the destination: {:?}",
                    row.caption
                );
            }
            if row.caption.contains(" more") {
                saw_stack = true;
                assert!(
                    row.caption.contains(" more NPC")
                        || row.caption.contains(" more item")
                        || row.caption.contains(" more warp")
                        || row.caption.contains(" more sign"),
                    "stack caption names what is stacked: {:?}",
                    row.caption
                );
            }
        }
    }
    assert!(saw_warp, "fixture has warp rows");
    let _ = saw_stack;
}

#[test]
fn m7_c_entity_list_descriptions_filter_click_and_stacks() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping M7 C entity list test: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping M7 C entity list test: client test data is missing");
        return;
    };
    let temp = TempDir::new("m7-c-entity-list");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let imported = import_test_project_with_client(&server, &client_dir, &project_dir);
    let map_key = find_town_map(&imported).expect("a town map");
    let schema = imported.map_schema().expect("maps schema").clone();
    let map = imported.map_documents.get(&map_key).expect("town map");
    let expected_rows = entity_list::collect_entities(&imported, &map_key, map, &schema);
    assert!(!expected_rows.is_empty(), "the town map has entities");
    let npc_row = expected_rows
        .iter()
        .find(|row| row.layer_label == "NPC Spawns" && row.description.contains('×'))
        .expect("an NPC spawn row with an amount")
        .clone();
    let warp_row = expected_rows
        .iter()
        .find(|row| row.description.starts_with("Warp to "))
        .expect("a named warp row")
        .clone();
    assert!(
        !warp_row.description.contains('\u{2192}') && !warp_row.caption.contains('\u{2192}'),
        "warp rows use plain text, never a missing arrow glyph"
    );
    assert!(
        warp_row.caption.starts_with("Warp to ")
            && warp_row.caption.chars().count() <= 44
            && warp_row.detail().starts_with('(')
            && warp_row.detail().contains(", "),
        "warp row names the destination and shows its source tile in the common detail format: {:?} / {:?}",
        warp_row.caption,
        warp_row.detail()
    );
    assert!(
        warp_row.tooltip().contains(&warp_row.description)
            && warp_row.tooltip().contains(&warp_row.layer_label),
        "the full warp detail and layer stay in the tooltip: {:?}",
        warp_row.tooltip()
    );
    assert!(
        expected_rows
            .iter()
            .all(|row| row.caption.chars().count() <= 44),
        "Entity List captions stay short and scannable: {:?}",
        expected_rows
            .iter()
            .map(|row| &row.caption)
            .collect::<Vec<_>>()
    );
    let sign_row = expected_rows
        .iter()
        .find(|row| row.description.starts_with("Sign"))
        .cloned();
    assert!(
        warp_row.description.contains('(') && warp_row.description.contains(','),
        "warp description names the destination and coordinates: {}",
        warp_row.description
    );
    assert!(
        !warp_row.description.chars().any(|ch| ch.is_ascii_digit())
            || warp_row.description.contains("Warp to "),
        "warp description shows the destination name"
    );
    if let Some(sign) = &sign_row {
        assert!(
            !sign.description.contains("Sign: Sign"),
            "sign row shows its title: {}",
            sign.description
        );
    }

    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    wait_project_open(&mut h);
    let doc = m47_v1_open_map(&mut h, &map_key);
    let _ = h.render();
    let dock = h
        .app()
        .entity_list_dock
        .as_ref()
        .expect("Entity List dock created on map open");
    let panel = dock.panel;
    let tree = dock.tree;
    let filter_edit = dock.filter;
    assert_eq!(h.ui()[tree].roots().len(), expected_rows.len());
    h.ui().activate_panel(panel);
    let _ = h.render();
    assert!(h.widget_rect(tree).is_some(), "Entity List tree visible");

    // Filter by a named NPC (e.g. "Crow") and verify the rows narrow.
    let query = if expected_rows
        .iter()
        .any(|row| row.description.contains("Crow"))
    {
        "Crow".to_owned()
    } else {
        npc_row
            .description
            .split(" ×")
            .next()
            .unwrap_or("")
            .to_owned()
    };
    h.focus_widget(filter_edit);
    h.type_text(&query);
    let _ = h.render();
    let dock = h.app().entity_list_dock.as_ref().expect("Entity List dock");
    assert_eq!(dock.filter_text, query);
    let filtered_nodes = h.ui()[tree].visible_nodes();
    assert!(!filtered_nodes.is_empty(), "filter `{query}` matches rows");
    let mut matched = false;
    for node in &filtered_nodes {
        let caption = h.ui()[tree].caption(*node).unwrap_or("").to_owned();
        let detail = h.ui()[tree].detail(*node).unwrap_or("").to_owned();
        if caption.to_lowercase().contains(&query.to_lowercase())
            || detail.to_lowercase().contains(&query.to_lowercase())
        {
            matched = true;
        }
    }
    assert!(matched, "filter `{query}` keeps matching rows visible");
    h.ui().activate_panel(panel);
    let _ = h.render();
    save_app_screenshot(&mut h, "m7-c-entity-list-filtered.png");

    // Clear the filter, click an NPC row and verify the map centres and selects.
    let clear_doc = doc.clone();
    h.send(Msg::Map(crate::msg::MapMsg::EntityFilter {
        doc: clear_doc,
        text: String::new(),
    }));
    let _ = h.render();
    let row_key = {
        let rows = entity_list::collect_entities(
            &h.app().open.as_ref().expect("open project").project,
            &map_key,
            &h.app()
                .open
                .as_ref()
                .expect("open project")
                .project
                .map_documents[&map_key],
            h.app()
                .open
                .as_ref()
                .expect("open project")
                .project
                .map_schema()
                .expect("maps schema"),
        );
        rows.into_iter()
            .find(|row| row.members.is_empty() && row.coord.is_some())
            .expect("a single entity row")
    };
    let coord = row_key.coord.expect("row tile");
    let node = h.ui()[tree]
        .find(&row_key.key)
        .expect("row node in the tree");
    let point = tree_node_point(&mut h, tree, node).expect("row point");
    h.click(point);
    let _ = h.render();
    let map_doc = m47_v1_map_doc(&h, &doc).expect("map document");
    assert_eq!(map_doc.center, coord, "clicking the row centers the map");
    assert_eq!(
        map_doc.highlight,
        Some(coord),
        "clicking the row selects/highlights the tile"
    );

    // Stacked spawns group into one expandable row.
    let Some((stack_key, stack_tile, stack_count)) = find_stacked_spawn_tile(&imported) else {
        eprintln!("skipping stack check: no stacked spawn tile in test data");
        return;
    };
    let stack_doc = m47_v1_open_map(&mut h, &stack_key);
    let _ = h.render();
    let rows = entity_list::collect_entities(
        &imported,
        &stack_key,
        &imported.map_documents[&stack_key],
        &schema,
    );
    let stack_row = rows
        .iter()
        .find(|row| row.coord == Some(stack_tile) && row.members.len() == stack_count)
        .expect("one grouped stack row");
    let parent = h.ui()[tree]
        .find(&stack_row.key)
        .expect("stack parent node");
    assert_eq!(
        h.ui()[tree].children(parent).map(<[bevel::NodeId]>::len),
        Some(stack_count),
        "the stack row expands to its members"
    );
    let before_expand = h.ui()[tree].visible_nodes().len();
    h.send(Msg::Map(crate::msg::MapMsg::EntityExpand {
        doc: stack_doc.clone(),
        node: parent,
    }));
    let _ = h.render();
    let parent = h.ui()[tree]
        .find(&stack_row.key)
        .expect("stack parent node after refresh");
    assert!(h.ui()[tree].is_expanded(parent), "stack row is expanded");
    assert!(
        h.ui()[tree].visible_nodes().len() > before_expand,
        "expanding reveals member rows"
    );
    let expanded_members = h.ui()[tree].children(parent).unwrap_or(&[]).to_vec();
    assert_eq!(expanded_members.len(), stack_count);
    for member in expanded_members {
        assert!(
            h.ui()[tree].caption(member).is_some(),
            "each stack member has a description"
        );
    }
}

#[test]
fn m7_c_map_properties_music_names_edits_resize_undo_and_doors() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping M7 C properties test: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping M7 C properties test: client test data is missing");
        return;
    };
    // music.toml accepts the canonical [tracks] table and an array form.
    let parsed = properties::MusicNames::parse(
        "[[tracks]]\nid = 2\nname = \"Menu\"\n[[tracks]]\nid = 4\ntitle = \"Town\"\n",
    )
    .expect("array music.toml parses");
    assert_eq!(parsed.label(2), "Menu");
    assert_eq!(parsed.label(4), "Town");
    assert_eq!(parsed.label(9), "Track 9");

    let temp = TempDir::new("m7-c-properties");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let imported = import_test_project_with_client(&server, &client_dir, &project_dir);
    let map_key = find_town_map(&imported).expect("a town map");
    let track_id = town_music_id(&imported, &map_key);
    let track_name = "Aeven Nights";
    write_music_toml(&project_dir, track_id, track_name);
    let schema = imported.map_schema().expect("maps schema").clone();
    let old_map = imported.map_documents[&map_key].clone();
    let old_name = map_name(&old_map, &schema).to_owned();
    let old_width = map_width(&old_map, &schema);
    let old_height = map_height(&old_map, &schema);

    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    wait_project_open(&mut h);
    let doc = m47_v1_open_map(&mut h, &map_key);
    let _ = h.render();
    assert_eq!(
        h.app().music_names.name(track_id),
        Some(track_name),
        "music.toml names are loaded"
    );
    let (props_panel, music_picker, size_handles) = {
        let props = h
            .app()
            .properties_dock
            .as_ref()
            .expect("Map Properties dock");
        let music = props.music.as_ref().expect("music widget");
        let size = props.size.as_ref().expect("size widget");
        (
            props.panel,
            music.picker,
            (size.width, size.height, size.clipped, size.resize),
        )
    };
    {
        h.ui().activate_panel(props_panel);
        let _ = h.render();
        assert_eq!(
            h.ui()[music_picker].text(),
            track_name,
            "music picker shows the music.toml name"
        );
        assert_eq!(h.ui()[music_picker].selection(), Some(track_id as usize));
        assert_eq!(h.ui()[size_handles.0].get_value(), old_width + 1);
        assert_eq!(h.ui()[size_handles.1].get_value(), old_height + 1);
        assert!(
            h.ui()[size_handles.2].caption().is_empty() || !h.ui()[size_handles.2].is_visible(),
            "no warning when every entity is inside the map"
        );
    }
    save_app_screenshot(&mut h, "m7-c-map-properties-music.png");

    // Editing the name is an undoable document command and updates live.
    h.send(Msg::Map(crate::msg::MapMsg::HeaderEdit {
        doc: doc.clone(),
        path: FieldPath::new("name"),
        value: Value::Str("Aeven Renamed".to_owned()),
        coalesce: false,
    }));
    let _ = h.render();
    {
        let open = h.app().open.as_ref().expect("open project");
        let schema = open.project.map_schema().expect("maps schema");
        let map = &open.project.map_documents[&map_key];
        assert_eq!(map_name(map, schema), "Aeven Renamed");
        let document = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .expect("map document");
        assert_eq!(
            document.undo.len(),
            1,
            "one map edit command on the undo stack"
        );
        assert!(document.dirty);
    }
    let name_edit = {
        let props = h.app().properties_dock.as_ref().expect("properties");
        props
            .widgets
            .iter()
            .find_map(|widget| match widget {
                properties::HeaderWidget::Text { field, edit } if field == "name" => Some(*edit),
                _ => None,
            })
            .expect("name edit widget")
    };
    assert_eq!(h.ui()[name_edit].text(), "Aeven Renamed");
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    {
        let open = h.app().open.as_ref().expect("open project");
        let schema = open.project.map_schema().expect("maps schema");
        let map = &open.project.map_documents[&map_key];
        assert_eq!(
            map_name(map, schema),
            old_name,
            "undo restores the map name"
        );
    }
    assert_eq!(h.ui()[name_edit].text(), old_name);

    // Music id and control edits change the struct fields and refresh the picker.
    let next_track = if track_id == 0 { 1 } else { 0 };
    h.send(Msg::Map(crate::msg::MapMsg::HeaderEdit {
        doc: doc.clone(),
        path: FieldPath::new("music.id"),
        value: Value::Int(i64::from(next_track)),
        coalesce: false,
    }));
    let _ = h.render();
    let music_picker = {
        let props = h.app().properties_dock.as_ref().expect("properties");
        let music = props.music.as_ref().expect("music widget");
        music.picker
    };
    assert_eq!(
        h.ui()[music_picker].text(),
        format!("Track {next_track}"),
        "an unnamed track defaults to Track N"
    );
    let control_variant = {
        let props = h.app().properties_dock.as_ref().expect("properties");
        let music = props.music.as_ref().expect("music widget");
        music
            .control_variants
            .iter()
            .find(|variant| *variant != "interrupt_if_different_play_once")
            .cloned()
            .unwrap_or_else(|| "interrupt_if_different_play_once".to_owned())
    };
    h.send(Msg::Map(crate::msg::MapMsg::HeaderEdit {
        doc: doc.clone(),
        path: FieldPath::new("music.control"),
        value: Value::Enum(control_variant.clone()),
        coalesce: false,
    }));
    let _ = h.render();
    {
        let open = h.app().open.as_ref().expect("open project");
        let map = &open.project.map_documents[&map_key];
        let (field, _, control_field) =
            properties::music_field(open.project.map_schema().expect("maps schema"))
                .expect("music field");
        let record = match map.header.get(&field.name) {
            Some(Value::Struct(record)) => record,
            _ => panic!("music struct"),
        };
        assert_eq!(
            record.get(&control_field.expect("control field").name),
            Some(&Value::Enum(control_variant))
        );
    }

    // Shrinking confirms what will be removed, removes it, and is one undo step.
    let (new_width_tiles, new_height_tiles) = (2, 2);
    let (new_width, new_height) = (new_width_tiles - 1, new_height_tiles - 1);
    let before_resize = {
        let open = h.app().open.as_ref().expect("open project");
        open.project.map_documents[&map_key].clone()
    };
    let expected_clipped = properties::clipped_entities(&old_map, &schema, new_width, new_height);
    let open = h.app().open.as_ref().expect("open project");
    let plan = edit::plan_map_resize(
        &open.project,
        &open.refs,
        &map_key,
        new_width,
        new_height,
        edit::MapResizeAnchor::TopLeft,
    )
    .expect("resize plan");
    assert_eq!(
        plan.summary.entities_total(),
        expected_clipped,
        "plan counts the clipped entities"
    );
    {
        let props = h.app().properties_dock.as_ref().expect("properties");
        let size = props.size.as_ref().expect("size widget");
        let width = size.width;
        let height = size.height;
        h.ui()[width].set_value(new_width_tiles);
        h.ui()[height].set_value(new_height_tiles);
    }
    let entities_before: usize = old_map.entity_layers.values().map(Vec::len).sum::<usize>();
    {
        let panel_rect = h
            .widget_rect(props_panel)
            .expect("Map Properties panel visible");
        let scroll = h
            .widgets::<ScrollBox>()
            .into_iter()
            .find(|handle| {
                h.widget_rect(*handle).is_some_and(|rect| {
                    rect.x >= panel_rect.x
                        && rect.right() <= panel_rect.right()
                        && rect.y >= panel_rect.y
                        && rect.bottom() <= panel_rect.bottom()
                })
            })
            .expect("Map Properties scroll box");
        let scroll_rect = h.widget_rect(scroll).expect("properties scroll visible");
        let resize_rect = h
            .widget_rect(size_handles.3)
            .expect("resize button visible in the dock");
        let current = h.ui()[scroll].position().y;
        let target_y = (current + resize_rect.y - scroll_rect.y - 16).max(0);
        h.ui()[scroll].scroll_to(Point::new(0, target_y));
    }
    let _ = h.render();
    h.click_widget(size_handles.3);
    let _ = h.render();
    let _ = h.render();
    if plan.has_removals() {
        let dialog_form = h
            .app()
            .map_resize_dialog
            .expect("shrinking opens the Resize Map confirmation");
        // Confirmation is shown before applying anything.
        {
            let open = h.app().open.as_ref().expect("open project");
            let map = &open.project.map_documents[&map_key];
            assert_eq!(map_width(map, &schema), old_width);
            assert_eq!(map_height(map, &schema), old_height);
        }
        let rows = properties::resize_removal_rows(&schema, &plan.summary);
        let list = h
            .widgets::<bevel::ListView<Msg>>()
            .into_iter()
            .find(|list| h.ui()[*list].len() == rows.len())
            .expect("resize confirmation removal list");
        for (row, (kind, count)) in rows.iter().enumerate() {
            let item = h.ui()[list].item(row);
            assert_eq!(item.text(0), kind, "confirmation lists the kind");
            assert_eq!(
                item.text(1),
                crate::display::grouped_number(*count),
                "confirmation lists the formatted count"
            );
        }
        let form_rect = h.form_rect(dialog_form).expect("dialog rect");
        let confirm = h
            .widgets::<Button<Msg>>()
            .into_iter()
            .find(|button| {
                h.ui()[*button].caption().replace('&', "") == "Resize"
                    && h.widget_rect(*button).is_some_and(|rect| {
                        rect.x >= form_rect.x
                            && rect.y >= form_rect.y
                            && rect.x < form_rect.right()
                            && rect.y < form_rect.bottom()
                    })
            })
            .expect("Resize button in confirmation");
        h.click_widget(confirm);
        let _ = h.render();
        let _ = h.render();
    }
    {
        let open = h.app().open.as_ref().expect("open project");
        let schema = open.project.map_schema().expect("maps schema");
        let map = &open.project.map_documents[&map_key];
        assert_eq!(map_width(map, schema), new_width);
        assert_eq!(map_height(map, schema), new_height);
        let entities_after: usize = map.entity_layers.values().map(Vec::len).sum();
        assert_eq!(
            entities_after,
            entities_before - expected_clipped,
            "resize removes exactly the out-of-bounds entities"
        );
        assert_eq!(
            properties::clipped_entities(map, schema, new_width, new_height),
            0,
            "no clipped entities remain after resize"
        );
    }
    {
        let clipped_handle = {
            let props = h.app().properties_dock.as_ref().expect("properties");
            props.size.as_ref().expect("size widget").clipped
        };
        let caption = h.ui()[clipped_handle].caption().to_owned();
        assert!(
            caption.is_empty() || !h.ui()[clipped_handle].is_visible(),
            "no warning remains after the resize: {caption:?}"
        );
    }
    let status_text = {
        let status = h.app().status;
        h.ui()[status].text(0).unwrap_or("").to_owned()
    };
    assert!(
        status_text.contains("Resized map"),
        "resize reports in the status bar: {status_text}"
    );

    // Undo resize on the map document stack.
    let undo_steps = {
        let document = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .expect("map document");
        document.undo.len()
    };
    assert!(undo_steps >= 2);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    {
        let open = h.app().open.as_ref().expect("open project");
        let schema = open.project.map_schema().expect("maps schema");
        let map = &open.project.map_documents[&map_key];
        assert_eq!(map_width(map, schema), old_width);
        assert_eq!(map_height(map, schema), old_height);
        assert_eq!(map, &before_resize, "one undo restores everything removed");
    }
}

#[test]
fn m7_c_chest_without_spec_live_validation_and_screenshot() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping M7 C chest validation test: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping M7 C chest validation test: client test data is missing");
        return;
    };
    let temp = TempDir::new("m7-c-chest");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let imported = import_test_project_with_client(&server, &client_dir, &project_dir);
    let map_key = find_town_map(&imported).expect("a town map");
    let schema = imported.map_schema().expect("maps schema").clone();
    let map = imported.map_documents[&map_key].clone();
    let width = map_width(&map, &schema);
    let height = map_height(&map, &schema);
    let chest_value = schema
        .enum_def("TileSpec")
        .and_then(|definition| definition.value("chest"))
        .unwrap_or(9) as i32;
    let mut target = (0, 0);
    'find: for y in 0..=height {
        for x in 0..=width {
            if eostudio_core::map_model::spec_i32_at(&map, &schema, x, y) != Some(chest_value) {
                target = (x, y);
                break 'find;
            }
        }
    }
    let item_key = imported
        .tables
        .get("items")
        .and_then(|items| items.keys().next().cloned())
        .expect("an item");
    let chests_before = map.entity_layers.get("chests").map_or(0, Vec::len);

    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    wait_project_open(&mut h);
    let doc = m47_v1_open_map(&mut h, &map_key);
    let _ = h.render();
    assert!(
        !h.app()
            .open
            .as_ref()
            .expect("open project")
            .problems
            .iter()
            .any(|problem| {
                problem.code == validate::ENTITY_REQUIRES
                    && matches!(
                        &problem.location,
                        Location::Map { key, x, y, .. }
                            if key == &map_key && *x == Some(target.0) && *y == Some(target.1)
                    )
            }),
        "the chosen tile starts without an entity-requires problem"
    );

    let record = eostudio_core::map_model::entity_record(
        &schema,
        "chests",
        &[
            ("x", Value::Int(i64::from(target.0))),
            ("y", Value::Int(i64::from(target.1))),
            ("item", Value::Ref(RefValue::Key(item_key))),
        ],
    );
    h.send(Msg::Command(CommandMsg::Apply {
        doc: doc.clone(),
        command: Command::InsertMapEntity {
            map: map_key.clone(),
            layer: "chests".to_owned(),
            index: chests_before,
            value: Value::Struct(record),
        },
        coalesce: false,
    }));
    let _ = h.render();
    h.run_timers_after(Duration::from_millis(400));
    let _ = h.render();
    let problem = h
        .app()
        .open
        .as_ref()
        .expect("open project")
        .problems
        .iter()
        .find(|problem| {
            problem.code == validate::ENTITY_REQUIRES
                && matches!(
                    &problem.location,
                    Location::Map { key, x, y, .. }
                        if key == &map_key && *x == Some(target.0) && *y == Some(target.1)
                )
        })
        .cloned()
        .expect("live validation reports the chest item without a Chest spec");
    assert_eq!(problem.severity, Severity::Warning);
    assert!(
        problem.message.contains("Chest") && problem.message.contains("spec"),
        "message names the expected tile: {}",
        problem.message
    );
    // The Entity List dock also picked up the new entity live.
    let rows_after = entity_list::collect_entities(
        &h.app().open.as_ref().expect("open project").project,
        &map_key,
        &h.app()
            .open
            .as_ref()
            .expect("open project")
            .project
            .map_documents[&map_key],
        h.app()
            .open
            .as_ref()
            .expect("open project")
            .project
            .map_schema()
            .expect("maps schema"),
    );
    let chest_row = rows_after
        .iter()
        .find(|row| row.coord == Some(target) && row.layer_label == "Item Spawns")
        .expect("new chest row in the Entity List");
    assert!(
        chest_row.description.contains('×'),
        "chest description names item and amount: {}",
        chest_row.description
    );
    assert!(
        h.app()
            .entity_list_dock
            .as_ref()
            .is_some_and(|dock| dock.rows.iter().any(|row| row.coord == Some(target))),
        "Entity List dock refreshed after the command"
    );

    // Show the map centered on the offending tile and the Problems dock.
    h.send(Msg::Map(crate::msg::MapMsg::CenterOn {
        doc: doc.clone(),
        tile: Some(target),
    }));
    {
        let problems_panel = h.app().problems_panel;
        h.ui().activate_panel(problems_panel);
    }
    let _ = h.render();
    save_app_screenshot(&mut h, "m7-c-chest-without-spec.png");

    // Undo removes the entity and the problem after live validation.
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    h.run_timers_after(Duration::from_millis(400));
    let _ = h.render();
    assert!(
        !h.app()
            .open
            .as_ref()
            .expect("open project")
            .problems
            .iter()
            .any(|problem| {
                problem.code == validate::ENTITY_REQUIRES
                    && matches!(
                        &problem.location,
                        Location::Map { key, x, y, .. }
                            if key == &map_key && *x == Some(target.0) && *y == Some(target.1)
                    )
            }),
        "undo clears the live entity-requires problem"
    );
}

#[test]
fn m7_int_editor_and_chest_warning_screenshots() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping M7 integration screenshots: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping M7 integration screenshots: client test data is missing");
        return;
    };
    let temp = TempDir::new("m7-int-shots");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let imported = import_test_project_with_client(&server, &client_dir, &project_dir);
    let map_key = find_town_map(&imported).expect("a town map");
    let refs = RefIndex::build(&imported);
    let problems = validate::validate(&imported, &refs);
    let warning = problems
        .iter()
        .find(|problem| {
            problem.code == validate::ENTITY_REQUIRES
                && problem.severity == Severity::Warning
                && problem.message.starts_with("4 ")
        })
        .or_else(|| {
            problems.iter().find(|problem| {
                problem.code == validate::ENTITY_REQUIRES && problem.severity == Severity::Warning
            })
        })
        .cloned()
        .expect("a grouped entity-requires warning");
    let (warning_map, warning_tile) = match &warning.location {
        Location::Map {
            key,
            x: Some(x),
            y: Some(y),
            ..
        } => (key.clone(), (*x, *y)),
        other => panic!("warning has a map location: {other:?}"),
    };
    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    wait_project_open(&mut h);
    let _doc = m47_v1_open_map(&mut h, &map_key);
    w2_settle_thumbs(&mut h);
    let _ = h.render();
    let (props_panel, entity_panel) = {
        let app = h.app();
        (
            app.properties_dock
                .as_ref()
                .expect("Map Properties dock")
                .panel,
            app.entity_list_dock
                .as_ref()
                .expect("Entity List dock")
                .panel,
        )
    };
    h.ui().activate_panel(props_panel);
    let _ = h.render();
    h.ui().activate_panel(entity_panel);
    let _ = h.render();
    assert!(
        h.app()
            .entity_list_dock
            .as_ref()
            .is_some_and(|dock| !dock.rows.is_empty()),
        "Entity List has rows in the editor screenshot"
    );
    save_app_screenshot(&mut h, "m7-int-editor.png");

    // Chest warning screenshot: centre the offending tile and show the
    // Problems panel filtered to warnings with the grouped row selected.
    let warning_doc = m47_v1_open_map(&mut h, &warning_map);
    h.send(Msg::Map(MapMsg::SetZoom {
        doc: warning_doc.clone(),
        zoom: 200,
    }));
    h.send(Msg::Map(MapMsg::CenterOn {
        doc: warning_doc.clone(),
        tile: Some(warning_tile),
    }));
    let problems_panel = h.app().problems_panel;
    let project_panel = h.app().project_panel;
    h.ui().activate_panel(project_panel);
    h.ui().activate_panel(problems_panel);
    h.send(Msg::Problems(ProblemsMsg::SetSeverity(
        Severity::Error,
        false,
    )));
    h.send(Msg::Problems(ProblemsMsg::SetSeverity(
        Severity::Info,
        false,
    )));
    let _ = h.render();
    let row = h
        .app()
        .problem_state
        .view
        .iter()
        .position(|entry| entry.problem == warning)
        .expect("grouped warning row is visible when errors and info are hidden");
    let list = h.app().problem_state.list;
    h.ui()[list].select(Some(row));
    let _ = h.render();
    save_app_screenshot(&mut h, "m7-int-chest-warning.png");
}

#[test]
fn r5_project_tree_keeps_useful_width_when_map_opens() {
    let Some((mut h, _temp, _hooks, project)) = open_review_project("r5-tree-1920", 1920, 1080)
    else {
        eprintln!("skipping r5_project_tree_keeps_useful_width_when_map_opens: test data missing");
        return;
    };
    let map_key = find_town_map(&project)
        .or_else(|| find_map_with_ground(&project))
        .expect("a town map");
    let tree = h.app().project_tree;
    let tree_before = h.widget_rect(tree).expect("tree visible before map");
    let longest = "Leather Gloves 1 of 2";
    let label_w = h.ui().text_size(longest, false).width;
    assert!(
        tree_before.width >= label_w + 36,
        "1920 tree shows long record names before a map opens: {tree_before:?}, name {label_w}"
    );
    let _doc = m47_v1_open_map(&mut h, &map_key);
    w2_settle_thumbs(&mut h);
    let _ = h.render();
    let tree_after = h.widget_rect(tree).expect("tree visible with map open");
    let panel_after = h
        .widget_rect(h.app().project_panel)
        .expect("project panel with map open");
    assert!(
        panel_after.width >= 232 && tree_after.width >= label_w + 36,
        "1920 Project tree keeps a useful width while a map is open: panel {panel_after:?}, tree {tree_after:?}, name {label_w}"
    );

    // A width the user set survives map switches and other documents.
    let host = h.app().dock;
    let mut layout = h.ui()[host].layout();
    layout.sizes.left = 320;
    h.ui().apply_dock_layout(host, &layout);
    let _ = h.render();
    h.send(Msg::Document(DocumentMsg::Open(DocKey::Formulas)));
    let _ = h.render();
    let _ = m47_v1_open_map(&mut h, &map_key);
    w2_settle_thumbs(&mut h);
    let _ = h.render();
    assert_eq!(
        h.ui()[host].layout().sizes.left,
        320,
        "the user's Project tree width stays when a map opens"
    );
    drop(h);
    drop(_hooks);

    // At 1024 the Project tree still keeps its width; the map panels give way.
    let Some((mut h, _temp, _hooks, project)) = open_review_project("r5-tree-1024", 1024, 768)
    else {
        return;
    };
    let map_key = find_town_map(&project)
        .or_else(|| find_map_with_ground(&project))
        .expect("a town map");
    let tree_before = h
        .widget_rect(h.app().project_tree)
        .expect("tree visible before map at 1024");
    let _doc = m47_v1_open_map(&mut h, &map_key);
    w2_settle_thumbs(&mut h);
    let _ = h.render();
    let tree_after = h
        .widget_rect(h.app().project_tree)
        .expect("tree visible with map at 1024");
    let palette_panel = h.app().palette_dock.as_ref().expect("palette dock").panel;
    let palette_rect = h
        .widget_rect(palette_panel)
        .expect("palette panel visible at 1024");
    let viewport = h
        .widget_rect(m47_v1_map_doc(&h, &_doc).expect("map open").viewport)
        .expect("map viewport visible at 1024");
    assert!(
        tree_after.width >= tree_before.width - 4 && tree_after.width >= 200,
        "1024 Project tree keeps its width when the map opens: before {tree_before:?}, after {tree_after:?}"
    );
    assert!(
        palette_rect.width < crate::map_edit::palette::PALETTE_WIDTH,
        "map panels give way at 1024: palette {palette_rect:?}, tree {tree_after:?}"
    );
    assert!(
        viewport.width >= 300,
        "map canvas remains usable at 1024: {viewport:?}"
    );
}

#[test]
fn m11_final_map_docks_hide_without_active_map_and_stack_in_right_column() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping m11_final_map_docks_hide_without_active_map: server data missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping m11_final_map_docks_hide_without_active_map: client data missing");
        return;
    };
    let temp = TempDir::new("m11-final-map-docks");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let map_a = find_town_map(&project)
        .or_else(|| find_map_with_ground(&project))
        .expect("a first map");
    let map_b = project
        .map_documents
        .keys()
        .find(|key| **key != map_a)
        .cloned()
        .expect("a second map");
    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1280, 800).expect("a GPU adapter");
    wait_project_open(&mut h);
    let doc_a = m47_v1_open_map(&mut h, &map_a);
    let _ = h.render();
    let host = h.app().dock;
    let palette_id = crate::map_edit::palette::PALETTE_PANEL_ID;
    let entity_id = crate::map_edit::entity_list::ENTITY_LIST_PANEL_ID;
    let properties_id = crate::map_edit::properties::PROPERTIES_PANEL_ID;
    let panel_ids = [palette_id, entity_id, properties_id];
    for id in panel_ids {
        assert_eq!(
            h.ui()[host].is_panel_closed(id),
            Some(false),
            "{id} is visible with an active map"
        );
        assert_eq!(
            h.ui()[host].panel_side(id),
            Some(bevel::DockSide::Right),
            "{id} docks in the right column"
        );
    }
    // The three map docks share one right-hand tab group, in tab order:
    // Palette / Properties, Entity List, Map Properties, with the palette active.
    let layout = h.ui()[host].layout();
    let entry = |id: &str| {
        layout
            .panels
            .iter()
            .find(|panel| panel.id == id)
            .unwrap_or_else(|| panic!("{id} in layout"))
    };
    let palette_panel = entry(palette_id);
    let entity_panel = entry(entity_id);
    let properties_panel = entry(properties_id);
    assert_eq!(palette_panel.group, entity_panel.group);
    assert_eq!(entity_panel.group, properties_panel.group);
    assert_eq!(
        (
            palette_panel.order,
            entity_panel.order,
            properties_panel.order
        ),
        (0, 1, 2),
        "Palette / Properties, Entity List and Map Properties are one tab group in order"
    );
    assert!(palette_panel.active && !entity_panel.active && !properties_panel.active);
    assert!(
        h.ui()[host].is_panel_active(palette_id) == Some(true),
        "Palette / Properties is the active tab"
    );
    assert!(
        h.widget_rect(h.app().palette_dock.as_ref().expect("palette dock").panel)
            .is_some(),
        "the active Palette / Properties tab is visible"
    );
    assert_eq!(
        h.widget_rect(
            h.app()
                .entity_list_dock
                .as_ref()
                .expect("entity dock")
                .panel
        ),
        None,
        "inactive Entity List tab is hidden behind the active tab"
    );
    let viewport_rect = h
        .widget_rect(m47_v1_map_doc(&h, &doc_a).expect("map A").viewport)
        .expect("viewport visible");
    assert!(
        viewport_rect.width >= 420 && viewport_rect.height >= 400,
        "map viewport takes most of the document area: {viewport_rect:?}"
    );

    // Reset Layout applies the compact right column arrangement.
    h.send(Msg::View(ViewMsg::ResetLayout));
    let _ = h.render();
    for id in panel_ids {
        assert_eq!(
            h.ui()[host].panel_side(id),
            Some(bevel::DockSide::Right),
            "{id} returns to the right column on Reset Layout"
        );
    }

    // Close All hides every map dock and leaves no stale map bound behind.
    h.send(Msg::Document(DocumentMsg::CloseAll));
    let _ = h.render();
    for id in panel_ids {
        assert_eq!(
            h.ui()[host].is_panel_hidden(id),
            Some(true),
            "{id} is hidden after Close All"
        );
    }

    // Opening a second map re-shows and rebinds the docks to it.
    let doc_b = m47_v1_open_map(&mut h, &map_b);
    let _ = h.render();
    for id in panel_ids {
        assert_eq!(
            h.ui()[host].is_panel_hidden(id),
            Some(false),
            "{id} returns when a map is active"
        );
    }
    assert_eq!(
        h.app()
            .properties_dock
            .as_ref()
            .expect("properties dock")
            .map_key,
        map_b,
        "Map Properties rebinds to the newly active map"
    );
    assert_eq!(
        h.app()
            .palette_dock
            .as_ref()
            .and_then(|dock| dock.map_key.clone()),
        Some(map_b.clone()),
        "Palette / Properties rebinds to the newly active map"
    );

    // Activate the Entity List tab, then switch to a non-map document so the
    // map docks are hidden and shown again.
    let entity_panel = h
        .app()
        .entity_list_dock
        .as_ref()
        .expect("entity dock")
        .panel;
    h.ui().activate_panel(entity_panel);
    let _ = h.render();
    assert_eq!(h.ui()[host].is_panel_active(entity_id), Some(true));
    h.send(Msg::Document(DocumentMsg::Open(DocKey::Formulas)));
    let _ = h.render();
    for id in panel_ids {
        assert_eq!(
            h.ui()[host].is_panel_hidden(id),
            Some(true),
            "{id} hides when the active document is not a map"
        );
    }
    // Returning to the map brings them back in the same stable tab order and
    // restores the map tab that was active before hiding.
    h.send(Msg::Document(DocumentMsg::Open(doc_b)));
    let _ = h.render();
    for id in panel_ids {
        assert_eq!(
            h.ui()[host].is_panel_hidden(id),
            Some(false),
            "{id} returns when the map tab is active again"
        );
    }
    let layout = h.ui()[host].layout();
    let order = |id: &str| {
        layout
            .panels
            .iter()
            .find(|panel| panel.id == id)
            .unwrap_or_else(|| panic!("{id} in layout"))
            .order
    };
    assert_eq!(
        (order(palette_id), order(entity_id), order(properties_id)),
        (0, 1, 2),
        "map dock tab order stays stable after hiding and showing them again"
    );
    assert_eq!(
        h.ui()[host].is_panel_active(entity_id),
        Some(true),
        "the active map dock tab is restored when returning to a map"
    );
}

#[test]
fn fb4_map_docks_keep_pin_order_size_and_active_tab_across_doc_switch_and_restart() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping fb4 map dock state test: server data missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping fb4 map dock state test: client data missing");
        return;
    };
    let temp = TempDir::new("fb4-map-dock-state");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let map_key = find_town_map(&project)
        .or_else(|| find_map_with_ground(&project))
        .expect("a map");
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1280, 800).expect("a GPU adapter");
    wait_project_open(&mut h);
    let doc = m47_v1_open_map(&mut h, &map_key);
    w2_settle_thumbs(&mut h);
    let _ = h.render();
    let host = h.app().dock;
    let palette_id = crate::map_edit::palette::PALETTE_PANEL_ID;
    let entity_id = crate::map_edit::entity_list::ENTITY_LIST_PANEL_ID;
    let properties_id = crate::map_edit::properties::PROPERTIES_PANEL_ID;
    let ids = [palette_id, entity_id, properties_id];
    let map_entries = |h: &mut Harness<App>| {
        h.ui()[host]
            .layout()
            .panels
            .into_iter()
            .filter(|panel| ids.contains(&panel.id.as_str()))
            .map(|panel| {
                (
                    panel.id,
                    panel.side,
                    panel.group,
                    panel.order,
                    panel.active,
                    panel.auto_hidden,
                    panel.floating,
                )
            })
            .collect::<Vec<_>>()
    };
    // Arrange a non-default tab order (Properties, Palette, Entity List) and a
    // wider right column, then auto-hide the Palette tab.
    let mut layout = h.ui()[host].layout();
    for panel in &mut layout.panels {
        panel.order = match panel.id.as_str() {
            x if x == properties_id => 0,
            x if x == palette_id => 1,
            x if x == entity_id => 2,
            _ => panel.order,
        };
    }
    layout.sizes.right = 330;
    h.ui().apply_dock_layout(host, &layout);
    let palette_panel = h.app().palette_dock.as_ref().expect("palette dock").panel;
    h.ui().activate_panel(palette_panel);
    let _ = h.render();
    let pin = h.ui()[host]
        .pin_rect(palette_id)
        .expect("Palette has a pin");
    let host_rect = h.widget_rect(host).expect("dock host laid out");
    h.click(Point::new(
        host_rect.x + pin.x + pin.width / 2,
        host_rect.y + pin.y + pin.height / 2,
    ));
    let _ = h.render();
    assert_eq!(
        h.ui()[host].panel_state(palette_id),
        Some(bevel::DockPanelState::AutoHidden),
        "Palette is auto-hidden before switching documents"
    );
    let entity_panel = h
        .app()
        .entity_list_dock
        .as_ref()
        .expect("entity dock")
        .panel;
    h.ui().activate_panel(entity_panel);
    let _ = h.render();
    assert_eq!(h.ui()[host].is_panel_active(entity_id), Some(true));
    h.send(Msg::Dock(DockMsg::LayoutChanged));
    let _ = h.render();
    let expected = map_entries(&mut h);
    assert_eq!(h.ui()[host].layout().sizes.right, 330);

    // Switch to a non-map document: map-only panels hide temporarily without
    // changing their dock state.
    h.send(Msg::Document(DocumentMsg::Open(DocKey::Formulas)));
    let _ = h.render();
    let _ = h.render();
    for id in ids {
        assert_eq!(
            h.ui()[host].is_panel_closed(id),
            Some(false),
            "{id} stays open (temporarily hidden, not closed)"
        );
        assert_eq!(
            h.ui()[host].is_panel_hidden(id),
            Some(true),
            "{id} is hidden while a non-map document is active"
        );
    }
    assert_eq!(
        h.ui()[host].panel_state(palette_id),
        Some(bevel::DockPanelState::AutoHidden),
        "auto-hide state is kept while hidden"
    );
    assert_eq!(
        map_entries(&mut h),
        expected,
        "layout metadata is kept while hidden"
    );

    // Returning to the map restores pin state, tab order, size and active tab.
    h.send(Msg::Document(DocumentMsg::Activate(doc.clone())));
    let _ = h.render();
    let _ = h.render();
    for id in ids {
        assert_eq!(h.ui()[host].is_panel_hidden(id), Some(false));
        assert_eq!(h.ui()[host].is_panel_closed(id), Some(false));
    }
    assert_eq!(
        h.ui()[host].panel_state(palette_id),
        Some(bevel::DockPanelState::AutoHidden),
        "Palette stays auto-hidden after returning to the map"
    );
    assert_eq!(h.ui()[host].is_panel_pinned(palette_id), Some(false));
    assert_eq!(
        map_entries(&mut h),
        expected,
        "tab order, active tab and grouping are preserved"
    );
    assert_eq!(
        h.ui()[host].layout().sizes.right,
        330,
        "right dock width is preserved"
    );
    assert_eq!(h.ui()[host].is_panel_active(entity_id), Some(true));
    save_app_screenshot(&mut h, "fb4-maps-dock-state.png");

    // The same state survives closing and reopening the project while a
    // non-map document is active.
    h.send(Msg::Document(DocumentMsg::Open(DocKey::Formulas)));
    let _ = h.render();
    let _ = h.render();
    h.send(Msg::Dock(DockMsg::LayoutChanged));
    h.send(Msg::Menu(MenuMsg::CloseProject));
    let _ = h.render();
    assert!(h.app().open.is_none());
    h.send(Msg::Menu(MenuMsg::OpenRecent(project_dir.clone())));
    wait_project_open(&mut h);
    let _ = m47_v1_open_map(&mut h, &map_key);
    w2_settle_thumbs(&mut h);
    let _ = h.render();
    assert_eq!(
        h.ui()[host].panel_state(palette_id),
        Some(bevel::DockPanelState::AutoHidden),
        "auto-hidden Palette state persists across restarts"
    );
    assert_eq!(h.ui()[host].is_panel_pinned(palette_id), Some(false));
    assert_eq!(
        map_entries(&mut h),
        expected,
        "tab order, active tab and grouping persist across restarts"
    );
    assert_eq!(h.ui()[host].layout().sizes.right, 330);
    assert_eq!(h.ui()[host].is_panel_active(entity_id), Some(true));
}

#[test]
fn fb5_maps_entity_list_and_problem_rows_reveal_offscreen_tiles_without_zoom_change() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping fb5 map reveal test: server test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping fb5 map reveal test: client test data is missing");
        return;
    };
    let temp = TempDir::new("fb5-map-reveal");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let imported = import_test_project_with_client(&server, &client_dir, &project_dir);
    let map_key = find_town_map(&imported).expect("a town map");
    let schema = imported.map_schema().expect("maps schema").clone();
    let rows = entity_list::collect_entities(
        &imported,
        &map_key,
        &imported.map_documents[&map_key],
        &schema,
    );
    let first_row = rows
        .iter()
        .find(|row| row.coord.is_some())
        .cloned()
        .expect("a positioned Entity List row");
    let second_row = rows
        .iter()
        .find(|row| row.coord.is_some() && row.key != first_row.key)
        .cloned()
        .expect("a second positioned Entity List row");
    let problem_row = validate::validate(&imported, &RefIndex::build(&imported))
        .into_iter()
        .find_map(|problem| match &problem.location {
            Location::Map {
                x: Some(x),
                y: Some(y),
                ..
            } => Some((problem.clone(), (*x, *y))),
            _ => None,
        })
        .expect("a map-located validation problem");
    let problem_key = match &problem_row.0.location {
        Location::Map { key, .. } => key.clone(),
        _ => unreachable!(),
    };
    let problem_tile = problem_row.1;

    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    wait_project_open(&mut h);
    let doc = m47_v1_open_map(&mut h, &map_key);
    let _ = h.render();
    let map_model = imported.map_documents.get(&map_key).expect("map");
    let width = map_model::map_width(map_model, &schema);
    let height = map_model::map_height(map_model, &schema);
    let first_tile = first_row.coord.expect("row coordinate");
    let far = if first_tile.0 <= width / 2 {
        (width, height)
    } else {
        (0, 0)
    };
    h.send(Msg::Map(MapMsg::SetZoom {
        doc: doc.clone(),
        zoom: 150,
    }));
    h.send(Msg::Map(MapMsg::CenterOn {
        doc: doc.clone(),
        tile: Some(far),
    }));
    h.render();
    assert!(
        !map_doc::tile_in_view(m47_v1_map_doc(&h, &doc).expect("map open"), first_tile),
        "the row target {first_tile:?} is off-screen at {far:?}"
    );
    let (entity_panel, entity_tree) = {
        let dock = h.app().entity_list_dock.as_ref().expect("Entity List dock");
        (dock.panel, dock.tree)
    };
    h.ui().activate_panel(entity_panel);
    let _ = h.render();
    let node = h.ui()[entity_tree]
        .find(&first_row.key)
        .expect("first entity row node");
    let point = tree_node_point(&mut h, entity_tree, node).expect("visible first row");
    h.click(point);
    let _ = h.render();
    {
        let state = m47_v1_map_doc(&h, &doc).expect("map open");
        assert_eq!(state.center, first_tile, "clicking a row centers the map");
        assert_eq!(state.zoom, 150, "centering keeps the current zoom");
        assert_eq!(state.highlight, Some(first_tile));
        assert_eq!(
            h.app()
                .entity_list_dock
                .as_ref()
                .and_then(|dock| dock.selected_key.as_deref()),
            Some(first_row.key.as_str()),
            "clicking a row keeps it selected in the Entity List"
        );
    }

    // An on-screen entity row is selected and highlighted without moving the
    // camera.
    let second_tile = second_row.coord.expect("second row coordinate");
    h.send(Msg::Map(MapMsg::CenterOn {
        doc: doc.clone(),
        tile: Some(second_tile),
    }));
    h.render();
    let camera_before = m47_v1_map_doc(&h, &doc).expect("map open").camera;
    let second_node = h.ui()[entity_tree]
        .find(&second_row.key)
        .expect("second entity row node");
    h.send(Msg::Map(MapMsg::EntityActivate {
        doc: doc.clone(),
        node: Some(second_node),
    }));
    h.render();
    {
        let state = m47_v1_map_doc(&h, &doc).expect("map open");
        assert_eq!(state.camera, camera_before, "an on-screen row does not pan");
        assert_eq!(state.highlight, Some(second_tile));
        assert_eq!(state.zoom, 150);
    }

    // Problems rows that point to a map tile reveal it the same way.
    let problem_doc = if problem_key == map_key {
        doc.clone()
    } else {
        m47_v1_open_map(&mut h, &problem_key)
    };
    let _ = h.render();
    let (problem_map_width, problem_map_height) = {
        let map = imported
            .map_documents
            .get(&problem_key)
            .expect("problem map");
        (
            map_model::map_width(map, &schema),
            map_model::map_height(map, &schema),
        )
    };
    let problem_far = if problem_tile.0 <= problem_map_width / 2 {
        (problem_map_width, problem_map_height)
    } else {
        (0, 0)
    };
    h.send(Msg::Map(MapMsg::SetZoom {
        doc: problem_doc.clone(),
        zoom: 125,
    }));
    h.send(Msg::Map(MapMsg::CenterOn {
        doc: problem_doc.clone(),
        tile: Some(problem_far),
    }));
    h.render();
    assert!(
        !map_doc::tile_in_view(
            m47_v1_map_doc(&h, &problem_doc).expect("problem map open"),
            problem_tile
        ),
        "the problem target {problem_tile:?} is off-screen at {problem_far:?}"
    );
    let row_index = h
        .app()
        .problem_state
        .view
        .iter()
        .position(|entry| entry.problem == problem_row.0)
        .expect("loaded problem row");
    h.send(Msg::Problems(ProblemsMsg::Activate(row_index)));
    h.render();
    {
        let state = m47_v1_map_doc(&h, &problem_doc).expect("problem map open");
        assert_eq!(
            state.center, problem_tile,
            "activating a map problem centers its tile"
        );
        assert_eq!(state.zoom, 125, "problem navigation keeps the current zoom");
        assert_eq!(state.highlight, Some(problem_tile));
    }
    // Already on-screen: selecting the problem again does not move the view.
    h.send(Msg::Map(MapMsg::CenterOn {
        doc: problem_doc.clone(),
        tile: Some(problem_tile),
    }));
    h.render();
    let problem_camera = m47_v1_map_doc(&h, &problem_doc)
        .expect("problem map open")
        .camera;
    h.send(Msg::Problems(ProblemsMsg::Activate(row_index)));
    h.render();
    {
        let state = m47_v1_map_doc(&h, &problem_doc).expect("problem map open");
        assert_eq!(
            state.camera, problem_camera,
            "an already visible map problem keeps the camera"
        );
        assert_eq!(state.highlight, Some(problem_tile));
        assert_eq!(state.zoom, 125);
    }
}

#[test]
fn w3_minimap_geometry_and_viewport_rectangle() {
    let geometry = crate::map_edit::minimap::geometry((280, 220), 80, 60)
        .expect("geometry for a map and canvas");
    assert!(geometry.x >= 0 && geometry.y >= 0);
    assert!(geometry.x + geometry.width <= 280);
    assert!(geometry.y + geometry.height <= 220);
    assert_eq!(geometry.cells_x, 81);
    assert_eq!(geometry.cells_y, 61);
    // The map is drawn as an isometric diamond (about 2:1 bounding box).
    let ratio = f64::from(geometry.width) / f64::from(geometry.height);
    assert!(
        (1.8..=2.2).contains(&ratio),
        "minimap diamond keeps the map's 2:1 iso proportions: {geometry:?}"
    );
    let last = (geometry.cells_x - 1, geometry.cells_y - 1);
    let top_left = geometry.tile_origin((0, 0));
    let left = geometry.tile_origin((0, last.1));
    let right = geometry.tile_origin((last.0, 0));
    let bottom_right = geometry.tile_origin(last);
    assert_eq!(top_left.1, geometry.y, "top tile starts at the top edge");
    assert_eq!(left.0, geometry.x, "left tile starts at the left edge");
    assert!(
        right.0 > top_left.0 && bottom_right.1 > left.1,
        "projection spreads tiles diagonally"
    );
    let units = (geometry.cells_x + geometry.cells_y) as f64;
    let dx = f64::from(geometry.width) / units;
    let dy = f64::from(geometry.height) / units;
    for tile in [(0, 0), (3, 4), last] {
        let (ox, oy) = geometry.tile_origin(tile);
        let center = Point::new(
            (f64::from(ox) + dx).round() as i32,
            (f64::from(oy) + dy).round() as i32,
        );
        assert_eq!(
            geometry.point_to_tile(center),
            tile,
            "diamond center round-trips to {tile:?}"
        );
    }
    let cell = geometry.tile_rect(3, 4, 3, 4);
    assert!(cell.width >= 1 && cell.height >= 1);
    assert!(cell.x >= geometry.x && cell.y >= geometry.y);
    assert!(cell.right() <= geometry.x + geometry.width);
    assert!(cell.bottom() <= geometry.y + geometry.height);
    assert!(
        crate::map_edit::minimap::geometry((16, 16), 80, 60).is_none(),
        "a canvas too small for any margin has no geometry"
    );
    assert!(crate::map_edit::minimap::geometry((280, 220), 0, 0).is_none());
}

#[test]
fn w3_minimap_toggle_viewport_click_centre_and_state_preservation() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping w3 minimap test: server data missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping w3 minimap test: client data missing");
        return;
    };
    let temp = TempDir::new("w3-minimap");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let schema = project.map_schema().expect("maps schema").clone();
    let map_key = project
        .map_documents
        .iter()
        .filter(|(_, map)| {
            let width = map_model::map_width(map, &schema);
            let height = map_model::map_height(map, &schema);
            (20..=90).contains(&width) && (20..=90).contains(&height)
        })
        .max_by_key(|(_, map)| {
            map_model::map_width(map, &schema) * map_model::map_height(map, &schema)
        })
        .map(|(key, _)| key.clone())
        .or_else(|| find_map_with_ground(&project))
        .or_else(|| project.map_documents.keys().next().cloned())
        .expect("a map");
    let map = project.map_documents.get(&map_key).expect("map");
    let width = map_model::map_width(map, &schema);
    let height = map_model::map_height(map, &schema);
    assert!(width >= 6 && height >= 6, "map is large enough to pan");
    let ground_key = schema.map.as_ref().expect("map schema").graphic_layers[0]
        .key
        .clone();
    let alternate_layer = schema
        .map
        .as_ref()
        .and_then(|map_schema| {
            map_schema
                .graphic_layers
                .get(1)
                .map(|layer| crate::map_edit::layers::LayerId::Graphic(layer.key.clone()))
        })
        .or_else(|| {
            schema.map.as_ref().and_then(|map_schema| {
                map_schema
                    .grid_layers
                    .first()
                    .map(|layer| crate::map_edit::layers::LayerId::Grid(layer.key.clone()))
            })
        })
        .unwrap_or_else(|| crate::map_edit::layers::LayerId::Graphic(ground_key.clone()));

    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
    wait_project_open(&mut h);
    let form = h.app().form;
    h.ui().set_form_size(form, 1024, 768);
    let _ = h.render();
    let doc = m47_v1_open_map(&mut h, &map_key);
    w2_settle_thumbs(&mut h);
    h.run_timers_after(Duration::from_millis(120));
    let _ = h.render();

    let host = h.app().dock;
    let minimap_id = crate::map_edit::minimap::MINIMAP_PANEL_ID;
    let (panel, canvas) = {
        let dock = h.app().minimap_dock.as_ref().expect("Minimap dock built");
        (dock.panel, dock.canvas)
    };
    let layout = h.ui()[host].layout();
    let minimap_panel = layout
        .panels
        .iter()
        .find(|panel| panel.id == minimap_id)
        .expect("Minimap is in the dock layout");
    let palette_panel = layout
        .panels
        .iter()
        .find(|panel| panel.id == crate::map_edit::palette::PALETTE_PANEL_ID)
        .expect("Palette is in the dock layout");
    assert_eq!(minimap_panel.side, bevel::DockSide::Right);
    assert_ne!(
        minimap_panel.group, palette_panel.group,
        "the Minimap sits in its own right-hand group so it stays visible beside the palette"
    );
    assert_eq!(
        h.ui()[host].panel_side(minimap_id),
        Some(bevel::DockSide::Right)
    );
    assert_eq!(h.ui()[host].is_panel_hidden(minimap_id), Some(false));
    let canvas_rect = h.widget_rect(canvas).expect("Minimap canvas visible");
    assert!(
        canvas_rect.width <= crate::map_edit::palette::PALETTE_WIDTH && canvas_rect.height >= 110,
        "Minimap is compact but readable at 1024x768: {canvas_rect:?}"
    );
    let accessible = h.accessible(canvas).expect("Minimap accessibility");
    assert_eq!(
        accessible.name,
        crate::map_edit::minimap::MINIMAP_ACCESSIBLE_NAME
    );
    assert_eq!(
        accessible.description.as_deref(),
        Some(crate::map_edit::minimap::MINIMAP_HINT),
        "Minimap has the click-or-drag hint"
    );
    assert_eq!(
        crate::map_edit::minimap::MINIMAP_HINT,
        "Click or drag to move the map view"
    );
    assert!(
        !h.ui().focus_widget_id(canvas.id()),
        "the minimap is not a Tab stop"
    );
    let toolbar = h.app().toolbar;
    assert!(h.ui()[toolbar].is_button_visible(crate::shell::toolbar::MINIMAP));
    assert!(h.ui()[toolbar].is_down(crate::shell::toolbar::MINIMAP));
    assert!(
        h.ui()[toolbar]
            .button_hint(crate::shell::toolbar::MINIMAP)
            .is_some_and(|hint| hint.contains("Minimap"))
    );
    assert!(m47_v1_map_doc(&h, &doc).expect("map").show_minimap);

    // The command registry powers both the View menu and the command palette.
    let spec = crate::shell::commands::spec_for(crate::shell::commands::CommandId::Minimap);
    assert_eq!(spec.palette_label(), "Minimap");
    assert!(matches!(
        spec.action.message(),
        Msg::View(ViewMsg::ToggleMapMinimap)
    ));
    assert!(
        crate::shell::commands::palette_specs(
            h.app().open.as_ref().map(|open| open.project.as_ref()),
            &[],
            &[],
            &crate::shell::commands::CommandAvailability {
                has_project: true,
                active_map: true,
                ..Default::default()
            },
        )
        .iter()
        .any(|spec| spec.palette_label() == "Minimap" && spec.enabled)
    );

    // Prepare map state: an undoable edit, zoom, centre, selection, tool and
    // active layer, then verify minimap navigation preserves all of them.
    let before_map = h
        .app()
        .open
        .as_ref()
        .expect("open project")
        .project
        .map_documents
        .get(&map_key)
        .cloned()
        .expect("map");
    let old_value = map_model::graphic_cell(&before_map, &ground_key, 1, 1);
    let new_value = if old_value == Some(5) { 6 } else { 5 };
    h.send(Msg::Command(CommandMsg::Apply {
        doc: doc.clone(),
        command: Command::SetMapGraphicTile {
            key: map_key.clone(),
            layer: ground_key.clone(),
            x: 1,
            y: 1,
            old: old_value,
            new: Some(new_value),
        },
        coalesce: false,
    }));
    let _ = h.render();
    h.send(Msg::Map(MapMsg::SetZoom {
        doc: doc.clone(),
        zoom: 150,
    }));
    h.send(Msg::Map(MapMsg::CenterOn {
        doc: doc.clone(),
        tile: Some((width / 2, height / 2)),
    }));
    let _ = h.render();
    h.send(Msg::Map(MapMsg::Edit {
        doc: doc.clone(),
        edit: crate::map_edit::MapEditMsg::SetActiveLayer(alternate_layer.clone()),
    }));
    h.send(Msg::View(ViewMsg::MapTool(
        crate::map_edit::tools::Tool::Select,
    )));
    let _ = h.render();
    let viewport = m47_v1_map_doc(&h, &doc).expect("map").viewport;
    let viewport_rect = h.widget_rect(viewport).expect("viewport");
    let (center_x, center_y) = (width / 2, height / 2);
    let first_tile = (center_x.saturating_sub(1), center_y);
    let second_tile = (center_x, center_y);
    let (sx1, sy1) = m47_v1_map_doc(&h, &doc)
        .expect("map")
        .tile_screen_point(first_tile);
    let (sx2, sy2) = m47_v1_map_doc(&h, &doc)
        .expect("map")
        .tile_screen_point(second_tile);
    h.pointer_move(Point::new(viewport_rect.x + sx1, viewport_rect.y + sy1));
    h.mouse_button(MouseButton::Left, true);
    h.pointer_move(Point::new(viewport_rect.x + sx2, viewport_rect.y + sy2));
    h.mouse_button(MouseButton::Left, false);
    let _ = h.render();
    h.send(Msg::Map(MapMsg::Edit {
        doc: doc.clone(),
        edit: crate::map_edit::MapEditMsg::SetTool(crate::map_edit::tools::Tool::Eraser),
    }));
    let _ = h.render();
    let doc_index_value = doc_index(&h, &doc);
    let (active_layer, tool, selection, zoom, undo_len, dirty) = {
        let map = m47_v1_map_doc(&h, &doc).expect("map");
        (
            map.edit.active_layer.clone(),
            map.edit.tool,
            map.edit.selection,
            map.zoom,
            h.app().documents[doc_index_value].undo.len(),
            h.app().documents[doc_index_value].dirty,
        )
    };
    assert!(selection.is_some(), "selection setup drag selected cells");
    assert_eq!(tool, crate::map_edit::tools::Tool::Eraser);
    assert_eq!(zoom, 150);
    assert!(undo_len >= 1);
    let edited_map = h
        .app()
        .open
        .as_ref()
        .expect("open project")
        .project
        .map_documents
        .get(&map_key)
        .cloned()
        .expect("map");

    // Viewport rectangle geometry: inside the fitted map with a smaller extent
    // at 150% zoom than at 100%, and centred around the view centre.
    let (minimap_size, canvas_rect, geometry) = {
        let dock = h.app().minimap_dock.as_ref().expect("Minimap dock");
        let canvas_rect = h.widget_rect(canvas).expect("Minimap canvas");
        (
            dock.size,
            canvas_rect,
            crate::map_edit::minimap::geometry(dock.size, width, height).expect("minimap geometry"),
        )
    };
    let view_rect = crate::map_edit::minimap::viewport_rect(
        minimap_size,
        width,
        height,
        m47_v1_map_doc(&h, &doc).expect("map"),
    )
    .expect("viewport rectangle");
    assert!(
        view_rect.x >= geometry.x
            && view_rect.y >= geometry.y
            && view_rect.x + view_rect.width <= geometry.x + geometry.width
            && view_rect.y + view_rect.height <= geometry.y + geometry.height,
        "viewport rectangle {view_rect:?} stays inside map geometry {geometry:?}"
    );
    let (vx0, vy0, vx1, vy1) = crate::map_edit::minimap::viewport_tile_rect(
        m47_v1_map_doc(&h, &doc).expect("map"),
        width,
        height,
    );
    assert!(
        vx0 <= m47_v1_map_doc(&h, &doc).unwrap().center.0
            && m47_v1_map_doc(&h, &doc).unwrap().center.0 <= vx1
            && vy0 <= m47_v1_map_doc(&h, &doc).unwrap().center.1
            && m47_v1_map_doc(&h, &doc).unwrap().center.1 <= vy1,
        "viewport tile rectangle ({vx0},{vy0})..=({vx1},{vy1}) contains the view center"
    );

    // Clicking another map tile on the minimap centres the view there, keeps
    // zoom and every editing state/undo entry, and moves the viewport rectangle.
    let target_tile = ((width / 4).max(1), (height / 4).max(1));
    assert_ne!(target_tile, m47_v1_map_doc(&h, &doc).unwrap().center);
    let cell = geometry.tile_rect(target_tile.0, target_tile.1, target_tile.0, target_tile.1);
    let local_click = Point::new(cell.x + cell.width / 2, cell.y + cell.height / 2);
    assert_eq!(
        geometry.point_to_tile(local_click),
        target_tile,
        "test click point resolves to the target tile"
    );
    let click = Point::new(canvas_rect.x + local_click.x, canvas_rect.y + local_click.y);
    h.click(click);
    h.run_timers_after(Duration::from_millis(120));
    let _ = h.render();
    {
        let map = m47_v1_map_doc(&h, &doc).expect("map");
        assert_eq!(
            map.center, target_tile,
            "minimap click centers the target tile"
        );
        assert_eq!(map.zoom, 150, "minimap click preserves zoom");
        assert_eq!(map.edit.tool, tool, "minimap click preserves the tool");
        assert_eq!(
            map.edit.active_layer, active_layer,
            "minimap click preserves the active layer"
        );
        assert_eq!(
            map.edit.selection, selection,
            "minimap click preserves the selection"
        );
        assert_eq!(
            h.app().documents[doc_index_value].undo.len(),
            undo_len,
            "minimap navigation is not an undo step"
        );
        assert_eq!(h.app().documents[doc_index_value].dirty, dirty);
        assert_eq!(
            h.app()
                .open
                .as_ref()
                .unwrap()
                .project
                .map_documents
                .get(&map_key),
            Some(&edited_map),
            "minimap navigation does not alter map data"
        );
    }
    let view_after = crate::map_edit::minimap::viewport_rect(
        minimap_size,
        width,
        height,
        m47_v1_map_doc(&h, &doc).expect("map"),
    )
    .expect("viewport rectangle");
    assert_ne!(
        view_after, view_rect,
        "the viewport rectangle follows minimap navigation"
    );
    let (sx_after, sy_after) = m47_v1_map_doc(&h, &doc)
        .expect("map")
        .tile_screen_point(target_tile);
    let _ = (sx_after, sy_after);

    // Dragging on the minimap also moves the view live.
    let drag_target = (
        (width * 3 / 4).min(width - 1),
        (height * 3 / 4).min(height - 1),
    );
    let drag_cell = geometry.tile_rect(drag_target.0, drag_target.1, drag_target.0, drag_target.1);
    let local_drag = Point::new(
        drag_cell.x + drag_cell.width / 2,
        drag_cell.y + drag_cell.height / 2,
    );
    assert_eq!(geometry.point_to_tile(local_drag), drag_target);
    let drag_point = Point::new(canvas_rect.x + local_drag.x, canvas_rect.y + local_drag.y);
    h.pointer_move(click);
    h.pointer_down();
    h.pointer_move(drag_point);
    h.pointer_up();
    let _ = h.render();
    assert_eq!(
        m47_v1_map_doc(&h, &doc).unwrap().center,
        drag_target,
        "dragging on the minimap centers the pointer tile"
    );

    // The View menu toggles the minimap off and the toolbar toggles it back on.
    h.press_key(InputKey::Char('v'), Modifiers::ALT);
    let _ = h.render();
    let items = h.menu_items();
    let minimap_item = items
        .iter()
        .position(|(caption, _)| caption.replace('&', "") == "Minimap")
        .unwrap_or_else(|| panic!("View menu lists Minimap: {items:?}"));
    assert!(items[minimap_item].1, "Minimap is enabled on a map");
    let _ = minimap_item;
    h.press_key(InputKey::Char('m'), Modifiers::NONE);
    let _ = h.render();
    assert!(
        !m47_v1_map_doc(&h, &doc).unwrap().show_minimap,
        "View > Minimap turns the minimap off"
    );
    assert_eq!(h.ui()[host].is_panel_hidden(minimap_id), Some(true));
    assert_eq!(h.widget_rect(canvas), None);
    assert!(!h.ui()[toolbar].is_down(crate::shell::toolbar::MINIMAP));
    assert!(!h.app().settings.map_view.show_minimap);
    m47_v1_close_menus(&mut h);

    click_toolbar_button(&mut h, crate::shell::toolbar::MINIMAP);
    h.run_timers_after(Duration::from_millis(120));
    let _ = h.render();
    assert!(m47_v1_map_doc(&h, &doc).unwrap().show_minimap);
    assert_eq!(h.ui()[host].is_panel_hidden(minimap_id), Some(false));
    assert!(h.widget_rect(canvas).is_some());
    assert!(h.ui()[toolbar].is_down(crate::shell::toolbar::MINIMAP));
    assert!(h.app().settings.map_view.show_minimap);

    // Switching to a non-map document hides it through the map-dock machinery
    // and returning to the map restores it.
    h.send(Msg::Document(DocumentMsg::Open(DocKey::Formulas)));
    let _ = h.render();
    assert_eq!(h.ui()[host].is_panel_hidden(minimap_id), Some(true));
    h.send(Msg::Document(DocumentMsg::Activate(doc.clone())));
    let _ = h.render();
    let _ = h.render();
    assert_eq!(h.ui()[host].is_panel_hidden(minimap_id), Some(false));
    assert!(h.widget_rect(canvas).is_some());

    // Screenshot at 1024x768 with the default map workspace.
    h.send(Msg::Map(MapMsg::CenterOn {
        doc: doc.clone(),
        tile: Some((width / 2, height / 2)),
    }));
    h.run_timers_after(Duration::from_millis(120));
    let _ = h.render();
    save_app_screenshot(&mut h, "w3-minimap-map-1024x768.png");

    // Reset Layout keeps the minimap in the right-hand map column.
    h.send(Msg::View(ViewMsg::ResetLayout));
    h.run_timers_after(Duration::from_millis(120));
    let _ = h.render();
    assert_eq!(
        h.ui()[host].panel_side(minimap_id),
        Some(bevel::DockSide::Right)
    );
    assert_eq!(h.ui()[host].is_panel_hidden(minimap_id), Some(false));
    let reset_layout = h.ui()[host].layout();
    assert_eq!(
        reset_layout
            .panels
            .iter()
            .find(|panel| panel.id == minimap_id)
            .map(|panel| panel.side),
        Some(bevel::DockSide::Right)
    );
    let _ = panel;
    drop(h);

    // 1920x1080: a fresh harness sized to the window, with the same project.
    set_startup_path_for_test(Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1920, 1080).expect("a GPU adapter");
    wait_project_open(&mut h);
    let form = h.app().form;
    h.ui().set_form_size(form, 1920, 1080);
    let _ = h.render();
    let doc = m47_v1_open_map(&mut h, &map_key);
    w2_settle_thumbs(&mut h);
    h.run_timers_after(Duration::from_millis(120));
    let _ = h.render();
    let host = h.app().dock;
    let canvas = h
        .app()
        .minimap_dock
        .as_ref()
        .expect("Minimap dock at 1920")
        .canvas;
    let big_canvas_rect = h.widget_rect(canvas).expect("Minimap canvas at 1920");
    let big_viewport_rect = h
        .widget_rect(m47_v1_map_doc(&h, &doc).expect("map").viewport)
        .expect("viewport at 1920");
    assert!(
        big_canvas_rect.width <= crate::map_edit::palette::PALETTE_WIDTH
            && big_viewport_rect.width >= 900
            && big_viewport_rect.height >= 600,
        "1920x1080 map workspace keeps a roomy viewport beside the minimap: {big_viewport_rect:?} / {big_canvas_rect:?}"
    );
    assert!(m47_v1_map_doc(&h, &doc).expect("map").show_minimap);
    assert_eq!(h.ui()[host].is_panel_hidden(minimap_id), Some(false));
    save_app_screenshot(&mut h, "w3-minimap-map-1920x1080.png");

    // Toggling off survives a document switch too.
    h.send(Msg::View(ViewMsg::ToggleMapMinimap));
    let _ = h.render();
    assert_eq!(h.ui()[host].is_panel_hidden(minimap_id), Some(true));
    h.send(Msg::Document(DocumentMsg::Open(DocKey::Formulas)));
    let _ = h.render();
    h.send(Msg::Document(DocumentMsg::Activate(doc.clone())));
    let _ = h.render();
    let _ = h.render();
    assert_eq!(
        h.ui()[host].is_panel_hidden(minimap_id),
        Some(true),
        "a minimap turned off stays off after visiting a non-map document"
    );
}

#[test]
fn w3_docs_split_keeps_map_docks_with_a_side_by_side_map_and_record() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping w3_docs_split_keeps_map_docks: server data missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping w3_docs_split_keeps_map_docks: client data missing");
        return;
    };
    let temp = TempDir::new("w3-docs-split-map-docks");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let map_key = find_town_map(&project)
        .or_else(|| find_map_with_ground(&project))
        .expect("a town map");
    let item_key = m47_v1_sorted_keys(&project, "items")
        .into_iter()
        .next()
        .expect("an item");
    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1280, 800).expect("a GPU adapter");
    wait_project_open(&mut h);
    let map_doc = m47_v1_open_map(&mut h, &map_key);
    w2_settle_thumbs(&mut h);
    let _ = h.render();
    let item_doc = m47_v1_open_record(&mut h, "items", &item_key);
    w2_settle_thumbs(&mut h);
    let dock = h.app().dock;
    let palette_id = crate::map_edit::palette::PALETTE_PANEL_ID;
    let palette_panel = h.app().palette_dock.as_ref().expect("palette dock").panel;
    assert_eq!(
        h.ui()[dock].is_panel_hidden(palette_id),
        Some(true),
        "map docks hide while the record is active"
    );

    // Split with the record active: the record moves right and the map stays left.
    h.send(Msg::Menu(MenuMsg::SplitEditor));
    let _ = h.render();
    assert!(h.ui()[dock].is_document_area_split());
    assert_eq!(h.ui()[dock].document_group_of(&map_doc.panel_id()), Some(0));
    assert_eq!(
        h.ui()[dock].document_group_of(&item_doc.panel_id()),
        Some(1)
    );

    // Activating the map shows its docks again without losing the split.
    h.send(Msg::Document(DocumentMsg::Activate(map_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    assert!(h.ui()[dock].is_document_area_split());
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(map_doc.panel_id().as_str())
    );
    assert_ne!(
        h.ui()[dock].is_panel_hidden(palette_id),
        Some(true),
        "the Palette / Properties dock is visible with the active map"
    );
    let viewport = m47_v1_map_doc(&h, &map_doc).expect("map doc").viewport;
    let viewport_rect = h.widget_rect(viewport).expect("map viewport visible");
    let host_origin = h.widget_rect(dock).expect("dock host").origin();
    let left_group = h.ui()[dock].document_group_rect(0).expect("left group");
    let left_group = bevel::Rect::new(
        left_group.x + host_origin.x,
        left_group.y + host_origin.y,
        left_group.width,
        left_group.height,
    );
    let item_panel = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == item_doc)
        .expect("item doc")
        .panel;
    let item_rect = h.widget_rect(item_panel).expect("right record visible");
    let palette_rect = h.widget_rect(palette_panel).expect("palette dock visible");
    assert!(
        viewport_rect.x >= left_group.x && viewport_rect.right() <= left_group.right(),
        "the map viewport fills its left group: {viewport_rect:?} in {left_group:?}"
    );
    assert!(viewport_rect.width >= 120 && viewport_rect.height >= 120);
    assert!(
        viewport_rect.right() < item_rect.x,
        "the map and record groups stay side by side"
    );
    assert!(
        item_rect.right() <= palette_rect.x + 2,
        "the right-hand map docks do not overlap the split document area: {item_rect:?} vs {palette_rect:?}"
    );

    // Selecting the record again hides the map docks and keeps the split.
    h.send(Msg::Document(DocumentMsg::Activate(item_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    assert!(h.ui()[dock].is_document_area_split());
    assert_eq!(h.ui()[dock].is_panel_hidden(palette_id), Some(true));
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(item_doc.panel_id().as_str())
    );
    assert_eq!(h.ui()[dock].document_group_of(&map_doc.panel_id()), Some(0));
    assert_eq!(
        h.ui()[dock].document_group_of(&item_doc.panel_id()),
        Some(1)
    );
}

// ---------------------------------------------------------------------------
// r2-mapbuild: Entity List empty/open and Leads Here
// ---------------------------------------------------------------------------

fn r2_mb_entity_list_map(
    schema: &Schema,
    name: &str,
    npc_key: Option<&Key>,
    warp_to: Option<(&Key, (i32, i32))>,
    item_key: Option<&Key>,
) -> map_model::MapDocument {
    let mut map = map_model::MapDocument::empty(schema);
    map_model::set_map_name(&mut map, schema, name);
    map_model::set_map_size(&mut map, schema, 6, 6);
    if let Some(npc_key) = npc_key {
        let npc_layer = entity_layer_by_role(schema, "npc_spawn").unwrap();
        let mut record = map_model::entity_record(schema, &npc_layer.key, &[]);
        map_model::set_entity_coord(npc_layer, &mut record, 2, 2);
        crate::map_edit::set_record_value_path(
            &mut record,
            &npc_layer.fields,
            "npc",
            Value::Ref(RefValue::Key(npc_key.clone())),
        );
        map.entity_layers
            .entry(npc_layer.key.clone())
            .or_default()
            .push(record);
    }
    if let Some((dest_key, (dx, dy))) = warp_to {
        let warp_layer = entity_layer_by_role(schema, "warp").unwrap();
        let mut record = map_model::entity_record(schema, &warp_layer.key, &[]);
        map_model::set_entity_coord(warp_layer, &mut record, 1, 1);
        crate::map_edit::set_record_value_path(
            &mut record,
            &warp_layer.fields,
            "to.map",
            Value::Ref(RefValue::Key(dest_key.clone())),
        );
        crate::map_edit::set_record_value_path(
            &mut record,
            &warp_layer.fields,
            "to.x",
            Value::Int(i64::from(dx)),
        );
        crate::map_edit::set_record_value_path(
            &mut record,
            &warp_layer.fields,
            "to.y",
            Value::Int(i64::from(dy)),
        );
        map.entity_layers
            .entry(warp_layer.key.clone())
            .or_default()
            .push(record);
    }
    if let Some(item_key) = item_key {
        let item_layer = entity_layer_by_role(schema, "item_spawn").unwrap();
        let mut record = map_model::entity_record(schema, &item_layer.key, &[]);
        map_model::set_entity_coord(item_layer, &mut record, 3, 3);
        crate::map_edit::set_record_value_path(
            &mut record,
            &item_layer.fields,
            "item",
            Value::Ref(RefValue::Key(item_key.clone())),
        );
        map.entity_layers
            .entry(item_layer.key.clone())
            .or_default()
            .push(record);
    }
    map
}

#[test]
fn r2_mb_entity_list_empty_filter_open_and_leads_here() {
    let temp = TempDir::new("r2-mb-docks");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("config dir");
    let mut project = Project::from_preset("0.3.x", "R2 Mapbuild Docks").expect("preset");
    let schema = project.map_schema().expect("maps schema").clone();

    // A minimal NPC and a teleport item that leads to the destination map.
    let npc_key = Key::new("guide").unwrap();
    let npc_schema = project.schema("npcs").unwrap().clone();
    let mut npc = eostudio_core::project::blank_record(&npc_schema);
    npc.insert("name".into(), Value::Str("Guide".into()));
    project.insert_record("npcs", npc_key.clone(), npc);

    let dest_key = Key::new("dest_map").unwrap();
    let source_key = Key::new("source_map").unwrap();
    let empty_key = Key::new("empty_map").unwrap();

    let item_key = Key::new("warp_scroll").unwrap();
    let item_schema = project.schema("items").unwrap().clone();
    let mut item = eostudio_core::project::blank_record(&item_schema);
    item.insert("name".into(), Value::Str("Warp Scroll".into()));
    item.insert("type".into(), Value::Enum("Teleport".into()));
    item.insert("spec1".into(), Value::Int(0));
    item.insert("spec2".into(), Value::Int(3));
    item.insert("spec3".into(), Value::Int(4));
    project.insert_record("items", item_key.clone(), item);

    let inn_key = Key::new("test_inn").unwrap();
    let inn_schema = project.schema("inns").unwrap().clone();
    let mut inn = eostudio_core::project::blank_record(&inn_schema);
    inn.insert("name".into(), Value::Str("Test Inn".into()));
    inn.insert(
        "spawn_map".into(),
        Value::Ref(RefValue::Key(dest_key.clone())),
    );
    inn.insert("spawn_x".into(), Value::Int(1));
    inn.insert("spawn_y".into(), Value::Int(2));
    inn.insert(
        "sleep_map".into(),
        Value::Ref(RefValue::Key(dest_key.clone())),
    );
    inn.insert("sleep_x".into(), Value::Int(3));
    inn.insert("sleep_y".into(), Value::Int(4));
    project.insert_record("inns", inn_key.clone(), inn);

    let dest_map = r2_mb_entity_list_map(&schema, "Dest Map", None, None, None);
    let source_map = r2_mb_entity_list_map(
        &schema,
        "Source Map",
        Some(&npc_key),
        Some((&dest_key, (2, 2))),
        Some(&item_key),
    );
    let empty_map = r2_mb_entity_list_map(&schema, "Empty Map", None, None, None);
    project.insert_map_document(dest_key.clone(), dest_map);
    project.insert_map_document(source_key.clone(), source_map);
    project.insert_map_document(empty_key.clone(), empty_map);

    let quest_key = Key::new("visit_dest").unwrap();
    project.insert_quest(
        quest_key.clone(),
        eostudio_core::project::QuestSource {
            dialect: eostudio_core::project::QuestDialect::Original,
            text: "questname \"Visit Dest\"\nstate Begin\n{\n\trule EnterMap( @map:dest_map ) goto End\n}\nstate Extra\n{\n\trule EnterMap( @map:dest_map ) goto End\n}\nstate End\n{\n}\n"
                .to_owned(),
        },
    );
    let root = project_dir.to_string_lossy().into_owned();
    project.save(&NativeFs, &root).expect("save project");

    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    wait_project_open(&mut h);

    let source_doc = m47_v1_open_map(&mut h, &source_key);
    let _ = h.render();
    let (tree, filter, empty_label, panel) = {
        let dock = h.app().entity_list_dock.as_ref().expect("Entity List dock");
        (dock.tree, dock.filter, dock.empty, dock.panel)
    };
    assert_eq!(
        h.ui()[empty_label].caption(),
        "",
        "populated map has no empty message"
    );
    // Ctrl+A in the Entity List filter selects its text, not the whole map.
    h.ui().activate_panel(panel);
    let _ = h.render();
    h.ui()[filter].set_text("Guide");
    let _ = h.render();
    h.focus_widget(filter);
    let _ = h.render();
    h.press_key(BevelKey::Char('a'), command_modifiers());
    let _ = h.render();
    h.type_text("x");
    let _ = h.render();
    assert_eq!(
        h.ui()[filter].text(),
        "x",
        "Ctrl+A selected the filter text before typing"
    );
    assert_ne!(
        m47_v1_map_doc(&h, &source_doc)
            .expect("source map")
            .edit
            .selection,
        Some(crate::map_edit::select::Selection {
            x0: 0,
            y0: 0,
            x1: 5,
            y1: 5
        }),
        "Ctrl+A in the filter did not select the whole map"
    );
    h.send(Msg::Map(MapMsg::EntityFilter {
        doc: source_doc.clone(),
        text: String::new(),
    }));
    let _ = h.render();
    // Clicking an Entity List row loads the brush stamp without editing in
    // place; a painting tool stays active.
    h.send(Msg::Map(MapMsg::Edit {
        doc: source_doc.clone(),
        edit: crate::map_edit::MapEditMsg::SetTool(crate::map_edit::tools::Tool::Brush),
    }));
    let _ = h.render();
    let warp_row = entity_list::collect_entities(
        &h.app().open.as_ref().unwrap().project,
        &source_key,
        &h.app().open.as_ref().unwrap().project.map_documents[&source_key],
        &schema,
    )
    .into_iter()
    .find(|row| row.layer_label == "Warps")
    .expect("warp row");
    h.ui().activate_panel(panel);
    let _ = h.render();
    let warp_node = h.ui()[tree].find(&warp_row.key).expect("warp node");
    let warp_point = tree_node_point(&mut h, tree, warp_node).expect("warp row point");
    h.click(warp_point);
    let _ = h.render();
    {
        let state = m47_v1_map_doc(&h, &source_doc).expect("source map open");
        assert!(
            state.edit.editing.is_none(),
            "row click loads the brush instead of editing in place"
        );
        assert_eq!(
            state.edit.tool,
            crate::map_edit::tools::Tool::Brush,
            "a painting tool stays Brush"
        );
        assert_eq!(
            state.edit.active_layer,
            crate::map_edit::layers::LayerId::Entity(warp_row.layer_key.clone())
        );
        let stamp = state
            .edit
            .stamp(&warp_row.layer_key)
            .expect("warp brush stamp");
        assert_eq!(stamp.records.len(), 1);
        assert_eq!(
            stamp.records[0],
            project.map_documents[&source_key].entity_layers[&warp_row.layer_key]
                [warp_row.first_index]
        );
    }
    let editing_title = {
        let palette = h.app().palette_dock.as_ref().expect("palette");
        palette
            .help_title
            .map(|label| h.ui()[label].caption().to_owned())
            .unwrap_or_default()
    };
    assert_eq!(editing_title, "Brush: new warp");

    // Enter/double-click opens an NPC, an item or the destination map.
    let open_node = |h: &mut Harness<App>, key: &str| {
        let node = h.ui()[tree].find(key).expect("row node");
        h.send(Msg::Map(MapMsg::EntityOpen {
            doc: source_doc.clone(),
            node,
        }));
        let _ = h.render();
        let _ = h.render();
    };
    open_node(&mut h, &warp_row.key);
    assert!(
        h.app()
            .open
            .as_ref()
            .is_some_and(|open| open.project.map_documents.contains_key(&dest_key)),
        "destination map exists"
    );
    let dest_doc = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == DocKey::Map(dest_key.clone()))
        .expect("Entity List opens the warp destination map");
    assert_eq!(
        dest_doc.map.as_ref().expect("dest map view").center,
        (2, 2),
        "destination map opens centered on the warp destination tile"
    );
    // Filtering out every row says so (back on the source map's Entity List).
    h.send(Msg::Document(DocumentMsg::Activate(source_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    h.send(Msg::Map(MapMsg::EntityFilter {
        doc: source_doc.clone(),
        text: "nothing-matches".into(),
    }));
    let _ = h.render();
    h.ui().activate_panel(panel);
    let _ = h.render();
    assert!(
        h.ui()[empty_label].is_visible(),
        "filtered-out Entity List shows its empty message"
    );
    assert!(
        h.ui()[empty_label].caption().contains("No entities match"),
        "filtered-out message explains the filter: {:?}",
        h.ui()[empty_label].caption()
    );
    h.send(Msg::Map(MapMsg::EntityFilter {
        doc: source_doc.clone(),
        text: String::new(),
    }));
    let _ = h.render();
    let rows = entity_list::collect_entities(
        &h.app().open.as_ref().unwrap().project,
        &source_key,
        &h.app().open.as_ref().unwrap().project.map_documents[&source_key],
        &schema,
    );
    let npc_row = rows
        .iter()
        .find(|row| row.layer_label == "NPC Spawns")
        .unwrap();
    let item_row = rows
        .iter()
        .find(|row| row.layer_label == "Item Spawns")
        .unwrap();
    open_node(&mut h, &npc_row.key);
    assert!(
        h.app().documents.iter().any(|document| {
            document.key
                == DocKey::Record {
                    table: "npcs".into(),
                    key: npc_key.clone(),
                }
        }),
        "Entity List opens the NPC record"
    );
    // Return to the source map for the item row.
    h.send(Msg::Document(DocumentMsg::Activate(source_doc.clone())));
    let _ = h.render();
    let item_node = h.ui()[tree].find(&item_row.key).expect("item row node");
    h.send(Msg::Map(MapMsg::EntityOpen {
        doc: source_doc.clone(),
        node: item_node,
    }));
    let _ = h.render();
    let _ = h.render();
    assert!(
        h.app().documents.iter().any(|document| {
            document.key
                == DocKey::Record {
                    table: "items".into(),
                    key: item_key.clone(),
                }
        }),
        "Entity List opens the item record"
    );

    // Empty map Entity List says it has no entities.
    let empty_doc = m47_v1_open_map(&mut h, &empty_key);
    let _ = h.render();
    let _ = h.render();
    let dock = h.app().entity_list_dock.as_ref().expect("dock");
    let empty_label = dock.empty;
    assert!(
        h.ui()[empty_label].is_visible(),
        "an empty map's Entity List shows its message"
    );
    assert_eq!(h.ui()[empty_label].caption(), "This map has no entities");
    let _ = empty_doc;

    // Leads Here: the warp, the quest and the teleport item lead to dest_map.
    let dest_doc = m47_v1_open_map(&mut h, &dest_key);
    let _ = h.render();
    let _ = h.render();
    let (props_panel, leads_list, leads) = {
        let props = h.app().properties_dock.as_ref().expect("properties dock");
        (props.panel, props.leads_list, props.leads.clone())
    };
    let warp_lead = leads
        .iter()
        .position(|lead| lead.kind == "Warp" && lead.name == "Source Map")
        .expect("warp lead");
    assert_eq!(leads[warp_lead].tile, Some((1, 1)));
    let quest_leads: Vec<&crate::map_edit::properties::LeadEntry> =
        leads.iter().filter(|lead| lead.kind == "Quest").collect();
    assert_eq!(quest_leads.len(), 1, "a quest is listed once");
    let quest_lead = leads
        .iter()
        .position(|lead| lead.kind == "Quest")
        .expect("quest lead");
    assert!(leads[quest_lead].name.contains("Visit Dest"));
    assert!(
        leads[quest_lead].name.contains("Begin") || leads[quest_lead].name.contains("Extra"),
        "the quest lead names its state: {}",
        leads[quest_lead].name
    );
    let inn_spawn = leads
        .iter()
        .position(|lead| {
            lead.kind == "Inns" && lead.name == "Test Inn" && lead.tile == Some((1, 2))
        })
        .expect("inn spawn coordinate is a lead");
    assert!(
        leads.iter().any(|lead| lead.kind == "Inns"
            && lead.name == "Test Inn"
            && lead.tile == Some((3, 4))),
        "the inn's sleep coordinate is listed under the table's own label"
    );
    let inn_row = leads
        .iter()
        .position(|lead| {
            lead.kind == "Inns"
                && lead.target
                    == crate::map_edit::properties::LeadTarget::Record {
                        table: "inns".to_owned(),
                        key: inn_key.clone(),
                    }
        })
        .expect("inn lead record target");
    assert_eq!(h.ui()[leads_list].len(), leads.len());
    let inn_text = h.ui()[leads_list].item(inn_spawn).text(0).to_owned();
    assert!(
        inn_text.contains("Inns: Test Inn"),
        "inn row shows its table label: {inn_text:?}"
    );
    // Row 0's Name and Tile columns show the name and tile.
    let warp_first = leads.iter().position(|lead| lead.kind == "Warp").unwrap();
    let text = h.ui()[leads_list].item(warp_first).text(0).to_owned();
    assert!(
        text.contains("Source Map"),
        "lead row names the source: {text}"
    );
    // Clicking a lead row goes there: warp -> source map centred on its tile.
    h.ui().activate_panel(props_panel);
    let _ = h.render();
    h.send(Msg::Map(MapMsg::LeadActivate {
        doc: dest_doc.clone(),
        row: warp_lead,
    }));
    let _ = h.render();
    let _ = h.render();
    let source_view = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == DocKey::Map(source_key.clone()))
        .and_then(|document| document.map.as_ref())
        .expect("source map opened by lead");
    assert_eq!(
        source_view.center,
        (1, 1),
        "lead click centers the warp tile"
    );
    // Clicking an inn lead opens the inn record.
    h.send(Msg::Document(DocumentMsg::Activate(dest_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    h.send(Msg::Map(MapMsg::LeadActivate {
        doc: dest_doc.clone(),
        row: inn_row,
    }));
    let _ = h.render();
    let _ = h.render();
    assert!(
        h.app().documents.iter().any(|document| {
            document.key
                == DocKey::Record {
                    table: "inns".to_owned(),
                    key: inn_key.clone(),
                }
        }),
        "clicking an inn lead opens the inn record"
    );
    let _ = filter;
    let _ = item_key;
}

#[test]
fn r2_mb_leads_here_lists_and_opens_teleport_item() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping r2 leads item test: test data missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping r2 leads item test: client test data missing");
        return;
    };
    let temp = TempDir::new("r2-mb-leads-item");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let items = project.tables.get("items").expect("items table");
    let map_key_of = |record: &Record| -> Option<Key> {
        match record.get("spec1")? {
            Value::Ref(RefValue::Key(key)) if project.map_documents.contains_key(key) => {
                Some(key.clone())
            }
            Value::Int(id) if *id > 0 => u32::try_from(*id)
                .ok()
                .and_then(|id| project.lock.table("maps").and_then(|lock| lock.key_of(id)))
                .filter(|key| project.map_documents.contains_key(key.as_str()))
                .cloned(),
            Value::Ref(RefValue::Dangling(id)) => project
                .lock
                .table("maps")
                .and_then(|lock| lock.key_of(*id))
                .filter(|key| project.map_documents.contains_key(key.as_str()))
                .cloned(),
            _ => None,
        }
    };
    let (item_key, dest_key, old_name) = m47_v1_sorted_keys(&project, "items")
        .into_iter()
        .find_map(|key| {
            let record = items.get(&key)?;
            if !matches!(record.get("type"), Some(Value::Enum(kind)) if kind == "Teleport") {
                return None;
            }
            let dest = map_key_of(record)?;
            let name = match record.get("name")? {
                Value::Str(name) => name.clone(),
                _ => return None,
            };
            Some((key, dest, name))
        })
        .expect("a teleport scroll with a destination map");
    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    wait_project_open(&mut h);
    let dest_doc = m47_v1_open_map(&mut h, &dest_key);
    let _ = h.render();
    let _ = h.render();
    let (props_panel, leads_list, leads) = {
        let props = h.app().properties_dock.as_ref().expect("properties dock");
        (props.panel, props.leads_list, props.leads.clone())
    };
    let item_row = leads
        .iter()
        .position(|lead| {
            lead.kind == "Items"
                && lead.target
                    == crate::map_edit::properties::LeadTarget::Record {
                        table: "items".to_owned(),
                        key: item_key.clone(),
                    }
        })
        .expect("Leads Here lists the teleport item");
    assert!(
        leads[item_row].name.contains(&old_name),
        "item lead uses its display name: {:?}",
        leads[item_row]
    );
    h.ui().activate_panel(props_panel);
    let _ = h.render();
    let row_text = h.ui()[leads_list].item(item_row).text(0).to_owned();
    assert!(
        row_text.contains(&old_name),
        "Leads Here row names the item: {row_text:?}"
    );
    let tile_text = h.ui()[leads_list].item(item_row).text(1).to_owned();
    assert!(
        tile_text.starts_with('(') && tile_text.ends_with(')'),
        "Leads Here row shows the item's tile: {tile_text:?}"
    );

    // A project revision refreshes the cached Leads Here list.
    let renamed = "Renamed Warp Scroll";
    let command = Command::SetValue {
        target: RecordRef::new("items", item_key.clone()),
        path: eostudio_core::edit::FieldPath::new("name"),
        old: Value::Str(old_name),
        new: Value::Str(renamed.to_owned()),
    };
    h.send(Msg::Command(CommandMsg::Apply {
        doc: dest_doc.clone(),
        command,
        coalesce: false,
    }));
    let _ = h.render();
    let _ = h.render();
    let (panel, leads_list, leads) = {
        let props = h.app().properties_dock.as_ref().expect("properties dock");
        (props.panel, props.leads_list, props.leads.clone())
    };
    let item_row = leads
        .iter()
        .position(|lead| lead.kind == "Items" && lead.name == renamed)
        .expect("Leads Here refreshes after the item is renamed");
    let _ = (panel, leads_list);

    // Clicking the item lead opens its record editor.
    h.send(Msg::Map(MapMsg::LeadActivate {
        doc: dest_doc.clone(),
        row: item_row,
    }));
    let _ = h.render();
    let _ = h.render();
    assert!(
        h.app().documents.iter().any(|document| {
            document.key
                == DocKey::Record {
                    table: "items".to_owned(),
                    key: item_key.clone(),
                }
        }),
        "clicking the item lead opens the item record"
    );
}

#[test]
fn r2_mappaint_minimap_average_fill_colors_diamond_and_frame_follows_pan() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r2-mappaint-minimap") else {
        eprintln!("skipping r2 minimap color test: test data missing");
        return;
    };
    let schema = project.map_schema().expect("maps schema").clone();
    let map_key = find_town_map(&project)
        .or_else(|| find_map_with_ground(&project))
        .or_else(|| project.map_documents.keys().next().cloned())
        .expect("a map");
    let map = project.map_documents.get(&map_key).expect("map").clone();
    let ground = schema
        .map
        .as_ref()
        .and_then(|map| map.graphic_layers.first())
        .cloned()
        .expect("ground layer");
    let fill_field = ground.fill_field.clone().expect("ground layer fill field");
    let source = h.app().bitmaps.as_ref().expect("bitmap source").clone();
    let graphics = crate::map_edit::palette::graphic_palette_graphics(&project, &ground);
    let average = |graphic: i32| -> Option<[u8; 3]> {
        let resource = u32::try_from(graphic + ground.resource_offset).ok()?;
        crate::map_edit::minimap::average_bitmap_color(&source, &ground.gfx, resource)
    };
    let fill_graphic = graphics
        .iter()
        .copied()
        .find(|graphic| average(*graphic).is_some())
        .expect("a decodable ground graphic");
    let other_graphic = graphics
        .iter()
        .copied()
        .find(|graphic| *graphic != fill_graphic && average(*graphic).is_some())
        .expect("a second decodable ground graphic");
    let mut test_map = map.clone();
    test_map
        .header
        .insert(fill_field, Value::Int(i64::from(fill_graphic)));
    let width = map_width(&test_map, &schema);
    let height = map_height(&test_map, &schema);
    let tile = (0..=width)
        .flat_map(|x| (0..=height).map(move |y| (x, y)))
        .find(|&(x, y)| map_model::graphic_cell(&test_map, &ground.key, x, y).is_none())
        .unwrap_or((2, 2));
    let expected_fill = average(fill_graphic).expect("fill average");
    let mut colors = std::collections::HashMap::new();
    assert_eq!(
        crate::map_edit::minimap::tile_color(&test_map, &schema, tile, &source, &mut colors),
        Some(bevel::Color::new(
            expected_fill[0],
            expected_fill[1],
            expected_fill[2],
            255
        )),
        "a fill-tile ground cell uses the average color of the fill bitmap"
    );
    map_model::set_graphic_cell(
        &mut test_map,
        &ground.key,
        tile.0,
        tile.1,
        Some(other_graphic),
    );
    let expected_other = average(other_graphic).expect("other average");
    assert_eq!(
        crate::map_edit::minimap::tile_color(&test_map, &schema, tile, &source, &mut colors),
        Some(bevel::Color::new(
            expected_other[0],
            expected_other[1],
            expected_other[2],
            255
        )),
        "an explicit ground cell uses its own tile average"
    );
    map_model::set_graphic_cell(&mut test_map, &ground.key, tile.0, tile.1, Some(0));
    assert_eq!(
        crate::map_edit::minimap::tile_color(&test_map, &schema, tile, &source, &mut colors),
        None,
        "an explicit blank ground tile stays empty on the minimap"
    );

    // The view frame follows panning immediately, without waiting for the dock timer.
    let doc = m47_v1_open_map(&mut h, &map_key);
    w2_settle_thumbs(&mut h);
    h.run_timers_after(Duration::from_millis(120));
    let _ = h.render();
    let viewport = m47_v1_map_doc(&h, &doc).expect("map").viewport;
    let rect = h.widget_rect(viewport).expect("viewport visible");
    let start = Point::new(rect.x + rect.width / 2, rect.y + rect.height / 2);
    let (before_signature, before_frame, before_draws) = {
        let dock = h.app().minimap_dock.as_ref().expect("Minimap dock");
        let signature = dock
            .last_signature
            .as_ref()
            .map(|signature| signature.camera);
        let frame = crate::map_edit::minimap::viewport_rect(
            dock.size,
            width,
            height,
            m47_v1_map_doc(&h, &doc).expect("map"),
        )
        .expect("frame");
        (signature, frame, dock.draw_count)
    };
    h.pointer_move(start);
    h.mouse_button(MouseButton::Right, true);
    let _ = h.render();
    h.pointer_move(Point::new(start.x + 60, start.y + 30));
    let _ = h.render();
    let dock = h.app().minimap_dock.as_ref().expect("Minimap dock");
    let after_signature = dock
        .last_signature
        .as_ref()
        .map(|signature| signature.camera);
    assert_ne!(
        after_signature, before_signature,
        "the minimap camera signature follows a live pan without waiting for a timer"
    );
    assert!(
        dock.draw_count > before_draws,
        "the minimap redraws its frame while panning"
    );
    let after_frame = crate::map_edit::minimap::viewport_rect(
        dock.size,
        width,
        height,
        m47_v1_map_doc(&h, &doc).expect("map"),
    )
    .expect("frame");
    assert_ne!(
        after_frame, before_frame,
        "the minimap view frame moves with the panned map view"
    );
    h.mouse_button(MouseButton::Right, false);
    let _ = h.render();
}

#[test]
fn r2_mappaint_minimap_is_filled_at_1920_and_cold_draw_is_nonblocking() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping r2 minimap 1920 test: server data missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping r2 minimap 1920 test: client data missing");
        return;
    };
    let temp = TempDir::new("r2-mappaint-minimap-1920");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config dir");
    let project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let map_key = find_map_with_ground(&project)
        .or_else(|| find_town_map(&project))
        .expect("a map");
    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1920, 1080).expect("a GPU adapter");
    let form = h.app().form;
    h.ui().set_form_size(form, 1920, 1080);
    wait_project_open(&mut h);
    let doc = m47_v1_open_map(&mut h, &map_key);
    w2_settle_thumbs(&mut h);
    let _ = h.render();
    let source = h.app().bitmaps.as_ref().expect("bitmap source").clone();
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let pending = h
            .app()
            .minimap_dock
            .as_ref()
            .is_some_and(|dock| dock.pending_colors);
        if !pending {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "minimap colors did not finish decoding"
        );
        source.wait_idle();
        h.run_timers_after(crate::map_edit::minimap::COLOR_RETRY_INTERVAL);
        let _ = h.render();
    }
    assert!(
        !h.app()
            .minimap_dock
            .as_ref()
            .expect("minimap dock")
            .pending_colors,
        "minimap colors are complete"
    );
    let canvas = h.app().minimap_dock.as_ref().expect("minimap dock").canvas;
    let rect = h.widget_rect(canvas).expect("minimap canvas visible");
    let image = h.render();
    let mut colored = 0usize;
    for y in rect.y.max(0)..rect.bottom().min(image.height as i32) {
        for x in rect.x.max(0)..rect.right().min(image.width as i32) {
            let pixel = image.pixel(x as u32, y as u32);
            let rgb = [pixel[0], pixel[1], pixel[2]];
            if rgb != [0x18, 0x1c, 0x20] && rgb != [0xff, 0xff, 0xff] && rgb != [0x20, 0xa0, 0xff] {
                colored += 1;
            }
        }
    }
    assert!(
        colored > 300,
        "the 1920x1080 minimap draws the map's tile colors, not a blank image: {colored} colored pixels"
    );
    save_app_screenshot(&mut h, "r2-mappaint-minimap-1920x1080.png");

    // A cold base-image build must not synchronously decode ground bitmaps.
    let project = h.app().open.as_ref().expect("open").project.clone();
    let schema = project.map_schema().expect("maps schema").clone();
    let map = project.map_documents.get(&map_key).expect("map");
    let root = h
        .app()
        .open
        .as_ref()
        .expect("open")
        .path
        .to_string_lossy()
        .into_owned();
    let cold = crate::bitmap_source::AppBitmapSource::new(std::sync::Arc::new(NativeFs), root);
    let (ms, pending) =
        crate::map_edit::minimap::timed_base_image_build(map, &schema, (276, 224), &cold);
    eprintln!("cold minimap build on {map_key}: {ms:.3} ms, pending={pending}");
    assert!(
        pending,
        "a cold first minimap draw leaves missing bitmaps for background decoding"
    );
    cold.wait_idle();
    let _ = doc;
    drop(h);
}

#[test]
fn r2_mappaint_minimap_pixel_sampling_fills_both_sizes_and_maps() {
    let Some((h, _temp, _hooks, project)) = g1_import_project("r2-mappaint-minimap-pixels") else {
        eprintln!("skipping r2 minimap pixel coverage test: test data missing");
        return;
    };
    let schema = project.map_schema().expect("maps schema").clone();
    let source = h.app().bitmaps.as_ref().expect("bitmap source").clone();
    let aeven = find_town_map(&project).expect("Aeven");
    let largest = project
        .map_documents
        .iter()
        .max_by_key(|(_, map)| {
            let w = map_model::map_width(map, &schema) + 1;
            let h = map_model::map_height(map, &schema) + 1;
            (w.saturating_mul(h), w.max(h))
        })
        .map(|(key, _)| key.clone())
        .expect("largest map");
    let background = [0x18, 0x1c, 0x20];
    for (label, key) in [("aeven", aeven), ("largest", largest)] {
        let map = project.map_documents.get(&key).expect("map");
        let map_w = map_model::map_width(map, &schema);
        let map_h = map_model::map_height(map, &schema);
        for size in [(260, 200), (276, 224)] {
            let mut colors = std::collections::HashMap::new();
            let deadline = Instant::now() + Duration::from_secs(30);
            let (pixels, geometry) = loop {
                let (pixels, geometry, pending) = crate::map_edit::minimap::base_pixels_for_test(
                    map,
                    &schema,
                    size,
                    &source,
                    &mut colors,
                );
                if !pending {
                    break (pixels, geometry);
                }
                assert!(
                    Instant::now() < deadline,
                    "minimap tile colors did not finish decoding for {label} at {size:?}"
                );
                source.wait_idle();
            };
            let geometry = geometry.expect("minimap geometry");
            let units = f64::from(geometry.cells_x + geometry.cells_y).max(1.0);
            let dx = f64::from(geometry.width) / units;
            let dy = f64::from(geometry.height) / units;
            let (w, h) = size;
            let mut checked = 0usize;
            for py in 0..h {
                for px in 0..w {
                    let v = (f64::from(py) - f64::from(geometry.y)) / dy;
                    let b = v - 1.0;
                    let u = (f64::from(px) - f64::from(geometry.x)) / dx;
                    let a = u - f64::from(geometry.cells_y);
                    let tx = (a + b) * 0.5;
                    let ty = (b - a) * 0.5;
                    let well_inside = tx >= -0.25
                        && tx <= map_w as f64 + 0.25
                        && ty >= -0.25
                        && ty <= map_h as f64 + 0.25;
                    if !well_inside {
                        continue;
                    }
                    let at = ((py as usize) * (w as usize) + px as usize) * 4;
                    let pixel = [pixels[at], pixels[at + 1], pixels[at + 2]];
                    assert_ne!(
                        pixel, background,
                        "{label} at {size:?}: pixel ({px},{py}) inside the map is background, not a tile color"
                    );
                    checked += 1;
                }
            }
            assert!(
                checked > 1000,
                "{label} at {size:?}: sampled enough interior pixels ({checked})"
            );
        }
    }
}

#[test]
fn r5_bottom_dock_order_and_front_tab_survive_map_workspace() {
    let Some((mut h, _temp, _hooks, project)) =
        open_review_project("r5-bottom-tab-order", 1024, 768)
    else {
        eprintln!(
            "skipping r5_bottom_dock_order_and_front_tab_survive_map_workspace: test data is missing"
        );
        return;
    };
    let map_key = find_town_map(&project)
        .or_else(|| find_map_with_ground(&project))
        .expect("a town map");
    let host = h.app().dock;
    let bottom_ids = [
        crate::shell::dock::PROBLEMS_ID,
        crate::shell::dock::OUTPUT_ID,
        crate::shell::dock::FIND_ID,
        crate::shell::dock::GIT_ID,
    ];
    let bottom_tabs = |h: &mut Harness<App>| -> (Vec<String>, Option<String>) {
        let layout = h.ui()[host].layout();
        let mut panels: Vec<(u32, u32, String)> = layout
            .panels
            .iter()
            .filter(|panel| {
                panel.side == bevel::DockSide::Bottom && bottom_ids.contains(&panel.id.as_str())
            })
            .map(|panel| (panel.group, panel.order, panel.id.clone()))
            .collect();
        panels.sort();
        let order: Vec<String> = panels.into_iter().map(|(_, _, id)| id).collect();
        let active = order
            .iter()
            .find(|id| h.ui()[host].is_panel_active(id) == Some(true))
            .cloned();
        (order, active)
    };
    let panels = [
        h.app().output_panel,
        h.app().find_panel,
        h.app().problems_panel,
    ];
    let mut checked = 0;
    for panel in panels {
        h.send(Msg::Document(DocumentMsg::CloseAll));
        let _ = h.render();
        h.ui().activate_panel(panel);
        let _ = h.render();
        let (order_before, active_before) = bottom_tabs(&mut h);
        let active_before = active_before.expect("a bottom tab is active before the map");
        let _map_doc = m47_v1_open_map(&mut h, &map_key);
        w2_settle_thumbs(&mut h);
        let _ = h.render();
        for id in bottom_ids {
            assert_eq!(
                h.ui()[host].panel_state(id),
                Some(bevel::DockPanelState::AutoHidden),
                "{id} is auto-hidden by the map workspace"
            );
        }
        h.send(Msg::Document(DocumentMsg::Open(DocKey::Formulas)));
        let _ = h.render();
        let _ = h.render();
        for id in bottom_ids {
            assert_eq!(
                h.ui()[host].panel_state(id),
                Some(bevel::DockPanelState::Docked),
                "{id} is docked again after leaving the map"
            );
        }
        let (order_after, active_after) = bottom_tabs(&mut h);
        assert_eq!(
            order_after, order_before,
            "bottom tab order survives the map workspace"
        );
        assert_eq!(
            active_after,
            Some(active_before.clone()),
            "the bottom tab in front ({active_before}) survives the map workspace"
        );
        checked += 1;
    }
    assert_eq!(checked, 3, "Output, Find Results and Problems were checked");
}
