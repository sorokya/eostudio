//! Keyboard and focus regression tests (UX audit U1/U2/U3/U4/U19).

use super::harness::*;

use bevel::{
    CheckBox, ComboBox, Edit, LinkLabel, ListBox, ListView, Memo, PageControl, PropertyGrid,
    RadioButton, SpinEdit, TabControl, TreeView,
};

fn focused_name(h: &mut Harness<App>) -> String {
    let Some(id) = h.ui().focused() else {
        return "(no focus)".to_owned();
    };
    macro_rules! probe {
        ($ty:ty, $label:expr) => {{
            for handle in h.widgets::<$ty>() {
                if handle.id() == id {
                    let name = h.accessible(handle).map(|a| a.name).unwrap_or_default();
                    return if name.is_empty() {
                        format!("{} (unnamed)", $label)
                    } else {
                        name
                    };
                }
            }
        }};
    }
    probe!(Edit<Msg>, "Edit");
    probe!(Button<Msg>, "Button");
    probe!(CheckBox<Msg>, "CheckBox");
    probe!(RadioButton<Msg>, "RadioButton");
    probe!(ComboBox<Msg>, "ComboBox");
    probe!(SpinEdit<Msg>, "SpinEdit");
    probe!(ListView<Msg>, "ListView");
    probe!(ListBox<Msg>, "ListBox");
    probe!(TreeView<Msg>, "TreeView");
    probe!(Grid<Msg>, "Grid");
    probe!(Memo<Msg>, "Memo");
    probe!(TabControl<Msg>, "TabControl");
    probe!(PageControl<Msg>, "PageControl");
    probe!(LinkLabel<Msg>, "LinkLabel");
    probe!(bevel::TrackBar<Msg>, "TrackBar");
    probe!(bevel::Viewport<Msg, eostudio_render::gpu::SceneViewport>, "Viewport");
    probe!(Canvas<Msg>, "Canvas");
    probe!(PropertyGrid<Msg>, "PropertyGrid");
    format!("unmapped {id:?}")
}

/// Every Tab stop in the focused pane, starting with the currently focused control
/// and ending before the cycle repeats.
fn focus_cycle(h: &mut Harness<App>, limit: usize) -> Vec<String> {
    let _ = h.render();
    let start = h.ui().focused();
    let mut names = vec![focused_name(h)];
    for _ in 0..limit {
        h.press_key(InputKey::Tab, Modifiers::NONE);
        let _ = h.render();
        let id = h.ui().focused();
        if id == start && names.len() > 1 {
            break;
        }
        names.push(focused_name(h));
        if id.is_none() {
            break;
        }
    }
    names
}

fn settle(h: &mut Harness<App>) {
    let _ = h.render();
    let _ = h.render();
}

#[test]
fn start_page_tab_order_reaches_actions_and_recent_projects() {
    let temp = TempDir::new("ux-keys-start");
    let config = temp.path.join("config");
    let recent = temp.path.join("demo_project");
    fs::create_dir_all(&config).expect("config dir");
    fs::create_dir_all(&recent).expect("recent project dir");
    fs::write(recent.join("eostudio.toml"), "name = \"Demo Project\"\n").expect("manifest");
    fs::write(
        config.join("settings.toml"),
        format!(
            "recent_projects = [\"{}\"]\nreopen_last_project = false\n",
            recent.to_string_lossy().escape_default()
        ),
    )
    .expect("settings");
    let _hooks = TestHooks::set(Some(config), None);
    let mut h = Harness::<App>::new(1024, 768).expect("GPU adapter");
    settle(&mut h);

    let names = focus_cycle(&mut h, 16);
    assert_eq!(
        &names[..3],
        [
            "New Project\u{2026}",
            "Open Project\u{2026}",
            "Import\u{2026}"
        ],
        "start page Tab reaches the primary actions first: {names:?}"
    );
    assert!(
        names.iter().any(|name| name.contains("Demo Project")),
        "start page Tab reaches the recent project list: {names:?}"
    );
    for forbidden in [
        "Filter records, maps and files",
        "Project tree",
        "Errors (0)",
        "Warnings (0)",
        "Info (0)",
    ] {
        assert!(
            !names.iter().any(|name| name == forbidden),
            "start page Tab must not visit hidden shell controls ({forbidden}): {names:?}"
        );
    }
    save_app_screenshot(&mut h, "ux-keys-start-tab.png");
}

#[test]
fn open_project_dialog_tab_sequence() {
    let temp = TempDir::new("ux-keys-dialog");
    let config = temp.path.join("config");
    fs::create_dir_all(&config).expect("config dir");
    let _hooks = TestHooks::set(Some(config), None);
    let mut h = Harness::<App>::new(1024, 768).expect("GPU adapter");
    settle(&mut h);
    h.send(Msg::Menu(MenuMsg::OpenProject));
    settle(&mut h);
    let names = focus_cycle(&mut h, 12);
    assert_eq!(
        names,
        [
            "Project folder",
            "Browse\u{2026}",
            "Recent Projects",
            "OK",
            "Cancel",
        ],
        "Open Project dialog Tab order follows visual order"
    );
}

#[test]
fn start_and_grid_tab_leave_the_widget_and_stay_in_the_document() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("ux-keys-grid") else {
        eprintln!("skipping start_and_grid_tab_leave_the_widget: test data is missing");
        return;
    };
    settle(&mut h);

    // Client strings grid: arrows move cells, Tab leaves the grid for the toolbar.
    let strings_key = project
        .client_files
        .keys()
        .find(|relative| relative.starts_with("strings/") && relative.ends_with(".toml"))
        .cloned()
        .expect("strings file");
    let doc_key = DocKey::Text(strings_key);
    h.send(Msg::Document(DocumentMsg::Open(doc_key.clone())));
    settle(&mut h);
    let grid = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc_key)
        .and_then(|document| document.strings.as_ref())
        .map(|strings| strings.grid)
        .expect("strings grid");
    h.ui().focus(grid);
    settle(&mut h);
    h.press_key(InputKey::Right, Modifiers::NONE);
    let _ = h.render();
    h.press_key(InputKey::Down, Modifiers::NONE);
    let _ = h.render();
    assert!(
        h.ui()[grid].caret().is_some(),
        "arrow keys keep a focused cell in the grid"
    );
    h.press_key(InputKey::Tab, Modifiers::NONE);
    let _ = h.render();
    let after_tab = h.ui().focused();
    assert_ne!(
        after_tab,
        Some(grid.id()),
        "Tab leaves the client strings grid"
    );
    let name = focused_name(&mut h);
    assert!(
        !name.contains("unnamed") && !name.starts_with("unmapped"),
        "the control after the grid has an accessible name: {name:?}"
    );
    assert!(
        !matches!(name.as_str(), "Project tree" | "Problems"),
        "Tab stays inside the active document pane, not the shell: {name:?}"
    );
    m47_v1_close_all_docs(&mut h);

    // Schema editor Fields grid: Tab reaches the detail editor instead of walking cells.
    let schema_doc = DocKey::Schema("items".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(schema_doc.clone())));
    settle(&mut h);
    let fields_grid = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == schema_doc)
        .and_then(|document| document.schema_doc.as_ref())
        .map(|schema| schema.fields_grid)
        .expect("schema fields grid");
    h.ui().focus(fields_grid);
    settle(&mut h);
    let before = h.ui()[fields_grid].caret();
    h.press_key(InputKey::Tab, Modifiers::NONE);
    let _ = h.render();
    let after = h.ui().focused();
    assert_ne!(
        after,
        Some(fields_grid.id()),
        "Tab leaves the schema Fields grid"
    );
    assert_eq!(
        h.ui()[fields_grid].caret(),
        before,
        "Tab does not move the grid's focused cell"
    );
    let name = focused_name(&mut h);
    assert!(
        !matches!(
            name.as_str(),
            "Project tree" | "Problems" | "Filter records, maps and files"
        ),
        "Tab stays inside the schema document: {name:?}"
    );
}

#[test]
fn record_editor_tab_order_and_accessible_names() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("ux-keys-record") else {
        eprintln!("skipping record_editor_tab_order_and_accessible_names: test data is missing");
        return;
    };
    let class_key = m47_v1_sorted_keys(&project, "classes")
        .into_iter()
        .next()
        .expect("class");
    m47_v1_open_record(&mut h, "classes", &class_key);
    w2_settle_thumbs(&mut h);
    settle(&mut h);
    // Focus the first header field (the editor's default field focus) before cycling.
    let name_edit = h
        .app()
        .documents
        .iter()
        .find_map(|document| document.editor.as_ref())
        .and_then(|editor| {
            editor
                .fields
                .iter()
                .find_map(|(path, binding)| match (path.as_str(), binding) {
                    ("name", FieldBinding::Str { widget }) => Some(*widget),
                    _ => None,
                })
        })
        .expect("class name edit");
    h.ui().focus(name_edit);
    let names = focus_cycle(&mut h, 64);
    let prefix = [
        "Name",
        "Record tabs",
        "Parent class",
        "Parent class picker",
        "Stat group",
        "STR",
        "INT",
        "WIS",
        "AGI",
        "CON",
        "CHA",
        "Toggle help",
    ];
    assert_eq!(
        &names[..prefix.len()],
        prefix,
        "class editor Tab order follows visual order"
    );
    for name in &names {
        assert!(
            !name.is_empty() && !name.contains("unnamed") && !name.starts_with("unmapped"),
            "every stop has an accessible name: {name:?}"
        );
        assert!(
            !matches!(
                name.as_str(),
                "Filter records, maps and files"
                    | "Project tree"
                    | "Problems"
                    | "Find results"
                    | "Changed files"
                    | "Output"
            ),
            "record editor Tab stays inside the document pane: {names:?}"
        );
    }
    m47_v1_close_all_docs(&mut h);

    // Item editor: reference pickers, combos, spins and list grids are named.
    let item_key = m46_item_for_screenshot(&project);
    m47_v1_open_record(&mut h, "items", &item_key);
    w2_settle_thumbs(&mut h);
    settle(&mut h);
    let names = focus_cycle(&mut h, 96);
    for expected in [
        "Subtype",
        "Special",
        "Inventory size",
        "Level requirement",
        "Class requirement",
        "Class requirement picker",
        "Name",
        "Graphic",
    ] {
        assert!(
            names.iter().any(|name| name == expected),
            "item editor exposes the accessible name {expected:?}: {names:?}"
        );
    }
    let canvas = names
        .iter()
        .position(|name| name == "Class requirement")
        .expect("Class requirement focus stop");
    assert_eq!(
        names.get(canvas + 1).map(String::as_str),
        Some("Class requirement picker"),
        "a RefField's focus shim and picker stay adjacent in Tab order: {names:?}"
    );
    m47_v1_close_all_docs(&mut h);

    // Shop editor grid: Tab reaches the Trades grid, where entry mode walks
    // cells. Esc leaves the grid (or Esc twice closes the cell editor then
    // leaves), so Tab can reach the Add button and Shift+Tab returns to grid.
    let shop_key = u1_find_shop_with_trades_and_crafts(&project)
        .map(|(key, _)| key)
        .or_else(|| m47_v1_sorted_keys(&project, "shops").first().cloned())
        .expect("shop");
    m47_v1_open_record(&mut h, "shops", &shop_key);
    w2_settle_thumbs(&mut h);
    settle(&mut h);
    let trades_grid = {
        let editor = h
            .app()
            .documents
            .iter()
            .find_map(|document| document.editor.as_ref())
            .expect("shop editor");
        editor
            .grids
            .get(&FieldPath::new("trades"))
            .expect("trades grid")
            .grid
    };
    assert!(
        h.ui()[trades_grid].rows() > 0,
        "the shop fixture has trade rows for the open-editor case"
    );
    let mut tabs = 0;
    while focused_name(&mut h) != "Trades" && tabs < 140 {
        h.press_key(InputKey::Tab, Modifiers::NONE);
        settle(&mut h);
        tabs += 1;
    }
    assert_eq!(
        focused_name(&mut h),
        "Trades",
        "Tab reaches the Trades grid (stopped after {tabs} tabs)"
    );
    // Esc on the focused grid leaves it without an open cell editor.
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);
    assert_ne!(focused_name(&mut h), "Trades", "Esc leaves the Trades grid");
    let mut tabs_to_add = 0;
    while focused_name(&mut h) != "Add" && tabs_to_add < 12 {
        h.press_key(InputKey::Tab, Modifiers::NONE);
        settle(&mut h);
        tabs_to_add += 1;
    }
    assert_eq!(
        focused_name(&mut h),
        "Add",
        "Tab reaches the Add button after leaving the grid"
    );
    h.press_key(InputKey::Tab, Modifiers::SHIFT);
    settle(&mut h);
    assert_eq!(
        focused_name(&mut h),
        "Trades",
        "Shift+Tab from Add returns to the Trades grid"
    );
    // With a cell editor open, the first Esc only closes it; the second Esc
    // leaves the grid, and Tab/Shift+Tab still walk past/back to it. The first
    // trades column is a reference picker, so step to the text Buy price cell.
    h.press_key(InputKey::Right, Modifiers::NONE);
    settle(&mut h);
    h.press_key(InputKey::F(2), Modifiers::NONE);
    settle(&mut h);
    assert!(
        h.ui()[trades_grid].editing().is_some(),
        "F2 opens the focused grid cell editor"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);
    assert!(h.ui()[trades_grid].editing().is_none());
    assert_eq!(
        focused_name(&mut h),
        "Trades",
        "the first Esc only closes the cell editor"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);
    assert_ne!(
        focused_name(&mut h),
        "Trades",
        "the second Esc leaves the grid"
    );
    let mut tabs_to_add = 0;
    while focused_name(&mut h) != "Add" && tabs_to_add < 12 {
        h.press_key(InputKey::Tab, Modifiers::NONE);
        settle(&mut h);
        tabs_to_add += 1;
    }
    assert_eq!(
        focused_name(&mut h),
        "Add",
        "Tab reaches Add after leaving an open cell editor"
    );
    h.press_key(InputKey::Tab, Modifiers::SHIFT);
    settle(&mut h);
    assert_eq!(
        focused_name(&mut h),
        "Trades",
        "Shift+Tab from Add returns to the grid again"
    );
}

#[test]
fn f6_cycles_focus_between_panes_and_shift_f6_reverses() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("ux-keys-f6") else {
        eprintln!("skipping f6_cycles_focus_between_panes: test data is missing");
        return;
    };
    let map_key = project.map_documents.keys().next().cloned().expect("map");
    let doc_key = m47_v1_open_map(&mut h, &map_key);
    w2_settle_thumbs(&mut h);
    settle(&mut h);
    // Reactivate the document so focus_document places focus on the map viewport.
    h.send(Msg::Document(DocumentMsg::Open(doc_key.clone())));
    settle(&mut h);
    assert_eq!(
        focused_name(&mut h),
        "Map view",
        "opening a map focuses its viewport"
    );

    let mut visited = vec![focused_name(&mut h)];
    for _ in 0..24 {
        h.press_key(InputKey::F(6), Modifiers::NONE);
        settle(&mut h);
        let name = focused_name(&mut h);
        if name == "Map view" && visited.len() > 1 {
            break;
        }
        if visited.last() != Some(&name) {
            visited.push(name);
        }
    }
    assert!(
        visited.len() >= 4,
        "F6 visits the document area, Project tree, right dock and bottom dock: {visited:?}"
    );
    assert!(
        visited
            .iter()
            .any(|name| name == "Project tree" || name == "Filter records, maps and files"),
        "F6 reaches the Project pane: {visited:?}"
    );
    assert!(
        visited
            .iter()
            .any(|name| name.contains("Problems") || name.contains("Errors")),
        "F6 reaches the bottom dock: {visited:?}"
    );
    assert!(
        visited.iter().any(|name| name == "Ground"
            || name == "Palette / Properties"
            || name == "Entity List"
            || name == "Map Properties"
            || name == "Graphics"
            || name == "Recent tiles"
            || name.contains("Layer")
            || name.contains("Tile")),
        "F6 reaches the map right dock: {visited:?}"
    );
    for name in &visited {
        assert!(
            !name.contains("unnamed") && !name.starts_with("unmapped") && name != "(no focus)",
            "every pane focus has an accessible name: {visited:?}"
        );
    }

    // Shift+F6 reverses to the previous pane's first control, and F6 returns to the map.
    // The minimap pane has no focusable control (its canvas is not a Tab stop), so a pass
    // over that pane leaves the focus where it was and one more press reaches the next pane.
    let previous = visited[visited.len() - 1].clone();
    h.press_key(InputKey::F(6), Modifiers::SHIFT);
    settle(&mut h);
    if focused_name(&mut h) != previous {
        assert_eq!(
            focused_name(&mut h),
            "Map view",
            "Shift+F6 lands on the minimap pane without a focusable control: {visited:?}"
        );
        h.press_key(InputKey::F(6), Modifiers::SHIFT);
        settle(&mut h);
    }
    assert_eq!(
        focused_name(&mut h),
        previous,
        "Shift+F6 moves back to the previous pane: {visited:?}"
    );
    h.press_key(InputKey::F(6), Modifiers::NONE);
    settle(&mut h);
    if focused_name(&mut h) != "Map view" {
        h.press_key(InputKey::F(6), Modifiers::NONE);
        settle(&mut h);
    }
    assert_eq!(
        focused_name(&mut h),
        "Map view",
        "F6 returns to the document"
    );
}

#[test]
fn focus_cues_show_on_ref_fields_viewports_and_graphics_grid() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("ux-keys-cues") else {
        eprintln!("skipping focus_cues_show_on_ref_fields: test data is missing");
        return;
    };

    // Item editor: focus a RefField shim Canvas and capture the focus rectangle.
    let item_key = m46_item_for_screenshot(&project);
    let doc = m47_v1_open_record(&mut h, "items", &item_key);
    w2_settle_thumbs(&mut h);
    settle(&mut h);
    let ref_focus = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .and_then(|editor| editor.fields.get(&FieldPath::new("class_requirement")))
        .and_then(|binding| match binding {
            FieldBinding::Ref { field } => Some(field.focus),
            _ => None,
        });
    if let Some(focus) = ref_focus {
        h.ui().focus(focus);
    } else {
        // Fall back to the first reference field in the editor.
        let focus = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.editor.as_ref())
            .and_then(|editor| {
                editor.fields.values().find_map(|binding| match binding {
                    FieldBinding::Ref { field } => Some(field.focus),
                    _ => None,
                })
            })
            .expect("a reference field");
        h.ui().focus(focus);
    }
    h.ui().set_keyboard_cues(bevel::KeyboardCues::Always);
    let _ = h.render();
    let focus_name = focused_name(&mut h);
    assert_eq!(focus_name, "Class requirement");
    save_app_screenshot(&mut h, "ux-keys-ref-field-focus.png");
    m47_v1_close_all_docs(&mut h);

    // Map viewport focus cue.
    let map_key = project.map_documents.keys().next().cloned().expect("map");
    let map_doc_key = m47_v1_open_map(&mut h, &map_key);
    w2_settle_thumbs(&mut h);
    settle(&mut h);
    h.send(Msg::Document(DocumentMsg::Open(map_doc_key.clone())));
    settle(&mut h);
    assert_eq!(focused_name(&mut h), "Map view");
    let viewport = m47_v1_map_doc(&h, &map_doc_key)
        .expect("map document")
        .viewport;
    h.ui().focus(viewport);
    let _ = h.render();
    assert_eq!(focused_name(&mut h), "Map view");
    save_app_screenshot(&mut h, "ux-keys-map-view-focus.png");
    // Tab from the map view reaches the layer list, with its own focus cue.
    h.press_key(InputKey::Tab, Modifiers::NONE);
    let _ = h.render();
    assert_eq!(focused_name(&mut h), "Layers");
    save_app_screenshot(&mut h, "ux-keys-map-layer-focus.png");
    h.press_key(InputKey::Tab, Modifiers::NONE);
    let _ = h.render();
    assert_eq!(focused_name(&mut h), "Specs opacity");
    h.press_key(InputKey::Tab, Modifiers::NONE);
    let _ = h.render();
    assert_eq!(focused_name(&mut h), "Markers opacity");
    h.press_key(InputKey::Tab, Modifiers::NONE);
    let _ = h.render();
    assert_eq!(focused_name(&mut h), "Map view");
    m47_v1_close_all_docs(&mut h);

    // Graphics library grid focus cue.
    let gfx_file = if project.graphics.files.contains_key("gfx021") {
        "gfx021".to_owned()
    } else {
        project
            .graphics
            .files
            .keys()
            .next()
            .cloned()
            .expect("gfx file")
    };
    let gfx_doc = m47_v1_open_gfx(&mut h, &gfx_file);
    w2_settle_thumbs(&mut h);
    settle(&mut h);
    let gfx_list = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == gfx_doc)
        .and_then(|document| document.gfx.as_ref())
        .map(|gfx| gfx.list)
        .expect("gfx list");
    h.ui().focus(gfx_list);
    h.press_key(InputKey::Tab, Modifiers::NONE);
    let _ = h.render();
    h.ui().focus(gfx_list);
    let _ = h.render();
    assert_eq!(focused_name(&mut h), "Graphics");
    save_app_screenshot(&mut h, "ux-keys-graphics-grid-focus.png");
    m47_v1_close_all_docs(&mut h);

    // Quest state graph focus cue (make the graph tab active and focus the canvas).
    let Some((quest_key, _)) = project
        .quests
        .iter()
        .next()
        .map(|(key, q)| (key.clone(), q))
    else {
        eprintln!("skipping quest graph focus cue: no quests in the test project");
        return;
    };
    let quest_doc = DocKey::Quest(quest_key);
    h.send(Msg::Document(DocumentMsg::Open(quest_doc.clone())));
    settle(&mut h);
    {
        h.send(Msg::Quest(crate::msg::QuestMsg::TabSelected {
            doc: quest_doc.clone(),
            index: 1,
        }));
        for _ in 0..100 {
            let _ = h.render();
            let ready = h
                .app()
                .documents
                .iter()
                .find(|document| document.key == quest_doc)
                .and_then(|document| document.quest.as_ref())
                .is_some_and(|quest| quest.graph_fitted && quest.graph_size.0 > 100);
            if ready {
                break;
            }
            let _ = h.wait_for_message(Duration::from_millis(10));
        }
        let canvas = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == quest_doc)
            .and_then(|document| document.quest.as_ref())
            .map(|quest| quest.graph_canvas)
            .expect("quest graph canvas");
        h.ui().focus(canvas);
        let _ = h.render();
        assert_eq!(focused_name(&mut h), "Quest state graph");
        save_app_screenshot(&mut h, "ux-keys-quest-graph-focus.png");
    }
}

#[test]
fn ctrl_tab_switches_documents_from_inside_a_page_control() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("ux-keys-ctrltab") else {
        eprintln!("skipping ctrl_tab_switches_documents: test data is missing");
        return;
    };
    let class_key = m47_v1_sorted_keys(&project, "classes")
        .into_iter()
        .next()
        .expect("class");
    let class_doc = m47_v1_open_record(&mut h, "classes", &class_key);
    let item_key = m46_item_for_screenshot(&project);
    let item_doc = m47_v1_open_record(&mut h, "items", &item_key);
    w2_settle_thumbs(&mut h);
    settle(&mut h);
    let (body_field_path, body_binding, field_name) = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == item_doc)
        .and_then(|document| document.editor.as_ref())
        .and_then(|editor| {
            editor.fields.iter().find_map(|(path, binding)| {
                if editor.field_tabs.get(path) != Some(&editor.active_tab) {
                    return None;
                }
                let label = editor
                    .field_meta
                    .get(path)
                    .map(|meta| meta.label.clone())
                    .unwrap_or_default();
                Some((path.clone(), binding.clone(), label))
            })
        })
        .expect("a field in an item tab");
    match &body_binding {
        FieldBinding::IntSpin { widget } => h.ui().focus(*widget),
        FieldBinding::IntEdit { widget } => h.ui().focus(*widget),
        FieldBinding::Str { widget } => h.ui().focus(*widget),
        FieldBinding::Bool { widget } | FieldBinding::Checkbox { widget } => h.ui().focus(*widget),
        FieldBinding::Enum { widget, .. } | FieldBinding::Choice { widget, .. } => {
            h.ui().focus(*widget)
        }
        FieldBinding::Ref { field } => h.ui().focus(field.focus),
    }
    let _ = &body_field_path;
    settle(&mut h);
    assert_eq!(focused_name(&mut h), field_name);
    h.press_key(InputKey::Tab, Modifiers::CTRL);
    settle(&mut h);
    let dock = h.app().dock;
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(class_doc.panel_id().as_str()),
        "Ctrl+Tab switches documents from inside a tab page"
    );
    assert_eq!(
        focused_name(&mut h),
        "Name",
        "the newly active document gets focus"
    );
}

#[test]
fn map_layer_list_keyboard_moves_active_layer_and_toggles_visibility() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("ux-keys-map-layers") else {
        eprintln!("skipping map_layer_list_keyboard: test data is missing");
        return;
    };
    let map_key = find_map_with_ground(&project)
        .or_else(|| find_town_map(&project))
        .unwrap_or_else(|| project.map_documents.keys().next().cloned().expect("map"));
    let doc_key = m47_v1_open_map(&mut h, &map_key);
    w2_settle_thumbs(&mut h);
    settle(&mut h);
    h.send(Msg::Document(DocumentMsg::Open(doc_key.clone())));
    settle(&mut h);
    assert_eq!(focused_name(&mut h), "Map view");
    h.press_key(InputKey::Tab, Modifiers::NONE);
    settle(&mut h);
    assert_eq!(focused_name(&mut h), "Layers", "Tab reaches the layer list");
    let (canvas, entries) = {
        let map = m47_v1_map_doc(&h, &doc_key).expect("map document");
        let layers = map.layers_ui.as_ref().expect("layer list");
        (layers.canvas, map.layer_entries.clone())
    };
    let accessible = h.accessible(canvas).expect("layer canvas accessible");
    assert_eq!(accessible.name, "Layers");
    assert!(
        accessible
            .description
            .as_deref()
            .is_some_and(|hint| hint.contains("Up and Down") && hint.contains("Space")),
        "layer list description explains the keys: {:?}",
        accessible.description
    );

    // Down and End move through schema order like a click; Home returns to the first row.
    h.press_key(InputKey::Down, Modifiers::NONE);
    settle(&mut h);
    assert_eq!(
        m47_v1_map_doc(&h, &doc_key).unwrap().edit.active_layer,
        entries[1].id,
        "Down selects the next schema layer"
    );
    h.press_key(InputKey::End, Modifiers::NONE);
    settle(&mut h);
    assert_eq!(
        m47_v1_map_doc(&h, &doc_key).unwrap().edit.active_layer,
        entries.last().unwrap().id,
        "End selects the last schema layer"
    );
    h.press_key(InputKey::Home, Modifiers::NONE);
    settle(&mut h);
    assert_eq!(
        m47_v1_map_doc(&h, &doc_key).unwrap().edit.active_layer,
        entries[0].id,
        "Home selects the first schema layer"
    );

    // Space toggles the active row's visibility eye, and the list highlight stays put.
    let active = entries[0].id.clone();
    h.press_key(InputKey::Space, Modifiers::NONE);
    settle(&mut h);
    {
        let map = m47_v1_map_doc(&h, &doc_key).unwrap();
        assert!(
            !crate::map_edit::layers::is_visible(map, &active),
            "Space hides the active layer"
        );
        assert!(
            !map.layers_ui.as_ref().unwrap().row_visible(0),
            "the eye state updates in the list"
        );
        assert_eq!(map.edit.active_layer, active);
    }
    h.press_key(InputKey::Space, Modifiers::NONE);
    settle(&mut h);
    assert!(
        crate::map_edit::layers::is_visible(m47_v1_map_doc(&h, &doc_key).unwrap(), &active),
        "Space shows the active layer again"
    );

    // Tab visits the opacity sliders and then leaves the canvas instead of
    // trapping focus.
    h.press_key(InputKey::Tab, Modifiers::NONE);
    settle(&mut h);
    assert_eq!(focused_name(&mut h), "Specs opacity");
    h.press_key(InputKey::Tab, Modifiers::NONE);
    settle(&mut h);
    assert_eq!(focused_name(&mut h), "Markers opacity");
    h.press_key(InputKey::Tab, Modifiers::NONE);
    settle(&mut h);
    assert_eq!(focused_name(&mut h), "Map view");
    assert_ne!(h.ui().focused(), Some(canvas.id()));

    // Tool shortcuts work while the layer list has focus.
    h.ui().focus(canvas);
    settle(&mut h);
    h.press_key(InputKey::Char('e'), Modifiers::NONE);
    settle(&mut h);
    assert_eq!(
        m47_v1_map_doc(&h, &doc_key).unwrap().edit.tool,
        crate::map_edit::tools::Tool::Eraser,
        "E switches to Eraser from the layer list"
    );
    h.press_key(InputKey::Char('s'), Modifiers::NONE);
    settle(&mut h);
    assert_eq!(
        m47_v1_map_doc(&h, &doc_key).unwrap().edit.tool,
        crate::map_edit::tools::Tool::Select,
        "S switches to Select from the layer list"
    );
    h.press_key(InputKey::Char('b'), Modifiers::NONE);
    settle(&mut h);
    assert_eq!(
        m47_v1_map_doc(&h, &doc_key).unwrap().edit.tool,
        crate::map_edit::tools::Tool::Brush
    );
}

#[test]
fn map_palette_tile_and_spec_grids_use_arrow_keys_and_scroll_selection_into_view() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("ux-keys-map-palette") else {
        eprintln!("skipping map_palette_tile_and_spec_grids: test data is missing");
        return;
    };
    let map_key = find_map_with_ground(&project)
        .or_else(|| find_town_map(&project))
        .unwrap_or_else(|| project.map_documents.keys().next().cloned().expect("map"));
    let doc_key = m47_v1_open_map(&mut h, &map_key);
    w2_settle_thumbs(&mut h);
    settle(&mut h);
    let schema = project.map_schema().expect("maps schema").clone();
    let map_schema = schema.map.as_ref().expect("map schema").clone();
    let ground_def = map_schema
        .graphic_layers
        .iter()
        .find(|layer| layer.key == "ground")
        .or_else(|| map_schema.graphic_layers.first())
        .cloned()
        .expect("graphic layer");
    send_key_map_edit(
        &mut h,
        &doc_key,
        crate::map_edit::MapEditMsg::SetActiveLayer(crate::map_edit::layers::LayerId::Graphic(
            ground_def.key.clone(),
        )),
    );
    w2_settle_thumbs(&mut h);
    settle(&mut h);
    let graphics = crate::map_edit::palette::graphic_palette_graphics(&project, &ground_def);
    let mut entries = Vec::new();
    if crate::map_edit::layer_accepts_blank(&ground_def) {
        entries.push(0i32);
    }
    entries.extend(graphics.iter().copied());
    assert!(entries.len() > 4, "ground palette has several tiles");
    let (canvas, scroll) = {
        let palette = h.app().palette_dock.as_ref().expect("palette dock");
        (
            palette.canvas.expect("graphic palette canvas"),
            palette.scroll.expect("palette scroll box"),
        )
    };
    h.ui().focus(canvas);
    settle(&mut h);
    let selected = |h: &Harness<App>| {
        m47_v1_map_doc(h, &doc_key)
            .expect("map")
            .edit
            .graphic_selected(&ground_def.key)
    };
    h.press_key(InputKey::Home, Modifiers::NONE);
    settle(&mut h);
    assert_eq!(
        selected(&h),
        entries[0],
        "Home selects the first palette tile"
    );
    let accessible = h.accessible(canvas).expect("palette accessible");
    assert!(
        accessible.name.contains(&ground_def.label),
        "palette accessible name names the layer: {:?}",
        accessible.name
    );
    if entries[0] == 0 {
        let description = h
            .accessible(canvas)
            .and_then(|a| a.description)
            .unwrap_or_default();
        assert!(
            description.contains("Blank"),
            "blank tile description updates the accessible description: {description:?}"
        );
    }
    h.press_key(InputKey::Right, Modifiers::NONE);
    settle(&mut h);
    assert_eq!(selected(&h), entries[1], "Right selects the next tile");
    let after_right = h.accessible(canvas).expect("palette accessible");
    assert!(
        after_right.name.contains(&ground_def.label),
        "accessible name keeps the layer: {:?}",
        after_right.name
    );
    // Enter and Space re-select the current tile like clicking it.
    h.press_key(InputKey::Enter, Modifiers::NONE);
    settle(&mut h);
    assert_eq!(selected(&h), entries[1], "Enter selects the current tile");
    h.press_key(InputKey::End, Modifiers::NONE);
    settle(&mut h);
    assert_eq!(
        selected(&h),
        *entries.last().unwrap(),
        "End selects the last palette tile"
    );
    assert!(
        h.ui()[scroll].position().y > 0,
        "moving to the last tile scrolls the palette into view"
    );
    h.press_key(InputKey::Left, Modifiers::NONE);
    settle(&mut h);
    assert_eq!(selected(&h), entries[entries.len() - 2]);
    // Tab leaves the palette grid.
    h.press_key(InputKey::Tab, Modifiers::NONE);
    settle(&mut h);
    assert_ne!(
        h.ui().focused(),
        Some(canvas.id()),
        "Tab leaves the palette grid"
    );
    let name = focused_name(&mut h);
    assert!(
        !name.contains("unnamed") && !name.starts_with("unmapped"),
        "the control after the palette has an accessible name: {name:?}"
    );

    // Spec grid: same navigation, with the spec name in the hint and accessible name.
    let spec = map_schema
        .grid_layers
        .iter()
        .find(|layer| layer.role.as_deref() == Some(eostudio_core::schema::GRID_LAYER_ROLE_SPEC))
        .or_else(|| map_schema.grid_layers.first())
        .cloned()
        .expect("spec grid layer");
    send_key_map_edit(
        &mut h,
        &doc_key,
        crate::map_edit::MapEditMsg::SetActiveLayer(crate::map_edit::layers::LayerId::Grid(
            spec.key.clone(),
        )),
    );
    settle(&mut h);
    let mut specs: Vec<(i32, String)> = schema
        .enum_def(&spec.enum_name)
        .map(|definition| {
            definition
                .values
                .iter()
                .map(|(variant, number)| {
                    (
                        *number,
                        crate::display::enum_label(&schema, &spec.enum_name, variant),
                    )
                })
                .filter_map(|(number, label)| {
                    i32::try_from(number).ok().map(|value| (value, label))
                })
                .collect()
        })
        .unwrap_or_default();
    specs.sort_by_key(|(value, _)| *value);
    assert!(specs.len() > 2, "spec palette has several entries");
    let spec_canvas = h
        .app()
        .palette_dock
        .as_ref()
        .and_then(|palette| palette.canvas)
        .expect("spec palette canvas");
    h.ui().focus(spec_canvas);
    settle(&mut h);
    let spec_selected = |h: &Harness<App>| {
        m47_v1_map_doc(h, &doc_key)
            .expect("map")
            .edit
            .grid_selected(&spec.key)
    };
    h.press_key(InputKey::Home, Modifiers::NONE);
    settle(&mut h);
    assert_eq!(spec_selected(&h), specs[0].0, "Home selects the first spec");
    h.press_key(InputKey::Right, Modifiers::NONE);
    settle(&mut h);
    assert_eq!(spec_selected(&h), specs[1].0, "Right selects the next spec");
    let spec_access = h.accessible(spec_canvas).expect("spec palette accessible");
    assert!(
        spec_access.name.contains(&spec.label) && spec_access.name.contains(&specs[1].1),
        "spec accessible name names the layer and spec: {:?}",
        spec_access.name
    );
    assert!(
        spec_access
            .description
            .as_deref()
            .is_some_and(|text| text.contains(&specs[1].1)),
        "spec accessible description names the current spec: {:?}",
        spec_access.description
    );
    h.press_key(InputKey::Down, Modifiers::NONE);
    settle(&mut h);
    let columns = ((crate::map_edit::palette::PALETTE_WIDTH - 22 - 2) / 36).max(1) as usize;
    let expected_index = (1 + columns).min(specs.len() - 1);
    assert_eq!(
        spec_selected(&h),
        specs[expected_index].0,
        "Down moves one row in the spec grid"
    );

    // Tool shortcuts work from the palette grid too.
    h.press_key(InputKey::Char('g'), Modifiers::NONE);
    settle(&mut h);
    assert_eq!(
        m47_v1_map_doc(&h, &doc_key).unwrap().edit.tool,
        crate::map_edit::tools::Tool::Fill
    );
    h.press_key(InputKey::Char('i'), Modifiers::NONE);
    settle(&mut h);
    assert_eq!(
        m47_v1_map_doc(&h, &doc_key).unwrap().edit.tool,
        crate::map_edit::tools::Tool::EyeDropper
    );

    // Palette text fields keep typing: a tool letter does not switch tools.
    let sign_layer = map_schema
        .entity_layers
        .iter()
        .find(|layer| layer.role.as_deref() == Some("sign"))
        .or_else(|| {
            map_schema
                .entity_layers
                .iter()
                .find(|layer| layer.key == "sign")
        })
        .cloned();
    if let Some(sign) = sign_layer {
        send_key_map_edit(
            &mut h,
            &doc_key,
            crate::map_edit::MapEditMsg::SetActiveLayer(crate::map_edit::layers::LayerId::Entity(
                sign.key.clone(),
            )),
        );
        settle(&mut h);
        if let Some(text) = h
            .app()
            .palette_dock
            .as_ref()
            .and_then(|palette| palette.stamp_texts.values().next().copied())
        {
            let before = m47_v1_map_doc(&h, &doc_key).unwrap().edit.tool;
            h.ui().focus(text);
            settle(&mut h);
            h.press_key(InputKey::Char('b'), Modifiers::NONE);
            settle(&mut h);
            assert_eq!(
                m47_v1_map_doc(&h, &doc_key).unwrap().edit.tool,
                before,
                "typing b in a palette text field keeps the current tool"
            );
            assert!(
                h.ui()[text].text().contains('b'),
                "the palette text field received the typed letter: {:?}",
                h.ui()[text].text()
            );
        }
    }
}

fn send_key_map_edit(h: &mut Harness<App>, doc: &DocKey, edit: crate::map_edit::MapEditMsg) {
    h.send(Msg::Map(MapMsg::Edit {
        doc: doc.clone(),
        edit,
    }));
    let _ = h.render();
}

#[test]
fn map_brush_shape_dialog_has_named_cells_reset_close_and_updates_summary() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("ux-keys-map-shape") else {
        eprintln!("skipping map_brush_shape_dialog: test data is missing");
        return;
    };
    let map_key = find_map_with_ground(&project)
        .or_else(|| find_town_map(&project))
        .unwrap_or_else(|| project.map_documents.keys().next().cloned().expect("map"));
    let doc_key = m47_v1_open_map(&mut h, &map_key);
    w2_settle_thumbs(&mut h);
    settle(&mut h);
    let status = m47_v1_map_doc(&h, &doc_key).unwrap().status;
    assert_eq!(
        h.ui()[status].text(crate::map_doc::PANEL_TOOL),
        Some("Brush 1×1"),
        "the status bar shows the current tool and brush shape"
    );
    let toolbar = h.app().toolbar;
    assert!(
        h.ui()[toolbar]
            .button_hint(crate::shell::toolbar::SHAPE)
            .is_some_and(|hint| hint.contains("Brush shape: 1×1")),
        "the toolbar brush button names the current shape"
    );
    assert!(
        h.accessible(status)
            .map(|accessible| accessible.name.contains("Brush 1×1"))
            .unwrap_or(false),
        "the status bar names the tool and brush shape"
    );

    h.send(Msg::View(crate::msg::ViewMsg::OpenBrushShapeEditor));
    settle(&mut h);
    let (cells, reset, summary) = {
        let dialog = h
            .app()
            .brush_shape_dialog
            .as_ref()
            .expect("brush shape dialog open");
        assert_eq!(dialog.cells.len(), 25);
        (dialog.cells.clone(), dialog.reset, dialog.summary)
    };
    let mut names = std::collections::BTreeSet::new();
    for (index, cell) in cells.iter().enumerate() {
        let accessible = h.accessible(*cell).expect("cell accessible");
        assert!(
            accessible.name.starts_with("Brush cell row ") && accessible.name.contains(", column "),
            "cell {index} has a plain unique name: {:?}",
            accessible.name
        );
        assert!(
            names.insert(accessible.name.clone()),
            "cell names are unique: {:?}",
            accessible.name
        );
        assert!(
            accessible
                .description
                .as_deref()
                .is_some_and(|hint| hint.contains("Row ")),
            "cell {index} has a helpful tooltip: {:?}",
            accessible.description
        );
    }
    let unnamed = h
        .widgets::<Button<Msg>>()
        .into_iter()
        .filter(|button| {
            h.accessible(*button)
                .is_none_or(|accessible| accessible.name.trim().is_empty())
        })
        .count();
    assert_eq!(unnamed, 0, "no button in the brush shape dialog is unnamed");

    // Toggle a non-centre cell with Space; the document shape and status update at once.
    let cell = cells[2 * 5 + (1 + 2)];
    h.ui().focus(cell);
    settle(&mut h);
    h.press_key(InputKey::Space, Modifiers::NONE);
    settle(&mut h);
    {
        let map = m47_v1_map_doc(&h, &doc_key).unwrap();
        assert!(
            map.edit.shape.get(1, 0),
            "Space toggles the focused brush cell"
        );
        assert_eq!(map.edit.shape.summary(), "Custom");
    }
    assert_eq!(
        h.ui()[status].text(crate::map_doc::PANEL_TOOL),
        Some("Brush Custom"),
        "status summary follows the custom shape"
    );
    assert!(
        h.ui()[toolbar]
            .button_hint(crate::shell::toolbar::SHAPE)
            .is_some_and(|hint| hint.contains("Brush shape: Custom")),
        "the toolbar brush button follows the custom shape"
    );
    assert_eq!(h.ui()[summary].caption(), "Shape: Custom");
    assert!(h.ui()[cell].is_checked());

    // Reset returns to the default centred 1×1 shape and updates the dialog.
    h.click_widget(reset);
    settle(&mut h);
    {
        let map = m47_v1_map_doc(&h, &doc_key).unwrap();
        assert_eq!(
            map.edit.shape,
            crate::map_edit::tools::BrushShape::default(),
            "Reset restores the default 1×1 center shape"
        );
    }
    assert_eq!(h.ui()[summary].caption(), "Shape: 1×1");
    assert_eq!(
        h.ui()[status].text(crate::map_doc::PANEL_TOOL),
        Some("Brush 1×1")
    );
    assert!(
        h.ui()[toolbar]
            .button_hint(crate::shell::toolbar::SHAPE)
            .is_some_and(|hint| hint.contains("Brush shape: 1×1")),
        "the toolbar brush button returns to 1×1 after Reset"
    );
    assert!(!h.ui()[cell].is_checked(), "Reset clears the extra cell");
    assert!(
        h.ui()[cells[12]].is_checked(),
        "Reset checks the center cell"
    );

    // Escape closes the modal; the immediate-toggle shape stays.
    h.ui().focus(cell);
    settle(&mut h);
    h.press_key(InputKey::Space, Modifiers::NONE);
    settle(&mut h);
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);
    assert!(
        h.app().brush_shape_dialog.is_none(),
        "Escape closes the dialog"
    );
    assert!(
        m47_v1_map_doc(&h, &doc_key).unwrap().edit.shape.get(1, 0),
        "immediate toggle semantics keep the shape after closing"
    );
    // Reset it for a clean status and screenshot.
    send_key_map_edit(&mut h, &doc_key, crate::map_edit::MapEditMsg::ResetShape);
    settle(&mut h);
}
