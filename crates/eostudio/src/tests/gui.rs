//! GUI Editor (r10-editor) regression tests.

use super::harness::*;

use crate::msg::{DocumentMsg, GuiMsg, Msg};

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

#[test]
fn opens_the_shop_screen_and_draws_it() {
    let Some((mut h, _temp, _hooks)) = open_project("gui-smoke", 1280, 900) else {
        eprintln!("skipping opens_the_shop_screen_and_draws_it: test data is missing");
        return;
    };
    let doc = DocKey::GuiScreen("shop".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    settle(&mut h);
    assert!(h.app().documents.iter().any(|document| document.key == doc));
}

use crate::msg::{DockMsg, GuiPickerMode, GuiToolAction, MenuMsg, ProblemsMsg, TreeMsg};
use crate::settings::Settings;
use bevel::{Modifiers, PropertyId, Value as PropValue};
use eostudio_core::gui::{self, Screen};
use eostudio_core::project::{NativeFs, Project};

fn open_shop(h: &mut Harness<App>) -> DocKey {
    let doc = DocKey::GuiScreen("shop".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    settle(h);
    doc
}

fn shop_screen(h: &Harness<App>) -> Screen {
    h.app()
        .open
        .as_ref()
        .expect("open")
        .project
        .gui_data()
        .screens
        .get("shop")
        .cloned()
        .expect("shop screen")
}

fn element<'a>(screen: &'a Screen, id: &str) -> &'a eostudio_core::gui::Element {
    screen
        .elements
        .iter()
        .find(|element| element.id == id)
        .unwrap_or_else(|| panic!("element {id}"))
}

fn select_part(h: &mut Harness<App>, doc: &DocKey, part: &str) {
    h.send(Msg::Gui(GuiMsg::SelectPart {
        doc: doc.clone(),
        part: Some(part.to_owned()),
    }));
    settle(h);
}

fn part_row_index(h: &Harness<App>, doc: &DocKey, element_id: &str) -> usize {
    screen_doc(h, doc)
        .parts_rows
        .iter()
        .position(|row| {
            matches!(row, crate::gui_doc::GuiPartRow::Part { element, .. } if element == element_id)
        })
        .unwrap_or_else(|| panic!("part row for {element_id}"))
}

fn raw_mnemonic_widgets(h: &mut Harness<App>) -> Vec<String> {
    let mut bad = Vec::new();
    macro_rules! scan {
        ($ty:ty, $name:expr) => {{
            for handle in h.widgets::<$ty>() {
                if !h.ui()[handle].is_visible() {
                    continue;
                }
                if let Some(acc) = h.accessible(handle) {
                    if acc.name.contains('&') {
                        bad.push(format!("{}: {}", $name, acc.name));
                    }
                    if let Some(value) = acc.value.as_deref()
                        && value.contains('&')
                    {
                        bad.push(format!("{} value: {}", $name, value));
                    }
                }
            }
        }};
    }
    scan!(bevel::Label, "Label");
    scan!(bevel::Button<Msg>, "Button");
    scan!(bevel::CheckBox<Msg>, "CheckBox");
    scan!(bevel::RadioButton<Msg>, "RadioButton");
    scan!(bevel::GroupBox, "GroupBox");
    bad
}

fn screen_doc<'a>(h: &'a Harness<App>, doc: &DocKey) -> &'a crate::gui_doc::GuiScreenDoc {
    h.app()
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .and_then(|document| document.gui.as_ref())
        .expect("screen document")
}

#[test]
fn interface_tree_lists_groups_screens_and_changed_marks() {
    let Some((mut h, _temp, _hooks)) = open_project("gui-tree", 1280, 900) else {
        return;
    };
    let tree = h.app().project_tree;
    if let Some(root) = h.ui()[tree].find("table:interface") {
        h.send(Msg::Tree(TreeMsg::Expand(root)));
        settle(&mut h);
    }
    assert!(
        h.ui()[tree].find("table:interface").is_some(),
        "Interface section exists"
    );
    for group in ["menu", "main", "panels", "windows", "boxes"] {
        let key = format!("gui-group:{group}");
        if let Some(node) = h.ui()[tree].find(&key) {
            h.send(Msg::Tree(TreeMsg::Expand(node)));
        }
    }
    settle(&mut h);
    assert!(
        h.ui()[tree].find("gui-screen:shop").is_some(),
        "Shop is in the tree"
    );
    assert!(
        h.ui()[tree].find("gui-screen:main-menu").is_some(),
        "Main Menu is in the tree"
    );
    assert!(h.ui()[tree].find("gui-screen:message-box").is_some());
    assert!(h.ui()[tree].find("gui-theme").is_some());
    let shop = shop_screen(&h);
    assert!(shop.elements.len() > 5);

    // A changed screen is marked.
    let doc = open_shop(&mut h);
    select_part(&mut h, &doc, "title");
    h.send(Msg::Gui(GuiMsg::PropertyChange {
        doc: doc.clone(),
        id: PropertyId::new(21),
        value: PropValue::Integer(40),
    }));
    settle(&mut h);
    let tree = h.app().project_tree;
    let node = h.ui()[tree]
        .find("gui-screen:shop")
        .expect("shop row after change");
    assert_eq!(h.ui()[tree].detail(node), Some("Changed"));
}

#[test]
fn opens_every_builtin_screen() {
    let Some((mut h, _temp, _hooks)) = open_project("gui-all-screens", 1280, 900) else {
        return;
    };
    let preset = h
        .app()
        .open
        .as_ref()
        .expect("open")
        .project
        .manifest
        .preset
        .clone();
    let keys: Vec<String> = gui::builtin_for_preset(&preset)
        .screens
        .keys()
        .cloned()
        .collect();
    assert!(
        keys.len() >= 30,
        "expected the built-in screens: {}",
        keys.len()
    );
    for key in keys {
        let doc = DocKey::GuiScreen(key.clone());
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        settle(&mut h);
        let (previews, surface) = {
            let state = screen_doc(&h, &doc);
            (state.previews.len(), state.surface)
        };
        assert!(previews > 0, "{key} has previews");
        assert!(
            h.ui()[surface].background_image().is_some(),
            "{key} draws its background"
        );
        h.send(Msg::Dock(DockMsg::CloseRequested(doc.panel_id())));
        settle(&mut h);
    }
}

#[test]
fn moves_parts_with_undo_redo_and_saves_and_reloads() {
    let Some((mut h, _temp, _hooks)) = open_project("gui-move", 1280, 900) else {
        return;
    };
    let doc = open_shop(&mut h);
    let project_dir = h.app().open.as_ref().expect("open").path.clone();
    let before = element(&shop_screen(&h), "title").rect;

    // Select by clicking on the drawing surface.
    let surface = screen_doc(&h, &doc).surface;
    let scale = h.ui()[surface].zoom_percent() as f32 / 100.0;
    let offset = h.ui()[surface].view_offset();
    let origin = (
        screen_doc(&h, &doc).surface_origin_x,
        screen_doc(&h, &doc).surface_origin_y,
    );
    let rect = h.widget_rect(surface).expect("surface shown");
    let abs = before;
    let click = Point::new(
        rect.x + offset.x + ((origin.0 + abs[0] + abs[2] / 2) as f32 * scale).round() as i32,
        rect.y + offset.y + ((origin.1 + abs[1] + abs[3] / 2) as f32 * scale).round() as i32,
    );
    h.click(click);
    settle(&mut h);
    assert_eq!(
        screen_doc(&h, &doc).primary.as_deref(),
        Some("title"),
        "clicking the title selects it"
    );

    // Drag it; the move is one undo step and shows the quiet info line once.
    let scale = h.ui()[surface].zoom_percent() as f32 / 100.0;
    let dx = ((16.0 * scale).round() as i32).max(8);
    let dy = ((8.0 * scale).round() as i32).max(4);
    h.drag(click, Point::new(click.x + dx, click.y + dy));
    settle(&mut h);
    let after = element(&shop_screen(&h), "title").rect;
    assert_ne!(after, before);
    assert!(
        !screen_doc(&h, &doc).info_message.is_empty(),
        "moving explains that the export is needed"
    );

    // Undo and redo.
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert_eq!(element(&shop_screen(&h), "title").rect, before);
    h.send(Msg::Menu(MenuMsg::Redo));
    settle(&mut h);
    assert_eq!(element(&shop_screen(&h), "title").rect, after);

    // Save writes the overlay and a fresh load reads it back.
    h.send(Msg::Menu(MenuMsg::Save));
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        settle(&mut h);
        let dirty = h
            .app()
            .open
            .as_ref()
            .is_some_and(|open| open.project.is_dirty());
        if !dirty || Instant::now() >= deadline {
            break;
        }
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
    assert!(!h.app().open.as_ref().unwrap().project.is_dirty(), "saved");
    let file = project_dir.join("gui/screens/shop.toml");
    assert!(file.exists(), "overlay screen file written");
    let loaded = Project::load(&NativeFs, project_dir.to_string_lossy().as_ref()).expect("reload");
    let reloaded = loaded.gui_data();
    assert_eq!(element(&reloaded.screens["shop"], "title").rect, after);
}

#[test]
fn keyboard_arrows_move_and_undo() {
    let Some((mut h, _temp, _hooks)) = open_project("gui-keys", 1280, 900) else {
        return;
    };
    let doc = open_shop(&mut h);
    let surface = screen_doc(&h, &doc).surface;
    h.focus_widget(surface);
    h.press_key(InputKey::Tab, Modifiers::NONE);
    settle(&mut h);
    let selected = screen_doc(&h, &doc).primary.clone();
    assert!(selected.is_some(), "Tab selects a part");
    let id = selected.unwrap();
    let before = element(&shop_screen(&h), &id).rect;
    h.press_key(InputKey::Right, Modifiers::NONE);
    h.press_key(InputKey::Down, Modifiers::NONE);
    settle(&mut h);
    let after = element(&shop_screen(&h), &id).rect;
    assert_eq!(after[0], before[0] + 1);
    assert_eq!(after[1], before[1] + 1);
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    // Each key press is its own step: the last Down is undone first.
    assert_eq!(element(&shop_screen(&h), &id).rect[0], before[0] + 1);
    assert_eq!(element(&shop_screen(&h), &id).rect[1], before[1]);
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert_eq!(element(&shop_screen(&h), &id).rect, before);
}

#[test]
fn every_property_kind_shows_and_edits_and_resets() {
    let Some((mut h, _temp, _hooks)) = open_project("gui-props", 1280, 900) else {
        return;
    };
    let doc = open_shop(&mut h);
    // An image/button shows the Picture group; a label shows the Text group.
    select_part(&mut h, &doc, "background");
    let props_handle = screen_doc(&h, &doc).props;
    let rows = h.ui()[props_handle].rows().to_vec();
    fn names(rows: &[bevel::PropertyRow], out: &mut Vec<String>) {
        for row in rows {
            out.push(row.name().to_owned());
            names(row.children_rows(), out);
        }
    }
    let mut names_list = Vec::new();
    names(&rows, &mut names_list);
    for wanted in [
        "Name",
        "Left",
        "Picture",
        "State",
        "Opacity",
        "Tile",
        "Click Area",
        "Drag",
        "Action",
        "Message",
    ] {
        assert!(
            names_list.iter().any(|name| name == wanted),
            "missing property {wanted}: {names_list:?}"
        );
    }
    // Categories in the requested order.
    let categories: Vec<&str> = rows.iter().filter_map(|row| row.category_label()).collect();
    let category_names: Vec<&str> = rows
        .iter()
        .filter(|row| matches!(row.kind(), bevel::PropertyKind::Category))
        .map(bevel::PropertyRow::name)
        .collect();
    for wanted in [
        "Place",
        "Picture",
        "Click Area",
        "When Shown",
        "Behavior",
        "Status Bar Message",
    ] {
        assert!(
            category_names.contains(&wanted),
            "missing group {wanted}: {category_names:?}"
        );
    }
    let _ = categories;
    assert!(
        h.ui()[props_handle].selected_description().is_some(),
        "description line shows the selected property"
    );
    // Tile on the image is valid.
    h.send(Msg::Gui(GuiMsg::PropertyChange {
        doc: doc.clone(),
        id: PropertyId::new(44),
        value: PropValue::Bool(true),
    }));
    settle(&mut h);
    assert!(element(&shop_screen(&h), "background").tile);
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);

    select_part(&mut h, &doc, "title");
    let rows = h.ui()[props_handle].rows().to_vec();
    let mut names_list = Vec::new();
    names(&rows, &mut names_list);
    for wanted in ["Text", "Style", "Text Color"] {
        assert!(
            names_list.iter().any(|name| name == wanted),
            "missing property {wanted}: {names_list:?}"
        );
    }
    let category_names: Vec<&str> = rows
        .iter()
        .filter(|row| matches!(row.kind(), bevel::PropertyKind::Category))
        .map(bevel::PropertyRow::name)
        .collect();
    for wanted in [
        "Place",
        "Text",
        "Click Area",
        "When Shown",
        "Behavior",
        "Status Bar Message",
    ] {
        assert!(
            category_names.contains(&wanted),
            "missing group {wanted}: {category_names:?}"
        );
    }

    // Integer
    h.send(Msg::Gui(GuiMsg::PropertyChange {
        doc: doc.clone(),
        id: PropertyId::new(21),
        value: PropValue::Integer(120),
    }));
    settle(&mut h);
    assert_eq!(element(&shop_screen(&h), "title").rect[0], 120);
    {
        let rows = h.ui()[props_handle].rows().to_vec();
        let place = rows
            .iter()
            .find(|row| row.name() == "Place")
            .expect("Place group");
        let left = place
            .children_rows()
            .iter()
            .find(|row| row.name() == "Left")
            .expect("Left row");
        assert!(left.is_changed(), "changed property is marked");
    }
    // Multiline text
    h.send(Msg::Gui(GuiMsg::PropertyChange {
        doc: doc.clone(),
        id: PropertyId::new(60),
        value: PropValue::Text("Hello".to_owned()),
    }));
    settle(&mut h);
    assert_eq!(
        element(&shop_screen(&h), "title").text.as_deref(),
        Some("Hello")
    );
    // Enum (style)
    h.send(Msg::Gui(GuiMsg::PropertyChange {
        doc: doc.clone(),
        id: PropertyId::new(62),
        value: PropValue::Enum(0),
    }));
    settle(&mut h);
    assert!(element(&shop_screen(&h), "title").style.is_none());
    // Bool (underline on the label)
    h.send(Msg::Gui(GuiMsg::PropertyChange {
        doc: doc.clone(),
        id: PropertyId::new(63),
        value: PropValue::Bool(true),
    }));
    settle(&mut h);
    assert_eq!(element(&shop_screen(&h), "title").underline, Some(true));
    // Color (text colour)
    h.send(Msg::Gui(GuiMsg::PropertyChange {
        doc: doc.clone(),
        id: PropertyId::new(69),
        value: PropValue::Color(bevel::Color::rgb(0x112233)),
    }));
    settle(&mut h);
    assert_eq!(
        element(&shop_screen(&h), "title").color.as_deref(),
        Some("#112233")
    );
    // Status bar message
    h.send(Msg::Gui(GuiMsg::PropertyChange {
        doc: doc.clone(),
        id: PropertyId::new(280),
        value: PropValue::Text("{shop.npc_name}".to_owned()),
    }));
    settle(&mut h);
    assert_eq!(
        element(&shop_screen(&h), "title").hint.as_deref(),
        Some("{shop.npc_name}")
    );
    // Action enum
    h.send(Msg::Gui(GuiMsg::PropertyChange {
        doc: doc.clone(),
        id: PropertyId::new(250),
        value: PropValue::Enum(1),
    }));
    settle(&mut h);
    assert!(element(&shop_screen(&h), "title").action.is_some());
    // Undo every change back one step each (seven changes).
    for _ in 0..7 {
        h.send(Msg::Menu(MenuMsg::Undo));
        settle(&mut h);
    }
    let builtin = gui::builtin().screens["shop"].clone();
    let original = element(&builtin, "title");
    let restored_screen = shop_screen(&h);
    let now = element(&restored_screen, "title");
    assert_eq!(now.rect, original.rect);
    assert_eq!(now.text, original.text);
    assert_eq!(now.style, original.style);
    assert_eq!(now.underline, original.underline);
    assert_eq!(now.color, original.color);
    assert_eq!(now.hint, original.hint);
    assert_eq!(now.action, original.action);

    // Reset one property.
    h.send(Msg::Gui(GuiMsg::PropertyChange {
        doc: doc.clone(),
        id: PropertyId::new(21),
        value: PropValue::Integer(77),
    }));
    settle(&mut h);
    h.send(Msg::Gui(GuiMsg::PropertyReset {
        doc: doc.clone(),
        id: PropertyId::new(21),
    }));
    settle(&mut h);
    assert_eq!(element(&shop_screen(&h), "title").rect, original.rect);
    {
        let rows = h.ui()[props_handle].rows().to_vec();
        let place = rows
            .iter()
            .find(|row| row.name() == "Place")
            .expect("Place group");
        let left = place
            .children_rows()
            .iter()
            .find(|row| row.name() == "Left")
            .expect("Left row");
        assert!(!left.is_changed(), "reset property is no longer marked");
    }

    // Reset the part and then the whole screen.
    h.send(Msg::Gui(GuiMsg::PropertyChange {
        doc: doc.clone(),
        id: PropertyId::new(60),
        value: PropValue::Text("Changed".to_owned()),
    }));
    settle(&mut h);
    h.send(Msg::Gui(GuiMsg::Tool {
        doc: doc.clone(),
        action: GuiToolAction::ResetPart,
    }));
    settle(&mut h);
    assert_eq!(element(&shop_screen(&h), "title").text, original.text);
    h.send(Msg::Gui(GuiMsg::PropertyChange {
        doc: doc.clone(),
        id: PropertyId::new(60),
        value: PropValue::Text("Changed".to_owned()),
    }));
    settle(&mut h);
    h.send(Msg::Gui(GuiMsg::Tool {
        doc: doc.clone(),
        action: GuiToolAction::ResetScreen,
    }));
    settle(&mut h);
    assert_eq!(element(&shop_screen(&h), "title").text, original.text);
    assert!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .gui
            .screens
            .is_empty()
    );
}

#[test]
fn align_order_clipboard_duplicate_and_delete_are_one_step_each() {
    let Some((mut h, _temp, _hooks)) = open_project("gui-tools", 1280, 900) else {
        return;
    };
    let doc = open_shop(&mut h);
    let canvas = screen_doc(&h, &doc).parts_canvas;
    let rect = h.widget_rect(canvas).expect("parts visible");
    let bg_row = part_row_index(&h, &doc, "background") as i32;
    let title_row = part_row_index(&h, &doc, "title") as i32;
    h.click(Point::new(rect.x + 80, rect.y + bg_row * 20 + 10));
    settle(&mut h);
    h.hold(Modifiers::SHIFT);
    h.click(Point::new(rect.x + 80, rect.y + title_row * 20 + 10));
    h.hold(Modifiers::NONE);
    settle(&mut h);
    assert_eq!(screen_doc(&h, &doc).selected.len(), 2);
    let title_x = element(&shop_screen(&h), "title").rect[0];
    h.send(Msg::Gui(GuiMsg::Tool {
        doc: doc.clone(),
        action: GuiToolAction::AlignLeft,
    }));
    settle(&mut h);
    assert_eq!(element(&shop_screen(&h), "background").rect[0], title_x);
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert_eq!(element(&shop_screen(&h), "background").rect[0], 0);

    // Bring to front and send back, each one step.
    select_part(&mut h, &doc, "background");
    h.send(Msg::Gui(GuiMsg::Tool {
        doc: doc.clone(),
        action: GuiToolAction::BringFront,
    }));
    settle(&mut h);
    assert_eq!(
        shop_screen(&h).elements.last().map(|e| e.id.as_str()),
        Some("background")
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert_eq!(
        shop_screen(&h).elements.first().map(|e| e.id.as_str()),
        Some("background")
    );
    h.send(Msg::Gui(GuiMsg::Tool {
        doc: doc.clone(),
        action: GuiToolAction::SendBack,
    }));
    settle(&mut h);
    assert_eq!(
        shop_screen(&h).elements.first().map(|e| e.id.as_str()),
        Some("background")
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);

    // Duplicate and delete.
    select_part(&mut h, &doc, "title");
    let count = shop_screen(&h).elements.len();
    h.send(Msg::Gui(GuiMsg::Tool {
        doc: doc.clone(),
        action: GuiToolAction::Duplicate,
    }));
    settle(&mut h);
    assert_eq!(shop_screen(&h).elements.len(), count + 1);
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert_eq!(shop_screen(&h).elements.len(), count);
    select_part(&mut h, &doc, "title");
    h.send(Msg::Gui(GuiMsg::Tool {
        doc: doc.clone(),
        action: GuiToolAction::Delete,
    }));
    settle(&mut h);
    assert_eq!(shop_screen(&h).elements.len(), count - 1);
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert_eq!(shop_screen(&h).elements.len(), count);

    // Copy in Shop and paste into Main Menu.
    select_part(&mut h, &doc, "title");
    h.send(Msg::Gui(GuiMsg::Tool {
        doc: doc.clone(),
        action: GuiToolAction::Copy,
    }));
    settle(&mut h);
    let main = DocKey::GuiScreen("main-menu".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(main.clone())));
    settle(&mut h);
    let main_count = h.app().open.as_ref().unwrap().project.gui_data().screens["main-menu"]
        .elements
        .len();
    h.send(Msg::Gui(GuiMsg::Tool {
        doc: main.clone(),
        action: GuiToolAction::Paste,
    }));
    settle(&mut h);
    assert_eq!(
        h.app().open.as_ref().unwrap().project.gui_data().screens["main-menu"]
            .elements
            .len(),
        main_count + 1
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert_eq!(
        h.app().open.as_ref().unwrap().project.gui_data().screens["main-menu"]
            .elements
            .len(),
        main_count
    );
}

#[test]
fn picture_picker_chooses_a_sprite_and_cuts_a_new_picture_with_states() {
    let Some((mut h, _temp, _hooks)) = open_project("gui-picker", 1280, 900) else {
        return;
    };
    let doc = open_shop(&mut h);
    select_part(&mut h, &doc, "background");
    let before_sprite = element(&shop_screen(&h), "background").sprite.clone();
    h.send(Msg::Gui(GuiMsg::PropertyActivate {
        doc: doc.clone(),
        id: PropertyId::new(40),
    }));
    settle(&mut h);
    assert!(h.app().gui_picker.is_some(), "picker opens");
    h.send(Msg::Gui(GuiMsg::PickerFilter(String::new())));
    settle(&mut h);
    h.send(Msg::Gui(GuiMsg::PickerSelect(Some(0))));
    settle(&mut h);
    h.send(Msg::Gui(GuiMsg::PickerAccept {
        mode: GuiPickerMode::Sprites,
    }));
    settle(&mut h);
    assert!(h.app().gui_picker.is_none());
    let chosen = element(&shop_screen(&h), "background").sprite.clone();
    assert_ne!(chosen, before_sprite);
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert_eq!(
        element(&shop_screen(&h), "background").sprite,
        before_sprite
    );

    // Cut a new picture with hover and pressed states.
    h.send(Msg::Gui(GuiMsg::PropertyActivate {
        doc: doc.clone(),
        id: PropertyId::new(40),
    }));
    settle(&mut h);
    assert!(h.app().gui_picker.is_some());
    h.send(Msg::Gui(GuiMsg::PickerRect(bevel::Rect::new(0, 0, 48, 20))));
    h.send(Msg::Gui(GuiMsg::PickerToggleState { state: 1, on: true }));
    h.send(Msg::Gui(GuiMsg::PickerToggleState { state: 2, on: true }));
    h.send(Msg::Gui(GuiMsg::PickerName("Cut Picture".to_owned())));
    h.send(Msg::Gui(GuiMsg::PickerAccept {
        mode: GuiPickerMode::Cut,
    }));
    settle(&mut h);
    let data = h.app().open.as_ref().unwrap().project.gui_data();
    let new_key = element(&data.screens["shop"], "background")
        .sprite
        .clone()
        .unwrap();
    assert!(new_key.starts_with("custom."));
    let sprite = data.sprites.get(&new_key).expect("new sprite stored");
    assert_eq!(sprite.rect, [0, 0, 48, 20]);
    assert!(sprite.states.contains_key("hover"));
    assert!(sprite.states.contains_key("pressed"));
    assert!(h.app().open.as_ref().unwrap().project.gui.sprites.is_some());
    // One undo removes both the new picture and the screen change.
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    let data = h.app().open.as_ref().unwrap().project.gui_data();
    assert_eq!(
        element(&data.screens["shop"], "background").sprite,
        before_sprite
    );
    assert!(!data.sprites.contains_key(&new_key));
    assert!(h.app().open.as_ref().unwrap().project.gui.sprites.is_none());
}

#[test]
fn colors_and_text_styles_document_lists_usage_and_edits_with_undo() {
    let Some((mut h, _temp, _hooks)) = open_project("gui-theme", 1280, 900) else {
        return;
    };
    let doc = DocKey::GuiTheme;
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    settle(&mut h);
    let theme = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.gui_theme.as_ref())
        .expect("theme doc");
    let colors_list = theme.colors_list;
    let styles_list = theme.styles_list;
    let usage_list = theme.usage_list;
    let data = h.app().open.as_ref().unwrap().project.gui_data();
    assert_eq!(h.ui()[colors_list].len(), data.theme.colors.len());
    assert_eq!(h.ui()[styles_list].len(), data.theme.styles.len());
    let style_index = data
        .theme
        .styles
        .keys()
        .position(|key| key == "dialog")
        .expect("dialog style");
    h.send(Msg::Gui(GuiMsg::ThemeSelectStyle(style_index)));
    settle(&mut h);
    assert!(
        !h.ui()[usage_list].is_empty(),
        "dialog style shows its uses"
    );
    let color_key = data.theme.colors.keys().next().cloned().unwrap();
    h.send(Msg::Gui(GuiMsg::ThemeSelectColor(0)));
    settle(&mut h);
    h.send(Msg::Gui(GuiMsg::ThemeColorChange {
        doc: doc.clone(),
        color: color_key.clone(),
        value: "#010203".to_owned(),
    }));
    settle(&mut h);
    assert_eq!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .gui_data()
            .theme
            .colors
            .get(&color_key)
            .map(String::as_str),
        Some("#010203")
    );
    assert!(
        h.app()
            .documents
            .iter()
            .find(|d| d.key == doc)
            .unwrap()
            .dirty
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert_ne!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .gui_data()
            .theme
            .colors
            .get(&color_key)
            .map(String::as_str),
        Some("#010203")
    );
    h.send(Msg::Menu(MenuMsg::Redo));
    settle(&mut h);
    h.send(Msg::Gui(GuiMsg::ThemeReset { doc: doc.clone() }));
    settle(&mut h);
    assert!(h.app().open.as_ref().unwrap().project.gui.theme.is_none());
    let restored = h.app().open.as_ref().unwrap().project.gui_data();
    assert_eq!(
        restored.theme.colors.get(&color_key),
        gui::builtin().theme.colors.get(&color_key)
    );
}

#[test]
fn show_click_areas_outlines_parts_and_problems_jump_to_the_part() {
    let Some((mut h, _temp, _hooks)) = open_project("gui-areas", 1280, 900) else {
        return;
    };
    let doc = open_shop(&mut h);
    h.send(Msg::Gui(GuiMsg::ToggleClickAreas {
        doc: doc.clone(),
        on: true,
    }));
    settle(&mut h);
    let (surface, show_areas) = {
        let state = screen_doc(&h, &doc);
        (state.surface, state.show_click_areas)
    };
    assert!(show_areas);
    assert!(
        h.ui()[surface]
            .items()
            .iter()
            .any(|item| item.outline_kind().is_some())
    );

    // Make a click area far away and check Problems reports it for this part.
    select_part(&mut h, &doc, "close-menu");
    let hit_before = element(&shop_screen(&h), "close-menu")
        .hit
        .expect("close-menu has a click area");
    h.send(Msg::Gui(GuiMsg::PropertyChange {
        doc: doc.clone(),
        id: PropertyId::new(201),
        value: PropValue::Integer(500),
    }));
    settle(&mut h);
    assert_eq!(
        element(&shop_screen(&h), "close-menu").hit.unwrap(),
        [500, hit_before[1], hit_before[2], hit_before[3]]
    );
    let props = screen_doc(&h, &doc).props;
    let click_row = h.ui()[props]
        .rows()
        .iter()
        .flat_map(|row| row.children_rows())
        .find(|row| row.name() == "Click Area")
        .expect("Click Area row");
    assert_eq!(click_row.display_text(), "Match Picture");
    // Wait for validation to report a GUI problem.
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        settle(&mut h);
        let has = h.app().problem_state.all().iter().any(|problem| {
            matches!(
                &problem.location,
                eostudio_core::validate::Location::Gui { screen, element }
                    if screen == "shop" && element.as_deref() == Some("close-menu")
            )
        });
        if has || Instant::now() >= deadline {
            assert!(
                has,
                "Problems reports the shop click area: {:?}",
                h.app().problem_state.all()
            );
            break;
        }
        h.run_timers();
        let _ = h.wait_for_message(Duration::from_millis(100));
    }
    // Close the document and double-click the problem row: it reopens at the part.
    h.send(Msg::Dock(DockMsg::CloseRequested(doc.panel_id())));
    settle(&mut h);
    let row = h
        .app()
        .problem_state
        .view
        .iter()
        .position(|row| {
            matches!(
                &row.problem.location,
                eostudio_core::validate::Location::Gui { screen, element }
                    if screen == "shop" && element.as_deref() == Some("close-menu")
            )
        })
        .expect("problem row");
    h.send(Msg::Problems(ProblemsMsg::Activate(row)));
    settle(&mut h);
    assert!(h.app().documents.iter().any(|d| d.key == doc));
    assert_eq!(screen_doc(&h, &doc).primary.as_deref(), Some("close-menu"));
}

#[test]
fn compare_with_client_default_lists_differences_and_jumps_to_the_part() {
    let Some((mut h, _temp, _hooks)) = open_project("gui-compare", 1280, 900) else {
        return;
    };
    let doc = open_shop(&mut h);
    select_part(&mut h, &doc, "title");
    h.send(Msg::Gui(GuiMsg::PropertyChange {
        doc: doc.clone(),
        id: PropertyId::new(21),
        value: PropValue::Integer(60),
    }));
    settle(&mut h);
    let compare = DocKey::GuiCompare {
        screen: "shop".to_owned(),
    };
    h.send(Msg::Document(DocumentMsg::Open(compare.clone())));
    settle(&mut h);
    let (rows, list) = {
        let state = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == compare)
            .and_then(|document| document.gui_compare.as_ref())
            .expect("compare doc");
        (state.rows.clone(), state.list)
    };
    let row = rows
        .iter()
        .position(|row| row.part.as_deref() == Some("title") && row.property == "Place")
        .expect("changed place row");
    assert_eq!(rows[row].part_name, "Shop Keeper Name");
    assert_eq!(h.ui()[list].len(), rows.len());
    h.send(Msg::Dock(DockMsg::CloseRequested(doc.panel_id())));
    settle(&mut h);
    h.send(Msg::Gui(GuiMsg::CompareActivate(row)));
    settle(&mut h);
    assert!(h.app().documents.iter().any(|d| d.key == doc));
    assert_eq!(screen_doc(&h, &doc).primary.as_deref(), Some("title"));
}

#[test]
fn preview_bar_lists_pages_hover_empty_and_long_list_and_uses_record_samples() {
    let Some((mut h, _temp, _hooks)) = open_project("gui-preview", 1280, 900) else {
        return;
    };
    let doc = open_shop(&mut h);
    let (names, combo) = {
        let state = screen_doc(&h, &doc);
        (state.preview_names.clone(), state.preview_combo)
    };
    for wanted in [
        "Menu",
        "Buy",
        "Sell",
        "Craft",
        "Hover",
        "Empty",
        "Long List",
    ] {
        assert!(
            names.iter().any(|name| name == wanted),
            "preview {wanted} missing: {names:?}"
        );
    }
    let buy = names.iter().position(|name| name == "Buy").unwrap();
    assert_eq!(
        screen_doc(&h, &doc).preview,
        buy,
        "the first look opens the main Buy preview"
    );
    assert!(screen_doc(&h, &doc).previews[buy].main);
    assert_eq!(h.ui()[combo].selection(), Some(buy));
    let buy_image = screen_doc(&h, &doc)
        .rendered_image
        .clone()
        .expect("buy preview rendered");
    let menu = names.iter().position(|name| name == "Menu").unwrap();
    h.send(Msg::Gui(GuiMsg::Preview {
        doc: doc.clone(),
        index: menu,
    }));
    settle(&mut h);
    assert_eq!(h.ui()[combo].selection(), Some(menu));
    let menu_image = screen_doc(&h, &doc)
        .rendered_image
        .clone()
        .expect("menu preview rendered");
    assert_ne!(
        menu_image.rgba(),
        buy_image.rgba(),
        "pages draw different contents"
    );

    // Sample contents come from the project's item records.
    let project = h.app().open.as_ref().unwrap().project.clone();
    let data = project.gui_data();
    let mut state = eostudio_core::gui::GuiState::new(&data);
    let texts = crate::gui_doc::render::gui_texts(&project, &data);
    crate::gui_doc::render::fill_samples(&mut state, &data, &project, false, false, &texts);
    let item_names: std::collections::BTreeSet<String> = project
        .tables
        .get("items")
        .unwrap()
        .keys()
        .map(|key| crate::display::record_name(&project, "items", key))
        .collect();
    let Some(eostudio_core::gui::GuiValue::List(rows)) = state.values.get("shop.items") else {
        panic!("shop items sampled");
    };
    assert_eq!(rows.len(), 5);
    let first = match &rows[0] {
        eostudio_core::gui::GuiValue::Map(map) => map
            .get("item.name")
            .and_then(eostudio_core::gui::GuiValue::as_text)
            .unwrap()
            .to_owned(),
        _ => panic!("item row"),
    };
    assert!(
        item_names.contains(&first),
        "sample item {first} is from the project"
    );

    for key in ["panel-inventory", "character-select"] {
        let doc = DocKey::GuiScreen(key.to_owned());
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        settle(&mut h);
        let state = screen_doc(&h, &doc);
        let main = state
            .previews
            .iter()
            .position(|preview| preview.main)
            .expect("main preview");
        assert_eq!(
            state.preview, main,
            "{key} first look should open its main preview"
        );
    }
}

#[test]
fn sample_contents_keep_builtin_list_samples_and_the_game_screen_stays_plain() {
    use eostudio_core::gui::{DrawKind, GuiState, GuiValue};
    let Some((h, _temp, _hooks)) = open_0329_project("gui-samples-c", 1280, 900) else {
        return;
    };
    let project = h.app().open.as_ref().unwrap().project.clone();
    let data = project.gui_data();
    let mut state = GuiState::new(&data);
    let texts = crate::gui_doc::render::gui_texts(&project, &data);
    crate::gui_doc::render::fill_samples(&mut state, &data, &project, false, false, &texts);

    // Built-in list samples carry their proper sprite keys and places.
    let Some(GuiValue::List(chat)) = state.values.get("chat.lines") else {
        panic!("chat lines sampled");
    };
    assert_eq!(chat.len(), 7, "all preset chat lines are kept");
    let Some(GuiValue::Map(first_chat)) = chat.first() else {
        panic!("chat row");
    };
    assert_eq!(
        first_chat.get("item.icon").and_then(GuiValue::as_text),
        Some("iface.small-icon-1"),
        "chat line keeps its icon sprite instead of a number"
    );
    assert!(
        first_chat
            .get("item.text")
            .and_then(GuiValue::as_text)
            .is_some_and(|text| text.contains("Move along")),
        "chat line keeps its real text"
    );
    let Some(GuiValue::List(status)) = state.values.get("status.icons") else {
        panic!("status icons sampled");
    };
    assert_eq!(status.len(), 2);
    let Some(GuiValue::Map(first_status)) = status.first() else {
        panic!("status row");
    };
    assert_eq!(
        first_status.get("item.x").and_then(GuiValue::as_number),
        Some(28),
        "status icon sample keeps its bottom-left place"
    );
    assert_eq!(
        first_status.get("item.y").and_then(GuiValue::as_number),
        Some(282)
    );
    assert_eq!(
        state.values.get("actor.health_bars"),
        Some(&GuiValue::List(Vec::new())),
        "empty actor overlays stay empty"
    );
    let Some(GuiValue::List(shop)) = state.values.get("shop.items") else {
        panic!("shop items sampled");
    };
    assert_eq!(
        shop.len(),
        5,
        "lists without a preset sample still use records"
    );

    // The game screen has no placeholder words or damage labels to draw.
    let preview = crate::gui_doc::render::preview_list(&data, "main")
        .into_iter()
        .next()
        .expect("main preview");
    let local = data.clone();
    let state =
        crate::gui_doc::render::preview_state(&local, &project, &preview, "main", false, false);
    let items = eostudio_core::gui::evaluate_screen(&local, "main", &state);
    for item in &items {
        if let DrawKind::Text(text) = &item.kind {
            assert!(
                !text.text.contains("map-view") && !text.text.contains("damage-number"),
                "placeholder text must not be painted: {}",
                text.text
            );
        }
    }
}

#[test]
fn parts_eye_and_lock_toggle_visibility_and_locking() {
    let Some((mut h, _temp, _hooks)) = open_project("gui-parts", 1280, 900) else {
        return;
    };
    let doc = open_shop(&mut h);
    let (canvas, surface) = {
        let state = screen_doc(&h, &doc);
        (state.parts_canvas, state.surface)
    };
    let rect = h.widget_rect(canvas).expect("parts canvas");
    let bg_row = part_row_index(&h, &doc, "background") as i32;
    let row_y = rect.y + bg_row * 20 + 10;
    // Eye of the background row.
    h.click(Point::new(rect.x + 10, row_y));
    settle(&mut h);
    assert!(screen_doc(&h, &doc).hidden_parts.contains("background"));
    assert!(h.ui()[surface].items()[0].is_hidden());
    // Eye again shows it.
    h.click(Point::new(rect.x + 10, row_y));
    settle(&mut h);
    assert!(!screen_doc(&h, &doc).hidden_parts.contains("background"));
    // Lock of the background row.
    h.click(Point::new(rect.x + 30, row_y));
    settle(&mut h);
    assert!(screen_doc(&h, &doc).locked_parts.contains("background"));
    assert!(h.ui()[surface].items()[0].is_locked());
    // Space and L work from the keyboard too.
    h.focus_widget(canvas);
    h.press_key(InputKey::Down, Modifiers::NONE);
    settle(&mut h);
    assert_eq!(screen_doc(&h, &doc).primary.as_deref(), Some("background"));
    h.press_key(InputKey::Space, Modifiers::NONE);
    settle(&mut h);
    assert!(screen_doc(&h, &doc).hidden_parts.contains("background"));
    h.press_key(InputKey::Char('l'), Modifiers::NONE);
    settle(&mut h);
    assert!(!screen_doc(&h, &doc).locked_parts.contains("background"));
}

#[test]
fn edit_picture_opens_the_chosen_graphic_in_paint() {
    let Some((mut h, _temp, _hooks)) = open_project("gui-paint", 1280, 900) else {
        return;
    };
    let doc = open_shop(&mut h);
    select_part(&mut h, &doc, "background");
    h.send(Msg::Gui(GuiMsg::PropertyActivate {
        doc: doc.clone(),
        id: PropertyId::new(40),
    }));
    settle(&mut h);
    assert!(h.app().gui_picker.is_some());
    h.send(Msg::Gui(GuiMsg::PickerEditPaint));
    settle(&mut h);
    assert!(h.app().gui_picker.is_none());
    let paint = DocKey::GfxPaint {
        file: "gfx002".to_owned(),
        id: 152,
    };
    assert!(
        h.app()
            .documents
            .iter()
            .any(|document| document.key == paint)
            || h.app()
                .documents
                .iter()
                .any(|document| matches!(document.key, DocKey::GfxPaint { .. })),
        "Paint opens for the picture"
    );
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
    // Import the record tables (items, NPCs, spells, shops, ...) so previews use
    // real sample contents; maps and quests are not part of this review.
    let files: Vec<_> = read_tree(&server)
        .into_iter()
        .filter(|file| file.path.replace('\\', "/").starts_with("pub/"))
        .collect();
    let mut project = Project::from_preset("0.3.x", "Interface Review").expect("preset");
    eostudio_formats::vanilla::import(&files, &mut project).expect("server import");
    let client_files = read_client_tree(&client_dir);
    // Import only the client graphics and strings needed for the interface preview.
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

#[test]
#[ignore = "GUI editor review screenshots (run with --ignored)"]
fn gui_editor_review_screenshots() {
    #[derive(Clone, Copy)]
    enum Shot {
        Screen(&'static str),
        Messages,
        StringPicker,
        PicturePicker,
        PropertiesEmpty,
        PropertiesOne,
        PropertiesMultiple,
    }
    let temp = TempDir::new("gui-review");
    let project_dir = temp.path.join("project");
    if !import_0329_project(&project_dir) {
        eprintln!("skipping gui_editor_review_screenshots: 0.3.29K test data is missing");
        return;
    }
    let subjects: &[(&str, Shot)] = &[
        ("main", Shot::Screen("main-menu")),
        ("inventory", Shot::Screen("panel-inventory")),
        ("shop", Shot::Screen("shop")),
        ("paperdoll", Shot::Screen("paperdoll")),
        ("characters", Shot::Screen("character-select")),
        ("message-board", Shot::Screen("message-board")),
        ("messages", Shot::Messages),
        ("string-picker", Shot::StringPicker),
        ("picture-picker", Shot::PicturePicker),
        ("properties-empty", Shot::PropertiesEmpty),
        ("properties-one", Shot::PropertiesOne),
        ("properties-multiple", Shot::PropertiesMultiple),
    ];
    let looks: &[(&str, &str, u32, u32)] = &[
        ("Classic", "Windows Standard", 1024, 768),
        ("Classic", "Windows Standard", 1920, 1080),
        ("Luna Dark", "Luna Dark", 1024, 768),
        ("Luna Dark", "Luna Dark", 1920, 1080),
    ];
    let mut index = 0usize;
    for (file, shot) in subjects {
        for (theme_scheme, scheme, width, height) in looks {
            index += 1;
            let theme = if *theme_scheme == "Luna Dark" {
                "XP"
            } else {
                "Classic"
            };
            let config = temp.path.join(format!(
                "config-{index}-{width}-{}",
                scheme.replace(' ', "")
            ));
            fs::create_dir_all(&config).expect("config dir");
            let hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
            Settings {
                theme: theme.to_owned(),
                color_scheme: (*scheme).to_owned(),
                reopen_last_project: false,
                ..Settings::default()
            }
            .save()
            .expect("save settings");
            let mut h = Harness::<App>::new(*width, *height).expect("a GPU adapter");
            let deadline = Instant::now() + Duration::from_secs(60);
            while h.app().open.is_none() {
                assert!(Instant::now() < deadline, "project load timed out");
                let _ = h.wait_for_message(Duration::from_millis(100));
            }
            let form = h.app().form;
            h.ui().set_form_size(form, *width as i32, *height as i32);
            match shot {
                Shot::Screen(screen) => {
                    let doc = DocKey::GuiScreen((*screen).to_owned());
                    h.send(Msg::Document(DocumentMsg::Open(doc)));
                    settle(&mut h);
                }
                Shot::Messages => {
                    let doc = DocKey::GuiMessages;
                    h.send(Msg::Document(DocumentMsg::Open(doc)));
                    settle(&mut h);
                }
                Shot::StringPicker => {
                    let doc = DocKey::GuiScreen("bank".to_owned());
                    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
                    settle(&mut h);
                    select_part(&mut h, &doc, "deposit-title");
                    h.send(Msg::Gui(GuiMsg::PropertyActivate {
                        doc,
                        id: PropertyId::new(70),
                    }));
                    settle(&mut h);
                }
                Shot::PicturePicker => {
                    let doc = DocKey::GuiScreen("shop".to_owned());
                    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
                    settle(&mut h);
                    select_part(&mut h, &doc, "background");
                    h.send(Msg::Gui(GuiMsg::PropertyActivate {
                        doc,
                        id: PropertyId::new(40),
                    }));
                    settle(&mut h);
                }
                Shot::PropertiesEmpty | Shot::PropertiesOne | Shot::PropertiesMultiple => {
                    let doc = DocKey::GuiScreen("shop".to_owned());
                    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
                    settle(&mut h);
                    h.send(Msg::Gui(GuiMsg::SideTab {
                        doc: doc.clone(),
                        tab: 1,
                    }));
                    settle(&mut h);
                    if matches!(shot, Shot::PropertiesOne | Shot::PropertiesMultiple) {
                        select_part(&mut h, &doc, "menu-buy-title");
                    }
                    if matches!(shot, Shot::PropertiesMultiple) {
                        let screen = shop_screen(&h);
                        let ids: Vec<bevel::DesignId> = ["menu-buy-title", "menu-sell-title"]
                            .iter()
                            .map(|id| {
                                let index = screen
                                    .elements
                                    .iter()
                                    .position(|element| element.id == *id)
                                    .expect("shop element");
                                bevel::DesignId::new(index as u32 + 1)
                            })
                            .collect();
                        h.send(Msg::Gui(GuiMsg::Design {
                            doc,
                            event: bevel::DesignEvent::Select(ids),
                        }));
                        settle(&mut h);
                    }
                }
            }
            save_app_screenshot(
                &mut h,
                &format!("r10-editor-{file}-{width}-{theme_scheme}.png"),
            );
            drop(h);
            drop(hooks);
        }
    }
}

fn open_0329_project(
    label: &str,
    width: i32,
    height: i32,
) -> Option<(Harness<App>, TempDir, TestHooks)> {
    let temp = TempDir::new(label);
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config");
    if !import_0329_project(&project_dir) {
        return None;
    }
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

fn open_messages_doc(h: &mut Harness<App>) -> DocKey {
    let doc = DocKey::GuiMessages;
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    settle(h);
    doc
}

fn string_line(project: &Project, table: u32, line: u32) -> String {
    let file = format!("strings/dat{:03}.toml", table);
    let bytes = project
        .client_files
        .get(&file)
        .unwrap_or_else(|| panic!("missing {file}"));
    let edf = eostudio_formats::client::edf_project_from_toml(&file, bytes).expect("edf toml");
    edf.lines
        .get((line - 1) as usize)
        .cloned()
        .unwrap_or_default()
}

#[test]
fn messages_document_filters_edits_makes_strings_and_adds_map_hover_messages() {
    use crate::msg::MessagesMsg;
    let Some((mut h, _temp, _hooks)) = open_0329_project("gui-messages", 1280, 900) else {
        return;
    };
    let doc = open_messages_doc(&mut h);
    let (list, total) = {
        let state = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.gui_messages.as_ref())
            .expect("messages doc");
        (state.list, state.keys.len())
    };
    assert_eq!(h.ui()[list].len(), total);
    assert!(total > 50, "all built-in messages are listed: {total}");

    // Filter by trigger.
    h.send(Msg::Gui(GuiMsg::Messages(MessagesMsg::Trigger {
        doc: doc.clone(),
        index: 1,
    })));
    settle(&mut h);
    let data = h.app().open.as_ref().unwrap().project.gui_data();
    let state = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.gui_messages.as_ref())
        .unwrap();
    assert!(!state.keys.is_empty());
    assert!(state.keys.iter().all(|key| {
        data.messages
            .messages
            .get(key)
            .is_some_and(|message| message.trigger == eostudio_core::gui::MessageTrigger::Hover)
    }));

    // Select a message whose words come from the string table and edit them in place.
    let key = "hud.inventory-hover".to_owned();
    h.send(Msg::Gui(GuiMsg::Messages(MessagesMsg::SelectKey {
        doc: doc.clone(),
        key: key.clone(),
    })));
    settle(&mut h);
    let data = h.app().open.as_ref().unwrap().project.gui_data();
    let original_words = crate::gui_doc::content::string_words(
        &h.app().open.as_ref().unwrap().project,
        &data,
        "game.SeeInventory",
    )
    .expect("the string table has the inventory words");
    let preview = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.gui_messages.as_ref())
        .map(|state| state.preview)
        .unwrap();
    assert!(
        h.ui()[preview].caption().contains(&original_words),
        "preview shows real words: {}",
        h.ui()[preview].caption()
    );
    let text_def = data.texts["game.SeeInventory"].clone();
    h.send(Msg::Gui(GuiMsg::Messages(MessagesMsg::PropertyChange {
        doc: doc.clone(),
        id: PropertyId::new(1),
        value: PropValue::Text("Open your inventory now".to_owned()),
    })));
    settle(&mut h);
    let project = h.app().open.as_ref().unwrap().project.clone();
    assert_eq!(
        string_line(&project, text_def.table, text_def.line),
        "Open your inventory now"
    );
    let data = project.gui_data();
    assert_eq!(
        data.messages.messages[&key].text, "{text:game.SeeInventory}",
        "the message still points at its string"
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    let project = h.app().open.as_ref().unwrap().project.clone();
    assert_eq!(
        string_line(&project, text_def.table, text_def.line),
        original_words
    );

    // Make fixed words a string.
    let fixed_key = "captcha.empty".to_owned();
    h.send(Msg::Gui(GuiMsg::Messages(MessagesMsg::SelectKey {
        doc: doc.clone(),
        key: fixed_key.clone(),
    })));
    settle(&mut h);
    let project = h.app().open.as_ref().unwrap().project.clone();
    let fixed_words = project.gui_data().messages.messages[&fixed_key]
        .text
        .clone();
    assert!(project.gui_data().messages.messages[&fixed_key].fixed);
    h.send(Msg::Gui(GuiMsg::Messages(MessagesMsg::MakeString {
        doc: doc.clone(),
    })));
    settle(&mut h);
    let project = h.app().open.as_ref().unwrap().project.clone();
    let data = project.gui_data();
    let made = &data.messages.messages[&fixed_key];
    assert!(!made.fixed, "fixed words became a string");
    let text_key = made
        .text
        .strip_prefix("{text:")
        .and_then(|rest| rest.strip_suffix('}'))
        .expect("message points at a string")
        .to_owned();
    let text_def = data.texts[&text_key].clone();
    assert_eq!(
        string_line(&project, text_def.table, text_def.line),
        fixed_words
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    let data = h.app().open.as_ref().unwrap().project.gui_data();
    assert!(data.messages.messages[&fixed_key].fixed);
    assert!(!data.texts.contains_key(&text_key));

    // Add a hover message for a map object.
    h.send(Msg::Gui(GuiMsg::Messages(MessagesMsg::AddMap {
        doc: doc.clone(),
    })));
    settle(&mut h);
    let project = h.app().open.as_ref().unwrap().project.clone();
    let data = project.gui_data();
    let added = data
        .messages
        .messages
        .values()
        .find(|message| message.key.starts_with("map.door.hover"))
        .expect("new map hover message");
    assert_eq!(added.trigger, eostudio_core::gui::MessageTrigger::Hover);
    assert_eq!(added.on.as_deref(), Some("door"));
    assert!(added.fixed);
    assert!(project.gui.messages.is_some());
}

#[test]
fn message_placeholders_preview_samples_and_used_by_navigation() {
    use crate::msg::MessagesMsg;
    let Some((mut h, _temp, _hooks)) = open_0329_project("gui-messages-c", 1280, 900) else {
        return;
    };
    let project = h.app().open.as_ref().unwrap().project.clone();
    let data = project.gui_data();
    let words = |key: &str| {
        crate::gui_doc::content::words_for_template(
            &data,
            &project,
            &data.messages.messages[key].text,
        )
    };
    assert_eq!(
        words("paperdoll.slot-armlet"),
        "Armlet equipment <worn item>"
    );
    assert_eq!(words("experience.gained"), "You gained <experience> EXP");
    assert_eq!(
        words("party.already-in-yours"),
        "<player name> is already in your party"
    );
    assert_eq!(
        crate::gui_doc::content::message_preview_words(&data, &project, "experience.gained"),
        "You gained 1250 EXP"
    );
    assert_eq!(
        crate::gui_doc::content::message_preview_words(&data, &project, "paperdoll.slot-armlet"),
        "Armlet equipment, Gold, 3 weight, 37 / 100 carried"
    );

    let doc = open_messages_doc(&mut h);
    h.send(Msg::Gui(GuiMsg::Messages(MessagesMsg::SelectKey {
        doc: doc.clone(),
        key: "experience.gained".to_owned(),
    })));
    settle(&mut h);
    let (preview, list) = {
        let state = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.gui_messages.as_ref())
            .expect("messages doc");
        (state.preview, state.list)
    };
    assert!(
        h.ui()[preview].caption().contains("You gained 1250 EXP"),
        "preview uses real samples: {}",
        h.ui()[preview].caption()
    );
    assert!(!h.ui()[list].is_empty());

    // A part used by a message opens its screen and selects the part.
    h.send(Msg::Gui(GuiMsg::Messages(MessagesMsg::SelectKey {
        doc: doc.clone(),
        key: "inventory.item-hover".to_owned(),
    })));
    settle(&mut h);
    let (used_list, targets) = {
        let state = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.gui_messages.as_ref())
            .unwrap();
        (state.used_by_list, state.used_by_targets.clone())
    };
    assert_eq!(h.ui()[used_list].len(), targets.len());
    let part_row = targets
        .iter()
        .position(|usage| usage.part.is_some())
        .expect("a part use");
    assert!(
        targets[part_row].label.contains("Inventory"),
        "{}",
        targets[part_row].label
    );
    h.send(Msg::Gui(GuiMsg::Messages(MessagesMsg::UsageActivate {
        doc: doc.clone(),
        row: part_row,
    })));
    settle(&mut h);
    let screen_doc_key = DocKey::GuiScreen("panel-inventory".to_owned());
    assert!(h.app().documents.iter().any(|d| d.key == screen_doc_key));
    assert_eq!(
        screen_doc(&h, &screen_doc_key).primary.as_deref(),
        Some("grid")
    );

    // An action used by a message is listed and opens its place as well.
    h.send(Msg::Gui(GuiMsg::Messages(MessagesMsg::SelectKey {
        doc: doc.clone(),
        key: "inventory.no-gold".to_owned(),
    })));
    settle(&mut h);
    let targets = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.gui_messages.as_ref())
        .unwrap()
        .used_by_targets
        .clone();
    let action_row = targets
        .iter()
        .position(|usage| usage.label.starts_with("Action:"))
        .expect("an action use");
    h.send(Msg::Gui(GuiMsg::Messages(MessagesMsg::UsageActivate {
        doc: doc.clone(),
        row: action_row,
    })));
    settle(&mut h);
    assert!(
        h.app()
            .documents
            .iter()
            .any(|document| matches!(document.key, DocKey::GuiScreen(_)))
    );
}

#[test]
fn text_properties_edit_strings_open_table_and_pick_strings() {
    use crate::msg::StringsMsg;
    let Some((mut h, _temp, _hooks)) = open_0329_project("gui-strings", 1280, 900) else {
        return;
    };
    let doc = DocKey::GuiScreen("bank".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    settle(&mut h);
    select_part(&mut h, &doc, "deposit-title");
    let props = screen_doc(&h, &doc).props;
    let project = h.app().open.as_ref().unwrap().project.clone();
    let data = project.gui_data();
    let words = crate::gui_doc::content::string_words(&project, &data, "game.Deposit")
        .expect("game.Deposit string");
    let rows = h.ui()[props].rows().to_vec();
    let text_row = rows
        .iter()
        .flat_map(|row| row.children_rows())
        .find(|row| row.name() == "Text")
        .expect("Text property");
    assert_eq!(text_row.display_text(), words, "Text shows the real words");

    // Edit the string in place.
    let text_def = data.texts["game.Deposit"].clone();
    h.send(Msg::Gui(GuiMsg::PropertyChange {
        doc: doc.clone(),
        id: PropertyId::new(60),
        value: PropValue::Text("Put In".to_owned()),
    }));
    settle(&mut h);
    let project = h.app().open.as_ref().unwrap().project.clone();
    assert_eq!(
        string_line(&project, text_def.table, text_def.line),
        "Put In"
    );
    assert_eq!(
        element(&bank_screen(&h), "deposit-title").text.as_deref(),
        Some("{text:game.Deposit}")
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    let project = h.app().open.as_ref().unwrap().project.clone();
    assert_eq!(string_line(&project, text_def.table, text_def.line), words);

    // Pick another string with search.
    h.send(Msg::Gui(GuiMsg::PropertyActivate {
        doc: doc.clone(),
        id: PropertyId::new(70),
    }));
    settle(&mut h);
    assert!(h.app().gui_string_picker.is_some(), "string picker opens");
    h.send(Msg::Gui(GuiMsg::StringPickerFilter("Withdraw".to_owned())));
    settle(&mut h);
    let selected = h
        .app()
        .gui_string_picker
        .as_ref()
        .and_then(|picker| {
            picker
                .visible
                .iter()
                .position(|index| picker.entries[*index].0 == "game.Withdraw")
        })
        .expect("Withdraw string in filtered picker");
    h.send(Msg::Gui(GuiMsg::StringPickerSelect(Some(selected))));
    h.send(Msg::Gui(GuiMsg::StringPickerAccept));
    settle(&mut h);
    assert!(h.app().gui_string_picker.is_none());
    assert_eq!(
        element(&bank_screen(&h), "deposit-title").text.as_deref(),
        Some("{text:game.Withdraw}")
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);

    // Open the string table at its line and show Used By.
    select_part(&mut h, &doc, "deposit-title");
    h.send(Msg::Gui(GuiMsg::PropertyActivate {
        doc: doc.clone(),
        id: PropertyId::new(71),
    }));
    settle(&mut h);
    let text_doc = DocKey::Text("strings/dat006.toml".to_owned());
    assert!(h.app().documents.iter().any(|d| d.key == text_doc));
    let state = h
        .app()
        .documents
        .iter()
        .find(|d| d.key == text_doc)
        .and_then(|d| d.strings.as_ref())
        .expect("strings doc");
    assert!(
        state.used_by_text.contains("Bank"),
        "used by: {}",
        state.used_by_text
    );
    assert_eq!(state.selected, Some(text_def.line as usize - 1));
    let used = state.used_by_text.clone();
    assert!(
        used.contains("Deposit Title") || used.contains("Deposit"),
        "{used}"
    );
    h.send(Msg::Strings(StringsMsg::SelectLine {
        doc: text_doc.clone(),
        row: 3,
    }));
    settle(&mut h);
    let state = h
        .app()
        .documents
        .iter()
        .find(|d| d.key == text_doc)
        .and_then(|d| d.strings.as_ref())
        .unwrap();
    assert!(
        state.used_by_text.contains("Inventory"),
        "{}",
        state.used_by_text
    );

    // Edit a status bar message's string in place from a part's Hint.
    let hud = DocKey::GuiScreen("bottom-hud".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(hud.clone())));
    settle(&mut h);
    select_part(&mut h, &hud, "tab-inventory");
    let project = h.app().open.as_ref().unwrap().project.clone();
    let data = project.gui_data();
    let see = data.texts["game.SeeInventory"].clone();
    let original = string_line(&project, see.table, see.line);
    let props = screen_doc(&h, &hud).props;
    let rows = h.ui()[props].rows().to_vec();
    let message_row = rows
        .iter()
        .flat_map(|row| row.children_rows())
        .find(|row| row.name() == "Message")
        .expect("Message property");
    assert!(message_row.display_text().contains(&original));
    h.send(Msg::Gui(GuiMsg::PropertyChange {
        doc: hud.clone(),
        id: PropertyId::new(280),
        value: PropValue::Text("Look at your things".to_owned()),
    }));
    settle(&mut h);
    let project = h.app().open.as_ref().unwrap().project.clone();
    assert_eq!(
        string_line(&project, see.table, see.line),
        "Look at your things"
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    let project = h.app().open.as_ref().unwrap().project.clone();
    assert_eq!(string_line(&project, see.table, see.line), original);
}

fn bank_screen(h: &Harness<App>) -> Screen {
    h.app()
        .open
        .as_ref()
        .expect("open")
        .project
        .gui_data()
        .screens
        .get("bank")
        .cloned()
        .expect("bank screen")
}

#[test]
fn search_finds_interface_screens_and_parts_and_opens_them() {
    use crate::msg::SearchMsg;
    let Some((mut h, _temp, _hooks)) = open_0329_project("gui-search", 1280, 900) else {
        return;
    };
    h.send(Msg::Menu(MenuMsg::ShowPalette));
    settle(&mut h);
    assert!(h.app().search_state.open);
    assert!(
        h.app()
            .search_state
            .entries
            .iter()
            .any(|entry| entry.kind == "Interface screen" && entry.text == "Shop")
    );
    assert!(
        h.app()
            .search_state
            .entries
            .iter()
            .any(|entry| entry.kind == "Interface part" && entry.text == "Shop Keeper Name")
    );
    h.send(Msg::Search(SearchMsg::Filter(
        "shop keeper name".to_owned(),
    )));
    settle(&mut h);
    let shown = h.app().search_state.shown.clone();
    assert!(!shown.is_empty());
    let top = &h.app().search_state.entries[shown[0]];
    assert_eq!(top.group, crate::shell::search::SearchGroup::InterfaceParts);
    assert_eq!(top.text, "Shop Keeper Name");
    let entry_row = h
        .app()
        .search_state
        .rows
        .iter()
        .position(|row| matches!(row, crate::shell::search::SearchRow::Entry(_)))
        .expect("an entry row");
    h.send(Msg::Search(SearchMsg::Pick(entry_row)));
    settle(&mut h);
    let doc = DocKey::GuiScreen("shop".to_owned());
    assert!(h.app().documents.iter().any(|d| d.key == doc));
    assert_eq!(screen_doc(&h, &doc).primary.as_deref(), Some("title"));
}

#[test]
fn screen_properties_edit_reset_and_empty_selection() {
    let Some((mut h, _temp, _hooks)) = open_project("gui-screen-props", 1280, 900) else {
        return;
    };
    let doc = open_shop(&mut h);
    // Nothing is selected: show the screen's own properties.
    assert!(screen_doc(&h, &doc).primary.is_none());
    let props = screen_doc(&h, &doc).props;
    let rows = h.ui()[props].rows().to_vec();
    let children: Vec<&bevel::PropertyRow> =
        rows.iter().flat_map(|row| row.children_rows()).collect();
    for wanted in [
        "Left",
        "Top",
        "Width",
        "Height",
        "Pages",
        "Layer",
        "Drag Area",
    ] {
        assert!(
            children.iter().any(|row| row.name() == wanted),
            "missing screen property {wanted}"
        );
    }
    let layer = children.iter().find(|row| row.name() == "Layer").unwrap();
    assert!(
        layer.display_text().starts_with("In Front Of") || layer.display_text() == "Behind All",
        "layer uses readable wording: {}",
        layer.display_text()
    );

    // Edit place, pages, layer and drag limits.
    h.send(Msg::Gui(GuiMsg::PropertyChange {
        doc: doc.clone(),
        id: PropertyId::new(3),
        value: PropValue::Integer(70),
    }));
    settle(&mut h);
    assert_eq!(shop_screen(&h).rect[0], 70);
    h.send(Msg::Gui(GuiMsg::PropertyChange {
        doc: doc.clone(),
        id: PropertyId::new(8),
        value: PropValue::Text("Menu, Buy, Sell".to_owned()),
    }));
    settle(&mut h);
    assert_eq!(shop_screen(&h).pages, vec!["menu", "buy", "sell"]);
    let builtin_layer = gui::builtin_for_preset("0.0.28").screens["shop"].layer;
    h.send(Msg::Gui(GuiMsg::PropertyChange {
        doc: doc.clone(),
        id: PropertyId::new(7),
        value: PropValue::Enum(99),
    }));
    settle(&mut h);
    assert_ne!(shop_screen(&h).layer, builtin_layer);
    h.send(Msg::Gui(GuiMsg::PropertyChange {
        doc: doc.clone(),
        id: PropertyId::new(9),
        value: PropValue::Text("10, 8 to 300, 40".to_owned()),
    }));
    settle(&mut h);
    assert_eq!(shop_screen(&h).draggable, Some([10, 8, 290, 32]));
    // Reset the left edge, undo everything restores the client default.
    for _ in 0..4 {
        h.send(Msg::Menu(MenuMsg::Undo));
        settle(&mut h);
    }
    let builtin = gui::builtin_for_preset("0.0.28").screens["shop"].clone();
    assert_eq!(shop_screen(&h).rect, builtin.rect);
    assert_eq!(shop_screen(&h).pages, builtin.pages);
    assert_eq!(shop_screen(&h).layer, builtin.layer);
    assert_eq!(shop_screen(&h).draggable, builtin.draggable);
}

#[test]
fn layer_values_shorten_long_screen_names() {
    let Some((mut h, _temp, _hooks)) = open_0329_project("gui-layer-name", 1280, 900) else {
        return;
    };
    let doc = DocKey::GuiScreen("bottom-hud".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    settle(&mut h);
    let props = screen_doc(&h, &doc).props;
    let layer_text = h.ui()[props]
        .rows()
        .iter()
        .flat_map(|row| row.children_rows())
        .find(|row| row.name() == "Layer")
        .expect("Layer row")
        .display_text();
    assert_eq!(layer_text, "In Front Of Top Bars");
}

#[test]
fn properties_panel_shows_empty_single_and_multiple_selection_states() {
    let Some((mut h, _temp, _hooks)) = open_project("gui-props-states", 1280, 900) else {
        return;
    };
    let doc = open_shop(&mut h);
    let leaf =
        |h: &mut Harness<App>, props: bevel::Handle<bevel::PropertyGrid<Msg>>, name: &str| {
            h.ui()[props]
                .rows()
                .iter()
                .flat_map(|row| row.children_rows())
                .find(|row| row.name() == name)
                .cloned()
                .unwrap_or_else(|| panic!("missing property {name}"))
        };

    // Empty selection: the screen's own properties.
    let props = screen_doc(&h, &doc).props;
    let screen_rows: Vec<String> = h.ui()[props]
        .rows()
        .iter()
        .flat_map(|row| row.children_rows())
        .map(|row| row.name().to_owned())
        .collect();
    for wanted in [
        "Left",
        "Top",
        "Width",
        "Height",
        "Pages",
        "Layer",
        "Drag Area",
    ] {
        assert!(
            screen_rows.iter().any(|name| name == wanted),
            "{wanted}: {screen_rows:?}"
        );
    }

    // One part: its own properties, no multi-selection differences.
    select_part(&mut h, &doc, "menu-buy-title");
    let props = screen_doc(&h, &doc).props;
    let name_row = leaf(&mut h, props, "Name");
    assert_eq!(name_row.display_text(), "Buy List Entry");
    assert!(!name_row.is_different());

    // Two parts: differing values show "(different)", matching values stay plain.
    let screen = shop_screen(&h);
    let ids: Vec<bevel::DesignId> = ["menu-buy-title", "menu-sell-title"]
        .iter()
        .map(|id| {
            let index = screen
                .elements
                .iter()
                .position(|element| element.id == *id)
                .expect("shop element");
            bevel::DesignId::new(index as u32 + 1)
        })
        .collect();
    h.send(Msg::Gui(GuiMsg::Design {
        doc: doc.clone(),
        event: bevel::DesignEvent::Select(ids),
    }));
    settle(&mut h);
    let props = screen_doc(&h, &doc).props;
    let name_row = leaf(&mut h, props, "Name");
    assert!(name_row.is_different(), "names differ");
    assert_eq!(name_row.display_text(), "(different)");
    let top_row = leaf(&mut h, props, "Top");
    assert!(top_row.is_different(), "different heights differ");
    let parent_row = leaf(&mut h, props, "Parent");
    assert!(!parent_row.is_different(), "same parent stays plain");
    let width_row = leaf(&mut h, props, "Width");
    assert!(!width_row.is_different(), "same width stays plain");
    let text_row = leaf(&mut h, props, "Text");
    assert!(
        text_row.is_different(),
        "the two labels have different words"
    );
    assert_eq!(text_row.display_text(), "(different)");
    let source_row = leaf(&mut h, props, "Client String");
    assert!(
        source_row.is_different(),
        "the two labels use different strings"
    );
    assert_eq!(source_row.display_text(), "(different)");
}

#[test]
fn long_part_names_ellipsize_and_keep_the_full_name_in_a_tooltip() {
    let Some((mut h, _temp, _hooks)) = open_0329_project("gui-parts-ellipsis", 1024, 768) else {
        return;
    };
    let doc = DocKey::GuiScreen("dialog".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    settle(&mut h);
    let (canvas, rows, width) = {
        let state = screen_doc(&h, &doc);
        (
            state.parts_canvas,
            state.parts_rows.clone(),
            state.parts_canvas_w,
        )
    };
    let captions = crate::gui_doc::part_captions(h.ui(), &rows, width);
    let (index, full_name, depth) = rows
        .iter()
        .enumerate()
        .find_map(|(index, row)| match row {
            crate::gui_doc::GuiPartRow::Part { name, depth, .. }
                if captions[index].ends_with('\u{2026}') =>
            {
                Some((index, name.clone(), *depth))
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("a long part name is truncated at 1024 px: width {width}, rows {rows:?}, captions {captions:?}"));
    let text_x = 40 + depth as i32 * 8;
    assert!(
        h.ui().text_size(&captions[index], false).width <= width - text_x - 4,
        "the ellipsized caption fits: {:?}",
        captions[index]
    );
    let rect = h.widget_rect(canvas).expect("parts canvas");
    let view_h = screen_doc(&h, &doc).parts_view_h;
    assert!(
        index as i32 * crate::gui_doc::ROW_HEIGHT < view_h,
        "the test row is visible"
    );
    h.pointer_move(Point::new(
        rect.x + 80,
        rect.y + index as i32 * crate::gui_doc::ROW_HEIGHT + 10,
    ));
    h.run_timers_after(Duration::from_millis(700));
    assert_eq!(
        h.ui().tooltip_text(),
        Some(full_name.as_str()),
        "the full part name is the one-line tooltip"
    );
}

#[test]
fn parts_group_by_page_and_selecting_hidden_part_switches_preview() {
    let Some((mut h, _temp, _hooks)) = open_project("gui-groups", 1280, 900) else {
        return;
    };
    let doc = open_shop(&mut h);
    let state = screen_doc(&h, &doc);
    let headings: Vec<String> = state
        .parts_rows
        .iter()
        .filter_map(|row| match row {
            crate::gui_doc::GuiPartRow::Heading(name) => Some(name.clone()),
            _ => None,
        })
        .collect();
    assert!(
        headings.iter().any(|name| name == "Menu Page"),
        "{headings:?}"
    );
    assert!(
        headings.iter().any(|name| name == "Buy, Sell, Craft Pages"),
        "{headings:?}"
    );
    let menu_heading = headings
        .iter()
        .position(|name| name == "Menu Page")
        .unwrap();
    let buy_heading = headings
        .iter()
        .position(|name| name == "Buy, Sell, Craft Pages")
        .unwrap();
    assert!(
        menu_heading < buy_heading,
        "groups follow the page order: {headings:?}"
    );
    if let Some(other) = headings.iter().position(|name| name == "Other States") {
        assert_eq!(
            other,
            headings.len() - 1,
            "Other States is last: {headings:?}"
        );
    }
    // A part constrained by both a page and another value belongs to the page.
    let mut current_heading = "";
    let mut craft_visible = false;
    for row in &state.parts_rows {
        match row {
            crate::gui_doc::GuiPartRow::Heading(name) => current_heading = name,
            crate::gui_doc::GuiPartRow::Part {
                element, visible, ..
            } if element == "menu-craft-icon" => {
                assert_eq!(current_heading, "Menu Page");
                craft_visible = *visible;
            }
            _ => {}
        }
    }
    assert!(
        !craft_visible,
        "the craft list icon belongs to the Menu page and is hidden on Buy"
    );
    // The first look is the main Buy preview; Menu parts are gray and
    // selecting one switches to the Menu preview.
    let menu_part = state
        .parts_rows
        .iter()
        .find_map(|row| match row {
            crate::gui_doc::GuiPartRow::Part {
                element, visible, ..
            } if !*visible && element == "menu-buy-title" => Some(element.clone()),
            _ => None,
        })
        .expect("a part hidden in the Buy preview");
    let preview_before = screen_doc(&h, &doc).preview;
    select_part(&mut h, &doc, &menu_part);
    settle(&mut h);
    let state = screen_doc(&h, &doc);
    assert_ne!(
        state.preview, preview_before,
        "switched to a preview showing the part"
    );
    assert_eq!(state.preview_names[state.preview], "Menu");
    assert_eq!(state.primary.as_deref(), Some(menu_part.as_str()));
}

#[test]
fn colors_and_text_styles_show_swatches_sample_and_open_used_by_places() {
    let Some((mut h, _temp, _hooks)) = open_project("gui-theme2", 1280, 900) else {
        return;
    };
    let doc = DocKey::GuiTheme;
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    settle(&mut h);
    h.send(Msg::Gui(GuiMsg::ThemeSelectColor(0)));
    settle(&mut h);
    let (colors, styles, targets, sample, color_key) = {
        let state = h
            .app()
            .documents
            .iter()
            .find(|d| d.key == doc)
            .and_then(|d| d.gui_theme.as_ref())
            .expect("theme doc");
        (
            state.colors_list,
            state.styles_list,
            state.usage_targets.clone(),
            state.sample_canvas,
            state.color_keys.first().cloned().unwrap_or_default(),
        )
    };
    assert!(
        h.ui()[colors].image_list().is_some(),
        "colors have swatch images"
    );
    assert!(
        h.ui()[styles].image_list().is_some(),
        "styles have swatch images"
    );
    assert!(h.ui()[sample].is_visible(), "sample canvas is shown");
    let data = h.app().open.as_ref().unwrap().project.gui_data();
    assert!(!data.theme.colors.is_empty());
    let _ = color_key;
    // Pick a color with a screen usage, then open its first place.
    let color_index = data
        .theme
        .colors
        .keys()
        .position(|key| {
            targets.is_empty() || crate::gui_doc::content::string_usages(&data, key).is_empty()
        })
        .unwrap_or(0);
    h.send(Msg::Gui(GuiMsg::ThemeSelectColor(color_index)));
    settle(&mut h);
    let targets = {
        let state = h
            .app()
            .documents
            .iter()
            .find(|d| d.key == doc)
            .and_then(|d| d.gui_theme.as_ref())
            .unwrap();
        state.usage_targets.clone()
    };
    let row = targets
        .iter()
        .position(|usage| matches!(usage.doc, DocKey::GuiScreen(_)))
        .unwrap_or(0);
    if let Some(target) = targets.get(row) {
        let expected_doc = target.doc.clone();
        let expected_part = target.part.clone();
        h.send(Msg::Gui(GuiMsg::ThemeUsageActivate(row)));
        settle(&mut h);
        assert!(h.app().documents.iter().any(|d| d.key == expected_doc));
        if let (DocKey::GuiScreen(_), Some(part)) = (&expected_doc, expected_part) {
            assert_eq!(
                screen_doc(&h, &expected_doc).primary.as_deref(),
                Some(part.as_str())
            );
        }
    }
    let usage = h
        .app()
        .documents
        .iter()
        .find(|d| d.key == doc)
        .and_then(|d| d.gui_theme.as_ref())
        .map(|state| state.usage_list)
        .unwrap();
    assert!(!h.ui()[usage].is_visible() || h.ui()[usage].len() == targets.len());
}

#[test]
fn picture_picker_lists_thumbnails_title_case_numbering_and_starts_at_current_picture() {
    let Some((mut h, _temp, _hooks)) = open_0329_project("gui-picker-grid", 1280, 900) else {
        return;
    };
    let doc = open_shop(&mut h);
    select_part(&mut h, &doc, "background");
    h.send(Msg::Gui(GuiMsg::PropertyActivate {
        doc: doc.clone(),
        id: PropertyId::new(40),
    }));
    settle(&mut h);
    let picker = h.app().gui_picker.as_ref().expect("picker open");
    let shop_scroll = picker
        .entries
        .iter()
        .find(|entry| entry.key == "shop.scroll-down")
        .expect("shop scroll picture");
    let panel_scroll = picker
        .entries
        .iter()
        .find(|entry| entry.key == "panels.scroll-down")
        .expect("panel scroll picture");
    assert!(
        shop_scroll.name.ends_with("(Shop)"),
        "duplicate picture names say where they belong: {}",
        shop_scroll.name
    );
    assert!(
        panel_scroll.name.ends_with("(Panels)"),
        "duplicate picture names say where they belong: {}",
        panel_scroll.name
    );
    assert_ne!(shop_scroll.name, panel_scroll.name);
    let mut names: Vec<&str> = picker
        .entries
        .iter()
        .map(|entry| entry.name.as_str())
        .collect();
    names.sort_unstable();
    let before = names.len();
    names.dedup();
    assert_eq!(
        before,
        names.len(),
        "every picture choice has a distinct name"
    );
    assert!(
        picker
            .entries
            .iter()
            .any(|entry| entry.name == "Shop Window Background"),
        "names are Title Case"
    );
    assert!(
        picker
            .entries
            .iter()
            .any(|entry| entry.name == "Player Menu Row 1")
    );
    assert!(
        !picker
            .entries
            .iter()
            .any(|entry| entry.name == "Player Menu Row 0"),
        "numbered series start at 1"
    );
    assert_eq!(
        picker.rects[0],
        [0, 0, 284, 290],
        "frame starts at the current picture"
    );
    let with_thumbs = picker
        .entries
        .iter()
        .filter(|entry| entry.thumbnail.is_some())
        .count();
    assert!(
        with_thumbs * 100 >= picker.entries.len() * 85,
        "{with_thumbs} of {} pictures have thumbnails",
        picker.entries.len()
    );
}

#[test]
fn both_client_presets_show_their_own_screens_and_graphics() {
    let Some((mut old, _old_temp, _old_hooks)) = open_project("gui-preset-028", 1280, 900) else {
        return;
    };
    assert_eq!(
        old.app().open.as_ref().unwrap().project.manifest.preset,
        "0.0.28"
    );
    let keys_028: Vec<String> = old
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .gui_data()
        .screens
        .keys()
        .cloned()
        .collect();
    let doc028 = DocKey::GuiScreen("character-select".to_owned());
    old.send(Msg::Document(DocumentMsg::Open(doc028.clone())));
    settle(&mut old);
    let (image_028, data_028) = {
        let open = old.app().open.as_ref().unwrap();
        let data = open.project.gui_data();
        let doc = old
            .app()
            .documents
            .iter()
            .find(|d| d.key == doc028)
            .and_then(|d| d.gui.as_ref())
            .expect("028 character select");
        (
            doc.rendered_image.clone().expect("drawn").rgba().to_vec(),
            data,
        )
    };
    assert!(
        data_028.screens["character-select"]
            .elements
            .iter()
            .any(|element| element.name == "New Character"),
        "0.0.28 character select has the New Character window"
    );
    assert!(!data_028.screens.contains_key("notification"));
    assert_eq!(
        data_028.screens["create-character"].rect,
        [140, 120, 360, 240]
    );
    assert!(keys_028.len() < 60, "0.0.28 has its own smaller screen set");

    let Some((mut new, _new_temp, _new_hooks)) = open_0329_project("gui-preset-03x", 1280, 900)
    else {
        return;
    };
    assert_eq!(
        new.app().open.as_ref().unwrap().project.manifest.preset,
        "0.3.x"
    );
    let keys_03: Vec<String> = new
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .gui_data()
        .screens
        .keys()
        .cloned()
        .collect();
    assert!(keys_03.len() > keys_028.len());
    assert!(keys_03.iter().any(|key| key == "notification"));
    let doc03 = DocKey::GuiScreen("character-select".to_owned());
    new.send(Msg::Document(DocumentMsg::Open(doc03.clone())));
    settle(&mut new);
    let (image_03, data_03) = {
        let open = new.app().open.as_ref().unwrap();
        let data = open.project.gui_data();
        let doc = new
            .app()
            .documents
            .iter()
            .find(|d| d.key == doc03)
            .and_then(|d| d.gui.as_ref())
            .expect("03 character select");
        (
            doc.rendered_image.clone().expect("drawn").rgba().to_vec(),
            data,
        )
    };
    assert_ne!(
        data_03.screens["create-character"].rect,
        [140, 120, 360, 240]
    );
    assert_ne!(
        image_028, image_03,
        "the real 0.0.28 and 0.3.29K graphics differ"
    );
}

#[test]
fn every_screen_opens_in_both_presets_without_gui_problems() {
    for (label, preset, expected_count, open_fn) in [
        (
            "gui-all-028",
            "0.0.28",
            59usize,
            (|label: &str, w: i32, h: i32| open_project(label, w, h))
                as fn(&str, i32, i32) -> Option<(Harness<App>, TempDir, TestHooks)>,
        ),
        (
            "gui-all-03x",
            "0.3.x",
            70usize,
            (|label: &str, w: i32, h: i32| open_0329_project(label, w, h))
                as fn(&str, i32, i32) -> Option<(Harness<App>, TempDir, TestHooks)>,
        ),
    ] {
        let Some((mut h, _temp, _hooks)) = open_fn(label, 1280, 900) else {
            continue;
        };
        let project = h.app().open.as_ref().unwrap().project.clone();
        assert_eq!(project.manifest.preset, preset);
        let data = project.gui_data();
        let refs = h.app().open.as_ref().unwrap().refs.clone();
        let source = h.app().bitmaps.clone();
        let problems = crate::app::validate_with_source(&project, &refs, source.as_ref());
        let gui_problems: Vec<_> = problems
            .iter()
            .filter(|problem| {
                matches!(
                    problem.location,
                    eostudio_core::validate::Location::Gui { .. }
                )
            })
            .collect();
        assert!(
            gui_problems.is_empty(),
            "{preset} has no GUI problems: {gui_problems:?}"
        );
        let keys: Vec<String> = data.screens.keys().cloned().collect();
        assert_eq!(
            keys.len(),
            expected_count,
            "{preset} opens all built-in screens"
        );
        for key in keys {
            let doc = DocKey::GuiScreen(key.clone());
            h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
            settle(&mut h);
            let (previews, surface) = {
                let state = screen_doc(&h, &doc);
                (state.previews.len(), state.surface)
            };
            assert!(previews > 0, "{key} has previews");
            assert!(
                h.ui()[surface].background_image().is_some(),
                "{key} draws its background"
            );
            h.send(Msg::Dock(DockMsg::CloseRequested(doc.panel_id())));
            settle(&mut h);
        }
    }
}

#[test]
#[ignore = "perf: run with cargo xtask perf"]
fn perf_gui_screen_open_release_timing() {
    let Some((mut h, _temp, _hooks)) = open_0329_project("gui-perf", 1280, 900) else {
        return;
    };
    let keys: Vec<String> = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .gui_data()
        .screens
        .keys()
        .cloned()
        .collect();
    let mut worst = 0.0f64;
    let mut worst_key = String::new();
    for key in keys {
        let doc = DocKey::GuiScreen(key.clone());
        let start = std::time::Instant::now();
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        settle(&mut h);
        let elapsed = start.elapsed().as_secs_f64() * 1000.0;
        if elapsed > worst {
            worst = elapsed;
            worst_key = key;
        }
        h.send(Msg::Dock(DockMsg::CloseRequested(doc.panel_id())));
        settle(&mut h);
    }
    perf_budget(
        &format!("open GUI screen (slowest: {worst_key})"),
        worst,
        150.0,
        true,
    );
}

#[test]
fn layout_fits_main_and_shop_screens_at_1024_and_1920() {
    for (label, width, height, open_fn) in [
        (
            "gui-layout-1024",
            1024,
            768,
            (|label: &str, w: i32, h: i32| open_0329_project(label, w, h))
                as fn(&str, i32, i32) -> Option<(Harness<App>, TempDir, TestHooks)>,
        ),
        (
            "gui-layout-1920",
            1920,
            1080,
            (|label: &str, w: i32, h: i32| open_0329_project(label, w, h))
                as fn(&str, i32, i32) -> Option<(Harness<App>, TempDir, TestHooks)>,
        ),
    ] {
        let Some((mut h, _temp, _hooks)) = open_fn(label, width, height) else {
            return;
        };
        for screen in ["main-menu", "shop", "panel-inventory"] {
            let doc = DocKey::GuiScreen(screen.to_owned());
            h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
            settle(&mut h);
            let (
                doc_w,
                doc_h,
                center_w,
                center_h,
                surface,
                tabs,
                collapsed,
                parts_group,
                props_group,
            ) = {
                let state = screen_doc(&h, &doc);
                (
                    state.width,
                    state.height,
                    state.center_w,
                    state.center_h,
                    state.surface,
                    state.tabs_mode,
                    state.side_collapsed,
                    state.parts_group,
                    state.props_group,
                )
            };
            let side_visible = h.ui()[parts_group].is_visible() || h.ui()[props_group].is_visible();
            let zoom = h.ui()[surface].zoom_percent();
            let (form_w, form_h, origin_x, origin_y, image_size) = {
                let state = screen_doc(&h, &doc);
                (
                    state.form_w,
                    state.form_h,
                    state.surface_origin_x,
                    state.surface_origin_y,
                    state
                        .rendered_image
                        .as_ref()
                        .map(|image| (image.width(), image.height())),
                )
            };
            if screen == "panel-inventory" {
                assert_eq!(
                    (form_w, form_h),
                    (640, 480),
                    "panel sits on the 640x480 game screen"
                );
                assert_eq!(
                    (origin_x, origin_y),
                    (102, 330),
                    "panel place on the game screen"
                );
                assert_eq!(
                    image_size,
                    Some((640, 480)),
                    "the composed panel picture covers the game screen"
                );
            }
            eprintln!(
                "{width}x{height} {screen}: doc {doc_w}x{doc_h} center {center_w}x{center_h} zoom {zoom} tabs {tabs} collapsed {collapsed} side {side_visible}"
            );
            if width == 1024 {
                assert!(tabs, "narrow layout uses tabbed side dock");
                assert!(
                    zoom >= 75,
                    "the 640x480 screen shows at 75% or more: {zoom}"
                );
                let scaled_w = 640 * zoom / 100;
                let scaled_h = 480 * zoom / 100;
                assert!(
                    scaled_w + 24 <= center_w && scaled_h + 24 <= center_h,
                    "the whole 640x480 screen fits at {zoom}%: {scaled_w}x{scaled_h} in {center_w}x{center_h}"
                );
                // Collapsing the side dock keeps at least 640 px for the surface.
                h.send(Msg::Gui(GuiMsg::ToggleSide { doc: doc.clone() }));
                settle(&mut h);
                let collapsed_center = screen_doc(&h, &doc).center_w;
                eprintln!("  collapsed center: {collapsed_center}");
                assert!(
                    collapsed_center >= 640,
                    "collapsed surface {collapsed_center}"
                );
                h.send(Msg::Gui(GuiMsg::ToggleSide { doc: doc.clone() }));
                settle(&mut h);
            } else {
                assert!(!tabs, "wide layout shows Parts and Properties side by side");
                assert_eq!(zoom, 100, "wide layout shows the screen at 100%");
                assert!(
                    center_w >= 640,
                    "wide surface keeps at least 640 px: {center_w}"
                );
            }
            h.send(Msg::Dock(DockMsg::CloseRequested(doc.panel_id())));
            settle(&mut h);
        }
    }
}

fn save_and_wait(h: &mut Harness<App>) {
    h.send(Msg::Menu(MenuMsg::Save));
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        settle(h);
        let dirty = h
            .app()
            .open
            .as_ref()
            .is_some_and(|open| open.project.is_dirty());
        if !dirty || Instant::now() >= deadline {
            break;
        }
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
    assert!(!h.app().open.as_ref().unwrap().project.is_dirty(), "saved");
}

fn reloaded_gui(project_dir: &std::path::Path) -> eostudio_core::gui::GuiData {
    let loaded = Project::load(&NativeFs, project_dir.to_string_lossy().as_ref()).expect("reload");
    loaded.gui_data()
}

fn proof_shop(
    label: &str,
) -> Option<(Harness<App>, TempDir, TestHooks, std::path::PathBuf, DocKey)> {
    let (mut h, temp, hooks) = open_project(label, 1280, 900)?;
    let doc = open_shop(&mut h);
    let path = h.app().open.as_ref().unwrap().path.clone();
    Some((h, temp, hooks, path, doc))
}

#[test]
fn proof_move_undo_redo_save_reload_and_reset() {
    let Some((mut h, _temp, _hooks, path, doc)) = proof_shop("gui-proof-move-c") else {
        return;
    };
    select_part(&mut h, &doc, "title");
    let default = element(&shop_screen(&h), "title").rect;
    assert_ne!(default[0], 40);
    let change = || {
        Msg::Gui(GuiMsg::PropertyChange {
            doc: doc.clone(),
            id: PropertyId::new(21),
            value: PropValue::Integer(40),
        })
    };
    h.send(change());
    settle(&mut h);
    assert_eq!(element(&shop_screen(&h), "title").rect[0], 40);
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert_eq!(element(&shop_screen(&h), "title").rect, default);
    h.send(Msg::Menu(MenuMsg::Redo));
    settle(&mut h);
    assert_eq!(element(&shop_screen(&h), "title").rect[0], 40);
    save_and_wait(&mut h);
    assert_eq!(
        element(&reloaded_gui(&path).screens["shop"], "title").rect[0],
        40
    );
    h.send(Msg::Gui(GuiMsg::PropertyReset {
        doc: doc.clone(),
        id: PropertyId::new(21),
    }));
    settle(&mut h);
    assert_eq!(element(&shop_screen(&h), "title").rect, default);
    save_and_wait(&mut h);
    assert_eq!(
        element(&reloaded_gui(&path).screens["shop"], "title").rect,
        default
    );
}

#[test]
fn proof_resize_undo_redo_save_reload_and_reset() {
    let Some((mut h, _temp, _hooks, path, doc)) = proof_shop("gui-proof-resize-c") else {
        return;
    };
    select_part(&mut h, &doc, "title");
    let default = element(&shop_screen(&h), "title").rect;
    h.send(Msg::Gui(GuiMsg::PropertyChange {
        doc: doc.clone(),
        id: PropertyId::new(23),
        value: PropValue::Integer(150),
    }));
    settle(&mut h);
    assert_eq!(element(&shop_screen(&h), "title").rect[2], 150);
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert_eq!(element(&shop_screen(&h), "title").rect, default);
    h.send(Msg::Menu(MenuMsg::Redo));
    settle(&mut h);
    assert_eq!(element(&shop_screen(&h), "title").rect[2], 150);
    save_and_wait(&mut h);
    assert_eq!(
        element(&reloaded_gui(&path).screens["shop"], "title").rect[2],
        150
    );
    h.send(Msg::Gui(GuiMsg::PropertyReset {
        doc: doc.clone(),
        id: PropertyId::new(23),
    }));
    settle(&mut h);
    assert_eq!(element(&shop_screen(&h), "title").rect, default);
    save_and_wait(&mut h);
    assert_eq!(
        element(&reloaded_gui(&path).screens["shop"], "title").rect,
        default
    );
}

#[test]
fn proof_align_undo_redo_save_reload_and_reset() {
    let Some((mut h, _temp, _hooks, path, doc)) = proof_shop("gui-proof-align-c") else {
        return;
    };
    let screen = shop_screen(&h);
    let ids: Vec<bevel::DesignId> = ["background", "title"]
        .iter()
        .map(|id| {
            let index = screen
                .elements
                .iter()
                .position(|element| element.id == *id)
                .unwrap();
            bevel::DesignId::new(index as u32 + 1)
        })
        .collect();
    h.send(Msg::Gui(GuiMsg::Design {
        doc: doc.clone(),
        event: bevel::DesignEvent::Select(ids),
    }));
    settle(&mut h);
    let title_left = element(&shop_screen(&h), "title").rect[0];
    let default_left = element(&shop_screen(&h), "background").rect[0];
    assert_ne!(title_left, default_left);
    h.send(Msg::Gui(GuiMsg::Tool {
        doc: doc.clone(),
        action: GuiToolAction::AlignLeft,
    }));
    settle(&mut h);
    assert_eq!(element(&shop_screen(&h), "background").rect[0], title_left);
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert_eq!(
        element(&shop_screen(&h), "background").rect[0],
        default_left
    );
    h.send(Msg::Menu(MenuMsg::Redo));
    settle(&mut h);
    assert_eq!(element(&shop_screen(&h), "background").rect[0], title_left);
    save_and_wait(&mut h);
    assert_eq!(
        element(&reloaded_gui(&path).screens["shop"], "background").rect[0],
        title_left
    );
    select_part(&mut h, &doc, "background");
    h.send(Msg::Gui(GuiMsg::PropertyReset {
        doc: doc.clone(),
        id: PropertyId::new(21),
    }));
    settle(&mut h);
    assert_eq!(
        element(&shop_screen(&h), "background").rect[0],
        default_left
    );
    save_and_wait(&mut h);
    assert_eq!(
        element(&reloaded_gui(&path).screens["shop"], "background").rect[0],
        default_left
    );
}

#[test]
fn proof_picture_undo_redo_save_reload_and_reset() {
    let Some((mut h, _temp, _hooks, path, doc)) = proof_shop("gui-proof-picture-c") else {
        return;
    };
    select_part(&mut h, &doc, "background");
    let default = element(&shop_screen(&h), "background").sprite.clone();
    h.send(Msg::Gui(GuiMsg::PropertyActivate {
        doc: doc.clone(),
        id: PropertyId::new(40),
    }));
    settle(&mut h);
    h.send(Msg::Gui(GuiMsg::PickerFilter(String::new())));
    settle(&mut h);
    h.send(Msg::Gui(GuiMsg::PickerSelect(Some(0))));
    settle(&mut h);
    h.send(Msg::Gui(GuiMsg::PickerAccept {
        mode: GuiPickerMode::Sprites,
    }));
    settle(&mut h);
    let chosen = element(&shop_screen(&h), "background").sprite.clone();
    assert_ne!(chosen, default);
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert_eq!(element(&shop_screen(&h), "background").sprite, default);
    h.send(Msg::Menu(MenuMsg::Redo));
    settle(&mut h);
    assert_eq!(element(&shop_screen(&h), "background").sprite, chosen);
    save_and_wait(&mut h);
    assert_eq!(
        element(&reloaded_gui(&path).screens["shop"], "background").sprite,
        chosen
    );
    h.send(Msg::Gui(GuiMsg::PropertyReset {
        doc: doc.clone(),
        id: PropertyId::new(40),
    }));
    settle(&mut h);
    assert_eq!(element(&shop_screen(&h), "background").sprite, default);
    save_and_wait(&mut h);
    assert_eq!(
        element(&reloaded_gui(&path).screens["shop"], "background").sprite,
        default
    );
}

#[test]
fn proof_text_undo_redo_save_reload_and_reset() {
    let Some((mut h, _temp, _hooks)) = open_project("gui-proof-text-c", 1280, 900) else {
        return;
    };
    let doc = DocKey::GuiScreen("panel-group".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    settle(&mut h);
    let path = h.app().open.as_ref().unwrap().path.clone();
    select_part(&mut h, &doc, "member-hp-label");
    let default = element(
        &h.app().open.as_ref().unwrap().project.gui_data().screens["panel-group"],
        "member-hp-label",
    )
    .text
    .clone();
    assert_eq!(default.as_deref(), Some("HP"));
    h.send(Msg::Gui(GuiMsg::PropertyChange {
        doc: doc.clone(),
        id: PropertyId::new(60),
        value: PropValue::Text("HP+".to_owned()),
    }));
    settle(&mut h);
    assert_eq!(
        element(
            &h.app().open.as_ref().unwrap().project.gui_data().screens["panel-group"],
            "member-hp-label"
        )
        .text
        .as_deref(),
        Some("HP+")
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert_eq!(
        element(
            &h.app().open.as_ref().unwrap().project.gui_data().screens["panel-group"],
            "member-hp-label"
        )
        .text,
        default
    );
    h.send(Msg::Menu(MenuMsg::Redo));
    settle(&mut h);
    save_and_wait(&mut h);
    assert_eq!(
        element(
            &reloaded_gui(&path).screens["panel-group"],
            "member-hp-label"
        )
        .text
        .as_deref(),
        Some("HP+")
    );
    h.send(Msg::Gui(GuiMsg::PropertyReset {
        doc: doc.clone(),
        id: PropertyId::new(60),
    }));
    settle(&mut h);
    assert_eq!(
        element(
            &h.app().open.as_ref().unwrap().project.gui_data().screens["panel-group"],
            "member-hp-label"
        )
        .text,
        default
    );
    save_and_wait(&mut h);
    assert_eq!(
        element(
            &reloaded_gui(&path).screens["panel-group"],
            "member-hp-label"
        )
        .text,
        default
    );
}

#[test]
fn proof_color_undo_redo_save_reload_and_reset() {
    let Some((mut h, _temp, _hooks)) = open_project("gui-proof-color-c", 1280, 900) else {
        return;
    };
    let doc = DocKey::GuiScreen("panel-group".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    settle(&mut h);
    let path = h.app().open.as_ref().unwrap().path.clone();
    select_part(&mut h, &doc, "count");
    let default = element(
        &h.app().open.as_ref().unwrap().project.gui_data().screens["panel-group"],
        "count",
    )
    .color
    .clone();
    assert_eq!(default.as_deref(), Some("#e6e6e6"));
    h.send(Msg::Gui(GuiMsg::PropertyChange {
        doc: doc.clone(),
        id: PropertyId::new(69),
        value: PropValue::Color(bevel::Color::rgb(0x123456)),
    }));
    settle(&mut h);
    assert_eq!(
        element(
            &h.app().open.as_ref().unwrap().project.gui_data().screens["panel-group"],
            "count"
        )
        .color
        .as_deref(),
        Some("#123456")
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert_eq!(
        element(
            &h.app().open.as_ref().unwrap().project.gui_data().screens["panel-group"],
            "count"
        )
        .color,
        default
    );
    h.send(Msg::Menu(MenuMsg::Redo));
    settle(&mut h);
    save_and_wait(&mut h);
    assert_eq!(
        element(&reloaded_gui(&path).screens["panel-group"], "count")
            .color
            .as_deref(),
        Some("#123456")
    );
    h.send(Msg::Gui(GuiMsg::PropertyReset {
        doc: doc.clone(),
        id: PropertyId::new(69),
    }));
    settle(&mut h);
    assert_eq!(
        element(
            &h.app().open.as_ref().unwrap().project.gui_data().screens["panel-group"],
            "count"
        )
        .color,
        default
    );
    save_and_wait(&mut h);
    assert_eq!(
        element(&reloaded_gui(&path).screens["panel-group"], "count").color,
        default
    );
}

#[test]
fn proof_font_undo_redo_save_reload_and_reset() {
    let Some((mut h, _temp, _hooks)) = open_project("gui-proof-font-c", 1280, 900) else {
        return;
    };
    let doc = DocKey::GuiScreen("panel-group".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    settle(&mut h);
    let path = h.app().open.as_ref().unwrap().path.clone();
    select_part(&mut h, &doc, "count");
    let data = h.app().open.as_ref().unwrap().project.gui_data();
    let default = element(&data.screens["panel-group"], "count").style.clone();
    assert_eq!(default.as_deref(), Some("panel"));
    let dialog_index = data
        .theme
        .styles
        .keys()
        .position(|key| key == "dialog")
        .expect("dialog style")
        + 1;
    h.send(Msg::Gui(GuiMsg::PropertyChange {
        doc: doc.clone(),
        id: PropertyId::new(62),
        value: PropValue::Enum(dialog_index),
    }));
    settle(&mut h);
    assert_eq!(
        element(
            &h.app().open.as_ref().unwrap().project.gui_data().screens["panel-group"],
            "count"
        )
        .style
        .as_deref(),
        Some("dialog")
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert_eq!(
        element(
            &h.app().open.as_ref().unwrap().project.gui_data().screens["panel-group"],
            "count"
        )
        .style,
        default
    );
    h.send(Msg::Menu(MenuMsg::Redo));
    settle(&mut h);
    save_and_wait(&mut h);
    assert_eq!(
        element(&reloaded_gui(&path).screens["panel-group"], "count")
            .style
            .as_deref(),
        Some("dialog")
    );
    h.send(Msg::Gui(GuiMsg::PropertyReset {
        doc: doc.clone(),
        id: PropertyId::new(62),
    }));
    settle(&mut h);
    assert_eq!(
        element(
            &h.app().open.as_ref().unwrap().project.gui_data().screens["panel-group"],
            "count"
        )
        .style,
        default
    );
    save_and_wait(&mut h);
    assert_eq!(
        element(&reloaded_gui(&path).screens["panel-group"], "count").style,
        default
    );
}

#[test]
fn proof_click_area_undo_redo_save_reload_and_reset() {
    let Some((mut h, _temp, _hooks, path, doc)) = proof_shop("gui-proof-click-c") else {
        return;
    };
    select_part(&mut h, &doc, "title");
    let default = element(&shop_screen(&h), "title").hit;
    assert_eq!(default, None);
    h.send(Msg::Gui(GuiMsg::PropertyChange {
        doc: doc.clone(),
        id: PropertyId::new(201),
        value: PropValue::Integer(40),
    }));
    settle(&mut h);
    let changed = element(&shop_screen(&h), "title").hit;
    assert_eq!(changed.map(|hit| hit[0]), Some(40));
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert_eq!(element(&shop_screen(&h), "title").hit, default);
    h.send(Msg::Menu(MenuMsg::Redo));
    settle(&mut h);
    assert_eq!(element(&shop_screen(&h), "title").hit, changed);
    save_and_wait(&mut h);
    assert_eq!(
        element(&reloaded_gui(&path).screens["shop"], "title").hit,
        changed
    );
    h.send(Msg::Gui(GuiMsg::PropertyReset {
        doc: doc.clone(),
        id: PropertyId::new(201),
    }));
    settle(&mut h);
    assert_eq!(element(&shop_screen(&h), "title").hit, default);
    save_and_wait(&mut h);
    assert_eq!(
        element(&reloaded_gui(&path).screens["shop"], "title").hit,
        default
    );
}

#[test]
fn proof_hover_message_undo_redo_save_reload_and_reset() {
    let Some((mut h, _temp, _hooks)) = open_project("gui-proof-hover-c", 1280, 900) else {
        return;
    };
    let doc = DocKey::GuiScreen("panel-inventory".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    settle(&mut h);
    let path = h.app().open.as_ref().unwrap().path.clone();
    select_part(&mut h, &doc, "grid");
    let key = element(
        &h.app().open.as_ref().unwrap().project.gui_data().screens["panel-inventory"],
        "grid",
    )
    .hint
    .clone()
    .expect("grid hint message");
    let default = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .gui_data()
        .messages
        .messages[&key]
        .text
        .clone();
    assert_ne!(default, "Look closely");
    h.send(Msg::Gui(GuiMsg::PropertyChange {
        doc: doc.clone(),
        id: PropertyId::new(280),
        value: PropValue::Text("Look closely".to_owned()),
    }));
    settle(&mut h);
    assert_eq!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .gui_data()
            .messages
            .messages[&key]
            .text,
        "Look closely"
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert_eq!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .gui_data()
            .messages
            .messages[&key]
            .text,
        default
    );
    h.send(Msg::Menu(MenuMsg::Redo));
    settle(&mut h);
    save_and_wait(&mut h);
    assert_eq!(
        reloaded_gui(&path).messages.messages[&key].text,
        "Look closely"
    );
    h.send(Msg::Gui(GuiMsg::PropertyReset {
        doc: doc.clone(),
        id: PropertyId::new(280),
    }));
    settle(&mut h);
    assert_eq!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .gui_data()
            .messages
            .messages[&key]
            .text,
        default
    );
    save_and_wait(&mut h);
    assert_eq!(reloaded_gui(&path).messages.messages[&key].text, default);
}

// --- r11-create: New Screen, parts palette, choosers and Any Size Window sprites ---

#[test]
fn r11_new_screen_dialog_makes_a_ready_frame_and_own_screens_rename_duplicate_and_undo() {
    use crate::msg::{ScreenDialogMsg, TreeAction, TreeMsg};
    let Some((mut h, _temp, _hooks)) = open_0329_project("r11-new-screen", 1280, 900) else {
        return;
    };
    h.send(Msg::Menu(MenuMsg::NewScreen));
    settle(&mut h);
    assert!(
        h.app().gui_screen_dialog.is_some(),
        "New Screen dialog opens"
    );
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Name(
        "My Panel".to_owned(),
    ))));
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Kind(2))));
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Start(1))));
    settle(&mut h);
    let first_frame = match h.app().gui_screen_dialog.as_ref() {
        Some(crate::gui_doc::create::GuiScreenDialog::New(dialog)) => {
            assert!(
                !dialog.frames.is_empty(),
                "ready frames list has backgrounds"
            );
            dialog.frames[0].clone()
        }
        _ => panic!("new screen dialog"),
    };
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Accept)));
    settle(&mut h);
    let data = h.app().open.as_ref().unwrap().project.gui_data();
    let screen = data.screens.get("my-panel").expect("new screen");
    assert_eq!(screen.name, "My Panel");
    assert_eq!(screen.kind, eostudio_core::gui::ScreenKind::Panel);
    let background = screen
        .elements
        .iter()
        .find(|element| element.id == "background")
        .expect("ready frame background");
    assert_eq!(
        background.sprite.as_deref(),
        Some(first_frame.sprite.as_str())
    );
    assert_eq!(
        (screen.rect[2], screen.rect[3]),
        (first_frame.width, first_frame.height)
    );
    assert!(
        gui::check(&data, None).is_empty(),
        "{:?}",
        gui::check(&data, None)
    );

    // Undo removes the new screen file, Redo puts it back.
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert!(
        !h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .gui_data()
            .screens
            .contains_key("my-panel")
    );
    h.send(Msg::Menu(MenuMsg::Redo));
    settle(&mut h);
    assert!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .gui_data()
            .screens
            .contains_key("my-panel")
    );

    // Rename from the tree; the tab title and screen name change, undo restores it.
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::RenameKey,
        node_key: "gui-screen:my-panel".to_owned(),
    }));
    settle(&mut h);
    assert!(h.app().gui_screen_dialog.is_some(), "rename dialog opens");
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Name(
        "Renamed Panel".to_owned(),
    ))));
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Accept)));
    settle(&mut h);
    assert_eq!(
        h.app().open.as_ref().unwrap().project.gui_data().screens["my-panel"].name,
        "Renamed Panel"
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert_eq!(
        h.app().open.as_ref().unwrap().project.gui_data().screens["my-panel"].name,
        "My Panel"
    );
    h.send(Msg::Menu(MenuMsg::Redo));
    settle(&mut h);

    // Duplicate makes an independent copy.
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::Duplicate,
        node_key: "gui-screen:my-panel".to_owned(),
    }));
    settle(&mut h);
    let data = h.app().open.as_ref().unwrap().project.gui_data();
    let copy_key = data
        .screens
        .keys()
        .find(|key| key.as_str() != "my-panel" && key.starts_with("my-panel"))
        .cloned()
        .unwrap_or_else(|| {
            data.screens
                .keys()
                .find(|key| key.as_str() == "renamed-panel-copy")
                .cloned()
                .expect("copy screen")
        });
    let copy_doc = DocKey::GuiScreen(copy_key.clone());
    assert!(
        h.app()
            .documents
            .iter()
            .any(|document| document.key == copy_doc)
    );
    select_part(&mut h, &copy_doc, "background");
    let props = screen_doc(&h, &copy_doc).props;
    let name_id = h.ui()[props]
        .rows()
        .iter()
        .flat_map(|row| row.children_rows())
        .find(|row| row.name() == "Name")
        .map(|row| row.property_id())
        .expect("Name row");
    h.send(Msg::Gui(GuiMsg::PropertyChange {
        doc: copy_doc.clone(),
        id: name_id,
        value: PropValue::Text("Copy Background".to_owned()),
    }));
    settle(&mut h);
    let data = h.app().open.as_ref().unwrap().project.gui_data();
    assert_eq!(
        data.screens[&copy_key]
            .elements
            .iter()
            .find(|element| element.id == "background")
            .unwrap()
            .name,
        "Copy Background"
    );
    assert_eq!(
        data.screens["my-panel"]
            .elements
            .iter()
            .find(|element| element.id == "background")
            .unwrap()
            .name,
        first_frame.name
    );

    // Copy of a built-in screen: edit the text on the copy, the original stays.
    h.send(Msg::Menu(MenuMsg::NewScreen));
    settle(&mut h);
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Name(
        "Shop Copy".to_owned(),
    ))));
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Kind(0))));
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Start(2))));
    settle(&mut h);
    let shop_row = match h.app().gui_screen_dialog.as_ref() {
        Some(crate::gui_doc::create::GuiScreenDialog::New(dialog)) => dialog
            .screens
            .iter()
            .position(|(key, _, _)| key == "shop")
            .expect("shop in copy list"),
        _ => panic!("new screen dialog"),
    };
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Copy(Some(
        shop_row,
    )))));
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Accept)));
    settle(&mut h);
    let copy_key = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .gui_data()
        .screens
        .values()
        .find(|screen| screen.name == "Shop Copy")
        .expect("shop copy")
        .key
        .clone();
    let copy_doc = DocKey::GuiScreen(copy_key.clone());
    select_part(&mut h, &copy_doc, "title");
    h.send(Msg::Gui(GuiMsg::PropertyChange {
        doc: copy_doc.clone(),
        id: PropertyId::new(60),
        value: PropValue::Text("Copied title".to_owned()),
    }));
    settle(&mut h);
    let data = h.app().open.as_ref().unwrap().project.gui_data();
    assert_eq!(
        data.screens[&copy_key]
            .elements
            .iter()
            .find(|element| element.id == "title")
            .unwrap()
            .text
            .as_deref(),
        Some("Copied title")
    );
    assert_ne!(
        data.screens["shop"]
            .elements
            .iter()
            .find(|element| element.id == "title")
            .unwrap()
            .text
            .as_deref(),
        Some("Copied title")
    );
}

#[test]
fn r11_palette_parts_are_usable_and_selection_saves_as_a_project_part() {
    use crate::msg::ScreenDialogMsg;
    let Some((mut h, _temp, _hooks)) = open_0329_project("r11-palette", 1280, 900) else {
        return;
    };
    h.send(Msg::Menu(MenuMsg::NewScreen));
    settle(&mut h);
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Name(
        "Palette Test".to_owned(),
    ))));
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Kind(4))));
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Accept)));
    settle(&mut h);
    let doc = DocKey::GuiScreen("palette-test".to_owned());
    let (palette_canvas, surface, surface_origin) = {
        let state = screen_doc(&h, &doc);
        (
            state.palette.canvas,
            state.surface,
            (state.surface_origin_x, state.surface_origin_y),
        )
    };
    let _ = palette_canvas;
    let place =
        |h: &mut Harness<App>, group: usize, key: &str, x: i32, y: i32, w: i32, hgt: i32| {
            h.send(Msg::Gui(GuiMsg::PaletteGroup(group)));
            settle(h);
            let row = {
                let state = screen_doc(h, &doc);
                state
                    .palette
                    .visible
                    .iter()
                    .position(|item_index| state.palette.all_items[*item_index].key == key)
                    .unwrap_or_else(|| panic!("palette item {key}"))
            };
            h.send(Msg::Gui(GuiMsg::PaletteActivate(Some(row))));
            settle(h);
            h.send(Msg::Gui(GuiMsg::Design {
                doc: doc.clone(),
                event: bevel::DesignEvent::Create(bevel::DesignCreate {
                    rect: bevel::Rect::new(x, y, w, hgt),
                    clicked: true,
                }),
            }));
            settle(h);
        };
    place(
        &mut h,
        0,
        "builtin.button",
        20 + surface_origin.0,
        20 + surface_origin.1,
        90,
        28,
    );
    place(
        &mut h,
        2,
        "builtin.list",
        140 + surface_origin.0,
        20 + surface_origin.1,
        238,
        80,
    );
    place(
        &mut h,
        2,
        "builtin.item-grid",
        400 + surface_origin.0,
        20 + surface_origin.1,
        168,
        104,
    );
    place(
        &mut h,
        1,
        "builtin.text-box",
        20 + surface_origin.0,
        180 + surface_origin.1,
        140,
        21,
    );
    place(
        &mut h,
        3,
        "builtin.bar",
        200 + surface_origin.0,
        180 + surface_origin.1,
        120,
        10,
    );
    place(
        &mut h,
        5,
        "builtin.area",
        20 + surface_origin.0,
        230 + surface_origin.1,
        100,
        32,
    );

    let data = h.app().open.as_ref().unwrap().project.gui_data();
    let screen = data.screens.get("palette-test").expect("screen").clone();
    let button = screen
        .elements
        .iter()
        .find(|element| element.kind == eostudio_core::gui::ElementKind::Button)
        .expect("button part");
    let sprite_key = button.sprite.as_deref().expect("button sprite");
    assert!(
        data.sprites[sprite_key].states.contains_key("hover"),
        "the button has normal and hover pictures"
    );
    let list = screen
        .elements
        .iter()
        .find(|element| element.kind == eostudio_core::gui::ElementKind::List)
        .expect("list part");
    assert_eq!(list.source.as_deref(), Some("shop.items"));
    let scroll = screen
        .elements
        .iter()
        .find(|element| element.kind == eostudio_core::gui::ElementKind::Scrollbar)
        .expect("scroll bar");
    assert_eq!(scroll.target.as_deref(), Some(list.id.as_str()));
    let up = scroll.up.as_ref().expect("scroll up");
    assert_eq!(up.action.as_deref(), Some("shop.scroll-up"));
    assert!(
        screen.elements.iter().any(
            |element| element.parent.as_deref() == Some(list.id.as_str())
                && element.kind == eostudio_core::gui::ElementKind::Label
                && element.text.as_deref() == Some("{item.name|capitalize}")
        )
    );
    let price = screen
        .elements
        .iter()
        .find(|element| {
            element.parent.as_deref() == Some(list.id.as_str())
                && element.kind == eostudio_core::gui::ElementKind::Label
                && element.name == "Item Price"
        })
        .expect("second list line");
    assert_eq!(
        price.text.as_deref(),
        Some("{text:game.Price}: {item.price}")
    );
    let grid = screen
        .elements
        .iter()
        .find(|element| {
            element.kind == eostudio_core::gui::ElementKind::List
                && element.id.contains("slot-grid")
        })
        .expect("slot grid");
    assert_eq!(grid.source.as_deref(), Some("inventory.items"));
    let edit = screen
        .elements
        .iter()
        .find(|element| element.kind == eostudio_core::gui::ElementKind::Edit)
        .expect("text box");
    assert_eq!(edit.value.as_deref(), Some("game.amount_text"));
    let bar = screen
        .elements
        .iter()
        .find(|element| element.kind == eostudio_core::gui::ElementKind::Bar)
        .expect("bar");
    assert_eq!(bar.value.as_deref(), Some("status.health"));
    assert_eq!(
        data.values["status.health"].sample,
        Some(eostudio_core::gui::GuiValue::Number(86))
    );
    assert_eq!(
        button.drag, None,
        "a placed button does not drag the window"
    );
    assert_eq!(list.drag, None, "a placed list does not drag the window");
    assert_eq!(edit.drag, None, "a text box does not drag the window");
    assert_eq!(bar.drag, None, "a bar does not drag the window");
    assert_eq!(
        element(&shop_screen(&h), "background").drag,
        Some(eostudio_core::gui::DragKind::Window),
        "only the window background drags the window"
    );
    select_part(&mut h, &doc, &button.id);
    let props = screen_doc(&h, &doc).props;
    let drag_row = h.ui()[props]
        .rows()
        .iter()
        .flat_map(|row| row.children_rows())
        .find(|row| row.name() == "Drag")
        .cloned()
        .expect("Drag row");
    assert_eq!(
        drag_row.value(),
        &PropValue::Enum(0),
        "Drag defaults to none"
    );
    let findings = gui::check(&data, None);
    assert!(findings.is_empty(), "{findings:#?}");

    // Drag from the palette onto the screen places another part at the pointer.
    h.send(Msg::Gui(GuiMsg::PaletteGroup(0)));
    settle(&mut h);
    let row = {
        let state = screen_doc(&h, &doc);
        state
            .palette
            .visible
            .iter()
            .position(|item_index| {
                state.palette.all_items[*item_index].key == "builtin.wide-button"
            })
            .expect("wide button row")
    };
    let canvas_rect = h.widget_rect(palette_canvas).expect("palette canvas");
    let surface_rect = h.widget_rect(surface).expect("surface");
    let canvas_w = screen_doc(&h, &doc).palette.canvas_w;
    let down_local = bevel::Point::new(
        if row % 2 == 1 { canvas_w / 2 + 10 } else { 10 },
        26 * (row as i32 / 2) + 10,
    );
    let drop_abs = bevel::Point::new(surface_rect.x + 80, surface_rect.y + 80);
    let canvas_local_drop =
        bevel::Point::new(drop_abs.x - canvas_rect.x, drop_abs.y - canvas_rect.y);
    let buttons_down = bevel::MouseButtons {
        left: true,
        ..Default::default()
    };
    h.send(Msg::Gui(GuiMsg::PaletteMouse {
        doc: doc.clone(),
        event: bevel::MouseEvent {
            kind: bevel::MouseKind::Down(bevel::MouseButton::Left),
            position: down_local,
            buttons: buttons_down,
            modifiers: Modifiers::NONE,
            clicks: 1,
        },
    }));
    h.send(Msg::Gui(GuiMsg::PaletteMouse {
        doc: doc.clone(),
        event: bevel::MouseEvent {
            kind: bevel::MouseKind::Move,
            position: canvas_local_drop,
            buttons: buttons_down,
            modifiers: Modifiers::NONE,
            clicks: 0,
        },
    }));
    h.send(Msg::Gui(GuiMsg::PaletteMouse {
        doc: doc.clone(),
        event: bevel::MouseEvent {
            kind: bevel::MouseKind::Up(bevel::MouseButton::Left),
            position: canvas_local_drop,
            buttons: Default::default(),
            modifiers: Modifiers::NONE,
            clicks: 1,
        },
    }));
    settle(&mut h);
    let data = h.app().open.as_ref().unwrap().project.gui_data();
    let screen = &data.screens["palette-test"];
    assert!(
        screen
            .elements
            .iter()
            .filter(|element| element.kind == eostudio_core::gui::ElementKind::Button)
            .count()
            >= 2,
        "drag from palette added a wide button"
    );

    // Save Selection as Part.
    let button_index = screen
        .elements
        .iter()
        .position(|element| element.kind == eostudio_core::gui::ElementKind::Button)
        .unwrap();
    h.send(Msg::Gui(GuiMsg::Design {
        doc: doc.clone(),
        event: bevel::DesignEvent::Select(vec![bevel::DesignId::new(button_index as u32 + 1)]),
    }));
    settle(&mut h);
    h.send(Msg::Gui(GuiMsg::Tool {
        doc: doc.clone(),
        action: GuiToolAction::SaveSelectionAsPart,
    }));
    settle(&mut h);
    assert!(h.app().gui_part_dialog.is_some(), "part name dialog opens");
    h.send(Msg::Gui(GuiMsg::PartNameDialog(
        crate::msg::PartDialogMsg::Name("My Button".to_owned()),
    )));
    h.send(Msg::Gui(GuiMsg::PartDialogClosed(bevel::ModalResult::Ok)));
    settle(&mut h);
    let data = h.app().open.as_ref().unwrap().project.gui_data();
    assert!(
        data.parts
            .values()
            .any(|part| part.name == "My Button" && part.width == 90 && part.height == 28),
        "parts: {:?}",
        data.parts
    );
    h.send(Msg::Gui(GuiMsg::PaletteGroup(6)));
    settle(&mut h);
    let state = screen_doc(&h, &doc);
    assert!(
        state
            .palette
            .visible
            .iter()
            .any(|index| state.palette.all_items[*index].name == "My Button")
    );
    h.send(Msg::Gui(GuiMsg::PaletteGroup(7)));
    settle(&mut h);
    let state = screen_doc(&h, &doc);
    assert!(
        state
            .palette
            .visible
            .iter()
            .any(|index| state.palette.all_items[*index].name == "Shop: item row")
    );

    // Undo and redo the saved part.
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert!(
        !h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .gui_data()
            .parts
            .values()
            .any(|part| part.name == "My Button")
    );
    h.send(Msg::Menu(MenuMsg::Redo));
    settle(&mut h);
    assert!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .gui_data()
            .parts
            .values()
            .any(|part| part.name == "My Button")
    );
}

#[test]
fn r11_chooser_creates_own_value_and_action_and_deletion_lists_uses() {
    use crate::msg::{ChooserMsg, ScreenDialogMsg};
    let Some((mut h, _temp, _hooks)) = open_0329_project("r11-chooser", 1280, 900) else {
        return;
    };
    h.send(Msg::Menu(MenuMsg::NewScreen));
    settle(&mut h);
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Name(
        "Chooser Test".to_owned(),
    ))));
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Kind(4))));
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Accept)));
    settle(&mut h);
    let doc = DocKey::GuiScreen("chooser-test".to_owned());
    let (origin_x, origin_y) = {
        let state = screen_doc(&h, &doc);
        (state.surface_origin_x, state.surface_origin_y)
    };
    let place =
        |h: &mut Harness<App>, group: usize, key: &str, x: i32, y: i32, w: i32, hgt: i32| {
            h.send(Msg::Gui(GuiMsg::PaletteGroup(group)));
            settle(h);
            let row = {
                let state = screen_doc(h, &doc);
                state
                    .palette
                    .visible
                    .iter()
                    .position(|item_index| state.palette.all_items[*item_index].key == key)
                    .unwrap_or_else(|| panic!("palette item {key}"))
            };
            h.send(Msg::Gui(GuiMsg::PaletteActivate(Some(row))));
            settle(h);
            h.send(Msg::Gui(GuiMsg::Design {
                doc: doc.clone(),
                event: bevel::DesignEvent::Create(bevel::DesignCreate {
                    rect: bevel::Rect::new(x + origin_x, y + origin_y, w, hgt),
                    clicked: true,
                }),
            }));
            settle(h);
        };
    place(&mut h, 0, "builtin.button", 20, 20, 90, 28);
    place(&mut h, 3, "builtin.bar", 20, 90, 120, 10);
    let screen_parts = |h: &Harness<App>| {
        h.app().open.as_ref().unwrap().project.gui_data().screens["chooser-test"].clone()
    };
    let select_kind = |h: &mut Harness<App>, kind: eostudio_core::gui::ElementKind| {
        let screen = screen_parts(h);
        let index = screen
            .elements
            .iter()
            .position(|element| element.kind == kind)
            .expect("part");
        h.send(Msg::Gui(GuiMsg::Design {
            doc: doc.clone(),
            event: bevel::DesignEvent::Select(vec![bevel::DesignId::new(index as u32 + 1)]),
        }));
        settle(h);
    };

    // Own action through the action chooser.
    select_kind(&mut h, eostudio_core::gui::ElementKind::Button);
    h.send(Msg::Gui(GuiMsg::OpenActionChooser {
        doc: doc.clone(),
        field: 0,
    }));
    settle(&mut h);
    assert!(h.app().gui_chooser.is_some(), "action chooser opens");
    h.send(Msg::Gui(GuiMsg::Chooser(ChooserMsg::NewName(
        "Say Hello".to_owned(),
    ))));
    h.send(Msg::Gui(GuiMsg::Chooser(ChooserMsg::NewDescription(
        "Shows a friendly greeting".to_owned(),
    ))));
    h.send(Msg::Gui(GuiMsg::Chooser(ChooserMsg::Create)));
    settle(&mut h);
    let data = h.app().open.as_ref().unwrap().project.gui_data();
    let action_key = data
        .actions
        .values()
        .find(|action| action.name == "Say Hello")
        .expect("own action created")
        .key
        .clone();
    assert_eq!(
        data.actions[&action_key].description,
        "Shows a friendly greeting"
    );
    h.send(Msg::Gui(GuiMsg::Chooser(ChooserMsg::Use)));
    settle(&mut h);
    let screen = screen_parts(&h);
    let button = screen
        .elements
        .iter()
        .find(|element| element.kind == eostudio_core::gui::ElementKind::Button)
        .unwrap();
    assert_eq!(button.action.as_deref(), Some(action_key.as_str()));

    // Own value through the value chooser.
    select_kind(&mut h, eostudio_core::gui::ElementKind::Bar);
    h.send(Msg::Gui(GuiMsg::OpenValueChooser {
        doc: doc.clone(),
        field: 0,
    }));
    settle(&mut h);
    assert!(h.app().gui_chooser.is_some(), "value chooser opens");
    h.send(Msg::Gui(GuiMsg::Chooser(ChooserMsg::NewName(
        "Test Score".to_owned(),
    ))));
    h.send(Msg::Gui(GuiMsg::Chooser(ChooserMsg::NewKind(1))));
    h.send(Msg::Gui(GuiMsg::Chooser(ChooserMsg::NewSample(
        "42".to_owned(),
    ))));
    h.send(Msg::Gui(GuiMsg::Chooser(ChooserMsg::NewDescription(
        "A sample score".to_owned(),
    ))));
    h.send(Msg::Gui(GuiMsg::Chooser(ChooserMsg::Create)));
    settle(&mut h);
    let data = h.app().open.as_ref().unwrap().project.gui_data();
    let value_key = data
        .values
        .values()
        .find(|value| value.name == "Test Score")
        .expect("own value created")
        .key
        .clone();
    assert_eq!(
        data.values[&value_key].sample,
        Some(eostudio_core::gui::GuiValue::Number(42))
    );
    assert_eq!(data.values[&value_key].description, "A sample score");
    h.send(Msg::Gui(GuiMsg::Chooser(ChooserMsg::Use)));
    settle(&mut h);
    let screen = screen_parts(&h);
    let bar = screen
        .elements
        .iter()
        .find(|element| element.kind == eostudio_core::gui::ElementKind::Bar)
        .unwrap();
    assert_eq!(bar.value.as_deref(), Some(value_key.as_str()));
    let data = h.app().open.as_ref().unwrap().project.gui_data();
    assert!(
        gui::check(&data, None).is_empty(),
        "{:?}",
        gui::check(&data, None)
    );

    // Delete the action in use: lists the part and asks.
    select_kind(&mut h, eostudio_core::gui::ElementKind::Button);
    h.send(Msg::Gui(GuiMsg::OpenActionChooser {
        doc: doc.clone(),
        field: 0,
    }));
    settle(&mut h);
    h.send(Msg::Gui(GuiMsg::Chooser(ChooserMsg::Delete)));
    settle(&mut h);
    let prompt = h
        .app()
        .gui_delete_prompt
        .as_ref()
        .expect("action deletion asks");
    assert!(
        prompt
            .uses
            .iter()
            .any(|line| line.contains("Chooser Test") && line.contains("Button")),
        "{:?}",
        prompt.uses
    );
    h.send(Msg::Gui(GuiMsg::DeletePromptClosed(bevel::ModalResult::Ok)));
    settle(&mut h);
    let data = h.app().open.as_ref().unwrap().project.gui_data();
    assert!(!data.actions.contains_key(&action_key));
    assert!(gui::check(&data, None).iter().any(|finding| {
        finding.kind == "missing-action" && finding.screen.as_deref() == Some("chooser-test")
    }));

    // Delete the value in use: lists the bar and asks.
    select_kind(&mut h, eostudio_core::gui::ElementKind::Bar);
    h.send(Msg::Gui(GuiMsg::OpenValueChooser {
        doc: doc.clone(),
        field: 0,
    }));
    settle(&mut h);
    h.send(Msg::Gui(GuiMsg::Chooser(ChooserMsg::Delete)));
    settle(&mut h);
    let prompt = h
        .app()
        .gui_delete_prompt
        .as_ref()
        .expect("value deletion asks");
    assert!(
        prompt
            .uses
            .iter()
            .any(|line| line.contains("Chooser Test") && line.contains("Progress Bar")),
        "{:?}",
        prompt.uses
    );
    h.send(Msg::Gui(GuiMsg::DeletePromptClosed(bevel::ModalResult::Ok)));
    settle(&mut h);
    let data = h.app().open.as_ref().unwrap().project.gui_data();
    assert!(!data.values.contains_key(&value_key));
    assert!(gui::check(&data, None).iter().any(|finding| {
        finding.kind == "missing-value" && finding.screen.as_deref() == Some("chooser-test")
    }));

    // Delete a picture in use from the picture picker.
    h.send(Msg::Menu(MenuMsg::NewScreen));
    settle(&mut h);
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Name(
        "Picture Delete".to_owned(),
    ))));
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Kind(4))));
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Accept)));
    settle(&mut h);
    let pic_doc = DocKey::GuiScreen("picture-delete".to_owned());
    h.send(Msg::Gui(GuiMsg::PaletteGroup(4)));
    settle(&mut h);
    let row = {
        let state = screen_doc(&h, &pic_doc);
        state
            .palette
            .visible
            .iter()
            .position(|item_index| state.palette.all_items[*item_index].key == "builtin.image")
            .unwrap()
    };
    h.send(Msg::Gui(GuiMsg::PaletteActivate(Some(row))));
    settle(&mut h);
    h.send(Msg::Gui(GuiMsg::Design {
        doc: pic_doc.clone(),
        event: bevel::DesignEvent::Create(bevel::DesignCreate {
            rect: bevel::Rect::new(10, 10, 32, 31),
            clicked: true,
        }),
    }));
    settle(&mut h);
    select_part(&mut h, &pic_doc, "image");
    h.send(Msg::Gui(GuiMsg::PropertyActivate {
        doc: pic_doc.clone(),
        id: PropertyId::new(40),
    }));
    settle(&mut h);
    assert!(h.app().gui_picker.is_some(), "picture picker opens");
    h.send(Msg::Gui(GuiMsg::DeleteCurrentSprite));
    settle(&mut h);
    let prompt = h
        .app()
        .gui_delete_prompt
        .as_ref()
        .expect("picture deletion asks");
    assert!(
        prompt
            .uses
            .iter()
            .any(|line| line.contains("Picture Delete") && line.contains("Image")),
        "{:?}",
        prompt.uses
    );
    h.send(Msg::Gui(GuiMsg::DeletePromptClosed(bevel::ModalResult::Ok)));
    settle(&mut h);
    let data = h.app().open.as_ref().unwrap().project.gui_data();
    assert!(!data.sprites.contains_key("game.icon-0"));
    assert!(gui::check(&data, None).iter().any(|finding| {
        finding.kind == "missing-sprite" && finding.screen.as_deref() == Some("picture-delete")
    }));
}

#[test]
fn r11_proof_new_window_from_parts_roundtrips_and_undoes_everything() {
    use crate::msg::{ChooserMsg, ScreenDialogMsg};
    let Some((mut h, _temp, _hooks)) = open_0329_project("r11-proof-window", 1280, 900) else {
        return;
    };
    let path = h.app().open.as_ref().unwrap().path.clone();
    h.send(Msg::Menu(MenuMsg::NewScreen));
    settle(&mut h);
    let frame_index = match h.app().gui_screen_dialog.as_ref() {
        Some(crate::gui_doc::create::GuiScreenDialog::New(dialog)) => {
            let best = dialog
                .frames
                .iter()
                .enumerate()
                .max_by_key(|(_, frame)| (frame.width as i64) * (frame.height as i64))
                .map(|(index, _)| index)
                .expect("ready frame");
            assert!(dialog.frames[best].width >= 293 && dialog.frames[best].height >= 200);
            best
        }
        _ => panic!("new screen dialog"),
    };
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Name(
        "Proof Window".to_owned(),
    ))));
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Kind(0))));
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Start(1))));
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Frame(
        Some(frame_index),
    ))));
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Accept)));
    settle(&mut h);
    let doc = DocKey::GuiScreen("proof-window".to_owned());
    let (origin_x, origin_y) = {
        let state = screen_doc(&h, &doc);
        (state.surface_origin_x, state.surface_origin_y)
    };
    let place = |h: &mut Harness<App>, group: usize, key: &str, x: i32, y: i32| -> String {
        h.send(Msg::Gui(GuiMsg::PaletteGroup(group)));
        settle(h);
        let row = {
            let state = screen_doc(h, &doc);
            state
                .palette
                .visible
                .iter()
                .position(|item_index| state.palette.all_items[*item_index].key == key)
                .unwrap_or_else(|| panic!("palette item {key}"))
        };
        h.send(Msg::Gui(GuiMsg::PaletteActivate(Some(row))));
        settle(h);
        let item = {
            let state = screen_doc(h, &doc);
            state.palette.current_item().expect("selected part").clone()
        };
        h.send(Msg::Gui(GuiMsg::Design {
            doc: doc.clone(),
            event: bevel::DesignEvent::Create(bevel::DesignCreate {
                rect: bevel::Rect::new(x + origin_x, y + origin_y, item.width, item.height),
                clicked: true,
            }),
        }));
        settle(h);
        screen_doc(h, &doc)
            .primary
            .clone()
            .expect("new part selected")
    };
    // Title, list with scroll bar, text box, two buttons and a bar.
    let title = place(&mut h, 1, "builtin.title", 20, 12);
    let _list = place(&mut h, 2, "builtin.list", 20, 44);
    let _text_box = place(&mut h, 1, "builtin.text-box", 280, 44);
    let ok_button = place(&mut h, 0, "builtin.button", 20, 140);
    let _cancel_button = place(&mut h, 0, "builtin.button", 130, 140);
    let bar = place(&mut h, 3, "builtin.bar", 20, 190);
    let change = |h: &mut Harness<App>, part: &str, id: u32, value: PropValue| {
        h.send(Msg::Gui(GuiMsg::SelectPart {
            doc: doc.clone(),
            part: Some(part.to_owned()),
        }));
        settle(h);
        h.send(Msg::Gui(GuiMsg::PropertyChange {
            doc: doc.clone(),
            id: PropertyId::new(id),
            value,
        }));
        settle(h);
    };
    change(
        &mut h,
        &title,
        60,
        PropValue::Text("Proof Window".to_owned()),
    );
    change(&mut h, &ok_button, 61, PropValue::Text("OK".to_owned()));
    // The button arrives with the built-in hover message; editing its words
    // updates the client string table, so it stays a hover message from the strings.
    change(
        &mut h,
        &ok_button,
        280,
        PropValue::Text("Hover proof message".to_owned()),
    );
    // Own action on the first button.
    select_part(&mut h, &doc, &ok_button);
    h.send(Msg::Gui(GuiMsg::OpenActionChooser {
        doc: doc.clone(),
        field: 0,
    }));
    settle(&mut h);
    h.send(Msg::Gui(GuiMsg::Chooser(ChooserMsg::NewName(
        "Proof Action".to_owned(),
    ))));
    h.send(Msg::Gui(GuiMsg::Chooser(ChooserMsg::NewDescription(
        "Does the proof work".to_owned(),
    ))));
    h.send(Msg::Gui(GuiMsg::Chooser(ChooserMsg::Create)));
    settle(&mut h);
    h.send(Msg::Gui(GuiMsg::Chooser(ChooserMsg::Use)));
    settle(&mut h);
    // Own value on the progress bar.
    select_part(&mut h, &doc, &bar);
    h.send(Msg::Gui(GuiMsg::OpenValueChooser {
        doc: doc.clone(),
        field: 0,
    }));
    settle(&mut h);
    h.send(Msg::Gui(GuiMsg::Chooser(ChooserMsg::NewName(
        "Proof Counter".to_owned(),
    ))));
    h.send(Msg::Gui(GuiMsg::Chooser(ChooserMsg::NewKind(1))));
    h.send(Msg::Gui(GuiMsg::Chooser(ChooserMsg::NewSample(
        "7".to_owned(),
    ))));
    h.send(Msg::Gui(GuiMsg::Chooser(ChooserMsg::NewDescription(
        "Sample counter for the proof".to_owned(),
    ))));
    h.send(Msg::Gui(GuiMsg::Chooser(ChooserMsg::Create)));
    settle(&mut h);
    h.send(Msg::Gui(GuiMsg::Chooser(ChooserMsg::Use)));
    settle(&mut h);
    let project = h.app().open.as_ref().unwrap().project.clone();
    let data = project.gui_data();
    let screen = data.screens.get("proof-window").expect("proof window");
    assert_eq!(
        screen
            .elements
            .iter()
            .filter(|e| e.kind == eostudio_core::gui::ElementKind::Button)
            .count(),
        2
    );
    assert!(
        screen
            .elements
            .iter()
            .any(|e| e.kind == eostudio_core::gui::ElementKind::List)
    );
    assert!(
        screen
            .elements
            .iter()
            .any(|e| e.kind == eostudio_core::gui::ElementKind::Scrollbar)
    );
    assert!(
        screen
            .elements
            .iter()
            .any(|e| e.kind == eostudio_core::gui::ElementKind::Edit)
    );
    assert!(
        screen
            .elements
            .iter()
            .any(|e| e.kind == eostudio_core::gui::ElementKind::Bar)
    );
    let ok = screen.elements.iter().find(|e| e.id == ok_button).unwrap();
    assert_eq!(
        ok.action
            .as_deref()
            .map(|key| data.actions[key].name.as_str()),
        Some("Proof Action")
    );
    let bar_el = screen.elements.iter().find(|e| e.id == bar).unwrap();
    assert_eq!(
        bar_el
            .value
            .as_deref()
            .map(|key| data.values[key].name.as_str()),
        Some("Proof Counter")
    );
    assert_eq!(
        crate::gui_doc::content::string_words(&project, &data, "game.SeeInventory").as_deref(),
        Some("Hover proof message")
    );
    assert_eq!(
        crate::gui_doc::content::message_words(&data, &project, "hud.inventory-hover"),
        "Hover proof message"
    );
    let refs = h.app().open.as_ref().unwrap().refs.clone();
    let source = h.app().bitmaps.clone();
    let problems = crate::app::validate_with_source(&project, &refs, source.as_ref());
    assert!(
        !problems.iter().any(|problem| matches!(
            problem.location,
            eostudio_core::validate::Location::Gui { .. }
        )),
        "{problems:?}"
    );
    assert!(
        gui::check(&data, None).is_empty(),
        "{:?}",
        gui::check(&data, None)
    );

    // Save and reload; the model is identical.
    save_and_wait(&mut h);
    let saved_model = h.app().open.as_ref().unwrap().project.gui_data();
    let reloaded = reloaded_gui(&path);
    assert_eq!(reloaded, saved_model, "the reloaded core model matches");
    let canonical = |data: &eostudio_core::gui::GuiData| {
        format!(
            "{:?}|{:?}|{:?}|{:?}|{:?}|{:?}",
            data.screens, data.sprites, data.values, data.actions, data.messages, data.parts
        )
    };
    assert_eq!(canonical(&reloaded), canonical(&saved_model));

    // Undo every step back to the untouched built-in data, then redo everything.
    let history = |h: &Harness<App>| {
        h.app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .map(|document| document.gui_history.clone())
    };
    let mut undone = 0usize;
    while history(&h)
        .and_then(|history| history.undo_label().map(str::to_owned))
        .is_some()
    {
        h.send(Msg::Menu(MenuMsg::Undo));
        settle(&mut h);
        undone += 1;
        assert!(undone < 100, "undo settles");
    }
    assert!(undone > 8, "many steps were undone: {undone}");
    assert!(
        !h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .gui_data()
            .screens
            .contains_key("proof-window")
    );
    assert!(
        !h.app().documents.iter().any(|document| document.key == doc),
        "undo of New Screen closes its tab"
    );
    let original_screen_count = gui::builtin_for_preset("0.3.x").screens.len();
    assert_eq!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .gui_data()
            .screens
            .len(),
        original_screen_count
    );
    for step in 0..undone {
        h.send(Msg::Menu(MenuMsg::Redo));
        settle(&mut h);
        if step == 0 {
            assert!(
                h.app().documents.iter().any(|document| document.key == doc),
                "Redo of New Screen reopens its tab"
            );
        }
    }
    assert!(
        history(&h).is_some_and(|history| history.redo_label().is_none()),
        "redo consumes every step"
    );
    let redone_model = h.app().open.as_ref().unwrap().project.gui_data();
    assert_eq!(redone_model, saved_model);
    let project = h.app().open.as_ref().unwrap().project.clone();
    assert_eq!(
        crate::gui_doc::content::message_words(&redone_model, &project, "hud.inventory-hover"),
        "Hover proof message"
    );
}

#[test]
fn r11_picker_cuts_an_any_size_window_picture_and_saves_it() {
    let Some((mut h, _temp, _hooks)) = open_project("r11-any-size-picker", 1280, 900) else {
        return;
    };
    let doc = open_shop(&mut h);
    let path = h.app().open.as_ref().unwrap().path.clone();
    select_part(&mut h, &doc, "background");
    h.send(Msg::Gui(GuiMsg::PropertyActivate {
        doc: doc.clone(),
        id: PropertyId::new(40),
    }));
    settle(&mut h);
    h.send(Msg::Gui(GuiMsg::PickerRect(bevel::Rect::new(0, 0, 48, 20))));
    h.send(Msg::Gui(GuiMsg::PickerResizeAny(true)));
    for (index, value) in [8, 5, 7, 4].into_iter().enumerate() {
        h.send(Msg::Gui(GuiMsg::PickerSlice { index, value }));
    }
    h.send(Msg::Gui(GuiMsg::PickerName("Framed Picture".to_owned())));
    settle(&mut h);
    h.send(Msg::Gui(GuiMsg::PickerAccept {
        mode: GuiPickerMode::Cut,
    }));
    settle(&mut h);
    let data = h.app().open.as_ref().unwrap().project.gui_data();
    let key = element(&data.screens["shop"], "background")
        .sprite
        .clone()
        .expect("background sprite");
    let sprite = data.sprites.get(&key).expect("new sprite");
    assert_eq!(sprite.name, "Framed Picture");
    assert_eq!(sprite.slices, Some([8, 5, 7, 4]));
    let state = gui::GuiState::new(&data);
    let items = gui::evaluate_screen(&data, "shop", &state);
    let background = items
        .iter()
        .find(|item| item.element == "background")
        .expect("background draw item");
    match &background.kind {
        gui::DrawKind::Sprite(draw) => {
            assert_eq!(draw.slices, Some([8, 5, 7, 4]));
            assert_eq!((draw.width, draw.height), (284, 290));
        }
        other => panic!("unexpected background draw: {other:?}"),
    }
    save_and_wait(&mut h);
    let loaded = reloaded_gui(&path);
    assert_eq!(loaded.sprites[&key].slices, Some([8, 5, 7, 4]));
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    let data = h.app().open.as_ref().unwrap().project.gui_data();
    assert!(!data.sprites.contains_key(&key));
}

#[test]
fn r11_deleting_an_own_screen_in_use_lists_the_action_and_asks() {
    use crate::msg::TreeAction;
    let temp = TempDir::new("r11-delete-screen");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("config");
    fs::create_dir_all(project_dir.join("gui")).expect("gui folder");
    if !import_0329_project(&project_dir) {
        return;
    }
    fs::write(
        project_dir.join("gui/actions.toml"),
        "[[action]]\nkey = \"test.open-held\"\nname = \"Open Held Screen\"\ndescription = \"\"\nopens = [\"held-screen\"]\n",
    )
    .expect("seed action");
    let hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1280, 900).expect("a GPU adapter");
    let deadline = Instant::now() + Duration::from_secs(60);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "project load timed out");
        let _ = h.wait_for_message(Duration::from_millis(100));
    }
    let form = h.app().form;
    h.ui().set_form_size(form, 1280, 900);
    settle(&mut h);
    h.send(Msg::Menu(MenuMsg::NewScreen));
    settle(&mut h);
    h.send(Msg::Gui(GuiMsg::ScreenDialog(
        crate::msg::ScreenDialogMsg::Name("Held Screen".to_owned()),
    )));
    h.send(Msg::Gui(GuiMsg::ScreenDialog(
        crate::msg::ScreenDialogMsg::Kind(4),
    )));
    h.send(Msg::Gui(GuiMsg::ScreenDialog(
        crate::msg::ScreenDialogMsg::Accept,
    )));
    settle(&mut h);
    assert!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .gui_data()
            .screens
            .contains_key("held-screen")
    );
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::Delete,
        node_key: "gui-screen:held-screen".to_owned(),
    }));
    settle(&mut h);
    let prompt = h
        .app()
        .gui_delete_prompt
        .as_ref()
        .expect("deleting a used screen asks");
    assert!(
        prompt
            .uses
            .iter()
            .any(|line| line.contains("Action: Open Held Screen")),
        "{:?}",
        prompt.uses
    );
    h.send(Msg::Gui(GuiMsg::DeletePromptClosed(
        bevel::ModalResult::Cancel,
    )));
    settle(&mut h);
    assert!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .gui_data()
            .screens
            .contains_key("held-screen")
    );
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::Delete,
        node_key: "gui-screen:held-screen".to_owned(),
    }));
    settle(&mut h);
    h.send(Msg::Gui(GuiMsg::DeletePromptClosed(bevel::ModalResult::Ok)));
    settle(&mut h);
    let data = h.app().open.as_ref().unwrap().project.gui_data();
    assert!(!data.screens.contains_key("held-screen"));
    assert!(gui::check(&data, None).iter().any(|finding| {
        finding.kind == "missing-screen" && finding.element.as_deref() == Some("test.open-held")
    }));
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .gui_data()
            .screens
            .contains_key("held-screen")
    );
    drop(h);
    drop(hooks);
}

#[test]
fn r11c2_choosers_guard_builtins_and_show_name_errors_only_after_typing() {
    use crate::msg::ChooserMsg;
    let Some((mut h, _temp, _hooks)) = open_0329_project("r11c2-choosers", 1280, 900) else {
        return;
    };
    let doc = open_shop(&mut h);
    select_part(&mut h, &doc, "title");
    for kind in [
        crate::gui_doc::chooser::ChooserKind::Action,
        crate::gui_doc::chooser::ChooserKind::Value,
    ] {
        let open_message = if kind == crate::gui_doc::chooser::ChooserKind::Action {
            GuiMsg::OpenActionChooser {
                doc: doc.clone(),
                field: 0,
            }
        } else {
            GuiMsg::OpenValueChooser {
                doc: doc.clone(),
                field: 0,
            }
        };
        h.send(Msg::Gui(open_message));
        settle(&mut h);
        let (delete, create, validation, list, builtin, entry_count) = {
            let chooser = h.app().gui_chooser.as_ref().expect("chooser open");
            let entry = chooser
                .selected
                .and_then(|row| chooser.visible.get(row))
                .and_then(|index| chooser.entries.get(*index))
                .expect("selected entry");
            (
                chooser.delete_button,
                chooser.create_button,
                chooser.validation,
                chooser.list,
                entry.builtin,
                chooser.entries.len(),
            )
        };
        assert!(builtin, "starts on a built-in entry");
        assert!(
            !h.ui()[delete].is_enabled(),
            "built-in entries cannot be deleted"
        );
        assert!(!h.ui()[create].is_enabled(), "create asks for a name");
        assert_eq!(
            h.ui()[validation].caption(),
            "",
            "no red message before typing"
        );
        let list_width = h.widget_rect(list).expect("list rectangle").width;
        let columns: i32 = h.ui()[list]
            .columns()
            .iter()
            .map(bevel::Column::get_width)
            .sum();
        assert!(
            columns <= list_width - 17,
            "chooser columns {columns} fit beside the {list_width} px list without a horizontal bar"
        );
        h.send(Msg::Gui(GuiMsg::Chooser(ChooserMsg::Delete)));
        settle(&mut h);
        assert!(
            h.app().gui_delete_prompt.is_none(),
            "deleting a built-in entry is ignored"
        );
        assert_eq!(
            h.app()
                .gui_chooser
                .as_ref()
                .map(|chooser| chooser.entries.len()),
            Some(entry_count)
        );
        h.send(Msg::Gui(GuiMsg::Chooser(ChooserMsg::NewName(
            "Temporary".to_owned(),
        ))));
        settle(&mut h);
        assert!(h.ui()[create].is_enabled());
        assert_eq!(h.ui()[validation].caption(), "");
        h.send(Msg::Gui(GuiMsg::Chooser(
            ChooserMsg::NewName(String::new()),
        )));
        settle(&mut h);
        assert!(!h.ui()[create].is_enabled());
        assert_eq!(
            h.ui()[validation].caption(),
            "Enter a name for your own entry."
        );
        h.send(Msg::Gui(GuiMsg::Chooser(ChooserMsg::Closed(
            bevel::ModalResult::Cancel,
        ))));
        settle(&mut h);
    }
}

#[test]
fn r11c2_properties_have_one_action_and_value_chooser_row() {
    let Some((mut h, _temp, _hooks)) = open_0329_project("r11c2-prop-choosers", 1280, 900) else {
        return;
    };
    let doc = open_shop(&mut h);
    fn all_names(rows: &[bevel::PropertyRow], out: &mut Vec<String>) {
        for row in rows {
            out.push(row.name().to_owned());
            all_names(row.children_rows(), out);
        }
    }
    select_part(&mut h, &doc, "close-menu");
    let props = screen_doc(&h, &doc).props;
    let rows = h.ui()[props].rows().to_vec();
    let mut names = Vec::new();
    all_names(&rows, &mut names);
    assert_eq!(
        names
            .iter()
            .filter(|name| name.as_str() == "Action")
            .count(),
        1,
        "{names:?}"
    );
    assert!(
        !names.iter().any(|name| name == "Choose Action"
            || name == "Choose Value"
            || name == "Choose Right Click Action"
            || name == "Choose Double Click Action"
            || name.contains("Pick or Make")),
        "duplicate chooser rows: {names:?}"
    );
    assert!(names.iter().any(|name| name == "Right Click Action"));
    assert!(names.iter().any(|name| name == "Double Click Action"));
    assert_eq!(
        h.ui()[props].value(PropertyId::new(257)),
        Some(&PropValue::Text("Close shop".to_owned())),
        "Action row shows the action name"
    );

    select_part(&mut h, &doc, "items");
    let props = screen_doc(&h, &doc).props;
    let rows = h.ui()[props].rows().to_vec();
    let mut names = Vec::new();
    all_names(&rows, &mut names);
    assert_eq!(
        names.iter().filter(|name| name.as_str() == "Value").count(),
        1,
        "{names:?}"
    );
    assert!(
        !names
            .iter()
            .any(|name| name == "Choose Value" || name == "Items")
    );
    assert_eq!(
        h.ui()[props].value(PropertyId::new(260)),
        Some(&PropValue::Text("Items shown".to_owned())),
        "Value row shows the value name"
    );
}

#[test]
fn r11c2_new_and_copied_screens_select_their_tree_row_and_keep_problems_clean() {
    use crate::msg::ScreenDialogMsg;
    let Some((mut h, _temp, _hooks)) = open_0329_project("r11c2-open-select", 1280, 900) else {
        return;
    };
    let settle_problems = |h: &mut Harness<App>| {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            h.run_timers();
            let _ = h.wait_for_message(Duration::from_millis(50));
            if h.app().problem_state.timer.is_none()
                && !h.app().problem_state.pending_full
                && h.app().problem_state.pending_records.is_empty()
            {
                break;
            }
            assert!(Instant::now() < deadline, "validation settles");
        }
        settle(h);
    };
    let selected_tree_keys = |h: &mut Harness<App>| -> Vec<String> {
        let tree = h.app().project_tree;
        let ui = h.ui();
        let nodes = ui[tree].selected_nodes();
        nodes
            .into_iter()
            .filter_map(|node| ui[tree].key(node).map(str::to_owned))
            .collect()
    };
    let check_open = |h: &mut Harness<App>, screen_key: &str, label: &str| {
        let doc = DocKey::GuiScreen(screen_key.to_owned());
        let dock = h.app().dock;
        assert_eq!(
            h.ui()[dock].active_document_id().map(str::to_owned),
            Some(doc.panel_id()),
            "{label} opens as the active tab"
        );
        assert!(
            selected_tree_keys(h)
                .iter()
                .any(|key| key == &format!("gui-screen:{screen_key}")),
            "{label} selects its tree row: {:?}",
            selected_tree_keys(h)
        );
        settle_problems(h);
        let gui_problems: Vec<_> = h
            .app()
            .problem_state
            .all()
            .iter()
            .filter(|problem| {
                matches!(
                    &problem.location,
                    eostudio_core::validate::Location::Gui { .. }
                )
            })
            .collect();
        assert!(
            gui_problems.is_empty(),
            "{label} keeps Problems clean: {gui_problems:?}"
        );
    };

    h.send(Msg::Menu(MenuMsg::NewScreen));
    settle(&mut h);
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Name(
        "Selection Test".to_owned(),
    ))));
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Kind(4))));
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Accept)));
    settle(&mut h);
    check_open(&mut h, "selection-test", "New screen");

    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert!(
        !h.app()
            .documents
            .iter()
            .any(|document| { document.key == DocKey::GuiScreen("selection-test".to_owned()) }),
        "Undo of New Screen closes its tab"
    );
    h.send(Msg::Menu(MenuMsg::Redo));
    settle(&mut h);
    check_open(&mut h, "selection-test", "Redone new screen");

    h.send(Msg::Menu(MenuMsg::NewScreen));
    settle(&mut h);
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Name(
        "Shop Copy".to_owned(),
    ))));
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Kind(0))));
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Start(2))));
    settle(&mut h);
    let shop_row = match h.app().gui_screen_dialog.as_ref() {
        Some(crate::gui_doc::create::GuiScreenDialog::New(dialog)) => dialog
            .screens
            .iter()
            .position(|(key, _, _)| key == "shop")
            .expect("shop in copy list"),
        _ => panic!("new screen dialog"),
    };
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Copy(Some(
        shop_row,
    )))));
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Accept)));
    settle(&mut h);
    check_open(&mut h, "shop-copy", "Copied screen");
}

#[test]
fn r11c2_dialogs_draw_no_literal_mnemonics() {
    use crate::msg::{ChooserMsg, PartDialogMsg, ScreenDialogMsg};
    let Some((mut h, _temp, _hooks)) = open_0329_project("r11c2-mnemonics", 1280, 900) else {
        return;
    };
    h.send(Msg::Menu(MenuMsg::NewScreen));
    settle(&mut h);
    assert_eq!(
        raw_mnemonic_widgets(&mut h),
        Vec::<String>::new(),
        "New Screen dialog"
    );
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Name(
        "Mnemonic Panel".to_owned(),
    ))));
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Kind(4))));
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Accept)));
    settle(&mut h);
    let outline = DocKey::GuiScreen("mnemonic-panel".to_owned());
    assert!(
        h.app()
            .documents
            .iter()
            .any(|document| document.key == outline)
    );

    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: crate::msg::TreeAction::RenameKey,
        node_key: "gui-screen:mnemonic-panel".to_owned(),
    }));
    settle(&mut h);
    assert!(h.app().gui_screen_dialog.is_some(), "rename dialog opens");
    assert_eq!(
        raw_mnemonic_widgets(&mut h),
        Vec::<String>::new(),
        "Rename dialog"
    );
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Closed(
        bevel::ModalResult::Cancel,
    ))));
    settle(&mut h);

    let doc = open_shop(&mut h);
    select_part(&mut h, &doc, "title");
    h.send(Msg::Gui(GuiMsg::OpenActionChooser {
        doc: doc.clone(),
        field: 0,
    }));
    settle(&mut h);
    assert!(h.app().gui_chooser.is_some(), "action chooser opens");
    assert_eq!(
        raw_mnemonic_widgets(&mut h),
        Vec::<String>::new(),
        "Choose Action dialog"
    );
    h.send(Msg::Gui(GuiMsg::Chooser(ChooserMsg::Closed(
        bevel::ModalResult::Cancel,
    ))));
    settle(&mut h);

    h.send(Msg::Gui(GuiMsg::OpenValueChooser {
        doc: doc.clone(),
        field: 0,
    }));
    settle(&mut h);
    assert!(h.app().gui_chooser.is_some(), "value chooser opens");
    assert_eq!(
        raw_mnemonic_widgets(&mut h),
        Vec::<String>::new(),
        "Choose Value dialog"
    );
    h.send(Msg::Gui(GuiMsg::Chooser(ChooserMsg::Closed(
        bevel::ModalResult::Cancel,
    ))));
    settle(&mut h);

    h.send(Msg::Gui(GuiMsg::Tool {
        doc: doc.clone(),
        action: GuiToolAction::SaveSelectionAsPart,
    }));
    settle(&mut h);
    assert!(h.app().gui_part_dialog.is_some(), "part dialog opens");
    assert_eq!(
        raw_mnemonic_widgets(&mut h),
        Vec::<String>::new(),
        "Save Selection as Part dialog"
    );
    h.send(Msg::Gui(GuiMsg::PartNameDialog(PartDialogMsg::Name(
        "Unused".to_owned(),
    ))));
    h.send(Msg::Gui(GuiMsg::PartDialogClosed(
        bevel::ModalResult::Cancel,
    )));
    settle(&mut h);
}

#[test]
fn r11c3_deleting_a_copied_screen_drops_its_own_values_and_undo_restores_them() {
    use crate::msg::{ScreenDialogMsg, TreeAction};
    let Some((mut h, _temp, _hooks)) = open_0329_project("r11c3-delete-copy", 1280, 900) else {
        return;
    };
    h.send(Msg::Menu(MenuMsg::NewScreen));
    settle(&mut h);
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Name(
        "Shop Copy".to_owned(),
    ))));
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Kind(0))));
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Start(2))));
    settle(&mut h);
    let shop_row = match h.app().gui_screen_dialog.as_ref() {
        Some(crate::gui_doc::create::GuiScreenDialog::New(dialog)) => dialog
            .screens
            .iter()
            .position(|(key, _, _)| key == "shop")
            .expect("shop in copy list"),
        _ => panic!("new screen dialog"),
    };
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Copy(Some(
        shop_row,
    )))));
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Accept)));
    settle(&mut h);
    {
        let project = h.app().open.as_ref().unwrap().project.clone();
        let data = project.gui_data();
        assert!(data.screens.contains_key("shop-copy"));
        assert!(
            data.values.contains_key("shop-copy.page"),
            "the copied screen gets its own page value"
        );
    }
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::Delete,
        node_key: "gui-screen:shop-copy".to_owned(),
    }));
    settle(&mut h);
    {
        let project = h.app().open.as_ref().unwrap().project.clone();
        let data = project.gui_data();
        assert!(!data.screens.contains_key("shop-copy"));
        assert!(
            !data.values.contains_key("shop-copy.page"),
            "deleting the copied screen removes its unused page value"
        );
        assert!(
            data.values.contains_key("shop.page"),
            "built-in values stay"
        );
    }
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    let project = h.app().open.as_ref().unwrap().project.clone();
    let data = project.gui_data();
    assert!(data.screens.contains_key("shop-copy"));
    assert!(
        data.values.contains_key("shop-copy.page"),
        "undo brings the copied screen value back"
    );
}

#[test]
fn r11c3_any_size_window_is_always_the_first_ready_frame_and_takes_its_size() {
    use crate::msg::ScreenDialogMsg;
    for preset in ["0.3.x", "0.0.28"] {
        let data = gui::builtin_for_preset(preset);
        let frames = crate::gui_doc::create::ready_frames(data);
        assert_eq!(frames[0].name, "Any Size Window", "{preset}");
        assert_eq!(frames[0].sprite, "window.any-size", "{preset}");
        let sprite = &data.sprites["window.any-size"];
        assert_eq!(sprite.slices, Some([11, 32, 11, 10]), "{preset}");
    }
    let Some((mut h, _temp, _hooks)) = open_0329_project("r11c3-any-size-new", 1280, 900) else {
        return;
    };
    h.send(Msg::Menu(MenuMsg::NewScreen));
    settle(&mut h);
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Start(1))));
    settle(&mut h);
    let (width_spin, height_spin) = match h.app().gui_screen_dialog.as_ref() {
        Some(crate::gui_doc::create::GuiScreenDialog::New(dialog)) => {
            assert_eq!(dialog.kind, 0, "windows are the default kind");
            assert_eq!(
                dialog.frame_selected,
                Some(0),
                "Any Size Window is selected by default for a Window"
            );
            assert_eq!(dialog.frames[0].name, "Any Size Window");
            (dialog.width_spin, dialog.height_spin)
        }
        _ => panic!("new screen dialog"),
    };
    assert!(h.ui()[width_spin].is_visible());
    assert!(h.ui()[height_spin].is_visible());
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Name(
        "Any Size Custom".to_owned(),
    ))));
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Width(420))));
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Height(260))));
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Accept)));
    settle(&mut h);
    let doc = DocKey::GuiScreen("any-size-custom".to_owned());
    {
        let project = h.app().open.as_ref().unwrap().project.clone();
        let data = project.gui_data();
        let screen = &data.screens["any-size-custom"];
        assert_eq!(screen.rect, [110, 110, 420, 260]);
        let background = element(screen, "background");
        assert_eq!(background.sprite.as_deref(), Some("window.any-size"));
        assert_eq!(background.rect, [0, 0, 420, 260]);
        assert_eq!(
            background.drag,
            Some(eostudio_core::gui::DragKind::Window),
            "the any-size window background drags the window"
        );
    }
    h.send(Msg::Gui(GuiMsg::SelectPart {
        doc: doc.clone(),
        part: None,
    }));
    settle(&mut h);
    h.send(Msg::Gui(GuiMsg::PropertyChange {
        doc: doc.clone(),
        id: PropertyId::new(5),
        value: PropValue::Integer(500),
    }));
    h.send(Msg::Gui(GuiMsg::PropertyChange {
        doc: doc.clone(),
        id: PropertyId::new(6),
        value: PropValue::Integer(300),
    }));
    settle(&mut h);
    let project = h.app().open.as_ref().unwrap().project.clone();
    let data = project.gui_data();
    let screen = &data.screens["any-size-custom"];
    assert_eq!(screen.rect, [110, 110, 500, 300]);
    assert_eq!(
        element(screen, "background").rect,
        [0, 0, 500, 300],
        "the Any Size Window picture follows the screen size"
    );
}

#[test]
fn r11c2_new_screen_frame_names_use_the_owning_screen() {
    let Some((mut h, _temp, _hooks)) = open_0329_project("r11c2-frame-names", 1280, 900) else {
        return;
    };
    h.send(Msg::Menu(MenuMsg::NewScreen));
    settle(&mut h);
    let dialog = match h.app().gui_screen_dialog.as_ref() {
        Some(crate::gui_doc::create::GuiScreenDialog::New(dialog)) => dialog,
        _ => panic!("new screen dialog"),
    };
    let names: Vec<&str> = dialog
        .frames
        .iter()
        .map(|frame| frame.name.as_str())
        .collect();
    for wanted in [
        "Trade Window",
        "Change Password",
        "Create Character",
        "Shop Window",
        "Bank Window",
        "Input Box",
        "Large Message",
        "Message Box",
        "Menu Message Box",
        "Picture Document",
    ] {
        assert!(
            names.contains(&wanted),
            "missing readable frame name {wanted}: {names:?}"
        );
    }
    for vague in [
        "Large", "Change", "Create", "Menu", "Picture", "Message", "Bank", "Trade",
    ] {
        assert!(
            !names.contains(&vague),
            "frame name {vague} says too little: {names:?}"
        );
    }
    let unique: std::collections::BTreeSet<&str> = names.iter().copied().collect();
    assert_eq!(
        unique.len(),
        names.len(),
        "frame names are unique: {names:?}"
    );
    let h = &h;
    let _ = h;
}

#[test]
fn r11c3_item_slot_grid_is_few_parts_with_tiled_cells_that_follow_its_grid() {
    use crate::msg::ScreenDialogMsg;
    let Some((mut h, _temp, _hooks)) = open_0329_project("r11c3-slot-grid", 1280, 900) else {
        return;
    };
    h.send(Msg::Menu(MenuMsg::NewScreen));
    settle(&mut h);
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Name(
        "Slot Grid".to_owned(),
    ))));
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Kind(4))));
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Accept)));
    settle(&mut h);
    let doc = DocKey::GuiScreen("slot-grid".to_owned());
    let (origin_x, origin_y) = {
        let state = screen_doc(&h, &doc);
        (state.surface_origin_x, state.surface_origin_y)
    };
    h.send(Msg::Gui(GuiMsg::PaletteGroup(2)));
    settle(&mut h);
    let row = {
        let state = screen_doc(&h, &doc);
        state
            .palette
            .visible
            .iter()
            .position(|index| state.palette.all_items[*index].key == "builtin.item-grid")
            .expect("slot grid part")
    };
    h.send(Msg::Gui(GuiMsg::PaletteActivate(Some(row))));
    settle(&mut h);
    h.send(Msg::Gui(GuiMsg::Design {
        doc: doc.clone(),
        event: bevel::DesignEvent::Create(bevel::DesignCreate {
            rect: bevel::Rect::new(20 + origin_x, 20 + origin_y, 156, 104),
            clicked: true,
        }),
    }));
    settle(&mut h);
    let project = h.app().open.as_ref().unwrap().project.clone();
    let data = project.gui_data();
    let screen = &data.screens["slot-grid"];
    let grid = screen
        .elements
        .iter()
        .find(|element| element.kind == eostudio_core::gui::ElementKind::List)
        .expect("slot grid list");
    assert_eq!(grid.sprite.as_deref(), Some("iface.slot-highlight-1"));
    assert!(grid.tile, "the cell picture repeats in every cell");
    let grid_elements: Vec<_> = screen
        .elements
        .iter()
        .filter(|element| {
            element.id.starts_with("slot-grid") || element.id.starts_with("slot-icon")
        })
        .collect();
    assert_eq!(
        grid_elements.len(),
        2,
        "only the grid and its slot picture: {grid_elements:?}"
    );
    let parts: Vec<&str> = screen_doc(&h, &doc)
        .parts_rows
        .iter()
        .filter_map(|row| match row {
            crate::gui_doc::GuiPartRow::Part { name, .. } => Some(name.as_str()),
            crate::gui_doc::GuiPartRow::Heading(_) => None,
        })
        .collect();
    assert!(parts.len() <= 3, "at most three part rows: {parts:?}");
    assert!(
        parts.iter().all(|name| !name.contains("All Parts")),
        "no part name contains All Parts: {parts:?}"
    );
    let grid_id = grid.id.clone();
    let preview = gui::Preview {
        name: "Sample".to_owned(),
        main: false,
        hover: None,
        hovers: Vec::new(),
        pressed: None,
        focused: None,
        open: vec!["slot-grid".to_owned()],
        values: BTreeMap::new(),
    };
    let count_cells = |data: &eostudio_core::gui::GuiData,
                       columns: i32,
                       rows: i32,
                       cell: [i32; 2]| {
        let state = crate::gui_doc::render::preview_state(
            data,
            &project,
            &preview,
            "slot-grid",
            false,
            false,
        );
        let items = gui::evaluate_screen(data, "slot-grid", &state);
        let cells: Vec<_> = items
            .iter()
            .filter(|item| item.element == grid_id && item.list_entry.is_none())
            .filter_map(|item| match &item.kind {
                gui::DrawKind::Sprite(sprite) if sprite.sprite_key == "iface.slot-highlight-1" => {
                    Some((sprite.x, sprite.y, sprite.width, sprite.height))
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            cells.len(),
            (columns * rows) as usize,
            "cell pictures follow the grid: {cells:?}"
        );
        for row in 0..rows {
            for col in 0..columns {
                let x = 20 + col * cell[0] + (cell[0] - 23) / 2;
                let y = 20 + row * cell[1] + (cell[1] - 23) / 2;
                assert!(
                    cells.contains(&(x, y, 23, 23)),
                    "cell {col},{row} at {x},{y}: {cells:?}"
                );
            }
        }
    };
    count_cells(&data, 6, 4, [26, 26]);
    select_part(&mut h, &doc, &grid_id);
    for (id, value) in [(121u32, 3), (122, 4), (123, 30), (124, 30)] {
        h.send(Msg::Gui(GuiMsg::PropertyChange {
            doc: doc.clone(),
            id: PropertyId::new(id),
            value: PropValue::Integer(value),
        }));
    }
    settle(&mut h);
    let project = h.app().open.as_ref().unwrap().project.clone();
    count_cells(&project.gui_data(), 4, 3, [30, 30]);
}

#[test]
fn r11c3_palette_list_shows_real_item_pictures_in_the_design_view() {
    use crate::msg::ScreenDialogMsg;
    let Some((mut h, _temp, _hooks)) = open_0329_project("r11c3-list-pictures", 1280, 900) else {
        return;
    };
    h.send(Msg::Menu(MenuMsg::NewScreen));
    settle(&mut h);
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Name(
        "List Pictures".to_owned(),
    ))));
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Kind(4))));
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Accept)));
    settle(&mut h);
    let doc = DocKey::GuiScreen("list-pictures".to_owned());
    let (origin_x, origin_y) = {
        let state = screen_doc(&h, &doc);
        (state.surface_origin_x, state.surface_origin_y)
    };
    h.send(Msg::Gui(GuiMsg::PaletteGroup(2)));
    settle(&mut h);
    let row = {
        let state = screen_doc(&h, &doc);
        state
            .palette
            .visible
            .iter()
            .position(|index| state.palette.all_items[*index].key == "builtin.list")
            .expect("list part")
    };
    h.send(Msg::Gui(GuiMsg::PaletteActivate(Some(row))));
    settle(&mut h);
    h.send(Msg::Gui(GuiMsg::Design {
        doc: doc.clone(),
        event: bevel::DesignEvent::Create(bevel::DesignCreate {
            rect: bevel::Rect::new(20 + origin_x, 20 + origin_y, 254, 152),
            clicked: true,
        }),
    }));
    settle(&mut h);
    let picture_id = {
        let project = h.app().open.as_ref().unwrap().project.clone();
        let data = project.gui_data();
        let screen = &data.screens["list-pictures"];
        let picture = screen
            .elements
            .iter()
            .find(|element| element.name == "Item Picture")
            .expect("item picture child");
        assert!(
            picture.when.is_empty(),
            "item pictures draw for the generated sample rows too"
        );
        let preview = gui::Preview {
            name: "Sample".to_owned(),
            main: false,
            hover: None,
            hovers: Vec::new(),
            pressed: None,
            focused: None,
            open: vec!["list-pictures".to_owned()],
            values: BTreeMap::new(),
        };
        let state = crate::gui_doc::render::preview_state(
            &data,
            &project,
            &preview,
            "list-pictures",
            false,
            false,
        );
        let items = gui::evaluate_screen(&data, "list-pictures", &state);
        let drawn = items.iter().filter(|item| {
            item.element == picture.id
                && matches!(item.kind, eostudio_core::gui::DrawKind::Graphic(_))
        });
        assert!(
            drawn.count() >= 4,
            "the list rows draw their item pictures: {items:?}"
        );
        let visible =
            crate::gui_doc::render::preview_visible_ids(&data, &project, "list-pictures", &preview);
        assert!(visible.contains(&picture.id));
        picture.id.clone()
    };
    let parts = screen_doc(&h, &doc).parts_rows.clone();
    let picture_row = parts
        .iter()
        .find_map(|row| match row {
            crate::gui_doc::GuiPartRow::Part {
                element,
                visible,
                name,
                ..
            } if element == &picture_id => Some((name.clone(), *visible)),
            _ => None,
        })
        .expect("Item Picture part row");
    assert_eq!(picture_row.0, "Item Picture");
    assert!(picture_row.1, "Item Picture is active in Parts, not gray");
}

#[test]
fn r11c3_slot_grid_sample_items_are_placed_by_size_without_overlap() {
    use crate::msg::ScreenDialogMsg;
    let Some((mut h, _temp, _hooks)) = open_0329_project("r11c3-slot-sample", 1280, 900) else {
        return;
    };
    h.send(Msg::Menu(MenuMsg::NewScreen));
    settle(&mut h);
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Name(
        "Slot Sample".to_owned(),
    ))));
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Kind(4))));
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Accept)));
    settle(&mut h);
    let doc = DocKey::GuiScreen("slot-sample".to_owned());
    let (origin_x, origin_y) = {
        let state = screen_doc(&h, &doc);
        (state.surface_origin_x, state.surface_origin_y)
    };
    h.send(Msg::Gui(GuiMsg::PaletteGroup(2)));
    settle(&mut h);
    let row = {
        let state = screen_doc(&h, &doc);
        state
            .palette
            .visible
            .iter()
            .position(|index| state.palette.all_items[*index].key == "builtin.item-grid")
            .expect("slot grid part")
    };
    h.send(Msg::Gui(GuiMsg::PaletteActivate(Some(row))));
    settle(&mut h);
    h.send(Msg::Gui(GuiMsg::Design {
        doc: doc.clone(),
        event: bevel::DesignEvent::Create(bevel::DesignCreate {
            rect: bevel::Rect::new(20 + origin_x, 20 + origin_y, 156, 104),
            clicked: true,
        }),
    }));
    settle(&mut h);
    let project = h.app().open.as_ref().unwrap().project.clone();
    let data = project.gui_data();
    let preview = gui::Preview {
        name: "Sample".to_owned(),
        main: false,
        hover: None,
        hovers: Vec::new(),
        pressed: None,
        focused: None,
        open: vec!["slot-sample".to_owned()],
        values: BTreeMap::new(),
    };
    let state = crate::gui_doc::render::preview_state(
        &data,
        &project,
        &preview,
        "slot-sample",
        false,
        false,
    );
    let Some(gui::GuiValue::List(entries)) = state.values.get("inventory.items") else {
        panic!("inventory sample");
    };
    assert!(!entries.is_empty(), "the grid has sample items");
    let mut placed: Vec<(i32, i32, i32, i32)> = Vec::new();
    for entry in entries {
        let gui::GuiValue::Map(map) = entry else {
            continue;
        };
        let value = |key: &str| map.get(key).and_then(gui::GuiValue::as_number).unwrap_or(0) as i32;
        let rect = (
            value("item.column"),
            value("item.row"),
            value("item.columns").max(1),
            value("item.rows").max(1),
        );
        assert!(
            rect.0 >= 0 && rect.1 >= 0 && rect.0 + rect.2 <= 6 && rect.1 + rect.3 <= 4,
            "item lies inside the 6x4 grid: {rect:?}"
        );
        for other in &placed {
            let overlaps = rect.0 < other.0 + other.2
                && other.0 < rect.0 + rect.2
                && rect.1 < other.1 + other.3
                && other.1 < rect.1 + rect.3;
            assert!(!overlaps, "items {rect:?} and {other:?} overlap");
        }
        placed.push(rect);
    }
    assert!(
        placed.iter().any(|rect| rect.3 > 1),
        "tall items keep their multi-cell size: {placed:?}"
    );
}

#[test]
fn r11c2_palette_uses_a_named_group_drop_down_and_real_pictures() {
    let Some((mut h, _temp, _hooks)) = open_0329_project("r11c2-palette-ui", 1024, 768) else {
        return;
    };
    let doc = open_shop(&mut h);
    let (combo, group_box) = {
        let state = screen_doc(&h, &doc);
        (state.palette.group_combo, state.palette.group_box)
    };
    assert_eq!(h.ui()[combo].text(), "Buttons");
    let palette_rect = h.widget_rect(group_box).expect("palette group rectangle");
    assert!(
        palette_rect.height <= 130,
        "the palette only takes the room its buttons need, not {} px",
        palette_rect.height
    );
    h.send(Msg::Gui(GuiMsg::PaletteGroup(2)));
    settle(&mut h);
    assert_eq!(h.ui()[combo].text(), "Lists and Slots");
    h.send(Msg::Gui(GuiMsg::PaletteGroup(7)));
    settle(&mut h);
    assert_eq!(h.ui()[combo].text(), "Screen Parts");
    h.send(Msg::Gui(GuiMsg::PaletteGroup(0)));
    settle(&mut h);
    let state = screen_doc(&h, &doc);
    let button = state
        .palette
        .thumbnails
        .get("builtin.button")
        .expect("real button picture");
    assert_eq!((button.width(), button.height()), (18, 18));
    assert!(
        button
            .rgba()
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[3] > 0),
        "the button picture is drawn from its real sprite"
    );
    assert!(state.palette.thumbnails.contains_key("builtin.wide-button"));
}

#[test]
fn r11c2_every_palette_part_fits_its_box_and_list_rows_do_not_overlap() {
    use crate::msg::ScreenDialogMsg;
    let Some((mut h, _temp, _hooks)) = open_0329_project("r11c2-palette-boxes", 1280, 900) else {
        return;
    };
    h.send(Msg::Menu(MenuMsg::NewScreen));
    settle(&mut h);
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Name(
        "Parts Check".to_owned(),
    ))));
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Kind(4))));
    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Accept)));
    settle(&mut h);
    let doc = DocKey::GuiScreen("parts-check".to_owned());
    let (origin_x, origin_y) = {
        let state = screen_doc(&h, &doc);
        (state.surface_origin_x, state.surface_origin_y)
    };
    let all_items = {
        let project = h.app().open.as_ref().unwrap().project.clone();
        let data = project.gui_data();
        let builtin = crate::gui_doc::builtin_for(&project);
        crate::gui_doc::palette::build_all(&data, builtin)
    };
    let origin = 20;
    let bounds = |item: &eostudio_core::gui::DrawItem| -> Option<[i32; 4]> {
        use eostudio_core::gui::DrawKind;
        Some(match &item.kind {
            DrawKind::Sprite(sprite) => [sprite.x, sprite.y, sprite.width, sprite.height],
            DrawKind::Fill(fill) => fill.rect,
            DrawKind::Text(text) => [text.x, text.y, text.width, text.height.min(14)],
            DrawKind::Graphic(graphic) => graphic.rect,
            DrawKind::Figure(figure) => figure.rect,
            DrawKind::Special(special) => special.rect,
        })
    };
    for item in &all_items {
        h.send(Msg::Gui(GuiMsg::PaletteGroup(item.group)));
        settle(&mut h);
        let row = {
            let state = screen_doc(&h, &doc);
            state
                .palette
                .visible
                .iter()
                .position(|index| state.palette.all_items[*index].key == item.key)
                .unwrap_or_else(|| panic!("palette row {}", item.key))
        };
        h.send(Msg::Gui(GuiMsg::PaletteActivate(Some(row))));
        settle(&mut h);
        let before = {
            let project = h.app().open.as_ref().unwrap().project.clone();
            project.gui_data().screens["parts-check"].elements.len()
        };
        h.send(Msg::Gui(GuiMsg::Design {
            doc: doc.clone(),
            event: bevel::DesignEvent::Create(bevel::DesignCreate {
                rect: bevel::Rect::new(
                    origin + origin_x,
                    origin + origin_y,
                    item.width,
                    item.height,
                ),
                clicked: true,
            }),
        }));
        settle(&mut h);
        let project = h.app().open.as_ref().unwrap().project.clone();
        let data = project.gui_data();
        let screen = &data.screens["parts-check"];
        let new_ids: BTreeSet<String> = screen.elements[before..]
            .iter()
            .map(|element| element.id.clone())
            .collect();
        assert_eq!(
            new_ids.len(),
            item.elements.len(),
            "{} placed all its elements",
            item.key
        );
        let preview = gui::Preview {
            name: "Sample".to_owned(),
            main: false,
            hover: None,
            hovers: Vec::new(),
            pressed: None,
            focused: None,
            open: vec!["parts-check".to_owned()],
            values: BTreeMap::new(),
        };
        let state = crate::gui_doc::render::preview_state(
            &data,
            &project,
            &preview,
            "parts-check",
            false,
            false,
        );
        let drawn = gui::evaluate_screen(&data, "parts-check", &state);
        let mut list_pieces: Vec<(usize, String, [i32; 4])> = Vec::new();
        for piece in &drawn {
            if !new_ids.contains(&piece.element) {
                continue;
            }
            let Some(rect) = bounds(piece) else {
                continue;
            };
            let inside = rect[0] >= origin
                && rect[1] >= origin
                && rect[0] + rect[2] <= origin + item.width
                && rect[1] + rect[3] <= origin + item.height;
            assert!(
                inside,
                "{} piece {} {:?} lies outside its box [0,0,{},{}]",
                item.key, piece.element, rect, item.width, item.height
            );
            if let Some(entry) = piece.list_entry {
                list_pieces.push((entry, piece.element.clone(), rect));
            }
        }
        for (i, (entry_a, element_a, a)) in list_pieces.iter().enumerate() {
            for (entry_b, element_b, b) in list_pieces.iter().skip(i + 1) {
                if entry_a == entry_b {
                    continue;
                }
                let overlap = a[0] < b[0] + b[2]
                    && b[0] < a[0] + a[2]
                    && a[1] < b[1] + b[3]
                    && b[1] < a[1] + a[3];
                assert!(
                    !overlap,
                    "{} list rows {entry_a} and {entry_b} overlap: {element_a} {a:?} vs {element_b} {b:?}",
                    item.key
                );
            }
        }
    }
}

#[test]
#[ignore = "perf: run with cargo xtask perf"]
fn perf_gui_drop_part_and_property_typing_release_timing() {
    let Some((mut h, _temp, _hooks)) = open_0329_project("r11-gui-perf", 1280, 900) else {
        return;
    };
    let doc = open_shop(&mut h);
    h.send(Msg::Gui(GuiMsg::PaletteGroup(0)));
    settle(&mut h);
    let row = {
        let state = screen_doc(&h, &doc);
        state
            .palette
            .visible
            .iter()
            .position(|index| state.palette.all_items[*index].key == "builtin.button")
            .expect("button part")
    };
    h.send(Msg::Gui(GuiMsg::PaletteActivate(Some(row))));
    settle(&mut h);
    let start = std::time::Instant::now();
    h.send(Msg::Gui(GuiMsg::Design {
        doc: doc.clone(),
        event: bevel::DesignEvent::Create(bevel::DesignCreate {
            rect: bevel::Rect::new(30, 40, 90, 28),
            clicked: true,
        }),
    }));
    // The drop is synchronous; one rendered frame covers the user-visible
    // update without the 10 ms background-message wait other tests need.
    let _ = h.render();
    let drop_ms = start.elapsed().as_secs_f64() * 1000.0;
    perf_budget("drop a palette part", drop_ms, 50.0, true);

    // Type into an inline Properties text row (the part Name), one character at a time.
    h.send(Msg::Gui(GuiMsg::SideTab {
        doc: doc.clone(),
        tab: 1,
    }));
    settle(&mut h);
    select_part(&mut h, &doc, "title");
    let props = screen_doc(&h, &doc).props;
    h.ui()[props].select(PropertyId::new(20));
    h.focus_widget(props);
    assert!(h.has_focus(props), "properties grid takes focus");
    h.press_key(bevel::Key::Enter, Modifiers::NONE);
    let mut total = 0.0f64;
    let chars = 12;
    for character in "abcdefghijkl".chars() {
        let start = std::time::Instant::now();
        h.type_text(&character.to_string());
        total += start.elapsed().as_secs_f64() * 1000.0;
    }
    h.press_key(bevel::Key::Enter, Modifiers::NONE);
    assert_eq!(
        element(&shop_screen(&h), "title").name,
        "abcdefghijkl",
        "typed property value commits"
    );
    perf_budget("typing in Properties", total / chars as f64, 16.0, true);
}

#[test]
#[ignore = "GUI editor r11 review screenshots (run with --ignored)"]
fn r11_create_review_screenshots() {
    use crate::msg::{ChooserMsg, ScreenDialogMsg};
    let temp = TempDir::new("r11-create-shots");
    let project_dir = temp.path.join("project");
    if !import_0329_project(&project_dir) {
        return;
    }
    // Build the showcase and Any Size Window screens once through the real UI messages, then
    // open copies of the saved project in each theme and size.
    {
        let config = temp.path.join("setup-config");
        fs::create_dir_all(&config).expect("setup config");
        let hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
        let mut h = Harness::<App>::new(1280, 900).expect("a GPU adapter");
        let deadline = Instant::now() + Duration::from_secs(60);
        while h.app().open.is_none() {
            assert!(Instant::now() < deadline, "project load timed out");
            let _ = h.wait_for_message(Duration::from_millis(100));
        }
        let form = h.app().form;
        h.ui().set_form_size(form, 1280, 900);
        settle(&mut h);

        // Cut an Any Size Window frame from the clean crafter window picture
        // (no scroll track or watermark) so new windows can use it.
        let shop_doc = DocKey::GuiScreen("shop".to_owned());
        h.send(Msg::Document(DocumentMsg::Open(shop_doc.clone())));
        settle(&mut h);
        select_part(&mut h, &shop_doc, "background");
        h.send(Msg::Gui(GuiMsg::PropertyActivate {
            doc: shop_doc.clone(),
            id: PropertyId::new(40),
        }));
        settle(&mut h);
        let sheet_index = {
            let resources: Vec<u32> = h
                .app()
                .open
                .as_ref()
                .unwrap()
                .project
                .graphics
                .files
                .get("gfx002")
                .map(|gfx| gfx.bitmaps.keys().copied().collect())
                .unwrap_or_default();
            resources
                .iter()
                .position(|resource| *resource == 174)
                .expect("crafter background graphic")
        };
        h.send(Msg::Gui(GuiMsg::PickerSheetImage(Some(sheet_index))));
        h.send(Msg::Gui(GuiMsg::PickerRect(bevel::Rect::new(
            0, 0, 290, 260,
        ))));
        h.send(Msg::Gui(GuiMsg::PickerResizeAny(true)));
        for (index, value) in [11, 32, 11, 10].into_iter().enumerate() {
            h.send(Msg::Gui(GuiMsg::PickerSlice { index, value }));
        }
        h.send(Msg::Gui(GuiMsg::PickerName("Any Size Window".to_owned())));
        settle(&mut h);
        h.send(Msg::Gui(GuiMsg::PickerAccept {
            mode: GuiPickerMode::Cut,
        }));
        settle(&mut h);
        let setup_data = h.app().open.as_ref().unwrap().project.gui_data();
        let any_size = setup_data
            .sprites
            .values()
            .find(|sprite| sprite.name == "Any Size Window")
            .expect("any size sprite");
        assert_eq!(any_size.slices, Some([11, 32, 11, 10]));
        let any_size_sprite = any_size.key.clone();
        drop(setup_data);

        let open_any_size_window = |h: &mut Harness<App>,
                                    name: &str,
                                    key: &str,
                                    left: i32,
                                    top: i32,
                                    width: i32,
                                    height: i32| {
            h.send(Msg::Menu(MenuMsg::NewScreen));
            settle(h);
            h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Name(
                name.to_owned(),
            ))));
            h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Kind(0))));
            h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Start(0))));
            h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Accept)));
            settle(h);
            let frame_doc = DocKey::GuiScreen(key.to_owned());
            h.send(Msg::Gui(GuiMsg::SelectPart {
                doc: frame_doc.clone(),
                part: None,
            }));
            settle(h);
            for (id, value) in [(3u32, left), (4, top), (5, width), (6, height)] {
                h.send(Msg::Gui(GuiMsg::PropertyChange {
                    doc: frame_doc.clone(),
                    id: PropertyId::new(id),
                    value: PropValue::Integer(value),
                }));
            }
            settle(h);
            h.send(Msg::Gui(GuiMsg::PaletteGroup(4)));
            settle(h);
            let row = {
                let state = screen_doc(h, &frame_doc);
                state
                    .palette
                    .visible
                    .iter()
                    .position(|item_index| {
                        state.palette.all_items[*item_index].key == "builtin.image"
                    })
                    .expect("image part")
            };
            h.send(Msg::Gui(GuiMsg::PaletteActivate(Some(row))));
            settle(h);
            h.send(Msg::Gui(GuiMsg::Design {
                doc: frame_doc.clone(),
                event: bevel::DesignEvent::Create(bevel::DesignCreate {
                    rect: bevel::Rect::new(left, top, 32, 31),
                    clicked: true,
                }),
            }));
            settle(h);
            let image_id = screen_doc(h, &frame_doc)
                .primary
                .clone()
                .expect("image part added");
            for (id, value) in [(21u32, 0), (22, 0), (23, width), (24, height)] {
                h.send(Msg::Gui(GuiMsg::PropertyChange {
                    doc: frame_doc.clone(),
                    id: PropertyId::new(id),
                    value: PropValue::Integer(value),
                }));
            }
            settle(h);
            h.send(Msg::Gui(GuiMsg::PropertyActivate {
                doc: frame_doc.clone(),
                id: PropertyId::new(40),
            }));
            settle(h);
            h.send(Msg::Gui(GuiMsg::PickerFilter("Any Size Window".to_owned())));
            settle(h);
            h.send(Msg::Gui(GuiMsg::PickerSelect(Some(0))));
            settle(h);
            h.send(Msg::Gui(GuiMsg::PickerAccept {
                mode: GuiPickerMode::Sprites,
            }));
            settle(h);
            let data = h.app().open.as_ref().unwrap().project.gui_data();
            let chosen = data.screens[key]
                .elements
                .iter()
                .find(|element| element.id == image_id)
                .unwrap();
            assert_eq!(chosen.sprite.as_deref(), Some(any_size_sprite.as_str()));
        };

        // Showcase window: a clean Any Size Window frame with finished parts,
        // aligned to margins and never overlapping.
        open_any_size_window(
            &mut h,
            "Showcase Window",
            "showcase-window",
            40,
            60,
            560,
            240,
        );
        let doc = DocKey::GuiScreen("showcase-window".to_owned());
        let (origin_x, origin_y) = {
            let state = screen_doc(&h, &doc);
            (state.surface_origin_x, state.surface_origin_y)
        };
        let place = |h: &mut Harness<App>, group: usize, key: &str, x: i32, y: i32| -> String {
            h.send(Msg::Gui(GuiMsg::PaletteGroup(group)));
            settle(h);
            let row = {
                let state = screen_doc(h, &doc);
                state
                    .palette
                    .visible
                    .iter()
                    .position(|item_index| state.palette.all_items[*item_index].key == key)
                    .unwrap_or_else(|| panic!("palette item {key}"))
            };
            h.send(Msg::Gui(GuiMsg::PaletteActivate(Some(row))));
            settle(h);
            let item = {
                let state = screen_doc(h, &doc);
                state.palette.current_item().expect("selected part").clone()
            };
            h.send(Msg::Gui(GuiMsg::Design {
                doc: doc.clone(),
                event: bevel::DesignEvent::Create(bevel::DesignCreate {
                    rect: bevel::Rect::new(x + origin_x, y + origin_y, item.width, item.height),
                    clicked: true,
                }),
            }));
            settle(h);
            screen_doc(h, &doc)
                .primary
                .clone()
                .expect("new part selected")
        };
        let title = place(&mut h, 1, "builtin.title", 16, 10);
        let _list = place(&mut h, 2, "builtin.list", 16, 36);
        let text_box = place(&mut h, 1, "builtin.text-box", 286, 36);
        let _grid = place(&mut h, 2, "builtin.item-grid", 286, 62);
        let bar = place(&mut h, 3, "builtin.bar", 286, 176);
        let ok = place(&mut h, 0, "builtin.button", 356, 196);
        let cancel = place(&mut h, 0, "builtin.cancel-button", 454, 196);
        let change = |h: &mut Harness<App>, part: &str, id: u32, value: PropValue| {
            h.send(Msg::Gui(GuiMsg::SelectPart {
                doc: doc.clone(),
                part: Some(part.to_owned()),
            }));
            settle(h);
            h.send(Msg::Gui(GuiMsg::PropertyChange {
                doc: doc.clone(),
                id: PropertyId::new(id),
                value,
            }));
            settle(h);
        };
        change(&mut h, &text_box, 23, PropValue::Integer(156));
        change(
            &mut h,
            &title,
            60,
            PropValue::Text("Parts Showcase".to_owned()),
        );
        change(&mut h, &ok, 61, PropValue::Text("OK".to_owned()));
        change(&mut h, &cancel, 61, PropValue::Text("Cancel".to_owned()));
        {
            let data = h.app().open.as_ref().unwrap().project.gui_data();
            let screen = &data.screens["showcase-window"];
            let caption = |id: &str| {
                screen
                    .elements
                    .iter()
                    .find(|element| element.id == id)
                    .and_then(|element| element.caption.clone())
            };
            assert_eq!(caption(&ok).as_deref(), Some("OK"), "ok caption");
            assert_eq!(
                caption(&cancel).as_deref(),
                Some("Cancel"),
                "cancel caption"
            );
        }
        select_part(&mut h, &doc, &ok);
        h.send(Msg::Gui(GuiMsg::OpenActionChooser {
            doc: doc.clone(),
            field: 0,
        }));
        settle(&mut h);
        h.send(Msg::Gui(GuiMsg::Chooser(ChooserMsg::NewName(
            "Showcase Action".to_owned(),
        ))));
        h.send(Msg::Gui(GuiMsg::Chooser(ChooserMsg::NewDescription(
            "A sample project action".to_owned(),
        ))));
        h.send(Msg::Gui(GuiMsg::Chooser(ChooserMsg::Create)));
        settle(&mut h);
        h.send(Msg::Gui(GuiMsg::Chooser(ChooserMsg::Use)));
        settle(&mut h);
        select_part(&mut h, &doc, &bar);
        h.send(Msg::Gui(GuiMsg::OpenValueChooser {
            doc: doc.clone(),
            field: 0,
        }));
        settle(&mut h);
        h.send(Msg::Gui(GuiMsg::Chooser(ChooserMsg::NewName(
            "Showcase Value".to_owned(),
        ))));
        h.send(Msg::Gui(GuiMsg::Chooser(ChooserMsg::NewKind(1))));
        h.send(Msg::Gui(GuiMsg::Chooser(ChooserMsg::NewSample(
            "80".to_owned(),
        ))));
        h.send(Msg::Gui(GuiMsg::Chooser(ChooserMsg::Create)));
        settle(&mut h);
        h.send(Msg::Gui(GuiMsg::Chooser(ChooserMsg::Use)));
        settle(&mut h);

        for (name, key, left, top, width, height) in [
            ("Any Size 200", "any-size-200", 220, 180, 200, 120),
            ("Any Size 340", "any-size-340", 150, 130, 340, 220),
            ("Any Size 560", "any-size-560", 40, 60, 560, 360),
        ] {
            open_any_size_window(&mut h, name, key, left, top, width, height);
        }
        save_and_wait(&mut h);
        {
            let saved = reloaded_gui(&project_dir);
            let screen = &saved.screens["showcase-window"];
            let captions: Vec<_> = screen
                .elements
                .iter()
                .filter_map(|element| element.caption.clone())
                .collect();
            assert_eq!(
                captions,
                vec!["OK".to_owned(), "Cancel".to_owned()],
                "saved button captions"
            );
        }
        drop(h);
        drop(hooks);
    }

    let subjects = [
        "showcase-window",
        "any-size-200",
        "any-size-340",
        "any-size-560",
        "palette",
        "new-screen-dialog",
        "value-chooser",
        "action-chooser",
    ];
    let looks: &[(&str, &str, u32, u32)] = &[
        ("Classic", "Windows Standard", 1024, 768),
        ("Classic", "Windows Standard", 1920, 1080),
        ("Luna Dark", "Luna Dark", 1024, 768),
        ("Luna Dark", "Luna Dark", 1920, 1080),
    ];
    let mut index = 0usize;
    for subject in subjects {
        for (theme_scheme, scheme, width, height) in looks {
            index += 1;
            let theme = if *theme_scheme == "Luna Dark" {
                "XP"
            } else {
                "Classic"
            };
            let config = temp.path.join(format!(
                "config-{index}-{width}-{}",
                scheme.replace(' ', "")
            ));
            fs::create_dir_all(&config).expect("config dir");
            let hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
            Settings {
                theme: theme.to_owned(),
                color_scheme: (*scheme).to_owned(),
                reopen_last_project: false,
                ..Settings::default()
            }
            .save()
            .expect("save settings");
            let mut h = Harness::<App>::new(*width, *height).expect("a GPU adapter");
            let deadline = Instant::now() + Duration::from_secs(60);
            while h.app().open.is_none() {
                assert!(Instant::now() < deadline, "project load timed out");
                let _ = h.wait_for_message(Duration::from_millis(100));
            }
            let form = h.app().form;
            h.ui().set_form_size(form, *width as i32, *height as i32);
            match subject {
                "showcase-window" => {
                    let doc = DocKey::GuiScreen("showcase-window".to_owned());
                    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
                    settle(&mut h);
                    let ok_id = h
                        .app()
                        .open
                        .as_ref()
                        .unwrap()
                        .project
                        .gui_data()
                        .screens["showcase-window"]
                        .elements
                        .iter()
                        .find(|element| element.caption.as_deref() == Some("OK"))
                        .expect("OK button")
                        .id
                        .clone();
                    select_part(&mut h, &doc, &ok_id);
                    h.send(Msg::Gui(GuiMsg::PaletteGroup(2)));
                    settle(&mut h);
                }
                "any-size-200" => {
                    h.send(Msg::Document(DocumentMsg::Open(DocKey::GuiScreen(
                        "any-size-200".to_owned(),
                    ))));
                    settle(&mut h);
                }
                "any-size-340" => {
                    h.send(Msg::Document(DocumentMsg::Open(DocKey::GuiScreen(
                        "any-size-340".to_owned(),
                    ))));
                    settle(&mut h);
                }
                "any-size-560" => {
                    h.send(Msg::Document(DocumentMsg::Open(DocKey::GuiScreen(
                        "any-size-560".to_owned(),
                    ))));
                    settle(&mut h);
                }
                "palette" => {
                    h.send(Msg::Document(DocumentMsg::Open(DocKey::GuiScreen(
                        "shop".to_owned(),
                    ))));
                    settle(&mut h);
                    h.send(Msg::Gui(GuiMsg::PaletteGroup(2)));
                    settle(&mut h);
                }
                "new-screen-dialog" => {
                    h.send(Msg::Document(DocumentMsg::Open(DocKey::GuiScreen(
                        "shop".to_owned(),
                    ))));
                    settle(&mut h);
                    h.send(Msg::Menu(MenuMsg::NewScreen));
                    settle(&mut h);
                    h.send(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Start(1))));
                    settle(&mut h);
                }
                "value-chooser" => {
                    let doc = DocKey::GuiScreen("shop".to_owned());
                    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
                    settle(&mut h);
                    select_part(&mut h, &doc, "items");
                    h.send(Msg::Gui(GuiMsg::PropertyActivate {
                        doc: doc.clone(),
                        id: PropertyId::new(260),
                    }));
                    settle(&mut h);
                }
                "action-chooser" => {
                    let doc = DocKey::GuiScreen("shop".to_owned());
                    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
                    settle(&mut h);
                    select_part(&mut h, &doc, "close-menu");
                    h.send(Msg::Gui(GuiMsg::PropertyActivate {
                        doc: doc.clone(),
                        id: PropertyId::new(257),
                    }));
                    settle(&mut h);
                }
                _ => {}
            }
            save_app_screenshot(
                &mut h,
                &format!("r11-create-{subject}-{width}-{theme_scheme}.png"),
            );
            drop(h);
            drop(hooks);
        }
    }
}
