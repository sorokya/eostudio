use super::harness::*;

use crate::dialogs::messages::WorkMsg;
use crate::map_edit::{MapEditMsg, layers::LayerId, tools::Tool};
use crate::msg::{BulkMsg, PaintMsg, QuestMsg, SchemaMsg};
use bevel::{Edit, ModalResult, MouseButtons, MouseEvent, MouseKind};
use eostudio_core::index::{RefSite, Source};

// ---------------------------------------------------------------------------
// M4.7 V1: complete UI/UX screenshot tour
// ---------------------------------------------------------------------------

fn m47_v1_tour_dir() -> PathBuf {
    review_dir().join("m47-tour")
}

struct M47Tour {
    dir: PathBuf,
    entries: Vec<(String, String)>,
    skipped: Vec<(String, String)>,
    next: usize,
    written: bool,
}

impl M47Tour {
    fn new() -> Self {
        let dir = m47_v1_tour_dir();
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
        let text = format!("{}\n", text.trim_end());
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
#[ignore = "M4.7 V1 screenshot tour (writes PNGs to target/review; run with --ignored)"]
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
            "File menu with no project open: New Project..., Open Project..., Recent Projects and Exit enabled; Save and Close Project disabled.",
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
        let _ = h.render();
        if h.app().new_project_dialog.is_some() {
            tour.shot(
                &mut h,
                "dialogs",
                "new-project-dialog",
                "File > New Project dialog: Folder, Name, schema Preset, git init option and Create / Cancel.",
            );
            h.send(Msg::Work(WorkMsg::NewProjectResult(ModalResult::Cancel)));
            let _ = h.render();
        } else {
            tour.skip(
                "New Project dialog",
                "File > New Project did not open the dialog",
            );
        }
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
            "Import dialog",
            "Project > Import opens the single Import Project Data dialog with file/folder sources and auto-detection; the tour captures it in the next section",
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
        ("project", 'p', "Project menu: Validate, Import and Export"),
        (
            "build",
            'b',
            "Build menu: the four default build targets, Build Project and Build All",
        ),
        (
            "git",
            'g',
            "Git menu: Commit, Pull/Push/Fetch, branches, History and Initialize Repository",
        ),
        ("tools", 't', "Tools menu: Options"),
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
                    "right-click on a table node opened no context menu",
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

    // Hover tooltips: item, NPC, spell and map.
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
                    "map tree node registered no tooltip source",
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
        m47_v1_scroll_top(&mut h, &doc);
        let _ = h.render();
        tour.shot(
            &mut h,
            "records",
            "shop-general",
            &format!("{base} — single panel with Trades and Crafts."),
        );
        h.send(Msg::Editor(EditorMsg::GridSelected {
            doc: doc.clone(),
            path: FieldPath::new("crafts"),
            row: craft_index,
        }));
        let _ = h.render();
        if let Some(crafts) = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.editor.as_ref())
            .and_then(|editor| editor.grids.get(&FieldPath::new("crafts")))
            .map(|grid| grid.grid)
        {
            h.ui()[crafts].select(Some((craft_index, 1)));
            let _ = h.render();
        }
        let _ = h.render();
        tour.shot(
            &mut h,
            "records",
            "shop-crafts-nested-ingredient",
            &format!("{base} — craft row {craft_index} selected with its ingredient slot columns."),
        );
        let _ = m47_v1_used_by_shot(&mut tour, &mut h, &doc, "records", "shop-used-by", &base);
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
                &format!("{desc} — Required spells dialog open with a filter box and a checklist of spells with icons (up to four)."),
            );
            h.send(Msg::Editor(EditorMsg::RefListFilter {
                doc: doc.clone(),
                text: "Heal".into(),
            }));
            let _ = h.render();
            tour.shot(
                &mut h,
                "pickers",
                "spell-list",
                "Required spells dialog filtered to Heal with the spell icon checklist.",
            );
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

    // Inn: one untabbed page with Spawn, Sleep, Alternate Spawn and Questions.
    let inn_choice = u1_find_inn_with_map(&project)
        .or_else(|| m47_v1_sorted_keys(&project, "inns").first().cloned());
    let mut inn_doc_for_picker: Option<(DocKey, Key)> = None;
    if let Some(inn_key) = inn_choice {
        m47_v1_close_all_docs(&mut h);
        let doc = m47_v1_open_record(&mut h, "inns", &inn_key);
        let name = f7_record_name(&project, "inns", &inn_key);
        let desc = format!(
            "Inn record editor for {name} (`{}`), opened from the Inns table — Spawn, Sleep, Alternate Spawn and Questions sections with map references.",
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
    // 5. Quests: source editor Memo and read-only state-flow graph tab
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
            "editor",
            &format!("Quest `{}` opened from the Quests tree: quest editor source Memo with highlighting, reference chips and completion, plus the state-flow graph tab.", quest_key.as_str()),
        );
    } else {
        tour.skip("Quest editor document", "no quests in the test project");
    }
    tour.skip(
        "Quest editor (EO+ .eqf dialect)",
        "the imported test data contains only .oqf quests; the same quest editor opens .eqf sources and can translate dialects",
    );
    tour.skip(
        "Quest syntax highlighting, completion popup and quest pickers",
        "covered by the quest editor screenshots in the M8 C/D test suite",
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
            let Some(canvas) = m47_v1_map_doc(&h, &doc)
                .and_then(|map| map.layers_ui.as_ref())
                .map(|layers| layers.canvas)
            else {
                break;
            };
            let Some(rect) = h.widget_rect(canvas) else {
                break;
            };
            let toggle = Point::new(
                rect.x + crate::map_edit::layers::TOGGLE_X + 6,
                rect.y
                    + crate::map_edit::layers::HEADER_HEIGHT
                    + index as i32 * crate::map_edit::layers::ROW_HEIGHT
                    + crate::map_edit::layers::ROW_HEIGHT / 2,
            );
            h.click(toggle);
            let _ = h.render();
            tour.shot(
                &mut h,
                "maps",
                &format!("layer-{}-off", m47_v1_slug(label)),
                &format!("{base} — layer-list visibility checkbox for '{label}' switched off."),
            );
            h.click(toggle);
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
                    &format!("After double-clicking the warp on `{}`, the destination map `{}` opened centered on its destination tile.", source_key.as_str(), dest_key.as_str()),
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
    // 8. Client data: EDF string table editor and EHF help page editor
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
    if m47_v1_tree_expand(&mut h, "table:strings")
        && let Some(node_key) = &string_node
    {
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
                "strings-editor",
                &format!("Client Strings (EDF) editor opened for `{node_key}`: filter box and editable line grid (status bar: '{message}')."),
            );
        }
    }
    if m47_v1_tree_expand(&mut h, "table:help")
        && let Some(node_key) = &help_node
    {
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
                "help-editor",
                &format!("Help Pages (EHF) editor opened for `{node_key}`: editable EHF source and the 0.3.29K help window preview (status bar: '{message}')."),
            );
        }
    }
    tour.skip(
        "Other client file editors",
        "client files other than EDF string tables and EHF help pages stay passthrough files",
    );

    // ------------------------------------------------------------------
    // 9. Formulas, validation filters, output, about, prompts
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
        "Formulas document opened from the Formulas tree root: formula list, expression editor, sample variables and live result.",
    );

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
        "the tour project is not a Git repository; in a repository the Git panel shows changed files, branch switching, the commit box, and opens history and semantic diff documents",
    );
    tour.skip(
        "Settings / preferences dialog",
        "Tools > Options opens the Settings dialog for default folders, layout reset and recent projects",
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
        "Project > Export opens the Export Project dialog (format, output folder, id policy) and Build > Build Project opens the Build dialog for named targets; the tour does not start a build here",
    );
    tour.skip(
        "Delete referenced-record warning dialog",
        "deleting a referenced record opens the Delete dialog listing every reference with links to each one; nothing cascades (D17)",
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
        h.press_key(InputKey::F(4), command_modifiers());
        let _ = h.render();
        let _ = h.render();
        if h.find::<Button<Msg>>("Save").is_some() {
            tour.shot(
                &mut h,
                "dialogs",
                "unsaved-close-prompt",
                "Prompt shown when closing a dirty item document with Ctrl+F4, listing the unsaved document with Save / Don't Save / Cancel.",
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
        m47_v1_tour_dir().display()
    );
}

// ---------------------------------------------------------------------------
// M11 D: final screenshot tour 1280x800
// ---------------------------------------------------------------------------

fn m11_final_dir() -> PathBuf {
    review_dir().join("final")
}

struct M11FinalTour {
    dir: PathBuf,
    entries: Vec<(String, String)>,
    skipped: Vec<(String, String)>,
    next: u32,
    written: bool,
}

impl M11FinalTour {
    fn new() -> Self {
        let dir = m11_final_dir();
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

    fn shot(&mut self, h: &mut Harness<App>, name: &str, description: &str) -> String {
        let filename = format!("{:02}-{name}.png", self.next);
        self.next += 1;
        save_app_screenshot(h, &format!("final/{filename}"));
        self.entries
            .push((filename.clone(), description.to_owned()));
        filename
    }

    fn skip(&mut self, item: &str, reason: &str) {
        self.skipped.push((item.to_owned(), reason.to_owned()));
    }

    fn write_index(&mut self) {
        let mut text = String::from("# M11 final screenshot tour\n\n");
        text.push_str(&format!(
            "{} screenshots captured by `m11_final_tour`.\n\n",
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
        let text = format!("{}\n", text.trim_end());
        let _ = fs::write(self.dir.join("index.md"), text);
        self.written = true;
    }
}

impl Drop for M11FinalTour {
    fn drop(&mut self) {
        if !self.written {
            self.write_index();
        }
    }
}

fn m11_wait_until(h: &mut Harness<App>, label: &str, mut done: impl FnMut(&App) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(240);
    while !done(h.app()) {
        assert!(Instant::now() < deadline, "timed out waiting for {label}");
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
}

fn m11_dialog_button(h: &mut Harness<App>, caption: &str) -> Option<Handle<Button<Msg>>> {
    h.widgets::<Button<Msg>>().into_iter().find(|button| {
        h.ui()[*button].caption().replace('&', "") == caption && h.widget_rect(*button).is_some()
    })
}

fn m11_set_edit(h: &mut Harness<App>, handle: Handle<Edit<Msg>>, text: &str) {
    h.ui()[handle].set_text(text);
}

fn m11_git(dir: &Path, args: &[&str]) -> String {
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_CONFIG_GLOBAL", null_config_path())
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "Final Tour")
        .env("GIT_AUTHOR_EMAIL", "final-tour@example.test")
        .env("GIT_COMMITTER_NAME", "Final Tour")
        .env("GIT_COMMITTER_EMAIL", "final-tour@example.test")
        .env("GIT_AUTHOR_DATE", "2026-01-02T03:04:05+0000")
        .env("GIT_COMMITTER_DATE", "2026-01-02T03:04:05+0000")
        .output()
        .expect("run system git");
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn m11_mutate_project_for_git(project_dir: &Path) {
    let root = project_dir.to_string_lossy().into_owned();
    let mut project = Project::load(&NativeFs, &root).expect("load imported project");
    let item_key = m47_v1_sorted_keys(&project, "items")
        .into_iter()
        .next()
        .expect("an item");
    if let Some(record) = project
        .tables
        .get("items")
        .and_then(|items| items.get(&item_key))
        .cloned()
    {
        let mut updated = record;
        let base = match updated.get("name") {
            Some(Value::Str(name)) => name.clone(),
            _ => "Item".to_owned(),
        };
        updated.insert("name".into(), Value::Str(format!("{base} (final tour)")));
        let graphic = match updated.get("graphic_id") {
            Some(Value::Int(graphic)) => *graphic + 1,
            _ => 101,
        };
        updated.insert("graphic_id".into(), Value::Int(graphic));
        project.insert_record("items", item_key, updated);
    }
    let map_key = find_town_map(&project)
        .or_else(|| project.map_documents.keys().next().cloned())
        .expect("a map");
    if let Some(schema) = project.map_schema().cloned() {
        let map = project
            .map_document_mut(&map_key)
            .expect("map document exists");
        let center = (
            map_model::map_width(map, &schema) / 2,
            map_model::map_height(map, &schema) / 2,
        );
        let mut best: Option<(i32, (i32, i32), i32)> = None;
        if let Some(ground) = map.graphic_layers.get_mut("ground") {
            for row in &mut ground.rows {
                for tile in &mut row.tiles {
                    if tile.graphic == 0 {
                        continue;
                    }
                    let distance = (tile.x - center.0).abs() + (row.y - center.1).abs();
                    if best.is_none_or(|(best_distance, _, _)| distance < best_distance) {
                        best = Some((distance, (tile.x, row.y), tile.graphic));
                    }
                }
            }
        }
        if let Some((_, (tx, ty), graphic)) = best
            && let Some(ground) = map.graphic_layers.get_mut("ground")
            && let Some(tile) = ground
                .rows
                .iter_mut()
                .find(|row| row.y == ty)
                .and_then(|row| row.tiles.iter_mut().find(|tile| tile.x == tx))
        {
            tile.graphic = if graphic == 101 { 102 } else { 101 };
        }
    }
    project
        .save(&NativeFs, &root)
        .expect("save mutated project");
}

fn m11_item_with_refs(project: &Project, refs: &RefIndex) -> Option<Key> {
    let items = project.tables.get("items")?;
    let mut best: Option<(usize, Key)> = None;
    for key in items.keys() {
        let sites: Vec<RefSite> = refs.refs_to("items", key).to_vec();
        if sites.is_empty() {
            continue;
        }
        let mut score = sites.len();
        if sites
            .iter()
            .any(|site| matches!(site.source, Source::Record { .. } | Source::Attached { .. }))
        {
            score += 100;
        }
        if sites
            .iter()
            .any(|site| matches!(site.source, Source::Map { .. }))
        {
            score += 10;
        }
        if best
            .as_ref()
            .is_none_or(|(best_score, _)| score > *best_score)
        {
            best = Some((score, key.clone()));
        }
    }
    best.map(|(_, key)| key)
}

fn m11_center_on(h: &mut Harness<App>, doc: &DocKey, tile: (i32, i32)) {
    h.send(Msg::Map(MapMsg::CenterOn {
        doc: doc.clone(),
        tile: Some(tile),
    }));
    let _ = h.render();
}

fn m11_send_map_edit(h: &mut Harness<App>, doc: &DocKey, edit: MapEditMsg) {
    h.send(Msg::Map(MapMsg::Edit {
        doc: doc.clone(),
        edit,
    }));
    let _ = h.render();
}

#[test]
#[ignore = "M11 final screenshot tour (writes PNGs to target/review; run with --ignored)"]
fn m11_final_tour() {
    let mut tour = M11FinalTour::new();
    let Some(server) = eostudio_testdata::server() else {
        tour.skip("all screenshots", "server test data is missing");
        tour.write_index();
        eprintln!("skipping m11_final_tour: server test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        tour.skip("all screenshots", "client test data is missing");
        tour.write_index();
        eprintln!("skipping m11_final_tour: client test data is missing");
        return;
    };
    let temp = TempDir::new("m11-final-tour");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");

    // ------------------------------------------------------------------
    // Welcome, New Project and Import dialogs (no project open)
    // ------------------------------------------------------------------
    {
        let hooks = TestHooks::set(Some(config.clone()), None);
        let mut h = Harness::<App>::new(1280, 800).expect("a GPU adapter");
        let _ = h.render();
        if h.app().welcome_panel.is_some() {
            tour.shot(
                &mut h,
                "welcome",
                "Welcome page with no project open: Open Project, Recent projects, New Project and Import buttons.",
            );
        } else {
            tour.skip("Welcome page", "welcome panel was not shown");
        }

        h.send(Msg::Menu(MenuMsg::NewProject));
        let _ = h.render();
        let _ = h.render();
        if let Some((folder_edit, name_edit)) = h
            .app()
            .new_project_dialog
            .as_ref()
            .map(|dialog| (dialog.folder_edit, dialog.name_edit))
        {
            let new_dir = temp.path.join("new_project");
            m11_set_edit(&mut h, folder_edit, &new_dir.to_string_lossy());
            h.send(Msg::Work(WorkMsg::NewProjectFolder(
                new_dir.to_string_lossy().into_owned(),
            )));
            m11_set_edit(&mut h, name_edit, "Final Tour Project");
            h.send(Msg::Work(WorkMsg::NewProjectName(
                "Final Tour Project".to_owned(),
            )));
            let _ = h.render();
            tour.shot(
                &mut h,
                "new-project-dialog",
                "File > New Project dialog with Folder and Name filled in, schema Preset, git init option, validation and Create/Cancel.",
            );
            h.press_key(InputKey::Escape, Modifiers::NONE);
            let _ = h.render();
            if h.app().new_project_dialog.is_some() {
                tour.skip(
                    "New Project dialog close",
                    "Esc did not close the New Project dialog",
                );
            }
        } else {
            tour.skip(
                "New Project dialog",
                "File > New Project did not open the dialog",
            );
        }

        h.send(Msg::Menu(MenuMsg::ImportProject));
        let _ = h.render();
        let _ = h.render();
        if let Some((target_edit, ok)) = h
            .app()
            .import_dialog
            .as_ref()
            .map(|dialog| (dialog.target_edit, dialog.ok))
        {
            let target = temp
                .path
                .join("import_target")
                .to_string_lossy()
                .into_owned();
            m11_set_edit(&mut h, target_edit, &target);
            h.send(Msg::Work(WorkMsg::ImportProjectFolder(target)));
            h.send(Msg::Work(WorkMsg::ImportAddPaths(vec![server.clone()])));
            let _ = h.render();
            let _ = ok;
            tour.shot(
                &mut h,
                "import-dialog",
                "Project > Import dialog with Add Files/Add Folder, detected data-set rows with include checkboxes, formats, conflicts and the new project fields.",
            );
            h.press_key(InputKey::Escape, Modifiers::NONE);
            let _ = h.render();
            if h.app().import_dialog.is_some() {
                tour.skip("Import dialog close", "Esc did not close the Import dialog");
            }
        } else {
            tour.skip("Import dialog", "Project > Import did not open the dialog");
        }
        drop(h);
        drop(hooks);
    }

    // Import the real server+client test project, seed a temporary Git repo
    // with base commit and working-tree changes for the Git panel/diffs.
    let _ = import_test_project_with_client_full(&server, &client_dir, &project_dir);
    m11_git(&project_dir, &["init", "-q"]);
    m11_git(&project_dir, &["add", "."]);
    m11_git(&project_dir, &["commit", "-q", "-m", "base project"]);
    m11_mutate_project_for_git(&project_dir);

    let _hooks = TestHooks::set(Some(config.clone()), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1280, 800).expect("a GPU adapter");
    m11_wait_until(&mut h, "project load", |app| app.open.is_some());
    h.send(Msg::Git(crate::msg::GitMsg::Refresh));
    let _ = h.render();
    m11_wait_until(&mut h, "git status refresh", |app| {
        app.git.status_task.is_none() && !app.git.rows.is_empty()
    });
    let project = h.app().open.as_ref().expect("project open").project.clone();
    let _ = h.render();
    let _ = h.render();

    // ------------------------------------------------------------------
    // Project tree expanded
    // ------------------------------------------------------------------
    m47_v1_tree_clear_filter(&mut h);
    m47_v1_tree_expand(&mut h, "table:classes");
    m47_v1_tree_expand(&mut h, "table:inns");
    m47_v1_tree_expand(&mut h, "table:skill_masters");
    let _ = h.render();
    tour.shot(
        &mut h,
        "project-tree-expanded",
        "Project tree with several small tables expanded to show record rows with icons and names.",
    );

    // ------------------------------------------------------------------
    // Record editors
    // ------------------------------------------------------------------
    m47_v1_close_all_docs(&mut h);
    if let Some(key) = m47_v1_find_by_enum(&project, "items", "type", "Weapon")
        .or_else(|| m47_v1_sorted_keys(&project, "items").first().cloned())
    {
        let doc = m47_v1_open_record(&mut h, "items", &key);
        if !m47_v1_select_tab(&mut h, &doc, "General") {
            m47_v1_scroll_top(&mut h, &doc);
        }
        m47_v1_scroll_top(&mut h, &doc);
        w2_settle_thumbs(&mut h);
        let _ = h.render();
        tour.shot(
            &mut h,
            "item-editor-weapon",
            &format!(
                "Weapon item editor for {} (`{}`) opened on the General page.",
                f7_record_name(&project, "items", &key),
                key.as_str()
            ),
        );
    } else {
        tour.skip("Item editor (weapon)", "no items in the test project");
    }

    m47_v1_close_all_docs(&mut h);
    if let Some(key) = m47_v1_find_npc_by_type(&project, "Shop")
        .or_else(|| m47_v1_find_npc_by_type(&project, "Quest"))
        .or_else(|| m47_v1_find_npc_by_type(&project, "Aggressive"))
        .or_else(|| m47_v1_sorted_keys(&project, "npcs").first().cloned())
    {
        let doc = m47_v1_open_record(&mut h, "npcs", &key);
        if !m47_v1_select_tab(&mut h, &doc, "General") {
            m47_v1_scroll_top(&mut h, &doc);
        }
        m47_v1_scroll_top(&mut h, &doc);
        w2_settle_thumbs(&mut h);
        let _ = h.render();
        tour.shot(
            &mut h,
            "npc-editor",
            &format!(
                "NPC editor for {} (`{}`) on the General page with sprite preview and schema-driven fields.",
                f7_record_name(&project, "npcs", &key),
                key.as_str()
            ),
        );
    } else {
        tour.skip("NPC editor", "no NPCs in the test project");
    }

    m47_v1_close_all_docs(&mut h);
    if let Some(key) = m46_find_heal_spell(&project)
        .or_else(|| m47_v1_find_by_enum(&project, "spells", "type", "Heal"))
        .or_else(|| m47_v1_sorted_keys(&project, "spells").first().cloned())
    {
        let doc = m47_v1_open_record(&mut h, "spells", &key);
        if !m47_v1_select_tab(&mut h, &doc, "General") {
            m47_v1_scroll_top(&mut h, &doc);
        }
        m47_v1_scroll_top(&mut h, &doc);
        w2_settle_thumbs(&mut h);
        let _ = h.render();
        tour.shot(
            &mut h,
            "spell-editor",
            &format!(
                "Spell editor for {} (`{}`) on the General page with effect preview and fields.",
                f7_record_name(&project, "spells", &key),
                key.as_str()
            ),
        );
    } else {
        tour.skip("Spell editor", "no spells in the test project");
    }

    m47_v1_close_all_docs(&mut h);
    if let Some(key) = m47_v1_sorted_keys(&project, "classes").first().cloned() {
        let doc = m47_v1_open_record(&mut h, "classes", &key);
        m47_v1_scroll_top(&mut h, &doc);
        w2_settle_thumbs(&mut h);
        let _ = h.render();
        tour.shot(
            &mut h,
            "class-editor",
            &format!(
                "Class editor for {} (`{}`) with stats and derived stat curve preview.",
                f7_record_name(&project, "classes", &key),
                key.as_str()
            ),
        );
    } else {
        tour.skip("Class editor", "no classes in the test project");
    }

    m47_v1_close_all_docs(&mut h);
    if let Some(key) = u1_find_shop_with_trades_and_crafts(&project)
        .map(|(key, _)| key)
        .or_else(|| m47_v1_sorted_keys(&project, "shops").first().cloned())
    {
        let doc = m47_v1_open_record(&mut h, "shops", &key);
        m47_v1_scroll_top(&mut h, &doc);
        w2_settle_thumbs(&mut h);
        let _ = h.render();
        tour.shot(
            &mut h,
            "shop-editor",
            &format!(
                "Shop editor for {} (`{}`) with the Trades and Crafts lists.",
                f7_record_name(&project, "shops", &key),
                key.as_str()
            ),
        );
    } else {
        tour.skip("Shop editor", "no shops in the test project");
    }

    m47_v1_close_all_docs(&mut h);
    if let Some(key) = u1_find_inn_with_map(&project)
        .or_else(|| m47_v1_sorted_keys(&project, "inns").first().cloned())
    {
        let doc = m47_v1_open_record(&mut h, "inns", &key);
        m47_v1_scroll_top(&mut h, &doc);
        w2_settle_thumbs(&mut h);
        let _ = h.render();
        tour.shot(
            &mut h,
            "inn-editor",
            &format!(
                "Inn editor for {} (`{}`) with spawn/sleep coordinates, alternate spawn and questions.",
                f7_record_name(&project, "inns", &key),
                key.as_str()
            ),
        );
    } else {
        tour.skip("Inn editor", "no inns in the test project");
    }

    m47_v1_close_all_docs(&mut h);
    let master_choice = u1_find_skill_master(&project).or_else(|| {
        m47_v1_sorted_keys(&project, "skill_masters")
            .into_iter()
            .next()
            .map(|key| (key, 0))
    });
    if let Some((key, row)) = master_choice {
        let doc = m47_v1_open_record(&mut h, "skill_masters", &key);
        if let Some(grid) = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.editor.as_ref())
            .and_then(|editor| editor.grids.get(&FieldPath::new("skills")))
            .map(|grid| grid.grid)
        {
            h.ui()[grid].select(Some((row, 0)));
        }
        h.send(Msg::Editor(EditorMsg::GridSelected {
            doc: doc.clone(),
            path: FieldPath::new("skills"),
            row,
        }));
        w2_settle_thumbs(&mut h);
        let _ = h.render();
        let _ = h.render();
        tour.shot(
            &mut h,
            "skill-master-editor",
            &format!(
                "Skill master editor for {} (`{}`) with row {row} selected and spell requirements.",
                f7_record_name(&project, "skill_masters", &key),
                key.as_str()
            ),
        );
    } else {
        tour.skip(
            "Skill master editor",
            "no skill masters in the test project",
        );
    }

    // Formulas editor.
    m47_v1_close_all_docs(&mut h);
    h.send(Msg::Document(DocumentMsg::Open(DocKey::Formulas)));
    let _ = h.render();
    let _ = h.render();
    if let Some(row) = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == DocKey::Formulas)
        .and_then(|document| document.formula.as_ref())
        .and_then(|formula| {
            formula
                .items
                .iter()
                .position(|(field, _)| field.to_string() == "hit_rate")
        })
    {
        h.send(Msg::Formula(FormulaMsg::Select {
            doc: DocKey::Formulas,
            row,
        }));
        let _ = h.render();
    }
    if h.app()
        .documents
        .iter()
        .any(|document| document.key == DocKey::Formulas)
    {
        tour.shot(
            &mut h,
            "formulas-editor",
            "Formulas document with the formula list, expression editor, sample variables and live result.",
        );
    } else {
        tour.skip("Formulas editor", "formulas document did not open");
    }

    // Schema editor (items).
    m47_v1_close_all_docs(&mut h);
    let schema_doc = DocKey::Schema("items".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(schema_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    if h.app()
        .documents
        .iter()
        .any(|document| document.key == schema_doc && document.schema_doc.is_some())
    {
        let field_row = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == schema_doc)
            .and_then(|document| document.schema_doc.as_ref())
            .and_then(|state| {
                state
                    .field_rows
                    .iter()
                    .position(|row| row.path.0.last().is_some_and(|name| name == "spec2"))
                    .or(Some(0))
            });
        if let Some(row) = field_row {
            h.send(Msg::Schema(SchemaMsg::SelectField {
                doc: schema_doc.clone(),
                row,
            }));
            let _ = h.render();
        }
        tour.shot(
            &mut h,
            "schema-editor-items",
            "Schema editor for schema/items.toml on the Fields tab with the field list, detail editor, cases and live help.",
        );
    } else {
        tour.skip(
            "Schema editor (items)",
            "items schema document did not open",
        );
    }

    // Graphics browser.
    m47_v1_close_all_docs(&mut h);
    let gfx_file = if project.graphics.files.contains_key("gfx021") {
        Some("gfx021".to_owned())
    } else {
        project.graphics.files.keys().next().cloned()
    };
    if let Some(file) = gfx_file {
        let doc = m47_v1_open_gfx(&mut h, &file);
        let visible_rows = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.gfx.as_ref())
            .map(|gfx| gfx.visible.len())
            .unwrap_or(0);
        if visible_rows > 4 {
            h.send(Msg::Gfx(GfxMsg::DocSelect {
                doc: doc.clone(),
                row: 4,
            }));
            w2_settle_thumbs(&mut h);
            let _ = h.render();
        }
        tour.shot(
            &mut h,
            "graphics-browser",
            &format!(
                "Graphics library browser for {} (`{file}`) with thumbnail grid, selected entry, preview and Used-by panel.",
                project.gfx_display_name(&file)
            ),
        );
    } else {
        tour.skip(
            "Graphics browser",
            "no graphics libraries in the test project",
        );
    }

    // Client strings editor.
    m47_v1_close_all_docs(&mut h);
    let strings_key = project
        .client_files
        .keys()
        .find(|relative| relative.starts_with("strings/") && relative.ends_with(".toml"))
        .cloned();
    if let Some(key) = strings_key {
        let doc = DocKey::Text(key.clone());
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        let _ = h.render();
        let _ = h.render();
        if h.app().documents.iter().any(|document| document.key == doc) {
            let _ = h.render();
            tour.shot(
                &mut h,
                "client-strings-editor",
                &format!(
                    "Client Strings (EDF) editor for `{key}` with filter box and editable line grid."
                ),
            );
        } else {
            tour.skip("Client strings editor", "strings document did not open");
        }
    } else {
        tour.skip(
            "Client strings editor",
            "no strings/*.toml client files in the test project",
        );
    }

    // Help pages editor.
    m47_v1_close_all_docs(&mut h);
    let help_key = project
        .client_files
        .keys()
        .find(|relative| relative.as_str() == "help/index.txt")
        .or_else(|| {
            project
                .client_files
                .keys()
                .find(|relative| relative.starts_with("help/") && relative.ends_with(".txt"))
        })
        .cloned();
    if let Some(key) = help_key {
        let doc = DocKey::Text(key.clone());
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        let _ = h.render();
        let _ = h.render();
        if h.app().documents.iter().any(|document| document.key == doc) {
            tour.shot(
                &mut h,
                "help-pages-editor",
                &format!(
                    "Help Pages (EHF) editor for `{key}` with editable source and rendered help preview."
                ),
            );
        } else {
            tour.skip("Help pages editor", "help document did not open");
        }
    } else {
        tour.skip(
            "Help pages editor",
            "no help/*.txt client files in the test project",
        );
    }

    // ------------------------------------------------------------------
    // Quest editor: diagnostic and completion popup
    // ------------------------------------------------------------------
    m47_v1_close_all_docs(&mut h);
    let quest_key = project
        .quests
        .keys()
        .min_by_key(|key| key.as_str().len())
        .cloned();
    let item_key = m47_v1_sorted_keys(&project, "items").into_iter().next();
    if let (Some(quest_key), Some(item_key)) = (quest_key, item_key) {
        let qdoc = DocKey::Quest(quest_key.clone());
        h.send(Msg::Document(DocumentMsg::Open(qdoc.clone())));
        let _ = h.render();
        let _ = h.render();
        if let Some((memo, original_source)) = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == qdoc)
            .and_then(|document| document.quest.as_ref())
            .map(|quest| (quest.memo, quest.current.clone()))
        {
            let sample = format!(
                "// M11 final tour\nMain\n{{\n\tquestname \"Final Tour\"\n\tversion 2\n}}\n\nstate Begin\n{{\n\tdesc \"Checking diagnostics\"\n\taction Nope()\n\taction GiveItem(@item:{}, 1)\n\trule InputNpc(1) goto Next\n}}\n\nstate Next\n{{\n\tdesc \"Done\"\n\taction End()\n}}\n",
                item_key.as_str()
            );
            h.ui()[memo].set_text(sample.clone());
            h.send(Msg::Quest(QuestMsg::TextChanged {
                doc: qdoc.clone(),
                text: sample.clone(),
            }));
            let _ = h.render();
            let token = format!("@item:{}", item_key.as_str());
            if let Some(token_byte) = sample.find(&token) {
                let token_start = sample[..token_byte].chars().count();
                let token_end = token_start + token.chars().count();
                h.focus_widget(memo);
                h.ui()[memo].select(token_start, token_end);
                let prefix = item_key.as_str().chars().next().unwrap_or('a').to_string();
                h.type_text(&format!("@item:{prefix}"));
                for _ in 0..10 {
                    let _ = h.wait_for_message(Duration::from_millis(25));
                }
                let _ = h.render();
                let completion_open = h.ui()[memo].completion_open();
                if completion_open {
                    tour.shot(
                        &mut h,
                        "quest-editor-diagnostic-completion",
                        "Quest editor with an unknown-action diagnostic squiggle and the typed @item: reference completion popup open.",
                    );
                } else {
                    tour.skip(
                        "Quest editor completion popup",
                        "completion popup did not open after typing @item:",
                    );
                }
                h.press_key(InputKey::Escape, Modifiers::NONE);
                let _ = h.render();
            } else {
                tour.skip(
                    "Quest editor completion popup",
                    "item reference token was not found in the sample source",
                );
            }
            h.ui()[memo].set_text(original_source.clone());
            h.send(Msg::Quest(QuestMsg::TextChanged {
                doc: qdoc,
                text: original_source,
            }));
            let _ = h.render();
        } else {
            tour.skip("Quest editor", "quest document did not open");
        }
    } else {
        tour.skip("Quest editor", "no quests or items in the test project");
    }

    // ------------------------------------------------------------------
    // Quest state graph
    // ------------------------------------------------------------------
    m47_v1_close_all_docs(&mut h);
    let graph_key = project
        .quests
        .iter()
        .find(|(_, source)| {
            let states = source.text.matches("\nstate ").count();
            (4..=12).contains(&states)
        })
        .map(|(key, _)| key.clone())
        .or_else(|| project.quests.keys().next().cloned());
    if let Some(key) = graph_key {
        let doc = DocKey::Quest(key.clone());
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        let _ = h.render();
        let _ = h.render();
        h.send(Msg::Quest(QuestMsg::TabSelected {
            doc: doc.clone(),
            index: 1,
        }));
        let mut ready = false;
        for _ in 0..80 {
            let _ = h.render();
            ready = h
                .app()
                .documents
                .iter()
                .find(|document| document.key == doc)
                .and_then(|document| document.quest.as_ref())
                .is_some_and(|quest| quest.graph_fitted && quest.graph_size.0 > 700);
            if ready {
                break;
            }
            let _ = h.wait_for_message(Duration::from_millis(10));
        }
        let _ = h.render();
        if ready {
            tour.shot(
                &mut h,
                "quest-state-graph",
                &format!(
                    "Read-only state-flow graph for quest `{}` showing states, rules and transitions.",
                    key.as_str()
                ),
            );
        } else {
            tour.skip(
                "Quest state graph",
                "state graph did not finish layout in time",
            );
        }
    } else {
        tour.skip("Quest state graph", "no quests in the test project");
    }

    // ------------------------------------------------------------------
    // Map editor, selection/paste preview, context menu and brush shape drop-down
    // ------------------------------------------------------------------
    m47_v1_close_all_docs(&mut h);
    let map_key = find_town_map(&project)
        .or_else(|| find_map_with_ground(&project))
        .or_else(|| project.map_documents.keys().next().cloned());
    if let Some(map_key) = map_key {
        let doc = m47_v1_open_map(&mut h, &map_key);
        w2_settle_thumbs(&mut h);
        let _ = h.render();
        m11_send_map_edit(
            &mut h,
            &doc,
            MapEditMsg::SetActiveLayer(LayerId::Graphic("ground".to_owned())),
        );
        let docks = (
            h.app().properties_dock.as_ref().map(|dock| dock.panel),
            h.app().entity_list_dock.as_ref().map(|dock| dock.panel),
        );
        if let (Some(props_panel), Some(entity_panel)) = docks {
            h.ui().activate_panel(props_panel);
            let _ = h.render();
            h.ui().activate_panel(entity_panel);
            let _ = h.render();
        } else {
            tour.skip(
                "Map Properties / Entity List docks",
                "map docks were not created for the map document",
            );
        }
        w2_settle_thumbs(&mut h);
        let _ = h.render();
        tour.shot(
            &mut h,
            "map-editor-town",
            &format!(
                "Town map editor for `{}` with the compact single-row toolbar, compact Layers list, dense tile palette and the stacked Palette/Properties, Entity List and Map Properties right column.",
                map_key.as_str()
            ),
        );

        // Selection and floating paste preview.
        let center = m47_v1_map_doc(&h, &doc)
            .map(|map| map.center)
            .unwrap_or((0, 0));
        m11_send_map_edit(&mut h, &doc, MapEditMsg::SetTool(Tool::Select));
        let from = (center.0 - 2, center.1 - 2);
        let to = (center.0 + 1, center.1);
        m11_center_on(&mut h, &doc, ((from.0 + to.0) / 2, (from.1 + to.1) / 2));
        let points = (
            m47_v1_map_tile_point(&h, &doc, from),
            m47_v1_map_tile_point(&h, &doc, to),
        );
        if let (Some((p1, _)), Some((p2, _))) = points {
            h.pointer_move(p1);
            h.mouse_button(MouseButton::Left, true);
            h.pointer_move(p2);
            h.mouse_button(MouseButton::Left, false);
            let _ = h.render();
            w2_settle_thumbs(&mut h);
            let viewport = m47_v1_map_doc(&h, &doc).map(|map| map.viewport);
            if let Some(viewport) = viewport {
                h.focus_widget(viewport);
                let _ = h.render();
                h.press_key(InputKey::Char('c'), command_modifiers());
                h.press_key(InputKey::Char('v'), command_modifiers());
                let _ = h.render();
                m11_center_on(&mut h, &doc, (center.0 + 2, center.1 + 1));
                if let Some((target, _)) =
                    m47_v1_map_tile_point(&h, &doc, (center.0 + 2, center.1 + 1))
                {
                    h.pointer_move(target);
                    let _ = h.render();
                    tour.shot(
                        &mut h,
                        "map-selection-paste",
                        &format!(
                            "Map `{}` with an isometric selection and a floating paste preview at the hovered tile.",
                            map_key.as_str()
                        ),
                    );
                } else {
                    tour.skip(
                        "Map selection + paste preview",
                        "paste target tile was not visible",
                    );
                }
                h.press_key(InputKey::Escape, Modifiers::NONE);
                let _ = h.render();
            } else {
                tour.skip(
                    "Map selection + paste preview",
                    "map viewport was not found",
                );
            }
        } else {
            tour.skip(
                "Map selection + paste preview",
                "selection tiles were not visible in the viewport",
            );
        }

        // Tile context menu.
        m11_send_map_edit(&mut h, &doc, MapEditMsg::SetTool(Tool::Brush));
        m11_center_on(&mut h, &doc, center);
        if let Some((point, _)) = m47_v1_map_tile_point(&h, &doc, center) {
            h.right_click(point);
            let _ = h.render();
            if !h.menu_items().is_empty() {
                tour.shot(
                    &mut h,
                    "map-tile-context-menu",
                    &format!(
                        "Tile context menu opened on map `{}` at tile {center:?} with tool switches, follow warp and Copy <layer> entries.",
                        map_key.as_str()
                    ),
                );
                m47_v1_close_menus(&mut h);
            } else {
                tour.skip(
                    "Map tile context menu",
                    "right-click on the map tile did not open a menu",
                );
            }
        } else {
            tour.skip(
                "Map tile context menu",
                "center tile was not visible in the map viewport",
            );
        }

        // Brush shape drop-down on the main toolbar.
        if m47_v1_map_doc(&h, &doc).is_some() {
            click_toolbar_button_arrow(&mut h, crate::shell::toolbar::SHAPE);
            let _ = h.render();
            tour.shot(
                &mut h,
                "map-brush-shape",
                &format!(
                    "Map `{}` main toolbar with the Brush shape drop-down open: 1x1/2x2/3x3/5x5 presets and a custom 5x5 shape editor.",
                    map_key.as_str()
                ),
            );
            h.press_key(InputKey::Escape, Modifiers::NONE);
            let _ = h.render();
        } else {
            tour.skip("Brush shape drop-down", "map document was not open");
        }
    } else {
        tour.skip("Map editor", "no maps in the test project");
    }

    // ------------------------------------------------------------------
    // Problems panel populated
    // ------------------------------------------------------------------
    m47_v1_close_all_docs(&mut h);
    let problems_panel = h.app().problems_panel;
    h.ui().activate_panel(problems_panel);
    let _ = h.render();
    h.run_timers_after(Duration::from_millis(200));
    let _ = h.render();
    if h.app().problem_state.view.is_empty() {
        h.send(Msg::Menu(MenuMsg::Validate));
        h.run_timers_after(Duration::from_millis(300));
        let _ = h.render();
    }
    let problem_rows = h.app().problem_state.view.len();
    if problem_rows > 0 {
        let list = h.app().problem_state.list;
        h.ui()[list].select(Some(0));
        let _ = h.render();
        tour.shot(
            &mut h,
            "problems-panel",
            &format!(
                "Problems panel populated with {problem_rows} validation rows grouped/filterable by severity."
            ),
        );
    } else {
        tour.skip(
            "Problems panel",
            "validation reported no problems for the test project",
        );
    }

    // ------------------------------------------------------------------
    // Find results
    // ------------------------------------------------------------------
    h.press_key(InputKey::Char('f'), command_modifiers());
    let _ = h.render();
    h.run_timers();
    let query = h.app().find.widgets.query;
    h.focus_widget(query);
    h.type_text("wraith");
    let deadline = Instant::now() + Duration::from_secs(60);
    while h.app().find.is_searching() || !h.app().find.finished {
        assert!(Instant::now() < deadline, "find search timed out");
        h.run_timers();
    }
    while h.app().find.pending_count() > 0 {
        assert!(Instant::now() < deadline, "find thumbnails did not arrive");
        let _ = h.wait_for_message(Duration::from_millis(100));
    }
    let _ = h.render();
    let find_results = h.app().find.results.len();
    if find_results > 0 {
        tour.shot(
            &mut h,
            "find-results",
            &format!(
                "Find results for 'wraith' grouped by table with matching rows and icons ({find_results} results)."
            ),
        );
    } else {
        tour.skip("Find results", "search for 'wraith' returned no results");
    }

    // ------------------------------------------------------------------
    // Git panel, record diff and map diff
    // ------------------------------------------------------------------
    let git_panel = h.app().git_panel;
    h.ui().activate_panel(git_panel);
    h.send(Msg::Git(crate::msg::GitMsg::Refresh));
    let _ = h.render();
    m11_wait_until(&mut h, "git status refresh for diff screens", |app| {
        app.git.status_task.is_none() && !app.git.rows.is_empty()
    });
    let _ = h.render();
    let git_rows = h.app().git.rows.len();
    if git_rows > 0 {
        tour.shot(
            &mut h,
            "git-panel-changes",
            &format!(
                "Git panel with {git_rows} changed project files grouped by table/area, stage controls and commit box."
            ),
        );
    } else {
        tour.skip("Git panel", "git status had no changed rows");
    }

    let record_path = h
        .app()
        .git
        .rows
        .iter()
        .find(|row| row.path.starts_with("items/"))
        .map(|row| row.path.clone());
    if let Some(path) = record_path {
        let diff_doc = DocKey::GitDiff {
            path,
            from: Some("HEAD".to_owned()),
            to: None,
        };
        m47_v1_close_all_docs(&mut h);
        h.send(Msg::Document(DocumentMsg::Open(diff_doc.clone())));
        m11_wait_until(&mut h, "record diff reopen blocked by prompt", |app| {
            app.documents
                .iter()
                .any(|document| document.key == diff_doc)
        });
        let _ = h.render();
        let _ = h.render();
        w2_settle_thumbs(&mut h);
        let _ = h.render();
        tour.shot(
            &mut h,
            "record-diff",
            "Semantic record diff for the modified item alongside its old and new values and graphics.",
        );
    } else {
        tour.skip("Record diff", "no changed item file in the git status");
    }

    let map_path = h
        .app()
        .git
        .rows
        .iter()
        .find(|row| row.path.starts_with("maps/"))
        .map(|row| row.path.clone());
    if let Some(path) = map_path {
        let diff_doc = DocKey::GitDiff {
            path,
            from: Some("HEAD".to_owned()),
            to: None,
        };
        h.send(Msg::Document(DocumentMsg::Open(diff_doc.clone())));
        m11_wait_until(&mut h, "map diff document", |app| {
            app.documents
                .iter()
                .any(|document| document.key == diff_doc)
        });
        let _ = h.render();
        let _ = h.render();
        w2_settle_thumbs(&mut h);
        let _ = h.render();
        tour.shot(
            &mut h,
            "map-diff",
            "Visual map diff showing the changed working-tree tile against HEAD with before/after highlights.",
        );
    } else {
        tour.skip("Map diff", "no changed map file in the git status");
    }

    // ------------------------------------------------------------------
    // Build dialog (the four default targets) and EOSERV export
    // ------------------------------------------------------------------
    h.send(Msg::Menu(MenuMsg::BuildProject));
    let _ = h.render();
    if h.app().build_dialog.is_some() {
        tour.shot(
            &mut h,
            "build-dialog",
            "Build Project dialog listing the four default targets (Client, Vanilla Server, EOSERV Server, Deep Server) with output folders, summary and Build, Build All and Cancel.",
        );
        h.send(Msg::Work(WorkMsg::BuildResult(ModalResult::Cancel)));
        let _ = h.render();
    } else {
        tour.skip("Build dialog", "Build Project dialog did not open");
    }

    let out_dir = temp.path.join("out_eoserv");
    h.send(Msg::Menu(MenuMsg::ExportProject(2)));
    let _ = h.render();
    if let Some((output_edit, ok)) = h
        .app()
        .export_dialog
        .as_ref()
        .map(|dialog| (dialog.output_edit, dialog.ok))
    {
        let out_text = out_dir.to_string_lossy().into_owned();
        m11_set_edit(&mut h, output_edit, &out_text);
        h.send(Msg::Work(WorkMsg::ExportOutput(out_text)));
        let _ = h.render();
        h.click_widget(ok);
        let deadline = Instant::now() + Duration::from_secs(240);
        loop {
            if let Some(yes) = m11_dialog_button(&mut h, "Build Anyway") {
                h.click_widget(yes);
                let _ = h.render();
                break;
            }
            if h.app().export_dialog.is_none() {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "EOSERV export did not prompt or finish"
            );
            let _ = h.wait_for_message(Duration::from_millis(50));
        }
        m11_wait_until(&mut h, "EOSERV export to finish", |app| {
            app.export_dialog.is_none()
                && app.build_state.active_token.is_none()
                && app
                    .documents
                    .iter()
                    .any(|document| document.key == DocKey::LossReport)
        });
        let _ = h.render();
        let _ = h.render();
        if h.app()
            .documents
            .iter()
            .any(|document| document.key == DocKey::LossReport && document.loss.is_some())
        {
            tour.shot(
                &mut h,
                "loss-report-eoserv",
                "Loss report tab after an EOSERV/etheos export, listing conversion losses with severity, table and path columns.",
            );
        } else {
            tour.skip(
                "Loss report tab",
                "EOSERV export did not open a loss report document",
            );
        }
    } else {
        tour.skip("EOSERV export", "export dialog did not open");
    }

    // ------------------------------------------------------------------
    // Settings dialog, About box and references-on-delete dialog
    // ------------------------------------------------------------------
    m47_v1_close_all_docs(&mut h);
    h.send(Msg::Menu(MenuMsg::Options));
    let _ = h.render();
    let _ = h.render();
    if h.app().settings_dialog.is_some() {
        tour.shot(
            &mut h,
            "settings-dialog",
            "Tools > Options (Settings) dialog with Default Folders, Recent Projects and Reset Layout.",
        );
        h.press_key(InputKey::Escape, Modifiers::NONE);
        let _ = h.render();
        if h.app().settings_dialog.is_some() {
            tour.skip(
                "Settings dialog close",
                "Esc did not close the Settings dialog",
            );
        }
    } else {
        tour.skip("Settings dialog", "Tools > Options did not open the dialog");
    }

    h.send(Msg::Help(HelpMsg::About));
    let _ = h.render();
    let _ = h.render();
    if h.find::<Button<Msg>>("OK").is_some() {
        tour.shot(
            &mut h,
            "about",
            "Help > About EO Studio information message box with product/version details and OK.",
        );
        h.press_key(InputKey::Escape, Modifiers::NONE);
        let _ = h.render();
    } else {
        tour.skip("About box", "Help > About did not open a message box");
    }

    let delete_target = h
        .app()
        .open
        .as_ref()
        .and_then(|open| m11_item_with_refs(&open.project, &open.refs));
    if let Some(key) = delete_target {
        h.send(Msg::Tree(TreeMsg::ContextAction {
            action: TreeAction::Delete,
            node_key: format!("record:items:{}", key.as_str()),
        }));
        let _ = h.render();
        let _ = h.render();
        if h.app().delete_dialog.is_some() {
            tour.shot(
                &mut h,
                "references-dialog-delete",
                &format!(
                    "Delete confirmation for referenced item `{}` listing every reference with name links and Delete/Cancel.",
                    key.as_str()
                ),
            );
            h.press_key(InputKey::Escape, Modifiers::NONE);
            let _ = h.render();
        } else {
            tour.skip(
                "References dialog on delete",
                "delete dialog did not open for a referenced item",
            );
        }
    } else {
        tour.skip(
            "References dialog on delete",
            "no referenced item was found in the test project",
        );
    }

    tour.write_index();
    eprintln!(
        "M11 final screenshot tour: {} screenshots, {} skipped -> {}",
        tour.entries.len(),
        tour.skipped.len(),
        m11_final_dir().display()
    );
    for (item, reason) in &tour.skipped {
        eprintln!("  skipped {item}: {reason}");
    }
}

// ---------------------------------------------------------------------------
// UX screenshot tour (refresh): every screen at 1024x768 and 1920x1080
// ---------------------------------------------------------------------------

fn ux_tour_theme_settings() -> (String, String) {
    let theme = std::env::var("EOSTUDIO_TOUR_THEME")
        .or_else(|_| std::env::var("EOSTUDIO_THEME"))
        .ok()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| crate::appearance::DEFAULT_THEME.to_owned());
    let theme = crate::appearance::theme_name(theme.trim()).to_owned();
    let scheme = std::env::var("EOSTUDIO_TOUR_SCHEME")
        .or_else(|_| std::env::var("EOSTUDIO_SCHEME"))
        .ok()
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| {
            let built = crate::appearance::build_theme(&theme);
            built.default_scheme().name.clone()
        });
    (theme, scheme)
}

fn seed_tour_settings() {
    let (theme, color_scheme) = ux_tour_theme_settings();
    let mut settings = Settings {
        theme,
        color_scheme,
        reopen_last_project: false,
        ..Settings::default()
    };
    settings.recent_projects.clear();
    settings.save().expect("seed tour settings");
}

fn ux_tour_dir() -> PathBuf {
    review_dir().join("tour")
}

fn ux_tour_slug(text: &str) -> String {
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

struct UxTour {
    dir: PathBuf,
    entries: Vec<(String, String, String)>, // (size, filename, description)
    skipped: Vec<(String, String)>,
    size: String,
    expected_size: (u32, u32),
    counter: usize,
    written: bool,
    last_shot: Option<(String, Vec<u8>)>,
}

impl UxTour {
    fn new(dir: PathBuf) -> Self {
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);
        Self {
            dir,
            entries: Vec::new(),
            skipped: Vec::new(),
            size: String::new(),
            expected_size: (0, 0),
            counter: 0,
            written: false,
            last_shot: None,
        }
    }

    fn start_size(&mut self, size: &str, width: u32, height: u32) {
        self.size = size.to_owned();
        self.expected_size = (width, height);
        self.counter = 0;
        self.last_shot = None;
    }

    fn shot(&mut self, h: &mut Harness<App>, screen: &str, what: &str, how: &str) -> String {
        self.counter += 1;
        let slug = ux_tour_slug(screen);
        let filename = format!("r5-look-{}-{:02}-{}.png", self.size, self.counter, slug);
        let path = self.dir.join(&filename);
        let _ = h.render();
        let image = h.render();
        assert_eq!(
            (image.width, image.height),
            self.expected_size,
            "{filename}: review capture must cover the exact window size"
        );
        image
            .save_png(&path)
            .unwrap_or_else(|error| panic!("save {filename}: {error}"));
        let bytes = fs::read(&path).unwrap_or_else(|error| panic!("read {filename}: {error}"));
        if let Some((previous, previous_bytes)) = &self.last_shot {
            assert_ne!(
                previous_bytes, &bytes,
                "consecutive tour shots {previous} and {filename} are byte-identical"
            );
        }
        let description = format!("{what} — Reached: {how}.");
        self.entries
            .push((self.size.clone(), filename.clone(), description));
        self.last_shot = Some((filename.clone(), bytes));
        filename
    }

    fn skip(&mut self, item: &str, reason: &str) {
        self.skipped
            .push((format!("{}: {item}", self.size), reason.to_owned()));
    }

    fn write_index(&mut self) {
        let mut text = String::from("# EO Studio UX screenshot tour\n\n");
        text.push_str(&format!(
            "{} screenshots captured by `ux_audit_tour` from a project imported from the real server and client test data, at 1024x768 and 1920x1080.\n\n",
            self.entries.len()
        ));
        let mut sizes: Vec<String> = Vec::new();
        for (size, _, _) in &self.entries {
            if !sizes.contains(size) {
                sizes.push(size.clone());
            }
        }
        for size in &sizes {
            let count = self
                .entries
                .iter()
                .filter(|(entry_size, _, _)| entry_size == size)
                .count();
            text.push_str(&format!("## {size} ({count} screenshots)\n\n"));
            for (entry_size, filename, description) in &self.entries {
                if entry_size != size {
                    continue;
                }
                text.push_str(&format!("- `{filename}` — {description}\n"));
            }
            text.push('\n');
        }
        if !self.skipped.is_empty() {
            text.push_str("## Skipped / not reached\n\n");
            for (item, reason) in &self.skipped {
                text.push_str(&format!("- **{item}** — {reason}\n"));
            }
            text.push('\n');
        }
        let _ = fs::create_dir_all(&self.dir);
        let text = format!("{}\n", text.trim_end());
        let _ = fs::write(self.dir.join("index.md"), text);
        self.written = true;
    }
}

impl Drop for UxTour {
    fn drop(&mut self) {
        if !self.written {
            self.write_index();
        }
    }
}

fn ux_tour_settle(h: &mut Harness<App>) {
    let _ = h.render();
    let _ = h.render();
}

fn ux_tour_close_all(h: &mut Harness<App>) {
    h.send(Msg::Document(DocumentMsg::CloseAll));
    ux_tour_settle(h);
}

fn ux_tour_drive_find(h: &mut Harness<App>) {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let done = {
            let find = &h.app().find;
            !find.is_searching() && find.finished
        };
        if done {
            break;
        }
        assert!(Instant::now() < deadline, "find search timed out");
        h.run_timers();
    }
    while h.app().find.pending_count() > 0 {
        assert!(Instant::now() < deadline, "find thumbnails did not arrive");
        let _ = h.wait_for_message(Duration::from_millis(100));
    }
}

fn ux_tour_wait_graph(h: &mut Harness<App>, doc: &DocKey) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let _ = h.render();
        let ready = h
            .app()
            .documents
            .iter()
            .find(|document| &document.key == doc)
            .and_then(|document| document.quest.as_ref())
            .is_some_and(|quest| quest.graph_fitted && quest.graph_size.0 > 400);
        if ready || Instant::now() >= deadline {
            break;
        }
        let _ = h.wait_for_message(Duration::from_millis(20));
    }
    let _ = h.render();
}

fn ux_tour_layer_with_tile(
    project: &Project,
    role: &str,
    preferred: Option<&Key>,
) -> Option<(Key, (i32, i32), String)> {
    let schema = project.map_schema()?;
    let layer = entity_layer_by_role(schema, role)?;
    if let Some(key) = preferred
        && let Some(map) = project.map_documents.get(key)
        && let Some(tile) = entity_layer_records(map, &layer.key)
            .iter()
            .find_map(|record| entity_coord(&layer.fields, record))
    {
        return Some((key.clone(), tile, layer.key.clone()));
    }
    let mut keys: Vec<&Key> = project.map_documents.keys().collect();
    keys.sort_by(|left, right| left.as_str().cmp(right.as_str()));
    for key in keys {
        let map = &project.map_documents[key];
        if let Some(tile) = entity_layer_records(map, &layer.key)
            .iter()
            .find_map(|record| entity_coord(&layer.fields, record))
        {
            return Some((key.clone(), tile, layer.key.clone()));
        }
    }
    None
}

fn ux_pick_big_and_small_maps(project: &Project) -> (Option<Key>, Option<Key>) {
    let Some(schema) = project.map_schema() else {
        return (None, None);
    };
    let mut entries: Vec<(Key, i64, usize, usize)> = Vec::new();
    for (key, map) in &project.map_documents {
        let width = i64::from(map_width(map, schema));
        let height = i64::from(map_height(map, schema));
        if width <= 0 || height <= 0 {
            continue;
        }
        let area = width * height;
        let graphic_tiles: usize = map
            .graphic_layers
            .values()
            .map(|layer| layer.rows.iter().map(|row| row.tiles.len()).sum::<usize>())
            .sum();
        let entities: usize = schema
            .map
            .as_ref()
            .map(|map_schema| {
                map_schema
                    .entity_layers
                    .iter()
                    .map(|layer| entity_layer_records(map, &layer.key).len())
                    .sum()
            })
            .unwrap_or(0);
        entries.push((key.clone(), width, area as usize, graphic_tiles + entities));
    }
    let big = entries
        .iter()
        .filter(|entry| entry.3 > 0)
        .max_by_key(|entry| entry.2)
        .or_else(|| entries.iter().max_by_key(|entry| entry.2))
        .map(|entry| entry.0.clone());
    let small = entries
        .iter()
        .filter(|entry| entry.3 > 0 && entry.2 >= 400)
        .min_by_key(|entry| entry.2)
        .or_else(|| {
            entries
                .iter()
                .filter(|entry| entry.3 > 0)
                .min_by_key(|entry| entry.2)
        })
        .or_else(|| entries.iter().min_by_key(|entry| entry.2))
        .map(|entry| entry.0.clone());
    (big, small)
}

fn ux_tree_row_point(
    h: &mut Harness<App>,
    tree: Handle<bevel::TreeView<Msg>>,
    key: &str,
) -> Option<Point> {
    let node = h.ui()[tree].find(key)?;
    let rect = h.widget_rect(tree)?;
    let font = h.ui().font().cloned();
    let metrics = h.ui().theme_metrics();
    for y in (0..rect.height).step_by(2) {
        for x in (45..rect.width.saturating_sub(4)).step_by(4) {
            if h.ui()[tree].hit_test(Point::new(x, y), font.as_ref(), &metrics) == Some(node) {
                return Some(Point::new(rect.x + x, rect.y + y));
            }
        }
    }
    None
}

#[test]
#[ignore = "UX screenshot tour (writes PNGs to target/review/tour; run with --ignored)"]
fn ux_audit_tour() {
    let mut tour = UxTour::new(ux_tour_dir());
    let Some(server) = eostudio_testdata::server() else {
        tour.skip("all screenshots", "server test data is missing");
        tour.write_index();
        eprintln!("skipping ux_audit_tour: server test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        tour.skip("all screenshots", "client test data is missing");
        tour.write_index();
        eprintln!("skipping ux_audit_tour: client test data is missing");
        return;
    };
    let temp = TempDir::new("ux-tour-refresh");
    let project_dir = temp.path.join("project");
    let _initial = import_test_project_with_client_full(&server, &client_dir, &project_dir);
    m11_git(&project_dir, &["init", "-q"]);
    m11_git(&project_dir, &["add", "."]);
    m11_git(&project_dir, &["commit", "-q", "-m", "base project"]);
    m11_mutate_project_for_git(&project_dir);

    for (size_label, width, height) in [
        ("1024x768", 1024u32, 768u32),
        ("1920x1080", 1920u32, 1080u32),
    ] {
        tour.start_size(size_label, width, height);
        let config = temp.path.join(format!("config-{size_label}"));
        fs::create_dir_all(&config).expect("create test config directory");
        let hooks = TestHooks::set(Some(config), None);
        seed_tour_settings();
        let mut h = Harness::<App>::new(width, height).expect("a GPU adapter");
        let main_form = h.app().form;
        h.ui().set_form_size(main_form, width as i32, height as i32);
        maximize_main_form(&mut h);
        assert_main_window_fills(&h, width, height);
        ux_tour_settle(&mut h);

        // ---- Welcome, New Project, Import (empty and conflicts), Open Project ----
        tour.shot(
            &mut h,
            "start-page-no-project",
            "Start page (Welcome) with no project open, fresh settings and no recent projects",
            "launched EO Studio with no startup project",
        );
        h.send(Msg::Menu(MenuMsg::NewProject));
        ux_tour_settle(&mut h);
        if h.app().new_project_dialog.is_some() {
            tour.shot(
                &mut h,
                "new-project-dialog",
                "File > New Project dialog with folder, name, schema preset and Git initialization option",
                "File > New Project (Ctrl+N) with no project open",
            );
            h.press_key(InputKey::Escape, Modifiers::NONE);
            ux_tour_settle(&mut h);
            if h.app().new_project_dialog.is_some() {
                h.send(Msg::Work(WorkMsg::NewProjectResult(ModalResult::Cancel)));
                ux_tour_settle(&mut h);
            }
        } else {
            tour.skip("New Project dialog", "File > New Project did not open");
        }

        h.send(Msg::Menu(MenuMsg::ImportProject));
        ux_tour_settle(&mut h);
        if h.app().import_dialog.is_some() {
            tour.shot(
                &mut h,
                "import-dialog-empty",
                "Import dialog with no files or folders added: empty source list explains how to add data",
                "Project > Import… with no project open",
            );
            {
                let dialog = h.app().import_dialog.as_ref().expect("Import dialog");
                let (target_edit, name_edit) = (dialog.target_edit, dialog.name_edit);
                let target = temp.path.join(format!("import-conflict-{size_label}"));
                let target_text = target.to_string_lossy().into_owned();
                h.ui()[target_edit].set_text(&target_text);
                h.send(Msg::Work(WorkMsg::ImportProjectFolder(target_text)));
                h.ui()[name_edit].set_text("Imported Project");
                h.send(Msg::Work(WorkMsg::ImportProjectName(
                    "Imported Project".to_owned(),
                )));
            }
            h.send(Msg::Work(WorkMsg::ImportAddPaths(vec![
                server.clone(),
                client_dir.clone(),
            ])));
            ux_tour_settle(&mut h);
            if let Some(row) = h
                .app()
                .import_dialog
                .as_ref()
                .and_then(|dialog| dialog.rows.iter().position(|row| row.info.label == "Items"))
            {
                let list = h
                    .app()
                    .import_dialog
                    .as_ref()
                    .expect("Import dialog open")
                    .list;
                h.ui()[list].select(Some(row));
                h.send(Msg::Work(WorkMsg::ImportSelect(Some(row))));
                ux_tour_settle(&mut h);
            }
            tour.shot(
                &mut h,
                "import-dialog-conflicts",
                "Import dialog after adding the real server and client folders: conflicting data sets list both sources with the source picker and conflict explanation",
                "Project > Import…, added the server and client test-data folders, selected the Items row",
            );
            h.press_key(InputKey::Escape, Modifiers::NONE);
            ux_tour_settle(&mut h);
            if h.app().import_dialog.is_some() {
                h.send(Msg::Work(WorkMsg::ImportResult(ModalResult::Cancel)));
                ux_tour_settle(&mut h);
            }
        } else {
            tour.skip("Import dialog", "Project > Import did not open");
        }

        h.send(Msg::Menu(MenuMsg::OpenProject));
        ux_tour_settle(&mut h);
        if h.app().open_dialog {
            tour.shot(
                &mut h,
                "open-project-dialog",
                "Open Project dialog with project-folder edit, Browse…, recent projects list and OK/Cancel",
                "File > Open Project (Ctrl+O) with no project open",
            );
            if let Some(edit) = h.app().open_dialog_edit {
                let path = project_dir.to_string_lossy().into_owned();
                m11_set_edit(&mut h, edit, &path);
                h.send(Msg::Project(crate::msg::ProjectMsg::OpenDialogPath(path)));
                ux_tour_settle(&mut h);
            }
            if let Some(ok) = m11_dialog_button(&mut h, "OK") {
                h.click_widget(ok);
            } else {
                h.send(Msg::Project(crate::msg::ProjectMsg::OpenDialogResult(
                    ModalResult::Ok,
                )));
            }
            ux_tour_settle(&mut h);
        } else {
            tour.skip("Open Project dialog", "File > Open Project did not open");
            h.send(Msg::Menu(MenuMsg::OpenRecent(project_dir.clone())));
        }
        m11_wait_until(&mut h, "project load", |app| app.open.is_some());
        let main_form = h.app().form;
        h.ui().set_form_size(main_form, width as i32, height as i32);
        ux_tour_settle(&mut h);
        let project = h.app().open.as_ref().expect("project open").project.clone();

        // ---- Main window, expanded tree, palette, Go to, Find, Problems, Output ----
        tour.shot(
            &mut h,
            "start-page",
            "Start page (Start tab) in the main window after opening the imported real server + client project with no document open: Project tree, shortcuts, Problems and status bar",
            "File > Open Project pointed at the imported project folder containing a Git repository with working-tree changes",
        );
        m47_v1_tree_clear_filter(&mut h);
        for section in [
            "table:items",
            "table:npcs",
            "table:spells",
            "table:classes",
            "table:shops",
            "table:inns",
            "table:skill_masters",
            "table:maps",
            "table:quests",
            "table:graphics",
            "table:strings",
            "table:help",
        ] {
            m47_v1_tree_expand(&mut h, section);
        }
        w2_settle_thumbs(&mut h);
        ux_tour_settle(&mut h);
        tour.shot(
            &mut h,
            "main-window-tree-expanded",
            "Main window with the Project tree expanded for every record, map, quest, graphics, client string and help section",
            "expanded each table section in the Project tree",
        );

        h.press_key(InputKey::Char('p'), command_modifiers());
        ux_tour_settle(&mut h);
        h.type_text("item");
        ux_tour_settle(&mut h);
        if h.app().search_state.filter.is_empty() {
            h.send(Msg::Search(crate::msg::SearchMsg::Filter(
                "item".to_owned(),
            )));
            ux_tour_settle(&mut h);
        }
        if h.app().search_state.open {
            tour.shot(
                &mut h,
                "command-palette",
                "Command palette (Ctrl+P) filtered by the query 'item', showing matching menu and project commands with shortcuts",
                "pressed Ctrl+P and typed 'item'",
            );
            h.press_key(InputKey::Escape, Modifiers::NONE);
            ux_tour_settle(&mut h);
        } else {
            tour.skip("Command palette", "Ctrl+P did not open the palette");
        }

        h.press_key(InputKey::Char(','), command_modifiers());
        ux_tour_settle(&mut h);
        h.type_text("wraith");
        w2_settle_thumbs(&mut h);
        ux_tour_settle(&mut h);
        if h.app().search_state.open {
            tour.shot(
                &mut h,
                "goto-anything",
                "Go to anything picker (Ctrl+,) filtered by 'wraith', listing matching records and maps with icons",
                "pressed Ctrl+, and typed 'wraith'",
            );
            h.press_key(InputKey::Escape, Modifiers::NONE);
            ux_tour_settle(&mut h);
        } else {
            tour.skip("Go to anything", "Ctrl+, did not open the picker");
        }

        h.press_key(InputKey::Char('f'), command_modifiers());
        ux_tour_settle(&mut h);
        h.run_timers();
        let query = h.app().find.widgets.query;
        h.focus_widget(query);
        h.type_text("wraith");
        ux_tour_drive_find(&mut h);
        ux_tour_settle(&mut h);
        if !h.app().find.results.is_empty() {
            tour.shot(
                &mut h,
                "find-results",
                "Find results panel grouped by table and map for the query 'wraith', with result counts and matched text",
                "pressed Ctrl+F, typed 'wraith' and waited for the search and thumbnails",
            );
        } else {
            tour.skip("Find results", "searching for 'wraith' returned no results");
        }

        let problems_panel = h.app().problems_panel;
        h.ui().activate_panel(problems_panel);
        ux_tour_settle(&mut h);
        h.run_timers_after(Duration::from_millis(300));
        ux_tour_settle(&mut h);
        if h.app().problem_state.view.is_empty() {
            h.send(Msg::Menu(MenuMsg::Validate));
            h.run_timers_after(Duration::from_millis(300));
            ux_tour_settle(&mut h);
        }
        let problem_list = h.app().problem_state.list;
        if !h.ui()[problem_list].is_empty() {
            h.ui()[problem_list].select(Some(0));
        }
        ux_tour_settle(&mut h);
        if !h.app().problem_state.view.is_empty() {
            let rows = h.app().problem_state.view.len();
            tour.shot(
                &mut h,
                "problems-panel",
                &format!("Problems panel populated with {rows} grouped validation rows and severity filters for the imported project"),
                "activated the Problems bottom dock after project validation",
            );
        } else {
            tour.skip("Problems panel", "validation produced no rows");
        }

        let output_panel = h.app().output_panel;
        h.ui().activate_panel(output_panel);
        ux_tour_settle(&mut h);
        tour.shot(
            &mut h,
            "output-panel",
            "Output panel showing the project load, validation and command log lines",
            "activated the Output bottom dock (View > Output)",
        );

        // ---- Settings, About, Help dialog ----
        h.send(Msg::Menu(MenuMsg::Options));
        ux_tour_settle(&mut h);
        if h.app().settings_dialog.is_some() {
            tour.shot(
                &mut h,
                "settings-dialog",
                "Tools > Options dialog with Default Folders, Recent Projects and Reset Layout",
                "Tools > Options…",
            );
            h.press_key(InputKey::Escape, Modifiers::NONE);
            ux_tour_settle(&mut h);
            if h.app().settings_dialog.is_some() {
                h.send(Msg::Work(WorkMsg::SettingsResult(ModalResult::Cancel)));
                ux_tour_settle(&mut h);
            }
        } else {
            tour.skip("Settings dialog", "Tools > Options did not open");
        }

        h.send(Msg::Help(HelpMsg::About));
        ux_tour_settle(&mut h);
        if h.find::<Button<Msg>>("OK").is_some() {
            tour.shot(
                &mut h,
                "about-dialog",
                "Help > About EO Studio dialog with app icon, version, license and bevel credit",
                "Help > About EO Studio",
            );
            h.press_key(InputKey::Escape, Modifiers::NONE);
            ux_tour_settle(&mut h);
        } else {
            tour.skip("About dialog", "Help > About did not open");
        }

        h.send(Msg::Help(HelpMsg::Help));
        ux_tour_settle(&mut h);
        if h.find::<Button<Msg>>("Close").is_some() {
            tour.shot(
                &mut h,
                "help-dialog",
                "EO Studio Help dialog (F1) summarizing the main areas and keyboard shortcuts",
                "Help > EO Studio Help (F1)",
            );
            h.press_key(InputKey::Escape, Modifiers::NONE);
            ux_tour_settle(&mut h);
        } else {
            tour.skip("Help dialog", "F1 help dialog did not open");
        }

        // ---- Item editor: all tabs ----
        ux_tour_close_all(&mut h);
        let item_key = m46_item_for_screenshot(&project);
        let item_doc = m47_v1_open_record(&mut h, "items", &item_key);
        let item_name = f7_record_name(&project, "items", &item_key);
        let mut item_tabs = w2_editor(&h, &item_doc).tab_captions();
        if item_tabs.is_empty() {
            item_tabs.push("General".to_owned());
        }
        for tab in item_tabs {
            if tab != "General" && !m47_v1_select_tab(&mut h, &item_doc, &tab) {
                continue;
            }
            w2_scroll_top(&mut h, &item_doc);
            w2_settle_thumbs(&mut h);
            ux_tour_settle(&mut h);
            tour.shot(
                &mut h,
                &format!("item-editor-{}", ux_tour_slug(&tab)),
                &format!(
                    "Item editor for {item_name} (`{}`) — {tab} tab with icon, ground and equipment previews and fields",
                    item_key.as_str()
                ),
                "double-clicked the item in the Items table (or Project tree)",
            );
        }

        // ---- NPC editor: General (preview), Combat (stats), Drops (+ simulated), Talk ----
        ux_tour_close_all(&mut h);
        let npc_key = u1_find_npc_with_drops_and_talk(&project)
            .or_else(|| m46_find_monster_with_drops(&project))
            .or_else(|| m47_v1_find_npc_by_type(&project, "Aggressive"))
            .or_else(|| m47_v1_sorted_keys(&project, "npcs").into_iter().next());
        if let Some(npc_key) = npc_key {
            let npc_doc = m47_v1_open_record(&mut h, "npcs", &npc_key);
            let npc_name = f7_record_name(&project, "npcs", &npc_key);
            let mut npc_tabs = w2_editor(&h, &npc_doc).tab_captions();
            if npc_tabs.is_empty() {
                npc_tabs.push("General".to_owned());
            }
            for tab in npc_tabs {
                if tab != "General" && !m47_v1_select_tab(&mut h, &npc_doc, &tab) {
                    continue;
                }
                w2_scroll_top(&mut h, &npc_doc);
                w2_settle_thumbs(&mut h);
                ux_tour_settle(&mut h);
                let what = match tab.as_str() {
                    "General" => format!(
                        "NPC editor for {npc_name} (`{}`) — General tab with animated graphics preview, sprite controls and behavior link",
                        npc_key.as_str()
                    ),
                    "Combat" => format!(
                        "NPC editor for {npc_name} (`{}`) — Combat tab with stats such as HP, attack and defense",
                        npc_key.as_str()
                    ),
                    caption if caption.starts_with("Drops (") => format!(
                        "NPC editor for {npc_name} (`{}`) — Drops tab with the drops grid showing Chance and Simulated columns",
                        npc_key.as_str()
                    ),
                    "Talk" => format!(
                        "NPC editor for {npc_name} (`{}`) — Talk tab with talk lines and talk rate",
                        npc_key.as_str()
                    ),
                    other => format!(
                        "NPC editor for {npc_name} (`{}`) — {other} tab",
                        npc_key.as_str()
                    ),
                };
                tour.shot(
                    &mut h,
                    &format!("npc-editor-{}", ux_tour_slug(&tab)),
                    &what,
                    "double-clicked the NPC in the NPCs table (or Project tree)",
                );
                if tab.starts_with("Drops (") {
                    let simulate_button = h.widgets::<Button<Msg>>().into_iter().find(|button| {
                        h.widget_rect(*button).is_some()
                            && h.ui()[*button].caption() == "Simulate Drops"
                    });
                    if let Some(button) = simulate_button {
                        h.click_widget(button);
                        ux_tour_settle(&mut h);
                        tour.shot(
                            &mut h,
                            "npc-editor-drops-simulated",
                            &format!(
                                "NPC editor for {npc_name} (`{}`) — Drops tab after Simulate Drops: Simulated column populated and Nothing rate in the summary",
                                npc_key.as_str()
                            ),
                            "clicked the Simulate Drops button on the Drops tab",
                        );
                    } else {
                        tour.skip(
                            "NPC simulated drops",
                            "Simulate Drops button was not visible on the Drops tab",
                        );
                    }
                }
            }
        } else {
            tour.skip("NPC editor", "no NPCs in the imported project");
        }

        // ---- Spell editor: all tabs ----
        ux_tour_close_all(&mut h);
        let spell_key = m46_find_heal_spell(&project)
            .or_else(|| m47_v1_find_by_enum(&project, "spells", "type", "Attack"))
            .or_else(|| m47_v1_sorted_keys(&project, "spells").into_iter().next());
        if let Some(spell_key) = spell_key {
            let spell_doc = m47_v1_open_record(&mut h, "spells", &spell_key);
            let spell_name = f7_record_name(&project, "spells", &spell_key);
            let mut spell_tabs = w2_editor(&h, &spell_doc).tab_captions();
            if spell_tabs.is_empty() {
                spell_tabs.push("General".to_owned());
            }
            for tab in spell_tabs {
                if tab != "General" && !m47_v1_select_tab(&mut h, &spell_doc, &tab) {
                    continue;
                }
                w2_scroll_top(&mut h, &spell_doc);
                w2_settle_thumbs(&mut h);
                ux_tour_settle(&mut h);
                tour.shot(
                    &mut h,
                    &format!("spell-editor-{}", ux_tour_slug(&tab)),
                    &format!(
                        "Spell editor for {spell_name} (`{}`) — {tab} tab with effect preview, icon and spell fields",
                        spell_key.as_str()
                    ),
                    "double-clicked the spell in the Spells table (or Project tree)",
                );
            }
        } else {
            tour.skip("Spell editor", "no spells in the imported project");
        }

        // ---- Class editor: General and Stat Curve ----
        ux_tour_close_all(&mut h);
        if let Some(class_key) = m47_v1_sorted_keys(&project, "classes").into_iter().next() {
            let class_doc = m47_v1_open_record(&mut h, "classes", &class_key);
            let class_name = f7_record_name(&project, "classes", &class_key);
            let mut class_tabs = w2_editor(&h, &class_doc).tab_captions();
            if class_tabs.is_empty() {
                class_tabs.push("General".to_owned());
            }
            for tab in class_tabs {
                if tab != "General" && !m47_v1_select_tab(&mut h, &class_doc, &tab) {
                    continue;
                }
                w2_scroll_top(&mut h, &class_doc);
                w2_settle_thumbs(&mut h);
                ux_tour_settle(&mut h);
                let what = if tab == "Stat Curve" {
                    format!(
                        "Class editor for {class_name} (`{}`) — Stat Curve tab with the derived stat curve chart and allocation controls",
                        class_key.as_str()
                    )
                } else {
                    format!(
                        "Class editor for {class_name} (`{}`) — {tab} tab with class stats",
                        class_key.as_str()
                    )
                };
                tour.shot(
                    &mut h,
                    &format!("class-editor-{}", ux_tour_slug(&tab)),
                    &what,
                    "double-clicked the class in the Classes table (or Project tree)",
                );
            }
        } else {
            tour.skip("Class editor", "no classes in the imported project");
        }

        // ---- Bulk edit dialog ----
        ux_tour_close_all(&mut h);
        let class_keys = m47_v1_sorted_keys(&project, "classes");
        if class_keys.len() >= 2 {
            let (first_class, second_class) = (class_keys[0].clone(), class_keys[1].clone());
            h.send(Msg::Tree(TreeMsg::ContextAction {
                action: TreeAction::BulkEdit,
                node_key: "table:classes".to_owned(),
            }));
            ux_tour_settle(&mut h);
            if h.app().bulk_edit_dialog.is_some() {
                h.send(Msg::Bulk(BulkMsg::Filter(String::new())));
                ux_tour_settle(&mut h);
                let shown: Vec<usize> = {
                    let dialog = h.app().bulk_edit_dialog.as_ref().expect("bulk dialog");
                    dialog
                        .records
                        .iter()
                        .enumerate()
                        .filter(|(_, (key, _))| key == &first_class || key == &second_class)
                        .filter_map(|(index, _)| {
                            dialog.shown.iter().position(|&shown| shown == index)
                        })
                        .collect()
                };
                for row in shown {
                    h.send(Msg::Bulk(BulkMsg::ToggleRow { row, checked: true }));
                }
                ux_tour_settle(&mut h);
                let (str_edit, filter) = {
                    let dialog = h.app().bulk_edit_dialog.as_ref().expect("bulk dialog");
                    let str_edit = dialog.fields.iter().find_map(|row| match &row.widget {
                        crate::dialogs::bulk_edit::BulkWidget::Int { edit }
                            if row.path.as_str() == "str" =>
                        {
                            Some(*edit)
                        }
                        _ => None,
                    });
                    (str_edit, dialog.filter)
                };
                if let Some(edit) = str_edit
                    && let Some(classes) = project.tables.get("classes")
                {
                    let avoid: Vec<i64> = [&first_class, &second_class]
                        .iter()
                        .filter_map(|key| {
                            classes
                                .get(*key)
                                .and_then(|record| record.get("str"))
                                .and_then(|value| match value {
                                    Value::Int(number) => Some(*number),
                                    _ => None,
                                })
                        })
                        .collect();
                    let mut value = 77i64;
                    while avoid.contains(&value) {
                        value += 1;
                    }
                    h.focus_widget(edit);
                    h.ui()[edit].select_all();
                    h.type_text(&value.to_string());
                    ux_tour_settle(&mut h);
                }
                tour.shot(
                    &mut h,
                    "bulk-edit-dialog",
                    "Bulk edit dialog for Classes with two records checked, a pending STR value, the summary line and Apply/Cancel",
                    "Project tree context menu > Bulk Edit on Classes",
                );
                h.focus_widget(filter);
                h.press_key(InputKey::Escape, Modifiers::NONE);
                ux_tour_settle(&mut h);
                if h.app().bulk_edit_dialog.is_some() {
                    h.send(Msg::Bulk(BulkMsg::Result(ModalResult::Cancel)));
                    ux_tour_settle(&mut h);
                }
            } else {
                tour.skip("Bulk edit dialog", "Bulk Edit did not open a dialog");
            }
        } else {
            tour.skip("Bulk edit dialog", "no classes in the imported project");
        }

        // ---- Split view: two record editors side by side ----
        ux_tour_close_all(&mut h);
        let split_keys = m47_v1_sorted_keys(&project, "items");
        if split_keys.len() >= 2 {
            let left_doc = m47_v1_open_record(&mut h, "items", &split_keys[0]);
            let right_doc = m47_v1_open_record(&mut h, "items", &split_keys[1]);
            w2_settle_thumbs(&mut h);
            ux_tour_settle(&mut h);
            let dock = h.app().dock;
            h.send(Msg::Menu(MenuMsg::SplitEditor));
            ux_tour_settle(&mut h);
            if h.ui()[dock].is_document_area_split() {
                let left_name = f7_record_name(&project, "items", &split_keys[0]);
                let right_name = f7_record_name(&project, "items", &split_keys[1]);
                tour.shot(
                    &mut h,
                    "split-view",
                    &format!(
                        "Split editor with two item editors side by side: {left_name} on the left and {right_name} on the right"
                    ),
                    "opened two item documents and chose Window > Split Editor",
                );
            } else {
                tour.skip("Split view", "Split Editor did not split the document area");
            }
            h.send(Msg::Menu(MenuMsg::CloseSplit));
            ux_tour_settle(&mut h);
            let _ = (left_doc, right_doc);
        } else {
            tour.skip("Split view", "fewer than two items in the imported project");
        }

        // ---- Shop editor ----
        ux_tour_close_all(&mut h);
        let shop_key = u1_find_shop_with_trades_and_crafts(&project)
            .map(|(key, _)| key)
            .or_else(|| m47_v1_sorted_keys(&project, "shops").into_iter().next());
        if let Some(shop_key) = shop_key {
            let shop_doc = m47_v1_open_record(&mut h, "shops", &shop_key);
            let shop_name = f7_record_name(&project, "shops", &shop_key);
            w2_scroll_top(&mut h, &shop_doc);
            w2_settle_thumbs(&mut h);
            ux_tour_settle(&mut h);
            tour.shot(
                &mut h,
                "shop-editor",
                &format!(
                    "Shop editor for {shop_name} (`{}`) with Trades and Crafts grids and hosted-by references",
                    shop_key.as_str()
                ),
                "double-clicked the shop in the Shops table (or Project tree)",
            );
        } else {
            tour.skip("Shop editor", "no shops in the imported project");
        }

        // ---- Inn editor ----
        ux_tour_close_all(&mut h);
        let inn_key = u1_find_inn_with_map(&project)
            .or_else(|| m47_v1_sorted_keys(&project, "inns").into_iter().next());
        if let Some(inn_key) = inn_key {
            let inn_doc = m47_v1_open_record(&mut h, "inns", &inn_key);
            let inn_name = f7_record_name(&project, "inns", &inn_key);
            w2_scroll_top(&mut h, &inn_doc);
            w2_settle_thumbs(&mut h);
            ux_tour_settle(&mut h);
            tour.shot(
                &mut h,
                "inn-editor",
                &format!(
                    "Inn editor for {inn_name} (`{}`) with Spawn, Sleep, Alternate Spawn and Questions sections and map references",
                    inn_key.as_str()
                ),
                "double-clicked the inn in the Inns table (or Project tree)",
            );
        } else {
            tour.skip("Inn editor", "no inns in the imported project");
        }

        // ---- Skill master editor and Required spells modal ----
        ux_tour_close_all(&mut h);
        let master_choice = u1_find_skill_master(&project).or_else(|| {
            m47_v1_sorted_keys(&project, "skill_masters")
                .into_iter()
                .next()
                .map(|key| (key, 0))
        });
        if let Some((key, row)) = master_choice {
            let doc = m47_v1_open_record(&mut h, "skill_masters", &key);
            let name = f7_record_name(&project, "skill_masters", &key);
            if let Some(grid) = h
                .app()
                .documents
                .iter()
                .find(|document| document.key == doc)
                .and_then(|document| document.editor.as_ref())
                .and_then(|editor| editor.grids.get(&FieldPath::new("skills")))
                .map(|grid| grid.grid)
            {
                h.ui()[grid].select(Some((row, 0)));
            }
            h.send(Msg::Editor(EditorMsg::GridSelected {
                doc: doc.clone(),
                path: FieldPath::new("skills"),
                row,
            }));
            w2_settle_thumbs(&mut h);
            w2_scroll_top(&mut h, &doc);
            ux_tour_settle(&mut h);
            tour.shot(
                &mut h,
                "skill-master-editor",
                &format!(
                    "Skill master editor for {name} (`{}`) with skill row {row} selected and its detail pane and requirements",
                    key.as_str()
                ),
                "double-clicked the skill master in the Skill Masters table (or Project tree)",
            );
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
            if let Some(button) = requires_button {
                h.click_widget(button);
                ux_tour_settle(&mut h);
                tour.shot(
                    &mut h,
                    "skill-master-required-spells-dialog",
                    &format!(
                        "Required spells dialog for skill master {name} with a filter box and a spell checklist (up to four)"
                    ),
                    "clicked Required spells on the selected skill row in the skill master editor",
                );
                h.send(Msg::Editor(EditorMsg::RefListResult {
                    doc: doc.clone(),
                    result: ModalResult::Cancel,
                }));
                ux_tour_settle(&mut h);
            } else {
                tour.skip(
                    "Skill master Required spells dialog",
                    "Required spells button was not found",
                );
            }
        } else {
            tour.skip(
                "Skill master editor",
                "no skill masters in the imported project",
            );
        }

        // ---- Formulas ----
        ux_tour_close_all(&mut h);
        h.send(Msg::Document(DocumentMsg::Open(DocKey::Formulas)));
        ux_tour_settle(&mut h);
        if let Some(row) = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == DocKey::Formulas)
            .and_then(|document| document.formula.as_ref())
            .and_then(|formula| {
                formula
                    .items
                    .iter()
                    .position(|(field, _)| field.to_string() == "hit_rate")
            })
        {
            h.send(Msg::Formula(FormulaMsg::Select {
                doc: DocKey::Formulas,
                row,
            }));
            ux_tour_settle(&mut h);
        }
        if h.app()
            .documents
            .iter()
            .any(|document| document.key == DocKey::Formulas && document.formula.is_some())
        {
            tour.shot(
                &mut h,
                "formulas-editor",
                "Formulas document with the formula list, expression editor, sample variables and live result for Hit rate",
                "palette command 'Open Formulas' / Project menu document",
            );
        } else {
            tour.skip("Formulas editor", "Formulas document did not open");
        }

        // ---- Schema editor: all five tabs ----
        ux_tour_close_all(&mut h);
        let schema_doc = DocKey::Schema("items".to_owned());
        h.send(Msg::Document(DocumentMsg::Open(schema_doc.clone())));
        ux_tour_settle(&mut h);
        if h.app()
            .documents
            .iter()
            .any(|document| document.key == schema_doc && document.schema_doc.is_some())
        {
            if let Some(row) = h
                .app()
                .documents
                .iter()
                .find(|document| document.key == schema_doc)
                .and_then(|document| document.schema_doc.as_ref())
                .and_then(|state| {
                    state
                        .field_rows
                        .iter()
                        .position(|row| row.path.to_string() == "spec2")
                        .or(Some(0))
                })
            {
                h.send(Msg::Schema(SchemaMsg::SelectField {
                    doc: schema_doc.clone(),
                    row,
                }));
                ux_tour_settle(&mut h);
            }
            for (index, name, what) in [
                (
                    0,
                    "fields",
                    "Schema editor for schema/items.toml — Fields tab with field list and property editor",
                ),
                (
                    1,
                    "groups",
                    "Schema editor for schema/items.toml — Groups tab with editor group ordering",
                ),
                (
                    2,
                    "enums",
                    "Schema editor for schema/items.toml — Enums tab with enum values, flags and attributes",
                ),
                (
                    3,
                    "layouts",
                    "Schema editor for schema/items.toml — Layouts tab with binary layout fields and headers",
                ),
                (
                    4,
                    "sample",
                    "Schema editor for schema/items.toml — Sample tab with live sample record re-encoding",
                ),
            ] {
                if index > 0 {
                    h.send(Msg::Schema(SchemaMsg::TabSelected {
                        doc: schema_doc.clone(),
                        index,
                    }));
                    ux_tour_settle(&mut h);
                }
                tour.shot(
                    &mut h,
                    &format!("schema-editor-{name}"),
                    what,
                    "palette command 'Open Items Schema' / opened schema/items.toml",
                );
            }
        } else {
            tour.skip("Schema editor", "items schema document did not open");
        }

        // ---- Schema update dialog ----
        ux_tour_close_all(&mut h);
        h.send(Msg::Menu(MenuMsg::UpdateSchemas));
        ux_tour_settle(&mut h);
        if h.app().schema_update_dialog.is_some() {
            h.send(Msg::Work(WorkMsg::SchemaUpdatePreset(0)));
            ux_tour_settle(&mut h);
            tour.shot(
                &mut h,
                "schema-update-dialog",
                "Update Schemas from Preset dialog listing available preset changes with checkboxes and summary",
                "Project > Update Schemas from Preset… with the 0.3.x preset selected",
            );
            h.press_key(InputKey::Escape, Modifiers::NONE);
            ux_tour_settle(&mut h);
            if h.app().schema_update_dialog.is_some() {
                h.send(Msg::Work(WorkMsg::SchemaUpdateResult(ModalResult::Cancel)));
                ux_tour_settle(&mut h);
            }
        } else {
            tour.skip(
                "Schema update dialog",
                "Project > Update Schemas did not open",
            );
        }

        // ---- Quest editor source, graph and translation report ----
        ux_tour_close_all(&mut h);
        let quest_key = project
            .quests
            .iter()
            .find(|(_, source)| source.text.contains("Ayla's Quest"))
            .map(|(key, _)| key.clone())
            .or_else(|| {
                project
                    .quests
                    .iter()
                    .find(|(_, source)| {
                        let states = source.text.matches("\nstate ").count();
                        (4..=12).contains(&states)
                    })
                    .map(|(key, _)| key.clone())
            })
            .or_else(|| project.quests.keys().next().cloned());
        if let Some(key) = quest_key {
            let doc = DocKey::Quest(key.clone());
            h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
            ux_tour_settle(&mut h);
            tour.shot(
                &mut h,
                "quest-source-editor",
                &format!(
                    "Quest editor for {} (`{}`) — Source tab with syntax highlighting, reference chips, completion and diagnostics",
                    f7_record_name(&project, "quests", &key),
                    key.as_str()
                ),
                "opened the quest from Quests in the Project tree",
            );
            h.send(Msg::Quest(QuestMsg::TabSelected {
                doc: doc.clone(),
                index: 1,
            }));
            ux_tour_wait_graph(&mut h, &doc);
            if h.app()
                .documents
                .iter()
                .find(|document| document.key == doc)
                .and_then(|document| document.quest.as_ref())
                .is_some_and(|quest| quest.graph_fitted && quest.graph_size.0 > 400)
            {
                tour.shot(
                    &mut h,
                    "quest-state-graph",
                    &format!(
                        "Quest editor for {} (`{}`) — read-only State graph tab with labeled states and rules",
                        f7_record_name(&project, "quests", &key),
                        key.as_str()
                    ),
                    "selected the State graph tab in the quest editor",
                );
            } else {
                tour.skip("Quest state graph", "graph did not finish layout in time");
            }
            h.send(Msg::Quest(QuestMsg::TabSelected {
                doc: doc.clone(),
                index: 0,
            }));
            ux_tour_settle(&mut h);
            h.send(Msg::Quest(QuestMsg::TranslateRequest { doc: doc.clone() }));
            ux_tour_settle(&mut h);
            if let Some(form) = h
                .app()
                .quest_translate_dialog
                .as_ref()
                .map(|dialog| dialog.form)
            {
                tour.shot(
                    &mut h,
                    "quest-translate-dialog",
                    &format!(
                        "Quest dialect translation report dialog for {} with the conversion losses and OK/Cancel",
                        f7_record_name(&project, "quests", &key)
                    ),
                    "clicked Translate in the quest editor header",
                );
                h.ui().close(form);
                h.send(Msg::Quest(QuestMsg::TranslateResult {
                    result: ModalResult::Cancel,
                }));
                ux_tour_settle(&mut h);
            } else {
                tour.skip(
                    "Quest translation dialog",
                    "Translate did not open the report dialog",
                );
            }
        } else {
            tour.skip("Quest editor", "no quests in the imported project");
        }

        // ---- Map editor: every layer, entity list, selection and largest map ----
        ux_tour_close_all(&mut h);
        m47_v1_tree_clear_filter(&mut h);
        let schema = project.map_schema().expect("maps schema").clone();
        let town_key = find_town_map(&project)
            .or_else(|| find_map_with_ground(&project))
            .or_else(|| project.map_documents.keys().next().cloned());
        if let Some(town_key) = town_key {
            let town_name = g2_map_name(&project, &town_key);
            let town_doc = m47_v1_open_map(&mut h, &town_key);
            w2_settle_thumbs(&mut h);
            ux_tour_settle(&mut h);
            let palette_panel = h.app().palette_dock.as_ref().map(|dock| dock.panel);
            let graphic_layers = schema
                .map
                .as_ref()
                .map(|map| map.graphic_layers.clone())
                .unwrap_or_default();
            for layer in &graphic_layers {
                m11_send_map_edit(
                    &mut h,
                    &town_doc,
                    MapEditMsg::SetActiveLayer(LayerId::Graphic(layer.key.clone())),
                );
                if let Some(panel) = palette_panel {
                    h.ui().activate_panel(panel);
                }
                w2_settle_thumbs(&mut h);
                ux_tour_settle(&mut h);
                tour.shot(
                    &mut h,
                    &format!("map-layer-{}", ux_tour_slug(&layer.label)),
                    &format!(
                        "Map editor for {town_name} (`{}`) — '{}' graphic layer active with its tile palette",
                        town_key.as_str(),
                        layer.label
                    ),
                    &format!(
                        "opened the map from Maps in Project tree and selected '{}' in the layer list",
                        layer.label
                    ),
                );
            }
            if let Some(grid) = schema
                .map
                .as_ref()
                .and_then(|map| map.grid_layers.first())
                .cloned()
            {
                m11_send_map_edit(
                    &mut h,
                    &town_doc,
                    MapEditMsg::SetActiveLayer(LayerId::Grid(grid.key.clone())),
                );
                if let Some(panel) = palette_panel {
                    h.ui().activate_panel(panel);
                }
                w2_settle_thumbs(&mut h);
                ux_tour_settle(&mut h);
                tour.shot(
                    &mut h,
                    "map-layer-specs",
                    &format!(
                        "Map editor for {town_name} (`{}`) — Specs layer active with the tile-spec list palette",
                        town_key.as_str()
                    ),
                    "selected the Specs layer in the map layer list",
                );
            } else {
                tour.skip("Map Specs layer", "no grid/spec layer in the map schema");
            }
            for (role, screen, label) in [
                ("warp", "map-layer-warp", "Warp"),
                ("npc_spawn", "map-layer-npc-spawn", "NPC Spawn"),
                ("item_spawn", "map-layer-item-spawn", "Item Spawn"),
                ("sign", "map-layer-sign", "Sign"),
            ] {
                let Some(layer_def) = entity_layer_by_role(&schema, role).cloned() else {
                    tour.skip(
                        &format!("Map {label} layer"),
                        "no such entity layer in the map schema",
                    );
                    continue;
                };
                let layer_key = layer_def.key.clone();
                if let Some((map_key, tile, _)) =
                    ux_tour_layer_with_tile(&project, role, Some(&town_key))
                {
                    // Always activate the map the chosen tile lies on: reusing
                    // the earlier town document without reopening it left the
                    // previous map's layer on screen for the Sign shot.
                    let doc = m47_v1_open_map(&mut h, &map_key);
                    w2_settle_thumbs(&mut h);
                    ux_tour_settle(&mut h);
                    let expected_panel = doc.panel_id();
                    let active_doc = {
                        let dock = h.app().dock;
                        h.ui()[dock].active_document_id().map(str::to_owned)
                    };
                    assert_eq!(
                        active_doc.as_deref(),
                        Some(expected_panel.as_str()),
                        "{screen}: map `{}` is the active document before capturing the {label} layer",
                        map_key.as_str()
                    );
                    m11_send_map_edit(
                        &mut h,
                        &doc,
                        MapEditMsg::SetActiveLayer(LayerId::Entity(layer_key.clone())),
                    );
                    m11_send_map_edit(
                        &mut h,
                        &doc,
                        MapEditMsg::CopyLayer {
                            tile,
                            layer: LayerId::Entity(layer_key.clone()),
                        },
                    );
                    if let Some(panel) = palette_panel {
                        h.ui().activate_panel(panel);
                    }
                    w2_settle_thumbs(&mut h);
                    ux_tour_settle(&mut h);
                    let expected_layer = LayerId::Entity(layer_key.clone());
                    let (active_layer, list_active, stamp_records) = {
                        let map = h
                            .app()
                            .documents
                            .iter()
                            .find(|document| document.key == doc)
                            .and_then(|document| document.map.as_ref())
                            .expect("map document open");
                        let stamp = map.edit.stamp(&layer_key).expect("stamp form loaded");
                        (
                            map.edit.active_layer.clone(),
                            map.layers_ui
                                .as_ref()
                                .and_then(|layers| layers.active_layer()),
                            stamp.records.clone(),
                        )
                    };
                    assert_eq!(
                        active_layer, expected_layer,
                        "{screen}: the {label} entity layer is active in the map document"
                    );
                    assert_eq!(
                        list_active,
                        Some(expected_layer),
                        "{screen}: the layer list highlights the {label} layer"
                    );
                    assert!(
                        !stamp_records.is_empty()
                            && stamp_records.iter().all(|record| {
                                entity_coord(&layer_def.fields, record) == Some(tile)
                            }),
                        "{screen}: the stamp holds the {label} at {tile:?}: {stamp_records:?}"
                    );
                    let palette_title = h
                        .app()
                        .palette_dock
                        .as_ref()
                        .and_then(|palette| palette.help_title);
                    let palette_title =
                        palette_title.map(|label| h.ui()[label].caption().to_owned());
                    let expected_title = h
                        .app()
                        .documents
                        .iter()
                        .find(|document| document.key == doc)
                        .and_then(|document| document.map.as_ref())
                        .and_then(|map| {
                            crate::map_edit::entity_edit::mode_title(&map.edit, &schema)
                        });
                    assert_eq!(
                        palette_title, expected_title,
                        "{screen}: the palette shows the {label} form"
                    );
                    tour.shot(
                        &mut h,
                        screen,
                        &format!(
                            "Map editor for `{}` — {label} layer active with a real {label} at {tile:?} copied into the stamp form",
                            map_key.as_str()
                        ),
                        &format!(
                            "selected the {label} layer and used the tile context menu Copy {label} action"
                        ),
                    );
                } else {
                    let doc = m47_v1_open_map(&mut h, &town_key);
                    m11_send_map_edit(
                        &mut h,
                        &doc,
                        MapEditMsg::SetActiveLayer(LayerId::Entity(layer_key.clone())),
                    );
                    if let Some(panel) = palette_panel {
                        h.ui().activate_panel(panel);
                    }
                    ux_tour_settle(&mut h);
                    tour.shot(
                        &mut h,
                        screen,
                        &format!(
                            "Map editor for {town_name} (`{}`) — {label} layer active with its stamp form",
                            town_key.as_str()
                        ),
                        &format!("selected the {label} layer in the map layer list"),
                    );
                }
            }

            // Entity List dock.
            let _town_doc = m47_v1_open_map(&mut h, &town_key);
            w2_settle_thumbs(&mut h);
            ux_tour_settle(&mut h);
            if let Some((panel, tree)) = h
                .app()
                .entity_list_dock
                .as_ref()
                .map(|dock| (dock.panel, dock.tree))
            {
                h.ui().activate_panel(panel);
                ux_tour_settle(&mut h);
                let row_key = h.app().entity_list_dock.as_ref().and_then(|dock| {
                    dock.rows
                        .iter()
                        .find(|row| row.coord.is_some())
                        .map(|row| row.key.clone())
                });
                if let Some(row_key) = row_key
                    && let Some(point) = ux_tree_row_point(&mut h, tree, &row_key)
                {
                    h.click(point);
                    ux_tour_settle(&mut h);
                }
                tour.shot(
                    &mut h,
                    "map-entity-list",
                    &format!(
                        "Map editor for {town_name} with the right-hand Entity List dock showing named entities and a selected row centered on the map"
                    ),
                    "activated the Entity List tab in the map editor's right dock",
                );
            } else {
                tour.skip("Map Entity List", "Entity List dock was missing");
            }

            // Brush Shape dialog over the map editor.
            let shape_doc = m47_v1_open_map(&mut h, &town_key);
            w2_settle_thumbs(&mut h);
            ux_tour_settle(&mut h);
            h.send(Msg::View(ViewMsg::OpenBrushShapeEditor));
            ux_tour_settle(&mut h);
            if let Some(dialog) = h.app().brush_shape_dialog.as_ref() {
                let form = dialog.form;
                let cells = dialog.cells.clone();
                for index in [7usize, 11, 13, 17] {
                    if let Some(cell) = cells.get(index) {
                        h.click_widget(*cell);
                        ux_tour_settle(&mut h);
                    }
                }
                let shape = m47_v1_map_doc(&h, &shape_doc)
                    .map(|map| map.edit.shape.summary())
                    .unwrap_or_default();
                tour.shot(
                    &mut h,
                    "brush-shape-dialog",
                    &format!(
                        "Brush Shape dialog over the map editor with a plus-shaped 5×5 brush ({shape}), Reset and Close visible"
                    ),
                    "Map editor: View > Brush Shape and toggled the four cells around the center",
                );
                h.press_key(InputKey::Escape, Modifiers::NONE);
                ux_tour_settle(&mut h);
                if h.app().brush_shape_dialog.is_some() {
                    h.ui().close(form);
                    h.send(Msg::Map(MapMsg::BrushShapeResult { form }));
                    ux_tour_settle(&mut h);
                }
                m11_send_map_edit(&mut h, &shape_doc, MapEditMsg::ResetShape);
                ux_tour_settle(&mut h);
            } else {
                tour.skip(
                    "Brush Shape dialog",
                    "View > Brush Shape did not open the dialog",
                );
            }

            // Select tool: isometric selection and paste preview.
            let ground_key = graphic_layers
                .first()
                .map(|layer| layer.key.clone())
                .unwrap_or_else(|| "ground".to_owned());
            let select_doc = m47_v1_open_map(&mut h, &town_key);
            w2_settle_thumbs(&mut h);
            ux_tour_settle(&mut h);
            m11_send_map_edit(
                &mut h,
                &select_doc,
                MapEditMsg::SetActiveLayer(LayerId::Graphic(ground_key.clone())),
            );
            m11_send_map_edit(&mut h, &select_doc, MapEditMsg::SetTool(Tool::Select));
            let center = project
                .map_documents
                .get(&town_key)
                .map(|map| (map_width(map, &schema) / 2, map_height(map, &schema) / 2))
                .unwrap_or((0, 0));
            h.send(Msg::Map(MapMsg::CenterOn {
                doc: select_doc.clone(),
                tile: Some(center),
            }));
            ux_tour_settle(&mut h);
            let start = m47_v1_map_tile_point(&h, &select_doc, (center.0 - 1, center.1 - 1));
            let end = m47_v1_map_tile_point(&h, &select_doc, (center.0 + 1, center.1 + 1));
            if let (Some((p1, _)), Some((p2, _))) = (start, end) {
                h.pointer_move(p1);
                h.mouse_button(MouseButton::Left, true);
                h.pointer_move(p2);
                h.mouse_button(MouseButton::Left, false);
                ux_tour_settle(&mut h);
                if let Some(viewport) = m47_v1_map_doc(&h, &select_doc).map(|map| map.viewport) {
                    h.focus_widget(viewport);
                }
                h.press_key(InputKey::Char('c'), command_modifiers());
                h.press_key(InputKey::Char('v'), command_modifiers());
                ux_tour_settle(&mut h);
                if let Some((target, _)) =
                    m47_v1_map_tile_point(&h, &select_doc, (center.0 + 2, center.1))
                {
                    h.pointer_move(target);
                    ux_tour_settle(&mut h);
                    tour.shot(
                        &mut h,
                        "map-selection",
                        &format!(
                            "Map editor for {town_name} — Select tool with a three-by-three isometric tile selection, copy/paste preview and status strip"
                        ),
                        "dragged a three-by-three tile rectangle with the Select tool, then pressed Ctrl+C and Ctrl+V",
                    );
                    h.press_key(InputKey::Escape, Modifiers::NONE);
                    ux_tour_settle(&mut h);
                } else {
                    tour.skip("Map selection", "paste target tile was not visible");
                }
            } else {
                tour.skip(
                    "Map selection",
                    "selection tiles were not visible on the map",
                );
            }

            // Largest map, zoomed out.
            let big_map_key = ux_pick_big_and_small_maps(&project).0;
            if let Some(big_key) = big_map_key {
                let big_name = g2_map_name(&project, &big_key);
                let big_doc = m47_v1_open_map(&mut h, &big_key);
                w2_settle_thumbs(&mut h);
                ux_tour_settle(&mut h);
                h.send(Msg::Map(MapMsg::SetZoom {
                    doc: big_doc.clone(),
                    zoom: 25,
                }));
                ux_tour_settle(&mut h);
                tour.shot(
                    &mut h,
                    "map-largest-zoomed-out",
                    &format!(
                        "Largest map in the project ({big_name}, `{}`) zoomed out to 25%",
                        big_key.as_str()
                    ),
                    "opened the largest map and zoomed out with the wheel / View > Zoom Out to 25%",
                );
            } else {
                tour.skip("Largest map", "no map found");
            }
        } else {
            tour.skip("Map documents", "no maps in the imported project");
        }

        // ---- Graphics library, frame grid sheets ----
        ux_tour_close_all(&mut h);
        let gfx_file = if project.graphics.files.contains_key("gfx021") {
            "gfx021".to_owned()
        } else {
            project
                .graphics
                .files
                .keys()
                .next()
                .cloned()
                .unwrap_or_else(|| "gfx021".to_owned())
        };
        if project.graphics.files.contains_key(&gfx_file) {
            let doc = m47_v1_open_gfx(&mut h, &gfx_file);
            if let Some(gfx) = h
                .app()
                .documents
                .iter()
                .find(|document| document.key == doc)
                .and_then(|document| document.gfx.as_ref())
                && gfx.visible.len() > 4
            {
                h.send(Msg::Gfx(GfxMsg::DocSelect {
                    doc: doc.clone(),
                    row: 4,
                }));
                w2_settle_thumbs(&mut h);
                ux_tour_settle(&mut h);
            }
            let lib_name = project.gfx_display_name(&gfx_file);
            tour.shot(
                &mut h,
                "graphics-library",
                &format!(
                    "Graphics library browser for {lib_name} (`{gfx_file}`) with entry grid, selected preview and Used-by references"
                ),
                "opened the library from Graphics in the Project tree (or palette Open command)",
            );
        } else {
            tour.skip(
                "Graphics library",
                "no graphics libraries in the imported project",
            );
        }

        ux_tour_close_all(&mut h);
        if project.graphics.files.contains_key("gfx021") {
            let lib_doc = m47_v1_open_gfx(&mut h, "gfx021");
            h.send(Msg::Gfx(GfxMsg::OpenSheet {
                doc: lib_doc,
                row: Some(0),
            }));
            ux_tour_settle(&mut h);
            let sheet_key = h
                .app()
                .documents
                .iter()
                .find(|document| {
                    matches!(&document.key, DocKey::GfxSheet { file, .. } if file == "gfx021")
                        && document.sheet.is_some()
                })
                .map(|document| document.key.clone());
            if let Some(sheet_key) = sheet_key {
                w2_settle_thumbs(&mut h);
                ux_tour_settle(&mut h);
                let cell = h
                    .app()
                    .documents
                    .iter()
                    .find(|document| document.key == sheet_key)
                    .and_then(|document| document.sheet.as_ref())
                    .and_then(|sheet| sheet.cell_rects.get(4).copied());
                if let Some((x, y, w, hh)) = cell {
                    h.send(Msg::Gfx(GfxMsg::SheetClick {
                        doc: sheet_key.clone(),
                        point: Point::new(x + w / 2, y + hh / 2),
                        toggle: false,
                        range: false,
                    }));
                    ux_tour_settle(&mut h);
                }
                let title = h
                    .app()
                    .documents
                    .iter()
                    .find(|document| document.key == sheet_key)
                    .and_then(|document| document.sheet.as_ref())
                    .map(|sheet| sheet.title.clone())
                    .unwrap_or_else(|| "NPC graphic".to_owned());
                tour.shot(
                    &mut h,
                    "sheet-frame-grid-npc",
                    &format!(
                        "Frame grid editor for {title} with frame cells, captions, animation preview and Replace/Export/Clear/zoom toolbar"
                    ),
                    "opened gfx021 in the Graphics library and pressed Open Sheet on the selected NPC entry",
                );
            } else {
                tour.skip(
                    "NPC frame grid sheet",
                    "Open Sheet did not open a sheet document",
                );
            }
        } else {
            tour.skip("NPC frame grid sheet", "gfx021 is not present");
        }

        ux_tour_close_all(&mut h);
        if project.graphics.files.contains_key("gfx008") {
            let lib_doc = m47_v1_open_gfx(&mut h, "gfx008");
            h.send(Msg::Gfx(GfxMsg::OpenSheet {
                doc: lib_doc,
                row: Some(0),
            }));
            ux_tour_settle(&mut h);
            let sheet_key = h
                .app()
                .documents
                .iter()
                .find(|document| {
                    matches!(&document.key, DocKey::GfxSheet { file, .. } if file == "gfx008")
                        && document.sheet.is_some()
                })
                .map(|document| document.key.clone());
            if let Some(sheet_key) = sheet_key {
                w2_settle_thumbs(&mut h);
                ux_tour_settle(&mut h);
                let cell = h
                    .app()
                    .documents
                    .iter()
                    .find(|document| document.key == sheet_key)
                    .and_then(|document| document.sheet.as_ref())
                    .and_then(|sheet| sheet.cell_rects.first().copied());
                if let Some((x, y, w, hh)) = cell {
                    h.send(Msg::Gfx(GfxMsg::SheetClick {
                        doc: sheet_key.clone(),
                        point: Point::new(x + w / 2, y + hh / 2),
                        toggle: false,
                        range: false,
                    }));
                    ux_tour_settle(&mut h);
                }
                let title = h
                    .app()
                    .documents
                    .iter()
                    .find(|document| document.key == sheet_key)
                    .and_then(|document| document.sheet.as_ref())
                    .map(|sheet| sheet.title.clone())
                    .unwrap_or_else(|| "Skin 0".to_owned());
                tour.shot(
                    &mut h,
                    "sheet-frame-grid-character-body",
                    &format!(
                        "Frame grid editor for {title} (character body, gfx008) with body sheet frames and character preview"
                    ),
                    "opened Character Bodies (gfx008) in the Graphics library and pressed Open Sheet on Skin 0",
                );
            } else {
                tour.skip(
                    "Character body frame grid sheet",
                    "Open Sheet did not open a gfx008 sheet document",
                );
            }
        } else {
            tour.skip("Character body frame grid sheet", "gfx008 is not present");
        }

        // ---- Paint editor ----
        ux_tour_close_all(&mut h);
        if project.graphics.files.contains_key("gfx021") {
            let ids = project.gfx_ids("gfx021");
            let paint_id = if ids.contains(&7) {
                7
            } else {
                ids.into_iter().next().unwrap_or(1)
            };
            let paint_doc = DocKey::GfxPaint {
                file: "gfx021".to_owned(),
                id: paint_id,
            };
            h.send(Msg::Document(DocumentMsg::Open(paint_doc.clone())));
            w2_settle_thumbs(&mut h);
            ux_tour_settle(&mut h);
            let frame_cell = h
                .app()
                .documents
                .iter()
                .find(|document| document.key == paint_doc)
                .and_then(|document| document.paint.as_ref())
                .and_then(|paint| {
                    paint
                        .frames
                        .iter()
                        .position(|frame| frame.caption == "Walk Down 2")
                        .and_then(|index| paint.frame_cell_center(index))
                });
            if let Some(cell) = frame_cell {
                let buttons = MouseButtons {
                    left: true,
                    ..Default::default()
                };
                h.send(Msg::Paint(PaintMsg::FrameMouse {
                    doc: paint_doc.clone(),
                    event: MouseEvent {
                        kind: MouseKind::Down(MouseButton::Left),
                        position: cell,
                        buttons,
                        modifiers: Modifiers::NONE,
                        clicks: 1,
                    },
                }));
                ux_tour_settle(&mut h);
            }
            if h.app()
                .documents
                .iter()
                .any(|document| document.key == paint_doc && document.paint.is_some())
            {
                let subject = crate::display::gfx_subject_title(Some(&project), "gfx021", paint_id);
                tour.shot(
                    &mut h,
                    "paint-editor",
                    &format!(
                        "Paint editor for {subject} with tool buttons, color palette, centered canvas, frame grid, layers and preview"
                    ),
                    "opened the graphics entry in Paint from the graphics library",
                );
            } else {
                tour.skip("Paint editor", "GfxPaint document did not open");
            }
        } else {
            tour.skip("Paint editor", "gfx021 is not present");
        }

        // ---- Client strings and help page ----
        ux_tour_close_all(&mut h);
        for (screen, file, label) in [
            ("client-strings-credits", "strings/dat001.toml", "Credits"),
            (
                "client-strings-word-filter",
                "strings/dat003.toml",
                "Word Filter",
            ),
            (
                "client-strings-dialog-texts",
                "strings/dat005.toml",
                "Dialog Texts",
            ),
            ("client-strings-ui-texts", "strings/dat006.toml", "UI Texts"),
        ] {
            if project.client_files.contains_key(file) {
                h.send(Msg::Document(DocumentMsg::Open(DocKey::Text(
                    file.to_owned(),
                ))));
                ux_tour_settle(&mut h);
                tour.shot(
                    &mut h,
                    screen,
                    &format!(
                        "Client Strings editor for {label} (`{file}`) with its id/text grid and filter"
                    ),
                    &format!(
                        "opened {label} under Client Strings in the Project tree (or the palette Open command)"
                    ),
                );
            } else {
                tour.skip(label, "string table is not present in the imported project");
            }
        }
        ux_tour_close_all(&mut h);
        let help_key = project
            .client_files
            .keys()
            .find(|relative| relative.as_str() == "help/index.txt")
            .or_else(|| {
                project
                    .client_files
                    .keys()
                    .find(|relative| relative.starts_with("help/") && relative.ends_with(".txt"))
            })
            .cloned();
        if let Some(key) = help_key {
            h.send(Msg::Document(DocumentMsg::Open(DocKey::Text(key.clone()))));
            ux_tour_settle(&mut h);
            tour.shot(
                &mut h,
                "help-pages-editor",
                &format!("Help page editor for {key} with editable source and rendered preview"),
                &format!("opened {key} under Help Pages in the Project tree"),
            );
        } else {
            tour.skip(
                "Help page editor",
                "no help/*.txt client files in the imported project",
            );
        }

        // ---- Git changes, history, diff and branch dialogs ----
        ux_tour_close_all(&mut h);
        h.send(Msg::Git(crate::msg::GitMsg::Refresh));
        ux_tour_settle(&mut h);
        m11_wait_until(&mut h, "git status refresh", |app| {
            app.git.status_task.is_none() && !app.git.rows.is_empty()
        });
        let git_panel = h.app().git_panel;
        h.ui().activate_panel(git_panel);
        ux_tour_settle(&mut h);
        let git_rows = h.app().git.rows.len();
        tour.shot(
            &mut h,
            "git-changes",
            &format!(
                "Git panel with {git_rows} changed working-tree rows grouped by table, stage controls, commit message box and branch picker"
            ),
            "activated the Git bottom dock in a project folder that is a Git repository with uncommitted changes",
        );

        let item_path = h
            .app()
            .git
            .rows
            .iter()
            .find(|row| row.path.starts_with("items/"))
            .map(|row| row.path.clone());
        if let Some(path) = item_path.clone() {
            let key_text = path
                .strip_prefix("items/")
                .and_then(|path| path.strip_suffix(".toml"))
                .unwrap_or("");
            if let Ok(item_key) = Key::new(key_text) {
                h.send(Msg::Tree(TreeMsg::ContextAction {
                    action: TreeAction::History,
                    node_key: format!("record:items:{}", item_key.as_str()),
                }));
                ux_tour_settle(&mut h);
                if let Some(doc) = h
                    .app()
                    .documents
                    .iter()
                    .find(|document| matches!(&document.key, DocKey::GitHistory { .. }))
                    .map(|document| document.key.clone())
                {
                    if let Some(history) = h
                        .app()
                        .documents
                        .iter()
                        .find(|document| document.key == doc)
                        .and_then(|document| document.git.as_ref())
                        .and_then(|git| match git {
                            crate::git_diff_doc::GitDoc::History(history) => Some(history),
                            _ => None,
                        })
                    {
                        let commits = history.commits.len();
                        tour.shot(
                            &mut h,
                            "git-history",
                            &format!(
                                "Git history document for {path} listing {commits} commits with short id, summary, author and date"
                            ),
                            "right-clicked the changed item in the Project tree and chose History",
                        );
                    } else {
                        tour.skip("Git history", "history document had no commit list");
                    }
                } else {
                    tour.skip("Git history", "History action did not open a document");
                }
            } else {
                tour.skip("Git history", "changed item path did not yield a valid key");
            }
        } else {
            tour.skip("Git history", "no changed item row in the Git panel");
        }

        if let Some(path) = item_path {
            let diff_doc = DocKey::GitDiff {
                path: path.clone(),
                from: Some("HEAD".to_owned()),
                to: None,
            };
            h.send(Msg::Document(DocumentMsg::Open(diff_doc.clone())));
            ux_tour_settle(&mut h);
            if h.app()
                .documents
                .iter()
                .any(|document| document.key == diff_doc && document.git.is_some())
            {
                tour.shot(
                    &mut h,
                    "git-record-diff",
                    &format!(
                        "Semantic record diff for {path} comparing HEAD with the working tree, with field-level before/after values"
                    ),
                    "opened the working-tree diff doc for the changed item record",
                );
            } else {
                tour.skip("Git record diff", "diff document did not open");
            }
        } else {
            tour.skip("Git record diff", "no changed item path in Git rows");
        }

        h.send(Msg::Menu(MenuMsg::GitNewBranch));
        ux_tour_settle(&mut h);
        if let Some(dialog) = h.app().git.dialog.as_ref() {
            let form = dialog.form;
            tour.shot(
                &mut h,
                "git-new-branch-dialog",
                "Git New Branch dialog with branch-name edit, live validation and OK/Cancel",
                "Git > New Branch… in the repository",
            );
            h.ui().close(form);
            h.send(Msg::Git(crate::msg::GitMsg::BranchDialogResult {
                kind: crate::msg::GitBranchDialogKind::New,
                result: ModalResult::Cancel,
            }));
            ux_tour_settle(&mut h);
        } else {
            tour.skip(
                "Git New Branch dialog",
                "Git > New Branch… did not open a dialog",
            );
        }

        h.send(Msg::Menu(MenuMsg::GitSwitchBranch));
        ux_tour_settle(&mut h);
        if let Some(dialog) = h.app().git.dialog.as_ref() {
            let form = dialog.form;
            tour.shot(
                &mut h,
                "git-switch-branch-dialog",
                "Git Switch Branch dialog listing local branches with OK/Cancel",
                "Git > Switch Branch… in the repository",
            );
            h.ui().close(form);
            h.send(Msg::Git(crate::msg::GitMsg::BranchDialogResult {
                kind: crate::msg::GitBranchDialogKind::Switch,
                result: ModalResult::Cancel,
            }));
            ux_tour_settle(&mut h);
        } else {
            tour.skip(
                "Git Switch Branch dialog",
                "Git > Switch Branch… did not open a dialog",
            );
        }

        // ---- Build dialog, Targets dialog, Export dialog and Loss report ----
        h.send(Msg::Menu(MenuMsg::BuildProject));
        ux_tour_settle(&mut h);
        if h.app().build_dialog.is_some() {
            tour.shot(
                &mut h,
                "build-dialog",
                "Build Project dialog listing the four default export targets with output folders, summary and Build/Build All/Cancel",
                "Build > Build Project…",
            );
            h.send(Msg::Work(WorkMsg::BuildResult(ModalResult::Cancel)));
            ux_tour_settle(&mut h);
        } else {
            tour.skip(
                "Build dialog",
                "Build > Build Project did not open a dialog",
            );
        }

        h.send(Msg::Menu(MenuMsg::ManageTargets));
        ux_tour_settle(&mut h);
        if h.app().targets_dialog.is_some() {
            tour.shot(
                &mut h,
                "targets-dialog",
                "Manage Targets dialog with target list, output folder, ID policy, server schema, migration engines and Restore Defaults",
                "Build > Manage Targets…",
            );
            h.press_key(InputKey::Escape, Modifiers::NONE);
            ux_tour_settle(&mut h);
            if h.app().targets_dialog.is_some() {
                h.send(Msg::Work(WorkMsg::TargetsResult(ModalResult::Cancel)));
                ux_tour_settle(&mut h);
            }
        } else {
            tour.skip(
                "Targets dialog",
                "Build > Manage Targets did not open a dialog",
            );
        }

        h.send(Msg::Menu(MenuMsg::ExportProject(2)));
        ux_tour_settle(&mut h);
        let export_out = temp.path.join(format!("export-{size_label}"));
        if let Some(dialog) = h.app().export_dialog.as_ref() {
            let (output_edit, ok) = (dialog.output_edit, dialog.ok);
            let output_text = export_out.to_string_lossy().into_owned();
            h.ui()[output_edit].set_text(&output_text);
            h.send(Msg::Work(WorkMsg::ExportOutput(output_text)));
            h.ui()[output_edit].select(0, 0);
            ux_tour_settle(&mut h);
            tour.shot(
                &mut h,
                "export-dialog",
                "Export dialog for EOSERV / etheos with output folder, ID policy, progress and Export/Cancel",
                "Project > Export > EOSERV / etheos…",
            );
            h.click_widget(ok);
            let deadline = Instant::now() + Duration::from_secs(120);
            loop {
                if let Some(yes) = m11_dialog_button(&mut h, "Build Anyway") {
                    h.click_widget(yes);
                    ux_tour_settle(&mut h);
                    break;
                }
                if h.app().export_dialog.is_none() {
                    break;
                }
                assert!(Instant::now() < deadline, "export did not prompt or finish");
                let _ = h.wait_for_message(Duration::from_millis(50));
            }
            m11_wait_until(&mut h, "export to finish", |app| {
                app.export_dialog.is_none()
                    && app.build_state.active_token.is_none()
                    && app
                        .documents
                        .iter()
                        .any(|document| document.key == DocKey::LossReport)
            });
            ux_tour_settle(&mut h);
            let loss_list = h
                .app()
                .documents
                .iter()
                .find(|document| document.key == DocKey::LossReport)
                .and_then(|document| document.loss.as_ref())
                .map(|loss| loss.list);
            if let Some(list) = loss_list {
                h.ui()[list].select(Some(0));
                h.send(Msg::Work(WorkMsg::LossSelect(0)));
                ux_tour_settle(&mut h);
            }
            tour.shot(
                &mut h,
                "loss-report",
                "Loss report document tab after the EOSERV / etheos export, showing the loss table and selected detail",
                "completed Project > Export > EOSERV / etheos… and allowed building despite validation warnings",
            );
        } else {
            tour.skip("Export dialog", "Project > Export did not open a dialog");
        }

        // ---- Tree action dialogs: Delete, Rename, New Map, New Quest, New Help ----
        ux_tour_close_all(&mut h);
        let delete_target = h
            .app()
            .open
            .as_ref()
            .and_then(|open| m11_item_with_refs(&open.project, &open.refs));
        if let Some(key) = delete_target {
            h.send(Msg::Tree(TreeMsg::ContextAction {
                action: TreeAction::Delete,
                node_key: format!("record:items:{}", key.as_str()),
            }));
            ux_tour_settle(&mut h);
            if h.app().delete_dialog.is_some() {
                tour.shot(
                    &mut h,
                    "delete-dialog",
                    &format!(
                        "Delete confirmation for referenced item `{}` listing every reference with icons/names and Delete/Cancel",
                        key.as_str()
                    ),
                    "Project tree context menu > Delete on a referenced item",
                );
                h.press_key(InputKey::Escape, Modifiers::NONE);
                ux_tour_settle(&mut h);
                if h.app().delete_dialog.is_some() {
                    h.send(Msg::Tree(TreeMsg::DeleteResult(ModalResult::Cancel)));
                    ux_tour_settle(&mut h);
                }
            } else {
                tour.skip(
                    "Delete dialog",
                    "Delete action did not open the confirmation dialog",
                );
            }
            h.send(Msg::Tree(TreeMsg::ContextAction {
                action: TreeAction::RenameKey,
                node_key: format!("record:items:{}", key.as_str()),
            }));
            ux_tour_settle(&mut h);
            if h.app().rename_key_dialog.is_some() {
                tour.shot(
                    &mut h,
                    "rename-key-dialog",
                    &format!(
                        "Rename key dialog for item `{}` with new key, live validation and reference count",
                        key.as_str()
                    ),
                    "Project tree context menu > Rename Key on the item",
                );
                h.press_key(InputKey::Escape, Modifiers::NONE);
                ux_tour_settle(&mut h);
                if h.app().rename_key_dialog.is_some() {
                    h.send(Msg::Tree(TreeMsg::RenameKeyResult(ModalResult::Cancel)));
                    ux_tour_settle(&mut h);
                }
            } else {
                tour.skip(
                    "Rename key dialog",
                    "Rename Key action did not open the dialog",
                );
            }
        } else {
            tour.skip("Delete dialog", "no referenced item found in the project");
            tour.skip(
                "Rename key dialog",
                "no referenced item found in the project",
            );
        }

        for (node, screen, what) in [
            (
                "table:maps",
                "new-map-dialog",
                "New Map dialog with width and height fields in tiles, validation and OK/Cancel",
            ),
            (
                "table:quests",
                "new-quest-dialog",
                "New Quest dialog choosing the quest source dialect (original .oqf or EO+ .eqf)",
            ),
            (
                "table:help",
                "new-help-dialog",
                "New Help Page dialog with page name, live validation and OK/Cancel",
            ),
        ] {
            h.send(Msg::Tree(TreeMsg::ContextAction {
                action: TreeAction::New,
                node_key: node.to_owned(),
            }));
            ux_tour_settle(&mut h);
            let opened = match node {
                "table:maps" => h.app().new_map_dialog.is_some(),
                "table:quests" => h.app().new_quest_dialog.is_some(),
                _ => h.app().new_help_dialog.is_some(),
            };
            if opened {
                tour.shot(
                    &mut h,
                    screen,
                    what,
                    &format!(
                        "Project tree context menu > New on {node} (also palette Add command)"
                    ),
                );
                h.press_key(InputKey::Escape, Modifiers::NONE);
                ux_tour_settle(&mut h);
            } else {
                tour.skip(screen, "New action did not open its dialog");
            }
        }

        // ---- Unsaved document, Close Project and Exit prompts ----
        let unsaved_doc = DocKey::Record {
            table: "items".to_owned(),
            key: item_key.clone(),
        };
        h.send(Msg::Document(DocumentMsg::Open(unsaved_doc.clone())));
        ux_tour_settle(&mut h);
        h.send(Msg::Editor(EditorMsg::Str {
            doc: unsaved_doc.clone(),
            path: FieldPath::new("name"),
            value: "Unsaved Item".to_owned(),
            coalesce: false,
        }));
        ux_tour_settle(&mut h);
        h.press_key(InputKey::F(4), command_modifiers());
        ux_tour_settle(&mut h);
        if m11_dialog_button(&mut h, "Save").is_some() {
            tour.shot(
                &mut h,
                "unsaved-document-prompt",
                "Save changes prompt for a dirty item document offering Save, Don't Save and Cancel",
                "edited an item name and pressed Ctrl+F4 / File > Close Document",
            );
            h.press_key(InputKey::Escape, Modifiers::NONE);
            ux_tour_settle(&mut h);
        } else {
            tour.skip(
                "Unsaved document prompt",
                "closing the dirty document showed no prompt",
            );
        }
        h.send(Msg::Menu(MenuMsg::CloseProject));
        ux_tour_settle(&mut h);
        if m11_dialog_button(&mut h, "Don't Save").is_some() {
            tour.shot(
                &mut h,
                "unsaved-close-project-prompt",
                "Close Project prompt listing the unsaved document and offering Save, Don't Save and Cancel",
                "File > Close Project while the edited item document is dirty",
            );
            h.press_key(InputKey::Escape, Modifiers::NONE);
            ux_tour_settle(&mut h);
        } else {
            tour.skip(
                "Unsaved Close Project prompt",
                "Close Project showed no unsaved-changes prompt",
            );
        }
        h.send(Msg::Menu(MenuMsg::Exit));
        ux_tour_settle(&mut h);
        if m11_dialog_button(&mut h, "Don't Save").is_some() {
            tour.shot(
                &mut h,
                "unsaved-exit-prompt",
                "Exit EO Studio prompt listing the unsaved document and offering Save, Don't Save and Cancel",
                "File > Exit while the edited item document is dirty",
            );
            h.press_key(InputKey::Escape, Modifiers::NONE);
            ux_tour_settle(&mut h);
        } else {
            tour.skip(
                "Unsaved Exit prompt",
                "Exit showed no unsaved-changes prompt",
            );
        }

        drop(h);
        drop(hooks);
    }

    tour.write_index();
    eprintln!(
        "ux_audit_tour: {} screenshots, {} skipped -> {}",
        tour.entries.len(),
        tour.skipped.len(),
        tour.dir.join("index.md").display()
    );
    for (item, reason) in &tour.skipped {
        eprintln!("  skipped {item}: {reason}");
    }
}
