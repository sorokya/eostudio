//! Dock layouts and per-project dock state (fb2-docks).

use super::harness::*;

use std::process::Command;

use bevel::{DockPanelState, DockSide};

use crate::map_edit::layers::LayerId;
use crate::map_edit::{MapEditMsg, tools::Tool};
use crate::msg::DockMsg;
use crate::shell::dock;

fn git_ok(dir: &Path, args: &[&str]) {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "Dock Test")
        .env("GIT_AUTHOR_EMAIL", "dock@example.test")
        .env("GIT_COMMITTER_NAME", "Dock Test")
        .env("GIT_COMMITTER_EMAIL", "dock@example.test")
        .output()
        .expect("run system git");
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn init_repo(root: &Path) {
    git_ok(root, &["init", "-b", "main"]);
    git_ok(root, &["add", "-A"]);
    git_ok(root, &["commit", "-m", "base project"]);
}

fn wait_project(h: &mut Harness<App>, path: &Path) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while !(h.app().open.as_ref().is_some_and(|open| open.path == path)
        && h.app().pending_load.is_none()
        && h.app().git.status_task.is_none())
    {
        assert!(
            Instant::now() < deadline,
            "project {} did not finish loading",
            path.display()
        );
        let _ = h.wait_for_message(Duration::from_millis(50));
        let _ = h.render();
    }
    let _ = h.render();
}

fn click_host_point(h: &mut Harness<App>, local: Point) {
    let host = h.app().dock;
    let rect = h.widget_rect(host).expect("dock host laid out");
    h.click(Point::new(rect.x + local.x, rect.y + local.y));
}

fn panel_layout_id(h: &mut Harness<App>, id: &str) -> bevel::DockPanelLayout {
    let host = h.app().dock;
    h.ui()[host]
        .layout()
        .panels
        .into_iter()
        .find(|panel| panel.id == id)
        .unwrap_or_else(|| panic!("{id} missing from dock layout"))
}

#[test]
fn dock_layout_persists_per_project_pin_sizes_tabs_and_map_docks() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping dock layout persistence test: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping dock layout persistence test: client test data is missing");
        return;
    };
    let temp = TempDir::new("fb2-docks-layout");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let project = import_test_project_with_client(&server, &client_dir, &project_dir);
    init_repo(&project_dir);
    let map_key = find_town_map(&project)
        .or_else(|| find_map_with_ground(&project))
        .expect("a town map");
    let _hooks = TestHooks::set(Some(config.clone()), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1280, 800).expect("a GPU adapter");
    wait_project(&mut h, &project_dir);

    let doc = m47_v1_open_map(&mut h, &map_key);
    w2_settle_thumbs(&mut h);
    let _ = h.render();
    let host = h.app().dock;
    let palette_id = crate::map_edit::palette::PALETTE_PANEL_ID;
    let entity_id = crate::map_edit::entity_list::ENTITY_LIST_PANEL_ID;
    let properties_id = crate::map_edit::properties::PROPERTIES_PANEL_ID;
    let map_panel_ids = [palette_id, entity_id, properties_id];

    // One right-hand tab group with the layer, Entity List and Map Properties tabs.
    let layout = h.ui()[host].layout();
    let group_of = |id: &str| {
        layout
            .panels
            .iter()
            .find(|panel| panel.id == id)
            .unwrap_or_else(|| panic!("{id} in layout"))
            .group
    };
    assert_eq!(group_of(palette_id), group_of(entity_id));
    assert_eq!(group_of(entity_id), group_of(properties_id));
    assert_eq!(h.ui()[host].panel_title(palette_id), Some("Ground"));
    assert_eq!(h.ui()[host].is_panel_active(palette_id), Some(true));
    save_app_screenshot(&mut h, "fb2-docks-right-tabs.png");

    // Selecting a layer from the layer list switches the right group back to the
    // layer tab and retitles it after the layer.
    let schema = project.map_schema().expect("maps schema").clone();
    let entity_key = schema
        .map
        .as_ref()
        .and_then(|map| map.entity_layers.first())
        .expect("an entity layer")
        .key
        .clone();
    let entity_label = schema
        .entity_layer(&entity_key)
        .expect("entity layer def")
        .label
        .clone();
    let entity_panel = h
        .app()
        .entity_list_dock
        .as_ref()
        .expect("entity dock")
        .panel;
    h.ui().activate_panel(entity_panel);
    let _ = h.render();
    assert_eq!(h.ui()[host].is_panel_active(entity_id), Some(true));
    h.send(Msg::Map(MapMsg::Edit {
        doc: doc.clone(),
        edit: MapEditMsg::SetActiveLayer(LayerId::Entity(entity_key)),
    }));
    let _ = h.render();
    assert_eq!(
        h.ui()[host].is_panel_active(palette_id),
        Some(true),
        "selecting a layer activates the layer palette/properties tab"
    );
    assert_eq!(
        h.ui()[host].panel_title(palette_id),
        Some(entity_label.as_str()),
        "the tab title follows the selected layer"
    );

    // Copy <layer> also activates the layer tab and retitles it.
    let entity_panel = h
        .app()
        .entity_list_dock
        .as_ref()
        .expect("entity dock")
        .panel;
    h.ui().activate_panel(entity_panel);
    let _ = h.render();
    h.send(Msg::Map(MapMsg::Edit {
        doc: doc.clone(),
        edit: MapEditMsg::CopyLayer {
            tile: (0, 0),
            layer: LayerId::Graphic("ground".to_owned()),
        },
    }));
    let _ = h.render();
    assert_eq!(h.ui()[host].is_panel_active(palette_id), Some(true));
    assert_eq!(h.ui()[host].panel_title(palette_id), Some("Ground"));

    // Eye Dropper activates the layer tab too.
    h.send(Msg::Map(MapMsg::Edit {
        doc: doc.clone(),
        edit: MapEditMsg::SetTool(Tool::EyeDropper),
    }));
    let _ = h.render();
    let entity_panel = h
        .app()
        .entity_list_dock
        .as_ref()
        .expect("entity dock")
        .panel;
    h.ui().activate_panel(entity_panel);
    let _ = h.render();
    let center = m47_v1_map_doc(&h, &doc)
        .map(|map| map.center)
        .unwrap_or((0, 0));
    if let Some((point, _)) = m47_v1_map_tile_point(&h, &doc, center) {
        h.click(point);
        let _ = h.render();
        assert_eq!(
            h.ui()[host].is_panel_active(palette_id),
            Some(true),
            "the eye dropper reveals the palette tab"
        );
    }

    // Pinned panels have borders and visible splitters in the main workspace.
    let palette_panel = h.app().palette_dock.as_ref().expect("palette dock").panel;
    h.ui().activate_panel(palette_panel);
    let _ = h.render();
    save_app_screenshot(&mut h, "fb2-docks-pinned-panels.png");

    // Change pin state (Git auto-hides), close Find, and resize zones.
    let git_panel = h.app().git_panel;
    h.ui().activate_panel(git_panel);
    let _ = h.render();
    let git_pin = h.ui()[host]
        .pin_rect(dock::GIT_ID)
        .expect("Git has a pin button");
    click_host_point(
        &mut h,
        Point::new(
            git_pin.x + git_pin.width / 2,
            git_pin.y + git_pin.height / 2,
        ),
    );
    let _ = h.render();
    assert_eq!(
        h.ui()[host].panel_state(dock::GIT_ID),
        Some(DockPanelState::AutoHidden),
        "clicking the Git pin collapses it to the auto-hide strip"
    );
    h.send(Msg::Dock(DockMsg::CloseRequested(dock::FIND_ID.to_owned())));
    let _ = h.render();
    assert_eq!(h.ui()[host].is_panel_closed(dock::FIND_ID), Some(true));
    let mut layout = h.ui()[host].layout();
    layout.sizes.left = 260;
    layout.sizes.right = 310;
    layout.sizes.bottom = 190;
    h.ui().apply_dock_layout(host, &layout);
    let git_list = h.app().git.widgets.list;
    h.ui()[git_list].set_column_width(0, 333);
    h.send(Msg::Dock(DockMsg::LayoutChanged));
    let _ = h.render();
    let saved = h.ui()[host].layout();
    let loaded = Settings::load();
    let key = Settings::project_key(&project_dir);
    let saved_text = loaded
        .project_layouts
        .get(&key)
        .expect("layout saved per project in settings.toml");
    assert!(saved_text.contains("auto_hidden: true"));
    assert_eq!(loaded.layout_for(Some(&key)), Some(saved_text.as_str()));

    // Close and reopen the same project in the harness.
    h.send(Msg::Menu(MenuMsg::CloseProject));
    let _ = h.render();
    assert!(h.app().open.is_none());
    h.send(Msg::Menu(MenuMsg::OpenRecent(project_dir.clone())));
    wait_project(&mut h, &project_dir);
    let restored = h.ui()[host].layout();
    assert_eq!(restored.sizes, saved.sizes, "panel sizes restored");
    assert_eq!(restored.sizes.left, 260);
    assert_eq!(restored.sizes.right, 310);
    assert_eq!(restored.sizes.bottom, 190);
    assert_eq!(
        h.ui()[host].panel_state(dock::GIT_ID),
        Some(DockPanelState::AutoHidden),
        "Git stays unpinned (auto-hidden) after reopening the project"
    );
    assert_eq!(
        h.ui()[host].is_panel_pinned(dock::GIT_ID),
        Some(false),
        "Git pin state restored"
    );
    assert_eq!(
        h.ui()[host].is_panel_closed(dock::FIND_ID),
        Some(true),
        "closed panel state restored"
    );
    let git_list = h.app().git.widgets.list;
    assert_eq!(
        h.ui()[git_list].columns()[0].get_width(),
        333,
        "Git column widths restored per project"
    );

    // Opening a map after reopen gets the saved map-dock tab group back.
    let _ = m47_v1_open_map(&mut h, &map_key);
    w2_settle_thumbs(&mut h);
    let _ = h.render();
    for id in map_panel_ids {
        assert_eq!(
            h.ui()[host].is_panel_closed(id),
            Some(false),
            "{id} visible after reopening a map"
        );
        assert_eq!(
            panel_layout_id(&mut h, id).group,
            panel_layout_id(&mut h, palette_id).group,
            "{id} restored in the layer tab group"
        );
    }
    assert_eq!(
        h.ui()[host].panel_title(palette_id),
        Some("Ground"),
        "layer tab title is restored dynamically"
    );
    let properties_panel = h
        .app()
        .properties_dock
        .as_ref()
        .expect("properties dock")
        .panel;
    h.ui().activate_panel(properties_panel);
    let _ = h.render();
    assert_eq!(h.ui()[host].is_panel_active(properties_id), Some(true));
    h.send(Msg::Dock(DockMsg::Activate(properties_id.to_owned())));
    let _ = h.render();

    // Pin Git back to the bottom group and reopen again: it stays docked/pinned.
    let git_panel = h.app().git_panel;
    let problems_panel = h.app().problems_panel;
    h.ui()
        .dock_to(git_panel, Some(problems_panel), DockSide::Tabbed);
    h.ui().activate_panel(git_panel);
    h.send(Msg::Dock(DockMsg::LayoutChanged));
    let _ = h.render();
    assert_eq!(
        h.ui()[host].panel_state(dock::GIT_ID),
        Some(DockPanelState::Docked)
    );
    assert_eq!(h.ui()[host].is_panel_pinned(dock::GIT_ID), Some(true));
    h.send(Msg::Menu(MenuMsg::CloseProject));
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::OpenRecent(project_dir.clone())));
    wait_project(&mut h, &project_dir);
    let git_panel = h.app().git_panel;
    h.ui().activate_panel(git_panel);
    let _ = h.render();
    assert_eq!(
        h.ui()[host].is_panel_closed(dock::GIT_ID),
        Some(false),
        "Git panel stays open on reopen"
    );
    assert_eq!(
        h.ui()[host].panel_state(dock::GIT_ID),
        Some(DockPanelState::Docked),
        "Git panel stays pinned on reopen"
    );
    assert_eq!(h.ui()[host].is_panel_pinned(dock::GIT_ID), Some(true));
    save_app_screenshot(&mut h, "fb2-docks-reopened-git-pinned.png");
    let _ = m47_v1_open_map(&mut h, &map_key);
    w2_settle_thumbs(&mut h);
    let _ = h.render();
    assert_eq!(
        h.ui()[host].is_panel_active(properties_id),
        Some(true),
        "the active Map Properties tab is restored after reopen"
    );

    // A different project with no saved layout inherits the default layout.
    let other_dir = temp.path.join("other_project");
    let mut other = Project::from_preset("0.3.x", "Other Project", "0.3.x").expect("preset");
    other
        .save(&NativeFs, &other_dir.to_string_lossy())
        .expect("save other project");
    h.send(Msg::Menu(MenuMsg::CloseProject));
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::OpenRecent(other_dir.clone())));
    wait_project(&mut h, &other_dir);
    assert_eq!(
        h.ui()[host].layout().sizes,
        saved.sizes,
        "new projects inherit the default layout"
    );
}

#[test]
fn workspace_restores_tree_documents_active_and_panel_columns() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping workspace restore test: server test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping workspace restore test: client test data is missing");
        return;
    };
    let temp = TempDir::new("fb2-workspace");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config dir");
    let project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1280, 800).expect("a GPU adapter");
    wait_project(&mut h, &project_dir);
    let _ = h.render();
    let host = h.app().dock;

    // Expand sections in the project tree.
    let tree = h.app().project_tree;
    for key in ["table:classes", "table:items"] {
        let node = h.ui()[tree].find(key).expect("tree section");
        h.send(Msg::Tree(TreeMsg::Expand(node)));
        let _ = h.render();
    }
    assert_eq!(
        h.app().tree.expanded_sections(),
        vec!["classes".to_owned(), "items".to_owned()]
    );

    // Open several kinds of documents and make the record active.
    let item_key = project
        .tables
        .get("items")
        .and_then(|items| items.keys().next().cloned())
        .expect("an item");
    let item_doc = m47_v1_open_record(&mut h, "items", &item_key);
    let map_key = find_town_map(&project)
        .or_else(|| project.map_documents.keys().next().cloned())
        .expect("a map");
    let map_doc = m47_v1_open_map(&mut h, &map_key);
    w2_settle_thumbs(&mut h);
    let strings_doc = DocKey::Text("strings/dat001.toml".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(strings_doc.clone())));
    let _ = h.render();
    h.send(Msg::Document(DocumentMsg::Activate(item_doc.clone())));
    let _ = h.render();
    assert_eq!(
        h.ui()[host].active_document_id(),
        Some(item_doc.panel_id().as_str())
    );

    // Resize Problems and Find columns.
    let problems_list = h.app().problems_list;
    h.ui()[problems_list].set_column_width(3, 411);
    let find_list = h.app().find.widgets.list;
    h.ui()[find_list].set_column_width(0, 255);
    let _ = h.render();
    let panels_before: Vec<DocKey> = h
        .app()
        .documents
        .iter()
        .map(|document| document.key.clone())
        .collect();

    // Close and reopen the project: documents, active tab, tree expansion and
    // both panel column widths come back.
    h.send(Msg::Menu(MenuMsg::CloseProject));
    let _ = h.render();
    assert!(h.app().open.is_none());
    assert!(h.app().welcome_panel.is_some());
    let saved = Settings::load();
    let key = Settings::project_key(&project_dir);
    let workspace = saved.workspace_for(&key);
    assert_eq!(workspace.documents.len(), panels_before.len());
    assert_eq!(
        workspace.active,
        Some(crate::documents::encode_document_key(&item_doc))
    );
    assert_eq!(
        workspace.tree_expanded,
        vec!["classes".to_owned(), "items".to_owned()]
    );
    assert_eq!(
        saved
            .project_columns
            .get(&key)
            .and_then(|c| c.get("problems"))
            .map(|w| w[3]),
        Some(411)
    );
    assert_eq!(
        saved
            .project_columns
            .get(&key)
            .and_then(|c| c.get("find"))
            .map(|w| w[0]),
        Some(255)
    );

    h.send(Msg::Menu(MenuMsg::OpenRecent(project_dir.clone())));
    wait_project(&mut h, &project_dir);
    let reopened: Vec<DocKey> = h
        .app()
        .documents
        .iter()
        .map(|document| document.key.clone())
        .collect();
    assert_eq!(reopened, panels_before, "documents reopen in tab order");
    assert_eq!(
        h.ui()[host].active_document_id(),
        Some(item_doc.panel_id().as_str()),
        "the active document is restored"
    );
    assert!(
        h.app().empty_panel.is_none(),
        "the placeholder is not shown when documents were restored"
    );
    assert_eq!(
        h.app().tree.expanded_sections(),
        vec!["classes".to_owned(), "items".to_owned()],
        "project tree expansion is restored"
    );
    let problems_list = h.app().problems_list;
    let find_list = h.app().find.widgets.list;
    assert_eq!(
        h.ui()[problems_list].columns()[3].get_width(),
        411,
        "Problems column widths restored"
    );
    assert_eq!(
        h.ui()[find_list].columns()[0].get_width(),
        255,
        "Find column widths restored"
    );
    let _ = map_doc;
    let _ = strings_doc;
}

#[test]
fn fb4_closing_documents_activates_mru_and_keeps_non_active_tab() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping fb4 closing documents: server test data is missing");
        return;
    };
    let temp = TempDir::new("fb4-tab-close");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config");
    import_test_project(&server, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let keys: Vec<Key> = h
        .app()
        .open
        .as_ref()
        .map(|open| m47_v1_sorted_keys(&open.project, "items"))
        .expect("open project")
        .into_iter()
        .take(4)
        .collect();
    assert!(keys.len() >= 4, "four items for document tabs");
    let docs: Vec<DocKey> = keys
        .iter()
        .map(|key| DocKey::Record {
            table: "items".to_owned(),
            key: key.clone(),
        })
        .collect();
    for doc in &docs {
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        let _ = h.render();
    }
    let dock = h.app().dock;
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(docs[3].panel_id().as_str()),
        "the last opened document is active"
    );

    // Visit docs[1] so the MRU order is docs[1], docs[3], docs[2], docs[0].
    h.send(Msg::Document(DocumentMsg::Activate(docs[1].clone())));
    let _ = h.render();
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(docs[1].panel_id().as_str())
    );

    // Closing a non-active tab must not change the active document.
    h.send(Msg::Dock(DockMsg::CloseRequested(docs[2].panel_id())));
    let _ = h.render();
    assert!(
        !h.app()
            .documents
            .iter()
            .any(|document| document.key == docs[2]),
        "the closed document is removed"
    );
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(docs[1].panel_id().as_str()),
        "closing a non-active tab keeps the active tab"
    );

    // Closing the active tab activates the most recently used remaining document,
    // which here is docs[3], not the first tab.
    h.send(Msg::Dock(DockMsg::CloseRequested(docs[1].panel_id())));
    let _ = h.render();
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(docs[3].panel_id().as_str()),
        "closing the active tab activates the previous MRU document"
    );

    // Ctrl+Tab and the Window menu walk the same MRU order, active first.
    let order = h.ui()[dock].document_mru_order();
    assert_eq!(
        order,
        vec![docs[3].panel_id(), docs[0].panel_id()],
        "remaining documents stay in MRU order"
    );
    h.ui().focus(dock);
    h.press_key(InputKey::Tab, Modifiers::CTRL);
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(docs[0].panel_id().as_str()),
        "Ctrl+Tab uses the same MRU order"
    );
    h.send(Msg::Menu(MenuMsg::PreviousDocument));
    let _ = h.render();
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(docs[3].panel_id().as_str()),
        "Previous Document uses the MRU order"
    );

    // With one tab left, closing the active tab activates nothing and shows no stale tab.
    h.send(Msg::Dock(DockMsg::CloseRequested(docs[0].panel_id())));
    let _ = h.render();
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(docs[3].panel_id().as_str())
    );
    h.send(Msg::Dock(DockMsg::CloseRequested(docs[3].panel_id())));
    let _ = h.render();
    assert!(h.app().documents.is_empty(), "the last document closed");
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(crate::shell::welcome::EMPTY_WORKSPACE_ID),
        "the empty workspace placeholder replaces the last tab"
    );
    assert!(h.app().empty_panel.is_some(), "empty workspace placeholder");
}

#[test]
fn fb5_pinned_dock_panels_have_classic_raised_borders_on_all_four_sides() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping fb5 dock border test: server data missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping fb5 dock border test: client data missing");
        return;
    };
    let temp = TempDir::new("fb5-dock-borders");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let _ = import_test_project_with_client(&server, &client_dir, &project_dir);
    init_repo(&project_dir);
    for (width, height, suffix) in [(1024u32, 768u32, "1024"), (1920, 1080, "1080")] {
        let _hooks = TestHooks::set(Some(config.clone()), Some(project_dir.clone()));
        let mut h = Harness::<App>::new(width, height).expect("a GPU adapter");
        wait_project(&mut h, &project_dir);
        let form = h.app().form;
        h.ui()
            .set_form_size(form, width as i32 - 4, height as i32 - 4);
        let _ = h.render();
        let project_panel = h.app().project_panel;
        let git_panel = h.app().git_panel;
        let find_panel = h.app().find_panel;
        let problems_panel = h.app().problems_panel;
        let output_panel = h.app().output_panel;
        // One pinned panel on each dock side, with no extra tab groups.
        h.ui().close_panel(output_panel);
        h.ui().show_panel(git_panel);
        h.ui().dock_to(git_panel, None, DockSide::Right);
        h.ui().activate_panel(git_panel);
        h.ui().show_panel(find_panel);
        h.ui().dock_to(find_panel, None, DockSide::Top);
        h.ui().activate_panel(find_panel);
        h.ui().activate_panel(problems_panel);
        h.ui().activate_panel(project_panel);
        let _ = h.render();
        let image = h.render();
        let sides = [
            ("left", project_panel),
            ("right", git_panel),
            ("top", find_panel),
            ("bottom", problems_panel),
        ];
        for (name, panel) in sides {
            // The panel widget is the inner client rect; its 2 px classic raised frame is
            // drawn around it: white btnHighlight top-left outer, 3DDkShadow + btnShadow
            // bottom-right, with a plain button-face gap beyond the frame.
            let rect = h
                .widget_rect(panel)
                .unwrap_or_else(|| panic!("{name} dock panel is visible at {width}x{height}"));
            assert!(rect.width > 20 && rect.height > 20, "{name} rect {rect:?}");
            let pixel = |x: i32, y: i32| image.pixel(x.max(0) as u32, y.max(0) as u32);
            assert_eq!(
                pixel(rect.x - 2, rect.y - 2),
                [0xff, 0xff, 0xff, 0xff],
                "{name} docked panel {rect:?} has the white outer frame at {width}x{height}"
            );
            assert_eq!(
                pixel(rect.x - 1, rect.y - 1),
                [0xd4, 0xd0, 0xc8, 0xff],
                "{name} docked panel {rect:?} has the btnLight inner frame at {width}x{height}"
            );
            assert_eq!(
                pixel(rect.right(), rect.bottom()),
                [0x80, 0x80, 0x80, 0xff],
                "{name} docked panel {rect:?} has the btnShadow inner frame at {width}x{height}"
            );
            assert_eq!(
                pixel(rect.right() + 1, rect.bottom() + 1),
                [0x40, 0x40, 0x40, 0xff],
                "{name} docked panel {rect:?} has the 3DDkShadow outer frame at {width}x{height}"
            );
        }
        // The gap beside the left panel's frame is plain button face, not a divider line.
        let left = h.widget_rect(project_panel).expect("left panel");
        assert_eq!(
            image.pixel((left.right() + 2) as u32, (left.y + 40) as u32),
            [0xd4, 0xd0, 0xc8, 0xff],
            "the splitter gap is button face at {width}x{height}"
        );
        save_app_screenshot(&mut h, &format!("fb5-borders-all-sides-{suffix}.png"));

        // An auto-hidden panel shown as a flyout keeps the same 2 px raised frame.
        let host = h.app().dock;
        let host_rect = h.widget_rect(host).expect("dock host laid out");
        let pin = h.ui()[host]
            .pin_rect(dock::FIND_ID)
            .expect("Find results has a pin");
        h.click(Point::new(
            host_rect.x + pin.x + pin.width / 2,
            host_rect.y + pin.y + pin.height / 2,
        ));
        let _ = h.render();
        assert_eq!(
            h.ui()[host].panel_state(dock::FIND_ID),
            Some(DockPanelState::AutoHidden)
        );
        let tab = h.ui()[host]
            .auto_hide_rect(dock::FIND_ID)
            .expect("Find results has an auto-hide tab");
        h.pointer_move(Point::new(
            host_rect.x + tab.x + tab.width / 2,
            host_rect.y + tab.y + tab.height / 2,
        ));
        h.run_timers_after(Duration::from_millis(400));
        let _ = h.render();
        assert!(h.ui()[host].is_flyout_open(dock::FIND_ID));
        let flyout = h.ui()[host].flyout_rect().expect("flyout rect");
        let image = h.render();
        let left = host_rect.x + flyout.x;
        let top = host_rect.y + flyout.y;
        let right = left + flyout.width - 1;
        let bottom = top + flyout.height - 1;
        assert_eq!(
            image.pixel(left as u32, top as u32),
            [0xff, 0xff, 0xff, 0xff],
            "the flyout has a white outer raised frame at {width}x{height}"
        );
        assert_eq!(
            image.pixel(right as u32, bottom as u32),
            [0x40, 0x40, 0x40, 0xff],
            "the flyout has the 3DDkShadow raised frame at {width}x{height}"
        );
        save_app_screenshot(&mut h, &format!("fb5-borders-flyout-{suffix}.png"));
    }
}
