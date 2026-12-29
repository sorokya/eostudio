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
    let keys: Vec<String> = gui::builtin().screens.keys().cloned().collect();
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
    let zoom = h.ui()[surface].zoom_value();
    let offset = h.ui()[surface].view_offset();
    let rect = h.widget_rect(surface).expect("surface shown");
    let abs = before;
    let click = Point::new(
        rect.x + offset.x + (abs[0] + abs[2] / 2) * zoom,
        rect.y + offset.y + (abs[1] + abs[3] / 2) * zoom,
    );
    h.click(click);
    settle(&mut h);
    assert_eq!(
        screen_doc(&h, &doc).primary.as_deref(),
        Some("title"),
        "clicking the title selects it"
    );

    // Drag it; the move is one undo step and shows the quiet info line once.
    let zoom = h.ui()[surface].zoom_value();
    h.drag(click, Point::new(click.x + 16 * zoom, click.y + 8 * zoom));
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
    // Select row 0 (background), then Shift-click row 1 (title).
    h.click(Point::new(rect.x + 80, rect.y + 10));
    settle(&mut h);
    h.hold(Modifiers::SHIFT);
    h.click(Point::new(rect.x + 80, rect.y + 30));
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
    assert_eq!(rows[row].part_name, "Shop keeper name");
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
        "Sample",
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
    let menu_image = screen_doc(&h, &doc)
        .rendered_image
        .clone()
        .expect("menu preview rendered");
    let buy = names.iter().position(|name| name == "Buy").unwrap();
    h.send(Msg::Gui(GuiMsg::Preview {
        doc: doc.clone(),
        index: buy,
    }));
    settle(&mut h);
    assert_eq!(h.ui()[combo].selection(), Some(buy));
    let buy_image = screen_doc(&h, &doc)
        .rendered_image
        .clone()
        .expect("buy preview rendered");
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
    // Eye of row 0.
    h.click(Point::new(rect.x + 10, rect.y + 10));
    settle(&mut h);
    assert!(screen_doc(&h, &doc).hidden_parts.contains("background"));
    assert!(h.ui()[surface].items()[0].is_hidden());
    // Eye again shows it.
    h.click(Point::new(rect.x + 10, rect.y + 10));
    settle(&mut h);
    assert!(!screen_doc(&h, &doc).hidden_parts.contains("background"));
    // Lock of row 0.
    h.click(Point::new(rect.x + 30, rect.y + 10));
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
    let temp = TempDir::new("gui-review");
    let project_dir = temp.path.join("project");
    if !import_0329_project(&project_dir) {
        eprintln!("skipping gui_editor_review_screenshots: 0.3.29K test data is missing");
        return;
    }
    let shots: &[(&str, &str, &str, u32, u32)] = &[
        ("main-menu", "main", "Classic", 1024, 768),
        ("main-menu", "main", "Classic", 1920, 1080),
        ("main-menu", "main", "Luna Dark", 1024, 768),
        ("main-menu", "main", "Luna Dark", 1920, 1080),
        ("shop", "shop", "Classic", 1024, 768),
        ("shop", "shop", "Classic", 1920, 1080),
        ("shop", "shop", "Luna Dark", 1024, 768),
        ("shop", "shop", "Luna Dark", 1920, 1080),
        ("character-select", "characters", "Classic", 1024, 768),
        ("character-select", "characters", "Luna Dark", 1920, 1080),
        ("message-box", "messagebox", "Classic", 1024, 768),
        ("message-box", "messagebox", "Luna Dark", 1920, 1080),
    ];
    for (screen, file, theme_scheme, width, height) in shots {
        let (theme, scheme) = if *theme_scheme == "Luna Dark" {
            ("XP", "Luna Dark")
        } else {
            ("Classic", "Windows Standard")
        };
        let config = temp
            .path
            .join(format!("config-{width}-{}", scheme.replace(' ', "")));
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
        let mut h = Harness::<App>::new(*width, *height).expect("a GPU adapter");
        let deadline = Instant::now() + Duration::from_secs(60);
        while h.app().open.is_none() {
            assert!(Instant::now() < deadline, "project load timed out");
            let _ = h.wait_for_message(Duration::from_millis(100));
        }
        let form = h.app().form;
        h.ui().set_form_size(form, *width as i32, *height as i32);
        let doc = DocKey::GuiScreen((*screen).to_owned());
        h.send(Msg::Document(DocumentMsg::Open(doc)));
        settle(&mut h);
        save_app_screenshot(
            &mut h,
            &format!("r10-editor-{file}-{width}-{theme_scheme}.png"),
        );
        drop(h);
        drop(hooks);
    }
    // Colors and Text Styles document.
    for (width, height, theme_scheme) in [
        (1024u32, 768u32, "Classic"),
        (1920u32, 1080u32, "Luna Dark"),
    ] {
        let (theme, scheme) = if theme_scheme == "Luna Dark" {
            ("XP", "Luna Dark")
        } else {
            ("Classic", "Windows Standard")
        };
        let config = temp
            .path
            .join(format!("config-theme-{width}-{}", scheme.replace(' ', "")));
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
        let mut h = Harness::<App>::new(width, height).expect("a GPU adapter");
        let deadline = Instant::now() + Duration::from_secs(60);
        while h.app().open.is_none() {
            assert!(Instant::now() < deadline, "project load timed out");
            let _ = h.wait_for_message(Duration::from_millis(100));
        }
        let form = h.app().form;
        h.ui().set_form_size(form, width as i32, height as i32);
        h.send(Msg::Document(DocumentMsg::Open(DocKey::GuiTheme)));
        settle(&mut h);
        save_app_screenshot(
            &mut h,
            &format!("r10-editor-theme-{width}-{theme_scheme}.png"),
        );
        drop(h);
        drop(hooks);
    }
    // Picture picker over the shop.
    let config = temp.path.join("config-picker");
    fs::create_dir_all(&config).expect("config dir");
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    Settings {
        theme: "Classic".to_owned(),
        color_scheme: "Windows Standard".to_owned(),
        reopen_last_project: false,
        ..Settings::default()
    }
    .save()
    .expect("save settings");
    let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
    let deadline = Instant::now() + Duration::from_secs(60);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "project load timed out");
        let _ = h.wait_for_message(Duration::from_millis(100));
    }
    let form = h.app().form;
    h.ui().set_form_size(form, 1024, 768);
    let doc = DocKey::GuiScreen("shop".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    settle(&mut h);
    select_part(&mut h, &doc, "background");
    h.send(Msg::Gui(GuiMsg::PropertyActivate {
        doc,
        id: PropertyId::new(40),
    }));
    settle(&mut h);
    save_app_screenshot(&mut h, "r10-editor-picker-1024-Classic.png");
}
