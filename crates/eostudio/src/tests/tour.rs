use super::harness::*;

use crate::dialogs::messages::WorkMsg;
use crate::map_edit::{MapEditMsg, layers::LayerId, tools::Tool};
use crate::msg::{QuestMsg, SchemaMsg};
use bevel::{ComboBox, Edit, ModalResult};
use eostudio_core::index::{RefSite, Source};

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
                "File > New Project dialog: Folder, Name, Preset, Git LFS option, git init option and Create / Cancel.",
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
            "Import dialogs (Vanilla Server... / Vanilla Client...)",
            "Project > Import opens the Import Project Data dialog (format, schema, source and target folder) once a project is open; the tour continues with its own imported test project",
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
            "Build menu: named build targets, Build Project and Build All",
        ),
        (
            "git",
            'g',
            "Git menu: Commit, Pull/Push/Fetch, branches, History and Initialize Repository",
        ),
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
        h.press_key(InputKey::F(4), Modifiers::CTRL);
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
        M47_V1_TOUR_DIR
    );
}

// ---------------------------------------------------------------------------
// M11 D: final screenshot tour 1280x800
// ---------------------------------------------------------------------------

const M11_FINAL_DIR: &str = "/tmp/claude-1000/s/063824200243/scratchpad/final";

struct M11FinalTour {
    dir: PathBuf,
    entries: Vec<(String, String)>,
    skipped: Vec<(String, String)>,
    next: u32,
    written: bool,
}

impl M11FinalTour {
    fn new() -> Self {
        let dir = PathBuf::from(M11_FINAL_DIR);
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

fn m11_set_combo(h: &mut Harness<App>, handle: Handle<ComboBox<Msg>>, row: usize) {
    h.ui()[handle].select(Some(row));
}

fn m11_git(dir: &Path, args: &[&str]) -> String {
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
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

fn m11_add_build_target(
    h: &mut Harness<App>,
    name: &str,
    format_index: usize,
    version_index: usize,
    output: &str,
    id_policy_index: usize,
    server_schema_index: usize,
) -> bool {
    h.send(Msg::Menu(MenuMsg::ManageTargets));
    let _ = h.render();
    if h.app().targets_dialog.is_none() {
        return false;
    }
    let Some(new_button) = m11_dialog_button(h, "New") else {
        return false;
    };
    h.click_widget(new_button);
    let _ = h.render();
    let (
        name_edit,
        format_combo,
        version_combo,
        output_edit,
        id_policy_combo,
        server_schema_combo,
        add,
        ok,
    ) = {
        let Some(dialog) = h.app().targets_dialog.as_ref() else {
            return false;
        };
        (
            dialog.name_edit,
            dialog.format_combo,
            dialog.version_combo,
            dialog.output_edit,
            dialog.id_policy_combo,
            dialog.server_schema_combo,
            dialog.add_button,
            dialog.ok,
        )
    };
    m11_set_edit(h, name_edit, name);
    h.send(Msg::Work(WorkMsg::TargetsName(name.to_owned())));
    m11_set_combo(h, format_combo, format_index);
    h.send(Msg::Work(WorkMsg::TargetsFormat(format_index)));
    m11_set_combo(h, version_combo, version_index);
    h.send(Msg::Work(WorkMsg::TargetsVersion(version_index)));
    m11_set_edit(h, output_edit, output);
    h.send(Msg::Work(WorkMsg::TargetsOutput(output.to_owned())));
    m11_set_combo(h, id_policy_combo, id_policy_index);
    h.send(Msg::Work(WorkMsg::TargetsIdPolicy(id_policy_index)));
    m11_set_combo(h, server_schema_combo, server_schema_index);
    h.send(Msg::Work(WorkMsg::TargetsServerSchema(server_schema_index)));
    let _ = h.render();
    let add_handle = h
        .app()
        .targets_dialog
        .as_ref()
        .map(|dialog| dialog.add_button);
    let add_enabled = add_handle.is_some_and(|handle| h.ui()[handle].is_enabled());
    if !add_enabled {
        return false;
    }
    h.click_widget(add);
    let _ = h.render();
    h.click_widget(ok);
    let _ = h.render();
    h.app().targets_dialog.is_none()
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
#[ignore = "M11 final screenshot tour (writes PNGs to the scratchpad; run with --ignored)"]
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
                "File > New Project dialog with Folder and Name filled in, schema Preset, Git LFS and git init options, validation and Create/Cancel.",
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

        h.send(Msg::Menu(MenuMsg::ImportProject(0)));
        let _ = h.render();
        let _ = h.render();
        if let Some((source_edit, target_edit, preset_combo)) = h
            .app()
            .import_dialog
            .as_ref()
            .map(|dialog| (dialog.source_edit, dialog.target_edit, dialog.preset_combo))
        {
            let source = server.to_string_lossy().into_owned();
            let target = temp
                .path
                .join("import_target")
                .to_string_lossy()
                .into_owned();
            m11_set_edit(&mut h, source_edit, &source);
            h.send(Msg::Work(WorkMsg::ImportSource(source)));
            m11_set_edit(&mut h, target_edit, &target);
            h.send(Msg::Work(WorkMsg::ImportTarget(target)));
            m11_set_combo(&mut h, preset_combo, 2);
            h.send(Msg::Work(WorkMsg::ImportPreset(2)));
            let _ = h.render();
            tour.shot(
                &mut h,
                "import-dialog",
                "Project > Import > Vanilla Server dialog with Source, Target, schema preset/detect, progress and status text.",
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
    let _ = import_test_project_with_client(&server, &client_dir, &project_dir);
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
        if !m47_v1_select_tab(&mut h, &doc, "General") {
            m47_v1_scroll_top(&mut h, &doc);
        }
        m47_v1_scroll_top(&mut h, &doc);
        w2_settle_thumbs(&mut h);
        let _ = h.render();
        tour.shot(
            &mut h,
            "shop-editor",
            &format!(
                "Shop editor for {} (`{}`) on the General page with trades/crafts panels.",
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
            "Formulas document with the formula list, expression editor, sample variables, live result and Open Combat Simulator button.",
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
                h.press_key(InputKey::Char('c'), Modifiers::CTRL);
                h.press_key(InputKey::Char('v'), Modifiers::CTRL);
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
                "centre tile was not visible in the map viewport",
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
    h.press_key(InputKey::Char('f'), Modifiers::CTRL);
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
    // Build dialog (add a target so the dialog lists one) and EOSERV export
    // ------------------------------------------------------------------
    let version_index = if h
        .app()
        .open
        .as_ref()
        .is_some_and(|open| open.project.manifest.target_game_version == "0.0.28")
    {
        1
    } else {
        0
    };
    if m11_add_build_target(
        &mut h,
        "eoserv_release",
        1,
        version_index,
        "build/eoserv",
        0,
        2,
    ) {
        h.send(Msg::Menu(MenuMsg::BuildProject));
        let _ = h.render();
        if h.app().build_dialog.is_some() {
            tour.shot(
                &mut h,
                "build-dialog",
                "Build Project dialog listing the named eoserv_release target (format, output, id policy, summary) with Build, Build All and Cancel.",
            );
            h.send(Msg::Work(WorkMsg::BuildResult(ModalResult::Cancel)));
            let _ = h.render();
        } else {
            tour.skip("Build dialog", "Build Project dialog did not open");
        }
    } else {
        tour.skip(
            "Build dialog",
            "could not add a build target through the Manage Targets dialog",
        );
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
            "Tools > Options (Settings) dialog with default folders, recent projects and Reset layout.",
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
        M11_FINAL_DIR
    );
    for (item, reason) in &tour.skipped {
        eprintln!("  skipped {item}: {reason}");
    }
}

// ---------------------------------------------------------------------------
// UX audit: fresh-eyes screenshot tour at 1024x768 and 1920x1080
// ---------------------------------------------------------------------------

const UX_AUDIT_DIR: &str = "/tmp/claude-1000/s/063824200243/scratchpad";

struct UxAudit {
    size: String,
    step: usize,
    shots: Vec<(String, String)>,
    skipped: Vec<(String, String)>,
    focus_log: String,
    log_written: bool,
}

impl UxAudit {
    fn new(size: &str) -> Self {
        let prefix = format!("ux-audit-{size}-");
        if let Ok(entries) = fs::read_dir(UX_AUDIT_DIR) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.starts_with(&prefix) && name.ends_with(".png") {
                    let _ = fs::remove_file(entry.path());
                }
            }
        }
        Self {
            size: size.to_owned(),
            step: 0,
            shots: Vec::new(),
            skipped: Vec::new(),
            focus_log: String::new(),
            log_written: false,
        }
    }

    fn shot(&mut self, h: &mut Harness<App>, step: &str, description: &str) -> String {
        self.step += 1;
        let name = format!("ux-audit-{}-{:02}-{step}.png", self.size, self.step);
        save_app_screenshot(h, &name);
        self.shots.push((name.clone(), description.to_owned()));
        name
    }

    fn skip(&mut self, item: &str, reason: &str) {
        self.skipped.push((item.to_owned(), reason.to_owned()));
    }

    fn log_focus(&mut self, label: &str, lines: &str) {
        self.focus_log
            .push_str(&format!("\n== {label} ==\n{lines}"));
    }

    fn write_log(&mut self) {
        let mut text = format!("# UX audit tour — {}\n\n", self.size);
        text.push_str("## Screenshots\n\n");
        for (index, (name, description)) in self.shots.iter().enumerate() {
            text.push_str(&format!("{}. `{name}` — {description}\n", index + 1));
        }
        if !self.skipped.is_empty() {
            text.push_str("\n## Skipped\n\n");
            for (item, reason) in &self.skipped {
                text.push_str(&format!("- **{item}** — {reason}\n"));
            }
        }
        text.push_str("\n## Keyboard focus trace\n");
        text.push_str(&self.focus_log);
        let _ = fs::create_dir_all(UX_AUDIT_DIR);
        let _ = fs::write(
            Path::new(UX_AUDIT_DIR).join(format!("ux-audit-focus-{}.log", self.size)),
            text,
        );
        self.log_written = true;
    }
}

impl Drop for UxAudit {
    fn drop(&mut self) {
        if !self.log_written && !self.shots.is_empty() {
            self.write_log();
        }
    }
}

fn ux_focus_info(h: &mut Harness<App>) -> String {
    let Some(id) = h.ui().focused() else {
        return "(no focus)".to_owned();
    };
    macro_rules! probe {
        ($ty:ty, $label:expr) => {{
            for handle in h.widgets::<$ty>() {
                if handle.id() == id {
                    let (name, value) = h
                        .accessible(handle)
                        .map(|a| (a.name, a.value.unwrap_or_default()))
                        .unwrap_or_default();
                    let rect = h
                        .widget_rect(handle)
                        .map(|r| format!("({},{}) {}x{}", r.x, r.y, r.width, r.height))
                        .unwrap_or_else(|| "hidden".to_owned());
                    let mut extra = String::new();
                    if !value.is_empty() {
                        let value: String = value.chars().take(36).collect();
                        extra = format!(" value={value:?}");
                    }
                    return format!("{} {name:?}{extra} @{rect}", $label);
                }
            }
        }};
    }
    probe!(bevel::Edit<Msg>, "Edit");
    probe!(bevel::Button<Msg>, "Button");
    probe!(bevel::CheckBox<Msg>, "CheckBox");
    probe!(bevel::RadioButton<Msg>, "RadioButton");
    probe!(bevel::ComboBox<Msg>, "ComboBox");
    probe!(bevel::SpinEdit<Msg>, "SpinEdit");
    probe!(bevel::ListView<Msg>, "ListView");
    probe!(bevel::ListBox<Msg>, "ListBox");
    probe!(bevel::TreeView<Msg>, "TreeView");
    probe!(bevel::Grid<Msg>, "Grid");
    probe!(bevel::Memo<Msg>, "Memo");
    probe!(bevel::TabControl<Msg>, "TabControl");
    probe!(bevel::PageControl<Msg>, "PageControl");
    probe!(bevel::LinkLabel<Msg>, "LinkLabel");
    probe!(bevel::ScrollBox, "ScrollBox");
    probe!(bevel::Canvas<Msg>, "Canvas");
    probe!(bevel::PropertyGrid<Msg>, "PropertyGrid");
    format!("unmapped widget {id:?}")
}

/// Presses Tab through the active form, recording the focused widget's accessible
/// name, value and desktop rectangle so focus order can be compared with the visual
/// order. Stops when focus cycles back to its starting point or reaches `max_tabs`.
fn ux_audit_focus(
    audit: &mut UxAudit,
    h: &mut Harness<App>,
    label: &str,
    max_tabs: usize,
    shot_after_first: Option<(&str, &str)>,
) {
    let start = h.ui().focused();
    let mut lines = format!("start: {}\n", ux_focus_info(h));
    let mut first = None;
    let mut previous = start;
    let mut no_focus = 0;
    for tab in 1..=max_tabs {
        h.press_key(InputKey::Tab, Modifiers::NONE);
        let _ = h.render();
        let id = h.ui().focused();
        if tab == 1 {
            first = id;
            if let Some((step, description)) = shot_after_first {
                audit.shot(h, step, description);
            }
        }
        lines.push_str(&format!("tab {tab:02}: {}\n", ux_focus_info(h)));
        let same_widget = previous == id;
        previous = id;
        if id.is_none() {
            no_focus += 1;
            if no_focus >= 3 {
                break;
            }
        } else {
            no_focus = 0;
            if tab > 1 && (id == first || id == start) && !same_widget {
                break;
            }
        }
    }
    audit.log_focus(label, &lines);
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

fn ux_open_log_dialog(h: &mut Harness<App>) {
    let _ = h.render();
    let _ = h.render();
}

fn ux_close_all(h: &mut Harness<App>) {
    h.send(Msg::Document(DocumentMsg::CloseAll));
    let _ = h.render();
    let _ = h.render();
}

#[test]
#[ignore = "UX audit fresh-eyes screenshot tour (writes PNGs to the scratchpad; run with --ignored)"]
fn ux_audit_tour() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping ux_audit_tour: server test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping ux_audit_tour: client test data is missing");
        return;
    };
    let temp = TempDir::new("ux-audit-tour");
    let project_dir = temp.path.join("project");
    let _initial = import_test_project_with_client(&server, &client_dir, &project_dir);
    m11_git(&project_dir, &["init", "-q"]);
    m11_git(&project_dir, &["add", "."]);
    m11_git(&project_dir, &["commit", "-q", "-m", "base project"]);
    m11_mutate_project_for_git(&project_dir);
    let project =
        Project::load(&NativeFs, &project_dir.to_string_lossy()).expect("load imported project");
    let big_map_key = ux_pick_big_and_small_maps(&project).0;
    let small_map_key = ux_pick_big_and_small_maps(&project).1;

    for (size_label, width, height) in [
        ("1024x768", 1024u32, 768u32),
        ("1920x1080", 1920u32, 1080u32),
    ] {
        let mut audit = UxAudit::new(size_label);
        let config = temp.path.join(format!("config-{size_label}"));
        fs::create_dir_all(&config).expect("create test config directory");
        let hooks = TestHooks::set(Some(config), None);
        let mut h = Harness::<App>::new(width, height).expect("a GPU adapter");
        let form = h.app().form;
        h.ui().set_form_size(form, width as i32, height as i32);
        let _ = h.render();
        let _ = h.render();

        // 1. Start page.
        audit.shot(
            &mut h,
            "start-page",
            "Welcome start page with no project open (fresh settings, no recents).",
        );
        ux_audit_focus(&mut audit, &mut h, "start page", 12, None);

        // 2. Open project dialog, then open the real imported project.
        h.send(Msg::Menu(MenuMsg::OpenProject));
        ux_open_log_dialog(&mut h);
        if h.app().open_dialog {
            audit.shot(
                &mut h,
                "open-project-dialog",
                "File > Open Project modal dialog with folder edit, Browse, recent list and OK/Cancel.",
            );
            ux_audit_focus(&mut audit, &mut h, "Open Project dialog", 10, None);
            if let Some(edit) = h.app().open_dialog_edit {
                let path = project_dir.to_string_lossy().into_owned();
                m11_set_edit(&mut h, edit, &path);
                h.send(Msg::Project(crate::msg::ProjectMsg::OpenDialogPath(path)));
                let _ = h.render();
            }
            let ok = m11_dialog_button(&mut h, "OK");
            if let Some(ok) = ok {
                h.click_widget(ok);
            } else {
                h.send(Msg::Project(crate::msg::ProjectMsg::OpenDialogResult(
                    ModalResult::Ok,
                )));
            }
            let _ = h.render();
        } else {
            audit.skip("Open Project dialog", "dialog did not open");
        }
        m11_wait_until(&mut h, "project load", |app| app.open.is_some());
        let main_form = h.app().form;
        h.ui().set_form_size(main_form, width as i32, height as i32);
        let _ = h.render();
        let _ = h.render();
        audit.shot(
            &mut h,
            "project-loaded",
            "Project loaded with no document open: project tree, calm Start placeholder, Problems/Output/Git bottom tabs.",
        );
        let project = h.app().open.as_ref().expect("project open").project.clone();

        // 3. Expand the project tree.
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
        let _ = h.render();
        let _ = h.render();
        audit.shot(
            &mut h,
            "tree-expanded",
            "Project tree with its record, map, quest, graphics, client string and help sections expanded.",
        );

        // 4. One of each record editor kind.
        let item_key = m46_item_for_screenshot(&project);
        let item_doc = m47_v1_open_record(&mut h, "items", &item_key);
        if !m47_v1_select_tab(&mut h, &item_doc, "General") {
            m47_v1_scroll_top(&mut h, &item_doc);
        }
        m47_v1_scroll_top(&mut h, &item_doc);
        w2_settle_thumbs(&mut h);
        let _ = h.render();
        let _ = h.render();
        audit.shot(
            &mut h,
            "item-editor",
            &format!(
                "Item editor ({}).",
                f7_record_name(&project, "items", &item_key)
            ),
        );
        ux_audit_focus(
            &mut audit,
            &mut h,
            "item editor",
            28,
            Some((
                "item-editor-focus",
                "Item editor after one Tab: focus rectangle visible on the first control.",
            )),
        );
        ux_close_all(&mut h);

        let npc_key = m47_v1_find_npc_by_type(&project, "Shop")
            .or_else(|| m47_v1_find_npc_by_type(&project, "Quest"))
            .or_else(|| m47_v1_find_npc_by_type(&project, "Aggressive"))
            .or_else(|| m47_v1_sorted_keys(&project, "npcs").into_iter().next());
        if let Some(npc_key) = npc_key {
            let doc = m47_v1_open_record(&mut h, "npcs", &npc_key);
            if !m47_v1_select_tab(&mut h, &doc, "General") {
                m47_v1_scroll_top(&mut h, &doc);
            }
            m47_v1_scroll_top(&mut h, &doc);
            w2_settle_thumbs(&mut h);
            let _ = h.render();
            let _ = h.render();
            audit.shot(
                &mut h,
                "npc-editor",
                &format!(
                    "NPC editor ({}).",
                    f7_record_name(&project, "npcs", &npc_key)
                ),
            );
            ux_audit_focus(&mut audit, &mut h, "NPC editor", 32, None);
            ux_close_all(&mut h);
        } else {
            audit.skip("NPC editor", "no NPCs in the test project");
        }

        let spell_key = m46_find_heal_spell(&project)
            .or_else(|| m47_v1_find_by_enum(&project, "spells", "type", "Heal"))
            .or_else(|| m47_v1_sorted_keys(&project, "spells").into_iter().next());
        if let Some(spell_key) = spell_key {
            let doc = m47_v1_open_record(&mut h, "spells", &spell_key);
            if !m47_v1_select_tab(&mut h, &doc, "General") {
                m47_v1_scroll_top(&mut h, &doc);
            }
            m47_v1_scroll_top(&mut h, &doc);
            w2_settle_thumbs(&mut h);
            let _ = h.render();
            let _ = h.render();
            audit.shot(
                &mut h,
                "spell-editor",
                &format!(
                    "Spell editor ({}).",
                    f7_record_name(&project, "spells", &spell_key)
                ),
            );
            ux_audit_focus(&mut audit, &mut h, "spell editor", 24, None);
            ux_close_all(&mut h);
        } else {
            audit.skip("Spell editor", "no spells in the test project");
        }

        if let Some(class_key) = m47_v1_sorted_keys(&project, "classes").into_iter().next() {
            let doc = m47_v1_open_record(&mut h, "classes", &class_key);
            m47_v1_scroll_top(&mut h, &doc);
            w2_settle_thumbs(&mut h);
            let _ = h.render();
            let _ = h.render();
            audit.shot(
                &mut h,
                "class-editor",
                &format!(
                    "Class editor ({}).",
                    f7_record_name(&project, "classes", &class_key)
                ),
            );
            ux_audit_focus(&mut audit, &mut h, "class editor", 24, None);
            ux_close_all(&mut h);
        } else {
            audit.skip("Class editor", "no classes in the test project");
        }

        if let Some((shop_key, craft_row)) =
            u1_find_shop_with_trades_and_crafts(&project).or_else(|| {
                m47_v1_sorted_keys(&project, "shops")
                    .into_iter()
                    .next()
                    .map(|key| (key, 0))
            })
        {
            let doc = m47_v1_open_record(&mut h, "shops", &shop_key);
            if !m47_v1_select_tab(&mut h, &doc, "General") {
                m47_v1_scroll_top(&mut h, &doc);
            }
            m47_v1_scroll_top(&mut h, &doc);
            w2_settle_thumbs(&mut h);
            let _ = h.render();
            let _ = h.render();
            audit.shot(
                &mut h,
                "shop-editor",
                &format!(
                    "Shop editor ({}); craft row {craft_row} exists.",
                    f7_record_name(&project, "shops", &shop_key)
                ),
            );
            ux_audit_focus(&mut audit, &mut h, "shop editor", 24, None);
            ux_close_all(&mut h);
        } else {
            audit.skip("Shop editor", "no shops in the test project");
        }

        if let Some(inn_key) = u1_find_inn_with_map(&project)
            .or_else(|| m47_v1_sorted_keys(&project, "inns").into_iter().next())
        {
            let doc = m47_v1_open_record(&mut h, "inns", &inn_key);
            m47_v1_scroll_top(&mut h, &doc);
            w2_settle_thumbs(&mut h);
            let _ = h.render();
            let _ = h.render();
            audit.shot(
                &mut h,
                "inn-editor",
                &format!(
                    "Inn editor ({}).",
                    f7_record_name(&project, "inns", &inn_key)
                ),
            );
            ux_audit_focus(&mut audit, &mut h, "inn editor", 24, None);
            ux_close_all(&mut h);
        } else {
            audit.skip("Inn editor", "no inns in the test project");
        }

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
            audit.shot(
                &mut h,
                "skill-master-editor",
                &format!(
                    "Skill master editor ({}), skill row {row} selected.",
                    f7_record_name(&project, "skill_masters", &key)
                ),
            );
            ux_audit_focus(&mut audit, &mut h, "skill master editor", 24, None);
            ux_close_all(&mut h);
        } else {
            audit.skip("Skill master editor", "no skill masters");
        }

        // Formulas.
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
            audit.shot(
                &mut h,
                "formulas-editor",
                "Formulas document with list, expression editor, sample variables and live result.",
            );
            ux_audit_focus(&mut audit, &mut h, "formulas editor", 20, None);
        } else {
            audit.skip("Formulas editor", "formulas document did not open");
        }
        ux_close_all(&mut h);

        // Schema editor.
        let schema_doc = DocKey::Schema("items".to_owned());
        h.send(Msg::Document(DocumentMsg::Open(schema_doc.clone())));
        let _ = h.render();
        let _ = h.render();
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
                        .position(|row| row.path.0.last().is_some_and(|name| name == "spec2"))
                        .or(Some(0))
                })
            {
                h.send(Msg::Schema(SchemaMsg::SelectField {
                    doc: schema_doc.clone(),
                    row,
                }));
                let _ = h.render();
            }
            audit.shot(
                &mut h,
                "schema-editor",
                "Schema editor for schema/items.toml on the Fields tab with field list and property editor.",
            );
            ux_audit_focus(&mut audit, &mut h, "schema editor", 28, None);
        } else {
            audit.skip("Schema editor", "items schema document did not open");
        }
        ux_close_all(&mut h);

        // Graphics library.
        let gfx_file = if project.graphics.files.contains_key("gfx021") {
            Some("gfx021".to_owned())
        } else {
            project.graphics.files.keys().next().cloned()
        };
        if let Some(file) = gfx_file {
            let doc = m47_v1_open_gfx(&mut h, &file);
            let visible = h
                .app()
                .documents
                .iter()
                .find(|document| document.key == doc)
                .and_then(|document| document.gfx.as_ref())
                .map(|gfx| gfx.visible.len())
                .unwrap_or(0);
            if visible > 4 {
                h.send(Msg::Gfx(GfxMsg::DocSelect {
                    doc: doc.clone(),
                    row: 4,
                }));
                w2_settle_thumbs(&mut h);
                let _ = h.render();
            }
            audit.shot(
                &mut h,
                "graphics-library",
                &format!(
                    "Graphics library browser ({}) with grid, selected entry, preview and Used-by.",
                    project.gfx_display_name(&file)
                ),
            );
            ux_audit_focus(&mut audit, &mut h, "graphics library", 24, None);
        } else {
            audit.skip("Graphics library", "no graphics libraries");
        }
        ux_close_all(&mut h);

        // Client strings.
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
                audit.shot(
                    &mut h,
                    "client-strings",
                    &format!("Client Strings editor for {key}."),
                );
                ux_audit_focus(&mut audit, &mut h, "client strings editor", 20, None);
            } else {
                audit.skip("Client strings editor", "strings document did not open");
            }
        } else {
            audit.skip("Client strings editor", "no strings/*.toml client files");
        }
        ux_close_all(&mut h);

        // Help page.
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
                audit.shot(
                    &mut h,
                    "help-page",
                    &format!("Help page editor for {key} with source and preview."),
                );
                ux_audit_focus(&mut audit, &mut h, "help page editor", 20, None);
            } else {
                audit.skip("Help page editor", "help document did not open");
            }
        } else {
            audit.skip("Help page editor", "no help/*.txt client files");
        }
        ux_close_all(&mut h);

        // Quest source and state graph.
        let quest_key = project
            .quests
            .iter()
            .find(|(_, source)| {
                let states = source.text.matches("\nstate ").count();
                (4..=12).contains(&states)
            })
            .map(|(key, _)| key.clone())
            .or_else(|| project.quests.keys().next().cloned());
        if let Some(key) = quest_key {
            let doc = DocKey::Quest(key.clone());
            h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
            let _ = h.render();
            let _ = h.render();
            audit.shot(
                &mut h,
                "quest-source",
                &format!("Quest editor source tab for quest {}.", key.as_str()),
            );
            ux_audit_focus(&mut audit, &mut h, "quest source editor", 16, None);
            h.send(Msg::Quest(QuestMsg::TabSelected {
                doc: doc.clone(),
                index: 1,
            }));
            let mut ready = false;
            for _ in 0..100 {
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
                audit.shot(
                    &mut h,
                    "quest-graph",
                    &format!("Quest state graph tab for quest {}.", key.as_str()),
                );
            } else {
                audit.skip("Quest state graph", "graph did not finish layout in time");
            }
        } else {
            audit.skip("Quest editor", "no quests in the test project");
        }
        ux_close_all(&mut h);

        // Map editor: big map and small map, each right-hand tab.
        let schema = project.map_schema().expect("maps schema").clone();
        let ground_layer = schema
            .map
            .as_ref()
            .and_then(|map| map.graphic_layers.first())
            .map(|layer| layer.key.clone())
            .unwrap_or_else(|| "ground".to_owned());
        for (label, map_key, select_entity) in [
            ("big-map", big_map_key.clone(), true),
            ("small-map", small_map_key.clone(), false),
        ] {
            let Some(map_key) = map_key else {
                audit.skip(label, "no map was found");
                continue;
            };
            let doc = m47_v1_open_map(&mut h, &map_key);
            w2_settle_thumbs(&mut h);
            let _ = h.render();
            m11_send_map_edit(
                &mut h,
                &doc,
                MapEditMsg::SetActiveLayer(LayerId::Graphic(ground_layer.clone())),
            );
            w2_settle_thumbs(&mut h);
            let _ = h.render();
            let (palette_panel, entity_panel, props_panel) = (
                h.app().palette_dock.as_ref().map(|dock| dock.panel),
                h.app().entity_list_dock.as_ref().map(|dock| dock.panel),
                h.app().properties_dock.as_ref().map(|dock| dock.panel),
            );
            if let Some(panel) = palette_panel {
                h.ui().activate_panel(panel);
                let _ = h.render();
                audit.shot(
                    &mut h,
                    &format!("{label}-palette"),
                    &format!(
                        "Map editor for {} with the right-hand Palette / Properties tab active.",
                        map_key.as_str()
                    ),
                );
            } else {
                audit.skip(&format!("{label} palette"), "palette dock missing");
            }
            if let Some(panel) = entity_panel {
                h.ui().activate_panel(panel);
                let _ = h.render();
                w2_settle_thumbs(&mut h);
                let _ = h.render();
                audit.shot(
                    &mut h,
                    &format!("{label}-entities"),
                    &format!(
                        "Map editor for {} with the right-hand Entity List tab active.",
                        map_key.as_str()
                    ),
                );
                if select_entity {
                    let row_key = h.app().entity_list_dock.as_ref().and_then(|dock| {
                        dock.rows
                            .iter()
                            .find(|row| row.coord.is_some() && row.members.is_empty())
                            .map(|row| row.key.clone())
                    });
                    let tree = h.app().entity_list_dock.as_ref().map(|dock| dock.tree);
                    if let (Some(row_key), Some(tree)) = (row_key, tree) {
                        if let Some(point) = ux_tree_row_point(&mut h, tree, &row_key) {
                            h.click(point);
                            let _ = h.render();
                            let _ = h.render();
                            audit.shot(
                                &mut h,
                                &format!("{label}-entity-selected"),
                                &format!("Map editor for {} after selecting an entity in the Entity List: map centred and tile highlighted.", map_key.as_str()),
                            );
                        } else {
                            audit.skip(
                                &format!("{label} entity selection"),
                                "entity row was not visible in the Entity List",
                            );
                        }
                    }
                }
            } else {
                audit.skip(&format!("{label} entity list"), "entity list dock missing");
            }
            if let Some(panel) = props_panel {
                h.ui().activate_panel(panel);
                let _ = h.render();
                audit.shot(
                    &mut h,
                    &format!("{label}-properties"),
                    &format!(
                        "Map editor for {} with the right-hand Map Properties tab active.",
                        map_key.as_str()
                    ),
                );
            } else {
                audit.skip(
                    &format!("{label} properties"),
                    "map properties dock missing",
                );
            }
            if select_entity {
                ux_audit_focus(&mut audit, &mut h, "map editor", 24, None);
            }
            ux_close_all(&mut h);
        }

        // Find panel.
        h.press_key(InputKey::Char('f'), Modifiers::CTRL);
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
        audit.shot(
            &mut h,
            "find-results",
            "Find results panel after searching for 'wraith'.",
        );

        // Problems panel.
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
        let list = h.app().problem_state.list;
        if !h.ui()[list].is_empty() {
            h.ui()[list].select(Some(0));
        }
        let _ = h.render();
        let problem_rows = h.app().problem_state.view.len();
        audit.shot(
            &mut h,
            "problems",
            &format!("Problems panel populated with {problem_rows} rows for the project."),
        );

        // Git panel.
        let git_panel = h.app().git_panel;
        h.ui().activate_panel(git_panel);
        h.send(Msg::Git(crate::msg::GitMsg::Refresh));
        let _ = h.render();
        m11_wait_until(&mut h, "git status refresh", |app| {
            app.git.status_task.is_none() && !app.git.rows.is_empty()
        });
        let _ = h.render();
        let _ = h.render();
        let git_rows = h.app().git.rows.len();
        audit.shot(
            &mut h,
            "git-panel",
            &format!("Git panel with {git_rows} changed rows and commit controls."),
        );

        // Build dialog.
        let version_index = if project.manifest.target_game_version == "0.0.28" {
            1
        } else {
            0
        };
        if m11_add_build_target(
            &mut h,
            "eoserv_release",
            1,
            version_index,
            "build/eoserv",
            0,
            2,
        ) {
            h.send(Msg::Menu(MenuMsg::BuildProject));
            ux_open_log_dialog(&mut h);
            if h.app().build_dialog.is_some() {
                audit.shot(
                    &mut h,
                    "build-dialog",
                    "Build Project dialog listing one EOSERV / etheos target with summary and Build/Build All/Cancel.",
                );
                ux_audit_focus(
                    &mut audit,
                    &mut h,
                    "Build dialog",
                    12,
                    Some((
                        "build-dialog-focus",
                        "Build dialog after one Tab: focused control is visibly marked.",
                    )),
                );
                h.send(Msg::Work(WorkMsg::BuildResult(ModalResult::Cancel)));
                let _ = h.render();
            } else {
                audit.skip("Build dialog", "Build Project dialog did not open");
            }
        } else {
            audit.skip(
                "Build dialog",
                "could not add a build target through Manage Targets",
            );
        }

        // Options dialog.
        h.send(Msg::Menu(MenuMsg::Options));
        ux_open_log_dialog(&mut h);
        if h.app().settings_dialog.is_some() {
            audit.shot(
                &mut h,
                "options",
                "Tools > Options dialog with default folders, recent projects and Reset layout.",
            );
            ux_audit_focus(
                &mut audit,
                &mut h,
                "Options dialog",
                14,
                Some((
                    "options-focus",
                    "Options dialog after one Tab: focused control is visibly marked.",
                )),
            );
            h.press_key(InputKey::Escape, Modifiers::NONE);
            let _ = h.render();
            if h.app().settings_dialog.is_some() {
                audit.skip("Options close", "Esc did not close Options");
            }
        } else {
            audit.skip("Options dialog", "Tools > Options did not open the dialog");
        }

        // About box.
        h.send(Msg::Help(HelpMsg::About));
        ux_open_log_dialog(&mut h);
        if h.find::<Button<Msg>>("OK").is_some() {
            audit.shot(
                &mut h,
                "about",
                "Help > About EO Studio modal box with app icon, version/licence lines and OK.",
            );
            ux_audit_focus(&mut audit, &mut h, "About dialog", 8, None);
            h.press_key(InputKey::Escape, Modifiers::NONE);
            let _ = h.render();
        } else {
            audit.skip("About box", "About box did not open");
        }

        // Close all documents.
        ux_close_all(&mut h);
        audit.shot(
            &mut h,
            "closed-all",
            "After Close All: the calm Start placeholder is shown with the project tree still open.",
        );

        audit.write_log();
        eprintln!(
            "ux_audit_tour {size_label}: {} screenshots, {} skipped -> ux-audit-focus-{size_label}.log",
            audit.shots.len(),
            audit.skipped.len()
        );
        for (item, reason) in &audit.skipped {
            eprintln!("  skipped {item}: {reason}");
        }
        drop(h);
        drop(hooks);
    }
}
