use super::harness::*;

// ---------------------------------------------------------------------------
// M4.7 V1: complete UI/UX screenshot tour
// ---------------------------------------------------------------------------

const M47_V1_TOUR_DIR: &str = "/tmp/claude-1000/s/063824200243/scratchpad/m47-tour";

struct M47Tour {
    dir: PathBuf,
    entries: Vec<(String, String)>,
    skipped: Vec<(String, String)>,
    next: usize,
    written: bool,
}

impl M47Tour {
    fn new() -> Self {
        let dir = PathBuf::from(M47_V1_TOUR_DIR);
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);
        Self {
            dir,
            entries: Vec::new(),
            skipped: Vec::new(),
            next: 1,
            written: false,
        }
    }

    fn shot(&mut self, h: &mut Harness<App>, area: &str, what: &str, description: &str) -> String {
        let name = format!("{:03}-{}-{}.png", self.next, area, what);
        self.next += 1;
        let path = self.dir.join(&name);
        match h.render().save_png(&path) {
            Ok(()) => self.entries.push((name.clone(), description.to_owned())),
            Err(error) => self
                .skipped
                .push((name.clone(), format!("PNG save failed: {error}"))),
        }
        name
    }

    fn skip(&mut self, item: &str, reason: &str) {
        self.skipped.push((item.to_owned(), reason.to_owned()));
    }

    fn write_index(&mut self) {
        let mut text = String::from("# M4.7 V1 UI/UX screenshot tour\n\n");
        text.push_str(&format!(
            "{} screenshots captured by `m47_v1_screenshot_tour`.\n\n",
            self.entries.len()
        ));
        for (index, (name, description)) in self.entries.iter().enumerate() {
            text.push_str(&format!("{}. `{name}` — {description}\n", index + 1));
        }
        if !self.skipped.is_empty() {
            text.push_str("\n## Skipped / not present in this build\n\n");
            for (item, reason) in &self.skipped {
                text.push_str(&format!("- **{item}** — {reason}\n"));
            }
        }
        let _ = fs::create_dir_all(&self.dir);
        let _ = fs::write(self.dir.join("index.md"), text);
        self.written = true;
    }
}

impl Drop for M47Tour {
    fn drop(&mut self) {
        if !self.written {
            self.write_index();
        }
    }
}

fn m47_v1_slug(text: &str) -> String {
    let mut slug = String::new();
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
        } else if !slug.ends_with('-') && !slug.is_empty() {
            slug.push('-');
        }
    }
    slug.trim_matches('-').to_owned()
}

fn m47_v1_menu_items_text(items: &[(String, bool)]) -> String {
    items
        .iter()
        .map(|(caption, enabled)| {
            let caption = caption.replace('&', "");
            if *enabled {
                caption
            } else {
                format!("{caption} (disabled)")
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn m47_v1_menu_shot(
    tour: &mut M47Tour,
    h: &mut Harness<App>,
    area: &str,
    what: &str,
    key: char,
    description: &str,
) -> bool {
    m47_v1_close_menus(h);
    h.press_key(InputKey::Char(key), Modifiers::ALT);
    let _ = h.render();
    let items = h.menu_items();
    if items.is_empty() {
        tour.skip(
            &format!("{what} menu"),
            &format!("Alt+{} did not open a menu", key.to_ascii_uppercase()),
        );
        return false;
    }
    tour.shot(
        h,
        area,
        what,
        &format!(
            "{description} (opened with Alt+{}). Items: {}",
            key.to_ascii_uppercase(),
            m47_v1_menu_items_text(&items)
        ),
    );
    m47_v1_close_menus(h);
    true
}

fn m47_v1_recent_submenu_shot(
    tour: &mut M47Tour,
    h: &mut Harness<App>,
    area: &str,
    what: &str,
    description: &str,
) -> bool {
    for downs in 1..=6 {
        m47_v1_close_menus(h);
        h.press_key(InputKey::Char('f'), Modifiers::ALT);
        let _ = h.render();
        if h.menu_items().is_empty() {
            break;
        }
        for _ in 0..downs {
            h.press_key(InputKey::Down, Modifiers::NONE);
        }
        h.press_key(InputKey::Right, Modifiers::NONE);
        let _ = h.render();
        let items = h.menu_items();
        let is_recent = items.iter().any(|(caption, _)| {
            let caption = caption.replace('&', "");
            caption.contains("No recent") || caption.contains('/') || caption.contains('\\')
        });
        if is_recent && !items.is_empty() {
            let description = format!(
                "{description} (Alt+F, Down x{downs}, Right). Items: {}",
                m47_v1_menu_items_text(&items)
            );
            tour.shot(h, area, what, &description);
            m47_v1_close_menus(h);
            return true;
        }
    }
    m47_v1_close_menus(h);
    false
}

fn m47_v1_scroll_top(h: &mut Harness<App>, doc: &DocKey) {
    if let Some(scroll) = h
        .app()
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .map(|editor| editor.scroll)
    {
        h.ui()[scroll].scroll_to(Point::new(0, 0));
        let _ = h.render();
    }
}

fn m47_v1_capture_editor_tabs(
    tour: &mut M47Tour,
    h: &mut Harness<App>,
    doc: &DocKey,
    area: &str,
    prefix: &str,
    description: &str,
) {
    let captions = h
        .app()
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .map(|editor| editor.tab_captions())
        .unwrap_or_default();
    let tabs: Vec<String> = if captions.is_empty() {
        vec!["General".to_owned()]
    } else {
        captions.clone()
    };
    for tab in tabs {
        if !captions.is_empty() && !m47_v1_select_tab(h, doc, &tab) {
            continue;
        }
        m47_v1_scroll_top(h, doc);
        let _ = h.render();
        let what = format!("{prefix}-{}", m47_v1_slug(&tab));
        let desc = format!("{description} — {tab} page.");
        tour.shot(h, area, &what, &desc);
    }
}

fn m47_v1_used_by_shot(
    tour: &mut M47Tour,
    h: &mut Harness<App>,
    doc: &DocKey,
    area: &str,
    what: &str,
    description: &str,
) -> bool {
    let Some(editor) = h
        .app()
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .and_then(|document| document.editor.as_ref())
    else {
        return false;
    };
    let scroll = editor.scroll;
    let _ = h.render();
    tour.shot(
        h,
        area,
        what,
        &format!("{description} — References list in the Record panel."),
    );
    h.ui()[scroll].scroll_to(Point::new(0, 0));
    let _ = h.render();
    true
}

fn m47_v1_tree_expand(h: &mut Harness<App>, key: &str) -> bool {
    let tree = h.app().project_tree;
    let Some(node) = h.ui()[tree].find(key) else {
        return false;
    };
    h.send(Msg::Tree(TreeMsg::Expand(node)));
    let _ = h.render();
    true
}

fn m47_v1_tree_tooltip_shot(
    tour: &mut M47Tour,
    h: &mut Harness<App>,
    node_key: &str,
    filter: &str,
    what: &str,
    label: &str,
) -> bool {
    m47_v1_tree_set_filter(h, filter);
    let tree = h.app().project_tree;
    let Some(node) = h.ui()[tree].find(node_key) else {
        return false;
    };
    let Some(point) = m47_v1_tree_point(h, node) else {
        return false;
    };
    h.pointer_move(point);
    let _ = h.render();
    h.run_timers_after(Duration::from_millis(800));
    let _ = h.render();
    let shown = h.ui().has_tooltip();
    if shown {
        let text = h.ui().tooltip_text().unwrap_or("").replace('\n', " / ");
        let description =
            format!("Hover tooltip in the Project tree for {label} (filter `{filter}`): {text}");
        tour.shot(h, "tree", what, &description);
    }
    h.pointer_leave();
    let _ = h.render();
    shown
}

fn m47_v1_context_menu_shot(
    tour: &mut M47Tour,
    h: &mut Harness<App>,
    what: &str,
    node_key: &str,
    filter: &str,
    description: &str,
) -> bool {
    m47_v1_tree_set_filter(h, filter);
    let tree = h.app().project_tree;
    let Some(node) = h.ui()[tree].find(node_key) else {
        tour.skip(what, "tree node was not found after filtering");
        m47_v1_tree_clear_filter(h);
        return false;
    };
    let Some(point) = m47_v1_tree_point(h, node) else {
        tour.skip(what, "tree node was not visible in the tree viewport");
        m47_v1_tree_clear_filter(h);
        return false;
    };
    h.right_click(point);
    let _ = h.render();
    let items = h.menu_items();
    let opened = !items.is_empty();
    if opened {
        let description = format!(
            "{description} (right-click on `{node_key}` in the Project tree). Items: {}",
            m47_v1_menu_items_text(&items)
        );
        tour.shot(h, "tree", what, &description);
        m47_v1_close_menus(h);
    }
    m47_v1_tree_clear_filter(h);
    opened
}

fn m47_v1_map_hover_shot(
    tour: &mut M47Tour,
    h: &mut Harness<App>,
    doc: &DocKey,
    tile: (i32, i32),
    area: &str,
    what: &str,
    description: &str,
) -> bool {
    h.send(Msg::Map(MapMsg::CenterOn {
        doc: doc.clone(),
        tile: Some(tile),
    }));
    let _ = h.render();
    let Some((point, rect)) = m47_v1_map_tile_point(h, doc, tile) else {
        return false;
    };
    h.pointer_move(point);
    let _ = h.render();
    // The first move updates the map's hint after bevel has captured the tooltip
    // content; a second move over the same tile picks up the live hover text.
    h.pointer_move(Point::new(point.x + 1, point.y));
    let _ = h.render();
    h.run_timers_after(Duration::from_millis(800));
    let _ = h.render();
    let hint_viewport = m47_v1_map_doc(h, doc).map(|map| map.viewport);
    let hint = hint_viewport
        .map(|viewport| h.ui()[viewport].hint_text().to_owned())
        .unwrap_or_default();
    let shown = h.ui().has_tooltip();
    let detail = if shown {
        h.ui().tooltip_text().unwrap_or("").replace('\n', " / ")
    } else {
        hint.replace('\n', " / ")
    };
    tour.shot(
        h,
        area,
        what,
        &format!("{description} Hovering tile {tile:?} (viewport rect {rect:?}); tooltip shown: {shown}; text: {detail}"),
    );
    h.pointer_leave();
    let _ = h.render();
    true
}

#[test]
#[ignore = "M4.7 V1 screenshot tour (writes PNGs to the scratchpad; run with --ignored)"]
fn m47_v1_screenshot_tour() {
    let mut tour = M47Tour::new();
    let Some(server) = eostudio_testdata::server() else {
        tour.skip("all screenshots", "server test data is missing");
        tour.write_index();
        eprintln!("skipping m47_v1_screenshot_tour: server test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        tour.skip("all screenshots", "client test data is missing");
        tour.write_index();
        eprintln!("skipping m47_v1_screenshot_tour: client test data is missing");
        return;
    };
    let temp = TempDir::new("m47-v1-tour");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");

    // ------------------------------------------------------------------
    // 1. Startup with no project, menus and dialogs
    // ------------------------------------------------------------------
    {
        let hooks = TestHooks::set(Some(config.clone()), None);
        let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
        let _ = h.render();
        tour.shot(
            &mut h,
            "startup",
            "welcome-no-project",
            "Empty startup with no project: Project tree shows 'No project open', Problems/Output empty, toolbar disabled.",
        );
        m47_v1_menu_shot(
            &mut tour,
            &mut h,
            "menus",
            "file-no-project",
            'f',
            "File menu with no project open: New Project..., Open Project..., Recent Projects, Save/Close Project disabled, Exit.",
        );
        if !m47_v1_recent_submenu_shot(
            &mut tour,
            &mut h,
            "menus",
            "recent-projects-empty",
            "File > Recent Projects submenu on first run",
        ) {
            tour.skip(
                "File > Recent Projects (empty) submenu",
                "could not reach the submenu with keyboard navigation",
            );
        }
        m47_v1_close_menus(&mut h);
        h.send(Msg::Menu(MenuMsg::NewProject));
        let _ = h.render();
        tour.shot(
            &mut h,
            "startup",
            "new-project-status",
            "File > New Project (menu item disabled): sending the command only sets the status bar message 'New Project is not available yet'; there is no New Project dialog.",
        );
        tour.skip(
            "New Project flow/dialog",
            "not implemented in this build; File > New Project is disabled and the command only sets a status message",
        );
        h.send(Msg::Menu(MenuMsg::OpenProject));
        let _ = h.render();
        let _ = h.render();
        tour.shot(
            &mut h,
            "dialogs",
            "open-project-dialog",
            "File > Open Project modal path dialog ('Project folder' edit, OK, Cancel).",
        );
        h.press_key(InputKey::Escape, Modifiers::NONE);
        let _ = h.render();
        m47_v1_menu_shot(
            &mut tour,
            &mut h,
            "menus",
            "project-no-project",
            'p',
            "Project menu with no project: Validate, Import and Export commands are disabled.",
        );
        tour.skip(
            "Import dialogs (Vanilla Server... / Vanilla Client...)",
            "not implemented in this build; the Project > Import submenu items are disabled placeholders",
        );
        drop(hooks);
    }

    // Import the real test data project and continue with the main harness.
    let initial_project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let project = initial_project.clone();
    let _hooks = TestHooks::set(Some(config.clone()), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(
            h.wait_for_message(Duration::from_secs(30)),
            "project load did not deliver a message"
        );
    }
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let _ = h.render();
    tour.shot(
        &mut h,
        "startup",
        "project-loaded",
        "The imported real test project loaded in the default shell (Project tree, empty editor area, Problems and Output panels).",
    );

    // ------------------------------------------------------------------
    // 2. Every top-level menu, recent projects and tree context menus
    // ------------------------------------------------------------------
    for (what, key, description) in [
        ("file", 'f', "File menu with a project open"),
        ("edit", 'e', "Edit menu with no active document"),
        (
            "view",
            'v',
            "View menu: panel toggles and map view commands",
        ),
        (
            "project",
            'p',
            "Project menu: Validate enabled, Import/Export disabled",
        ),
        ("build", 'b', "Build menu: Build Project and Build All"),
        ("git", 'g', "Git menu: Status, Commit, History"),
        ("tools", 't', "Tools menu: Combat Simulator and Options"),
        (
            "window",
            'w',
            "Window menu: Close All Documents and open-document list (empty)",
        ),
        ("help", 'h', "Help menu: About EO Studio"),
    ] {
        if !m47_v1_menu_shot(&mut tour, &mut h, "menus", what, key, description) {
            tour.skip(
                &format!("{what} menu"),
                "menu did not open with its Alt accelerator",
            );
        }
    }
    if !m47_v1_recent_submenu_shot(
        &mut tour,
        &mut h,
        "menus",
        "recent-projects",
        "File > Recent Projects submenu after opening the imported test project",
    ) {
        tour.skip(
            "File > Recent Projects submenu",
            "could not reach the submenu with keyboard navigation",
        );
    }

    m47_v1_tree_clear_filter(&mut h);
    let context_item = m47_v1_find_by_enum(&project, "items", "type", "Weapon")
        .or_else(|| m47_v1_sorted_keys(&project, "items").first().cloned());
    if let Some(key) = context_item {
        let node_key = format!("record:items:{}", key.as_str());
        if !m47_v1_context_menu_shot(
            &mut tour,
            &mut h,
            "context-record-item",
            &node_key,
            key.as_str(),
            "Project tree context menu for a record (items)",
        ) {
            tour.skip(
                "Project tree context menu (record)",
                "right-click on a record row did not open a menu",
            );
        }
    }
    if let Some(key) = find_town_map(&project) {
        let node_key = format!("map:{}", key.as_str());
        let filter = project
            .map_documents
            .get(&key)
            .and_then(|map| {
                let schema = project.map_schema()?;
                Some(map_display_name(&key, map, schema))
            })
            .unwrap_or_else(|| key.as_str().to_owned());
        if !m47_v1_context_menu_shot(
            &mut tour,
            &mut h,
            "context-map",
            &node_key,
            &filter,
            "Project tree context menu for a map",
        ) {
            tour.skip(
                "Project tree context menu (map)",
                "right-click on a map row did not open a menu",
            );
        }
    }
    if project.graphics.files.contains_key("gfx021") {
        if !m47_v1_context_menu_shot(
            &mut tour,
            &mut h,
            "context-graphics-library",
            "gfx:gfx021",
            "gfx021",
            "Project tree context menu for a graphics library",
        ) {
            tour.skip(
                "Project tree context menu (graphics library)",
                "right-click on a graphics library row did not open a menu",
            );
        }
    } else {
        tour.skip("Graphics library context menu", "gfx021 is not present");
    }
    // A table node deliberately has no context menu; verify and record it.
    {
        m47_v1_tree_clear_filter(&mut h);
        let tree = h.app().project_tree;
        if let Some(node) = h.ui()[tree].find("table:items")
            && let Some(point) = m47_v1_tree_point(&mut h, node)
        {
            h.right_click(point);
            let _ = h.render();
            if h.menu_items().is_empty() {
                tour.skip(
                    "Project tree context menu (table node)",
                    "right-click on a table node opens no context menu (not implemented in project_tree.rs tree_context_menu)",
                );
            } else {
                let description = format!(
                    "Project tree context menu for a table node (right-click on `table:items`). Items: {}",
                    m47_v1_menu_items_text(&h.menu_items())
                );
                tour.shot(&mut h, "tree", "context-table-node", &description);
                m47_v1_close_menus(&mut h);
            }
        } else {
            tour.skip(
                "Project tree context menu (table node)",
                "Items table root was not found in the tree",
            );
        }
    }

    // ------------------------------------------------------------------
    // 3. Project tree expanded for each table, filter and tooltips
    // ------------------------------------------------------------------
    let table_sections = [
        ("items", "Items"),
        ("npcs", "NPCs"),
        ("spells", "Spells"),
        ("classes", "Classes"),
        ("shops", "Shops"),
        ("inns", "Inns"),
        ("skill_masters", "Skill Masters"),
        ("maps", "Maps"),
        ("quests", "Quests"),
        ("graphics", "Graphics"),
        ("strings", "Client Strings"),
        ("help", "Help Pages"),
    ];
    for (table, title) in table_sections {
        m47_v1_tree_clear_filter(&mut h);
        for (other, _) in table_sections {
            if other == table {
                continue;
            }
            let tree = h.app().project_tree;
            if let Some(node) = h.ui()[tree].find(&format!("table:{other}"))
                && h.ui()[tree].is_expanded(node)
            {
                h.send(Msg::Tree(TreeMsg::Collapse(node)));
            }
        }
        let _ = h.render();
        if m47_v1_tree_expand(&mut h, &format!("table:{table}")) {
            let _ = h.render();
            tour.shot(
                &mut h,
                "tree",
                &format!("expanded-{table}"),
                &format!(
                    "Project tree with the {title} table expanded (collapsed all other tables)."
                ),
            );
        } else {
            tour.skip(
                &format!("Project tree {title}"),
                "table root was not found in the tree",
            );
        }
    }

    // Filter box in use.
    m47_v1_tree_clear_filter(&mut h);
    {
        let filter = h.app().tree.filter_edit();
        h.focus_widget(filter);
        h.type_text("potion");
        let _ = h.render();
        if h.app().tree.filter_text().is_empty() {
            m47_v1_tree_set_filter(&mut h, "potion");
        }
        let _ = h.render();
        tour.shot(
            &mut h,
            "tree",
            "filter-potion",
            "Project tree filter box in use with 'potion' typed: matching records across tables are shown.",
        );
        h.press_key(InputKey::Escape, Modifiers::NONE);
        let _ = h.render();
        m47_v1_tree_clear_filter(&mut h);
    }

    // Hover tooltips: item, NPC, spell (map has no tree tooltip in this build).
    let item_tip_key = f7_find_graphic_record(&project, &source, "items");
    let item_tip_name = f7_record_name(&project, "items", &item_tip_key);
    let item_tip_filter = unique_name_filter(&item_tip_name, &goto_haystacks(&project))
        .unwrap_or_else(|| item_tip_key.as_str().to_owned());
    if !m47_v1_tree_tooltip_shot(
        &mut tour,
        &mut h,
        &format!("record:items:{}", item_tip_key.as_str()),
        &item_tip_filter,
        "tooltip-item",
        &format!("item {item_tip_name}"),
    ) {
        tour.skip(
            "Project tree tooltip (item)",
            "item tooltip did not appear on hover",
        );
    }
    let npc_tip_key = f7_find_graphic_record(&project, &source, "npcs");
    let npc_tip_name = f7_record_name(&project, "npcs", &npc_tip_key);
    let npc_tip_filter = unique_name_filter(&npc_tip_name, &goto_haystacks(&project))
        .unwrap_or_else(|| npc_tip_key.as_str().to_owned());
    if !m47_v1_tree_tooltip_shot(
        &mut tour,
        &mut h,
        &format!("record:npcs:{}", npc_tip_key.as_str()),
        &npc_tip_filter,
        "tooltip-npc",
        &format!("NPC {npc_tip_name}"),
    ) {
        tour.skip(
            "Project tree tooltip (NPC)",
            "NPC tooltip did not appear on hover",
        );
    }
    let spell_tip_key = m46_find_heal_spell(&project)
        .or_else(|| m47_v1_sorted_keys(&project, "spells").first().cloned());
    if let Some(spell_key) = spell_tip_key {
        let spell_name = f7_record_name(&project, "spells", &spell_key);
        let spell_filter = unique_name_filter(&spell_name, &goto_haystacks(&project))
            .unwrap_or_else(|| spell_key.as_str().to_owned());
        if !m47_v1_tree_tooltip_shot(
            &mut tour,
            &mut h,
            &format!("record:spells:{}", spell_key.as_str()),
            &spell_filter,
            "tooltip-spell",
            &format!("spell {spell_name}"),
        ) {
            tour.skip(
                "Project tree tooltip (spell)",
                "spell tooltip did not appear on hover",
            );
        }
    }
    if let Some(map_key) = find_town_map(&project) {
        let map_name = f7_record_name(&project, "maps", &map_key);
        m47_v1_tree_set_filter(&mut h, map_key.as_str());
        let tree = h.app().project_tree;
        if let Some(node) = h.ui()[tree].find(&format!("map:{}", map_key.as_str())) {
            let has_tip = h.app().tree.tooltip_for_node(node).is_some();
            if !has_tip {
                tour.skip(
                    &format!("Project tree tooltip (map {map_name})"),
                    "map tree nodes register no tooltip source in project_tree.rs (node_tooltip_source only handles `record:` and `gfx:` nodes)",
                );
            } else if let Some(point) = m47_v1_tree_point(&mut h, node) {
                h.pointer_move(point);
                let _ = h.render();
                h.run_timers_after(Duration::from_millis(800));
                let _ = h.render();
                if h.ui().has_tooltip() {
                    let text = h.ui().tooltip_text().unwrap_or("").replace('\n', " / ");
                    tour.shot(
                        &mut h,
                        "tree",
                        "tooltip-map",
                        &format!("Hover tooltip in the Project tree for map {map_name}: {text}"),
                    );
                } else {
                    tour.skip(
                        "Project tree tooltip (map)",
                        "map tooltip did not appear on hover",
                    );
                }
                h.pointer_leave();
                let _ = h.render();
            }
        } else {
            tour.skip(
                "Project tree tooltip (map)",
                "map row was not found after filtering",
            );
        }
        m47_v1_tree_clear_filter(&mut h);
    }

    // ------------------------------------------------------------------
    // 4. Record editors: items, NPCs, spells, classes, shop, skill master, inn
    // ------------------------------------------------------------------
    let item_types = [
        ("Weapon", "weapon"),
        ("Armor", "armor"),
        ("Heal", "potion-heal"),
        ("Teleport", "teleport-scroll"),
        ("Currency", "currency"),
        ("Key", "key"),
    ];
    let mut item_keys: BTreeMap<&str, Key> = BTreeMap::new();
    for (variant, slug) in item_types {
        let Some(key) = m47_v1_find_by_enum(&project, "items", "type", variant) else {
            tour.skip(
                &format!("Item editor ({slug})"),
                "no item of this type is present in the test data",
            );
            continue;
        };
        item_keys.insert(slug, key.clone());
        m47_v1_close_all_docs(&mut h);
        let doc = m47_v1_open_record(&mut h, "items", &key);
        let name = f7_record_name(&project, "items", &key);
        let desc = format!(
            "Item record editor for {name} (`{}`), item type {variant}, opened from the Items table",
            key.as_str()
        );
        m47_v1_capture_editor_tabs(
            &mut tour,
            &mut h,
            &doc,
            "records",
            &format!("item-{slug}"),
            &desc,
        );
        if slug == "weapon" {
            if !m47_v1_select_tab(&mut h, &doc, "General") {
                m47_v1_scroll_top(&mut h, &doc);
            }
            if !m47_v1_used_by_shot(
                &mut tour,
                &mut h,
                &doc,
                "records",
                "item-weapon-used-by",
                &desc,
            ) {
                tour.skip(
                    "Item Used-by expanded",
                    "weapon item editor has no Used-by section",
                );
            }
        }
    }

    let npc_types = [
        ("Aggressive", "monster-aggressive"),
        ("Passive", "passive"),
        ("Shop", "shop"),
        ("Inn", "inn"),
        ("Trainer", "skill-master"),
        ("Quest", "quest"),
        ("Bank", "banker"),
    ];
    let mut npc_keys: BTreeMap<&str, Key> = BTreeMap::new();
    for (variant, slug) in npc_types {
        let Some(key) = m47_v1_find_npc_by_type(&project, variant) else {
            tour.skip(
                &format!("NPC editor ({slug})"),
                "no NPC of this type is present in the test data",
            );
            continue;
        };
        npc_keys.insert(slug, key.clone());
        m47_v1_close_all_docs(&mut h);
        let doc = m47_v1_open_record(&mut h, "npcs", &key);
        let name = f7_record_name(&project, "npcs", &key);
        let desc = format!(
            "NPC record editor for {name} (`{}`), NPC type {variant}, opened from the NPCs table",
            key.as_str()
        );
        m47_v1_capture_editor_tabs(
            &mut tour,
            &mut h,
            &doc,
            "records",
            &format!("npc-{slug}"),
            &desc,
        );
        if slug == "monster-aggressive" {
            if !m47_v1_select_tab(&mut h, &doc, "General") {
                m47_v1_scroll_top(&mut h, &doc);
            }
            if !m47_v1_used_by_shot(&mut tour, &mut h, &doc, "records", "npc-used-by", &desc) {
                tour.skip("NPC Used-by expanded", "NPC editor has no Used-by section");
            }
        }
    }

    for (variant, slug) in [("Heal", "heal"), ("Attack", "attack"), ("Bard", "bard")] {
        let Some(key) = m47_v1_find_by_enum(&project, "spells", "type", variant) else {
            tour.skip(
                &format!("Spell editor ({slug})"),
                "no spell of this type is present in the test data",
            );
            continue;
        };
        m47_v1_close_all_docs(&mut h);
        let doc = m47_v1_open_record(&mut h, "spells", &key);
        let name = f7_record_name(&project, "spells", &key);
        let desc = format!(
            "Spell record editor for {name} (`{}`), spell type {variant}, opened from the Spells table",
            key.as_str()
        );
        m47_v1_capture_editor_tabs(
            &mut tour,
            &mut h,
            &doc,
            "records",
            &format!("spell-{slug}"),
            &desc,
        );
        if slug == "heal" {
            if !m47_v1_select_tab(&mut h, &doc, "General") {
                m47_v1_scroll_top(&mut h, &doc);
            }
            let _ = m47_v1_used_by_shot(&mut tour, &mut h, &doc, "records", "spell-used-by", &desc);
        }
    }

    for key in m47_v1_sorted_keys(&project, "classes") {
        m47_v1_close_all_docs(&mut h);
        let doc = m47_v1_open_record(&mut h, "classes", &key);
        let name = f7_record_name(&project, "classes", &key);
        let desc = format!(
            "Class record editor for {name} (`{}`), opened from the Classes table",
            key.as_str()
        );
        m47_v1_capture_editor_tabs(
            &mut tour,
            &mut h,
            &doc,
            "records",
            &format!("class-{}", m47_v1_slug(&name)),
            &desc,
        );
    }

    // Shop: General, Trades, Crafts with a nested craft ingredient selected.
    let shop_choice = u1_find_shop_with_trades_and_crafts(&project).or_else(|| {
        m47_v1_sorted_keys(&project, "shops")
            .into_iter()
            .next()
            .map(|key| (key, 0))
    });
    let mut shop_doc_for_pickers: Option<(DocKey, Key)> = None;
    if let Some((shop_key, craft_index)) = shop_choice {
        m47_v1_close_all_docs(&mut h);
        let doc = m47_v1_open_record(&mut h, "shops", &shop_key);
        let name = f7_record_name(&project, "shops", &shop_key);
        let base = format!(
            "Shop record editor for {name} (`{}`), opened from the Shops table",
            shop_key.as_str()
        );
        for (tab, what, desc) in [
            ("General", "shop-general", format!("{base} — General page.")),
            ("Trades", "shop-trades", format!("{base} — Trades page.")),
        ] {
            if m47_v1_select_tab(&mut h, &doc, tab) {
                m47_v1_scroll_top(&mut h, &doc);
                let _ = h.render();
                tour.shot(&mut h, "records", what, &desc);
            } else {
                tour.skip(
                    &format!("Shop {tab} page"),
                    "tab was not present in the shop editor",
                );
            }
        }
        if m47_v1_select_tab(&mut h, &doc, "Crafts") {
            h.send(Msg::Editor(EditorMsg::GridSelected {
                doc: doc.clone(),
                path: FieldPath::new("crafts"),
                row: craft_index,
            }));
            let _ = h.render();
            let nested_path = format!("crafts[{craft_index}].ingredients");
            if let Some(nested) = h
                .app()
                .documents
                .iter()
                .find(|document| document.key == doc)
                .and_then(|document| document.editor.as_ref())
                .and_then(|editor| editor.grids.get(&FieldPath::new(nested_path.clone())))
                .map(|grid| grid.grid)
            {
                let row = (0..4)
                    .find(|row| {
                        let cell = h.ui()[nested].cell(*row, 0);
                        !cell.is_empty() && !cell.contains("empty")
                    })
                    .unwrap_or(0);
                h.ui()[nested].select(Some((row, 0)));
                let _ = h.render();
            }
            let _ = h.render();
            tour.shot(
                &mut h,
                "records",
                "shop-crafts-nested-ingredient",
                &format!("{base} — Crafts page with craft row {craft_index} selected and a nested ingredient row selected."),
            );
        } else {
            tour.skip(
                "Shop Crafts page",
                "Crafts tab was not present in the shop editor",
            );
        }
        if m47_v1_select_tab(&mut h, &doc, "General") {
            let _ = m47_v1_used_by_shot(&mut tour, &mut h, &doc, "records", "shop-used-by", &base);
        }
        shop_doc_for_pickers = Some((doc, shop_key));
    } else {
        tour.skip("Shop editor", "no shop records in the test data");
    }

    // Skill master: skill row selected, Required spells modal and spell picker.
    let master_choice = u1_find_skill_master(&project).or_else(|| {
        m47_v1_sorted_keys(&project, "skill_masters")
            .into_iter()
            .next()
            .map(|key| (key, 0))
    });
    if let Some((master_key, master_row)) = master_choice.clone() {
        m47_v1_close_all_docs(&mut h);
        let doc = m47_v1_open_record(&mut h, "skill_masters", &master_key);
        let name = f7_record_name(&project, "skill_masters", &master_key);
        let desc = format!(
            "Skill master editor for {name} (`{}`), row {master_row} selected, opened from the Skill Masters table",
            master_key.as_str()
        );
        if let Some(grid) = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.editor.as_ref())
            .and_then(|editor| editor.grids.get(&FieldPath::new("skills")))
            .map(|grid| grid.grid)
        {
            h.ui()[grid].select(Some((master_row, 0)));
        }
        h.send(Msg::Editor(EditorMsg::GridSelected {
            doc: doc.clone(),
            path: FieldPath::new("skills"),
            row: master_row,
        }));
        let _ = h.render();
        let _ = h.render();
        tour.shot(&mut h, "records", "skill-master-row-selected", &desc);
        let requires_button = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.editor.as_ref())
            .and_then(|editor| {
                editor
                    .master_details
                    .get(&FieldPath::new("skills"))
                    .and_then(|md| {
                        md.detail_lists
                            .iter()
                            .find(|list| list.field.name == "skill_requirements")
                            .map(|list| list.button)
                    })
            });
        if let Some(requires_button) = requires_button {
            h.click_widget(requires_button);
            let _ = h.render();
            let _ = h.render();
            tour.shot(
                &mut h,
                "records",
                "skill-master-required-spells-modal",
                &format!("{desc} — Required spells modal open with four spell slots and a searchable spell list."),
            );
            h.send(Msg::Editor(EditorMsg::RefListSlotPick {
                doc: doc.clone(),
                slot: 0,
            }));
            let _ = h.render();
            tour.shot(
                &mut h,
                "pickers",
                "spell-picker",
                "Spell picker opened from the first slot of the Required spells modal in the skill master editor.",
            );
            h.send(Msg::Editor(EditorMsg::RefListSlotPickCancelled {
                doc: doc.clone(),
            }));
            let _ = h.render();
            h.send(Msg::Editor(EditorMsg::RefListResult {
                doc: doc.clone(),
                result: bevel::ModalResult::Cancel,
            }));
            let _ = h.render();
            if !m47_v1_used_by_shot(
                &mut tour,
                &mut h,
                &doc,
                "records",
                "skill-master-used-by",
                &desc,
            ) {
                tour.skip(
                    "Skill master references",
                    "skill master editor was not open",
                );
            }
        } else {
            tour.skip(
                "Skill master Required spells modal",
                "Required spells button was not found in the skill master editor",
            );
        }
    } else {
        tour.skip(
            "Skill master editor",
            "no skill_masters records in the test data",
        );
    }

    // Inn: one untabbed page with Spawn, Sleep, Alternate spawn and Questions.
    let inn_choice = u1_find_inn_with_map(&project)
        .or_else(|| m47_v1_sorted_keys(&project, "inns").first().cloned());
    let mut inn_doc_for_picker: Option<(DocKey, Key)> = None;
    if let Some(inn_key) = inn_choice {
        m47_v1_close_all_docs(&mut h);
        let doc = m47_v1_open_record(&mut h, "inns", &inn_key);
        let name = f7_record_name(&project, "inns", &inn_key);
        let desc = format!(
            "Inn record editor for {name} (`{}`), opened from the Inns table — Spawn, Sleep, Alternate spawn and Questions sections with map references.",
            inn_key.as_str()
        );
        m47_v1_capture_editor_tabs(&mut tour, &mut h, &doc, "records", "inn", &desc);
        if !m47_v1_used_by_shot(&mut tour, &mut h, &doc, "records", "inn-used-by", &desc) {
            tour.skip("Inn Used-by expanded", "inn editor has no Used-by section");
        }
        inn_doc_for_picker = Some((doc, inn_key));
    } else {
        tour.skip("Inn editor", "no inns records in the test data");
    }

    // Picker types: graphic picker, record ref picker and map picker.
    m47_v1_close_all_docs(&mut h);
    if let Some(item_key) = item_keys.get("weapon").cloned() {
        let doc = m47_v1_open_record(&mut h, "items", &item_key);
        h.send(Msg::Gfx(GfxMsg::OpenPicker {
            doc: doc.clone(),
            path: FieldPath::new("graphic_id"),
        }));
        let _ = h.render();
        let _ = h.render();
        if h.app().gfx_picker.is_some() {
            tour.shot(
                &mut h,
                "pickers",
                "graphic-picker",
                "Smart graphic picker opened from the Item editor Graphic field: thumbnail grid, filter and Used-by panel.",
            );
            h.send(Msg::Gfx(GfxMsg::PickerResult(bevel::ModalResult::Cancel)));
            let _ = h.render();
        } else {
            tour.skip(
                "Graphic picker",
                "picker dialog did not open from the item graphic field",
            );
        }
    }
    if let Some((shop_doc, _)) = shop_doc_for_pickers.clone() {
        h.send(Msg::Document(DocumentMsg::Open(shop_doc.clone())));
        let _ = h.render();
        h.send(Msg::Ref(RefMsg::OpenPicker {
            doc: shop_doc.clone(),
            path: FieldPath::new("class_requirement"),
            filter: None,
        }));
        let _ = h.render();
        let pick_list = h.app().ref_ui.picker.pick_list();
        if h.ui()[pick_list].is_open() {
            tour.shot(
                &mut h,
                "pickers",
                "record-ref-picker",
                "Record reference picker (searchable class list) opened from the Shop editor Class requirement reference field.",
            );
            h.send(Msg::Ref(RefMsg::Cancelled));
            let _ = h.render();
        } else {
            tour.skip(
                "Record reference picker",
                "class reference picker did not open",
            );
        }
    }
    if let Some((inn_doc, _)) = inn_doc_for_picker.clone() {
        h.send(Msg::Document(DocumentMsg::Open(inn_doc.clone())));
        let _ = h.render();
        h.send(Msg::Ref(RefMsg::OpenPicker {
            doc: inn_doc.clone(),
            path: FieldPath::new("spawn_map"),
            filter: None,
        }));
        let _ = h.render();
        let pick_list = h.app().ref_ui.picker.pick_list();
        if h.ui()[pick_list].is_open() {
            tour.shot(
                &mut h,
                "pickers",
                "map-picker",
                "Map reference picker (searchable map list) opened from the Inn editor Spawn map reference field.",
            );
            h.send(Msg::Ref(RefMsg::Cancelled));
            let _ = h.render();
        } else {
            tour.skip("Map picker", "map reference picker did not open");
        }
    }

    // ------------------------------------------------------------------
    // 5. Quests: no quest editor exists in this build
    // ------------------------------------------------------------------
    let mut quest_keys: Vec<Key> = project.quests.keys().cloned().collect();
    quest_keys.sort_by(|left, right| left.as_str().cmp(right.as_str()));
    if let Some(quest_key) = quest_keys.first().cloned() {
        m47_v1_close_all_docs(&mut h);
        let qdoc = DocKey::Quest(quest_key.clone());
        h.send(Msg::Document(DocumentMsg::Open(qdoc.clone())));
        let _ = h.render();
        let _ = h.render();
        tour.shot(
            &mut h,
            "quests",
            "placeholder",
            &format!("Quest `{}` opened from the Quests tree: this build only shows the placeholder Memo ('Quest editing arrives in a later milestone').", quest_key.as_str()),
        );
    } else {
        tour.skip(
            "Quest placeholder document",
            "no quests in the test project",
        );
    }
    tour.skip(
        "Quest editor (original .oqf dialect)",
        "not implemented in this build; opening a quest shows the placeholder document only",
    );
    tour.skip(
        "Quest editor (EO+ .eqf dialect)",
        "not implemented in this build and the imported test data contains only .oqf quests",
    );
    tour.skip(
        "Quest syntax highlighting, completion popup and quest pickers",
        "no quest editor exists in this build (M8)",
    );

    // ------------------------------------------------------------------
    // 6. Maps: town map, layers, grid, specs/legend, zoom, tooltips, warps
    // ------------------------------------------------------------------
    m47_v1_close_all_docs(&mut h);
    m47_v1_tree_clear_filter(&mut h);
    let town_map_key = find_town_map(&project).or_else(|| find_map_with_ground(&project));
    if let Some(map_key) = town_map_key {
        let doc = m47_v1_open_map(&mut h, &map_key);
        let map_name = f7_record_name(&project, "maps", &map_key);
        let base = format!("Map document for {map_name} (`{}`)", map_key.as_str());
        let _ = h.render();
        tour.shot(
            &mut h,
            "maps",
            "town-default",
            &format!(
                "{base} — default view at 100% zoom with all layers, overlays and NPCs visible."
            ),
        );
        let layers: Vec<String> = project
            .map_schema()
            .and_then(|schema| schema.map.as_ref())
            .map(|schema| {
                schema
                    .graphic_layers
                    .iter()
                    .map(|layer| layer.label.clone())
                    .collect()
            })
            .unwrap_or_default();
        for (index, label) in layers.iter().enumerate() {
            let Some(button) = m47_v1_map_doc(&h, &doc)
                .and_then(|map| map.layers_ui.as_ref())
                .and_then(|layers| layers.rows.get(index))
                .map(|row| row.eye)
            else {
                break;
            };
            h.click_widget(button);
            let _ = h.render();
            tour.shot(
                &mut h,
                "maps",
                &format!("layer-{}-off", m47_v1_slug(label)),
                &format!("{base} — layer-list eye for '{label}' switched off."),
            );
            h.click_widget(button);
            let _ = h.render();
        }
        h.send(Msg::Map(MapMsg::ToggleGrid {
            doc: doc.clone(),
            visible: true,
        }));
        let _ = h.render();
        tour.shot(
            &mut h,
            "maps",
            "iso-grid-on",
            &format!("{base} — Iso grid overlay switched on."),
        );
        h.send(Msg::Map(MapMsg::ToggleGrid {
            doc: doc.clone(),
            visible: false,
        }));
        h.send(Msg::Map(MapMsg::ToggleSpecs {
            doc: doc.clone(),
            visible: true,
        }));
        let _ = h.render();
        tour.shot(
            &mut h,
            "maps",
            "specs-legend",
            &format!("{base} — tile specs layer switched on with the spec legend panel visible."),
        );
        h.send(Msg::Map(MapMsg::ToggleSpecs {
            doc: doc.clone(),
            visible: false,
        }));
        for zoom in [25u16, 100, 400] {
            h.send(Msg::Map(MapMsg::SetZoom {
                doc: doc.clone(),
                zoom,
            }));
            let _ = h.render();
            tour.shot(
                &mut h,
                "maps",
                &format!("zoom-{zoom}"),
                &format!("{base} — zoom set to {zoom}%."),
            );
        }
        h.send(Msg::Map(MapMsg::SetZoom {
            doc: doc.clone(),
            zoom: 100,
        }));
        let _ = h.render();
    } else {
        tour.skip("Map documents", "no maps in the test data");
    }

    if let Some((stack_key, stack_tile, count)) = find_stacked_spawn_tile(&project) {
        let doc = m47_v1_open_map(&mut h, &stack_key);
        if m47_v1_map_hover_shot(
            &mut tour,
            &mut h,
            &doc,
            stack_tile,
            "maps",
            "stacked-spawn-tooltip",
            &format!(
                "Map `{}` — tile {stack_tile:?} has {count} stacked NPC spawns; hover tooltip lists every spawn.",
                stack_key.as_str()
            ),
        ) {
            // keep the screenshot description accurate; hover_text also includes other tile entities
        } else {
            tour.skip(
                "Stacked-spawn map tooltip",
                "map tile hover produced no screenshot",
            );
        }
    } else {
        tour.skip(
            "Stacked-spawn tooltip",
            "no tile with multiple stacked spawns in test data",
        );
    }

    if let Some((source_key, warp_tile, dest_key, _dest_tile)) = find_visible_warp(&project) {
        let doc = m47_v1_open_map(&mut h, &source_key);
        let _ = m47_v1_map_hover_shot(
            &mut tour,
            &mut h,
            &doc,
            warp_tile,
            "maps",
            "warp-hover",
            &format!(
                "Map `{}` — pointer hovering the warp tile {warp_tile:?} shows the warp destination hint/tooltip.",
                source_key.as_str()
            ),
        );
        h.send(Msg::Map(MapMsg::CenterOn {
            doc: doc.clone(),
            tile: Some(warp_tile),
        }));
        let _ = h.render();
        if let Some((point, _)) = m47_v1_map_tile_point(&h, &doc, warp_tile) {
            h.double_click(point);
            let _ = h.render();
            let _ = h.render();
            let dest_doc = DocKey::Map(dest_key.clone());
            let opened = h
                .app()
                .documents
                .iter()
                .any(|document| document.key == dest_doc);
            if opened {
                tour.shot(
                    &mut h,
                    "maps",
                    "after-warp-navigation",
                    &format!("After double-clicking the warp on `{}`, the destination map `{}` opened centred on its destination tile.", source_key.as_str(), dest_key.as_str()),
                );
            } else {
                tour.skip(
                    "Warp navigation result",
                    "double-clicking the warp did not open the destination map document",
                );
            }
        }
    } else {
        tour.skip(
            "Warp hover/navigation",
            "no warp with an existing destination in test data",
        );
    }

    if let Some((spawn_map, spawn_tile, spawn_npc)) = find_visible_spawn(&project) {
        let doc = m47_v1_open_map(&mut h, &spawn_map);
        let npc_name = f7_record_name(&project, "npcs", &spawn_npc);
        let _ = m47_v1_map_hover_shot(
            &mut tour,
            &mut h,
            &doc,
            spawn_tile,
            "maps",
            "npc-tooltip",
            &format!(
                "Map `{}` — pointer hovering the NPC spawn tile {spawn_tile:?} ({npc_name}) shows the map tile tooltip/hint.",
                spawn_map.as_str()
            ),
        );
    } else {
        tour.skip("Map NPC tooltip", "no visible NPC spawn in test data");
    }

    // ------------------------------------------------------------------
    // 7. Graphics: every library document, animation, resources, hover, tile maps
    // ------------------------------------------------------------------
    m47_v1_close_all_docs(&mut h);
    m47_v1_tree_clear_filter(&mut h);
    let mut gfx_files: Vec<String> = (1..=25).map(|n| format!("gfx{n:03}")).collect();
    gfx_files.retain(|file| !project.gfx_ids(file).is_empty());
    for file in &gfx_files {
        let doc = m47_v1_open_gfx(&mut h, file);
        let display = project.gfx_display_name(file);
        let selected = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.gfx.as_ref())
            .and_then(|gfx| gfx.selected);
        let _ = h.render();
        tour.shot(
            &mut h,
            "gfx",
            &format!("library-{file}"),
            &format!("Graphics library document for {display} (`{file}`) opened from the Graphics tree, with entry selection {selected:?}."),
        );
    }
    // Animated libraries with non-default actions.
    if !project.gfx_ids("gfx021").is_empty() {
        let doc = m47_v1_open_gfx(&mut h, "gfx021");
        h.send(Msg::Gfx(GfxMsg::DocSelect {
            doc: doc.clone(),
            row: 4,
        }));
        h.send(Msg::Gfx(GfxMsg::DocAction {
            doc: doc.clone(),
            row: 1,
        }));
        h.send(Msg::Gfx(GfxMsg::DocDirection {
            doc: doc.clone(),
            direction: Direction::Left,
        }));
        let _ = h.render();
        tour.shot(
            &mut h,
            "gfx",
            "gfx021-action-walk",
            "NPCs library (`gfx021`) with entry 4 selected, action set to Walk and direction Left (non-default animation state).",
        );
    }
    if !project.gfx_ids("gfx014").is_empty() {
        let doc = m47_v1_open_gfx(&mut h, "gfx014");
        h.send(Msg::Gfx(GfxMsg::DocAction {
            doc: doc.clone(),
            row: 1,
        }));
        let _ = h.render();
        tour.shot(
            &mut h,
            "gfx",
            "gfx014-action-walk",
            "Female Armor library (`gfx014`) with the animation action set to Walk (non-default action).",
        );
    }
    if !project.gfx_ids("gfx008").is_empty() {
        let doc = m47_v1_open_gfx(&mut h, "gfx008");
        h.send(Msg::Gfx(GfxMsg::DocAction {
            doc: doc.clone(),
            row: 2,
        }));
        h.send(Msg::Gfx(GfxMsg::DocGender {
            doc: doc.clone(),
            male: true,
        }));
        let _ = h.render();
        tour.shot(
            &mut h,
            "gfx",
            "gfx008-action-attack",
            "Character Bodies (`gfx008`) with skin 0 selected, male body and action Attack.",
        );
        h.send(Msg::Gfx(GfxMsg::DocResources {
            doc: doc.clone(),
            raw: true,
        }));
        let _ = h.render();
        let raw_row = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.gfx.as_ref())
            .and_then(|gfx| gfx.entries.iter().position(|entry| entry.id == 101))
            .unwrap_or(0);
        h.send(Msg::Gfx(GfxMsg::DocSelect {
            doc: doc.clone(),
            row: raw_row,
        }));
        let _ = h.render();
        tour.shot(
            &mut h,
            "gfx",
            "gfx008-resources-mode",
            "Character Bodies (`gfx008`) with the Resources toggle on: raw bitmap resources are listed and resource 101 is selected.",
        );
        h.send(Msg::Gfx(GfxMsg::DocResources {
            doc: doc.clone(),
            raw: false,
        }));
        let _ = h.render();
    }
    if !project.gfx_ids("gfx025").is_empty() {
        let doc = m47_v1_open_gfx(&mut h, "gfx025");
        h.send(Msg::Gfx(GfxMsg::DocPreviewHover {
            doc: doc.clone(),
            hovered: true,
        }));
        let _ = h.render();
        tour.shot(
            &mut h,
            "gfx",
            "gfx025-icon-hover",
            "Spell Icons (`gfx025`) with the preview in its hover state (hover icon frame shown in the client panel excerpt).",
        );
        h.send(Msg::Gfx(GfxMsg::DocPreviewHover {
            doc,
            hovered: false,
        }));
        let _ = h.render();
    }
    if !project.gfx_ids("gfx003").is_empty() {
        let usage_index = MapUsageIndex::build(&project);
        let tile_resource = g2_index_usage_first(&project, &usage_index, "gfx003");
        if let Some(resource) = tile_resource {
            let doc = m47_v1_open_gfx(&mut h, "gfx003");
            let row = h
                .app()
                .documents
                .iter()
                .find(|document| document.key == doc)
                .and_then(|document| document.gfx.as_ref())
                .and_then(|gfx| {
                    gfx.visible
                        .iter()
                        .position(|entry| gfx.entries[*entry].id == resource)
                });
            if let Some(row) = row {
                h.send(Msg::Gfx(GfxMsg::DocSelect {
                    doc: doc.clone(),
                    row,
                }));
                w2_settle_thumbs(&mut h);
                let _ = h.render();
                tour.shot(
                    &mut h,
                    "gfx",
                    "gfx003-tile-map-list",
                    &format!("Map Tiles (`gfx003`) with tile resource {resource} selected; the Used-by panel lists the maps that use the tile."),
                );
            } else {
                tour.skip(
                    "Tile map list",
                    "used gfx003 tile row was not found in the library",
                );
            }
        } else {
            tour.skip("Tile map list", "no gfx003 resource is used by maps");
        }
    }

    // ------------------------------------------------------------------
    // 8. Client data: EDF strings and EHF help pages (not implemented)
    // ------------------------------------------------------------------
    m47_v1_close_all_docs(&mut h);
    m47_v1_tree_clear_filter(&mut h);
    let string_node = project
        .client_files
        .keys()
        .find(|relative| relative.starts_with("strings/") && relative.ends_with(".toml"))
        .map(|relative| format!("string:{relative}"));
    let help_node = project
        .client_files
        .keys()
        .find(|relative| relative.starts_with("help/") && relative.ends_with(".txt"))
        .map(|relative| format!("help:{relative}"));
    if m47_v1_tree_expand(&mut h, "table:strings") {
        if let Some(node_key) = &string_node {
            let tree = h.app().project_tree;
            if let Some(node) = h.ui()[tree].find(node_key) {
                h.ui()[tree].select(Some(node));
                h.send(Msg::Tree(TreeMsg::Activate(node)));
                let _ = h.render();
                let status = h.app().status;
                let message = h.ui()[status].text(0).unwrap_or("").to_owned();
                tour.shot(
                    &mut h,
                    "client",
                    "strings-attempt",
                    &format!("Client Strings (EDF) tree expanded and a string file row activated; status bar says: '{message}' — no EDF string document editor exists in this build."),
                );
            }
        }
        tour.skip(
            "EDF client strings document editor",
            "not implemented in this build; activating a Client Strings row only shows a status message",
        );
    }
    if m47_v1_tree_expand(&mut h, "table:help") {
        if let Some(node_key) = &help_node {
            let tree = h.app().project_tree;
            if let Some(node) = h.ui()[tree].find(node_key) {
                h.ui()[tree].select(Some(node));
                h.send(Msg::Tree(TreeMsg::Activate(node)));
                let _ = h.render();
                let status = h.app().status;
                let message = h.ui()[status].text(0).unwrap_or("").to_owned();
                tour.shot(
                    &mut h,
                    "client",
                    "help-attempt",
                    &format!("Help Pages (EHF) tree expanded and a help page row activated; status bar says: '{message}' — no EHF help page editor exists in this build."),
                );
            }
        }
        tour.skip(
            "EHF client help page document editor",
            "not implemented in this build; activating a Help Pages row only shows a status message",
        );
    }
    tour.skip(
        "Other client file editors",
        "no client data editors exist in this build",
    );

    // ------------------------------------------------------------------
    // 9. Formulas, simulator, validation filters, output, about, prompts
    // ------------------------------------------------------------------
    m47_v1_close_all_docs(&mut h);
    m47_v1_tree_clear_filter(&mut h);
    h.send(Msg::Document(DocumentMsg::Open(DocKey::Formulas)));
    let _ = h.render();
    let _ = h.render();
    if let Some(formula) = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == DocKey::Formulas)
        .and_then(|document| document.formula.as_ref())
        && let Some(row) = formula
            .items
            .iter()
            .position(|(field, _)| field.to_string() == "hit_rate")
    {
        h.send(Msg::Formula(FormulaMsg::Select {
            doc: DocKey::Formulas,
            row,
        }));
        let _ = h.render();
    }
    tour.shot(
        &mut h,
        "formulas",
        "editor",
        "Formulas document opened from the Formulas tree root: formula list, expression editor, sample variables, live result and the Open Combat Simulator button.",
    );
    if let Some(button) = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == DocKey::Formulas)
        .and_then(|document| document.formula.as_ref())
        .map(|formula| formula.open_simulator_button)
    {
        h.click_widget(button);
        let _ = h.render();
        h.send(Msg::Sim(SimMsg::Run {
            owner: DocKey::Simulator,
        }));
        let _ = h.render();
        let _ = h.render();
        tour.shot(
            &mut h,
            "formulas",
            "simulator-opened",
            "The Formulas document's Open Combat Simulator button opens the standalone Combat Simulator document, run with its result grid and histogram.",
        );
    }

    // Combat Simulator document: one screenshot per mode after Run.
    let sim_npc = project
        .tables
        .get("npcs")
        .and_then(|npcs| {
            npcs.iter().find_map(|(key, record)| {
                let npc = NpcStats::from_record(&project, None, record);
                (project.npc_is_fightable(record) && !npc.name.trim().is_empty())
                    .then(|| key.clone())
            })
        })
        .or_else(|| m47_v1_sorted_keys(&project, "npcs").first().cloned());
    let sim_class = m47_v1_sorted_keys(&project, "classes").first().cloned();
    let sim_items = project.tables.get("items");
    let sim_weapon = sim_items.and_then(|items| {
        items.iter().find_map(|(key, record)| {
            (ItemStats::from_record(&project, None, record).item_type == 10).then(|| key.clone())
        })
    });
    let sim_armor = sim_items.and_then(|items| {
        items.iter().find_map(|(key, record)| {
            (ItemStats::from_record(&project, None, record).item_type == 12).then(|| key.clone())
        })
    });
    let sim_attack_spell = project.tables.get("spells").and_then(|spells| {
        spells.iter().find_map(|(key, record)| {
            (SpellStats::from_record(&project, None, record).skill_type == 1).then(|| key.clone())
        })
    });
    let sim_heal_spell = project.tables.get("spells").and_then(|spells| {
        spells.iter().find_map(|(key, record)| {
            (SpellStats::from_record(&project, None, record).skill_type == 0).then(|| key.clone())
        })
    });
    // Give the simulator document the available centre height.
    h.send(Msg::View(ViewMsg::TogglePanel(PanelKind::Problems)));
    h.send(Msg::View(ViewMsg::TogglePanel(PanelKind::Output)));
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::CombatSimulator));
    let _ = h.render();
    let sim_doc = DocKey::Simulator;
    if let Some(class) = sim_class.clone() {
        h.send(Msg::Sim(SimMsg::Picked {
            owner: sim_doc.clone(),
            pick: FormulaPick::Class,
            key: Some(class),
        }));
    }
    if let Some(defender) = sim_npc.clone() {
        h.send(Msg::Sim(SimMsg::Picked {
            owner: sim_doc.clone(),
            pick: FormulaPick::Defender,
            key: Some(defender),
        }));
    }
    if let Some(weapon) = sim_weapon.clone() {
        h.send(Msg::Sim(SimMsg::Picked {
            owner: sim_doc.clone(),
            pick: FormulaPick::Slot(EquipSlot::Weapon),
            key: Some(weapon),
        }));
    }
    if let Some(armor) = sim_armor.clone() {
        h.send(Msg::Sim(SimMsg::Picked {
            owner: sim_doc.clone(),
            pick: FormulaPick::Slot(EquipSlot::Armor),
            key: Some(armor),
        }));
    }
    for mode in crate::sim_panel::SimMode::ALL {
        h.send(Msg::Sim(SimMsg::Mode {
            owner: sim_doc.clone(),
            row: mode.index(),
        }));
        match mode {
            crate::sim_panel::SimMode::SpellNpc => {
                h.send(Msg::Sim(SimMsg::Picked {
                    owner: sim_doc.clone(),
                    pick: FormulaPick::Spell,
                    key: sim_attack_spell.clone(),
                }));
            }
            crate::sim_panel::SimMode::Heal => {
                h.send(Msg::Sim(SimMsg::Picked {
                    owner: sim_doc.clone(),
                    pick: FormulaPick::Spell,
                    key: sim_heal_spell.clone(),
                }));
            }
            _ => {}
        }
        h.send(Msg::Sim(SimMsg::Run {
            owner: sim_doc.clone(),
        }));
        let _ = h.render();
        let _ = h.render();
        tour.shot(
            &mut h,
            "simulator",
            &format!("mode-{}", m47_v1_slug(mode.label())),
            &format!("Combat Simulator document (Tools > Combat Simulator) with mode '{}' selected and Run executed; results grid and histogram shown (Problems/Output panels hidden for room).", mode.label()),
        );
    }
    h.send(Msg::View(ViewMsg::ResetLayout));
    let _ = h.render();

    // Problems panel edge cases: trigger a warning by editing a record, then filter.
    m47_v1_close_all_docs(&mut h);
    let friendly_npc = m47_v1_find_by_enum(&project, "npcs", "type", "Friendly");
    if let Some(npc_key) = friendly_npc {
        let doc = m47_v1_open_record(&mut h, "npcs", &npc_key);
        let old_type = project
            .tables
            .get("npcs")
            .and_then(|npcs| npcs.get(&npc_key))
            .and_then(|record| record.get("type"))
            .cloned()
            .unwrap_or(Value::Enum("Friendly".to_owned()));
        h.send(Msg::Command(CommandMsg::Apply {
            doc: doc.clone(),
            command: Command::SetValue {
                target: RecordRef::new("npcs", npc_key.clone()),
                path: FieldPath::new("type"),
                old: old_type,
                new: Value::Enum("Shop".to_owned()),
            },
            coalesce: false,
        }));
        let _ = h.render();
        h.run_timers_after(Duration::from_millis(320));
        let _ = h.render();
        let problems_panel = h.app().problems_panel;
        h.ui().activate_panel(problems_panel);
        let _ = h.render();
        tour.shot(
            &mut h,
            "problems",
            "all-with-warning",
            &format!("Problems panel unfiltered after changing friendly NPC `{}` to type Shop (which produces a behavior-target-missing warning through live validation).", npc_key.as_str()),
        );
        for (label, show_error, show_warning, show_info) in [
            ("filter-errors", true, false, false),
            ("filter-warnings", false, true, false),
            ("filter-info", false, false, true),
        ] {
            h.send(Msg::Problems(ProblemsMsg::SetSeverity(
                Severity::Error,
                show_error,
            )));
            h.send(Msg::Problems(ProblemsMsg::SetSeverity(
                Severity::Warning,
                show_warning,
            )));
            h.send(Msg::Problems(ProblemsMsg::SetSeverity(
                Severity::Info,
                show_info,
            )));
            let _ = h.render();
            let problems_list = h.app().problems_list;
            let visible_rows = h.ui()[problems_list].len();
            tour.shot(
                &mut h,
                "problems",
                label,
                &format!("Problems panel filtered via the severity toggles: Errors={show_error}, Warnings={show_warning}, Info={show_info}; {visible_rows} rows visible."),
            );
        }
        for severity in [Severity::Error, Severity::Warning, Severity::Info] {
            h.send(Msg::Problems(ProblemsMsg::SetSeverity(severity, true)));
        }
        let _ = h.render();
        h.send(Msg::Menu(MenuMsg::Undo));
        let _ = h.render();
        h.run_timers_after(Duration::from_millis(320));
        let _ = h.render();
    } else {
        tour.skip(
            "Problems warning state",
            "no friendly NPC found to trigger a validation warning",
        );
    }

    // Output pane.
    let output_panel = h.app().output_panel;
    h.ui().activate_panel(output_panel);
    let _ = h.render();
    tour.shot(
        &mut h,
        "panels",
        "output-pane",
        "Output panel activated (bottom dock) showing the session log lines: ready, project load, opened documents.",
    );
    let problems_panel = h.app().problems_panel;
    h.ui().activate_panel(problems_panel);
    let _ = h.render();
    tour.skip(
        "Git panel",
        "no Git panel/tab exists in this build (no status, history or diff panel); the Git menu items are disabled placeholders",
    );
    tour.skip(
        "Settings / preferences dialog",
        "no Settings dialog exists in this build; Tools > Options is a disabled placeholder",
    );

    // About dialog.
    h.send(Msg::Help(HelpMsg::About));
    let _ = h.render();
    let _ = h.render();
    if h.find::<Button<Msg>>("OK").is_some() {
        tour.shot(
            &mut h,
            "dialogs",
            "about",
            "Help > About EO Studio information message box (EO Studio version and bevel version).",
        );
        h.press_key(InputKey::Escape, Modifiers::NONE);
        let _ = h.render();
    } else {
        tour.skip("About dialog", "Help > About did not open a message box");
    }
    tour.skip(
        "Export / Build dialogs",
        "no export or build dialogs exist in this build; Build and Project > Import/Export menu items are disabled placeholders",
    );
    tour.skip(
        "Delete referenced-record warning dialog",
        "record deletion is not implemented in this build; the tree context menu Delete item is disabled and nothing cascades",
    );

    // Unsaved-changes prompt on close.
    m47_v1_close_all_docs(&mut h);
    let prompt_item = item_keys
        .get("weapon")
        .cloned()
        .or_else(|| m47_v1_sorted_keys(&project, "items").first().cloned());
    let mut prompt_doc: Option<(DocKey, FieldPath, String)> = None;
    if let Some(item_key) = prompt_item {
        let doc = m47_v1_open_record(&mut h, "items", &item_key);
        let old_name = match project
            .tables
            .get("items")
            .and_then(|items| items.get(&item_key))
        {
            Some(record) => match record.get("name") {
                Some(Value::Str(name)) => name.clone(),
                _ => String::new(),
            },
            None => String::new(),
        };
        h.send(Msg::Editor(EditorMsg::Str {
            doc: doc.clone(),
            path: FieldPath::new("name"),
            value: format!("{old_name} (tour edit)"),
            coalesce: false,
        }));
        let _ = h.render();
        h.press_key(InputKey::F(4), Modifiers::CTRL);
        let _ = h.render();
        let _ = h.render();
        if h.find::<Button<Msg>>("Yes").is_some() {
            tour.shot(
                &mut h,
                "dialogs",
                "unsaved-close-prompt",
                "Prompt shown when closing a dirty item document with Ctrl+F4: 'Save changes to <title>?' with Yes / No / Cancel.",
            );
            h.press_key(InputKey::Escape, Modifiers::NONE);
            let _ = h.render();
            prompt_doc = Some((doc, FieldPath::new("name"), old_name));
        } else {
            tour.skip(
                "Unsaved-changes prompt on close",
                "Ctrl+F4 on a dirty document did not open the save prompt",
            );
            h.send(Msg::Menu(MenuMsg::Undo));
            let _ = h.render();
        }
    }

    // ------------------------------------------------------------------
    // 10. Undo/redo state visible in the Edit menu after an edit
    // ------------------------------------------------------------------
    if let Some((doc, path, old_name)) = prompt_doc {
        // Undo the prompt edit first so the document is clean, then make a new edit.
        h.send(Msg::Menu(MenuMsg::Undo));
        let _ = h.render();
        h.send(Msg::Editor(EditorMsg::Str {
            doc: doc.clone(),
            path: path.clone(),
            value: format!("{old_name} (edit menu state)"),
            coalesce: false,
        }));
        let _ = h.render();
        m47_v1_menu_shot(
            &mut tour,
            &mut h,
            "menus",
            "edit-after-edit",
            'e',
            "Edit menu after an edit: Undo is enabled, Redo disabled.",
        );
        h.send(Msg::Menu(MenuMsg::Undo));
        let _ = h.render();
        m47_v1_menu_shot(
            &mut tour,
            &mut h,
            "menus",
            "edit-after-undo",
            'e',
            "Edit menu after Undo: Undo is disabled (single edit) and Redo is enabled.",
        );
        h.send(Msg::Menu(MenuMsg::Redo));
        let _ = h.render();
        h.send(Msg::Menu(MenuMsg::Undo));
        let _ = h.render();
    } else {
        tour.skip(
            "Edit menu Undo/Redo state",
            "no editable document was available for the undo/redo menu screenshots",
        );
    }

    // Window menu now has open documents.
    m47_v1_close_all_docs(&mut h);
    if let Some(item_key) = item_keys
        .get("weapon")
        .cloned()
        .or_else(|| m47_v1_sorted_keys(&project, "items").first().cloned())
    {
        let _ = m47_v1_open_record(&mut h, "items", &item_key);
        if let Some(map_key) = find_town_map(&project) {
            let _ = m47_v1_open_map(&mut h, &map_key);
        }
        let _ = h.render();
        let _ = m47_v1_menu_shot(
            &mut tour,
            &mut h,
            "menus",
            "window-with-documents",
            'w',
            "Window menu with open documents listed after opening an item and a map.",
        );
    }

    // ------------------------------------------------------------------
    // Main record editors at 900x700 and 1440x900
    // ------------------------------------------------------------------
    drop(h);
    let item_key = item_keys
        .get("weapon")
        .cloned()
        .or_else(|| m47_v1_sorted_keys(&project, "items").first().cloned());
    let npc_key = npc_keys
        .get("monster-aggressive")
        .cloned()
        .or_else(|| m47_v1_sorted_keys(&project, "npcs").first().cloned());
    let spell_key = m46_find_heal_spell(&project)
        .or_else(|| m47_v1_sorted_keys(&project, "spells").first().cloned());
    let class_key = m47_v1_sorted_keys(&project, "classes").first().cloned();
    let size_editors: Vec<(&str, &str, Option<Key>, Option<&str>)> = vec![
        ("item", "items", item_key, Some("General")),
        ("npc", "npcs", npc_key, Some("General")),
        ("spell", "spells", spell_key, Some("General")),
        ("class", "classes", class_key, None),
        (
            "shop",
            "shops",
            shop_doc_for_pickers.as_ref().map(|(_, key)| key.clone()),
            Some("General"),
        ),
        (
            "inn",
            "inns",
            inn_doc_for_picker.as_ref().map(|(_, key)| key.clone()),
            None,
        ),
        (
            "skill-master",
            "skill_masters",
            master_choice.as_ref().map(|(key, _)| key.clone()),
            None,
        ),
    ];
    for (label, width, height) in [("900x700", 900u32, 700u32), ("1440x900", 1440, 900)] {
        set_startup_path_for_test(Some(project_dir.clone()));
        let mut sh = Harness::<App>::new(width, height).expect("a GPU adapter");
        while sh.app().open.is_none() {
            assert!(
                sh.wait_for_message(Duration::from_secs(30)),
                "project load did not deliver a message"
            );
        }
        let main_form = sh.app().form;
        sh.ui()
            .set_form_size(main_form, width as i32, height as i32);
        let _ = sh.render();
        let _ = sh.render();
        for (name, table, key, primary_tab) in &size_editors {
            let Some(key) = key else {
                tour.skip(
                    &format!("{name} editor at {label}"),
                    "representative record was not available",
                );
                continue;
            };
            let doc = m47_v1_open_record(&mut sh, table, key);
            if let Some(tab) = primary_tab {
                let _ = m47_v1_select_tab(&mut sh, &doc, tab);
            }
            m47_v1_scroll_top(&mut sh, &doc);
            let _ = sh.render();
            let _ = sh.render();
            let record_name = f7_record_name(&project, table, key);
            tour.shot(
                &mut sh,
                "sizes",
                &format!("{label}-{name}"),
                &format!(
                    "Main {name} record editor ({record_name}, `{}`) at {label} window size.",
                    key.as_str()
                ),
            );
        }
    }

    tour.write_index();
    eprintln!(
        "M4.7 V1 screenshot tour: {} screenshots, {} skipped -> {}",
        tour.entries.len(),
        tour.skipped.len(),
        M47_V1_TOUR_DIR
    );
}
