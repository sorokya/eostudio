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
        .env("GIT_CONFIG_GLOBAL", null_config_path())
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
        h.paint();
    }
    h.paint();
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
    let project = import_test_project_with_client_full(&server, &client_dir, &project_dir);
    init_repo(&project_dir);
    let map_key = find_town_map(&project)
        .or_else(|| find_map_with_ground(&project))
        .expect("a town map");
    let _hooks = TestHooks::set(Some(config.clone()), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1280, 800).expect("a GPU adapter");
    wait_project(&mut h, &project_dir);

    let doc = m47_v1_open_map(&mut h, &map_key);
    w2_settle_thumbs(&mut h);
    h.paint();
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
    assert_eq!(h.ui()[host].panel_caption(palette_id), Some("Ground"));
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
    h.paint();
    assert_eq!(h.ui()[host].is_panel_active(entity_id), Some(true));
    h.send(Msg::Map(MapMsg::Edit {
        doc: doc.clone(),
        edit: MapEditMsg::SetActiveLayer(LayerId::Entity(entity_key)),
    }));
    h.paint();
    assert_eq!(
        h.ui()[host].is_panel_active(palette_id),
        Some(true),
        "selecting a layer activates the layer palette/properties tab"
    );
    assert_eq!(
        h.ui()[host].panel_caption(palette_id),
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
    h.paint();
    h.send(Msg::Map(MapMsg::Edit {
        doc: doc.clone(),
        edit: MapEditMsg::CopyLayer {
            tile: (0, 0),
            layer: LayerId::Graphic("ground".to_owned()),
        },
    }));
    h.paint();
    assert_eq!(h.ui()[host].is_panel_active(palette_id), Some(true));
    assert_eq!(h.ui()[host].panel_caption(palette_id), Some("Ground"));

    // Eye Dropper activates the layer tab too.
    h.send(Msg::Map(MapMsg::Edit {
        doc: doc.clone(),
        edit: MapEditMsg::SetTool(Tool::EyeDropper),
    }));
    h.paint();
    let entity_panel = h
        .app()
        .entity_list_dock
        .as_ref()
        .expect("entity dock")
        .panel;
    h.ui().activate_panel(entity_panel);
    h.paint();
    let center = m47_v1_map_doc(&h, &doc)
        .map(|map| map.center)
        .unwrap_or((0, 0));
    if let Some((point, _)) = m47_v1_map_tile_point(&h, &doc, center) {
        h.click(point);
        h.paint();
        assert_eq!(
            h.ui()[host].is_panel_active(palette_id),
            Some(true),
            "the eye dropper reveals the palette tab"
        );
    }

    // Pinned panels have borders and visible splitters in the main workspace.
    let palette_panel = h.app().palette_dock.as_ref().expect("palette dock").panel;
    h.ui().activate_panel(palette_panel);
    h.paint();
    save_app_screenshot(&mut h, "fb2-docks-pinned-panels.png");

    // Change pin state (Git auto-hides), close Find, and resize zones.
    let git_panel = h.app().git_panel;
    h.ui().activate_panel(git_panel);
    h.paint();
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
    h.paint();
    assert_eq!(
        h.ui()[host].panel_state(dock::GIT_ID),
        Some(DockPanelState::AutoHidden),
        "clicking the Git pin collapses it to the auto-hide strip"
    );
    h.send(Msg::Dock(DockMsg::CloseRequested(dock::FIND_ID.to_owned())));
    h.paint();
    assert_eq!(h.ui()[host].is_panel_closed(dock::FIND_ID), Some(true));
    let mut layout = h.ui()[host].layout();
    layout.sizes.left = 260;
    layout.sizes.right = 310;
    layout.sizes.bottom = 190;
    h.ui().apply_dock_layout(host, &layout);
    let git_list = h.app().git.widgets.list;
    h.ui()[git_list].set_column_width(0, 333);
    h.send(Msg::Dock(DockMsg::LayoutChanged));
    h.paint();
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
    h.paint();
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
        h.ui()[git_list].columns()[0].width(),
        333,
        "Git column widths restored per project"
    );

    // Opening a map after reopen gets the saved map-dock tab group back.
    let _ = m47_v1_open_map(&mut h, &map_key);
    w2_settle_thumbs(&mut h);
    h.paint();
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
        h.ui()[host].panel_caption(palette_id),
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
    h.paint();
    assert_eq!(h.ui()[host].is_panel_active(properties_id), Some(true));
    h.send(Msg::Dock(DockMsg::Activate(properties_id.to_owned())));
    h.paint();

    // Pin Git back to the bottom group and reopen again: it stays docked/pinned.
    let git_panel = h.app().git_panel;
    let problems_panel = h.app().problems_panel;
    h.ui()
        .dock_to(git_panel, Some(problems_panel), DockSide::Tabbed);
    h.ui().activate_panel(git_panel);
    h.send(Msg::Dock(DockMsg::LayoutChanged));
    h.paint();
    assert_eq!(
        h.ui()[host].panel_state(dock::GIT_ID),
        Some(DockPanelState::Docked)
    );
    assert_eq!(h.ui()[host].is_panel_pinned(dock::GIT_ID), Some(true));
    h.send(Msg::Menu(MenuMsg::CloseProject));
    h.paint();
    h.send(Msg::Menu(MenuMsg::OpenRecent(project_dir.clone())));
    wait_project(&mut h, &project_dir);
    let git_panel = h.app().git_panel;
    h.ui().activate_panel(git_panel);
    h.paint();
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
    h.paint();
    assert_eq!(
        h.ui()[host].is_panel_active(properties_id),
        Some(true),
        "the active Map Properties tab is restored after reopen"
    );

    // A different project with no saved layout inherits the default layout.
    let other_dir = temp.path.join("other_project");
    let mut other = Project::from_preset("0.3.x", "Other Project").expect("preset");
    other
        .save(&NativeFs, &other_dir.to_string_lossy())
        .expect("save other project");
    h.send(Msg::Menu(MenuMsg::CloseProject));
    h.paint();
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
    h.paint();
    let host = h.app().dock;

    // Expand sections in the project tree.
    let tree = h.app().project_tree;
    for key in ["table:classes", "table:items"] {
        let node = h.ui()[tree].find(key).expect("tree section");
        h.send(Msg::Tree(TreeMsg::Expand(node)));
        h.paint();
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
    h.paint();
    h.send(Msg::Document(DocumentMsg::Activate(item_doc.clone())));
    h.paint();
    assert_eq!(
        h.ui()[host].active_document_id(),
        Some(item_doc.panel_id().as_str())
    );

    // Resize Problems and Find columns.
    let problems_list = h.app().problems_list;
    h.ui()[problems_list].set_column_width(3, 411);
    let find_list = h.app().find.widgets.list;
    h.ui()[find_list].set_column_width(0, 255);
    h.paint();
    let panels_before: Vec<DocKey> = h
        .app()
        .documents
        .iter()
        .map(|document| document.key.clone())
        .collect();

    // Close and reopen the project: documents, active tab, tree expansion and
    // both panel column widths come back.
    h.send(Msg::Menu(MenuMsg::CloseProject));
    h.paint();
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
        h.ui()[problems_list].columns()[3].width(),
        411,
        "Problems column widths restored"
    );
    assert_eq!(
        h.ui()[find_list].columns()[0].width(),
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
        h.paint();
    }
    let dock = h.app().dock;
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(docs[3].panel_id().as_str()),
        "the last opened document is active"
    );

    // Visit docs[1] so the MRU order is docs[1], docs[3], docs[2], docs[0].
    h.send(Msg::Document(DocumentMsg::Activate(docs[1].clone())));
    h.paint();
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(docs[1].panel_id().as_str())
    );

    // Closing a non-active tab must not change the active document.
    h.send(Msg::Dock(DockMsg::CloseRequested(docs[2].panel_id())));
    h.paint();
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
    h.paint();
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
    h.paint();
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(docs[3].panel_id().as_str()),
        "Previous Document uses the MRU order"
    );

    // With one tab left, closing the active tab activates nothing and shows no stale tab.
    h.send(Msg::Dock(DockMsg::CloseRequested(docs[0].panel_id())));
    h.paint();
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(docs[3].panel_id().as_str())
    );
    h.send(Msg::Dock(DockMsg::CloseRequested(docs[3].panel_id())));
    h.paint();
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
    let _ = import_test_project_with_client_full(&server, &client_dir, &project_dir);
    init_repo(&project_dir);
    for (width, height, suffix) in [(1024u32, 768u32, "1024"), (1920, 1080, "1080")] {
        let _hooks = TestHooks::set(Some(config.clone()), Some(project_dir.clone()));
        let mut h = Harness::<App>::new(width, height).expect("a GPU adapter");
        wait_project(&mut h, &project_dir);
        let form = h.app().form;
        {
            let __r = h.ui().form_rect(form).unwrap_or_default();
            h.ui()
                .set_form_bounds(form, __r.x, __r.y, width as i32 - 4, height as i32 - 4)
        };
        h.paint();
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
        h.paint();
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
        h.paint();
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
        h.paint();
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

fn tree_record_point(h: &mut Harness<App>, node_key: &str) -> Point {
    let tree = h.app().project_tree;
    let rect = h.widget_rect(tree).expect("project tree visible");
    let node = h.ui()[tree]
        .find(node_key)
        .unwrap_or_else(|| panic!("tree node {node_key} is built"));
    let font = h.ui().font().cloned();
    let metrics = h.ui().theme_metrics();
    for y in (0..rect.height).step_by(2) {
        for x in (45..rect.width.saturating_sub(4)).step_by(4) {
            if h.ui()[tree].hit_test(Point::new(x, y), font.as_ref(), &metrics) == Some(node) {
                return Point::new(rect.x + x, rect.y + y);
            }
        }
    }
    panic!("tree node {node_key} is visible");
}

fn item_keys(project: &Project, count: usize) -> Vec<Key> {
    m47_v1_sorted_keys(project, "items")
        .into_iter()
        .filter(|key| {
            project
                .tables
                .get("items")
                .and_then(|items| items.get(key))
                .and_then(|record| record.get("name"))
                .is_some_and(|name| matches!(name, Value::Str(name) if !name.trim().is_empty()))
        })
        .take(count)
        .collect()
}

fn expanded_item_keys(h: &mut Harness<App>, count: usize) -> Vec<Key> {
    let tree = h.app().project_tree;
    let root = h.ui()[tree].find("table:items").expect("Items section");
    h.send(Msg::Tree(TreeMsg::Expand(root)));
    h.paint();
    let tree = h.app().project_tree;
    h.ui()[tree].set_selected(Some(root));
    h.paint();
    let tree = h.app().project_tree;
    let children = h.ui()[tree]
        .children(root)
        .expect("expanded Items rows")
        .to_vec();
    let mut keys = Vec::new();
    for node in children {
        let Some(node_key) = h.ui()[tree].key(node).map(str::to_owned) else {
            continue;
        };
        if let Some(raw) = node_key.strip_prefix("record:items:")
            && let Ok(key) = Key::new(raw)
        {
            keys.push(key);
        }
        if keys.len() >= count {
            break;
        }
    }
    assert_eq!(keys.len(), count, "enough item rows in the tree");
    keys
}

fn click_tree_item(h: &mut Harness<App>, key: &Key) {
    let point = tree_record_point(h, &format!("record:items:{}", key.as_str()));
    h.click(point);
    h.paint();
    h.paint();
}

#[test]
fn w3_docs_split_pinned_preview_close_move_keyboard_and_workspace_restore() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping w3_docs_split_pinned test: server test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping w3_docs_split_pinned test: client test data is missing");
        return;
    };
    let temp = TempDir::new("w3-docs-split-pin");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config directory");
    let project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let _ = &project;
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1280, 800).expect("a GPU adapter");
    wait_project(&mut h, &project_dir);
    let keys = expanded_item_keys(&mut h, 6);

    let doc1 = m47_v1_open_record(&mut h, "items", &keys[0]);
    let doc2 = m47_v1_open_record(&mut h, "items", &keys[1]);
    w2_settle_thumbs(&mut h);
    h.paint();
    let dock = h.app().dock;
    let id1 = doc1.panel_id();
    let id2 = doc2.panel_id();
    assert_eq!(h.ui()[dock].active_document_id(), Some(id2.as_str()));

    // Window > Split Editor via its Ctrl+\ shortcut.
    h.ui().focus(dock);
    h.press_key(InputKey::Char('\\'), command_modifiers());
    h.paint();
    let status_handle = h.app().status;
    let status_text = h.ui()[status_handle].text(0).unwrap_or("").to_owned();
    assert!(
        h.ui()[dock].is_document_area_split(),
        "Ctrl+\\ splits the editor (status {status_text:?})"
    );
    assert_eq!(h.ui()[dock].document_group_of(&id1), Some(0));
    assert_eq!(h.ui()[dock].document_group_of(&id2), Some(1));
    assert_eq!(h.ui()[dock].active_document_id(), Some(id2.as_str()));
    assert_eq!(h.ui()[dock].active_document_group(), 1);
    assert_eq!(
        h.ui()[dock].active_document_id_in_group(0),
        Some(id1.as_str())
    );
    assert_eq!(
        h.ui()[dock].active_document_id_in_group(1),
        Some(id2.as_str())
    );

    // Each group keeps its own active document: clicking the left tab activates doc1
    // without changing the right group's active tab.
    let host_rect = h.widget_rect(dock).expect("dock host");
    let tab1 = h.ui()[dock].tab_rect(&id1).expect("left tab");
    h.click(Point::new(
        host_rect.x + tab1.x + tab1.width / 2,
        host_rect.y + tab1.y + tab1.height / 2,
    ));
    h.paint();
    assert_eq!(h.ui()[dock].active_document_id(), Some(id1.as_str()));
    assert_eq!(h.ui()[dock].active_document_group(), 0);
    assert_eq!(h.ui()[dock].is_panel_active(&id2), Some(true));
    assert!(h.app().documents.iter().all(|document| !document.preview));

    // Select doc2 in the right group and pin it.
    let tab2 = h.ui()[dock].tab_rect(&id2).expect("right tab");
    h.click(Point::new(
        host_rect.x + tab2.x + tab2.width / 2,
        host_rect.y + tab2.y + tab2.height / 2,
    ));
    h.paint();
    assert_eq!(h.ui()[dock].active_document_id(), Some(id2.as_str()));
    h.send(Msg::Menu(MenuMsg::PinTab));
    h.paint();
    let doc2_state = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc2)
        .expect("doc2");
    assert!(doc2_state.pinned);
    assert_eq!(h.ui()[dock].is_panel_tab_pinned(&id2), Some(true));
    assert_eq!(h.ui()[dock].document_group_of(&id2), Some(1));
    assert_eq!(h.ui()[dock].document_group_order(1)[0], id2.as_str());
    assert_eq!(h.ui()[dock].active_document_id(), Some(id2.as_str()));

    // Palette offers the enabled split/pin commands and hides the inapplicable ones.
    h.press_key(InputKey::Char('p'), command_modifiers());
    h.paint();
    let labels: BTreeSet<String> = h
        .app()
        .search_state
        .entries
        .iter()
        .filter(|entry| matches!(entry.group, crate::shell::search::SearchGroup::Commands))
        .map(|entry| entry.text.clone())
        .collect();
    assert!(
        !labels.contains("Split Editor"),
        "already split: {labels:?}"
    );
    assert!(labels.contains("Close Split"));
    assert!(labels.contains("Move Tab to Other Group"));
    assert!(!labels.contains("Pin Tab"), "already pinned: {labels:?}");
    assert!(labels.contains("Unpin Tab"));
    h.send(Msg::Search(crate::msg::SearchMsg::Cancel));
    h.paint();

    // Unpin and pin again through the commands.
    h.send(Msg::Menu(MenuMsg::UnpinTab));
    h.paint();
    assert!(
        !h.app()
            .documents
            .iter()
            .find(|document| document.key == doc2)
            .expect("doc2")
            .pinned
    );
    assert_eq!(h.ui()[dock].is_panel_tab_pinned(&id2), Some(false));
    h.send(Msg::Menu(MenuMsg::PinTab));
    h.paint();
    assert!(
        h.app()
            .documents
            .iter()
            .find(|document| document.key == doc2)
            .expect("doc2")
            .pinned
    );
    assert_eq!(h.ui()[dock].is_panel_tab_pinned(&id2), Some(true));

    // Pinning a preview promotes it; previews in that group never replace it.
    let doc1_tab = h.ui()[dock].tab_rect(&id1).expect("left tab");
    h.click(Point::new(
        host_rect.x + doc1_tab.x + doc1_tab.width / 2,
        host_rect.y + doc1_tab.y + doc1_tab.height / 2,
    ));
    h.paint();
    click_tree_item(&mut h, &keys[2]);
    let doc3 = DocKey::Record {
        table: "items".to_owned(),
        key: keys[2].clone(),
    };
    let doc3_state = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc3)
        .expect("preview doc3");
    assert!(
        doc3_state.preview,
        "single click opens a preview in the left group"
    );
    let id3 = doc3.panel_id();
    assert_eq!(h.ui()[dock].document_group_of(&id3), Some(0));
    assert_eq!(h.ui()[dock].is_panel_preview(&id3), Some(true));
    h.send(Msg::Menu(MenuMsg::PinTab));
    h.paint();
    let doc3_state = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc3)
        .expect("promoted doc3");
    assert!(
        doc3_state.pinned && !doc3_state.preview,
        "pinning promotes a preview"
    );
    assert_eq!(h.ui()[dock].is_panel_preview(&id3), Some(false));
    assert_eq!(h.ui()[dock].is_panel_tab_pinned(&id3), Some(true));
    assert_eq!(
        h.ui()[dock].document_group_order(0)[0],
        id3.as_str(),
        "the pinned preview moves left in its group"
    );

    click_tree_item(&mut h, &keys[3]);
    let doc4 = DocKey::Record {
        table: "items".to_owned(),
        key: keys[3].clone(),
    };
    assert!(
        h.app()
            .documents
            .iter()
            .any(|document| document.key == doc3 && document.pinned),
        "a preview does not replace a pinned tab"
    );
    assert!(
        h.app()
            .documents
            .iter()
            .any(|document| document.key == doc4 && document.preview)
    );
    click_tree_item(&mut h, &keys[4]);
    let doc5 = DocKey::Record {
        table: "items".to_owned(),
        key: keys[4].clone(),
    };
    assert!(
        h.app()
            .documents
            .iter()
            .any(|document| document.key == doc3 && document.pinned),
        "the pinned tab survives another preview"
    );
    assert!(
        !h.app()
            .documents
            .iter()
            .any(|document| document.key == doc4),
        "the clean preview in the same group is replaced"
    );
    assert!(
        h.app()
            .documents
            .iter()
            .any(|document| document.key == doc5 && document.preview)
    );

    // Closing the active pinned tab closes just that tab and keeps both groups.
    let id3 = doc3.panel_id();
    h.send(Msg::Dock(DockMsg::CloseRequested(id3.clone())));
    h.paint();
    assert!(
        !h.app()
            .documents
            .iter()
            .any(|document| document.key == doc3),
        "the pinned tab closed"
    );
    assert!(h.ui()[dock].is_document_area_split());
    assert_eq!(h.ui()[dock].document_group_of(&id2), Some(1));

    // Open a persistent third tab in the left group, then move the active tab with the
    // command and the Ctrl+Alt+Right shortcut.
    let doc6 = m47_v1_open_record(&mut h, "items", &keys[5]);
    let id6 = doc6.panel_id();
    let tab1 = h.ui()[dock].tab_rect(&id1).expect("left tab 1");
    h.click(Point::new(
        host_rect.x + tab1.x + tab1.width / 2,
        host_rect.y + tab1.y + tab1.height / 2,
    ));
    h.paint();
    assert_eq!(h.ui()[dock].active_document_id(), Some(id1.as_str()));
    h.send(Msg::Menu(MenuMsg::MoveTabToOtherGroup));
    h.paint();
    assert_eq!(h.ui()[dock].document_group_of(&id1), Some(1));
    assert_eq!(h.ui()[dock].active_document_id(), Some(id1.as_str()));
    assert!(h.ui()[dock].is_document_area_split());

    h.ui().focus(dock);
    h.press_key(InputKey::Right, command_alt_modifiers());
    h.paint();
    assert_eq!(h.ui()[dock].document_group_of(&id1), Some(0));
    assert_eq!(h.ui()[dock].active_document_id(), Some(id1.as_str()));
    assert!(h.ui()[dock].is_document_area_split());
    assert_eq!(h.ui()[dock].document_group_of(&id6), Some(0));
    assert_eq!(h.ui()[dock].document_group_of(&id2), Some(1));

    // Leave doc1 active in the left group and pinned doc2 active in the right group.
    let _ = id6;
    let tab2 = h.ui()[dock].tab_rect(&id2).expect("right pinned tab");
    h.click(Point::new(
        host_rect.x + tab2.x + tab2.width / 2,
        host_rect.y + tab2.y + tab2.height / 2,
    ));
    h.paint();
    assert_eq!(h.ui()[dock].active_document_id(), Some(id2.as_str()));
    assert_eq!(
        h.ui()[dock].active_document_id_in_group(0),
        Some(id1.as_str())
    );
    assert_eq!(
        h.ui()[dock].active_document_id_in_group(1),
        Some(id2.as_str())
    );

    // Closing the project saves the workspace's groups, pinned tabs and active tabs.
    h.send(Msg::Menu(MenuMsg::CloseProject));
    h.paint();
    let saved = Settings::load();
    let workspace = saved.workspace_for(&Settings::project_key(&project_dir));
    let enc1 = crate::documents::encode_document_key(&doc1);
    let enc2 = crate::documents::encode_document_key(&doc2);
    let enc6 = crate::documents::encode_document_key(&doc6);
    assert_eq!(workspace.active.as_deref(), Some(enc2.as_str()));
    assert_eq!(workspace.left_active.as_deref(), Some(enc1.as_str()));
    assert_eq!(workspace.right_active.as_deref(), Some(enc2.as_str()));
    assert_eq!(workspace.right_documents, vec![enc2.clone()]);
    assert_eq!(workspace.pinned, vec![enc2.clone()]);
    assert!(workspace.documents.contains(&enc1));
    assert!(workspace.documents.contains(&enc6));
    assert!(
        !workspace
            .documents
            .contains(&crate::documents::encode_document_key(&doc5))
    );

    // Reopening restores the split, group membership, active tabs and pinned tab.
    h.send(Msg::Menu(MenuMsg::OpenRecent(project_dir.clone())));
    wait_project(&mut h, &project_dir);
    w2_settle_thumbs(&mut h);
    h.paint();
    let dock = h.app().dock;
    assert!(h.ui()[dock].is_document_area_split(), "split restored");
    assert_eq!(h.ui()[dock].document_group_of(&id2), Some(1));
    assert_eq!(h.ui()[dock].document_group_of(&id1), Some(0));
    assert_eq!(h.ui()[dock].active_document_id(), Some(id2.as_str()));
    assert_eq!(
        h.ui()[dock].active_document_id_in_group(0),
        Some(id1.as_str())
    );
    assert_eq!(
        h.ui()[dock].active_document_id_in_group(1),
        Some(id2.as_str())
    );
    assert_eq!(h.ui()[dock].is_panel_tab_pinned(&id2), Some(true));
    let doc2_panel = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc2)
        .map(|document| (document.pinned, document.panel))
        .expect("doc2 restored");
    assert!(doc2_panel.0);
    assert!(h.ui()[doc2_panel.1].is_tab_pinned());

    // Ctrl+Shift+\ closes the split and merges the groups.
    h.ui().focus(dock);
    h.press_key(InputKey::Char('\\'), command_shift_modifiers());
    h.paint();
    assert!(
        !h.ui()[dock].is_document_area_split(),
        "Ctrl+Shift+\\ closes the split"
    );
    assert_eq!(h.ui()[dock].document_group_of(&id2), Some(0));
    assert_eq!(h.ui()[dock].active_document_id(), Some(id2.as_str()));
}

#[test]
fn w3_docs_split_pinned_screenshots_and_layout_at_1024_and_1920() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping w3_docs_split_pinned screenshots: server test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping w3_docs_split_pinned screenshots: client test data is missing");
        return;
    };
    let temp = TempDir::new("w3-docs-split-shots");
    let project_dir = temp.path.join("project");
    let project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let keys = item_keys(&project, 2);
    assert!(keys.len() >= 2);
    for (width, height, suffix) in [(1024u32, 768u32, "1024"), (1920, 1080, "1080")] {
        let config = temp.path.join(format!("config-{suffix}"));
        fs::create_dir_all(&config).expect("create config directory");
        let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
        let mut h = Harness::<App>::new(width, height).expect("a GPU adapter");
        wait_project(&mut h, &project_dir);
        let form = h.app().form;
        {
            let __r = h.ui().form_rect(form).unwrap_or_default();
            h.ui()
                .set_form_bounds(form, __r.x, __r.y, width as i32 - 4, height as i32 - 4)
        };
        h.paint();
        let doc1 = m47_v1_open_record(&mut h, "items", &keys[0]);
        let doc2 = m47_v1_open_record(&mut h, "items", &keys[1]);
        w2_settle_thumbs(&mut h);
        h.paint();
        let dock = h.app().dock;
        h.send(Msg::Menu(MenuMsg::SplitEditor));
        h.paint();
        assert!(h.ui()[dock].is_document_area_split());
        // Pin the left document and keep the right document active.
        let host_rect = h.widget_rect(dock).expect("host");
        let id1 = doc1.panel_id();
        let tab1 = h.ui()[dock].tab_rect(&id1).expect("left tab");
        h.click(Point::new(
            host_rect.x + tab1.x + tab1.width / 2,
            host_rect.y + tab1.y + tab1.height / 2,
        ));
        h.paint();
        h.send(Msg::Menu(MenuMsg::PinTab));
        h.paint();
        let id2 = doc2.panel_id();
        let tab2 = h.ui()[dock].tab_rect(&id2).expect("right tab");
        h.click(Point::new(
            host_rect.x + tab2.x + tab2.width / 2,
            host_rect.y + tab2.y + tab2.height / 2,
        ));
        h.paint();
        assert_eq!(h.ui()[dock].active_document_id(), Some(id2.as_str()));
        assert_eq!(h.ui()[dock].is_panel_tab_pinned(&id1), Some(true));
        assert!(h.ui()[dock].is_document_area_split());

        // Both groups fit inside the host, are side by side, and keep a usable width.
        let host_rect = h.widget_rect(dock).expect("host");
        let doc1_index = h
            .app()
            .documents
            .iter()
            .position(|document| document.key == doc1)
            .expect("doc1");
        let doc2_index = h
            .app()
            .documents
            .iter()
            .position(|document| document.key == doc2)
            .expect("doc2");
        let left_panel = h.app().documents[doc1_index].panel;
        let right_panel = h.app().documents[doc2_index].panel;
        let left = h.widget_rect(left_panel).expect("left document laid out");
        let right = h.widget_rect(right_panel).expect("right document laid out");
        assert!(left.x >= host_rect.x && right.right() <= host_rect.right());
        assert!(left.right() < right.x, "side by side: {left:?} {right:?}");
        assert!(left.width >= 180, "left group width {}", left.width);
        assert!(right.width >= 180, "right group width {}", right.width);
        assert!(left.height >= 200 && right.height >= 200);
        let pinned_tab = h.ui()[dock].tab_rect(&id1).expect("pinned tab");
        let group_rect = h.ui()[dock].document_group_rect(0).expect("left group");
        assert!(
            pinned_tab.x >= group_rect.x && pinned_tab.x + pinned_tab.width <= group_rect.right(),
            "pinned tab fits its group strip: {pinned_tab:?} in {group_rect:?}"
        );
        save_app_screenshot(&mut h, &format!("w3-docs-split-pinned-{suffix}.png"));
    }
}

#[test]
fn r2_find_tabs_close_all_keeps_pinned_close_others_and_reopen() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r2-tabs-close") else {
        eprintln!("skipping r2_find_tabs_close_all: test data is missing");
        return;
    };
    let keys = m47_v1_sorted_keys(&project, "items");
    assert!(keys.len() >= 3, "three items for tabs");
    let d1 = m47_v1_open_record(&mut h, "items", &keys[0]);
    let d2 = m47_v1_open_record(&mut h, "items", &keys[1]);
    let d3 = m47_v1_open_record(&mut h, "items", &keys[2]);
    h.paint();
    h.send(Msg::Editor(EditorMsg::Str {
        doc: d1.clone(),
        path: FieldPath::new("name"),
        value: "Dirty One".to_owned(),
        coalesce: false,
    }));
    h.send(Msg::Editor(EditorMsg::Str {
        doc: d2.clone(),
        path: FieldPath::new("name"),
        value: "Dirty Two".to_owned(),
        coalesce: false,
    }));
    h.paint();
    h.send(Msg::Document(DocumentMsg::Activate(d3.clone())));
    h.send(Msg::Menu(MenuMsg::PinTab));
    h.paint();
    assert!(
        h.app()
            .documents
            .iter()
            .find(|document| document.key == d3)
            .is_some_and(|document| document.pinned),
        "doc3 is pinned"
    );

    // Close All asks once, lists both unsaved tabs, then closes all unpinned tabs.
    h.send(Msg::Menu(MenuMsg::CloseAllDocuments));
    h.paint();
    let visible: Vec<_> = h
        .widgets::<Label>()
        .into_iter()
        .filter(|label| h.widget_rect(*label).is_some())
        .collect();
    let labels: Vec<String> = visible
        .into_iter()
        .map(|label| h.ui()[label].caption().to_owned())
        .collect();
    let joined = labels.join("\n");
    assert!(
        joined.contains("Dirty One") && joined.contains("Dirty Two"),
        "Close All lists every unsaved tab once: {joined:?}"
    );
    let dont_save = h
        .widgets::<Button<Msg>>()
        .into_iter()
        .find(|button| {
            h.widget_rect(*button).is_some()
                && h.ui()[*button].caption().replace('&', "") == "Don't Save"
        })
        .expect("Don't Save button");
    h.click_widget(dont_save);
    h.paint();
    let remaining: Vec<DocKey> = h
        .app()
        .documents
        .iter()
        .map(|document| document.key.clone())
        .collect();
    assert_eq!(remaining, vec![d3.clone()], "pinned tab stays open");
    let _ = (d1, d2);

    // Close Others keeps the active tab and any pinned tab.
    let d1 = m47_v1_open_record(&mut h, "items", &keys[0]);
    let d2 = m47_v1_open_record(&mut h, "items", &keys[1]);
    h.paint();
    h.send(Msg::Document(DocumentMsg::Activate(d1.clone())));
    h.paint();
    h.send(Msg::Menu(MenuMsg::CloseOthers));
    h.paint();
    let remaining: Vec<DocKey> = h
        .app()
        .documents
        .iter()
        .map(|document| document.key.clone())
        .collect();
    assert!(remaining.contains(&d1), "active tab stays open");
    assert!(remaining.contains(&d3), "pinned tab stays open");
    assert!(!remaining.contains(&d2), "other tab closed");

    // Reopen Closed Tab returns the last closed tab.
    h.press_key(InputKey::Char('t'), command_shift_modifiers());
    h.paint();
    assert!(
        h.app().documents.iter().any(|document| document.key == d2),
        "Ctrl+Shift+T reopens the closed tab"
    );
}

#[test]
fn r2_find_unsaved_prompt_lists_records_without_a_tab() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r2-unsaved-items") else {
        eprintln!("skipping r2_find_unsaved_prompt_lists_records: test data is missing");
        return;
    };
    let before: BTreeSet<String> = project
        .tables
        .get("items")
        .into_iter()
        .flat_map(|items| items.keys().map(|key| key.as_str().to_owned()))
        .collect();
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::New,
        node_key: "table:items".to_owned(),
    }));
    h.paint();
    h.paint();
    let open = h.app().open.as_ref().expect("project open");
    let new_key = open
        .project
        .tables
        .get("items")
        .and_then(|items| {
            items
                .keys()
                .find(|key| !before.contains(key.as_str()))
                .cloned()
        })
        .expect("created item");
    let made_name = crate::display::record_name(&open.project, "items", &new_key);
    let made_doc = DocKey::Record {
        table: "items".to_owned(),
        key: new_key.clone(),
    };
    h.send(Msg::Dock(DockMsg::CloseRequested(made_doc.panel_id())));
    h.paint();
    h.paint();
    assert!(
        !h.app().documents.iter().any(|doc| doc.key == made_doc),
        "the created record's tab is closed, leaving the record unsaved with no tab"
    );
    let other = project
        .tables
        .get("items")
        .and_then(|items| items.keys().find(|key| **key != new_key).cloned())
        .expect("another item");
    let other_doc = m47_v1_open_record(&mut h, "items", &other);
    h.send(Msg::Editor(EditorMsg::Str {
        doc: other_doc.clone(),
        path: FieldPath::new("name"),
        value: "Tab With Edits".to_owned(),
        coalesce: false,
    }));
    h.paint();
    h.send(Msg::Menu(MenuMsg::CloseProject));
    h.paint();
    let visible: Vec<_> = h
        .widgets::<Label>()
        .into_iter()
        .filter(|label| h.widget_rect(*label).is_some())
        .collect();
    let labels: Vec<String> = visible
        .into_iter()
        .map(|label| h.ui()[label].caption().to_owned())
        .collect();
    let joined = labels.join("\n");
    assert!(
        joined.contains(&made_name),
        "prompt lists the created record without a tab ({made_name:?}): {joined:?}"
    );
    assert!(
        joined.contains("Tab With Edits"),
        "prompt also lists the dirty tab: {joined:?}"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    h.paint();
    assert!(h.app().open.is_some(), "Cancel keeps the project open");
}

#[test]
fn r2_find_ctrl_tab_previous_and_window_cycle_share_sequence() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r2-tab-cycle") else {
        eprintln!("skipping r2_find_ctrl_tab_previous: test data is missing");
        return;
    };
    let keys = m47_v1_sorted_keys(&project, "items");
    assert!(keys.len() >= 3);
    let d1 = m47_v1_open_record(&mut h, "items", &keys[0]);
    let d2 = m47_v1_open_record(&mut h, "items", &keys[1]);
    let d3 = m47_v1_open_record(&mut h, "items", &keys[2]);
    h.paint();
    let dock = h.app().dock;
    let id1 = d1.panel_id();
    let id2 = d2.panel_id();
    let id3 = d3.panel_id();
    assert_eq!(h.ui()[dock].active_document_id(), Some(id3.as_str()));
    let _ = id1;

    // Ctrl+Tab returns to the previous tab; releasing Ctrl ends the sequence.
    h.ui().focus(dock);
    h.key_down(InputKey::Control, Modifiers::CTRL);
    h.press_key(InputKey::Tab, Modifiers::CTRL);
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(id2.as_str()),
        "Ctrl+Tab goes to the previous tab"
    );
    h.key_up(InputKey::Control, Modifiers::NONE);
    h.press_key(InputKey::Tab, Modifiers::CTRL);
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(id3.as_str()),
        "after Ctrl is released, Ctrl+Tab returns to the previous tab again"
    );
    h.key_up(InputKey::Control, Modifiers::NONE);

    // Window > Next Document uses the same sequence code instead of swapping two tabs.
    h.send(Msg::Menu(MenuMsg::NextDocument));
    h.paint();
    assert_eq!(h.ui()[dock].active_document_id(), Some(id2.as_str()));
    h.send(Msg::Menu(MenuMsg::NextDocument));
    h.paint();
    assert_ne!(
        h.ui()[dock].active_document_id(),
        Some(id3.as_str()),
        "repeated Window > Next Document keeps walking the cycle"
    );
}

#[test]
fn r2_find_tab_context_menu_offers_tree_close_others_and_reopen() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r2-tab-menu") else {
        eprintln!("skipping r2_find_tab_context_menu: test data is missing");
        return;
    };
    let keys = m47_v1_sorted_keys(&project, "items");
    assert!(keys.len() >= 2);
    let d1 = m47_v1_open_record(&mut h, "items", &keys[0]);
    let _ = m47_v1_open_record(&mut h, "items", &keys[1]);
    h.paint();
    let dock = h.app().dock;
    let panel_id = d1.panel_id();
    let host_rect = h.widget_rect(dock).expect("dock host");
    let tab = h.ui()[dock].tab_rect(&panel_id).expect("first tab");
    let point = Point::new(
        host_rect.x + tab.x + tab.width / 2,
        host_rect.y + tab.y + tab.height / 2,
    );
    h.right_click(point);
    h.paint();
    let captions: Vec<String> = h
        .menu_items()
        .into_iter()
        .map(|(caption, _)| caption.replace('&', ""))
        .collect();
    for expected in [
        "Show in Project Tree",
        "Close",
        "Close Others",
        "Close All Documents",
        "Reopen Closed Tab",
    ] {
        assert!(
            captions.iter().any(|caption| caption == expected),
            "tab menu has {expected:?}: {captions:?}"
        );
    }
    m47_v1_close_menus(&mut h);
}

#[test]
fn r2_fix_close_bulk_prompt_lists_only_closed_tabs() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r2-fix-bulk-items") else {
        eprintln!("skipping r2_fix_close_bulk_prompt_lists_only_closed_tabs: test data is missing");
        return;
    };
    let keys = m47_v1_sorted_keys(&project, "items");
    assert!(keys.len() >= 3);
    let d1 = m47_v1_open_record(&mut h, "items", &keys[0]);
    let d2 = m47_v1_open_record(&mut h, "items", &keys[1]);
    let d3 = m47_v1_open_record(&mut h, "items", &keys[2]);
    for (doc, name) in [
        (&d1, "Target One"),
        (&d2, "Target Two"),
        (&d3, "Pinned Three"),
    ] {
        h.send(Msg::Editor(EditorMsg::Str {
            doc: doc.clone(),
            path: FieldPath::new("name"),
            value: name.to_owned(),
            coalesce: false,
        }));
    }
    h.paint();
    let (title1, title2, title3) = {
        let open = h.app().open.as_ref().expect("project open");
        (
            document_title(Some(&open.project), &d1),
            document_title(Some(&open.project), &d2),
            document_title(Some(&open.project), &d3),
        )
    };
    h.send(Msg::Document(DocumentMsg::Activate(d3.clone())));
    h.send(Msg::Menu(MenuMsg::PinTab));
    h.paint();

    // A dirty record without a tab also stays in the project on Close All.
    let before_keys: BTreeSet<String> = project
        .tables
        .get("items")
        .into_iter()
        .flat_map(|items| items.keys().map(|key| key.as_str().to_owned()))
        .collect();
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::New,
        node_key: "table:items".to_owned(),
    }));
    h.paint();
    h.paint();
    let (new_key, no_tab_title) = {
        let open = h.app().open.as_ref().expect("project open");
        let key = open
            .project
            .tables
            .get("items")
            .and_then(|items| items.keys().find(|key| !before_keys.contains(key.as_str())))
            .cloned()
            .expect("created item");
        let doc = DocKey::Record {
            table: "items".to_owned(),
            key: key.clone(),
        };
        (key, document_title(Some(&open.project), &doc))
    };
    let no_tab_doc = DocKey::Record {
        table: "items".to_owned(),
        key: new_key,
    };
    h.send(Msg::Dock(DockMsg::CloseRequested(no_tab_doc.panel_id())));
    h.paint();
    assert!(
        !h.app().documents.iter().any(|doc| doc.key == no_tab_doc),
        "created record tab is closed but its edit stays unsaved"
    );

    // Close All lists only the unpinned dirty tabs that Don't Save will revert.
    h.send(Msg::Document(DocumentMsg::Activate(d1.clone())));
    h.paint();
    h.send(Msg::Menu(MenuMsg::CloseAllDocuments));
    h.paint();
    let visible_labels: Vec<Handle<Label>> = h
        .widgets::<Label>()
        .into_iter()
        .filter(|label| h.widget_rect(*label).is_some())
        .collect();
    let labels: String = visible_labels
        .iter()
        .map(|label| h.ui()[*label].caption().to_owned())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        labels.contains(&title1),
        "Close All lists the dirty unpinned tab: {labels:?}"
    );
    assert!(
        labels.contains(&title2),
        "Close All lists every dirty target tab: {labels:?}"
    );
    assert!(
        !labels.contains(&title3),
        "pinned tab that stays open is not listed: {labels:?}"
    );
    assert!(
        !labels.contains(&no_tab_title),
        "record without a tab that stays in the project is not listed: {labels:?}"
    );
    let cancel = h
        .widgets::<Button<Msg>>()
        .into_iter()
        .find(|button| {
            h.widget_rect(*button).is_some()
                && h.ui()[*button].caption().replace('&', "") == "Cancel"
        })
        .expect("Cancel button");
    h.click_widget(cancel);
    h.paint();

    // Close Others keeps the active tab and the pinned tab, so only d2 is listed.
    h.send(Msg::Menu(MenuMsg::CloseOthers));
    h.paint();
    let visible_labels: Vec<Handle<Label>> = h
        .widgets::<Label>()
        .into_iter()
        .filter(|label| h.widget_rect(*label).is_some())
        .collect();
    let labels: String = visible_labels
        .iter()
        .map(|label| h.ui()[*label].caption().to_owned())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        labels.contains(&title2),
        "Close Others lists its dirty target: {labels:?}"
    );
    assert!(
        !labels.contains(&title1),
        "active tab that stays open is not listed: {labels:?}"
    );
    assert!(
        !labels.contains(&title3),
        "pinned tab that stays open is not listed: {labels:?}"
    );
    assert!(
        !labels.contains(&no_tab_title),
        "untabbed record is not thrown away by Close Others: {labels:?}"
    );
    let cancel = h
        .widgets::<Button<Msg>>()
        .into_iter()
        .find(|button| {
            h.widget_rect(*button).is_some()
                && h.ui()[*button].caption().replace('&', "") == "Cancel"
        })
        .expect("Cancel button");
    h.click_widget(cancel);
    h.paint();
    assert!(
        h.app().open.is_some(),
        "Cancel leaves the project open with its unsaved records"
    );
}

#[test]
fn saved_layout_sizes_are_limited_when_opening_in_a_smaller_window() {
    let temp = TempDir::new("saved-layout-smaller-window");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config directory");
    fs::create_dir_all(&project_dir).expect("create project directory");
    let mut project = Project::from_preset("0.3.x", "Saved Layout").expect("preset");
    let schema = project.schema("items").expect("items schema").clone();
    let mut record = eostudio_core::project::blank_record(&schema);
    record.insert("name".into(), Value::Str("Sword".into()));
    project.insert_record("items", Key::new("sword").expect("key"), record);
    project
        .save(&NativeFs, &project_dir.to_string_lossy())
        .expect("save small project");

    let hooks = TestHooks::set(Some(config.clone()), Some(project_dir.clone()));
    let mut large = Harness::<App>::new(1600, 900).expect("a GPU adapter");
    let large_form = large.app().form;
    {
        let __r = large.ui().form_rect(large_form).unwrap_or_default();
        large
            .ui()
            .set_form_bounds(large_form, __r.x, __r.y, 1600, 900)
    };
    wait_project(&mut large, &project_dir);
    let host = large.app().dock;
    let mut layout = large.ui()[host].layout();
    layout.sizes.left = 400;
    layout.sizes.bottom = 260;
    large.ui().apply_dock_layout(host, &layout);
    large.send(Msg::Dock(DockMsg::LayoutChanged));
    large.paint();
    assert_eq!(Settings::load().problems_dock_height, Some(260));
    drop(large);
    drop(hooks);

    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut small = Harness::<App>::new(900, 700).expect("a GPU adapter");
    let small_form = small.app().form;
    {
        let __r = small.ui().form_rect(small_form).unwrap_or_default();
        small
            .ui()
            .set_form_bounds(small_form, __r.x, __r.y, 900, 700)
    };
    wait_project(&mut small, &project_dir);
    small.paint();
    small.paint();
    let host = small.app().dock;
    let restored = small.ui()[host].layout();
    assert!(
        restored.sizes.left < 400,
        "saved left dock width is limited to the smaller window: {:?}",
        restored.sizes
    );
    assert!(
        restored.sizes.bottom < 260,
        "saved Problems height is limited to the smaller window: {:?}",
        restored.sizes
    );
    let host_rect = small.widget_rect(host).expect("dock host rect");
    assert!(
        host_rect.height - restored.sizes.bottom >= 420,
        "the document area keeps usable height: host={host_rect:?} sizes={:?}",
        restored.sizes
    );
}

fn r7_tab_point(h: &mut Harness<App>, doc: &DocKey) -> Point {
    let dock = h.app().dock;
    let host = h.widget_rect(dock).expect("dock host");
    let tab = h.ui()[dock]
        .tab_rect(&doc.panel_id())
        .expect("document tab");
    Point::new(
        host.x + tab.x + tab.width / 2,
        host.y + tab.y + tab.height / 2,
    )
}

fn r7_choose_menu_item(h: &mut Harness<App>, needle: &str) {
    let items = h.menu_items();
    let index = items
        .iter()
        .position(|(caption, enabled)| *enabled && caption.replace('&', "").contains(needle))
        .unwrap_or_else(|| panic!("menu item {needle} in {items:?}"));
    for _ in 0..=index {
        h.press_key(InputKey::Down, Modifiers::NONE);
    }
    h.press_key(InputKey::Enter, Modifiers::NONE);
    h.paint();
}

fn r7_tab_menu_captions(h: &mut Harness<App>) -> Vec<String> {
    h.menu_items()
        .into_iter()
        .map(|(caption, _)| caption.replace('&', ""))
        .collect()
}

#[test]
fn r7_tab_menu_pins_unpins_clicked_tab_and_remembers_it() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r7-tab-menu-pin") else {
        eprintln!(
            "skipping r7_tab_menu_pins_unpins_clicked_tab_and_remembers_it: test data is missing"
        );
        return;
    };
    let keys = m47_v1_sorted_keys(&project, "items");
    assert!(keys.len() >= 4, "four items for tabs");
    let d1 = m47_v1_open_record(&mut h, "items", &keys[0]);
    let d2 = m47_v1_open_record(&mut h, "items", &keys[1]);
    let d3 = m47_v1_open_record(&mut h, "items", &keys[2]);
    h.paint();
    let dock = h.app().dock;
    let id2 = d2.panel_id();
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(d3.panel_id().as_str())
    );

    // Right-click an inactive tab: the menu offers Pin Tab for THAT tab and does not
    // bring it to the front.
    let point = r7_tab_point(&mut h, &d2);
    h.right_click(point);
    h.paint();
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(d3.panel_id().as_str()),
        "opening the tab menu does not activate the clicked tab"
    );
    let captions = r7_tab_menu_captions(&mut h);
    assert!(
        captions.iter().any(|caption| caption == "Pin Tab"),
        "pinned=false tab offers Pin Tab: {captions:?}"
    );
    assert!(
        !captions.iter().any(|caption| caption == "Unpin Tab"),
        "pinned=false tab does not offer Unpin Tab: {captions:?}"
    );
    r7_choose_menu_item(&mut h, "Pin Tab");
    assert!(
        h.app()
            .documents
            .iter()
            .find(|document| document.key == d2)
            .is_some_and(|document| document.pinned),
        "the tab under the pointer was pinned"
    );
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(d3.panel_id().as_str()),
        "pinning from the tab menu does not bring the tab to the front"
    );
    assert_eq!(h.ui()[dock].is_panel_tab_pinned(&id2), Some(true));
    assert_eq!(
        h.ui()[dock].document_group_order(0)[0],
        id2.as_str(),
        "pinned tabs sort to the left"
    );
    let project_key = h
        .app()
        .current_project_key
        .clone()
        .expect("current project key");
    let workspace = h.app().settings.workspace_for(&project_key);
    assert!(
        workspace
            .pinned
            .contains(&crate::documents::encode_document_key(&d2)),
        "the pinned state is remembered with the open tabs: {:?}",
        workspace.pinned
    );
    assert!(
        h.ui()[dock].tab_close_rect(&id2).is_none() && h.ui()[dock].tab_pin_rect(&id2).is_some(),
        "a pinned tab shows a pin instead of the close x"
    );

    // The pinned tab's menu offers Unpin Tab and unpins only that tab.
    let point = r7_tab_point(&mut h, &d2);
    h.right_click(point);
    h.paint();
    let captions = r7_tab_menu_captions(&mut h);
    assert!(
        captions.iter().any(|caption| caption == "Unpin Tab"),
        "pinned tab offers Unpin Tab: {captions:?}"
    );
    assert!(
        !captions.iter().any(|caption| caption == "Pin Tab"),
        "pinned tab does not offer Pin Tab: {captions:?}"
    );
    r7_choose_menu_item(&mut h, "Unpin Tab");
    assert!(
        !h.app()
            .documents
            .iter()
            .find(|document| document.key == d2)
            .is_some_and(|document| document.pinned),
        "Unpin Tab unpinned the clicked tab"
    );
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(d3.panel_id().as_str()),
        "unpinning does not bring the tab to the front"
    );

    // Clicking the pin glyph on a pinned tab unpins it without activating it.
    let point = r7_tab_point(&mut h, &d2);
    h.right_click(point);
    h.paint();
    r7_choose_menu_item(&mut h, "Pin Tab");
    let host = h.widget_rect(dock).expect("dock host");
    let pin = h.ui()[dock]
        .tab_pin_rect(&id2)
        .expect("pinned tab pin rect");
    h.click(Point::new(
        host.x + pin.x + pin.width / 2,
        host.y + pin.y + pin.height / 2,
    ));
    h.paint();
    assert!(
        !h.app()
            .documents
            .iter()
            .find(|document| document.key == d2)
            .is_some_and(|document| document.pinned),
        "clicking the pin unpins the tab"
    );
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(d3.panel_id().as_str()),
        "clicking the pin does not activate the tab"
    );

    // Show in Project Tree acts on the clicked, inactive tab without activating it.
    let tree = h.app().project_tree;
    if let Some(root) = h.ui()[tree].find("table:items") {
        h.send(Msg::Tree(TreeMsg::Expand(root)));
        h.paint();
    }
    let point = r7_tab_point(&mut h, &d1);
    h.right_click(point);
    h.paint();
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(d3.panel_id().as_str())
    );
    r7_choose_menu_item(&mut h, "Show in Project Tree");
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(d3.panel_id().as_str()),
        "Show in Project Tree on the tab menu does not activate the tab"
    );
    let node = h.ui()[tree]
        .find(&format!("record:items:{}", keys[0].as_str()))
        .expect("clicked document tree node");
    assert!(
        h.ui()[tree].selected_rows().contains(&node),
        "Show in Project Tree selects the clicked tab's record"
    );

    // Close acts on the clicked tab, not the active one.
    let point = r7_tab_point(&mut h, &d1);
    h.right_click(point);
    h.paint();
    r7_choose_menu_item(&mut h, "Close");
    assert!(
        !h.app().documents.iter().any(|document| document.key == d1),
        "Close closed the clicked tab"
    );
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(d3.panel_id().as_str()),
        "Close on another tab leaves the active tab alone"
    );

    // Close Others keeps the clicked tab and pinned tabs, closing the rest.
    let d1 = m47_v1_open_record(&mut h, "items", &keys[0]);
    h.send(Msg::Document(DocumentMsg::Activate(d3.clone())));
    h.paint();
    h.send(Msg::Menu(MenuMsg::PinTab));
    h.paint();
    assert_eq!(h.ui()[dock].is_panel_tab_pinned(&d3.panel_id()), Some(true));
    let point = r7_tab_point(&mut h, &d1);
    h.right_click(point);
    h.paint();
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(d3.panel_id().as_str()),
        "opening the menu on the other group's tab leaves the active tab"
    );
    r7_choose_menu_item(&mut h, "Close Others");
    let remaining: Vec<DocKey> = h
        .app()
        .documents
        .iter()
        .map(|document| document.key.clone())
        .collect();
    assert!(remaining.contains(&d1), "clicked tab stays open");
    assert!(remaining.contains(&d3), "pinned tab stays open");
    assert!(!remaining.contains(&d2), "other unpinned tab closed");

    // Reopen Closed Tab reopens the last closed tab without activating the clicked tab.
    let point = r7_tab_point(&mut h, &d1);
    h.right_click(point);
    h.paint();
    r7_choose_menu_item(&mut h, "Reopen Closed Tab");
    assert!(
        h.app().documents.iter().any(|document| document.key == d2),
        "Reopen Closed Tab reopened the closed tab"
    );
    assert_ne!(
        h.ui()[dock].active_document_id(),
        Some(d1.panel_id().as_str()),
        "the clicked tab is not brought to the front"
    );
}

#[test]
fn r7_tab_menu_with_pinned_tab_screenshot_at_1024() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!(
            "skipping r7_tab_menu_with_pinned_tab_screenshot_at_1024: server test data is missing"
        );
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!(
            "skipping r7_tab_menu_with_pinned_tab_screenshot_at_1024: client test data is missing"
        );
        return;
    };
    let temp = TempDir::new("r7-tab-menu-shot");
    let config = temp.path.join("config-1024");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config directory");
    let project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
    wait_project(&mut h, &project_dir);
    let form = h.app().form;
    {
        let __r = h.ui().form_rect(form).unwrap_or_default();
        h.ui().set_form_bounds(form, __r.x, __r.y, 1020, 764)
    };
    h.paint();
    let keys = m47_v1_sorted_keys(&project, "items");
    assert!(keys.len() >= 3, "three items for tabs");
    let _d1 = m47_v1_open_record(&mut h, "items", &keys[0]);
    let d2 = m47_v1_open_record(&mut h, "items", &keys[1]);
    let d3 = m47_v1_open_record(&mut h, "items", &keys[2]);
    w2_settle_thumbs(&mut h);
    h.paint();

    // Pin the middle tab from its own menu so its pin glyph stays visible at the left,
    // then open the tab menu on another tab.
    let point = r7_tab_point(&mut h, &d2);
    h.right_click(point);
    h.paint();
    r7_choose_menu_item(&mut h, "Pin Tab");
    h.paint();
    let point = r7_tab_point(&mut h, &d3);
    h.right_click(point);
    h.paint();
    let captions = r7_tab_menu_captions(&mut h);
    assert!(
        captions.iter().any(|caption| caption == "Pin Tab"),
        "tab menu opens beside the pinned tab: {captions:?}"
    );
    save_app_screenshot(&mut h, "r7-tab-menu-pinned-1024.png");
    h.press_key(InputKey::Escape, Modifiers::NONE);
    h.paint();
}

fn r12_click_doc_tab(h: &mut Harness<App>, doc: &DocKey) {
    let dock = h.app().dock;
    let host = h.widget_rect(dock).expect("dock host");
    let tab = h.ui()[dock]
        .tab_rect(&doc.panel_id())
        .unwrap_or_else(|| panic!("tab for {doc:?} visible"));
    h.click(Point::new(
        host.x + tab.x + tab.width / 2,
        host.y + tab.y + tab.height / 2,
    ));
    h.paint();
}

#[test]
fn r12_schema_rebuild_keeps_tabs_order_active_pin_and_scroll_with_real_clicks() {
    let Some((mut h, _temp, _hooks, project)) =
        open_review_project("r12-schema-rebuild-docks", 900, 600)
    else {
        eprintln!("skipping r12 schema rebuild docks test: test data is missing");
        return;
    };
    let keys = m47_v1_sorted_keys(&project, "items");
    assert!(keys.len() >= 2, "two items for tabs");
    let d1 = m47_v1_open_record(&mut h, "items", &keys[0]);
    let d2 = m47_v1_open_record(&mut h, "items", &keys[1]);
    let schema_doc = DocKey::Schema("items".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(schema_doc.clone())));
    h.paint();
    h.paint();
    w2_settle_thumbs(&mut h);
    let dock = h.app().dock;

    // Click the second item tab and pin it from the menu; it sorts to the left.
    r12_click_doc_tab(&mut h, &d2);
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(d2.panel_id().as_str())
    );
    h.send(Msg::Menu(MenuMsg::PinTab));
    h.paint();
    assert_eq!(h.ui()[dock].is_panel_tab_pinned(&d2.panel_id()), Some(true));
    assert_eq!(
        h.ui()[dock]
            .document_group_order(0)
            .into_iter()
            .map(str::to_owned)
            .collect::<Vec<_>>(),
        vec![
            d2.panel_id(),
            d1.panel_id(),
            schema_doc.panel_id().as_str().to_owned()
        ]
    );

    // Click the first item tab, select Stats and scroll the record form.
    r12_click_doc_tab(&mut h, &d1);
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(d1.panel_id().as_str())
    );
    select_doc_tab(&mut h, &d1, "Stats");
    h.paint();
    let scroll = w2_editor(&h, &d1).scroll;
    h.ui()[scroll].set_scroll_position(Point::new(0, 40));
    h.paint();
    let before_scroll = h.ui()[scroll].scroll_position();
    assert!(
        before_scroll.y > 0,
        "item Stats form is scrollable: {before_scroll:?}"
    );
    let before_order: Vec<String> = h.ui()[dock]
        .document_group_order(0)
        .into_iter()
        .map(str::to_owned)
        .collect();
    assert_eq!(
        before_order,
        vec![
            d2.panel_id(),
            d1.panel_id(),
            schema_doc.panel_id().as_str().to_owned()
        ]
    );

    // A schema change rebuilds the open item editors.
    h.send(Msg::Schema(crate::msg::SchemaMsg::AddField {
        doc: schema_doc.clone(),
        name: Some("r12_extra".to_owned()),
    }));
    h.paint();
    h.paint();

    assert_eq!(
        h.ui()[dock]
            .document_group_order(0)
            .into_iter()
            .map(str::to_owned)
            .collect::<Vec<_>>(),
        vec![
            d2.panel_id(),
            d1.panel_id(),
            schema_doc.panel_id().as_str().to_owned()
        ],
        "tab order survives the schema rebuild"
    );
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(d1.panel_id().as_str()),
        "active tab stays active"
    );
    assert!(
        h.app()
            .documents
            .iter()
            .find(|document| document.key == d2)
            .is_some_and(|document| document.pinned)
    );
    assert_eq!(
        h.ui()[dock].is_panel_tab_pinned(&d2.panel_id()),
        Some(true),
        "pinned tab stays pinned"
    );
    let editor = w2_editor(&h, &d1);
    assert_eq!(editor.active_tab_caption(), "Stats");
    assert!(
        editor
            .fields
            .contains_key(&eostudio_core::edit::FieldPath::new("r12_extra")),
        "rebuilt form has the new schema field"
    );
    assert_eq!(
        h.ui()[editor.scroll].scroll_position(),
        before_scroll,
        "scroll position survives the schema rebuild"
    );

    // Real clicks still switch tabs after the rebuild, and return to the same scroll.
    r12_click_doc_tab(&mut h, &schema_doc);
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(schema_doc.panel_id().as_str())
    );
    r12_click_doc_tab(&mut h, &d2);
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(d2.panel_id().as_str())
    );
    r12_click_doc_tab(&mut h, &d1);
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(d1.panel_id().as_str())
    );
    let editor = w2_editor(&h, &d1);
    assert_eq!(
        h.ui()[editor.scroll].scroll_position(),
        before_scroll,
        "scroll position returns with the tab"
    );
}
