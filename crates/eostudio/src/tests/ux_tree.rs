//! UI/UX review regression tests for the Project tree, record lifecycle,
//! "Go to" and graphics library management.

use super::harness::*;

use bevel::{DroppedFile, ModalResult};
use eostudio_egf::bitmap::Rgba8Image;
use eostudio_egf::png::encode_png;

use crate::msg::{StringsMsg, TreeAction, TreeMsg};

fn settle(h: &mut Harness<App>) {
    let _ = h.render();
    let _ = h.render();
}

fn open_app(label: &str, width: i32, height: i32) -> Option<(Harness<App>, TempDir, TestHooks)> {
    let server = eostudio_testdata::server()?;
    let client_dir = eostudio_testdata::client()?;
    let temp = TempDir::new(label);
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config");
    import_test_project_with_client(&server, &client_dir, &project_dir);
    let hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(width as u32, height as u32).expect("a GPU adapter");
    let deadline = Instant::now() + Duration::from_secs(60);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "project load timed out");
        let _ = h.wait_for_message(Duration::from_millis(100));
    }
    let form = h.app().form;
    h.ui().set_form_size(form, width, height);
    settle(&mut h);
    Some((h, temp, hooks))
}

fn shot(h: &mut Harness<App>, name: &str) {
    settle(h);
    save_app_screenshot(h, &format!("ux-tree-{name}.png"));
}

fn close_menus(h: &mut Harness<App>) {
    m47_v1_close_menus(h);
}

fn menu_captions(h: &Harness<App>) -> Vec<String> {
    h.menu_items()
        .into_iter()
        .map(|(caption, _)| caption.replace('&', ""))
        .collect()
}

fn tree_node_key(h: &mut Harness<App>, key: &str) -> Option<bevel::NodeId> {
    let tree = h.app().project_tree;
    h.ui()[tree].find(key)
}

fn tree_caption(h: &mut Harness<App>, key: &str) -> Option<String> {
    let tree = h.app().project_tree;
    tree_node_key(h, key).and_then(|node| h.ui()[tree].caption(node).map(str::to_owned))
}

fn tree_detail(h: &mut Harness<App>, key: &str) -> Option<String> {
    let tree = h.app().project_tree;
    tree_node_key(h, key).and_then(|node| h.ui()[tree].detail(node).map(str::to_owned))
}

fn tree_tooltip(h: &mut Harness<App>, key: &str) -> Option<String> {
    let node = tree_node_key(h, key)?;
    h.app()
        .tree
        .tooltip_for_node(node)
        .map(|tooltip| tooltip.lines().join("\n"))
}

fn status_text(h: &mut Harness<App>) -> String {
    let status = h.app().status;
    h.ui()[status].text(0).unwrap_or("").to_owned()
}

fn make_png(width: u32, height: u32, color: [u8; 4]) -> Vec<u8> {
    let image = Rgba8Image::new(width, height, color.repeat((width * height) as usize))
        .expect("test image");
    encode_png(&image).expect("encode test PNG")
}

fn first_table_key(project: &Project, table: &str) -> Key {
    let mut keys: Vec<&Key> = project.tables[table].keys().collect();
    keys.sort_by(|left, right| left.as_str().cmp(right.as_str()));
    keys.first().copied().expect("at least one record").clone()
}

fn first_named_record(project: &Project, table: &str) -> (Key, String) {
    let schema = project.schema(table).expect("schema");
    let name_field = schema
        .fields
        .iter()
        .find(|field| field.role(&Role::Name))
        .expect("name field");
    for (key, record) in &project.tables[table] {
        if let Some(Value::Str(name)) = record.get(&name_field.name)
            && !name.trim().is_empty()
        {
            return (key.clone(), name.clone());
        }
    }
    let key = first_table_key(project, table);
    (
        key.clone(),
        eostudio_core::edit::record_display_name(project, table, &key),
    )
}

fn open_doc(h: &mut Harness<App>, doc: DocKey) {
    h.send(Msg::Document(DocumentMsg::Open(doc)));
    settle(h);
}

fn tree_expand(h: &mut Harness<App>, table: &str) {
    let node = tree_node_key(h, &format!("table:{table}")).expect("table node");
    h.send(Msg::Tree(TreeMsg::Expand(node)));
    settle(h);
}

fn find_dialog_button(h: &mut Harness<App>, caption: &str) -> Option<Handle<bevel::Button<Msg>>> {
    let buttons = h.widgets::<bevel::Button<Msg>>();
    let ui = h.ui();
    buttons.into_iter().find(|button| {
        ui[*button].caption().replace('&', "") == caption && ui.widget_rect(*button).is_some()
    })
}

// ---------------------------------------------------------------------------
// Screenshots at 1024x768 and 1920x1080
// ---------------------------------------------------------------------------

fn review_shots(h: &mut Harness<App>, suffix: &str) {
    // Expanded tree with the filter hint and plain row names (no #id suffix).
    tree_expand(h, "items");
    w2_settle_thumbs(h);
    shot(h, &format!("{suffix}-tree"));
    let filter = h.app().tree.filter_edit();
    assert!(
        h.ui()[filter].hint_text().contains("Filter"),
        "the filter box has hint text"
    );
    assert_eq!(
        h.ui()[filter].placeholder_text(),
        "Filter\u{2026}",
        "the empty filter box shows its cue banner"
    );

    // Filter in use: rows across sections, no raw ids.
    m47_v1_tree_set_filter(h, "potion");
    shot(h, &format!("{suffix}-filter"));
    m47_v1_tree_clear_filter(h);

    // Record context menu with title case, ellipses and shortcuts.
    m47_v1_tree_set_filter(h, "gold");
    let tree = h.app().project_tree;
    if let Some(node) = h.ui()[tree].find("record:items:gold")
        && let Some(point) = m47_v1_tree_point(h, node)
    {
        h.right_click(point);
        settle(h);
        shot(h, &format!("{suffix}-item-menu"));
        close_menus(h);
    }
    m47_v1_tree_clear_filter(h);

    // Table node context menu.
    let tree = h.app().project_tree;
    if let Some(node) = h.ui()[tree].find("table:items")
        && let Some(point) = m47_v1_tree_point(h, node)
    {
        h.right_click(point);
        settle(h);
        shot(h, &format!("{suffix}-table-menu"));
        close_menus(h);
    }

    // Go to popup over records and maps.
    h.press_key(InputKey::Char(','), Modifiers::CTRL);
    h.type_text("potion");
    settle(h);
    shot(h, &format!("{suffix}-goto"));
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(h);

    // Graphics browser with resource actions.
    m47_v1_close_all_docs(h);
    let _ = m47_v1_open_gfx(h, "gfx024");
    w2_settle_thumbs(h);
    shot(h, &format!("{suffix}-graphics"));
}

#[test]
fn ux_tree_review_screenshots() {
    if eostudio_testdata::server().is_none() || eostudio_testdata::client().is_none() {
        eprintln!("skipping ux_tree_review_screenshots: test data is missing");
        return;
    }
    for (width, height, suffix) in [(1024, 768, "1024"), (1920, 1080, "1920")] {
        let Some((mut h, _temp, _hooks)) =
            open_app(&format!("ux-tree-shots-{suffix}"), width, height)
        else {
            eprintln!("skipping ux_tree_review_screenshots {suffix}: test data is missing");
            return;
        };
        review_shots(&mut h, suffix);
    }
}

// ---------------------------------------------------------------------------
// Filter hint, tooltips and no raw ids / keys
// ---------------------------------------------------------------------------

#[test]
fn ux_tree_no_raw_ids_plain_captions_and_tooltips() {
    let Some((mut h, _temp, _hooks)) = open_app("ux-tree-ids", 1100, 720) else {
        eprintln!("skipping ux_tree_no_raw_ids_plain_captions_and_tooltips: test data is missing");
        return;
    };
    let filter = h.app().tree.filter_edit();
    assert_eq!(
        h.ui()[filter].hint_text(),
        "Filter records, maps and files",
        "the project tree filter keeps its tooltip"
    );
    assert_eq!(
        h.ui()[filter].placeholder_text(),
        "Filter\u{2026}",
        "the project tree filter shows a cue banner inside the empty box"
    );
    assert!(
        h.find::<Label>("Filter records, maps and files").is_none(),
        "the old caption workaround under the filter box is gone"
    );

    // Every record table expands and shows plain names without #id suffix;
    // the locked id stays in the tooltip.
    for table in [
        "items",
        "npcs",
        "spells",
        "classes",
        "shops",
        "inns",
        "skill_masters",
    ] {
        tree_expand(&mut h, table);
        let tree = h.app().project_tree;
        let root = h.ui()[tree]
            .find(&format!("table:{table}"))
            .expect("table root");
        let children = h.ui()[tree]
            .children(root)
            .expect("expanded table children")
            .to_vec();
        assert!(!children.is_empty(), "{table} has rows");
        let first_key = h.ui()[tree].key(children[0]).expect("row key").to_owned();
        let mut caption_counts = std::collections::HashMap::new();
        for child in &children {
            let caption = h.ui()[tree].caption(*child).unwrap_or("").to_owned();
            *caption_counts.entry(caption).or_insert(0usize) += 1;
        }
        for child in &children {
            let (caption, row_key, detail) = {
                let ui = h.ui();
                let tree_view = &ui[tree];
                (
                    tree_view.caption(*child).unwrap_or("").to_owned(),
                    tree_view.key(*child).unwrap_or("").to_owned(),
                    tree_view.detail(*child).unwrap_or("").to_owned(),
                )
            };
            assert!(
                !caption.ends_with(&format!(" #{}", row_key.rsplit(':').next().unwrap_or(""))),
                "{table} caption has no appended #id: {caption:?}"
            );
            let duplicate = caption_counts.get(&caption).copied().unwrap_or(0) > 1;
            if duplicate {
                assert!(!detail.is_empty(), "{table} duplicate row gets detail");
            } else {
                assert_eq!(detail, "", "{table} unique row has no detail");
            }
            assert!(
                !detail.contains('#'),
                "{table} detail has no #id: {detail:?}"
            );
        }
        let tooltip = h
            .app()
            .tree
            .tooltip_for_node(children[0])
            .expect("record tooltip");
        let text = tooltip.lines().join("\n");
        assert!(
            text.contains("ID: "),
            "{table} tooltip keeps the locked id ({first_key}): {text:?}"
        );
    }
}

#[test]
fn ux_tree_unnamed_maps_and_records_use_plain_names() {
    let Some((mut h, _temp, _hooks)) = open_app("ux-tree-unnamed", 1100, 720) else {
        eprintln!(
            "skipping ux_tree_unnamed_maps_and_records_use_plain_names: test data is missing"
        );
        return;
    };

    // New map -> clear its name -> plain caption (no raw key), duplicate ->
    // "Unnamed map copy", rename key to map_0002 -> "Unnamed map 2".
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::New,
        node_key: "table:maps".to_owned(),
    }));
    settle(&mut h);
    assert!(h.app().new_map_dialog.is_some(), "New Map dialog opens");
    h.send(Msg::Tree(TreeMsg::NewMapResult(ModalResult::Ok)));
    settle(&mut h);
    let map_key = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .map_documents
        .iter()
        .find(|(key, map)| {
            let schema = h.app().open.as_ref().unwrap().project.map_schema().unwrap();
            key.as_str() == "new_map" && map_name(map, schema) == "New Map"
        })
        .map(|(key, _)| key.clone())
        .expect("new map created");
    let map_doc = DocKey::Map(map_key.clone());
    assert_eq!(
        tree_caption(&mut h, &format!("map:{}", map_key.as_str())).as_deref(),
        Some("New Map")
    );

    h.send(Msg::Map(MapMsg::HeaderEdit {
        doc: map_doc.clone(),
        path: FieldPath::new("name"),
        value: Value::Str(String::new()),
        coalesce: false,
    }));
    settle(&mut h);
    let map_node_key = format!("map:{}", map_key.as_str());
    assert_eq!(
        tree_caption(&mut h, &map_node_key).as_deref(),
        Some("Unnamed map"),
        "empty map name shows plain text, not the raw key"
    );
    let panel = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == map_doc)
        .map(|document| document.panel)
        .expect("map document open");
    assert_eq!(h.ui()[panel].title(), "Unnamed map");
    let name_edit = h
        .app()
        .properties_dock
        .as_ref()
        .and_then(|dock| {
            dock.widgets.iter().find_map(|widget| match widget {
                crate::map_edit::properties::HeaderWidget::Text { field, edit }
                    if field == "name" =>
                {
                    Some(*edit)
                }
                _ => None,
            })
        })
        .expect("Map Properties name edit");
    assert_eq!(h.ui()[name_edit].text(), "");
    assert_eq!(
        h.ui()[name_edit].placeholder_text(),
        "Unnamed map \u{2014} type a name",
        "an empty map name shows a placeholder explaining the fallback title"
    );

    // Duplicate the unnamed map: the copy is plain text, not "new_map copy".
    let before_duplicate: BTreeSet<String> = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .map_documents
        .keys()
        .map(|key| key.to_string())
        .collect();
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::Duplicate,
        node_key: map_node_key.clone(),
    }));
    settle(&mut h);
    let copy = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .map_documents
        .keys()
        .find(|key| !before_duplicate.contains(key.as_str()))
        .cloned()
        .expect("duplicated map");
    assert_eq!(
        tree_caption(&mut h, &format!("map:{}", copy.as_str())).as_deref(),
        Some("Unnamed map copy"),
        "duplicated unnamed map has a plain copy name"
    );
    let tree = h.app().project_tree;
    h.focus_widget(tree);
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert!(
        !h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .map_documents
            .contains_key(&copy)
    );

    // Existing unnamed map fallback in the test project already reads plainly.
    if h.app()
        .open
        .as_ref()
        .unwrap()
        .project
        .map_documents
        .get(&Key::new("map_0002").unwrap())
        .is_some()
    {
        assert_eq!(
            tree_caption(&mut h, "map:map_0002").as_deref(),
            Some("Unnamed map 2"),
            "existing unnamed map falls back to plain text"
        );
    }

    // Rename the key to map_9001: unnamed map 9001, never the raw key.
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::RenameKey,
        node_key: map_node_key.clone(),
    }));
    settle(&mut h);
    h.send(Msg::Tree(TreeMsg::RenameKeyText("map_9001".to_owned())));
    h.send(Msg::Tree(TreeMsg::RenameKeyResult(ModalResult::Ok)));
    settle(&mut h);
    let renamed_key = Key::new("map_9001").unwrap();
    assert_eq!(
        tree_caption(&mut h, "map:map_9001").as_deref(),
        Some("Unnamed map 9001")
    );
    let tooltip = tree_tooltip(&mut h, "map:map_9001").expect("map tooltip");
    assert!(tooltip.starts_with("Unnamed map 9001\n"), "{tooltip:?}");
    assert!(!tooltip.contains("Unnamed map (map_"), "{tooltip:?}");
    let map_doc = DocKey::Map(renamed_key);
    let panel = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == map_doc)
        .map(|document| document.panel)
        .expect("renamed map document open");
    assert_eq!(h.ui()[panel].title(), "Unnamed map 9001");

    // New unnamed record: caption is plain, not the generated item_0491 key,
    // and the status bar reports the created name rather than a raw path.
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::New,
        node_key: "table:items".to_owned(),
    }));
    settle(&mut h);
    let new_item = h.app().open.as_ref().unwrap().project.tables["items"]
        .keys()
        .find(|key| key.as_str().starts_with("item_"))
        .cloned()
        .expect("new item key");
    let new_node = format!("record:items:{}", new_item.as_str());
    let new_caption = tree_caption(&mut h, &new_node).expect("new item row");
    assert!(
        new_caption.starts_with("Unnamed item "),
        "new record caption is plain: {new_caption:?}"
    );
    assert!(!new_caption.contains(new_item.as_str()));
    assert_eq!(tree_detail(&mut h, &new_node).as_deref(), Some(""));
    let status = status_text(&mut h);
    assert!(
        status.starts_with("Created Unnamed item "),
        "created feedback uses the display name: {status:?}"
    );
    assert!(
        !status.contains("items/"),
        "no raw path in status: {status:?}"
    );
}

// ---------------------------------------------------------------------------
// Keyboard, scroll preservation, filter speed and context menus
// ---------------------------------------------------------------------------

#[test]
fn ux_tree_keyboard_scroll_filter_and_context_menus() {
    let Some((mut h, _temp, _hooks)) = open_app("ux-tree-keys", 1100, 720) else {
        eprintln!(
            "skipping ux_tree_keyboard_scroll_filter_and_context_menus: test data is missing"
        );
        return;
    };
    let project = h.app().open.as_ref().unwrap().project.clone();
    let item_count = project.tables["items"].len();
    let tree = h.app().project_tree;

    // Right expands Items quickly, Down moves into the rows, Enter opens.
    let items = h.ui()[tree].find("table:items").expect("Items root");
    h.ui()[tree].select(Some(items));
    h.focus_widget(tree);
    let started = Instant::now();
    h.press_key(InputKey::Right, Modifiers::NONE);
    settle(&mut h);
    let expand_ms = started.elapsed().as_secs_f64() * 1000.0;
    eprintln!("project tree expand Items ({item_count} rows): {expand_ms:.1} ms");
    assert!(
        expand_ms < 1500.0,
        "expanding Items stays responsive: {expand_ms:.1} ms"
    );
    let tree = h.app().project_tree;
    let children = h.ui()[tree]
        .children(items)
        .expect("Items children materialised")
        .to_vec();
    assert_eq!(children.len(), item_count);
    h.press_key(InputKey::Down, Modifiers::NONE);
    let _ = h.render();
    let selected = h.ui()[tree]
        .selection()
        .and_then(|node| h.ui()[tree].key(node).map(str::to_owned))
        .expect("Down selects the first item row");
    assert_eq!(selected, "record:items:gold");
    h.press_key(InputKey::Enter, Modifiers::NONE);
    settle(&mut h);
    assert!(
        h.app().documents.iter().any(|document| document.key
            == DocKey::Record {
                table: "items".to_owned(),
                key: Key::new("gold").unwrap(),
            }),
        "Enter opens the selected record"
    );
    m47_v1_close_all_docs(&mut h);
    settle(&mut h);

    // Scroll down and edit a visible record's display name: caption and tab
    // title update live and the tree keeps its scroll position.
    let tree = h.app().project_tree;
    let rect = h.widget_rect(tree).expect("tree visible");
    h.wheel(
        Point::new(rect.x + rect.width / 2, rect.y + rect.height / 2),
        -6,
    );
    settle(&mut h);
    let top = h.ui()[tree].top_row();
    assert!(top > 0, "wheel scrolls the tree");
    let visible = h.ui()[tree].visible_nodes();
    let target = visible
        .get((top + 2).min(visible.len() - 1))
        .copied()
        .expect("visible row after scroll");
    let target_key = h.ui()[tree].key(target).expect("row key").to_owned();
    let (table, key) = target_key
        .strip_prefix("record:")
        .and_then(|rest| rest.split_once(':'))
        .expect("record row");
    let table = table.to_owned();
    let key = Key::new(key).unwrap();
    h.ui()[tree].select(Some(target));
    let doc = DocKey::Record {
        table: table.clone(),
        key: key.clone(),
    };
    open_doc(&mut h, doc.clone());
    let tree_handle = h.app().project_tree;
    let top_before_edit = h.ui()[tree_handle].top_row();
    let old_name = eostudio_core::edit::record_display_name(
        &h.app().open.as_ref().unwrap().project,
        &table,
        &key,
    );
    h.send(Msg::Editor(EditorMsg::Str {
        doc: doc.clone(),
        path: FieldPath::new("name"),
        value: "Scrolled Item".to_owned(),
        coalesce: false,
    }));
    settle(&mut h);
    assert_eq!(
        h.ui()[tree_handle].top_row(),
        top_before_edit,
        "renaming a display name keeps the tree scroll position"
    );
    assert_eq!(
        tree_caption(&mut h, &target_key).as_deref(),
        Some("Scrolled Item"),
        "tree caption follows the display name edit"
    );
    let panel = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .map(|document| document.panel)
        .expect("record panel");
    assert_eq!(
        h.ui()[panel].title(),
        "Scrolled Item",
        "tab title follows the display name edit"
    );

    // Undo from the editor field reverts both the tree caption and tab title.
    let name_edit = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .and_then(|editor| match editor.fields.get(&FieldPath::new("name")) {
            Some(FieldBinding::Str { widget }) => Some(*widget),
            _ => None,
        })
        .expect("name field binding");
    h.focus_widget(name_edit);
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert_eq!(
        tree_caption(&mut h, &target_key).as_deref(),
        Some(old_name.as_str())
    );
    assert_eq!(h.ui()[panel].title(), old_name);
    assert_eq!(
        h.ui()[tree_handle].top_row(),
        top_before_edit,
        "undo keeps the tree scroll position"
    );
    m47_v1_close_all_docs(&mut h);
    settle(&mut h);

    // Expanding another big section via context action keeps scroll position.
    let tree = h.app().project_tree;
    let top_before_expand = h.ui()[tree].top_row();
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::ExpandAll,
        node_key: "table:npcs".to_owned(),
    }));
    settle(&mut h);
    assert_eq!(
        h.ui()[tree_handle].top_row(),
        top_before_expand,
        "expanding another section keeps the scroll position"
    );

    // Filter performance and clearing restores scroll/top safely.
    h.send(Msg::Tree(TreeMsg::FilterChanged("wooden".to_owned())));
    settle(&mut h);
    let filter_us = h.app().tree.last_filter_us();
    eprintln!("project tree filter 'wooden': {filter_us} us");
    assert!(filter_us < 250_000, "filter stays fast: {filter_us} us");
    let tree = h.app().project_tree;
    let visible_keys: Vec<String> = h.ui()[tree]
        .visible_nodes()
        .iter()
        .filter_map(|node| h.ui()[tree].key(*node).map(str::to_owned))
        .collect();
    assert!(visible_keys.contains(&"record:items:wooden_protector".to_owned()));
    let filtered_details: Vec<String> = h.ui()[tree]
        .visible_nodes()
        .iter()
        .map(|node| h.ui()[tree].detail(*node).unwrap_or("").to_owned())
        .collect();
    assert!(
        filtered_details.iter().any(|detail| !detail.is_empty()),
        "duplicate names keep their detail while filtered: {filtered_details:?}"
    );
    assert!(
        filtered_details.iter().all(|detail| !detail.contains('#')),
        "no raw #id details in filtered rows: {filtered_details:?}"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);
    assert_eq!(h.app().tree.filter_text(), "");

    // Context menus on every node type: right actions, ellipses, shortcuts
    // are covered by the screenshot; captions are checked here.
    h.send(Msg::Tree(TreeMsg::FilterChanged("gold".to_owned())));
    settle(&mut h);
    let tree = h.app().project_tree;
    let rect = h.widget_rect(tree).expect("tree visible");
    h.wheel(
        Point::new(rect.x + rect.width / 2, rect.y + rect.height / 2),
        100,
    );
    settle(&mut h);
    let tree = h.app().project_tree;
    let gold = h.ui()[tree]
        .find("record:items:gold")
        .expect("gold node visible");
    let point = m47_v1_tree_point(&mut h, gold).expect("gold point");
    h.right_click(point);
    settle(&mut h);
    let captions = menu_captions(&h);
    for expected in [
        "Open",
        "Git History",
        "New Item",
        "Duplicate",
        "Rename File Key…",
        "Delete…",
        "Copy Key",
    ] {
        assert!(
            captions.iter().any(|caption| caption == expected),
            "item menu has {expected:?}: {captions:?}"
        );
    }
    assert!(
        !captions.iter().any(|caption| caption.contains("Simulate")),
        "item menu has no simulator entry: {captions:?}"
    );
    assert!(
        captions.iter().position(|c| c == "Rename File Key…")
            < captions.iter().position(|c| c == "Delete…"),
        "Rename precedes Delete: {captions:?}"
    );
    close_menus(&mut h);
    h.send(Msg::Tree(TreeMsg::FilterChanged(String::new())));
    settle(&mut h);

    // Table node menu.
    let tree = h.app().project_tree;
    let table_node = h.ui()[tree].find("table:items").expect("items node");
    let point = m47_v1_tree_point(&mut h, table_node).expect("items point");
    h.right_click(point);
    settle(&mut h);
    let captions = menu_captions(&h);
    assert_eq!(
        captions,
        [
            "New Item",
            "Edit Multiple Items\u{2026}",
            "Expand All",
            "Collapse All"
        ],
        "table menu"
    );
    close_menus(&mut h);

    // Graphics library menu: Rename Library… (no Duplicate/Delete).
    h.send(Msg::Tree(TreeMsg::FilterChanged("gfx021".to_owned())));
    settle(&mut h);
    let tree = h.app().project_tree;
    let gfx_node = h.ui()[tree].find("gfx:gfx021").expect("gfx node");
    h.ui()[tree].select(Some(gfx_node));
    settle(&mut h);
    let point = m47_v1_tree_point(&mut h, gfx_node).expect("gfx point");
    h.right_click(point);
    settle(&mut h);
    let captions = menu_captions(&h);
    assert!(
        captions.contains(&"Rename Library…".to_owned()),
        "{captions:?}"
    );
    assert!(!captions.contains(&"Duplicate".to_owned()), "{captions:?}");
    close_menus(&mut h);
    // F2 on a graphics library opens the rename dialog.
    h.focus_widget(tree);
    h.ui()[tree].select(Some(gfx_node));
    h.press_key(InputKey::F(2), Modifiers::NONE);
    settle(&mut h);
    assert!(h.app().rename_gfx_number.is_some(), "F2 renames a library");
    let cancel = find_dialog_button(&mut h, "Cancel").expect("Cancel button");
    h.click_widget(cancel);
    settle(&mut h);
    assert!(h.app().rename_gfx_number.is_none());

    // Help page menu.
    let help_file = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .client_files
        .keys()
        .find(|path| path.starts_with("help/") && path.ends_with(".txt"))
        .cloned()
        .expect("a help page");
    let help_filter = help_file
        .strip_prefix("help/")
        .and_then(|rest| rest.strip_suffix(".txt"))
        .unwrap_or("help")
        .to_owned();
    h.send(Msg::Tree(TreeMsg::FilterChanged(help_filter)));
    settle(&mut h);
    let tree = h.app().project_tree;
    let help_node = h.ui()[tree]
        .find(&format!("help:{help_file}"))
        .expect("help node");
    let rect = h.widget_rect(tree).expect("tree visible");
    h.wheel(
        Point::new(rect.x + rect.width / 2, rect.y + rect.height / 2),
        100,
    );
    settle(&mut h);
    let point = m47_v1_tree_point(&mut h, help_node).expect("help point");
    h.right_click(point);
    settle(&mut h);
    let captions = menu_captions(&h);
    for expected in [
        "Open",
        "Git History",
        "New Help Page…",
        "Rename File Key…",
        "Delete…",
        "Copy Key",
    ] {
        assert!(
            captions.iter().any(|caption| caption == expected),
            "help menu has {expected:?}: {captions:?}"
        );
    }
    close_menus(&mut h);
    h.send(Msg::Tree(TreeMsg::FilterChanged(String::new())));
    settle(&mut h);

    // Formulas root: Open + Git History, no dead Copy Key item.
    h.send(Msg::Tree(TreeMsg::FilterChanged("formulas".to_owned())));
    settle(&mut h);
    let tree = h.app().project_tree;
    let formulas = h.ui()[tree].find("formulas").expect("formulas node");
    let point = m47_v1_tree_point(&mut h, formulas).expect("formulas point");
    h.right_click(point);
    settle(&mut h);
    let captions = menu_captions(&h);
    assert_eq!(captions, ["Open", "Git History"], "formulas menu");
    close_menus(&mut h);
}

// ---------------------------------------------------------------------------
// Record / map / quest / help / strings lifecycle and undo
// ---------------------------------------------------------------------------

#[test]
fn ux_tree_lifecycle_new_duplicate_rename_delete_undo() {
    let Some((mut h, _temp, _hooks)) = open_app("ux-tree-lifecycle", 1100, 720) else {
        eprintln!(
            "skipping ux_tree_lifecycle_new_duplicate_rename_delete_undo: test data is missing"
        );
        return;
    };

    // New record in every record category: appears selected, opens, plain
    // caption, undo removes it, redo restores it.
    for table in [
        "items",
        "npcs",
        "spells",
        "classes",
        "shops",
        "inns",
        "skill_masters",
    ] {
        let before: BTreeSet<String> = h.app().open.as_ref().unwrap().project.tables[table]
            .keys()
            .map(|key| key.to_string())
            .collect();
        h.send(Msg::Tree(TreeMsg::ContextAction {
            action: TreeAction::New,
            node_key: format!("table:{table}"),
        }));
        settle(&mut h);
        let added: Vec<String> = h.app().open.as_ref().unwrap().project.tables[table]
            .keys()
            .map(|key| key.to_string())
            .filter(|key| !before.contains(key))
            .collect();
        assert_eq!(added.len(), 1, "{table}: one new record");
        let new_key = added[0].clone();
        let node_key = format!("record:{table}:{new_key}");
        let tree_handle = h.app().project_tree;
        let selected = {
            let ui = h.ui();
            let tree = &ui[tree_handle];
            tree.selection()
                .and_then(|node| tree.key(node).map(str::to_owned))
        };
        assert_eq!(
            selected,
            Some(node_key.clone()),
            "{table}: new record is selected in the tree"
        );
        let doc_key = DocKey::Record {
            table: table.to_owned(),
            key: Key::new(&new_key).unwrap(),
        };
        assert!(
            h.app()
                .documents
                .iter()
                .any(|document| document.key == doc_key),
            "{table}: new record opens"
        );
        let caption = tree_caption(&mut h, &node_key).expect("new row caption");
        assert!(
            !caption.contains('#') && !caption.contains('_') && !caption.contains(&new_key),
            "{table}: new caption is plain: {caption:?}"
        );
        assert_eq!(tree_detail(&mut h, &node_key).as_deref(), Some(""));
        let status = status_text(&mut h);
        assert!(
            status.starts_with("Created "),
            "{table}: created feedback: {status:?}"
        );
        assert!(!status.contains('/'), "{table}: no raw path: {status:?}");

        // The new record editor has no edits of its own, so Undo removes the
        // creation even though the editor field has focus.
        h.send(Msg::Menu(MenuMsg::Undo));
        settle(&mut h);
        assert!(
            !h.app().open.as_ref().unwrap().project.tables[table]
                .keys()
                .any(|key| key.as_str() == new_key),
            "{table}: undo removes the new record"
        );
        assert!(
            !h.app()
                .documents
                .iter()
                .any(|document| document.key == doc_key),
            "{table}: undo closes the new record's document"
        );
        h.send(Msg::Menu(MenuMsg::Redo));
        settle(&mut h);
        assert!(
            h.app().open.as_ref().unwrap().project.tables[table]
                .keys()
                .any(|key| key.as_str() == new_key),
            "{table}: redo restores the new record"
        );
        h.send(Msg::Menu(MenuMsg::Undo));
        settle(&mut h);
    }

    // Duplicate an unnamed record: copy label is plain, not the raw key.
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::New,
        node_key: "table:items".to_owned(),
    }));
    settle(&mut h);
    let new_item = h.app().open.as_ref().unwrap().project.tables["items"]
        .keys()
        .find(|key| key.as_str().starts_with("item_"))
        .cloned()
        .expect("new item");
    let before_copy: BTreeSet<String> = h.app().open.as_ref().unwrap().project.tables["items"]
        .keys()
        .map(|key| key.to_string())
        .collect();
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::Duplicate,
        node_key: format!("record:items:{}", new_item.as_str()),
    }));
    settle(&mut h);
    let copy_key = h.app().open.as_ref().unwrap().project.tables["items"]
        .keys()
        .find(|key| !before_copy.contains(key.as_str()))
        .cloned()
        .expect("duplicated item");
    let copy_caption =
        tree_caption(&mut h, &format!("record:items:{}", copy_key.as_str())).unwrap();
    assert!(
        copy_caption.ends_with(" copy"),
        "copy label: {copy_caption:?}"
    );
    assert!(
        !copy_caption.contains("item_"),
        "copy label has no raw key: {copy_caption:?}"
    );
    let status = status_text(&mut h);
    assert!(status.starts_with("Duplicated as "), "{status:?}");
    assert!(!status.contains('/'), "{status:?}");
    let tree = h.app().project_tree;
    h.focus_widget(tree);
    for _ in 0..2 {
        h.send(Msg::Menu(MenuMsg::Undo));
        settle(&mut h);
    }
    assert!(!h.app().open.as_ref().unwrap().project.tables["items"].contains_key(&new_item));

    // New quest: plain caption, duplicate copies the quest name, undo.
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::New,
        node_key: "table:quests".to_owned(),
    }));
    settle(&mut h);
    assert!(h.app().new_quest_dialog.is_some());
    h.send(Msg::Tree(TreeMsg::NewQuestResult(ModalResult::Ok)));
    settle(&mut h);
    let quest_key = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .quests
        .keys()
        .find(|key| key.as_str() == "new_quest")
        .cloned()
        .expect("new quest");
    assert_eq!(
        tree_caption(&mut h, &format!("quest:{}", quest_key.as_str())).as_deref(),
        Some("New Quest")
    );
    let before_quest_copy: BTreeSet<String> = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .quests
        .keys()
        .map(|key| key.to_string())
        .collect();
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::Duplicate,
        node_key: format!("quest:{}", quest_key.as_str()),
    }));
    settle(&mut h);
    let quest_copy = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .quests
        .keys()
        .find(|key| !before_quest_copy.contains(key.as_str()))
        .cloned()
        .expect("duplicated quest");
    assert_eq!(
        tree_caption(&mut h, &format!("quest:{}", quest_copy.as_str())).as_deref(),
        Some("New Quest copy"),
        "duplicated quest gets a distinct plain name"
    );
    let tree = h.app().project_tree;
    h.focus_widget(tree);
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert!(
        !h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .quests
            .contains_key(&quest_copy)
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert!(
        !h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .quests
            .contains_key(&quest_key)
    );

    // New help page: plain humanised caption, rename/undo, delete/undo.
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::New,
        node_key: "table:help".to_owned(),
    }));
    settle(&mut h);
    h.send(Msg::Tree(TreeMsg::NewHelpText(
        "getting_started".to_owned(),
    )));
    h.send(Msg::Tree(TreeMsg::NewHelpResult(ModalResult::Ok)));
    settle(&mut h);
    let help_node = "help:help/getting_started.txt";
    assert_eq!(
        tree_caption(&mut h, help_node).as_deref(),
        Some("Getting started")
    );
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::RenameKey,
        node_key: help_node.to_owned(),
    }));
    settle(&mut h);
    h.send(Msg::Tree(TreeMsg::RenameKeyText("welcome".to_owned())));
    h.send(Msg::Tree(TreeMsg::RenameKeyResult(ModalResult::Ok)));
    settle(&mut h);
    assert_eq!(
        tree_caption(&mut h, "help:help/welcome.txt").as_deref(),
        Some("Welcome")
    );
    let tree = h.app().project_tree;
    h.focus_widget(tree);
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert_eq!(
        tree_caption(&mut h, help_node).as_deref(),
        Some("Getting started")
    );
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::Delete,
        node_key: help_node.to_owned(),
    }));
    settle(&mut h);
    assert!(h.app().delete_dialog.is_some());
    let delete_button = find_dialog_button(&mut h, "Delete").expect("Delete button");
    h.click_widget(delete_button);
    settle(&mut h);
    assert!(
        !h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .client_files
            .contains_key("help/getting_started.txt")
    );
    assert!(
        tree_node_key(&mut h, help_node).is_none(),
        "deleted help page disappears from the tree"
    );
    h.focus_widget(tree);
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .client_files
            .contains_key("help/getting_started.txt")
    );

    // Record display name edit updates the tree and tab title, and undo
    // restores both.
    let project = h.app().open.as_ref().unwrap().project.clone();
    let (item_key, old_name) = first_named_record(&project, "items");
    let item_doc = DocKey::Record {
        table: "items".to_owned(),
        key: item_key.clone(),
    };
    open_doc(&mut h, item_doc.clone());
    m47_v1_tree_set_filter(&mut h, item_key.as_str());
    let node_key = format!("record:items:{}", item_key.as_str());
    let name_edit = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == item_doc)
        .and_then(|document| document.editor.as_ref())
        .and_then(|editor| match editor.fields.get(&FieldPath::new("name")) {
            Some(FieldBinding::Str { widget }) => Some(*widget),
            _ => None,
        })
        .expect("name field");
    let new_name = format!("{old_name} Renamed");
    h.send(Msg::Editor(EditorMsg::Str {
        doc: item_doc.clone(),
        path: FieldPath::new("name"),
        value: new_name.clone(),
        coalesce: false,
    }));
    settle(&mut h);
    assert_eq!(
        tree_caption(&mut h, &node_key).as_deref(),
        Some(new_name.as_str())
    );
    let panel = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == item_doc)
        .map(|document| document.panel)
        .unwrap();
    assert_eq!(h.ui()[panel].title(), new_name);
    h.focus_widget(name_edit);
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert_eq!(
        tree_caption(&mut h, &node_key).as_deref(),
        Some(old_name.as_str())
    );
    assert_eq!(h.ui()[panel].title(), old_name);
    m47_v1_tree_clear_filter(&mut h);

    // Client strings: add/remove line with undo feedback (line-level lifecycle).
    let strings_file = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .client_files
        .keys()
        .find(|path| path.starts_with("strings/") && path.ends_with(".toml"))
        .cloned()
        .expect("strings file");
    let strings_doc = DocKey::Text(strings_file.clone());
    open_doc(&mut h, strings_doc.clone());
    let before_len = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == strings_doc)
        .and_then(|document| document.strings.as_ref())
        .map(|strings| strings.edf.lines.len())
        .expect("strings doc");
    h.send(Msg::Strings(StringsMsg::AddLine {
        doc: strings_doc.clone(),
    }));
    settle(&mut h);
    let after_add = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == strings_doc)
        .and_then(|document| document.strings.as_ref())
        .map(|strings| strings.edf.lines.len())
        .unwrap();
    assert_eq!(after_add, before_len + 1);
    let grid = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == strings_doc)
        .and_then(|document| document.strings.as_ref())
        .map(|strings| strings.grid)
        .unwrap();
    h.focus_widget(grid);
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    let after_undo = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == strings_doc)
        .and_then(|document| document.strings.as_ref())
        .map(|strings| strings.edf.lines.len())
        .unwrap();
    assert_eq!(after_undo, before_len);
}

// ---------------------------------------------------------------------------
// Go to picker and graphics management feedback
// ---------------------------------------------------------------------------

#[test]
fn ux_tree_goto_and_graphics_management() {
    let Some((mut h, temp, _hooks)) = open_app("ux-tree-goto-gfx", 1100, 720) else {
        eprintln!("skipping ux_tree_goto_and_graphics_management: test data is missing");
        return;
    };

    // Go to: entries show plain category details; only duplicate display names
    // add a disambiguator (key or map number) in the dimmed column.
    h.press_key(InputKey::Char(','), Modifiers::CTRL);
    settle(&mut h);
    assert!(h.app().search_state.open, "Ctrl+, opens Go to");
    assert!(!h.app().search_state.entries.is_empty());
    let mut counts = std::collections::HashMap::new();
    for entry in &h.app().search_state.entries {
        *counts
            .entry((entry.group.clone(), entry.lower_name.clone()))
            .or_insert(0usize) += 1;
    }
    for entry in &h.app().search_state.entries {
        if matches!(entry.group, crate::shell::search::SearchGroup::Commands) {
            assert!(
                !entry.detail.is_empty(),
                "command detail shows its shortcut or kind"
            );
            continue;
        }
        let duplicate = counts
            .get(&(entry.group.clone(), entry.lower_name.clone()))
            .copied()
            .unwrap_or(0)
            > 1;
        assert!(
            !entry.detail.contains('#'),
            "detail has no raw id: {:?}",
            entry.detail
        );
        let (kind, extra) = match entry.detail.split_once(" \u{00b7} ") {
            Some((kind, extra)) => (kind, Some(extra)),
            None => (entry.detail.as_str(), None),
        };
        assert!(
            kind.chars().all(|ch| ch.is_alphabetic() || ch == ' '),
            "Go to kind detail is plain: {:?}",
            entry.detail
        );
        if duplicate {
            assert!(
                extra.is_some_and(|extra| !extra.is_empty()),
                "duplicate display names add a disambiguator: {:?}",
                entry.detail
            );
        } else {
            assert!(
                extra.is_none(),
                "unique names keep a plain kind detail: {:?}",
                entry.detail
            );
        }
    }
    h.type_text("potion");
    settle(&mut h);
    assert!(!h.app().search_state.shown.is_empty());
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);
    assert!(!h.app().search_state.open);

    // Graphics browser: Replace keeps filter/selection; Remove keeps the
    // document open and asks first; Add selects the new entry.
    let project = h.app().open.as_ref().unwrap().project.clone();
    let entry_id = gfx_lib::group_entries("gfx003", &project.gfx_ids("gfx003"))
        .first()
        .map(|entry| entry.id)
        .expect("gfx003 entry");
    let gfx_doc = DocKey::Gfx("gfx003".to_owned());
    let _ = m47_v1_open_gfx(&mut h, "gfx003");
    w2_settle_thumbs(&mut h);
    let list = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == gfx_doc)
        .and_then(|document| document.gfx.as_ref())
        .map(|gfx| gfx.list)
        .unwrap();
    let entry_index = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == gfx_doc)
        .and_then(|document| document.gfx.as_ref())
        .and_then(|gfx| gfx.entries.iter().position(|entry| entry.id == entry_id))
        .unwrap();
    h.send(Msg::Gfx(GfxMsg::DocSelect {
        doc: gfx_doc.clone(),
        row: entry_index,
    }));
    settle(&mut h);
    h.send(Msg::Gfx(GfxMsg::DocFilter {
        doc: gfx_doc.clone(),
        text: entry_id.to_string(),
    }));
    settle(&mut h);
    let png = temp.path.join("replace.png");
    fs::write(&png, make_png(9, 7, [40, 160, 220, 255])).expect("write PNG");
    h.send(Msg::Gfx(GfxMsg::DocResourceAction {
        doc: gfx_doc.clone(),
        action: crate::msg::GfxResourceAction::Replace,
    }));
    settle(&mut h);
    assert!(h.app().gfx_file_dialog.is_some(), "Replace asks for a file");
    h.send(Msg::Gfx(GfxMsg::GfxFileDialogResult(
        bevel::FileDialogResult::Open {
            path: png.to_string_lossy().into_owned(),
            filter: 0,
            read_only: false,
        },
    )));
    settle(&mut h);
    assert!(
        matches!(
            h.app().gfx_dialog,
            Some(crate::dialogs::GfxDialog::Replace(_))
        ),
        "Replace asks for confirmation"
    );
    h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Ok)));
    settle(&mut h);
    {
        let gfx = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == gfx_doc)
            .and_then(|document| document.gfx.as_ref())
            .expect("graphics document stays open");
        assert_eq!(gfx.filter, entry_id.to_string(), "filter preserved");
        assert_eq!(
            gfx.selected.map(|index| gfx.entries[index].id),
            Some(entry_id),
            "selected entry preserved"
        );
    }
    let status = status_text(&mut h);
    assert!(status.starts_with("Replaced "), "{status:?}");
    assert!(
        !status.contains("resource "),
        "plain replacement feedback: {status:?}"
    );

    // Remove asks, keeps the document and filter, and undo restores it.
    h.send(Msg::Gfx(GfxMsg::DocResourceAction {
        doc: gfx_doc.clone(),
        action: crate::msg::GfxResourceAction::Remove,
    }));
    settle(&mut h);
    assert!(
        matches!(
            h.app().gfx_dialog,
            Some(crate::dialogs::GfxDialog::Remove(_))
        ),
        "Remove asks first"
    );
    h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Cancel)));
    settle(&mut h);
    assert!(
        h.app()
            .documents
            .iter()
            .any(|document| document.key == gfx_doc),
        "Cancel keeps the graphics document"
    );
    h.send(Msg::Gfx(GfxMsg::DocResourceAction {
        doc: gfx_doc.clone(),
        action: crate::msg::GfxResourceAction::Remove,
    }));
    settle(&mut h);
    h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Ok)));
    settle(&mut h);
    {
        let gfx = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == gfx_doc)
            .and_then(|document| document.gfx.as_ref())
            .expect("graphics document stays open after remove");
        assert_eq!(gfx.filter, entry_id.to_string(), "filter preserved");
        assert!(
            gfx.entries.iter().all(|entry| entry.id != entry_id),
            "removed entry gone from the grid"
        );
    }
    let status = status_text(&mut h);
    assert!(status.starts_with("Removed "), "{status:?}");
    assert!(
        !status.contains("bitmap(s)"),
        "pluralised feedback: {status:?}"
    );
    h.send(Msg::Document(DocumentMsg::Activate(gfx_doc.clone())));
    settle(&mut h);
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    {
        let gfx = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == gfx_doc)
            .and_then(|document| document.gfx.as_ref())
            .expect("graphics document stays open after undo");
        assert!(
            gfx.entries.iter().any(|entry| entry.id == entry_id),
            "undo restores the removed entry"
        );
    }

    // Drop a file on empty grid space with a no-match filter: Add dialog,
    // confirmation, new entry selected automatically, undo restores state.
    h.send(Msg::Gfx(GfxMsg::DocFilter {
        doc: gfx_doc.clone(),
        text: "no-such-entry-zzz".to_owned(),
    }));
    settle(&mut h);
    let drop_png = temp.path.join("added.png");
    fs::write(&drop_png, make_png(6, 4, [220, 90, 30, 255])).expect("write PNG");
    let rect = h.widget_rect(list).expect("grid visible");
    let empty = Point::new(rect.x + rect.width / 2, rect.y + rect.height / 2);
    assert!(
        h.files_dropped(empty, vec![DroppedFile::from_path(drop_png)]),
        "drop on empty grid space is accepted"
    );
    settle(&mut h);
    let new_id = match h.app().gfx_dialog.as_ref() {
        Some(crate::dialogs::GfxDialog::Add(dialog)) => dialog.entry_id,
        _ => panic!("drop opens the Add dialog"),
    };
    h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Ok)));
    settle(&mut h);
    {
        let gfx = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == gfx_doc)
            .and_then(|document| document.gfx.as_ref())
            .expect("graphics doc open");
        assert_eq!(
            gfx.filter, "",
            "Add reveals the new entry by clearing the filter"
        );
        assert_eq!(
            gfx.selected.map(|index| gfx.entries[index].id),
            Some(new_id),
            "the newly added entry is selected"
        );
    }
    let status = status_text(&mut h);
    assert!(status.starts_with("Added 1 bitmap to "), "{status:?}");
    assert!(
        !status.contains("bitmap(s)"),
        "singular feedback: {status:?}"
    );
    h.send(Msg::Document(DocumentMsg::Activate(gfx_doc.clone())));
    settle(&mut h);
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .gfx_ids("gfx003")
            .iter()
            .all(|id| *id != new_id),
        "undo removes the added entry"
    );
}

// ---------------------------------------------------------------------------
// Search and filter box placeholders (cue banners)
// ---------------------------------------------------------------------------

#[test]
fn ux_placeholder_all_search_and_filter_boxes() {
    let Some((mut h, _temp, _hooks)) = open_app("ux-placeholder-boxes", 1100, 720) else {
        eprintln!("skipping ux_placeholder_all_search_and_filter_boxes: test data is missing");
        return;
    };
    let tree_filter = h.app().tree.filter_edit();
    assert_eq!(h.ui()[tree_filter].placeholder_text(), "Filter\u{2026}");
    assert_eq!(
        h.ui()[tree_filter].hint_text(),
        "Filter records, maps and files"
    );
    assert_eq!(h.ui()[tree_filter].text(), "");

    // The caption workaround is gone and the tree starts right under the filter.
    assert!(
        h.find::<Label>("Filter records, maps and files").is_none(),
        "no caption label under the project tree filter"
    );
    let filter_rect = h.widget_rect(tree_filter).expect("tree filter laid out");
    let tree = h.app().project_tree;
    let tree_rect = h.widget_rect(tree).expect("project tree laid out");
    assert!(
        tree_rect.y <= filter_rect.bottom() + 1,
        "the tree gets the caption's space back: filter bottom {}, tree top {}",
        filter_rect.bottom(),
        tree_rect.y
    );

    let find_query = h.app().find.widgets.query;
    assert_eq!(h.ui()[find_query].placeholder_text(), "Search the project");
    assert_eq!(h.ui()[find_query].text(), "");

    let goto_pick = h.app().search_state.pick;
    assert_eq!(h.ui()[goto_pick].placeholder_text(), "Search the project");
    let ref_pick = h.app().ref_ui.picker.pick_list();
    assert_eq!(h.ui()[ref_pick].placeholder_text(), "Filter\u{2026}");
    let map_pick = h.app().map_pick;
    assert_eq!(h.ui()[map_pick].placeholder_text(), "Filter\u{2026}");

    // Graphics browser filter.
    let gfx_doc = m47_v1_open_gfx(&mut h, "gfx024");
    let gfx_search = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == gfx_doc)
        .and_then(|document| document.gfx.as_ref())
        .map(|gfx| gfx.search)
        .expect("graphics browser open");
    assert_eq!(h.ui()[gfx_search].placeholder_text(), "Filter\u{2026}");
    assert_eq!(
        h.ui()[gfx_search].hint_text(),
        "Filter by id or by a record using it"
    );
    assert_eq!(h.ui()[gfx_search].text(), "");

    // Client strings filter.
    let strings_file = h
        .app()
        .open
        .as_ref()
        .expect("project open")
        .project
        .client_files
        .keys()
        .find(|path| path.starts_with("strings/") && path.ends_with(".toml"))
        .cloned()
        .expect("a string table");
    let strings_doc = DocKey::Text(strings_file);
    open_doc(&mut h, strings_doc.clone());
    let strings_search = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == strings_doc)
        .and_then(|document| document.strings.as_ref())
        .map(|strings| strings.search)
        .expect("strings editor open");
    assert_eq!(h.ui()[strings_search].placeholder_text(), "Filter\u{2026}");
    assert_eq!(
        h.ui()[strings_search].hint_text(),
        "Filter by text or line number"
    );
    assert_eq!(h.ui()[strings_search].text(), "");

    // Entity List filter on an open map.
    let map_key = find_map_with_ground(&h.app().open.as_ref().expect("open").project)
        .expect("a map with ground tiles");
    m47_v1_open_map(&mut h, &map_key);
    let entity_filter = h
        .app()
        .entity_list_dock
        .as_ref()
        .map(|dock| dock.filter)
        .expect("Entity List dock created with the map");
    assert_eq!(h.ui()[entity_filter].placeholder_text(), "Filter\u{2026}");
    assert_eq!(h.ui()[entity_filter].hint_text(), "Filter entities");
    assert_eq!(h.ui()[entity_filter].text(), "");
}

#[test]
fn ux_placeholder_screenshots() {
    if eostudio_testdata::server().is_none() || eostudio_testdata::client().is_none() {
        eprintln!("skipping ux_placeholder_screenshots: test data is missing");
        return;
    }
    for (width, height, suffix) in [(1024, 768, "1024"), (1920, 1080, "1920")] {
        let Some((mut h, _temp, _hooks)) =
            open_app(&format!("ux-placeholder-shots-{suffix}"), width, height)
        else {
            eprintln!("skipping ux_placeholder_screenshots {suffix}: test data is missing");
            return;
        };
        m47_v1_tree_clear_filter(&mut h);
        tree_expand(&mut h, "items");
        w2_settle_thumbs(&mut h);
        settle(&mut h);
        assert_eq!(h.app().tree.filter_text(), "");
        save_app_screenshot(&mut h, &format!("ux-placeholder-tree-{suffix}.png"));

        m47_v1_close_all_docs(&mut h);
        let _ = m47_v1_open_gfx(&mut h, "gfx024");
        w2_settle_thumbs(&mut h);
        settle(&mut h);
        save_app_screenshot(&mut h, &format!("ux-placeholder-graphics-{suffix}.png"));

        h.press_key(InputKey::Char('f'), command_modifiers());
        settle(&mut h);
        let find_query = h.app().find.widgets.query;
        assert!(h.ui()[find_query].text().is_empty());
        save_app_screenshot(&mut h, &format!("ux-placeholder-find-{suffix}.png"));
    }
}

// ---------------------------------------------------------------------------
// UX polish: consistent filter boxes and the hidden Project filter before a
// project is open (U10 leftovers).
// ---------------------------------------------------------------------------

#[test]
fn ux_polish_filter_boxes_consistent_and_project_filter_hidden_without_project() {
    let temp = TempDir::new("ux-polish-filters-start");
    let config = temp.path.join("config");
    fs::create_dir_all(&config).expect("create config");
    let hooks = TestHooks::set(Some(config), None);
    let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
    settle(&mut h);
    let filter = h.app().tree.filter_edit();
    assert!(
        h.app().open.is_none(),
        "start page is shown without a project"
    );
    assert!(
        !h.ui()[filter].is_visible(),
        "the Project tree filter is hidden while no project is open"
    );
    drop(h);
    drop(hooks);

    let Some((mut h, _temp, _hooks)) = open_app("ux-polish-filters", 1024, 768) else {
        eprintln!(
            "skipping ux_polish_filter_boxes_consistent_and_project_filter_hidden_without_project: test data is missing"
        );
        return;
    };
    let filter = h.app().tree.filter_edit();
    assert!(h.ui()[filter].is_visible(), "filter returns with a project");
    assert_eq!(h.ui()[filter].placeholder_text(), "Filter\u{2026}");
    let filter_rect = h.widget_rect(filter).expect("project filter visible");
    let tree = h.app().project_tree;
    let tree_rect = h.widget_rect(tree).expect("project tree visible");
    assert!(
        tree_rect.y <= filter_rect.bottom() + 1,
        "project tree starts under the filter without a blank strip: filter bottom {}, tree top {}",
        filter_rect.bottom(),
        tree_rect.y
    );

    // Entity List: placeholder filter at the top, rows directly under it.
    let project = h.app().open.as_ref().expect("project").project.clone();
    let map_key = find_town_map(&project)
        .or_else(|| find_map_with_ground(&project))
        .or_else(|| project.map_documents.keys().next().cloned())
        .expect("a map");
    m47_v1_open_map(&mut h, &map_key);
    w2_settle_thumbs(&mut h);
    settle(&mut h);
    if let Some(panel) = h.app().entity_list_dock.as_ref().map(|dock| dock.panel) {
        h.ui().activate_panel(panel);
        settle(&mut h);
    }
    let (entity_filter, entity_tree) = {
        let dock = h.app().entity_list_dock.as_ref().expect("Entity List dock");
        (dock.filter, dock.tree)
    };
    assert_eq!(h.ui()[entity_filter].placeholder_text(), "Filter\u{2026}");
    assert_eq!(h.ui()[entity_filter].hint_text(), "Filter entities");
    let entity_filter_rect = h.widget_rect(entity_filter).expect("entity filter visible");
    let entity_tree_rect = h.widget_rect(entity_tree).expect("entity tree visible");
    assert!(
        entity_tree_rect.y <= entity_filter_rect.bottom() + 1,
        "Entity List rows start under the filter with no extra blank strip: filter bottom {}, tree top {}",
        entity_filter_rect.bottom(),
        entity_tree_rect.y
    );

    // Graphics library filter: placeholder only, no separate Filter: label.
    m47_v1_close_all_docs(&mut h);
    let gfx_doc = m47_v1_open_gfx(&mut h, "gfx024");
    let gfx_search = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == gfx_doc)
        .and_then(|document| document.gfx.as_ref())
        .map(|gfx| gfx.search)
        .expect("graphics library open");
    assert_eq!(h.ui()[gfx_search].placeholder_text(), "Filter\u{2026}");
    assert!(
        h.find::<Label>("Filter:").is_none(),
        "Graphics library uses its placeholder, not a separate Filter: label"
    );

    // Client strings filter: same placeholder-only treatment.
    m47_v1_close_all_docs(&mut h);
    let strings_file = h
        .app()
        .open
        .as_ref()
        .expect("project open")
        .project
        .client_files
        .keys()
        .find(|path| path.starts_with("strings/") && path.ends_with(".toml"))
        .cloned()
        .expect("a string table");
    let strings_doc = DocKey::Text(strings_file);
    open_doc(&mut h, strings_doc.clone());
    let strings_search = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == strings_doc)
        .and_then(|document| document.strings.as_ref())
        .map(|strings| strings.search)
        .expect("strings editor open");
    assert_eq!(h.ui()[strings_search].placeholder_text(), "Filter\u{2026}");
    assert!(
        h.find::<Label>("Filter:").is_none(),
        "Client Strings uses its placeholder, not a separate Filter: label"
    );

    // Find: placeholder-only query box, no separate Find: label.
    let find_panel = h.app().find_panel;
    h.ui().show_panel(find_panel);
    h.ui().activate_panel(find_panel);
    settle(&mut h);
    let find_query = h.app().find.widgets.query;
    assert_eq!(h.ui()[find_query].placeholder_text(), "Search the project");
    assert!(
        h.find::<Label>("Find:").is_none(),
        "Find uses its placeholder, not a separate Find: label"
    );
}

fn open_synthetic_tree_app(
    label: &str,
    items: &[(&str, &str)],
) -> (Harness<App>, TempDir, TestHooks) {
    let temp = TempDir::new(label);
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("config dir");
    let mut project = Project::from_preset("0.3.x", "Tree Test").expect("preset");
    let schema = project.schema("items").expect("items schema").clone();
    let name_field = schema
        .fields
        .iter()
        .find(|field| field.role(&Role::Name))
        .expect("name role")
        .name
        .clone();
    for (key_text, name) in items {
        let mut record = eostudio_core::project::blank_record(&schema);
        record.insert(name_field.clone(), Value::Str((*name).to_owned()));
        project.insert_record("items", Key::new(*key_text).expect("key"), record);
    }
    project
        .save(&NativeFs, &project_dir.to_string_lossy())
        .expect("save project");
    let hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    let deadline = Instant::now() + Duration::from_secs(60);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "project load timed out");
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
    settle(&mut h);
    tree_expand(&mut h, "items");
    (h, temp, hooks)
}

fn tree_label_point(h: &mut Harness<App>, target: bevel::NodeId) -> Option<Point> {
    let tree = h.app().project_tree;
    let rect = h.widget_rect(tree)?;
    let font = h.ui().font().cloned();
    let metrics = h.ui().theme_metrics();
    for y in (0..rect.height).step_by(2) {
        for x in (45..rect.width.saturating_sub(4)).step_by(4) {
            if h.ui()[tree].hit_test(Point::new(x, y), font.as_ref(), &metrics) == Some(target) {
                return Some(Point::new(rect.x + x, rect.y + y));
            }
        }
    }
    None
}

#[test]
fn r2_find_tree_duplicate_names_get_dimmed_detail() {
    let (mut h, _temp, _hooks) = open_synthetic_tree_app(
        "r2-tree-duplicate-detail",
        &[("alpha", "Alpha"), ("alpha_2", "Alpha"), ("beta", "Beta")],
    );
    let first = tree_detail(&mut h, "record:items:alpha").expect("first detail");
    let second = tree_detail(&mut h, "record:items:alpha_2").expect("second detail");
    assert_eq!(
        first, "1 of 2",
        "identical duplicate rows are numbered in words, not by raw key"
    );
    assert_eq!(second, "2 of 2");
    assert!(!first.contains("alpha") && !second.contains("alpha"));
    assert_eq!(
        tree_detail(&mut h, "record:items:beta").as_deref(),
        Some(""),
        "unique names keep no detail"
    );
}

#[test]
fn r2_fix_duplicate_details_use_schema_words_in_tree_and_search() {
    let temp = TempDir::new("r2-tree-schema-details");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("config dir");
    let mut project = Project::from_preset("0.3.x", "Duplicate Details").expect("preset");
    let items_schema = project.schema("items").expect("items schema").clone();
    let name = items_schema
        .fields
        .iter()
        .find(|field| field.role(&Role::Name))
        .expect("name field")
        .name
        .clone();
    let item_type = items_schema
        .fields
        .iter()
        .find(|field| field.role(&Role::ItemType))
        .expect("item type role")
        .name
        .clone();
    let item_level = items_schema
        .fields
        .iter()
        .find(|field| field.hints.unit.as_deref() == Some("level"))
        .expect("level unit field")
        .name
        .clone();
    let cases = [
        ("potion_a", "Potion", Some(("Weapon", 5i64))),
        ("potion_b", "Potion", Some(("Armor", 9))),
        ("same_a", "Same", None),
        ("same_b", "Same", None),
    ];
    for (key_text, display, ty) in cases {
        let mut record = eostudio_core::project::blank_record(&items_schema);
        record.insert(name.clone(), Value::Str(display.to_owned()));
        if let Some((variant, level)) = ty {
            record.insert(item_type.clone(), Value::Enum(variant.to_owned()));
            record.insert(item_level.clone(), Value::Int(level));
        }
        project.insert_record("items", Key::new(key_text).expect("key"), record);
    }
    let map_schema = project.map_schema().expect("maps schema").clone();
    for (key_text, display, size) in [
        ("arena_1", "Arena", 9),
        ("arena_2", "Arena", 19),
        ("cave_1", "Cave", 5),
        ("cave_2", "Cave", 5),
    ] {
        let mut map = eostudio_core::map_model::MapDocument::empty(&map_schema);
        eostudio_core::map_model::set_map_name(&mut map, &map_schema, display);
        eostudio_core::map_model::set_map_size(&mut map, &map_schema, size, size);
        project.insert_map_document(Key::new(key_text).expect("map key"), map);
    }
    for (key_text, states) in [("story_a", 1), ("story_b", 2)] {
        let mut text = String::new();
        for index in 0..states {
            text.push_str(&format!("state S{index}\n{{\n}}\n"));
        }
        let key = Key::new(key_text).expect("quest key");
        project.insert_quest(
            key.clone(),
            eostudio_core::project::QuestSource {
                dialect: eostudio_core::project::QuestDialect::Original,
                text,
            },
        );
        project.set_quest_meta(
            key,
            Some(eostudio_core::project::QuestMeta {
                title: "Story".to_owned(),
            }),
        );
    }
    project
        .save(&NativeFs, &project_dir.to_string_lossy())
        .expect("save");
    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1200, 800).expect("GPU adapter");
    let deadline = Instant::now() + Duration::from_secs(60);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "project load timed out");
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
    settle(&mut h);
    tree_expand(&mut h, "items");
    tree_expand(&mut h, "maps");
    tree_expand(&mut h, "quests");

    assert_eq!(
        tree_detail(&mut h, "record:items:potion_a").as_deref(),
        Some("Weapon, Level 5")
    );
    assert_eq!(
        tree_detail(&mut h, "record:items:potion_b").as_deref(),
        Some("Armor, Level 9")
    );
    assert_eq!(
        tree_detail(&mut h, "record:items:same_a").as_deref(),
        Some("1 of 2")
    );
    assert_eq!(
        tree_detail(&mut h, "record:items:same_b").as_deref(),
        Some("2 of 2")
    );
    assert_eq!(
        tree_detail(&mut h, "map:arena_1").as_deref(),
        Some("10 \u{00d7} 10")
    );
    assert_eq!(
        tree_detail(&mut h, "map:arena_2").as_deref(),
        Some("20 \u{00d7} 20")
    );
    assert_eq!(tree_detail(&mut h, "map:cave_1").as_deref(), Some("1"));
    assert_eq!(tree_detail(&mut h, "map:cave_2").as_deref(), Some("2"));
    assert_eq!(
        tree_detail(&mut h, "quest:story_a").as_deref(),
        Some("1 state")
    );
    assert_eq!(
        tree_detail(&mut h, "quest:story_b").as_deref(),
        Some("2 states")
    );
    // The section already says Item; no tree detail repeats a raw key.
    for key in [
        "record:items:potion_a",
        "record:items:potion_b",
        "map:arena_1",
        "map:cave_1",
        "quest:story_a",
    ] {
        let detail = tree_detail(&mut h, key).unwrap_or_default();
        assert!(
            !detail.contains("potion_")
                && !detail.contains("arena_")
                && !detail.contains("cave_")
                && !detail.contains("story_"),
            "tree detail {detail:?} for {key} has no raw key"
        );
    }

    // Search uses the same helper and keeps its kind prefix.
    h.press_key(InputKey::Char(','), Modifiers::CTRL);
    settle(&mut h);
    h.type_text("Potion");
    settle(&mut h);
    let mut details: Vec<String> = h
        .app()
        .search_state
        .entries
        .iter()
        .filter(|entry| entry.text == "Potion" && entry.kind == "Item")
        .map(|entry| entry.detail.clone())
        .collect();
    details.sort();
    assert_eq!(
        details,
        vec![
            "Item \u{00b7} Armor, Level 9".to_owned(),
            "Item \u{00b7} Weapon, Level 5".to_owned(),
        ]
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);
}

#[test]
fn r2_fix_delete_on_focused_button_or_disabled_command_does_nothing() {
    let (mut h, _temp, _hooks) = open_synthetic_tree_app(
        "r2-fix-delete-focus",
        &[("alpha", "Alpha"), ("beta", "Beta")],
    );
    let tree = h.app().project_tree;
    let alpha = tree_node_key(&mut h, "record:items:alpha").expect("alpha row");
    let point = tree_label_point(&mut h, alpha).expect("alpha point");
    h.click(point);
    let _ = h.render();
    assert_eq!(h.ui()[tree].selection(), Some(alpha));

    let button = h
        .widgets::<bevel::Button<Msg>>()
        .into_iter()
        .find(|button| h.widget_rect(*button).is_some())
        .expect("a visible focusable button");
    h.focus_widget(button);
    let _ = h.render();
    h.press_key(InputKey::Delete, Modifiers::NONE);
    let _ = h.render();
    assert!(
        h.app().delete_dialog.is_none(),
        "Delete on a focused button does nothing"
    );
    assert_eq!(
        h.app().open.as_ref().unwrap().project.tables["items"].len(),
        2,
        "no record was deleted from the focused button"
    );
    assert!(h.has_focus(button), "focus stays on the button");

    // A disabled command (disabled Problems severity button) also does nothing.
    if let Some(disabled) = h
        .widgets::<bevel::Button<Msg>>()
        .into_iter()
        .find(|button| h.widget_rect(*button).is_some() && !h.ui()[*button].is_enabled())
    {
        h.focus_widget(disabled);
        let _ = h.render();
        h.press_key(InputKey::Delete, Modifiers::NONE);
        let _ = h.render();
        assert!(h.app().delete_dialog.is_none());
        assert_eq!(
            h.app().open.as_ref().unwrap().project.tables["items"].len(),
            2
        );
    }
}

#[test]
fn r2_fix_duplicate_opens_one_copy_and_selects_all_new_rows() {
    let names: Vec<(String, String)> = (0..12)
        .map(|index| (format!("item_{index}"), format!("Item {index}")))
        .collect();
    let refs: Vec<(&str, &str)> = names
        .iter()
        .map(|(key, name)| (key.as_str(), name.as_str()))
        .collect();
    let (mut h, _temp, _hooks) = open_synthetic_tree_app("r2-fix-duplicate-many", &refs);
    let tree = h.app().project_tree;
    let root = h.ui()[tree].find("table:items").expect("Items node");
    let rows = h.ui()[tree].children(root).expect("items rows").to_vec();
    assert_eq!(rows.len(), 12);
    let before: BTreeSet<String> = h.app().open.as_ref().unwrap().project.tables["items"]
        .keys()
        .map(|key| key.as_str().to_owned())
        .collect();
    let first_key = h.ui()[tree].key(rows[0]).expect("first row key").to_owned();
    h.ui()[tree].select_many(rows);
    let _ = h.render();
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::Duplicate,
        node_key: first_key,
    }));
    settle(&mut h);
    let project = &h.app().open.as_ref().unwrap().project;
    assert_eq!(
        project.tables["items"].len(),
        24,
        "all 12 selected rows are duplicated"
    );
    assert_eq!(
        h.app().documents.len(),
        1,
        "Duplicate opens only the first copy, not a tab for every row"
    );
    let tree = h.app().project_tree;
    let selected = h.ui()[tree].selected_nodes();
    assert_eq!(selected.len(), 12, "all new rows are selected in the tree");
    let selected_keys: Vec<String> = selected
        .iter()
        .filter_map(|node| h.ui()[tree].key(*node).map(str::to_owned))
        .collect();
    assert!(
        selected_keys
            .iter()
            .all(|key| key.starts_with("record:items:")
                && !before.contains(key.rsplit(':').next().unwrap_or(""))),
        "selection contains only the new copies: {selected_keys:?}"
    );
}

#[test]
fn r2_fix_open_many_asks_above_ten_rows() {
    let names: Vec<(String, String)> = (0..11)
        .map(|index| (format!("open_{index}"), format!("Open {index}")))
        .collect();
    let refs: Vec<(&str, &str)> = names
        .iter()
        .map(|(key, name)| (key.as_str(), name.as_str()))
        .collect();
    let (mut h, _temp, _hooks) = open_synthetic_tree_app("r2-fix-open-many", &refs);
    let tree = h.app().project_tree;
    let root = h.ui()[tree].find("table:items").expect("Items node");
    let rows = h.ui()[tree].children(root).expect("items rows").to_vec();
    assert_eq!(rows.len(), 11);
    let first_key = h.ui()[tree].key(rows[0]).expect("first key").to_owned();
    h.ui()[tree].select_many(rows);
    let _ = h.render();
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::Open,
        node_key: first_key.clone(),
    }));
    let _ = h.render();
    assert!(
        h.app().documents.is_empty(),
        "more than ten rows wait for confirmation"
    );
    let open_all = h
        .widgets::<bevel::Button<Msg>>()
        .into_iter()
        .find(|button| {
            h.widget_rect(*button).is_some()
                && h.ui()[*button].caption().replace('&', "") == "Open All"
        })
        .expect("Open All button");
    let cancel = h
        .widgets::<bevel::Button<Msg>>()
        .into_iter()
        .find(|button| {
            h.widget_rect(*button).is_some()
                && h.ui()[*button].caption().replace('&', "") == "Cancel"
        })
        .expect("Cancel button");
    h.click_widget(cancel);
    let _ = h.render();
    assert!(h.app().documents.is_empty(), "Cancel opens no tabs");

    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::Open,
        node_key: first_key,
    }));
    let _ = h.render();
    let open_all = h
        .widgets::<bevel::Button<Msg>>()
        .into_iter()
        .find(|button| {
            h.widget_rect(*button).is_some()
                && h.ui()[*button].caption().replace('&', "") == "Open All"
        })
        .unwrap_or(open_all);
    h.click_widget(open_all);
    settle(&mut h);
    assert_eq!(
        h.app().documents.len(),
        11,
        "Open All opens every selected row"
    );
}

#[test]
fn r2_find_tree_f2_renames_display_name_in_place() {
    let (mut h, _temp, _hooks) =
        open_synthetic_tree_app("r2-tree-inline-rename", &[("alpha", "Alpha")]);
    let tree = h.app().project_tree;
    let node = tree_node_key(&mut h, "record:items:alpha").expect("item row");
    let point = tree_label_point(&mut h, node).expect("row point");
    h.click(point);
    let _ = h.render();
    h.focus_widget(tree);
    h.press_key(InputKey::F(2), Modifiers::NONE);
    let _ = h.render();
    assert_eq!(
        h.ui()[tree].editing(),
        Some(node),
        "F2 edits the tree label in place"
    );
    assert!(
        h.app().rename_key_dialog.is_none(),
        "F2 does not open the file-key dialog"
    );
    h.type_text("Renamed");
    h.press_key(InputKey::Enter, Modifiers::NONE);
    let _ = h.render();
    assert_eq!(
        h.app().open.as_ref().unwrap().project.tables["items"][&Key::new("alpha").unwrap()]
            .get("name"),
        Some(&Value::Str("Renamed".to_owned())),
        "the display name field changed"
    );
    assert_eq!(
        tree_caption(&mut h, "record:items:alpha").as_deref(),
        Some("Renamed")
    );
    h.focus_widget(tree);
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert_eq!(
        h.app().open.as_ref().unwrap().project.tables["items"][&Key::new("alpha").unwrap()]
            .get("name"),
        Some(&Value::Str("Alpha".to_owned())),
        "one undo restores the old display name"
    );
}

#[test]
fn r2_find_tree_multi_select_delete_duplicate_and_open() {
    let (mut h, _temp, _hooks) = open_synthetic_tree_app(
        "r2-tree-multi",
        &[("alpha", "Alpha"), ("beta", "Beta"), ("gamma", "Gamma")],
    );
    let tree = h.app().project_tree;
    let alpha = tree_node_key(&mut h, "record:items:alpha").expect("alpha");
    let beta = tree_node_key(&mut h, "record:items:beta").expect("beta");
    let gamma = tree_node_key(&mut h, "record:items:gamma").expect("gamma");
    let alpha_point = tree_label_point(&mut h, alpha).expect("alpha point");
    let beta_point = tree_label_point(&mut h, beta).expect("beta point");
    let gamma_point = tree_label_point(&mut h, gamma).expect("gamma point");

    // Ctrl+click selects two rows; Delete shows one dialog and is one undo step.
    h.click(alpha_point);
    h.hold(Modifiers::CTRL);
    h.click(beta_point);
    h.hold(Modifiers::NONE);
    let _ = h.render();
    assert_eq!(
        h.ui()[tree].selected_nodes().len(),
        2,
        "two tree rows selected"
    );
    h.focus_widget(tree);
    h.press_key(InputKey::Delete, Modifiers::NONE);
    let _ = h.render();
    assert!(
        h.app().delete_dialog.is_some(),
        "Delete for the selection opens one dialog"
    );
    let delete = find_dialog_button(&mut h, "Delete").expect("Delete button");
    h.click_widget(delete);
    settle(&mut h);
    {
        let items = &h.app().open.as_ref().unwrap().project.tables["items"];
        assert!(!items.contains_key(&Key::new("alpha").unwrap()));
        assert!(!items.contains_key(&Key::new("beta").unwrap()));
        assert!(items.contains_key(&Key::new("gamma").unwrap()));
    }
    h.focus_widget(tree);
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert_eq!(
        h.app().open.as_ref().unwrap().project.tables["items"].len(),
        3,
        "one undo restores every deleted selected record"
    );

    // Duplicate duplicates both selected rows and opens their documents.
    let alpha = tree_node_key(&mut h, "record:items:alpha").expect("alpha");
    let beta = tree_node_key(&mut h, "record:items:beta").expect("beta");
    let alpha_point = tree_label_point(&mut h, alpha).expect("alpha point");
    let beta_point = tree_label_point(&mut h, beta).expect("beta point");
    h.click(alpha_point);
    h.hold(Modifiers::CTRL);
    h.click(beta_point);
    h.hold(Modifiers::NONE);
    let before_len = h.app().open.as_ref().unwrap().project.tables["items"].len();
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::Duplicate,
        node_key: "record:items:alpha".to_owned(),
    }));
    settle(&mut h);
    assert_eq!(
        h.app().open.as_ref().unwrap().project.tables["items"].len(),
        before_len + 2,
        "Duplicate creates a copy for every selected row"
    );

    // Open opens every selected document.
    let alpha = tree_node_key(&mut h, "record:items:alpha").expect("alpha");
    let beta = tree_node_key(&mut h, "record:items:beta").expect("beta");
    let alpha_point = tree_label_point(&mut h, alpha).expect("alpha point");
    let beta_point = tree_label_point(&mut h, beta).expect("beta point");
    h.click(alpha_point);
    h.hold(Modifiers::CTRL);
    h.click(beta_point);
    h.hold(Modifiers::NONE);
    m47_v1_close_all_docs(&mut h);
    settle(&mut h);
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::Open,
        node_key: "record:items:alpha".to_owned(),
    }));
    settle(&mut h);
    assert!(h.app().documents.iter().any(|doc| doc.key
        == DocKey::Record {
            table: "items".to_owned(),
            key: Key::new("alpha").unwrap(),
        }));
    assert!(h.app().documents.iter().any(|doc| doc.key
        == DocKey::Record {
            table: "items".to_owned(),
            key: Key::new("beta").unwrap(),
        }));
    let _ = gamma_point;
}

#[test]
fn r2_find_tree_show_in_tree_and_status_has_no_raw_key() {
    let (mut h, _temp, _hooks) =
        open_synthetic_tree_app("r2-tree-show", &[("alpha", "Alpha"), ("beta", "Beta")]);
    let tree = h.app().project_tree;
    // Put the tree selection on Beta, then open Alpha's document.
    let beta = tree_node_key(&mut h, "record:items:beta").expect("beta row");
    let beta_point = tree_label_point(&mut h, beta).expect("beta point");
    h.click(beta_point);
    let _ = h.render();
    let alpha_doc = DocKey::Record {
        table: "items".to_owned(),
        key: Key::new("alpha").expect("key"),
    };
    h.send(Msg::Document(DocumentMsg::Open(alpha_doc.clone())));
    let _ = h.render();
    h.press_key(
        InputKey::Char('l'),
        Modifiers {
            ctrl: true,
            shift: true,
            ..Modifiers::NONE
        },
    );
    let _ = h.render();
    assert_eq!(
        h.ui()[tree]
            .selection()
            .and_then(|node| h.ui()[tree].key(node).map(str::to_owned)),
        Some("record:items:alpha".to_owned()),
        "Ctrl+Shift+L selects the active document in the Project tree"
    );
    assert!(h.has_focus(tree), "Show in Project Tree focuses the tree");

    // Copy Key keeps the key on the clipboard but not in the status bar.
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::CopyKey,
        node_key: "record:items:alpha".to_owned(),
    }));
    let _ = h.render();
    assert_eq!(h.clipboard(), "alpha");
    let status = status_text(&mut h);
    assert!(
        !status.contains("alpha"),
        "status bar shows no raw key: {status:?}"
    );
}

#[test]
#[ignore = "perf: run with cargo xtask perf"]
fn perf_duplicate_and_delete_one_and_hundred_items() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r2-perf-tree-bulk") else {
        eprintln!("skipping perf_duplicate_and_delete: test data is missing");
        return;
    };
    let _ = project;
    tree_expand(&mut h, "items");
    settle(&mut h);

    let item_count = |h: &Harness<App>| {
        h.app()
            .open
            .as_ref()
            .and_then(|open| open.project.tables.get("items"))
            .map_or(0, |items| items.len())
    };
    let rows = |h: &mut Harness<App>| -> Vec<bevel::NodeId> {
        let tree = h.app().project_tree;
        let root = h.ui()[tree].find("table:items").expect("Items node");
        h.ui()[tree]
            .children(root)
            .expect("expanded Items children")
            .to_vec()
    };

    for count in [1usize, 100usize] {
        tree_expand(&mut h, "items");
        settle(&mut h);
        let rows = rows(&mut h);
        assert!(rows.len() >= count, "enough item rows");
        let tree = h.app().project_tree;
        h.ui()[tree].select_many(rows[..count].iter().copied());
        let _ = h.render();
        let first_key = h.ui()[tree]
            .key(rows[0])
            .expect("first selected row key")
            .to_owned();
        let before = item_count(&h);
        let start = Instant::now();
        h.send(Msg::Tree(TreeMsg::ContextAction {
            action: TreeAction::Duplicate,
            node_key: first_key,
        }));
        let _ = h.render();
        let elapsed = start.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(
            item_count(&h),
            before + count,
            "Duplicate added {count} rows"
        );
        eprintln!("perf Duplicate {count} item(s) on full project: {elapsed:.3} ms");
        perf_budget(&format!("Duplicate {count} item(s)"), elapsed, 2000.0, true);
    }

    for count in [1usize, 100usize] {
        tree_expand(&mut h, "items");
        settle(&mut h);
        let rows = rows(&mut h);
        assert!(rows.len() >= count, "enough item rows to delete");
        let tree = h.app().project_tree;
        h.ui()[tree].select_many(rows[..count].iter().copied());
        let _ = h.render();
        let first_key = h.ui()[tree]
            .key(rows[0])
            .expect("first selected row key")
            .to_owned();
        let before = item_count(&h);
        let start = Instant::now();
        h.send(Msg::Tree(TreeMsg::ContextAction {
            action: TreeAction::Delete,
            node_key: first_key,
        }));
        let _ = h.render();
        h.send(Msg::Tree(TreeMsg::DeleteResult(ModalResult::Ok)));
        let _ = h.render();
        let elapsed = start.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(
            item_count(&h),
            before - count,
            "Delete removed {count} rows"
        );
        eprintln!("perf Delete {count} item(s) on full project: {elapsed:.3} ms");
        perf_budget(&format!("Delete {count} item(s)"), elapsed, 2000.0, true);
    }
}

#[test]
fn r2_fix2_duplicate_numbering_is_the_same_record_in_tree_and_search() {
    let (mut h, _temp, _hooks) = open_synthetic_tree_app(
        "r2-fix2-same-numbering",
        &[("alpha", "Same"), ("beta", "Same")],
    );
    let tree = h.app().project_tree;
    let alpha_node = tree_node_key(&mut h, "record:items:alpha").expect("alpha node");
    let beta_node = tree_node_key(&mut h, "record:items:beta").expect("beta node");
    let tree_one_key = if h.ui()[tree].detail(alpha_node) == Some("1 of 2") {
        "alpha"
    } else {
        assert_eq!(
            h.ui()[tree].detail(beta_node),
            Some("1 of 2"),
            "tree numbers the duplicate pair 1 and 2"
        );
        "beta"
    };
    assert_eq!(
        h.ui()[tree].detail(if tree_one_key == "alpha" {
            alpha_node
        } else {
            beta_node
        }),
        Some("1 of 2")
    );

    h.press_key(InputKey::Char(','), Modifiers::CTRL);
    settle(&mut h);
    h.type_text("Same");
    settle(&mut h);
    let search_one_key = h
        .app()
        .search_state
        .entries
        .iter()
        .find(|entry| {
            entry.text == "Same" && entry.kind == "Item" && entry.detail == "Item \u{00b7} 1 of 2"
        })
        .and_then(|entry| entry.key.clone())
        .expect("Search has an Item · 1 of 2 entry");
    assert_eq!(
        search_one_key, tree_one_key,
        "tree and Search number the same record as 1 of 2"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);
}
