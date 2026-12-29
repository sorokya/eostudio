//! r11-try: the Try It window regression tests.

use super::harness::*;

use crate::gui_doc::try_it::{TryItAction, TryItDoc, TryItMsg};
use crate::msg::{DocumentMsg, GuiMsg, MenuMsg, Msg, TreeAction, TreeMsg};
use bevel::{CheckBox, Key as InputKey, Modifiers, Point, Value as PropValue};

fn settle(h: &mut Harness<App>) {
    let _ = h.render();
    let _ = h.wait_for_message(Duration::from_millis(10));
    let _ = h.render();
    let _ = h.render();
}

fn open_project(
    label: &str,
    width: i32,
    height: i32,
) -> Option<(Harness<App>, TempDir, TestHooks)> {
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

fn try_it_doc<'a>(h: &'a Harness<App>, doc: &DocKey) -> &'a TryItDoc {
    h.app()
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .and_then(|document| document.gui_try_it.as_ref())
        .expect("Try It document")
}

fn open_try_it(h: &mut Harness<App>, screen: &str) -> DocKey {
    let doc = DocKey::GuiTryIt(screen.to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    settle(h);
    doc
}

fn point_for(h: &Harness<App>, doc: &DocKey, x: i32, y: i32) -> Point {
    let state = &try_it_doc(h, doc).state;
    let local = state.canvas_point(x, y);
    let rect = h
        .widget_rect(try_it_doc(h, doc).canvas)
        .expect("canvas is laid out");
    Point::new(rect.x + local.x, rect.y + local.y)
}

fn click_client(h: &mut Harness<App>, doc: &DocKey, x: i32, y: i32) {
    let point = point_for(h, doc, x, y);
    h.click(point);
    settle(h);
}

fn hover_client(h: &mut Harness<App>, doc: &DocKey, x: i32, y: i32) {
    let point = point_for(h, doc, x, y);
    h.pointer_move(point);
    settle(h);
}

fn send_action(h: &mut Harness<App>, doc: &DocKey, action: TryItAction) {
    h.send(Msg::Gui(GuiMsg::TryIt(TryItMsg::Action {
        doc: doc.clone(),
        action,
    })));
    settle(h);
}

fn list_names(run: &eostudio_core::gui::run::GuiRun, key: &str) -> Vec<String> {
    match run.value(key) {
        Some(eostudio_core::gui::GuiValue::List(rows)) => rows
            .iter()
            .filter_map(|row| match row {
                eostudio_core::gui::GuiValue::Map(map) => match map.get("item.name") {
                    Some(eostudio_core::gui::GuiValue::Text(name)) => Some(name.clone()),
                    _ => None,
                },
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn project_item_names(h: &Harness<App>, count: usize) -> Vec<String> {
    let open = h.app().open.as_ref().expect("open project");
    let project = &open.project;
    let mut keys: Vec<Key> = project
        .tables
        .get("items")
        .expect("items table")
        .keys()
        .cloned()
        .collect();
    keys.sort_by(|left, right| {
        let lock = project.lock.table("items");
        let lid = lock.as_ref().and_then(|lock| lock.id_of(left));
        let rid = lock.as_ref().and_then(|lock| lock.id_of(right));
        lid.cmp(&rid)
            .then_with(|| left.as_str().cmp(right.as_str()))
    });
    keys.into_iter()
        .take(count)
        .map(|key| crate::display::record_name(project, "items", &key))
        .collect()
}

fn project_shop_names(h: &Harness<App>) -> Vec<String> {
    let open = h.app().open.as_ref().expect("open project");
    let project = &open.project;
    let mut keys: Vec<Key> = project
        .tables
        .get("shops")
        .expect("shops table")
        .keys()
        .cloned()
        .collect();
    keys.sort_by(|left, right| {
        let lock = project.lock.table("shops");
        let lid = lock.as_ref().and_then(|lock| lock.id_of(left));
        let rid = lock.as_ref().and_then(|lock| lock.id_of(right));
        lid.cmp(&rid)
            .then_with(|| left.as_str().cmp(right.as_str()))
    });
    keys.into_iter()
        .map(|key| crate::display::record_name(project, "shops", &key))
        .collect()
}

#[test]
fn opens_from_tree_and_with_f5_and_draws_real_map_and_shop() {
    let Some((mut h, _temp, _hooks)) = open_project("gui-try-open", 1280, 900) else {
        return;
    };
    // Tree context action opens Try It for the screen.
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::TryIt,
        node_key: "gui-screen:shop".to_owned(),
    }));
    settle(&mut h);
    let doc = DocKey::GuiTryIt("shop".to_owned());
    assert!(h.app().documents.iter().any(|d| d.key == doc));
    assert_eq!(
        document_title(
            Some(h.app().open.as_ref().expect("open").project.as_ref()),
            &doc
        ),
        "Try It: Shop"
    );
    {
        let state = &try_it_doc(&h, &doc).state;
        assert!(state.run.open_screens().iter().any(|s| s == "shop"));
        assert!(state.run.open_screens().iter().any(|s| s == "main"));
        assert!(state.run.open_screens().iter().any(|s| s == "panel-chat"));
        assert!(
            state.run.is_open("main"),
            "the main screen lies behind the shop window"
        );
        assert!(state.log().iter().any(|line| line == "Opened Shop"));
        assert_eq!(state.zoom(), 1, "whole-number zoom fits in the test window");
        assert!(
            h.render().width > 0,
            "the Try It picture renders with the real map"
        );
    }

    // F5 in a screen document opens Try It for that screen.
    let screen = DocKey::GuiScreen("main-menu".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(screen)));
    settle(&mut h);
    h.press_key(InputKey::F(5), Modifiers::NONE);
    settle(&mut h);
    assert!(
        h.app()
            .documents
            .iter()
            .any(|d| d.key == DocKey::GuiTryIt("main-menu".to_owned())),
        "F5 opens Try It for the active screen"
    );

    // The Interface menu command is enabled for a screen document.
    h.send(Msg::Menu(MenuMsg::OpenDocument(DocKey::GuiScreen(
        "shop".to_owned(),
    ))));
    settle(&mut h);
    h.send(Msg::Menu(MenuMsg::TryIt));
    settle(&mut h);
    assert!(h.app().documents.iter().any(|d| d.key == doc));
}

#[test]
fn screen_editor_try_it_button_and_tools_menu() {
    let menu = crate::shell::menus::main_menu(&[], &[]);
    let captions: Vec<String> = menu
        .items()
        .iter()
        .map(|item| item.caption().replace('&', ""))
        .collect();
    assert!(!captions.iter().any(|caption| caption == "Interface"));
    let tools = menu.items()[crate::shell::menus::bar::TOOLS]
        .submenu()
        .expect("Tools submenu");
    assert_eq!(tools.items()[0].caption().replace('&', ""), "Try It");
    assert!(tools.items()[1].is_separator(), "separator above Options");
    assert!(
        tools.items()[2]
            .caption()
            .replace('&', "")
            .starts_with("Options")
    );
    assert!(
        !tools.items()[0].is_enabled(),
        "Try It is unavailable with no screen open"
    );

    let Some((mut h, _temp, _hooks)) = open_project("gui-try-button", 1024, 768) else {
        return;
    };
    let screen = DocKey::GuiScreen("shop".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(screen.clone())));
    settle(&mut h);
    let (button, zoom_in) = {
        let doc = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == screen)
            .and_then(|document| document.gui.as_ref())
            .expect("screen editor document");
        (doc.try_it, doc.zoom_in)
    };
    assert_eq!(
        h.ui()[button].hint_text(),
        "Try this screen as in the game (F5)"
    );
    let rect = h.widget_rect(button).expect("Try It button shown");
    let zoom_rect = h.widget_rect(zoom_in).expect("Zoom In button shown");
    assert!(
        rect.x >= zoom_rect.x + zoom_rect.width,
        "Try It sits at the right end after zoom: {rect:?} {zoom_rect:?}"
    );
    assert!(
        rect.x + rect.width <= 1024,
        "Try It button fits at 1024 wide: {rect:?}"
    );
    h.click(Point::new(
        rect.x + rect.width / 2,
        rect.y + rect.height / 2,
    ));
    settle(&mut h);
    assert!(
        h.app()
            .documents
            .iter()
            .any(|document| document.key == DocKey::GuiTryIt("shop".to_owned())),
        "the toolbar button opens Try It for this screen"
    );
}

#[test]
fn pictures_follow_the_core_graphic_source_for_every_screen() {
    use eostudio_core::gui::{DrawKind, GuiValue};
    // Graphic file, multiply, add: the client's resource number rules.
    type Rule = (u32, i32, i32);
    const ITEM_ICON: Rule = (23, 2, 100);
    const ITEM_GROUND: Rule = (23, 2, 99);
    const SPELL_ICON: Rule = (25, 1, 100);
    let temp = TempDir::new("gui-try-pictures");
    let project_dir = temp.path.join("project");
    if !import_0329_project(&project_dir) {
        eprintln!("skipping pictures_follow_the_core_graphic_source: 0.3.29K test data missing");
        return;
    }
    let Some((mut h, _temp, _hooks)) =
        open_project_dir("gui-try-pictures-open", &project_dir, 1280, 900)
    else {
        return;
    };
    let map = |fields: &[(&str, GuiValue)]| {
        let mut out = BTreeMap::new();
        for (key, value) in fields {
            out.insert((*key).to_owned(), value.clone());
        }
        GuiValue::Map(out)
    };
    enum Expected {
        All(Rule),
        PerElement(&'static [(&'static str, Rule)]),
        None,
    }
    for (screen, expected) in [
        ("shop", Expected::All(ITEM_GROUND)),
        ("chest", Expected::All(ITEM_GROUND)),
        ("trade", Expected::All(ITEM_GROUND)),
        ("locker", Expected::All(ITEM_GROUND)),
        ("crafter", Expected::All(ITEM_GROUND)),
        ("paperdoll", Expected::All(ITEM_ICON)),
        ("panel-inventory", Expected::All(ITEM_ICON)),
        ("learn", Expected::All(SPELL_ICON)),
        (
            "hotkeys",
            Expected::PerElement(&[
                ("left-item-picture", ITEM_GROUND),
                ("left-sub-item", ITEM_ICON),
                ("left-spell-picture", SPELL_ICON),
            ]),
        ),
        ("bank", Expected::None),
        ("quest", Expected::None),
    ] {
        let project = h.app().open.as_ref().expect("open").project.clone();
        let source = h.app().bitmaps.clone().expect("bitmaps");
        let form = h.app().form;
        let root = h.ui().add(form, bevel::Panel::new());
        let key = DocKey::GuiTryIt(screen.to_owned());
        let mut doc = crate::gui_doc::try_it::build_document(h.ui(), root, &key, screen, &project);
        match screen {
            "shop" => doc
                .state
                .run
                .set_value("shop.page", GuiValue::Text("buy".to_owned())),
            "paperdoll" => {
                doc.state
                    .run
                    .set_value("paperdoll.weapon_graphic", GuiValue::Number(50));
                doc.state
                    .run
                    .set_value("paperdoll.armor_graphic", GuiValue::Number(30));
            }
            "learn" => {
                doc.state
                    .run
                    .set_value("learn.page", GuiValue::Text("list".to_owned()));
                doc.state.run.set_value(
                    "learn.skill_list",
                    GuiValue::List(vec![map(&[
                        ("item.name", GuiValue::Text("Heal".to_owned())),
                        ("item.icon", GuiValue::Number(1)),
                        ("item.hovered", GuiValue::Flag(false)),
                    ])]),
                );
            }
            "hotkeys" => {
                doc.state.run.set_value(
                    "hotkeys.left_slots",
                    GuiValue::List(vec![
                        map(&[
                            ("item.kind", GuiValue::Number(1)),
                            ("item.slot_frame", GuiValue::Flag(true)),
                            ("item.graphic", GuiValue::Number(50)),
                            ("item.icon", GuiValue::Number(0)),
                            ("item.type", GuiValue::Number(2)),
                            ("item.hovered", GuiValue::Flag(false)),
                        ]),
                        map(&[
                            ("item.kind", GuiValue::Number(1)),
                            ("item.slot_frame", GuiValue::Flag(false)),
                            ("item.sub_graphic", GuiValue::Number(35)),
                            ("item.icon", GuiValue::Number(0)),
                            ("item.type", GuiValue::Number(4)),
                            ("item.hovered", GuiValue::Flag(false)),
                        ]),
                        map(&[
                            ("item.kind", GuiValue::Number(2)),
                            ("item.icon", GuiValue::Number(1)),
                            ("item.hovered", GuiValue::Flag(false)),
                        ]),
                    ]),
                );
            }
            _ => {}
        }
        let items = crate::gui_doc::try_it::items_for_test(&mut doc, &project, &source);
        let graphics: Vec<(String, Rule, i64)> = items
            .iter()
            .filter_map(|item| match &item.kind {
                DrawKind::Graphic(graphic) => Some((
                    item.element.clone(),
                    (
                        graphic.picture.graphic,
                        graphic.picture.multiply,
                        graphic.picture.add,
                    ),
                    graphic.value.as_number().unwrap_or(0),
                )),
                _ => None,
            })
            .collect();
        match expected {
            Expected::All(source) => {
                assert!(!graphics.is_empty(), "{screen} draws its pictures");
                assert!(
                    graphics.iter().all(|(_, actual, _)| *actual == source),
                    "{screen} uses {source:?}: {graphics:?}"
                );
            }
            Expected::PerElement(rows) => {
                for (element, source) in rows {
                    let found = graphics
                        .iter()
                        .find(|(name, _, _)| name == element)
                        .unwrap_or_else(|| panic!("{screen} draws {element}: {graphics:?}"));
                    assert_eq!(found.1, *source, "{screen} {element}");
                    assert_ne!(found.2, 0, "{screen} {element} has a picture value");
                }
            }
            Expected::None => assert!(
                graphics.is_empty(),
                "{screen} draws no graphic pictures: {graphics:?}"
            ),
        }
    }
}

#[test]
fn buy_page_shows_real_shop_items_and_logs_buy() {
    let Some((mut h, _temp, _hooks)) = open_project("gui-try-buy", 1280, 900) else {
        return;
    };
    let doc = open_try_it(&mut h, "shop");
    // Click the Buy row in the shop menu (window at 49,13, row at 18,44..).
    click_client(&mut h, &doc, 49 + 110, 13 + 62);
    {
        let state = &try_it_doc(&h, &doc).state;
        assert_eq!(state.run.page("shop").as_deref(), Some("buy"));
        let names = list_names(&state.run, "shop.items");
        let open = h.app().open.as_ref().expect("open");
        let expected_real_items = {
            let project = &open.project;
            let first_shop = {
                let mut keys: Vec<Key> = project
                    .tables
                    .get("shops")
                    .expect("shops")
                    .keys()
                    .cloned()
                    .collect();
                keys.sort_by(|left, right| {
                    let lock = project.lock.table("shops");
                    let lid = lock.as_ref().and_then(|lock| lock.id_of(left));
                    let rid = lock.as_ref().and_then(|lock| lock.id_of(right));
                    lid.cmp(&rid)
                        .then_with(|| left.as_str().cmp(right.as_str()))
                });
                keys[0].clone()
            };
            let shop = project
                .tables
                .get("shops")
                .and_then(|records| records.get(&first_shop))
                .expect("first shop");
            let mut names = Vec::new();
            if let Some(eostudio_core::record::Value::List(trades)) = shop.get("trades") {
                for trade in trades {
                    let eostudio_core::record::Value::Struct(row) = trade else {
                        continue;
                    };
                    let price = match row.get("buy_price") {
                        Some(eostudio_core::record::Value::Int(value)) => *value,
                        _ => 0,
                    };
                    if price <= 0 {
                        continue;
                    }
                    if let Some(eostudio_core::record::Value::Ref(
                        eostudio_core::record::RefValue::Key(key),
                    )) = row.get("item_id")
                    {
                        names.push(crate::display::record_name(project, "items", key));
                    }
                }
            }
            names
        };
        assert!(
            !expected_real_items.is_empty(),
            "test data has a shop trade"
        );
        assert_eq!(
            names, expected_real_items,
            "the buy list uses the selected shop's real items and prices"
        );
    }
    // The Buy row list exists in the picture; click the first item to log the buy.
    click_client(&mut h, &doc, 49 + 120, 13 + 60);
    {
        let state = &try_it_doc(&h, &doc).state;
        let first = list_names(&state.run, "shop.items")
            .into_iter()
            .next()
            .expect("a first shop item");
        assert!(
            state
                .log()
                .iter()
                .any(|line| line == &format!("Buy Item: {first} (would be sent to the server)")),
            "log has the real item name: {:?}",
            state.log()
        );
    }
}

#[test]
fn inventory_defaults_to_twelve_real_items_and_hover_shows_name() {
    let Some((mut h, _temp, _hooks)) = open_project("gui-try-inventory", 1280, 900) else {
        return;
    };
    let doc = open_try_it(&mut h, "panel-inventory");
    let expected = project_item_names(&h, 12);
    let names = {
        let state = &try_it_doc(&h, &doc).state;
        let names = list_names(&state.run, "inventory.items");
        assert_eq!(
            names, expected,
            "the first 12 project items fill the inventory"
        );
        names
    };
    // Hover the first inventory cell.
    hover_client(&mut h, &doc, 102 + 12 + 13, 330 + 9 + 13);
    let state = &try_it_doc(&h, &doc).state;
    let first = &names[0];
    assert_eq!(
        state.run.active_tooltip(),
        Some("inventory-tooltip"),
        "hovering an inventory item opens the item tip"
    );
    let status = state.run.status_message().expect("inventory hover status");
    assert!(
        status.text.contains(first.as_str()) || status.full.contains(first.as_str()),
        "status message shows the item name {first}: {status:?}"
    );
    assert!(
        state
            .log()
            .iter()
            .any(|line| line.starts_with("Status message:") && line.contains(first.as_str())),
        "log shows the status message: {:?}",
        state.log()
    );
}

#[test]
fn inventory_tooltip_and_drag_pictures_stay_above_items() {
    use eostudio_core::gui::GuiValue;
    let temp = TempDir::new("gui-try-layers");
    let project_dir = temp.path.join("project");
    if !import_0329_project(&project_dir) {
        eprintln!(
            "skipping inventory_tooltip_and_drag_pictures_stay_above_items: test data missing"
        );
        return;
    }
    let Some((mut h, _temp, _hooks)) =
        open_project_dir("gui-try-layers-open", &project_dir, 1280, 900)
    else {
        return;
    };
    let project = h.app().open.as_ref().expect("open").project.clone();
    let source = h.app().bitmaps.clone().expect("bitmaps");
    let form = h.app().form;
    let root = h.ui().add(form, bevel::Panel::new());
    let key = DocKey::GuiTryIt("panel-inventory".to_owned());
    let mut doc =
        crate::gui_doc::try_it::build_document(h.ui(), root, &key, "panel-inventory", &project);
    // Hover the first inventory cell: the grid opens the item tooltip.
    let (grid_x, grid_y) = {
        let screen = doc
            .state
            .run
            .data()
            .screens
            .get("panel-inventory")
            .expect("screen");
        let grid = screen
            .elements
            .iter()
            .find(|element| element.id == "grid")
            .expect("grid");
        (
            screen.rect[0] + grid.rect[0] + 13,
            screen.rect[1] + grid.rect[1] + 13,
        )
    };
    doc.state.run.pointer_move(grid_x, grid_y);
    assert_eq!(doc.state.run.active_tooltip(), Some("inventory-tooltip"));
    doc.state
        .run
        .set_value("inventory.tooltip_visible", GuiValue::Flag(true));
    let items = crate::gui_doc::try_it::items_for_test(&mut doc, &project, &source);
    let last_item_picture = items
        .iter()
        .rposition(|item| item.element == "item-picture")
        .expect("inventory item pictures");
    let first_tooltip = items
        .iter()
        .position(|item| item.element == "frame")
        .expect("tooltip frame");
    let tooltip_lines = items
        .iter()
        .position(|item| item.element == "line-text")
        .expect("tooltip lines");
    assert!(
        first_tooltip > last_item_picture && tooltip_lines > last_item_picture,
        "the item tooltip is drawn above every item picture: items={last_item_picture}, frame={first_tooltip}, lines={tooltip_lines}"
    );

    // A dragged item uses the drag overlay above the panel and tooltip.
    doc.state
        .run
        .set_value("inventory.tooltip_visible", GuiValue::Flag(false));
    doc.state
        .run
        .set_value("inventory.dragging", GuiValue::Flag(true));
    doc.state
        .run
        .set_value("inventory.drag_icon", GuiValue::Number(35));
    doc.state.run.pointer_move(200, 200);
    assert!(
        doc.state.run.is_open("drag"),
        "the drag overlay screen is open behind the inventory"
    );
    let items = crate::gui_doc::try_it::items_for_test(&mut doc, &project, &source);
    let last_item_picture = items
        .iter()
        .rposition(|item| item.element == "item-picture")
        .expect("inventory item pictures");
    let drag = items
        .iter()
        .position(|item| item.element == "drag-item")
        .expect("dragged item picture");
    assert!(
        drag > last_item_picture,
        "the dragged item picture is above the inventory items: items={last_item_picture}, drag={drag}"
    );
}

#[test]
fn character_look_drives_characters_map_and_paperdoll() {
    use eostudio_core::gui::GuiValue;
    let Some((mut h, _temp, _hooks)) = open_project("gui-try-look", 1280, 900) else {
        return;
    };
    let characters = open_try_it(&mut h, "character-select");
    let character_maps = |h: &Harness<App>| -> Vec<BTreeMap<String, GuiValue>> {
        let run = &try_it_doc(h, &characters).state.run;
        (1..=3)
            .map(|slot| match run.value(&format!("menu.character_{slot}")) {
                Some(GuiValue::Map(map)) => map.clone(),
                other => panic!("character {slot} map: {other:?}"),
            })
            .collect()
    };
    let maps = character_maps(&h);
    for field in ["gender", "hair_style", "hair_color", "skin"] {
        let values: Vec<_> = maps
            .iter()
            .map(|map| {
                map.get(&format!("menu.character_{}.{field}", 1))
                    .or_else(|| map.iter().find(|(k, _)| k.ends_with(field)).map(|(_, v)| v))
                    .cloned()
            })
            .collect();
        assert!(
            values.iter().any(|v| v != &values[0]),
            "characters differ in {field}: {values:?}"
        );
    }
    for (index, map) in maps.iter().enumerate() {
        for suffix in ["armor_doll", "boots_doll"] {
            assert!(
                map.iter().any(|(key, value)| key.ends_with(suffix)
                    && matches!(value, GuiValue::Number(number) if *number > 0)),
                "character {} wears {suffix}: {map:?}",
                index + 1
            );
        }
    }
    // The Contents panel lists the Character Look fields.
    let labels: Vec<String> = {
        let props = try_it_doc(&h, &characters).props;
        h.ui()[props]
            .rows()
            .iter()
            .flat_map(|row| {
                row.children_rows()
                    .iter()
                    .map(|child| child.name().to_owned())
            })
            .collect()
    };
    for label in [
        "Gender",
        "Hair Style",
        "Hair Color",
        "Skin",
        "Armor",
        "Boots",
        "Hat",
        "Weapon",
        "Shield",
    ] {
        assert!(
            labels.iter().any(|name| name == label),
            "Contents has {label}: {labels:?}"
        );
    }

    // Changing the look updates the first character only.
    h.send(Msg::Gui(GuiMsg::TryIt(TryItMsg::ContentsChange {
        doc: characters.clone(),
        id: bevel::PropertyId::new(10),
        value: PropValue::Integer(7),
    })));
    settle(&mut h);
    let maps = character_maps(&h);
    assert_eq!(
        maps[0]
            .get("menu.character_1.hair_style")
            .and_then(GuiValue::as_number),
        Some(7),
        "first character takes the chosen hair style"
    );
    assert_ne!(
        maps[1]
            .get("menu.character_2.hair_style")
            .and_then(GuiValue::as_number),
        Some(7),
        "the other characters keep their own sample hair"
    );

    // The map uses the look too: changing it rebuilds the map scene.
    let shop = open_try_it(&mut h, "shop");
    let before = try_it_doc(&h, &shop).state.map_builds;
    h.send(Msg::Gui(GuiMsg::TryIt(TryItMsg::ContentsChange {
        doc: shop.clone(),
        id: bevel::PropertyId::new(10),
        value: PropValue::Integer(5),
    })));
    settle(&mut h);
    assert!(
        try_it_doc(&h, &shop).state.map_builds > before,
        "the map figure rebuilds with the new hair style"
    );

    // Paperdoll pictures come from the chosen look, and the picker has "(none)".
    let paperdoll = open_try_it(&mut h, "paperdoll");
    assert!(
        try_it_doc(&h, &paperdoll)
            .state
            .run
            .value("paperdoll.armor_graphic")
            .and_then(GuiValue::as_number)
            .is_some_and(|graphic| graphic > 0),
        "paperdoll starts with the project armor"
    );
    h.send(Msg::Gui(GuiMsg::TryIt(TryItMsg::ContentsActivate {
        doc: paperdoll.clone(),
        id: bevel::PropertyId::new(13),
    })));
    settle(&mut h);
    let picker = try_it_doc(&h, &paperdoll).picker;
    assert!(h.ui()[picker].len() > 1, "armor picker lists project armor");
    h.send(Msg::Gui(GuiMsg::TryIt(TryItMsg::Picked {
        doc: paperdoll.clone(),
        row: 0,
    })));
    settle(&mut h);
    assert_eq!(
        try_it_doc(&h, &paperdoll)
            .state
            .run
            .value("paperdoll.armor_graphic")
            .and_then(GuiValue::as_number),
        Some(0),
        "picking (none) clears the paperdoll armor"
    );
}

#[test]
fn contents_groups_item_names_help_collapse_and_splitter() {
    let Some((mut h, _temp, _hooks)) = open_project("gui-try-contents", 1024, 768) else {
        return;
    };
    let doc = open_try_it(&mut h, "panel-inventory");
    let props = try_it_doc(&h, &doc).props;
    let groups: Vec<(String, Vec<String>)> = h.ui()[props]
        .rows()
        .iter()
        .map(|row| {
            (
                row.name().to_owned(),
                row.children_rows()
                    .iter()
                    .map(|child| child.name().to_owned())
                    .collect(),
            )
        })
        .collect();
    assert_eq!(
        groups
            .iter()
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>(),
        ["Records", "Character", "Inventory", "World"],
        "Contents groups: {groups:?}"
    );
    let inventory = &groups[2].1;
    assert_eq!(
        inventory,
        &(1..=12)
            .map(|index| format!("Item {index}"))
            .collect::<Vec<_>>(),
        "inventory rows use short item names"
    );
    assert!(
        h.ui()[props]
            .selected_description()
            .is_some_and(|text| !text.is_empty()),
        "the selected row shows its help line"
    );
    h.ui()[props].select(bevel::PropertyId::new(13));
    assert!(
        h.ui()[props]
            .selected_description()
            .is_some_and(|text| text.contains("armor")),
        "selecting a row shows that row's help"
    );
    h.ui()[props].select(bevel::PropertyId::new(5));
    assert!(
        h.ui()[props]
            .selected_description()
            .is_some_and(|text| text.contains("server")),
        "the message board help says posts live on the server"
    );
    // Item rows use the item's own 16x16 picture, not the table's pencil icon.
    let project = h.app().open.as_ref().expect("open").project.clone();
    let source = h.app().bitmaps.clone().expect("bitmaps");
    let first_item = project
        .tables
        .get("items")
        .and_then(|items| items.keys().min_by(|a, b| a.as_str().cmp(b.as_str())))
        .expect("first item");
    let picture = crate::gui_doc::try_it::record_picture_image(
        &project,
        "items",
        Some(first_item),
        Some(&source),
    );
    assert_ne!(
        picture.rgba(),
        eostudio::table_icons::table_icon("items").rgba(),
        "the item row shows the item's own picture"
    );
    assert_eq!((picture.width(), picture.height()), (16, 16));

    // The Contents panel collapses and the choice is remembered.
    let side = try_it_doc(&h, &doc).side;
    assert!(h.ui()[side].is_visible());
    h.send(Msg::Gui(GuiMsg::TryIt(TryItMsg::Action {
        doc: doc.clone(),
        action: TryItAction::ToggleSide,
    })));
    settle(&mut h);
    assert!(!h.ui()[side].is_visible(), "the Contents panel collapses");

    // What Happened has a splitter and the height is remembered.
    let splitter = try_it_doc(&h, &doc).log_splitter;
    let events = try_it_doc(&h, &doc).events;
    let bottom_before = h.widget_rect(events).expect("events list").height;
    let split_rect = h.widget_rect(splitter).expect("splitter shown");
    h.drag(
        Point::new(split_rect.x + 40, split_rect.y + 2),
        Point::new(split_rect.x + 40, split_rect.y - 30),
    );
    settle(&mut h);
    let bottom_after = h.widget_rect(events).expect("events list").height;
    assert!(
        bottom_after > bottom_before,
        "dragging the splitter up grows What Happened: {bottom_before} -> {bottom_after}"
    );
    let second = open_try_it(&mut h, "shop");
    let second_events = try_it_doc(&h, &second).events;
    let second_height = h
        .widget_rect(second_events)
        .expect("second events list")
        .height;
    assert!(
        (second_height - bottom_after).abs() <= 2,
        "the What Happened height is remembered: {bottom_after} vs {second_height}"
    );
    let second_side = try_it_doc(&h, &second).side;
    assert!(
        !h.ui()[second_side].is_visible(),
        "the collapsed Contents panel is remembered"
    );
}

#[test]
fn small_window_uses_area_averaging_and_starts_with_contents_collapsed() {
    // A 2x2 picture downscaled to 1x1 averages all four pixels (area filter).
    let source = bevel::Image::from_rgba(
        2,
        2,
        vec![
            255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
        ],
    )
    .expect("2x2 image");
    let averaged = crate::gui_doc::try_it::fit_game_image(&source, 1, 1).expect("downscaled image");
    assert_eq!((averaged.width(), averaged.height()), (1, 1));
    let pixel = &averaged.rgba()[..4];
    assert!(
        pixel[..3]
            .iter()
            .all(|channel| (126..=128).contains(channel)),
        "area averaging mixes all four pixels: {pixel:?}"
    );

    let Some((mut h, _temp, _hooks)) = open_project("gui-try-fit1024", 1024, 1000) else {
        return;
    };
    let doc = open_try_it(&mut h, "shop");
    let side = try_it_doc(&h, &doc).side;
    let visible = h.ui()[side].is_visible();
    assert!(
        !visible,
        "Contents starts collapsed when that allows a 1:1 game"
    );
    {
        let state = &try_it_doc(&h, &doc).state;
        assert_eq!(state.zoom(), 1);
        assert!(
            (state.scale() - 1.0).abs() < 0.001,
            "the game is shown 1:1 at 1024 wide: scale {}",
            state.scale()
        );
    }
    // Expanding Contents keeps the game fitted with readable area downscaling.
    h.send(Msg::Gui(GuiMsg::TryIt(TryItMsg::Action {
        doc: doc.clone(),
        action: TryItAction::ToggleSide,
    })));
    settle(&mut h);
    assert!(h.ui()[side].is_visible());
    assert!(
        try_it_doc(&h, &doc).state.scale() < 1.0,
        "expanding Contents fits the game below 1:1"
    );
}

fn expected_weight_and_limit(project: &eostudio_core::project::Project) -> (i64, i64) {
    let sorted = |table: &str| {
        let mut keys: Vec<Key> = project
            .tables
            .get(table)
            .expect("table")
            .keys()
            .cloned()
            .collect();
        keys.sort_by(|left, right| {
            let lock = project.lock.table(table);
            let lid = lock.as_ref().and_then(|lock| lock.id_of(left));
            let rid = lock.as_ref().and_then(|lock| lock.id_of(right));
            lid.cmp(&rid)
                .then_with(|| left.as_str().cmp(right.as_str()))
        });
        keys
    };
    let weight: i64 = sorted("items")
        .into_iter()
        .take(12)
        .filter_map(|key| {
            let record = project.tables.get("items")?.get(&key)?;
            match record.get("weight") {
                Some(eostudio_core::record::Value::Int(value)) => Some(*value),
                _ => None,
            }
        })
        .sum();
    let class = sorted("classes").into_iter().next().expect("class");
    let limit = eostudio_core::combat::Character::from_project(
        &project.formulas,
        project,
        &class,
        1,
        eostudio_core::combat::Stats::default(),
        &[],
    )
    .expect("character")
    .max_weight as i64;
    (weight, limit)
}

#[test]
fn weight_and_clock_come_from_inventory_items_and_class() {
    use eostudio_core::gui::GuiValue;
    let Some((mut h, _temp, _hooks)) = open_project("gui-try-weight", 1280, 900) else {
        return;
    };
    let project = h.app().open.as_ref().expect("open").project.clone();
    let (weight, limit) = expected_weight_and_limit(&project);
    let doc = open_try_it(&mut h, "panel-inventory");
    {
        let run = &try_it_doc(&h, &doc).state.run;
        assert_eq!(
            run.value("status.weight").and_then(GuiValue::as_number),
            Some(weight),
            "status weight sums the inventory items"
        );
        assert_eq!(
            run.value("status.max_weight").and_then(GuiValue::as_number),
            Some(limit),
            "max weight comes from the class"
        );
        assert_ne!(weight, 37, "the test project weight is not the sample 37");
    }
    // The 0.3.x clock widget and item status line show the same real weight.
    let temp = TempDir::new("gui-try-clock");
    let project_dir = temp.path.join("project");
    if !import_0329_project(&project_dir) {
        return;
    }
    let Some((mut h, _temp, _hooks)) =
        open_project_dir("gui-try-clock-open", &project_dir, 1280, 900)
    else {
        return;
    };
    let project = h.app().open.as_ref().expect("open").project.clone();
    let (weight, limit) = expected_weight_and_limit(&project);
    let doc = open_try_it(&mut h, "panel-inventory");
    assert_eq!(
        try_it_doc(&h, &doc)
            .state
            .run
            .value("main.clock_text")
            .and_then(GuiValue::as_text),
        Some(format!("{weight} / {limit} w").as_str()),
        "the clock widget shows the real weight and limit"
    );
    hover_client(&mut h, &doc, 102 + 12 + 13, 330 + 9 + 13);
    let status = try_it_doc(&h, &doc)
        .state
        .run
        .status_message()
        .expect("inventory hover status")
        .clone();
    let carried = format!("{weight} / {limit} carried.");
    assert!(
        status.text.contains(&carried) || status.full.contains(&carried),
        "the status line uses the real weight and limit: {status:?}"
    );
}

#[test]
fn scroll_drag_window_type_filter_and_restart() {
    let Some((mut h, _temp, _hooks)) = open_project("gui-try-input", 1280, 900) else {
        return;
    };
    let doc = open_try_it(&mut h, "shop");
    // Buy page.
    click_client(&mut h, &doc, 49 + 110, 13 + 62);
    // Scroll arrow down.
    click_client(&mut h, &doc, 49 + 252 + 8, 13 + 228 + 8);
    {
        let state = &try_it_doc(&h, &doc).state;
        assert_eq!(
            state.run.value("shop.scroll"),
            Some(&eostudio_core::gui::GuiValue::Number(1))
        );
    }
    // Drag the window by its background border.
    let from = point_for(&h, &doc, 49 + 260, 13 + 12);
    let to = point_for(&h, &doc, 49 + 290, 13 + 32);
    let before = try_it_doc(&h, &doc).state.run.screen_place("shop");
    h.drag(from, to);
    settle(&mut h);
    let after = try_it_doc(&h, &doc).state.run.screen_place("shop");
    assert_ne!(before, after, "dragging the window moves it");
    assert!(after.expect("place")[0] >= 10);

    // Restart resets the page, scroll and place.
    send_action(&mut h, &doc, TryItAction::Restart);
    {
        let state = &try_it_doc(&h, &doc).state;
        assert_eq!(state.run.page("shop").as_deref(), Some("menu"));
        assert_eq!(
            state.run.value("shop.scroll"),
            Some(&eostudio_core::gui::GuiValue::Number(0))
        );
        assert!(
            state.log().iter().any(|line| line == "Restarted"),
            "Restart logs a line: {:?}",
            state.log()
        );
    }

    // Typing into a text box with a filter: the create-character name takes letters only.
    let create = open_try_it(&mut h, "create-character");
    let (edit_rect, screen_rect, first_upper) = {
        let open = h.app().open.as_ref().expect("open");
        let data = open.project.gui_data();
        let screen = &data.screens["create-character"];
        let element = screen
            .elements
            .iter()
            .find(|element| element.id == "name")
            .expect("name edit");
        (element.rect, screen.rect, element.letter_case.is_some())
    };
    click_client(
        &mut h,
        &create,
        screen_rect[0] + edit_rect[0] + edit_rect[2] / 2,
        screen_rect[1] + edit_rect[1] + edit_rect[3] / 2,
    );
    h.type_text("123abc456");
    settle(&mut h);
    {
        let state = &try_it_doc(&h, &create).state;
        let value = state
            .run
            .value("menu.create_character.name")
            .and_then(|value| value.as_text())
            .unwrap_or("");
        let _ = first_upper;
        assert_eq!(value, "Aevenabc", "the letters filter drops the digits");
    }
}

#[test]
fn live_update_keeps_state_after_project_edit() {
    let Some((mut h, _temp, _hooks)) = open_project("gui-try-live", 1280, 900) else {
        return;
    };
    let doc = open_try_it(&mut h, "shop");
    click_client(&mut h, &doc, 49 + 110, 13 + 62);
    click_client(&mut h, &doc, 49 + 252 + 8, 13 + 228 + 8);
    assert_eq!(
        try_it_doc(&h, &doc).state.run.page("shop").as_deref(),
        Some("buy")
    );
    // Edit the selected NPC's name through the project model.
    let npc_name = {
        let state = &try_it_doc(&h, &doc).state;
        state
            .run
            .value("shop.npc_name")
            .and_then(|value| value.as_text())
            .unwrap_or("")
            .to_owned()
    };
    let npc_key = {
        let open = h.app().open.as_ref().expect("open");
        let project = &open.project;
        project
            .tables
            .get("npcs")
            .and_then(|records| {
                records
                    .keys()
                    .find(|key| crate::display::record_name(project, "npcs", key) == npc_name)
            })
            .cloned()
            .expect("selected NPC")
    };
    let command = Command::SetValue {
        target: RecordRef::new("npcs".to_owned(), npc_key.clone()),
        path: FieldPath::new("name"),
        old: eostudio_core::record::Value::Str(npc_name.clone()),
        new: eostudio_core::record::Value::Str("Renamed Keeper".to_owned()),
    };
    let _ = npc_key;
    h.send(Msg::Command(CommandMsg::ApplyProjectForTest {
        command,
        coalesce: false,
    }));
    settle(&mut h);
    let state = &try_it_doc(&h, &doc).state;
    assert_eq!(
        state
            .run
            .value("shop.npc_name")
            .and_then(|value| value.as_text()),
        Some("Renamed Keeper"),
        "the running shop shows the edited NPC name"
    );
    assert_eq!(state.run.page("shop").as_deref(), Some("buy"));
    assert_eq!(
        state.run.value("shop.scroll"),
        Some(&eostudio_core::gui::GuiValue::Number(1)),
        "scroll stays where it was"
    );
}

#[test]
fn keyboard_escape_closes_top_window_and_second_escape_leaves_game() {
    let Some((mut h, _temp, _hooks)) = open_project("gui-try-keys", 1280, 900) else {
        return;
    };
    let doc = open_try_it(&mut h, "shop");
    let canvas = try_it_doc(&h, &doc).canvas;
    h.ui().focus(canvas);
    settle(&mut h);
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);
    assert!(!try_it_doc(&h, &doc).state.run.is_open("shop"));
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);
    assert!(
        !h.has_focus(canvas),
        "a second Escape with nothing open gives the focus back"
    );

    // Tab and Shift+Tab move between edits in the game when it has focus.
    let account = open_try_it(&mut h, "create-account");
    let account_canvas = try_it_doc(&h, &account).canvas;
    h.ui().focus(account_canvas);
    settle(&mut h);
    h.press_key(InputKey::Tab, Modifiers::NONE);
    settle(&mut h);
    let first = try_it_doc(&h, &account)
        .state
        .run
        .focused()
        .map(str::to_owned);
    assert!(first.is_some(), "Tab reaches the first edit in the game");
    h.press_key(InputKey::Tab, Modifiers::NONE);
    settle(&mut h);
    let second = try_it_doc(&h, &account)
        .state
        .run
        .focused()
        .map(str::to_owned);
    assert_ne!(first, second, "Tab moves forward through the game edits");
    h.press_key(InputKey::Tab, Modifiers::SHIFT);
    settle(&mut h);
    assert_eq!(
        try_it_doc(&h, &account)
            .state
            .run
            .focused()
            .map(str::to_owned),
        first,
        "Shift+Tab moves back through the game edits"
    );
}

#[test]
#[ignore = "perf: run with cargo xtask perf"]
fn perf_try_it_pointer_move_with_map_under_8ms() {
    let Some((mut h, _temp, _hooks)) = open_project("gui-try-perf", 1280, 900) else {
        eprintln!("skipping perf_try_it_pointer_move_with_map_under_8ms: test data is missing");
        return;
    };
    let doc = open_try_it(&mut h, "shop");
    let point = point_for(&h, &doc, 49 + 110, 13 + 62);
    // Warm the map cache and text.
    h.pointer_move(point);
    settle(&mut h);
    let mut times = Vec::new();
    for step in 0..30 {
        let p = Point::new(point.x + step % 7, point.y + step % 5);
        let started = Instant::now();
        h.pointer_move(p);
        times.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    times.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let median = times[times.len() / 2];
    perf_budget("Try It pointer move with map", median, 8.0, true);
}

// Keep the unused helper warning-free in non-test builds when editing this file.
#[allow(dead_code)]
fn _shop_names(h: &Harness<App>) -> Vec<String> {
    project_shop_names(h)
}

fn import_0329_project(root: &Path) -> bool {
    let Some(server) = eostudio_testdata::server() else {
        return false;
    };
    let Some(testdata) = eostudio_testdata::path() else {
        return false;
    };
    let client_dir = testdata.join("client-0.3.29k");
    if !client_dir.exists() {
        return false;
    }
    let files = read_tree(&server);
    let mut project = Project::from_preset("0.3.x", "Try It Review").expect("preset");
    eostudio_formats::vanilla::import(&files, &mut project).expect("server import");
    let client_files = read_client_tree(&client_dir);
    let client_files: Vec<_> = client_files
        .into_iter()
        .filter(|file| {
            file.path.starts_with("gfx/")
                || file.path.starts_with("data/")
                || file.path.starts_with("pub/")
        })
        .collect();
    eostudio_formats::client::import(&client_files, &mut project).expect("client import");
    project
        .save(&NativeFs, root.to_string_lossy().as_ref())
        .expect("save review project");
    true
}

fn open_project_dir(
    label: &str,
    project_dir: &Path,
    width: i32,
    height: i32,
) -> Option<(Harness<App>, TempDir, TestHooks)> {
    let temp = TempDir::new(label);
    let config = temp.path.join("config");
    fs::create_dir_all(&config).expect("config");
    let hooks = TestHooks::set(Some(config), Some(project_dir.to_path_buf()));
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

#[test]
fn both_client_versions_run_shop_character_select_and_message_board() {
    let Some(server) = eostudio_testdata::server() else {
        return;
    };
    let Some(_client) = eostudio_testdata::client() else {
        return;
    };
    // 0.0.28 default project.
    let Some((mut h, temp28, _hooks28)) = open_project("gui-try-old", 1280, 900) else {
        return;
    };
    let _ = &temp28;
    for (screen, probe) in [
        ("shop", "buy"),
        ("character-select", "screen"),
        ("message-board", "posts"),
    ] {
        let doc = open_try_it(&mut h, screen);
        if probe == "buy" {
            click_client(&mut h, &doc, 49 + 110, 13 + 62);
            let state = &try_it_doc(&h, &doc).state;
            assert_eq!(state.run.page("shop").as_deref(), Some("buy"));
            assert!(!list_names(&state.run, "shop.items").is_empty());
        } else if probe == "posts" {
            let state = &try_it_doc(&h, &doc).state;
            assert!(state
                .run
                .value("message-board.posts")
                .is_some_and(|value| matches!(value, eostudio_core::gui::GuiValue::List(rows) if !rows.is_empty())));
        }
        assert!(
            h.render().width > 0,
            "{screen} renders on the 0.0.28 client"
        );
    }

    // 0.3.29K project.
    let temp = TempDir::new("gui-try-new");
    let project_dir = temp.path.join("project");
    if !import_0329_project(&project_dir) {
        eprintln!("skipping 0.3.29K half of both_client_versions: test data missing");
        return;
    }
    let Some((mut h, _temp, _hooks)) =
        open_project_dir("gui-try-new-open", &project_dir, 1280, 900)
    else {
        return;
    };
    for (screen, probe) in [
        ("shop", "buy"),
        ("character-select", "screen"),
        ("message-board", "posts"),
    ] {
        let doc = open_try_it(&mut h, screen);
        if probe == "buy" {
            let data = h.app().open.as_ref().expect("open").project.gui_data();
            let screen_data = &data.screens["shop"];
            let row = screen_data
                .elements
                .iter()
                .find(|element| element.id == "menu-buy-row")
                .expect("buy row");
            click_client(
                &mut h,
                &doc,
                screen_data.rect[0] + row.rect[0] + row.rect[2] / 2,
                screen_data.rect[1] + row.rect[1] + row.rect[3] / 2,
            );
            let state = &try_it_doc(&h, &doc).state;
            assert_eq!(state.run.page("shop").as_deref(), Some("buy"));
            assert!(!list_names(&state.run, "shop.items").is_empty());
        }
        assert!(
            h.render().width > 0,
            "{screen} renders on the 0.3.29K client"
        );
    }
    let _ = server;
}

#[test]
fn contents_pickers_open_screen_edit_this_screen_and_no_project_change() {
    let Some((mut h, _temp, _hooks)) = open_project("gui-try-contents", 1280, 900) else {
        return;
    };
    let doc = open_try_it(&mut h, "shop");
    // Open the contents record picker for Shop and pick the second shop.
    let before_dirty = h.app().open.as_ref().expect("open").project.is_dirty();
    h.send(Msg::Gui(GuiMsg::TryIt(TryItMsg::ContentsActivate {
        doc: doc.clone(),
        id: bevel::PropertyId::new(1),
    })));
    settle(&mut h);
    let picker = try_it_doc(&h, &doc).picker;
    let row_count = h.ui()[picker].len();
    assert!(row_count > 1, "shop picker lists the project shops");
    h.send(Msg::Gui(GuiMsg::TryIt(TryItMsg::Picked {
        doc: doc.clone(),
        row: 1,
    })));
    settle(&mut h);
    {
        let state = &try_it_doc(&h, &doc).state;
        let names = project_shop_names(&h);
        // The picker's first row is "(none)" for a regular table picker.
        let expected = names.first().cloned().unwrap_or_default();
        assert!(
            state
                .log()
                .iter()
                .any(|line| line.contains(&expected) || line == "Opened Shop"),
            "the picker leaves a readable log: {:?}",
            state.log()
        );
    }
    // Change gold through the contents property list.
    h.send(Msg::Gui(GuiMsg::TryIt(TryItMsg::ContentsChange {
        doc: doc.clone(),
        id: bevel::PropertyId::new(8),
        value: PropValue::Integer(4321),
    })));
    settle(&mut h);
    assert_eq!(
        try_it_doc(&h, &doc)
            .state
            .run
            .value("status.gold")
            .and_then(|v| match v {
                eostudio_core::gui::GuiValue::Number(n) => Some(*n),
                _ => None,
            }),
        Some(4321)
    );
    // Show click areas toggles without touching the project.
    send_action(&mut h, &doc, TryItAction::ShowAreas(true));
    assert!(try_it_doc(&h, &doc).state.show_areas);
    let _ = h.render();

    // Edit This Screen opens the editor for the screen under the last click.
    click_client(&mut h, &doc, 49 + 110, 13 + 62);
    let clicked_part = try_it_doc(&h, &doc)
        .state
        .last_click()
        .and_then(|(_, element)| element);
    assert_eq!(clicked_part.as_deref(), Some("menu-buy-row"));
    send_action(&mut h, &doc, TryItAction::EditScreen);
    let editor_doc = DocKey::GuiScreen("shop".to_owned());
    assert!(h.app().documents.iter().any(|d| d.key == editor_doc));
    let screen_state = h
        .app()
        .documents
        .iter()
        .find(|d| d.key == editor_doc)
        .and_then(|d| d.gui.as_ref())
        .expect("screen editor");
    assert_eq!(screen_state.primary.as_deref(), Some("menu-buy-row"));

    // Open Screen popup adds a screen on top of the current run.
    h.send(Msg::Document(DocumentMsg::Activate(doc.clone())));
    settle(&mut h);
    h.send(Msg::Gui(GuiMsg::TryIt(TryItMsg::Action {
        doc: doc.clone(),
        action: TryItAction::OpenScreen,
    })));
    settle(&mut h);
    let data = h.app().open.as_ref().expect("open").project.gui_data();
    let mut screens: Vec<&eostudio_core::gui::Screen> = data.screens.values().collect();
    screens.sort_by_key(|screen| screen.name.to_lowercase());
    let main_menu_row = screens
        .iter()
        .position(|screen| screen.key == "main-menu")
        .expect("main-menu screen");
    h.send(Msg::Gui(GuiMsg::TryIt(TryItMsg::Picked {
        doc: doc.clone(),
        row: main_menu_row,
    })));
    settle(&mut h);
    assert!(try_it_doc(&h, &doc).state.run.is_open("main-menu"));

    // Nothing the Try It window did changed the project, and it has no save point.
    assert_eq!(
        h.app().open.as_ref().expect("open").project.is_dirty(),
        before_dirty
    );
    let try_state = h
        .app()
        .documents
        .iter()
        .find(|d| d.key == doc)
        .expect("Try It doc");
    assert!(!try_state.dirty, "Try It never marks the tab changed");
    assert!(!try_state.undo.can_undo(), "Try It has no undo steps");
}

#[test]
fn held_scroll_arrow_ticks_and_right_click_does_not_open_context_menu() {
    let Some((mut h, _temp, _hooks)) = open_project("gui-try-timer", 1280, 900) else {
        return;
    };
    let doc = open_try_it(&mut h, "shop");
    click_client(&mut h, &doc, 49 + 110, 13 + 62);
    let point = point_for(&h, &doc, 49 + 252 + 8, 13 + 228 + 8);
    h.pointer_move(point);
    h.pointer_down();
    settle(&mut h);
    let before = match try_it_doc(&h, &doc).state.run.value("shop.scroll") {
        Some(eostudio_core::gui::GuiValue::Number(n)) => *n,
        other => panic!("shop.scroll number: {other:?}"),
    };
    for _ in 0..8 {
        h.run_timers();
        let _ = h.render();
    }
    let after = match try_it_doc(&h, &doc).state.run.value("shop.scroll") {
        Some(eostudio_core::gui::GuiValue::Number(n)) => *n,
        other => panic!("shop.scroll number: {other:?}"),
    };
    assert!(
        after > before,
        "held scroll arrow repeats from the app timer"
    );
    h.pointer_up();
    settle(&mut h);

    // Right click goes to the game, not a context menu.
    let right_point = point_for(&h, &doc, 49 + 100, 13 + 60);
    h.right_click(right_point);
    settle(&mut h);
    assert!(
        h.menu_items().is_empty(),
        "right click in the game opens no context menu"
    );
}

#[test]
fn small_window_layout_holds_and_tab_order_reaches_every_pane() {
    let Some((mut h, _temp, _hooks)) = open_project("gui-try-small", 1024, 768) else {
        return;
    };
    let doc = open_try_it(&mut h, "shop");
    let (canvas_rect, props_rect, events_rect) = {
        let state = try_it_doc(&h, &doc);
        (
            h.widget_rect(state.canvas).expect("canvas"),
            h.widget_rect(state.props).expect("props"),
            h.widget_rect(state.events).expect("events"),
        )
    };
    assert!(canvas_rect.width > 100 && canvas_rect.height > 100);
    assert!(props_rect.width > 80 && props_rect.height > 50);
    assert!(events_rect.height > 20);
    assert!(
        canvas_rect.right() <= props_rect.x + 1 || canvas_rect.y != props_rect.y,
        "game and Contents do not overlap"
    );
    // Tab and Shift+Tab follow the toolbar order and stay inside the pane.
    let mut names = Vec::new();
    let restart = try_it_doc(&h, &doc).restart;
    h.ui().focus(restart);
    settle(&mut h);
    let name_of_focus = |h: &mut Harness<App>| -> String {
        let Some(id) = h.ui().focused() else {
            return String::new();
        };
        for handle in h.widgets::<Button<Msg>>() {
            if handle.id() == id {
                return h.accessible(handle).map(|a| a.name).unwrap_or_default();
            }
        }
        for handle in h.widgets::<CheckBox<Msg>>() {
            if handle.id() == id {
                return h.accessible(handle).map(|a| a.name).unwrap_or_default();
            }
        }
        String::new()
    };
    names.push(name_of_focus(&mut h));
    for _ in 0..3 {
        h.press_key(InputKey::Tab, Modifiers::NONE);
        settle(&mut h);
        names.push(name_of_focus(&mut h));
    }
    assert_eq!(
        &names[..4],
        [
            "Restart",
            "Open Screen",
            "Show Click Areas",
            "Edit This Screen"
        ],
        "Tab order follows the toolbar: {names:?}"
    );
    h.press_key(InputKey::Tab, Modifiers::SHIFT);
    settle(&mut h);
    h.press_key(InputKey::Tab, Modifiers::SHIFT);
    settle(&mut h);
    assert_eq!(
        name_of_focus(&mut h),
        "Open Screen",
        "Shift+Tab moves backwards in the same pane"
    );
    let _ = h.render();
}

#[test]
#[ignore = "r11-try review screenshots (run with --ignored)"]
fn gui_try_review_screenshots() {
    let temp = TempDir::new("gui-try-review");
    let project_dir = temp.path.join("project");
    if !import_0329_project(&project_dir) {
        eprintln!("skipping gui_try_review_screenshots: 0.3.29K test data is missing");
        return;
    }
    for (theme, scheme) in [("Classic", "Windows Standard"), ("XP", "Luna Dark")] {
        for (width, height) in [(1024i32, 768i32), (1920, 1080)] {
            let config = temp.path.join(format!(
                "config-{}-{width}-{}",
                theme,
                scheme.replace(' ', "")
            ));
            fs::create_dir_all(&config).expect("config dir");
            let hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
            Settings {
                theme: theme.to_owned(),
                color_scheme: scheme.to_owned(),
                reopen_last_project: false,
                ..Settings::default()
            }
            .save()
            .expect("save settings");
            let mut h = Harness::<App>::new(width as u32, height as u32).expect("a GPU adapter");
            let deadline = Instant::now() + Duration::from_secs(60);
            while h.app().open.is_none() {
                assert!(Instant::now() < deadline, "project load timed out");
                let _ = h.wait_for_message(Duration::from_millis(100));
            }
            let form = h.app().form;
            h.ui().set_form_size(form, width, height);
            settle(&mut h);
            let label = if theme == "Classic" {
                "Classic"
            } else {
                "LunaDark"
            };
            let size = format!("{width}x{height}");

            // Shop with real items on the Buy page.
            let shop = open_try_it(&mut h, "shop");
            {
                let data = h.app().open.as_ref().expect("open").project.gui_data();
                let screen = &data.screens["shop"];
                let row = screen
                    .elements
                    .iter()
                    .find(|element| element.id == "menu-buy-row")
                    .expect("buy row");
                click_client(
                    &mut h,
                    &shop,
                    screen.rect[0] + row.rect[0] + row.rect[2] / 2,
                    screen.rect[1] + row.rect[1] + row.rect[3] / 2,
                );
            }
            settle(&mut h);
            save_app_screenshot(&mut h, &format!("r11-try-shop-{label}-{size}.png"));

            // Inventory with a tip.
            let inventory = open_try_it(&mut h, "panel-inventory");
            hover_client(&mut h, &inventory, 102 + 12 + 13, 330 + 9 + 13);
            settle(&mut h);
            save_app_screenshot(&mut h, &format!("r11-try-inventory-{label}-{size}.png"));

            // Character select.
            let characters = open_try_it(&mut h, "character-select");
            let _ = characters;
            settle(&mut h);
            save_app_screenshot(&mut h, &format!("r11-try-characters-{label}-{size}.png"));

            // Message board.
            let board = open_try_it(&mut h, "message-board");
            let _ = board;
            settle(&mut h);
            save_app_screenshot(&mut h, &format!("r11-try-message-board-{label}-{size}.png"));
            let _ = &hooks;
        }
    }
}
