use super::harness::*;
use crate::msg::CoordPickerMsg;

fn map_key_of(project: &Project, record: &Record, field: &str) -> Option<Key> {
    match record.get(field)? {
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
}

fn find_teleport_with_map(project: &Project) -> Key {
    let items = project.tables.get("items").expect("items table");
    let in_bounds = |_key: &Key, record: &Record| -> bool {
        let Some(map_key) = map_key_of(project, record, "spec1") else {
            return false;
        };
        let Some(map) = project.map_documents.get(&map_key) else {
            return false;
        };
        let (Some(Value::Int(x)), Some(Value::Int(y))) = (record.get("spec2"), record.get("spec3"))
        else {
            return false;
        };
        *x >= 0
            && *y >= 0
            && *x <= i64::from(map_width(map, project.map_schema().expect("maps schema")))
            && *y <= i64::from(map_height(map, project.map_schema().expect("maps schema")))
    };
    let keys = m47_v1_sorted_keys(project, "items");
    keys.iter()
        .find(|key| {
            let record = &items[*key];
            matches!(record.get("type"), Some(Value::Enum(kind)) if kind == "Teleport")
                && in_bounds(key, record)
        })
        .or_else(|| {
            keys.iter().find(|key| {
                let record = &items[*key];
                matches!(record.get("type"), Some(Value::Enum(kind)) if kind == "Teleport")
                    && map_key_of(project, record, "spec1").is_some()
            })
        })
        .cloned()
        .expect("a Teleport scroll with a destination map")
}

fn cell_for_field(
    editor: &crate::editor::record::RecordEditor,
    name: &str,
) -> Option<crate::editor::record::ScalarCell> {
    for tab in &editor.tab_layouts {
        for section in &tab.sections {
            for item in &section.items {
                if let crate::editor::record::TabItem::Scalar(cell) = item
                    && cell.field.name == name
                {
                    return Some(cell.clone());
                }
            }
        }
    }
    None
}

fn record_value(h: &Harness<App>, table: &str, key: &Key, field: &str) -> Value {
    h.app()
        .open
        .as_ref()
        .expect("open project")
        .project
        .tables
        .get(table)
        .and_then(|records| records.get(key))
        .and_then(|record| record.get(field))
        .cloned()
        .unwrap_or_else(|| panic!("{table}/{key}.{field} exists"))
}

fn scroll_widget_visible(
    h: &mut Harness<App>,
    doc: &DocKey,
    widget: bevel::Handle<bevel::Button<Msg>>,
) {
    let scroll = w2_editor(h, doc).scroll;
    let (Some(scroll_rect), Some(target_rect)) = (h.widget_rect(scroll), h.widget_rect(widget))
    else {
        return;
    };
    if target_rect.y >= scroll_rect.y && target_rect.bottom() <= scroll_rect.bottom() {
        return;
    }
    let current = h.ui()[scroll].position().y;
    let new_y = current + (target_rect.y - scroll_rect.y) - 12;
    h.ui()[scroll].scroll_to(Point::new(0, new_y.max(0)));
    let _ = h.render();
}

fn picker_tile_point(h: &Harness<App>, tile: (i32, i32)) -> (Point, bevel::Rect) {
    let picker = h
        .app()
        .coord_picker
        .as_ref()
        .expect("coordinate picker open");
    let map_view = &picker.map_view;
    let rect = h
        .widget_rect(map_view.viewport)
        .expect("picker viewport visible");
    let (sx, sy) = map_view.tile_screen_point(tile);
    (Point::new(rect.x + sx, rect.y + sy), rect)
}

fn open_teleport_picker(
    h: &mut Harness<App>,
    doc: &DocKey,
    field: &str,
) -> bevel::Handle<bevel::Button<Msg>> {
    let editor = w2_editor(h, doc);
    let cell = cell_for_field(&editor, field).expect("coordinate map cell");
    let pick = cell.coord_pick.expect("Pick on map button");
    let link = cell.action_link.expect("Show on map link");
    assert!(h.ui()[pick].is_visible(), "Pick on map button visible");
    assert!(h.ui()[link].is_visible(), "Show on map link visible");
    assert_eq!(h.ui()[pick].caption(), "Pick on Map\u{2026}");
    assert_eq!(h.ui()[link].caption(), "Show on Map");
    scroll_widget_visible(h, doc, pick);
    h.click_widget(pick);
    let _ = h.render();
    pick
}

#[test]
fn m5_e_coordinate_picker_teleport_flow() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("m5-e-teleport") else {
        return;
    };
    let _ = h.render();
    let teleport_key = find_teleport_with_map(&project);
    let doc = m47_v1_open_record(&mut h, "items", &teleport_key);
    if w2_editor(&h, &doc)
        .tab_captions()
        .iter()
        .any(|caption| caption == "General")
    {
        select_doc_tab(&mut h, &doc, "General");
    }
    let original = project
        .tables
        .get("items")
        .and_then(|items| items.get(&teleport_key))
        .cloned()
        .expect("teleport record");
    let original_map = map_key_of(&project, &original, "spec1").expect("teleport map");
    let original_tile = match (original.get("spec2"), original.get("spec3")) {
        (Some(Value::Int(x)), Some(Value::Int(y))) => (*x as i32, *y as i32),
        other => panic!("teleport coordinates: {other:?}"),
    };

    open_teleport_picker(&mut h, &doc, "spec1");
    let picker = h.app().coord_picker.as_ref().expect("picker open");
    assert_eq!(
        picker.map_key, original_map,
        "picker opens on the current map"
    );
    assert_eq!(
        picker.map_view.highlight,
        Some(original_tile),
        "current coordinate tile is highlighted"
    );
    assert_eq!(
        picker.map_view.center, original_tile,
        "current coordinate tile is centered"
    );
    let picker_viewport = picker.map_view.viewport;
    let (hover_point, _) = picker_tile_point(&h, original_tile);
    h.pointer_move(hover_point);
    assert_eq!(
        h.app()
            .coord_picker
            .as_ref()
            .unwrap()
            .map_view
            .hovered_tile(),
        Some(original_tile),
        "hovering a tile updates the viewer readout"
    );
    save_app_screenshot(&mut h, "m5-e-teleport-picker.png");
    assert!(
        !h.ui()[picker_viewport]
            .renderer()
            .scene()
            .sprites
            .is_empty(),
        "picker renders the map scene"
    );

    // Switch map through the map selector.
    let (drop, entries, other_index) = {
        let picker = h.app().coord_picker.as_ref().expect("picker open");
        let other_index = picker
            .map_entries
            .iter()
            .enumerate()
            .find(|(_, entry)| entry.key.as_ref().is_some_and(|key| *key != original_map))
            .map(|(index, _)| index)
            .expect("another map");
        let entries = picker
            .map_entries
            .iter()
            .map(|entry| (entry.key.clone(), entry.label.clone(), entry.detail.clone()))
            .collect::<Vec<_>>();
        (picker.selector_drop, entries, other_index)
    };
    for (_, label, detail) in &entries {
        assert!(!label.starts_with('#'), "map row has no raw id: {label}");
        assert!(
            detail.as_deref().is_none_or(|detail| !detail.contains('#')),
            "map row detail has no raw id: {detail:?}"
        );
    }
    h.click_widget(drop);
    let _ = h.render();
    let pick_list = h.app().coord_picker.as_ref().expect("picker open").map_list;
    assert!(h.ui()[pick_list].is_open(), "map selector list opens");
    assert_eq!(h.ui()[pick_list].placeholder_text(), "Filter\u{2026}");
    h.send(Msg::CoordPicker(CoordPickerMsg::MapPicked(other_index)));
    let _ = h.render();
    let switched = h
        .app()
        .coord_picker
        .as_ref()
        .expect("picker still open")
        .map_key
        .clone();
    assert_ne!(
        switched, original_map,
        "map selector switched the viewed map"
    );
    assert_eq!(
        h.app().coord_picker.as_ref().unwrap().map_view.key,
        switched,
        "viewer shows the selected map"
    );

    // Click the centred tile: map + x + y update and the picker closes.
    let target_tile = {
        let picker = h.app().coord_picker.as_ref().unwrap();
        let center = picker.map_view.center;
        let map = project.map_documents.get(&switched).expect("switched map");
        assert!(
            picker.tile_allowed(map, project.map_schema().expect("maps schema"), center),
            "view center {center:?} is selectable on {switched}"
        );
        center
    };
    let (point, _rect) = picker_tile_point(&h, target_tile);
    h.click(point);
    let _ = h.render();
    assert!(h.app().coord_picker.is_none(), "click closes the picker");
    let picked_map = record_value(&h, "items", &teleport_key, "spec1");
    assert_eq!(
        map_key_of(
            &h.app().open.as_ref().unwrap().project,
            &Record::from_iter([("spec1".to_owned(), picked_map.clone())]),
            "spec1"
        ),
        Some(switched.clone()),
        "map field updated"
    );
    assert_eq!(
        record_value(&h, "items", &teleport_key, "spec2"),
        Value::Int(i64::from(target_tile.0))
    );
    assert_eq!(
        record_value(&h, "items", &teleport_key, "spec3"),
        Value::Int(i64::from(target_tile.1))
    );

    // One undo restores all three fields.
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    let restored_map = record_value(&h, "items", &teleport_key, "spec1");
    let restored = Record::from_iter([
        ("spec1".to_owned(), restored_map),
        (
            "spec2".to_owned(),
            record_value(&h, "items", &teleport_key, "spec2"),
        ),
        (
            "spec3".to_owned(),
            record_value(&h, "items", &teleport_key, "spec3"),
        ),
    ]);
    assert_eq!(
        map_key_of(&h.app().open.as_ref().unwrap().project, &restored, "spec1"),
        Some(original_map.clone()),
        "one undo restores the map"
    );
    assert_eq!(restored.get("spec2"), original.get("spec2"));
    assert_eq!(restored.get("spec3"), original.get("spec3"));

    // Cancel changes nothing.
    open_teleport_picker(&mut h, &doc, "spec1");
    let _ = h.render();
    assert!(h.app().coord_picker.is_some());
    h.press_key(BevelKey::Escape, Modifiers::NONE);
    let _ = h.render();
    assert!(h.app().coord_picker.is_none(), "Esc cancels the picker");
    assert_eq!(
        record_value(&h, "items", &teleport_key, "spec2"),
        original.get("spec2").cloned().unwrap()
    );
    assert_eq!(
        record_value(&h, "items", &teleport_key, "spec3"),
        original.get("spec3").cloned().unwrap()
    );

    // An out-of-bounds click is ignored: the picker stays open and nothing changes.
    open_teleport_picker(&mut h, &doc, "spec1");
    let outside_tile = {
        let project = &h.app().open.as_ref().unwrap().project;
        let picker = h.app().coord_picker.as_ref().unwrap();
        let map = project.map_documents.get(&picker.map_key).unwrap();
        let map_schema = project.map_schema().expect("maps schema");
        let width = map_width(map, map_schema);
        let height = map_height(map, map_schema);
        let candidate = if width < 249 {
            (width + 1, 0)
        } else {
            (0, height + 1)
        };
        assert!(!picker.tile_allowed(map, project.map_schema().expect("maps schema"), candidate));
        candidate
    };
    h.send(Msg::CoordPicker(CoordPickerMsg::CenterOn {
        tile: Some(outside_tile),
    }));
    let _ = h.render();
    let rect = h
        .widget_rect(h.app().coord_picker.as_ref().unwrap().map_view.viewport)
        .expect("picker viewport visible");
    h.click(Point::new(
        rect.x + rect.width / 2,
        rect.y + rect.height / 2,
    ));
    let _ = h.render();
    assert!(
        h.app().coord_picker.is_some(),
        "out-of-bounds click ignored"
    );
    assert_eq!(
        record_value(&h, "items", &teleport_key, "spec2"),
        original.get("spec2").cloned().unwrap()
    );
    assert_eq!(
        record_value(&h, "items", &teleport_key, "spec3"),
        original.get("spec3").cloned().unwrap()
    );
    h.press_key(BevelKey::Escape, Modifiers::NONE);
    let _ = h.render();
    assert!(h.app().coord_picker.is_none());

    // Show on map navigates to the record's map at its tile.
    let link = {
        let editor = w2_editor(&h, &doc);
        cell_for_field(&editor, "spec1")
            .and_then(|cell| cell.action_link)
            .expect("Show on map link")
    };
    h.click_widget(link);
    let _ = h.render();
    let map_doc_key = DocKey::Map(original_map.clone());
    let map_doc = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == map_doc_key)
        .and_then(|document| document.map.as_ref())
        .expect("Show on map opens the destination map document");
    assert_eq!(
        map_doc.center, original_tile,
        "Show on map centers the coordinate tile"
    );
}

#[test]
fn m5_e_coordinate_picker_inn_triples_and_screenshot() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("m5-e-inn") else {
        return;
    };
    let _ = h.render();
    let inn_key = u1_find_inn_with_map(&project).expect("an inn with a spawn map");
    let doc = m47_v1_open_record(&mut h, "inns", &inn_key);
    w2_scroll_top(&mut h, &doc);
    let editor = w2_editor(&h, &doc);
    let violations = editor.layout_violations(h.ui(), 4);
    assert!(violations.is_empty(), "inn layout: {violations:#?}");
    let readability = editor.readability_violations(h.ui(), 120);
    assert!(readability.is_empty(), "inn readability: {readability:#?}");
    let mut buttons = Vec::new();
    for field in ["spawn_map", "sleep_map", "alternate_spawn_map"] {
        let cell = cell_for_field(&editor, field).unwrap_or_else(|| panic!("{field} cell exists"));
        let pick = cell
            .coord_pick
            .unwrap_or_else(|| panic!("{field} pick button"));
        let link = cell.action_link.unwrap_or_else(|| panic!("{field} link"));
        assert!(h.ui()[pick].is_visible(), "{field} pick button visible");
        assert!(h.ui()[link].is_visible(), "{field} link visible");
        buttons.push((field, pick));
    }
    save_app_screenshot(&mut h, "m5-e-inn-coordinates.png");

    // Open the picker for the inn spawn triple.
    let spawn_pick = cell_for_field(&w2_editor(&h, &doc), "spawn_map")
        .and_then(|cell| cell.coord_pick)
        .expect("spawn pick button");
    h.click_widget(spawn_pick);
    let _ = h.render();
    let spawn_map = map_key_of(
        &project,
        project
            .tables
            .get("inns")
            .and_then(|inns| inns.get(&inn_key))
            .expect("inn record"),
        "spawn_map",
    )
    .expect("inn spawn map");
    let spawn_x = match record_value(&h, "inns", &inn_key, "spawn_x") {
        Value::Int(value) => value as i32,
        _ => 0,
    };
    let spawn_y = match record_value(&h, "inns", &inn_key, "spawn_y") {
        Value::Int(value) => value as i32,
        _ => 0,
    };
    let picker = h.app().coord_picker.as_ref().expect("inn picker open");
    assert_eq!(picker.map_key, spawn_map);
    assert_eq!(picker.map_view.highlight, Some((spawn_x, spawn_y)));
    h.press_key(BevelKey::Escape, Modifiers::NONE);
    let _ = h.render();
    assert!(h.app().coord_picker.is_none());
}

#[test]
fn m5_f_coordinate_picker_bounds_use_case_bounds() {
    let project = Project::from_preset("0.3.x", "Bounds").expect("preset");
    let schema = project.schema("items").expect("items schema");
    let spec2 = schema.field("spec2").expect("spec2");
    let spec3 = schema.field("spec3").expect("spec3");
    let teleport = Record::from_iter([("type".to_owned(), Value::Enum("Teleport".to_owned()))]);
    let armor = Record::from_iter([("type".to_owned(), Value::Enum("Armor".to_owned()))]);
    assert_eq!(
        crate::editor::coord_picker::field_bounds(spec2, &teleport),
        (0, 249),
        "Teleport spec2 uses its case bounds"
    );
    assert_eq!(
        crate::editor::coord_picker::field_bounds(spec3, &teleport),
        (0, 249),
        "Teleport spec3 uses its case bounds"
    );
    assert_eq!(
        crate::editor::coord_picker::field_bounds(spec2, &armor),
        (0, 252),
        "Armor spec2 keeps the base field bounds"
    );
}

#[test]
fn r2_maps_coordinate_picker_accepts_last_tile_and_reports_outside() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r2-coord-last") else {
        eprintln!("skipping r2 coordinate last tile test: test data missing");
        return;
    };
    let Some((some_map_key, some_map)) = project.map_documents.iter().next() else {
        return;
    };
    let schema = project.map_schema().expect("maps schema");
    let width = map_width(some_map, schema);
    let height = map_height(some_map, schema);
    let map_value = Value::Ref(RefValue::Key(some_map_key.clone()));
    assert_eq!(
        crate::editor::coord_picker::map_bounds_for_value(&project, Some(&map_value), true),
        Some((0, i64::from(width))),
        "X bounds include the last column"
    );
    assert_eq!(
        crate::editor::coord_picker::map_bounds_for_value(&project, Some(&map_value), false),
        Some((0, i64::from(height))),
        "Y bounds include the last row"
    );

    let _ = h.render();
    let teleport_key = find_teleport_with_map(&project);
    let doc = m47_v1_open_record(&mut h, "items", &teleport_key);
    if w2_editor(&h, &doc)
        .tab_captions()
        .iter()
        .any(|caption| caption == "General")
    {
        select_doc_tab(&mut h, &doc, "General");
    }
    open_teleport_picker(&mut h, &doc, "spec1");
    let (picker_map_key, last_tile) = {
        let picker = h.app().coord_picker.as_ref().expect("picker open");
        let key = picker.map_key.clone();
        let map = project.map_documents.get(&key).expect("picker map");
        let last = (map_width(map, schema), map_height(map, schema));
        assert!(
            picker.tile_allowed(map, schema, last),
            "the last row and column are allowed: {last:?}"
        );
        assert!(
            !picker.tile_allowed(map, schema, (last.0 + 1, last.1)),
            "past the last column is outside"
        );
        (key, last)
    };
    let _ = picker_map_key;
    h.send(Msg::CoordPicker(CoordPickerMsg::CenterOn {
        tile: Some(last_tile),
    }));
    let _ = h.render();
    let (point, _) = picker_tile_point(&h, last_tile);
    h.click(point);
    let _ = h.render();
    assert!(
        h.app().coord_picker.is_none(),
        "clicking the last tile closes the picker"
    );
    assert_eq!(
        record_value(&h, "items", &teleport_key, "spec2"),
        Value::Int(i64::from(last_tile.0))
    );
    assert_eq!(
        record_value(&h, "items", &teleport_key, "spec3"),
        Value::Int(i64::from(last_tile.1))
    );
    let map_name = crate::display::map_name(&project, &picker_map_key);
    let status = h.app().status;
    let message = h.ui()[status].text(0).unwrap_or("").to_owned();
    assert!(
        message.contains(&map_name) && !message.contains(picker_map_key.as_str()),
        "picker status uses the map name, not the raw key: {message:?}"
    );

    // A rejected click tells the user why.
    open_teleport_picker(&mut h, &doc, "spec1");
    let outside_tile = {
        let picker = h.app().coord_picker.as_ref().expect("picker open");
        let map = project.map_documents.get(&picker.map_key).expect("map");
        let w = map_width(map, schema);
        let hgt = map_height(map, schema);
        if w < 252 { (w + 1, 0) } else { (0, hgt + 1) }
    };
    h.send(Msg::CoordPicker(CoordPickerMsg::CenterOn {
        tile: Some(outside_tile),
    }));
    let _ = h.render();
    let rect = h
        .widget_rect(h.app().coord_picker.as_ref().unwrap().map_view.viewport)
        .expect("picker viewport visible");
    h.click(Point::new(
        rect.x + rect.width / 2,
        rect.y + rect.height / 2,
    ));
    let _ = h.render();
    assert!(h.app().coord_picker.is_some());
    let status = h.app().status;
    let message = h.ui()[status].text(0).unwrap_or("").to_owned();
    assert!(
        message.contains("Outside the map"),
        "rejected click explains itself: {message:?}"
    );
    h.press_key(BevelKey::Escape, Modifiers::NONE);
    let _ = h.render();
}
