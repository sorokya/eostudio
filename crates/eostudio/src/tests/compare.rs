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

    let mut bronze = blank_record(&items);
    bronze.insert("name".into(), Value::Str("Bronze Dagger".into()));
    bronze.insert("graphic_id".into(), Value::Int(3));
    bronze.insert("type".into(), Value::Enum("Weapon".into()));
    bronze.insert("hp".into(), Value::Int(10));
    bronze.insert("str".into(), Value::Int(1));
    project.insert_record("items", key("bronze_dagger"), bronze);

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

    // Same-name shops with one trade put in front / at the end: reference
    // pairing must report exactly one difference and copy it to the right place.
    let mut front_left = blank_record(&shops);
    front_left.insert("name".into(), Value::Str("Front Shop".into()));
    front_left.insert(
        "trades".into(),
        Value::List(vec![
            row("iron_sword", 100, 50, 10),
            row("steel_sword", 200, 100, 10),
        ]),
    );
    project.insert_record("shops", key("front_left"), front_left);
    let mut front_right = blank_record(&shops);
    front_right.insert("name".into(), Value::Str("Front Shop".into()));
    front_right.insert(
        "trades".into(),
        Value::List(vec![
            row("bronze_dagger", 75, 25, 5),
            row("iron_sword", 100, 50, 10),
            row("steel_sword", 200, 100, 10),
        ]),
    );
    project.insert_record("shops", key("front_right"), front_right);
    let mut tail_left = blank_record(&shops);
    tail_left.insert("name".into(), Value::Str("Tail Shop".into()));
    tail_left.insert(
        "trades".into(),
        Value::List(vec![
            row("iron_sword", 100, 50, 10),
            row("steel_sword", 200, 100, 10),
        ]),
    );
    project.insert_record("shops", key("tail_left"), tail_left);
    let mut tail_right = blank_record(&shops);
    tail_right.insert("name".into(), Value::Str("Tail Shop".into()));
    tail_right.insert(
        "trades".into(),
        Value::List(vec![
            row("iron_sword", 100, 50, 10),
            row("steel_sword", 200, 100, 10),
            row("bronze_dagger", 75, 25, 5),
        ]),
    );
    project.insert_record("shops", key("tail_right"), tail_right);

    // Two NPCs: one with drops and talk, one with neither attached table.
    // Plus two same-named NPCs whose type tells them apart; only one has drops.
    let npcs = project.schema("npcs").unwrap().clone();
    for (key_name, name, npc_type) in [
        ("goblin", "Goblin", "Aggressive"),
        ("slime", "Slime", "Aggressive"),
        ("twin_a", "Twin Guard", "Aggressive"),
        ("twin_b", "Twin Guard", "Passive"),
    ] {
        let mut npc = blank_record(&npcs);
        npc.insert("name".into(), Value::Str(name.into()));
        npc.insert("graphic_id".into(), Value::Int(1));
        npc.insert("type".into(), Value::Enum(npc_type.into()));
        project.insert_record("npcs", key(key_name), npc);
    }
    let drops_schema = project.schema("drops").unwrap().clone();
    let mut drop = blank_record(&drops_schema);
    drop.insert("npc_id".into(), Value::Ref(RefValue::Key(key("goblin"))));
    let mut drop_row = Record::new();
    drop_row.insert(
        "item_id".into(),
        Value::Ref(RefValue::Key(key("iron_sword"))),
    );
    drop_row.insert("min_amount".into(), Value::Int(1));
    drop_row.insert("max_amount".into(), Value::Int(1));
    drop_row.insert("rate".into(), Value::Int(1000));
    drop.insert("drops".into(), Value::List(vec![Value::Struct(drop_row)]));
    project.set_attached("drops", &key("goblin"), vec![drop]);
    let mut twin_drop = blank_record(&drops_schema);
    twin_drop.insert("npc_id".into(), Value::Ref(RefValue::Key(key("twin_a"))));
    let mut twin_drop_row = Record::new();
    twin_drop_row.insert(
        "item_id".into(),
        Value::Ref(RefValue::Key(key("iron_sword"))),
    );
    twin_drop_row.insert("min_amount".into(), Value::Int(1));
    twin_drop_row.insert("max_amount".into(), Value::Int(1));
    twin_drop_row.insert("rate".into(), Value::Int(1000));
    twin_drop.insert(
        "drops".into(),
        Value::List(vec![Value::Struct(twin_drop_row)]),
    );
    project.set_attached("drops", &key("twin_a"), vec![twin_drop]);
    let talk_schema = project.schema("talk").unwrap().clone();
    let mut talk = blank_record(&talk_schema);
    talk.insert("npc_id".into(), Value::Ref(RefValue::Key(key("goblin"))));
    talk.insert("rate".into(), Value::Int(50));
    let mut message = Record::new();
    message.insert("message".into(), Value::Str("Hello traveler".into()));
    talk.insert("messages".into(), Value::List(vec![Value::Struct(message)]));
    project.set_attached("talk", &key("goblin"), vec![talk]);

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
            "side-by-side labeled fields: {:#?}",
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
            .filter(|row| row.label.starts_with("Trade:"))
            .collect();
        assert!(
            trade_rows.len() >= 3,
            "nested trade rows compared by item reference: {:#?}",
            compare.rows
        );
        assert!(
            trade_rows.iter().any(|row| row.label == "Trade: Iron Sword"
                && row.left_value.is_some()
                && row.right_value.is_some()
                && row.differs),
            "paired Iron Sword trade differs: {trade_rows:#?}"
        );
        assert!(
            trade_rows
                .iter()
                .any(|row| row.label == "Trade: Steel Sword" && !row.differs),
            "second trade matches by item reference: {trade_rows:#?}"
        );
        let extra_right = trade_rows
            .iter()
            .find(|row| {
                row.label == "Trade: Iron Sword"
                    && row.left_value.is_none()
                    && row.right_value.is_some()
                    && row.differs
                    && row.right.contains("Player buys: 300 gold")
            })
            .unwrap_or_else(|| {
                panic!("extra trade on the right is shown with its values: {trade_rows:#?}")
            });
        assert!(
            extra_right.left.is_empty(),
            "the missing side stays empty: {extra_right:#?}"
        );
        assert!(
            extra_right.right.contains("Player sells: 120 gold"),
            "the one-side row summarizes what it holds: {extra_right:#?}"
        );
        assert!(
            compare.rows.iter().any(|row| row.label == "Player buys"
                && row.left == "100 gold"
                && row.right == "120 gold"
                && row.differs),
            "differing fields follow as one line each: {:#?}",
            compare.rows
        );
        assert!(
            !compare
                .visible
                .iter()
                .any(|&index| compare.rows[index].label == "Trade: Steel Sword"),
            "equal nested rows hidden when only differences is on"
        );
        let extra = compare
            .visible
            .iter()
            .position(|&index| {
                compare.rows[index].label == "Trade: Iron Sword"
                    && compare.rows[index].left_value.is_none()
            })
            .expect("one-side trade visible");
        let list_handle = compare.list;
        let caption = h.ui()[list_handle].item(extra).caption().to_owned();
        assert!(
            caption.starts_with("Only in South Shop"),
            "a one-side row says Only in, not Changed: {:?}",
            caption
        );
    }
    let list = selected_compare(&h).list;
    h.send(Msg::Compare(crate::msg::CompareMsg::OnlyDifferences(false)));
    let _ = h.render();
    let buy_row = selected_compare(&h)
        .visible
        .iter()
        .position(|&index| {
            selected_compare(&h).rows[index].label == "Player buys"
                && selected_compare(&h).rows[index].left == "100 gold"
        })
        .expect("differing buy field visible");
    h.ui()[list].select(Some(buy_row));
    h.send(Msg::Compare(crate::msg::CompareMsg::Select(Some(buy_row))));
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
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();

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
    let record_doc = DocKey::Record {
        table: "items".to_owned(),
        key: key("iron_sword"),
    };
    h.send(Msg::Document(DocumentMsg::Open(record_doc.clone())));
    let _ = h.render();
    h.send(Msg::Compare(crate::msg::CompareMsg::PickFromDocument(
        record_doc,
    )));
    let _ = h.render();
    assert!(h.app().compare_pick.is_some(), "record menu opens picker");
}

#[test]
fn r6_compare_reference_pairing_extra_trade_copies_in_place_one_undo() {
    let (mut h, _temp, _hooks) = open_compare_project("pairing");
    h.send(Msg::Document(DocumentMsg::Open(compare_key(
        "shops",
        "front_left",
        "front_right",
    ))));
    let _ = h.render();
    let _ = h.render();
    {
        let compare = selected_compare(&h);
        assert_eq!(
            compare.summary_text_for_test(),
            "1 difference",
            "one extra trade in front is exactly one difference: {:#?}",
            compare.rows
        );
        let diff_rows: Vec<_> = compare
            .rows
            .iter()
            .filter(|row| {
                row.differs
                    && !matches!(
                        row.copy,
                        crate::compare_doc::CompareCopy::NestedField { .. }
                            | crate::compare_doc::CompareCopy::AttachedField { .. }
                    )
            })
            .collect();
        assert_eq!(
            diff_rows.len(),
            1,
            "only the extra trade differs: {diff_rows:#?}"
        );
        assert!(diff_rows[0].label.contains("Bronze Dagger"));
        assert!(diff_rows[0].left_value.is_none() && diff_rows[0].right_value.is_some());
        let list_handle = compare.list;
        assert!(
            h.ui()[list_handle]
                .item(0)
                .caption()
                .starts_with("Only in ")
        );
    }
    let list = selected_compare(&h).list;
    h.ui()[list].select(Some(0));
    h.send(Msg::Compare(crate::msg::CompareMsg::Select(Some(0))));
    h.send(Msg::Compare(crate::msg::CompareMsg::Copy {
        from: crate::msg::CompareSide::Right,
        group: false,
    }));
    let _ = h.render();
    {
        let project = &h.app().open.as_ref().unwrap().project;
        let left = &project.tables["shops"][&key("front_left")];
        let Some(Value::List(trades)) = left.get("trades") else {
            panic!("trades");
        };
        assert_eq!(trades.len(), 3);
        let Some(Value::Struct(first)) = trades.first() else {
            panic!("first trade");
        };
        assert_eq!(
            first.get("item_id"),
            Some(&Value::Ref(RefValue::Key(key("bronze_dagger")))),
            "copied row goes at the same place before Iron Sword"
        );
    }
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    {
        let project = &h.app().open.as_ref().unwrap().project;
        let left = &project.tables["shops"][&key("front_left")];
        let Some(Value::List(trades)) = left.get("trades") else {
            panic!("trades");
        };
        assert_eq!(trades.len(), 2, "one undo removes the copied row");
    }

    h.send(Msg::Document(DocumentMsg::Open(compare_key(
        "shops",
        "tail_left",
        "tail_right",
    ))));
    let _ = h.render();
    let _ = h.render();
    let list = selected_compare(&h).list;
    let row = selected_compare(&h)
        .visible
        .iter()
        .position(|&index| selected_compare(&h).rows[index].differs)
        .expect("tail extra row visible");
    h.ui()[list].select(Some(row));
    h.send(Msg::Compare(crate::msg::CompareMsg::Select(Some(row))));
    h.send(Msg::Compare(crate::msg::CompareMsg::Copy {
        from: crate::msg::CompareSide::Right,
        group: false,
    }));
    let _ = h.render();
    {
        let project = &h.app().open.as_ref().unwrap().project;
        let left = &project.tables["shops"][&key("tail_left")];
        let Some(Value::List(trades)) = left.get("trades") else {
            panic!("trades");
        };
        assert_eq!(trades.len(), 3);
        let Some(Value::Struct(last)) = trades.last() else {
            panic!("last trade");
        };
        assert_eq!(
            last.get("item_id"),
            Some(&Value::Ref(RefValue::Key(key("bronze_dagger"))))
        );
    }
}

#[test]
fn r6_compare_group_copy_keeps_name_and_skips_missing_source() {
    let (mut h, _temp, _hooks) = open_compare_project("group");
    h.send(Msg::Document(DocumentMsg::Open(compare_key(
        "items",
        "iron_sword",
        "steel_sword",
    ))));
    let _ = h.render();
    h.send(Msg::Compare(crate::msg::CompareMsg::OnlyDifferences(false)));
    let _ = h.render();
    let list = selected_compare(&h).list;
    let name_row = selected_compare(&h)
        .visible
        .iter()
        .position(|&index| selected_compare(&h).rows[index].label == "Name")
        .expect("Name row");
    h.ui()[list].select(Some(name_row));
    h.send(Msg::Compare(crate::msg::CompareMsg::Select(Some(name_row))));
    h.send(Msg::Compare(crate::msg::CompareMsg::Copy {
        from: crate::msg::CompareSide::Left,
        group: true,
    }));
    let _ = h.render();
    let project = &h.app().open.as_ref().unwrap().project;
    let right = &project.tables["items"][&key("steel_sword")];
    assert_eq!(
        right.get("name"),
        Some(&Value::Str("Steel Sword".into())),
        "group copy never overwrites the name"
    );
    assert_eq!(
        right.get("graphic_id"),
        Some(&Value::Int(1)),
        "other fields in General copied"
    );
    assert!(h.app().project_undo.can_undo());
}

#[test]
fn r6_compare_attached_copy_creates_missing_table_in_one_undo() {
    let (mut h, _temp, _hooks) = open_compare_project("attached");
    h.send(Msg::Document(DocumentMsg::Open(compare_key(
        "npcs", "goblin", "slime",
    ))));
    let _ = h.render();
    let _ = h.render();
    for table in ["drops", "talk"] {
        let list = selected_compare(&h).list;
        let copy = selected_compare(&h);
        let row = copy
            .visible
            .iter()
            .position(|&index| {
                matches!(&copy.rows[index].copy, crate::compare_doc::CompareCopy::AttachedRow { table: t, .. } if t == table)
            })
            .unwrap_or_else(|| panic!("{table} row visible: {:#?}", copy.rows));
        h.ui()[list].select(Some(row));
        h.send(Msg::Compare(crate::msg::CompareMsg::Select(Some(row))));
        h.send(Msg::Compare(crate::msg::CompareMsg::Copy {
            from: crate::msg::CompareSide::Left,
            group: false,
        }));
        let _ = h.render();
        {
            let project = &h.app().open.as_ref().unwrap().project;
            let created = project
                .attached
                .get(table)
                .and_then(|owners| owners.get(&key("slime")))
                .cloned()
                .unwrap_or_default();
            assert_eq!(created.len(), 1, "{table} created on target NPC");
        }
        h.send(Msg::Menu(MenuMsg::Undo));
        let _ = h.render();
        {
            let project = &h.app().open.as_ref().unwrap().project;
            let after = project
                .attached
                .get(table)
                .and_then(|owners| owners.get(&key("slime")))
                .cloned()
                .unwrap_or_default();
            assert!(
                after.is_empty(),
                "{table} copy undone in one step: {after:?}"
            );
        }
    }
}

#[test]
fn r6_compare_only_differences_weight_and_button_labels() {
    let (mut h, _temp, _hooks) = open_compare_project("weight");
    h.send(Msg::Document(DocumentMsg::Open(compare_key(
        "items",
        "iron_sword",
        "steel_sword",
    ))));
    let _ = h.render();
    let (list, group_to_right, group_to_left, copy_to_right, copy_to_left) = {
        let compare = selected_compare(&h);
        (
            compare.list,
            compare.group_to_right,
            compare.group_to_left,
            compare.copy_to_right,
            compare.copy_to_left,
        )
    };
    assert_eq!(h.ui()[group_to_right].caption(), "Copy Group Right");
    assert_eq!(h.ui()[group_to_left].caption(), "Copy Group Left");
    let first = selected_compare(&h).visible[0];
    let item_on = h.ui()[list].item(0);
    assert!(
        format!("{item_on:?}").contains("bold: false"),
        "only differences rows are normal weight: {item_on:?}"
    );
    assert!(selected_compare(&h).rows[first].differs);
    h.send(Msg::Compare(crate::msg::CompareMsg::OnlyDifferences(false)));
    let _ = h.render();
    let diff = selected_compare(&h)
        .visible
        .iter()
        .position(|&index| selected_compare(&h).rows[index].differs)
        .expect("differing row");
    let item_off = h.ui()[list].item(diff);
    assert!(
        format!("{item_off:?}").contains("bold: true"),
        "differing rows are bold when all fields show: {item_off:?}"
    );
    h.ui()[list].select(None);
    h.send(Msg::Compare(crate::msg::CompareMsg::Select(None)));
    let _ = h.render();
    assert!(!h.ui()[copy_to_right].is_enabled());
    assert!(!h.ui()[copy_to_left].is_enabled());
    assert!(!h.ui()[group_to_right].is_enabled());
    assert!(!h.ui()[group_to_left].is_enabled());
}

#[test]
fn r6_compare_same_name_records_told_apart_and_one_side_summary() {
    let (mut h, _temp, _hooks) = open_compare_project("same-name");
    let doc_key = compare_key("npcs", "twin_a", "twin_b");
    h.send(Msg::Document(DocumentMsg::Open(doc_key.clone())));
    let _ = h.render();
    let _ = h.render();
    let expected_left = crate::display::compare_side_name(
        &h.app().open.as_ref().expect("open").project,
        "npcs",
        &key("twin_a"),
    );
    let expected_right = crate::display::compare_side_name(
        &h.app().open.as_ref().expect("open").project,
        "npcs",
        &key("twin_b"),
    );
    assert!(expected_left.contains("Twin Guard") && expected_left.contains("Aggressive"));
    assert!(expected_right.contains("Twin Guard") && expected_right.contains("Passive"));
    let title = document_title(
        h.app().open.as_ref().map(|open| open.project.as_ref()),
        &doc_key,
    );
    assert_eq!(
        title,
        format!("Compare: {expected_left} and {expected_right}")
    );
    {
        let compare = selected_compare(&h);
        assert_eq!(compare.left_name, expected_left);
        assert_eq!(compare.right_name, expected_right);
        let list = compare.list;
        let extra = compare
            .visible
            .iter()
            .position(|&index| {
                matches!(
                    compare.rows[index].copy,
                    crate::compare_doc::CompareCopy::AttachedRow { .. }
                )
            })
            .expect("one-side drop row visible");
        let row = &compare.rows[compare.visible[extra]];
        assert!(row.right.is_empty(), "missing side stays empty: {row:#?}");
        assert!(
            row.left.contains("Drops: 1 entry"),
            "existing side summarizes its attached record: {row:#?}"
        );
        let caption = h.ui()[list].item(extra).caption().to_owned();
        assert!(
            caption.contains(&format!("Only in {expected_left}")),
            "Only in names the disambiguated side: {caption:?}"
        );
    }
    // The column headings carry the same disambiguated names.
    let list = selected_compare(&h).list;
    let headers: Vec<String> = h.ui()[list]
        .columns()
        .iter()
        .map(|column| column.caption().to_owned())
        .collect();
    assert!(
        headers.contains(&expected_left) && headers.contains(&expected_right),
        "heads tell same-named records apart: {headers:?}"
    );
}

#[test]
fn r5_compare_only_in_column_fits_the_disambiguated_names_at_1024() {
    let temp = compare_project();
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
    let deadline = Instant::now() + Duration::from_secs(60);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "project load timed out");
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
    let form = h.app().form;
    h.ui().set_form_size(form, 1024, 768);
    maximize_main_form(&mut h);
    let _ = h.render();
    h.send(Msg::Document(DocumentMsg::Open(compare_key(
        "shops",
        "front_left",
        "front_right",
    ))));
    let _ = h.render();
    let _ = h.render();
    let compare = selected_compare(&h);
    let list = compare.list;
    let status_text = compare
        .visible
        .iter()
        .map(|&index| &compare.rows[index])
        .find_map(
            |row| match (row.left_value.is_some(), row.right_value.is_some()) {
                (false, true) => Some(format!("Only in {}", compare.right_name)),
                (true, false) => Some(format!("Only in {}", compare.left_name)),
                _ => None,
            },
        )
        .expect("a one-sided comparison row");
    assert!(
        status_text.contains("Front Shop") && status_text.contains(" of 2"),
        "the fixture disambiguates the equal shop names: {status_text:?}"
    );
    let needed = h.ui().text_size(&status_text, false).width + 12;
    let first_width = h.ui()[list].columns()[0].get_width();
    assert!(
        first_width >= needed,
        "the Difference column takes the width its status text needs at 1024: {first_width} px for {needed} px {status_text:?}"
    );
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

        h.send(Msg::Document(DocumentMsg::Open(compare_key(
            "shops",
            "front_left",
            "front_right",
        ))));
        let _ = h.render();
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("r6-compare-extra-trade-{label}.png"));
    }
}
