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
            "recent_projects = [\"{}\"]\n",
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
            "Project folder or eostudio.toml",
            "Browse\u{2026}",
            "Recent projects",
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

    // Shop editor grid: Tab reaches the list toolbar buttons after the grid.
    let shop_key = u1_find_shop_with_trades_and_crafts(&project)
        .map(|(key, _)| key)
        .or_else(|| m47_v1_sorted_keys(&project, "shops").first().cloned())
        .expect("shop");
    m47_v1_open_record(&mut h, "shops", &shop_key);
    w2_settle_thumbs(&mut h);
    settle(&mut h);
    let shop_names = focus_cycle(&mut h, 96);
    let trades = shop_names
        .iter()
        .position(|name| name == "Trades")
        .expect("Trades grid stop");
    let add = shop_names
        .iter()
        .position(|name| name == "Add")
        .expect("Add button stop");
    assert!(
        add > trades,
        "Tab reaches the Add button after the Trades grid: {shop_names:?}"
    );
    assert!(
        shop_names.iter().all(|name| name != "Find results"),
        "shop editor keeps Tab inside its document: {shop_names:?}"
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
        visited.push(name);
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
    let previous = visited[visited.len() - 1].clone();
    h.press_key(InputKey::F(6), Modifiers::SHIFT);
    settle(&mut h);
    assert_eq!(
        focused_name(&mut h),
        previous,
        "Shift+F6 moves back to the previous pane: {visited:?}"
    );
    h.press_key(InputKey::F(6), Modifiers::NONE);
    settle(&mut h);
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
    h.send(Msg::Document(DocumentMsg::Open(map_doc_key)));
    settle(&mut h);
    h.press_key(InputKey::Tab, Modifiers::NONE);
    let _ = h.render();
    assert_eq!(focused_name(&mut h), "Map view");
    save_app_screenshot(&mut h, "ux-keys-map-view-focus.png");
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
