use super::harness::*;

use eostudio_core::map_model::{MapDocument, set_map_name, set_map_size};
use eostudio_core::project::blank_record;

fn key(name: &str) -> Key {
    Key::new(name).expect("valid key")
}

fn compare_project() -> TempDir {
    let temp = TempDir::new("r6-compare");
    let config = temp.path.join("config");
    fs::create_dir_all(&config).expect("config dir");
    let project_dir = temp.path.join("project");
    let mut project = Project::from_preset("0.3.x", "Compare Test").expect("preset");

    let items = project.schema("items").unwrap().clone();
    let mut left = blank_record(&items);
    left.insert("name".into(), Value::Str("Iron Sword".into()));
    left.insert("graphic_id".into(), Value::Int(1));
    left.insert("type".into(), Value::Enum("Weapon".into()));
    left.insert("hp".into(), Value::Int(10));
    left.insert("min_damage".into(), Value::Int(2));
    left.insert("max_damage".into(), Value::Int(5));
    left.insert("str".into(), Value::Int(1));
    project.insert_record("items", key("iron_sword"), left);

    let mut right = blank_record(&items);
    right.insert("name".into(), Value::Str("Steel Sword".into()));
    right.insert("graphic_id".into(), Value::Int(2));
    right.insert("type".into(), Value::Enum("Weapon".into()));
    right.insert("hp".into(), Value::Int(10));
    right.insert("min_damage".into(), Value::Int(3));
    right.insert("max_damage".into(), Value::Int(6));
    right.insert("str".into(), Value::Int(1));
    project.insert_record("items", key("steel_sword"), right);

    // A pair of shops whose trade lists differ row by row (and one extra row).
    let shops = project.schema("shops").unwrap().clone();
    let row = |item: &str, buy: i64, sell: i64, max: i64| {
        let mut record = Record::new();
        record.insert("item_id".into(), Value::Ref(RefValue::Key(key(item))));
        record.insert("buy_price".into(), Value::Int(buy));
        record.insert("sell_price".into(), Value::Int(sell));
        record.insert("max_amount".into(), Value::Int(max));
        Value::Struct(record)
    };
    let mut shop_left = blank_record(&shops);
    shop_left.insert("name".into(), Value::Str("North Shop".into()));
    shop_left.insert(
        "trades".into(),
        Value::List(vec![
            row("iron_sword", 100, 50, 10),
            row("steel_sword", 200, 100, 10),
        ]),
    );
    project.insert_record("shops", key("north_shop"), shop_left);
    let mut shop_right = blank_record(&shops);
    shop_right.insert("name".into(), Value::Str("South Shop".into()));
    shop_right.insert(
        "trades".into(),
        Value::List(vec![
            row("iron_sword", 120, 50, 10),
            row("steel_sword", 200, 100, 10),
            row("iron_sword", 300, 120, 5),
        ]),
    );
    project.insert_record("shops", key("south_shop"), shop_right);

    // Two maps whose properties differ.
    let map_schema = project.map_schema().unwrap().clone();
    let mut map_left = MapDocument::empty(&map_schema);
    set_map_name(&mut map_left, &map_schema, "North Field");
    set_map_size(&mut map_left, &map_schema, 20, 20);
    project.insert_map_document(key("north_field"), map_left);
    let mut map_right = MapDocument::empty(&map_schema);
    set_map_name(&mut map_right, &map_schema, "South Field");
    set_map_size(&mut map_right, &map_schema, 30, 20);
    project.insert_map_document(key("south_field"), map_right);

    let root = project_dir.to_string_lossy().into_owned();
    project.save(&NativeFs, &root).expect("save project");
    temp
}

fn open_compare_project(label: &str) -> (Harness<App>, TempDir, TestHooks) {
    let temp = compare_project();
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    let hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1100, 760).expect("a GPU adapter");
    let deadline = Instant::now() + Duration::from_secs(60);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "project load timed out {label}");
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
    let _ = h.render();
    (h, temp, hooks)
}

fn compare_key(table: &str, left: &str, right: &str) -> DocKey {
    DocKey::Compare {
        table: table.to_owned(),
        left: key(left),
        right: key(right),
    }
}

fn selected_compare(h: &Harness<App>) -> &crate::compare_doc::CompareDoc {
    h.app()
        .documents
        .iter()
        .find_map(|document| document.compare.as_ref())
        .expect("compare document")
}

#[test]
fn r6_compare_records_rows_groups_nested_lists_copy_value_group_and_undo() {
    let (mut h, _temp, _hooks) = open_compare_project("records");
    // Opened from a tree node through the picker.
    h.send(Msg::Compare(crate::msg::CompareMsg::PickFromTree(
        "record:items:iron_sword".to_owned(),
    )));
    let _ = h.render();
    assert!(h.app().compare_pick.is_some(), "tree record opens picker");
    // Filter to Steel Sword and accept.
    h.send(Msg::Compare(crate::msg::CompareMsg::PickerFilter(
        "Steel Sword".to_owned(),
    )));
    let _ = h.render();
    h.send(Msg::Compare(crate::msg::CompareMsg::PickerSelect(Some(0))));
    h.send(Msg::Compare(crate::msg::CompareMsg::PickerAccept));
    let _ = h.render();
    let doc_key = compare_key("items", "iron_sword", "steel_sword");
    assert!(h.app().documents.iter().any(|doc| doc.key == doc_key));

    {
        let compare = selected_compare(&h);
        assert!(compare.only_differences, "only differences on by default");
        assert!(
            compare.rows.iter().any(|row| row.group == "General"
                && row.label == "Name"
                && row.differs
                && row.left == "Iron Sword"
                && row.right == "Steel Sword"),
            "side-by-side labelled fields: {:#?}",
            compare.rows
        );
        assert!(
            compare
                .rows
                .iter()
                .any(|row| row.group == "Stats" && row.label == "Minimum damage" && row.differs),
            "schema group and label for stats: {:#?}",
            compare.rows
        );
        assert!(
            compare
                .rows
                .iter()
                .any(|row| row.label == "HP" && !row.differs),
            "equal fields exist in the model"
        );
        assert!(
            compare
                .visible
                .iter()
                .all(|&index| compare.rows[index].differs),
            "Only differences hides equal rows"
        );
        assert!(
            !compare
                .visible
                .iter()
                .any(|&index| compare.rows[index].label == "HP"),
            "equal HP is hidden by default"
        );
    }
    let list = selected_compare(&h).list;
    let only_check = selected_compare(&h).only_check;
    h.ui()[only_check].set_checked(false);
    h.send(Msg::Compare(crate::msg::CompareMsg::OnlyDifferences(false)));
    let _ = h.render();
    assert!(
        selected_compare(&h)
            .visible
            .iter()
            .any(|&index| selected_compare(&h).rows[index].label == "HP"),
        "turning Only differences off shows equal rows"
    );
    h.send(Msg::Compare(crate::msg::CompareMsg::OnlyDifferences(true)));
    let _ = h.render();

    // Select the Name row and copy it to the right (undoable project edit).
    let name_row = selected_compare(&h)
        .visible
        .iter()
        .position(|&index| selected_compare(&h).rows[index].label == "Name")
        .expect("name row visible");
    h.ui()[list].select(Some(name_row));
    h.send(Msg::Compare(crate::msg::CompareMsg::Select(Some(name_row))));
    let _ = h.render();
    h.send(Msg::Compare(crate::msg::CompareMsg::Copy {
        from: crate::msg::CompareSide::Left,
        group: false,
    }));
    let _ = h.render();
    {
        let project = &h.app().open.as_ref().unwrap().project;
        let right = &project.tables["items"][&key("steel_sword")];
        assert_eq!(right.get("name"), Some(&Value::Str("Iron Sword".into())));
    }
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    {
        let project = &h.app().open.as_ref().unwrap().project;
        let right = &project.tables["items"][&key("steel_sword")];
        assert_eq!(right.get("name"), Some(&Value::Str("Steel Sword".into())));
    }
    // Undo from the compare tab works too.
    h.send(Msg::Menu(MenuMsg::Redo));
    let _ = h.render();

    // Copy the whole Stats group from left to right.
    let stats_row = selected_compare(&h)
        .visible
        .iter()
        .position(|&index| selected_compare(&h).rows[index].label == "Minimum damage")
        .expect("stats row visible");
    h.ui()[list].select(Some(stats_row));
    h.send(Msg::Compare(crate::msg::CompareMsg::Select(Some(
        stats_row,
    ))));
    h.send(Msg::Compare(crate::msg::CompareMsg::Copy {
        from: crate::msg::CompareSide::Left,
        group: true,
    }));
    let _ = h.render();
    {
        let project = &h.app().open.as_ref().unwrap().project;
        let right = &project.tables["items"][&key("steel_sword")];
        assert_eq!(right.get("min_damage"), Some(&Value::Int(2)));
        assert_eq!(right.get("max_damage"), Some(&Value::Int(5)));
        assert_eq!(
            right.get("graphic_id"),
            Some(&Value::Int(2)),
            "other groups untouched"
        );
    }
    assert!(
        h.app().project_undo.can_undo(),
        "group copy is one project undo step"
    );
}

#[test]
fn r6_compare_nested_lists_row_by_row_and_map_properties() {
    let (mut h, _temp, _hooks) = open_compare_project("nested");
    h.send(Msg::Document(DocumentMsg::Open(compare_key(
        "shops",
        "north_shop",
        "south_shop",
    ))));
    let _ = h.render();
    {
        let compare = selected_compare(&h);
        let trade_rows: Vec<_> = compare
            .rows
            .iter()
            .filter(|row| row.label.starts_with("Trade "))
            .collect();
        assert!(
            trade_rows.len() >= 3,
            "nested trade rows compared row by row: {:#?}",
            compare.rows
        );
        assert!(
            trade_rows
                .iter()
                .any(|row| row.label == "Trade 1" && row.differs),
            "first trade row differs: {trade_rows:#?}"
        );
        assert!(
            trade_rows
                .iter()
                .any(|row| row.label == "Trade 2" && !row.differs),
            "second trade row matches: {trade_rows:#?}"
        );
        assert!(
            trade_rows
                .iter()
                .any(|row| row.label == "Trade 3" && row.differs),
            "extra trade row is shown as a difference: {trade_rows:#?}"
        );
        assert!(
            !compare
                .visible
                .iter()
                .any(|&index| compare.rows[index].label == "Trade 2"),
            "equal nested rows hidden when only differences is on"
        );
    }
    let list = selected_compare(&h).list;
    h.send(Msg::Compare(crate::msg::CompareMsg::OnlyDifferences(false)));
    let _ = h.render();
    let trade1 = selected_compare(&h)
        .visible
        .iter()
        .position(|&index| selected_compare(&h).rows[index].label == "Trade 1")
        .expect("Trade 1 visible");
    h.ui()[list].select(Some(trade1));
    h.send(Msg::Compare(crate::msg::CompareMsg::Select(Some(trade1))));
    h.send(Msg::Compare(crate::msg::CompareMsg::Copy {
        from: crate::msg::CompareSide::Left,
        group: false,
    }));
    let _ = h.render();
    {
        let project = &h.app().open.as_ref().unwrap().project;
        let right = &project.tables["shops"][&key("south_shop")];
        let Some(Value::List(trades)) = right.get("trades") else {
            panic!("trades list");
        };
        let Some(Value::Struct(first)) = trades.first() else {
            panic!("first trade row");
        };
        assert_eq!(first.get("buy_price"), Some(&Value::Int(100)));
    }

    // Maps compare properties only (no tiles).
    h.send(Msg::Document(DocumentMsg::Open(compare_key(
        "maps",
        "north_field",
        "south_field",
    ))));
    let _ = h.render();
    let map_compare_key = compare_key("maps", "north_field", "south_field");
    let compare = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == map_compare_key)
        .and_then(|document| document.compare.as_ref())
        .expect("map compare");
    assert!(
        compare
            .rows
            .iter()
            .any(|row| row.label == "Name" && row.differs),
        "map properties differ: {:#?}",
        compare.rows
    );
    assert!(
        compare
            .rows
            .iter()
            .any(|row| row.label == "Width" && row.differs),
        "map size property differs: {:#?}",
        compare.rows
    );
    assert!(
        compare.rows.iter().all(|row| row.group != "Tiles"),
        "tiles are not compared"
    );
    // Copy one map property from left to right; it is a normal undoable edit.
    let map_list = compare.list;
    let name_row = compare
        .visible
        .iter()
        .position(|&index| compare.rows[index].label == "Name")
        .expect("map name row visible");
    drop(compare);
    h.ui()[map_list].select(Some(name_row));
    h.send(Msg::Compare(crate::msg::CompareMsg::Select(Some(name_row))));
    h.send(Msg::Compare(crate::msg::CompareMsg::Copy {
        from: crate::msg::CompareSide::Left,
        group: false,
    }));
    let _ = h.render();
    {
        let project = &h.app().open.as_ref().unwrap().project;
        let right = &project.map_documents[&key("south_field")];
        let schema = project.map_schema().unwrap();
        assert_eq!(
            eostudio_core::map_model::map_name(right, schema),
            "North Field"
        );
    }
}

#[test]
fn r6_compare_from_two_selected_tree_records_and_record_tab_menu() {
    let (mut h, _temp, _hooks) = open_compare_project("entry");
    let tree = h.app().project_tree;
    let items_root = h.ui()[tree].find("table:items").expect("items table");
    h.send(Msg::Tree(TreeMsg::Expand(items_root)));
    let _ = h.render();
    let left_node = h.ui()[tree].find("record:items:iron_sword").expect("left");
    let right_node = h.ui()[tree]
        .find("record:items:steel_sword")
        .expect("right");
    h.ui()[tree].select_many(vec![left_node, right_node]);
    let _ = h.render();
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::Compare,
        node_key: "record:items:iron_sword".to_owned(),
    }));
    let _ = h.render();
    let item_compare_key = compare_key("items", "iron_sword", "steel_sword");
    assert!(
        h.app()
            .documents
            .iter()
            .any(|doc| doc.key == item_compare_key)
    );

    // Record tab menu Compare With opens the picker for that record.
    h.send(Msg::Document(DocumentMsg::Open(DocKey::Record {
        table: "items".to_owned(),
        key: key("iron_sword"),
    })));
    let _ = h.render();
    h.send(Msg::Compare(crate::msg::CompareMsg::PickFromActive));
    let _ = h.render();
    assert!(h.app().compare_pick.is_some(), "record menu opens picker");
}

#[test]
fn r6_compare_screenshots_both_sizes() {
    for (width, height, label) in [(1024u32, 768u32, "1024x768"), (1920, 1080, "1920x1080")] {
        let temp = compare_project();
        let config = temp.path.join("config");
        let project_dir = temp.path.join("project");
        let _hooks = TestHooks::set(Some(config), Some(project_dir));
        let mut h = Harness::<App>::new(width, height).expect("a GPU adapter");
        let deadline = Instant::now() + Duration::from_secs(60);
        while h.app().open.is_none() {
            assert!(Instant::now() < deadline, "project load timed out {label}");
            let _ = h.wait_for_message(Duration::from_millis(50));
        }
        let form = h.app().form;
        h.ui().set_form_size(form, width as i32, height as i32);
        maximize_main_form(&mut h);
        let _ = h.render();
        h.send(Msg::Document(DocumentMsg::Open(compare_key(
            "items",
            "iron_sword",
            "steel_sword",
        ))));
        let _ = h.render();
        let _ = h.render();
        let compare = selected_compare(&h);
        let list = compare.list;
        if !compare.visible.is_empty() {
            h.ui()[list].select(Some(0));
        }
        let _ = h.render();
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("r6-compare-{label}.png"));

        h.send(Msg::Document(DocumentMsg::Open(compare_key(
            "shops",
            "north_shop",
            "south_shop",
        ))));
        let _ = h.render();
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("r6-compare-nested-{label}.png"));
    }
}
