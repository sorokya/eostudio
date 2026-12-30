//! UI/UX review screenshots for the map editor and quest editor.

use super::harness::*;

use std::process::Command;

use crate::map_doc::MapDocument as ViewMap;
use crate::map_edit::MapEditMsg;
use crate::map_edit::layers::LayerId;
use crate::map_edit::tools::Tool;
use crate::msg::{DocumentMsg, QuestMsg, TreeMsg};
use bevel::{ModalResult, TooltipOptions};

struct UxApp {
    _temp: TempDir,
    _hooks: TestHooks,
    h: Harness<App>,
    project: Project,
    suffix: String,
}

fn wait_open(h: &mut Harness<App>) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "project load timed out");
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
}

fn ux_shot(h: &mut Harness<App>, name: &str) {
    save_app_screenshot(h, &format!("ux-maps-{name}.png"));
}

fn ux_send_map_edit(h: &mut Harness<App>, doc: &DocKey, edit: MapEditMsg) {
    h.send(Msg::Map(MapMsg::Edit {
        doc: doc.clone(),
        edit,
    }));
    let _ = h.render();
}

fn ux_map_doc<'a>(h: &'a Harness<App>, doc: &DocKey) -> &'a ViewMap {
    m47_v1_map_doc(h, doc).expect("map document open")
}

fn ux_center(h: &mut Harness<App>, doc: &DocKey, tile: (i32, i32)) {
    h.send(Msg::Map(MapMsg::CenterOn {
        doc: doc.clone(),
        tile: Some(tile),
    }));
    let _ = h.render();
}

fn ux_layer_with_tile(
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
    for key in project.map_documents.keys() {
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

fn ux_open_width(width: u32, height: u32, suffix: &str) -> Option<UxApp> {
    let server = eostudio_testdata::server()?;
    let client_dir = eostudio_testdata::client()?;
    let temp = TempDir::new(&format!("ux-maps-shots-{suffix}"));
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config dir");
    let project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(width, height).expect("a GPU adapter");
    wait_open(&mut h);
    let main_form = h.app().form;
    h.ui().set_form_size(main_form, width as i32, height as i32);
    let _ = h.render();
    Some(UxApp {
        _temp: temp,
        _hooks: hooks,
        h,
        project,
        suffix: suffix.to_owned(),
    })
}

fn ux_map_shots(app: &mut UxApp, width: u32, height: u32) {
    let project = app.project.clone();
    let suffix = app.suffix.clone();
    let h = &mut app.h;
    let schema = project.map_schema().expect("maps schema").clone();

    // ---- Town map: palette, Entity List, Map Properties ----
    let town_key = find_town_map(&project)
        .or_else(|| find_map_with_ground(&project))
        .or_else(|| project.map_documents.keys().next().cloned())
        .expect("a map");
    let town_doc = m47_v1_open_map(h, &town_key);
    w2_settle_thumbs(h);
    let _ = h.render();
    let ground_layer = schema
        .map
        .as_ref()
        .and_then(|map| map.graphic_layers.first())
        .map(|layer| layer.key.clone())
        .expect("ground layer");
    ux_send_map_edit(
        h,
        &town_doc,
        MapEditMsg::SetActiveLayer(LayerId::Graphic(ground_layer)),
    );
    w2_settle_thumbs(h);
    let center = ux_map_doc(h, &town_doc).center;
    ux_center(h, &town_doc, center);
    let _ = h.render();
    ux_shot(h, &format!("map-ground-{suffix}"));

    if let Some(panel) = h.app().entity_list_dock.as_ref().map(|dock| dock.panel) {
        h.ui().activate_panel(panel);
        let _ = h.render();
        ux_shot(h, &format!("map-entities-{suffix}"));
    }
    if let Some(panel) = h.app().properties_dock.as_ref().map(|dock| dock.panel) {
        h.ui().activate_panel(panel);
        let _ = h.render();
        ux_shot(h, &format!("map-properties-{suffix}"));
    }

    // ---- Spec palette (tile grid with hover names) ----
    if let Some(grid) = schema
        .map
        .as_ref()
        .and_then(|map| map.grid_layers.first())
        .cloned()
    {
        ux_send_map_edit(
            h,
            &town_doc,
            MapEditMsg::SetActiveLayer(LayerId::Grid(grid.key)),
        );
        let _ = h.render();
        h.ui().set_tooltip_options(TooltipOptions {
            initial: Duration::ZERO,
            reshow: Duration::ZERO,
            autopop: Duration::ZERO,
            max_width: 0,
        });
        if let Some(canvas) = h.app().palette_dock.as_ref().and_then(|dock| dock.canvas)
            && let Some(rect) = h.widget_rect(canvas)
        {
            h.pointer_move(Point::new(rect.x + 12 + 36 * 2 + 18, rect.y + 12 + 36 + 18));
            let _ = h.render();
            h.run_timers_after(Duration::from_millis(20));
            let _ = h.render();
        }
        ux_shot(h, &format!("map-specs-{suffix}"));
        h.pointer_leave();
        let _ = h.render();
        h.ui().set_tooltip_options(TooltipOptions::default());
    }

    // ---- NPC spawn form with a real spawn copied into the stamp ----
    if let Some((map_key, tile, layer_key)) =
        ux_layer_with_tile(&project, "npc_spawn", Some(&town_key))
    {
        let doc = m47_v1_open_map(h, &map_key);
        w2_settle_thumbs(h);
        let _ = h.render();
        ux_send_map_edit(
            h,
            &doc,
            MapEditMsg::SetActiveLayer(LayerId::Entity(layer_key.clone())),
        );
        ux_send_map_edit(
            h,
            &doc,
            MapEditMsg::CopyLayer {
                tile,
                layer: LayerId::Entity(layer_key.clone()),
            },
        );
        w2_settle_thumbs(h);
        let _ = h.render();
        ux_shot(h, &format!("map-npc-{suffix}"));
    }

    // ---- Chest form with a real chest and one empty candidate ----
    if let Some((map_key, tile, layer_key)) =
        ux_layer_with_tile(&project, "item_spawn", Some(&town_key))
    {
        let doc = m47_v1_open_map(h, &map_key);
        w2_settle_thumbs(h);
        let _ = h.render();
        ux_send_map_edit(
            h,
            &doc,
            MapEditMsg::SetActiveLayer(LayerId::Entity(layer_key.clone())),
        );
        ux_send_map_edit(
            h,
            &doc,
            MapEditMsg::CopyLayer {
                tile,
                layer: LayerId::Entity(layer_key.clone()),
            },
        );
        if let Some(slot_name) = schema.entity_layer(&layer_key).and_then(|layer| {
            layer.fields.iter().find_map(|field| {
                let widget = field.presentation_for(&Record::new()).widget;
                widget
                    .filter(|widget| widget == "slot" || widget.starts_with("slot:"))
                    .map(|_| field.name.clone())
            })
        }) {
            ux_send_map_edit(
                h,
                &doc,
                MapEditMsg::AddStampCandidate {
                    layer: layer_key.clone(),
                    path: slot_name,
                    value: 0,
                },
            );
        }
        w2_settle_thumbs(h);
        let _ = h.render();
        ux_shot(h, &format!("map-chest-{suffix}"));
    }

    // ---- Warp, Sign and Legacy Door Key forms ----
    for (role, name) in [
        ("warp", "map-warp"),
        ("sign", "map-sign"),
        ("door_key", "map-doors"),
    ] {
        if let Some((map_key, tile, layer_key)) =
            ux_layer_with_tile(&project, role, Some(&town_key))
        {
            let doc = m47_v1_open_map(h, &map_key);
            w2_settle_thumbs(h);
            let _ = h.render();
            ux_send_map_edit(
                h,
                &doc,
                MapEditMsg::SetActiveLayer(LayerId::Entity(layer_key.clone())),
            );
            ux_send_map_edit(
                h,
                &doc,
                MapEditMsg::CopyLayer {
                    tile,
                    layer: LayerId::Entity(layer_key),
                },
            );
            w2_settle_thumbs(h);
            let _ = h.render();
            ux_shot(h, &format!("{name}-{suffix}"));
        }
    }

    // ---- Select tool, selection status strip, paste preview and context menu ----
    let town_doc = m47_v1_open_map(h, &town_key);
    w2_settle_thumbs(h);
    let _ = h.render();
    ux_send_map_edit(
        h,
        &town_doc,
        MapEditMsg::SetActiveLayer(LayerId::Graphic(
            schema
                .map
                .as_ref()
                .and_then(|map| map.graphic_layers.first())
                .map(|layer| layer.key.clone())
                .unwrap_or_else(|| "ground".to_owned()),
        )),
    );
    ux_send_map_edit(h, &town_doc, MapEditMsg::SetTool(Tool::Select));
    let center = ux_map_doc(h, &town_doc).center;
    ux_center(h, &town_doc, center);
    let (p1, _) = m47_v1_map_tile_point(h, &town_doc, (center.0 - 1, center.1 - 1))
        .expect("selection start visible");
    let (p2, _) = m47_v1_map_tile_point(h, &town_doc, (center.0 + 1, center.1 + 1))
        .expect("selection end visible");
    h.pointer_move(p1);
    h.mouse_button(MouseButton::Left, true);
    h.pointer_move(p2);
    h.mouse_button(MouseButton::Left, false);
    let _ = h.render();
    let viewport = ux_map_doc(h, &town_doc).viewport;
    h.focus_widget(viewport);
    h.press_key(InputKey::Char('c'), command_modifiers());
    h.press_key(InputKey::Char('v'), command_modifiers());
    let _ = h.render();
    if let Some((target, _)) = m47_v1_map_tile_point(h, &town_doc, (center.0 + 2, center.1)) {
        h.pointer_move(target);
        let _ = h.render();
        ux_shot(h, &format!("map-select-{suffix}"));
        h.press_key(InputKey::Escape, Modifiers::NONE);
        let _ = h.render();
        // Context menu inside the selection.
        if let Some((inside, _)) = m47_v1_map_tile_point(h, &town_doc, center) {
            h.right_click(inside);
            let _ = h.render();
            if !h.menu_items().is_empty() {
                ux_shot(h, &format!("map-context-{suffix}"));
                h.press_key(InputKey::Escape, Modifiers::NONE);
                let _ = h.render();
            }
        }
    }

    // ---- Brush shape drop-down ----
    ux_send_map_edit(h, &town_doc, MapEditMsg::SetTool(Tool::Brush));
    click_toolbar_button_arrow(h, crate::shell::toolbar::SHAPE);
    let _ = h.render();
    ux_shot(h, &format!("map-brush-shape-{suffix}"));
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();

    // ---- New Map dialog and empty new map ----
    let tree = h.app().project_tree;
    if let Some(node) = h.ui()[tree].find("table:maps") {
        h.ui()[tree].select(Some(node));
        h.focus_widget(tree);
        h.press_key(InputKey::Char('n'), command_modifiers());
        let _ = h.render();
        let _ = h.render();
        if let Some((width_edit, height_edit, ok)) = h
            .app()
            .new_map_dialog
            .as_ref()
            .map(|dialog| (dialog.width_edit, dialog.height_edit, dialog.ok))
        {
            ux_shot(h, &format!("newmap-dialog-{suffix}"));
            h.ui()[width_edit].set_text("11");
            h.send(Msg::Tree(TreeMsg::NewMapWidth("11".to_owned())));
            h.ui()[height_edit].set_text("7");
            h.send(Msg::Tree(TreeMsg::NewMapHeight("7".to_owned())));
            let _ = h.render();
            h.click_widget(ok);
            let _ = h.render();
            let _ = h.render();
            w2_settle_thumbs(h);
            let new_map_key = h.app().open.as_ref().and_then(|open| {
                let schema = open.project.map_schema()?;
                open.project
                    .map_documents
                    .iter()
                    .find(|(key, map)| {
                        key.as_str() != town_key.as_str()
                            && map_model::map_name(map, schema) == "New Map"
                    })
                    .map(|(key, _)| key.clone())
            });
            if let Some(new_map_key) = new_map_key {
                let new_doc = DocKey::Map(new_map_key);
                let _ = h.render();
                ux_shot(h, &format!("map-empty-{suffix}"));
                // Resize the window down and up with the map open to check layout.
                let form = h.app().form;
                h.ui().set_form_size(form, 900, 620);
                let _ = h.render();
                let _ = h.render();
                let resized = ux_map_doc(h, &new_doc).viewport_size;
                assert!(
                    resized.0 > 100 && resized.1 > 100,
                    "map viewport resizes with the window: {resized:?}"
                );
                h.ui().set_form_size(form, width as i32, height as i32);
                let _ = h.render();
                let _ = h.render();
                ux_shot(h, &format!("map-resized-{suffix}"));
            }
        }
    }

    // ---- Biggest map: Castle Maze ----
    if let Some(castle_key) = Key::new("castle_maze").ok()
        && project.map_documents.contains_key(&castle_key)
    {
        let _castle_doc = m47_v1_open_map(h, &castle_key);
        w2_settle_thumbs(h);
        let _ = h.render();
        ux_shot(h, &format!("map-castle-{suffix}"));

        // Quest editor on the same screenshot size.
        let graph_key = project
            .quests
            .iter()
            .find(|(_, source)| {
                let states = source.text.matches("\nstate ").count();
                (4..=12).contains(&states)
            })
            .map(|(key, _)| key.clone())
            .or_else(|| project.quests.keys().next().cloned());
        if let Some(graph_key) = graph_key {
            let gdoc = DocKey::Quest(graph_key.clone());
            h.send(Msg::Document(DocumentMsg::Open(gdoc.clone())));
            let _ = h.render();
            let _ = h.render();
            h.send(Msg::Quest(QuestMsg::TabSelected {
                doc: gdoc.clone(),
                index: 1,
            }));
            let deadline = Instant::now() + Duration::from_secs(30);
            loop {
                let _ = h.render();
                let ready = h
                    .app()
                    .documents
                    .iter()
                    .find(|document| document.key == gdoc)
                    .and_then(|document| document.quest.as_ref())
                    .is_some_and(|quest| quest.graph_fitted && quest.graph_size.0 > 400);
                if ready || Instant::now() >= deadline {
                    break;
                }
                let _ = h.wait_for_message(Duration::from_millis(20));
            }
            let _ = h.render();
            ux_shot(h, &format!("quest-graph-{suffix}"));

            // Source tab: diagnostic squiggle, reference completion popup and title.
            let item_key = project
                .tables
                .get("items")
                .and_then(|table| table.keys().next().cloned());
            if let (Some(memo), Some(item_key)) = (
                h.app()
                    .documents
                    .iter()
                    .find(|document| document.key == gdoc)
                    .and_then(|document| document.quest.as_ref())
                    .map(|quest| quest.memo),
                item_key,
            ) {
                let sample = format!(
                    "// UX maps review\nMain\n{{\n\tquestname \"Final Tour\"\n\tversion 2\n}}\n\nstate Begin\n{{\n\tdesc \"Checking diagnostics\"\n\taction Nope()\n\taction GiveItem(@item:{}, 1)\n\trule InputNpc(1) goto Next\n}}\n\nstate Next\n{{\n\tdesc \"Done\"\n\taction End()\n}}\n",
                    item_key.as_str()
                );
                h.send(Msg::Quest(QuestMsg::TabSelected {
                    doc: gdoc.clone(),
                    index: 0,
                }));
                h.ui()[memo].set_text(sample.clone());
                h.send(Msg::Quest(QuestMsg::TextChanged {
                    doc: gdoc.clone(),
                    text: sample.clone(),
                }));
                let _ = h.render();
                let token = format!("@item:{}", item_key.as_str());
                if let Some(byte) = sample.find(&token) {
                    let start = sample[..byte].chars().count();
                    let end = start + token.chars().count();
                    h.focus_widget(memo);
                    h.ui()[memo].select(start, end);
                    let prefix = item_key.as_str().chars().next().unwrap_or('a').to_string();
                    h.type_text(&format!("@item:{prefix}"));
                    for _ in 0..10 {
                        let _ = h.wait_for_message(Duration::from_millis(25));
                    }
                    let _ = h.render();
                    ux_shot(h, &format!("quest-source-{suffix}"));
                    h.press_key(InputKey::Escape, Modifiers::NONE);
                    let _ = h.render();
                }
                // Translation report dialog.
                h.send(Msg::Quest(QuestMsg::TranslateRequest { doc: gdoc.clone() }));
                let _ = h.render();
                let _ = h.render();
                if h.app().quest_translate_dialog.is_some() {
                    ux_shot(h, &format!("quest-translate-{suffix}"));
                    h.send(Msg::Quest(QuestMsg::TranslateResult {
                        result: ModalResult::Cancel,
                    }));
                    let _ = h.render();
                }
            }
        }
    }
}

fn ux_git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_CONFIG_GLOBAL", null_config_path())
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "UX Maps")
        .env("GIT_AUTHOR_EMAIL", "ux-maps@example.test")
        .env("GIT_COMMITTER_NAME", "UX Maps")
        .env("GIT_COMMITTER_EMAIL", "ux-maps@example.test")
        .env("GIT_AUTHOR_DATE", "2026-01-02T03:04:05+0000")
        .env("GIT_COMMITTER_DATE", "2026-01-02T03:04:05+0000")
        .output()
        .expect("run git");
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn ux_map_diff_shot(width: u32, height: u32, suffix: &str) {
    let (Some(server), Some(client_dir)) =
        (eostudio_testdata::server(), eostudio_testdata::client())
    else {
        return;
    };
    let temp = TempDir::new(&format!("ux-maps-diff-{suffix}"));
    let config = temp.path.join("config");
    let repo = temp.path.join("repo");
    fs::create_dir_all(&repo).expect("create repo dir");
    ux_git(&repo, &["init", "-b", "main"]);
    ux_git(&repo, &["config", "user.name", "UX Maps"]);
    ux_git(&repo, &["config", "user.email", "ux-maps@example.test"]);
    import_tree_test_project_full(&server, &client_dir, &repo);
    ux_git(&repo, &["add", "-A"]);
    ux_git(&repo, &["commit", "-m", "base project"]);

    let root_text = repo.to_string_lossy().into_owned();
    let mut project = Project::load(&NativeFs, &root_text).expect("load imported project");
    let schema = project.map_schema().expect("maps schema").clone();
    let map_key = find_town_map(&project)
        .or_else(|| find_map_with_ground(&project))
        .or_else(|| project.map_documents.keys().next().cloned())
        .expect("a map");
    {
        let map = project.map_document_mut(&map_key).expect("map document");
        let center = (
            map_model::map_width(map, &schema) / 2,
            map_model::map_height(map, &schema) / 2,
        );
        if let Some(ground) = map.graphic_layers.get_mut("ground") {
            let mut best: Option<(i32, usize, usize)> = None;
            for (row_index, row) in ground.rows.iter().enumerate() {
                for (tile_index, tile) in row.tiles.iter().enumerate() {
                    if tile.graphic == 0 {
                        continue;
                    }
                    let distance = (tile.x - center.0).abs() + (row.y - center.1).abs();
                    if best.is_none_or(|(old, _, _)| distance < old) {
                        best = Some((distance, row_index, tile_index));
                    }
                }
            }
            if let Some((_, row_index, tile_index)) = best {
                let tile = &mut ground.rows[row_index].tiles[tile_index];
                tile.graphic = if tile.graphic == 101 { 102 } else { 101 };
            }
        }
    }
    let root = repo.to_string_lossy().into_owned();
    project.save(&NativeFs, &root).expect("save changed map");

    let hooks = TestHooks::set(Some(config), Some(repo.clone()));
    let mut h = Harness::<App>::new(width, height).expect("a GPU adapter");
    wait_open(&mut h);
    let main_form = h.app().form;
    h.ui().set_form_size(main_form, width as i32, height as i32);
    let _ = h.render();
    let diff_doc = DocKey::GitDiff {
        path: format!("maps/{}.toml", map_key.as_str()),
        from: Some("HEAD".to_owned()),
        to: None,
    };
    h.send(Msg::Document(DocumentMsg::Open(diff_doc.clone())));
    let deadline = Instant::now() + Duration::from_secs(30);
    while !h
        .app()
        .documents
        .iter()
        .any(|document| document.key == diff_doc)
    {
        assert!(Instant::now() < deadline, "map diff document opened");
        let _ = h.wait_for_message(Duration::from_millis(25));
    }
    let _ = h.render();
    let _ = h.render();
    w2_settle_thumbs(&mut h);
    let _ = h.render();
    ux_shot(&mut h, &format!("map-diff-{suffix}"));
    // Before side as well.
    h.send(Msg::Git(crate::msg::GitMsg::DiffMapSide {
        doc: diff_doc.clone(),
        before: true,
    }));
    let _ = h.render();
    ux_shot(&mut h, &format!("map-diff-before-{suffix}"));
    drop(hooks);
}

#[test]
#[ignore = "UX map/quest review screenshots (writes ux-maps-*.png to target/review)"]
fn ux_maps_review_screenshots() {
    for (width, height, suffix) in [(1024u32, 768u32, "1024"), (1920, 1080, "1080")] {
        if let Some(mut app) = ux_open_width(width, height, suffix) {
            ux_map_shots(&mut app, width, height);
        }
        ux_map_diff_shot(width, height, suffix);
    }
}

// ---------------------------------------------------------------------------
// UX fix 2: quest state graph human labels/layout and Map Properties fill tile
// ---------------------------------------------------------------------------

fn ux_fix2_quest<'a>(h: &'a Harness<App>, doc: &DocKey) -> &'a crate::quest_doc::QuestDoc {
    h.app()
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .and_then(|document| document.quest.as_ref())
        .expect("quest document open")
}

fn ux_fix2_shot(h: &mut Harness<App>, name: &str) {
    save_app_screenshot(h, &format!("ux-fix2-{name}.png"));
}

fn ux_fix2_find_quest(project: &Project, needle: &str) -> Option<Key> {
    project
        .quests
        .iter()
        .find(|(_, source)| source.text.contains(needle))
        .map(|(key, _)| key.clone())
}

fn ux_fix2_wait_graph(h: &mut Harness<App>, doc: &DocKey) {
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

fn ux_fix2_shots(app: &mut UxApp, _width: u32, _height: u32) {
    let project = app.project.clone();
    let suffix = app.suffix.clone();
    let h = &mut app.h;

    // Map Properties: fill tile thumbnail/browse and the ground tile picker.
    let town_key = find_town_map(&project)
        .or_else(|| find_map_with_ground(&project))
        .or_else(|| project.map_documents.keys().next().cloned())
        .expect("a map");
    let _town_doc = m47_v1_open_map(h, &town_key);
    w2_settle_thumbs(h);
    let _ = h.render();
    if let Some(panel) = h.app().properties_dock.as_ref().map(|dock| dock.panel) {
        h.ui().activate_panel(panel);
        let _ = h.render();
        let _ = h.render();
        ux_fix2_shot(h, &format!("map-properties-{suffix}"));
        let fill_button =
            h.app().properties_dock.as_ref().and_then(|dock| {
                dock.widgets.iter().find_map(|widget| match widget {
                    crate::map_edit::properties::HeaderWidget::Graphic {
                        field, button, ..
                    } if field == "fill_tile" => Some(*button),
                    _ => None,
                })
            });
        if let Some(button) = fill_button {
            h.click_widget(button);
            let _ = h.render();
            let _ = h.render();
            if h.app().gfx_picker.is_some() {
                ux_fix2_shot(h, &format!("fill-picker-{suffix}"));
                h.send(Msg::Gfx(crate::msg::GfxMsg::PickerResult(
                    ModalResult::Cancel,
                )));
                let _ = h.render();
            }
        }
    }

    // Quest state graph: Ayla's Quest (branches) at both sizes.
    if let Some(key) = ux_fix2_find_quest(&project, "Ayla's Quest") {
        let doc = DocKey::Quest(key);
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        let _ = h.render();
        h.send(Msg::Quest(QuestMsg::TabSelected {
            doc: doc.clone(),
            index: 1,
        }));
        ux_fix2_wait_graph(h, &doc);
        ux_fix2_shot(h, &format!("quest-ayla-fit-{suffix}"));

        // Hover an edge to show its highlight + raw-rule tooltip.
        let canvas = ux_fix2_quest(h, &doc).graph_canvas;
        let pan = ux_fix2_quest(h, &doc).graph_pan;
        let zoom = ux_fix2_quest(h, &doc).graph_zoom;
        let rect = h.widget_rect(canvas).expect("graph canvas visible");
        let mut hit = None;
        'search: for y in (6..rect.height - 6).step_by(4) {
            for x in (6..rect.width - 6).step_by(4) {
                let local = Point::new(x, y);
                if ux_fix2_quest(h, &doc)
                    .graph
                    .edge_at(pan, zoom, local)
                    .is_some()
                {
                    hit = Some(local);
                    break 'search;
                }
            }
        }
        if let Some(local) = hit {
            let point = Point::new(rect.x + local.x, rect.y + local.y);
            h.pointer_move(point);
            let _ = h.render();
            h.pointer_move(point);
            let _ = h.render();
            h.run_timers_after(Duration::from_millis(800));
            let _ = h.render();
            ux_fix2_shot(h, &format!("quest-ayla-hover-{suffix}"));
            h.pointer_leave();
            let _ = h.render();
        }
    }

    // A dense branching quest with many edges: labels must still be readable.
    if let Some(key) = ux_fix2_find_quest(&project, "state Quiz1") {
        let doc = DocKey::Quest(key);
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        let _ = h.render();
        h.send(Msg::Quest(QuestMsg::TabSelected {
            doc: doc.clone(),
            index: 1,
        }));
        ux_fix2_wait_graph(h, &doc);
        ux_fix2_shot(h, &format!("quest-quiz-fit-{suffix}"));
    }

    // Deepest quest (Truth Quest): fit-to-view overview and zoom/pan detail.
    if let Some(key) = ux_fix2_find_quest(&project, "Truth Quest") {
        let doc = DocKey::Quest(key);
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        let _ = h.render();
        h.send(Msg::Quest(QuestMsg::TabSelected {
            doc: doc.clone(),
            index: 1,
        }));
        ux_fix2_wait_graph(h, &doc);
        ux_fix2_shot(h, &format!("quest-truth-fit-{suffix}"));
        let canvas = ux_fix2_quest(h, &doc).graph_canvas;
        if let Some(rect) = h.widget_rect(canvas) {
            let center = Point::new(rect.x + rect.width / 2, rect.y + rect.height / 2);
            h.pointer_move(center);
            for _ in 0..4 {
                h.send(Msg::Quest(QuestMsg::GraphMouse {
                    doc: doc.clone(),
                    event: bevel::MouseEvent {
                        kind: bevel::MouseKind::Wheel(2),
                        position: Point::new(rect.width / 2, rect.height / 2),
                        buttons: Default::default(),
                        modifiers: bevel::Modifiers::NONE,
                        clicks: 0,
                    },
                }));
                let _ = h.render();
            }
            ux_fix2_shot(h, &format!("quest-truth-zoom-{suffix}"));
        }
    }
}

#[test]
#[ignore = "UX fix 2 review screenshots (writes ux-fix2-*.png to target/review)"]
fn ux_fix2_review_screenshots() {
    for (width, height, suffix) in [(1024u32, 768u32, "1024"), (1920, 1080, "1080")] {
        if let Some(mut app) = ux_open_width(width, height, suffix) {
            ux_fix2_shots(&mut app, width, height);
        }
    }
}

fn ux_fix2_fill_value(project: &Project, key: &Key) -> i64 {
    match eostudio_core::edit::map_header_value_at(project, key, &FieldPath::new("fill_tile")) {
        Ok(Value::Int(value)) => value,
        _ => 0,
    }
}

#[test]
fn ux_fix2_fill_tile_has_thumbnail_picker_undo_and_browse() {
    let Some(mut app) = ux_open_width(1024, 768, "filltile") else {
        eprintln!("skipping ux_fix2_fill_tile test: test data is missing");
        return;
    };
    let project = app.project.clone();
    let h = &mut app.h;
    let town_key = find_town_map(&project)
        .or_else(|| find_map_with_ground(&project))
        .or_else(|| project.map_documents.keys().next().cloned())
        .expect("a map");
    let _town_doc = m47_v1_open_map(h, &town_key);
    w2_settle_thumbs(h);
    let _ = h.render();
    let props_panel = h
        .app()
        .properties_dock
        .as_ref()
        .map(|dock| dock.panel)
        .expect("Map Properties dock");
    h.ui().activate_panel(props_panel);
    let _ = h.render();

    let schema = project.map_schema().expect("maps schema").clone();
    let fill_info = crate::map_edit::properties::graphic_header_field(&schema, "fill_tile")
        .expect("fill tile is a graphic header field");
    assert_eq!(fill_info.file, "gfx003");
    assert_eq!(fill_info.resource_offset, 100);
    assert_eq!(fill_info.layer_key.as_deref(), Some("ground"));
    let old = ux_fix2_fill_value(&h.app().open.as_ref().expect("open").project, &town_key);
    assert!(old > 0, "the town map has a fill tile: {old}");
    let (spin, button, browse) = h
        .app()
        .properties_dock
        .as_ref()
        .and_then(|dock| {
            dock.widgets.iter().find_map(|widget| match widget {
                crate::map_edit::properties::HeaderWidget::Graphic {
                    field,
                    spin,
                    button,
                    browse,
                    ..
                } if field == "fill_tile" => Some((*spin, *button, *browse)),
                _ => None,
            })
        })
        .expect("fill tile graphic widget");
    assert_eq!(h.ui()[spin].get_value() as i64, old);
    assert_eq!(h.ui()[button].caption(), "");
    assert!(
        h.ui()[button].hint_text().contains("Map Tiles graphic"),
        "thumbnail button describes the graphic library: {}",
        h.ui()[button].hint_text()
    );
    assert!(
        h.ui()[browse].hint_text().contains("Graphics Browser"),
        "browse button opens the Graphics Browser"
    );

    // Thumbnail button opens the ground tile palette picker, not raw ids.
    h.click_widget(button);
    let _ = h.render();
    let _ = h.render();
    let palette = schema
        .map
        .as_ref()
        .and_then(|map| {
            map.graphic_layers
                .iter()
                .find(|layer| layer.key == "ground")
        })
        .map(|layer| {
            crate::map_edit::palette::graphic_palette_graphics(&project, layer)
                .into_iter()
                .filter_map(|value| u32::try_from(value).ok())
                .collect::<Vec<_>>()
        })
        .expect("ground layer palette");
    let picker_filter = h
        .app()
        .gfx_picker
        .as_ref()
        .expect("picker open")
        .filter_edit;
    assert_eq!(h.ui()[picker_filter].placeholder_text(), "Filter\u{2026}");
    assert_eq!(
        h.ui()[picker_filter].hint_text(),
        "Filter by id or by a record using it"
    );
    let (entries, list) = {
        let picker = h.app().gfx_picker.as_ref().expect("picker open");
        assert_eq!(picker.doc, DocKey::Map(town_key.clone()));
        assert_eq!(picker.path, FieldPath::new("fill_tile"));
        (
            picker
                .entry_files()
                .into_iter()
                .map(|(value, _, _)| value)
                .collect::<Vec<_>>(),
            picker.list,
        )
    };
    assert_eq!(
        entries, palette,
        "the picker lists the ground tile palette stored graphic values"
    );
    let old_row = entries
        .iter()
        .position(|value| i64::from(*value) == old)
        .expect("current fill tile in the palette");
    assert_eq!(
        h.ui()[list].selection(),
        Some(old_row),
        "the picker highlights the current fill tile"
    );
    let target_row = entries
        .iter()
        .position(|value| i64::from(*value) != old)
        .expect("another ground tile");
    let target = i64::from(entries[target_row]);
    h.send(Msg::Gfx(crate::msg::GfxMsg::PickerSelect(target_row)));
    let _ = h.render();
    h.send(Msg::Gfx(crate::msg::GfxMsg::PickerResult(ModalResult::Ok)));
    let _ = h.render();
    let _ = h.render();
    assert!(h.app().gfx_picker.is_none(), "OK closes the picker");
    assert_eq!(
        ux_fix2_fill_value(&h.app().open.as_ref().expect("open").project, &town_key),
        target,
        "choosing a tile stores its ground graphic value"
    );
    assert_eq!(h.ui()[spin].get_value() as i64, target);
    assert_eq!(h.ui()[button].caption(), "");

    // Undo/redo keep the thumbnail widget and map header in sync.
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    let _ = h.render();
    assert_eq!(
        ux_fix2_fill_value(&h.app().open.as_ref().expect("open").project, &town_key),
        old
    );
    assert_eq!(h.ui()[spin].get_value() as i64, old);
    h.send(Msg::Menu(MenuMsg::Redo));
    let _ = h.render();
    let _ = h.render();
    assert_eq!(
        ux_fix2_fill_value(&h.app().open.as_ref().expect("open").project, &town_key),
        target
    );
    assert_eq!(h.ui()[spin].get_value() as i64, target);

    // Clearing to 0 shows the empty-graphic tooltip; undo restores it.
    h.send(Msg::Map(MapMsg::HeaderEdit {
        doc: DocKey::Map(town_key.clone()),
        path: FieldPath::new("fill_tile"),
        value: Value::Int(0),
        coalesce: false,
    }));
    let _ = h.render();
    let _ = h.render();
    assert_eq!(h.ui()[spin].get_value(), 0);
    assert!(
        h.ui()[button].hint_text().contains("No graphic chosen"),
        "an empty fill tile shows the no-graphic hint: {}",
        h.ui()[button].hint_text()
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    let _ = h.render();
    assert_eq!(h.ui()[spin].get_value() as i64, target);

    // Browse opens the Graphics Browser on the stored tile's resource id.
    h.click_widget(browse);
    let _ = h.render();
    let gfx_doc = DocKey::Gfx("gfx003".to_owned());
    let document = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == gfx_doc)
        .and_then(|document| document.gfx.as_ref())
        .expect("Graphics Browser opened for gfx003");
    let selected = document
        .selected
        .and_then(|index| document.entries.get(index))
        .expect("selected tile entry");
    assert_eq!(
        i64::from(selected.id),
        target + i64::from(fill_info.resource_offset),
        "browser selects the fill tile's resource id (graphic + offset)"
    );
}

#[test]
fn ux_fix2_all_real_quest_graphs_fit_at_1024_and_zoom_pan() {
    let Some(mut app) = ux_open_width(1024, 768, "allquests") else {
        eprintln!("skipping ux_fix2_all_real_quest test: test data is missing");
        return;
    };
    use eostudio_quest::QuestEnv;
    let project = app.project.clone();
    assert!(project.quests.len() >= 30, "all real quests imported");
    let env = project.quest_env();

    // Use the actual graph canvas size at 1024x768 from an open quest.
    let first_key = project
        .quests
        .iter()
        .find(|(_, source)| source.text.contains("Ayla's Quest"))
        .map(|(key, _)| key.clone())
        .or_else(|| project.quests.keys().next().cloned())
        .expect("a quest");
    let first_doc = DocKey::Quest(first_key);
    app.h
        .send(Msg::Document(DocumentMsg::Open(first_doc.clone())));
    let _ = app.h.render();
    app.h.send(Msg::Quest(QuestMsg::TabSelected {
        doc: first_doc.clone(),
        index: 1,
    }));
    ux_fix2_wait_graph(&mut app.h, &first_doc);
    let (canvas_w, canvas_h) = ux_fix2_quest(&app.h, &first_doc).graph_size;
    assert!(
        canvas_w > 400 && canvas_h > 300,
        "graph canvas at 1024x768 is {canvas_w}x{canvas_h}"
    );

    for (key, source) in &project.quests {
        let dialect = match source.dialect {
            eostudio_core::project::QuestDialect::Original => eostudio_quest::Dialect::Original,
            eostudio_core::project::QuestDialect::EoPlus => eostudio_quest::Dialect::EoPlus,
        };
        let analysis = eostudio_quest::analyze(&source.text, dialect, env.catalog(), Some(&env));
        let graph = {
            let ui = app.h.ui();
            let measure = |text: &str| ui.text_size(text, false).width;
            crate::quest_doc::graph::QuestGraph::build(
                &source.text,
                dialect,
                &analysis,
                Some(&project),
                Some(&env),
                &measure,
            )
        };
        assert!(!graph.nodes.is_empty(), "{} has states", key.as_str());
        let (pan, zoom) = crate::quest_doc::graph::fit_view(&graph, canvas_w, canvas_h);
        assert!(
            zoom >= 0.18,
            "{} fits readably at 1024x768: zoom {zoom}, size {:?}",
            key.as_str(),
            (graph.width, graph.height)
        );
        assert!(
            pan.0 >= -0.5
                && pan.1 >= -0.5
                && pan.0 + graph.width * zoom <= canvas_w as f32 + 0.5
                && pan.1 + graph.height * zoom <= canvas_h as f32 + 0.5,
            "{} fit-to-view stays inside the canvas: pan {pan:?}, zoom {zoom}",
            key.as_str()
        );
        let paint = {
            let ui = app.h.ui();
            let measure = |text: &str, bold: bool| ui.text_size(text, bold).width;
            crate::quest_doc::graph::prepare(
                &graph,
                pan,
                zoom,
                None,
                None,
                None,
                (canvas_w, canvas_h),
                &measure,
                &crate::app_colors::AppColors::from_scheme(&bevel::Scheme::windows_standard()),
            )
        };
        assert!(
            !paint.labels.is_empty(),
            "{} drawable labels are prepared: {:?}",
            key.as_str(),
            paint.labels.len()
        );
        for label in &paint.labels {
            assert!(
                !label.lines.is_empty() && label.lines.len() <= 2,
                "{} edge labels wrap to at most two lines: {:?}",
                key.as_str(),
                label.lines
            );
            assert!(
                label.lines.iter().all(|line| !line.trim().is_empty()),
                "{} has no empty label line",
                key.as_str()
            );
            assert!(
                label.rect.x >= 2
                    && label.rect.y >= 2
                    && label.rect.right() <= canvas_w - 2
                    && label.rect.bottom() <= canvas_h - 2,
                "{} label stays inside the canvas: {:?} in {canvas_w}x{canvas_h}",
                key.as_str(),
                label.rect
            );
        }
        for (index, a) in paint.labels.iter().enumerate() {
            for b in &paint.labels[index + 1..] {
                assert!(
                    !(a.rect.x < b.rect.x + b.rect.width
                        && b.rect.x < a.rect.x + a.rect.width
                        && a.rect.y < b.rect.y + b.rect.height
                        && b.rect.y < a.rect.y + a.rect.height),
                    "{} labels do not overlap: {:?} / {:?} ({:?} / {:?})",
                    key.as_str(),
                    a.lines,
                    b.lines,
                    a.rect,
                    b.rect
                );
            }
        }
        for edge in &graph.edges {
            assert!(!edge.label.is_empty());
            assert!(
                !edge.label.contains('@'),
                "{} edge labels resolve references: {}",
                key.as_str(),
                edge.label
            );
        }
        for (index, a) in graph.nodes.iter().enumerate() {
            for b in &graph.nodes[index + 1..] {
                let overlap = a.x < b.x + b.width
                    && b.x < a.x + a.width
                    && a.y < b.y + b.height
                    && b.y < a.y + a.height;
                assert!(
                    !overlap,
                    "{} state boxes do not overlap: {} / {}",
                    key.as_str(),
                    a.state,
                    b.state
                );
            }
        }
        // Zoom keeps the world point under the anchor fixed; pan translates.
        let anchor = Point::new(canvas_w / 2, canvas_h / 2);
        let (zoom_pan, zoomed) = crate::quest_doc::graph::zoom_around(pan, zoom, anchor, 1.25);
        assert!(zoomed > zoom && zoomed <= 3.0);
        let before = crate::quest_doc::graph::world_at(pan, zoom, anchor);
        let after = crate::quest_doc::graph::world_at(zoom_pan, zoomed, anchor);
        assert!(
            (before.0 - after.0).abs() < 0.5 && (before.1 - after.1).abs() < 0.5,
            "{} zoom stays anchored on the pointer: {before:?} -> {after:?}",
            key.as_str()
        );
    }
}

// ---------------------------------------------------------------------------
// W2: map editor state and safety (canvas room, tabs, resize, clipboard)
// ---------------------------------------------------------------------------

#[test]
fn w2_map_canvas_has_more_room_at_1024_and_1920() {
    for (width, height, suffix) in [(1024u32, 768u32, "1024"), (1920, 1080, "1080")] {
        let Some(mut app) = ux_open_width(width, height, &format!("w2-layout-{suffix}")) else {
            eprintln!("skipping w2_map_canvas_has_more_room: test data is missing");
            return;
        };
        let project = app.project.clone();
        let key = find_town_map(&project)
            .or_else(|| find_map_with_ground(&project))
            .or_else(|| project.map_documents.keys().next().cloned())
            .expect("a map");
        let doc = m47_v1_open_map(&mut app.h, &key);
        w2_settle_thumbs(&mut app.h);
        let _ = app.h.render();
        let _ = app.h.render();
        let viewport = ux_map_doc(&app.h, &doc).viewport;
        let rect = app.h.widget_rect(viewport).expect("map viewport visible");
        eprintln!(
            "W2MAP canvas {width}x{height}: {}x{} area={}",
            rect.width,
            rect.height,
            rect.width * rect.height
        );
        // The Project tree keeps its width while a map is open, so the map
        // workspace grows the canvas vertically instead of narrowing the tree.
        if width == 1024 {
            assert!(
                rect.width >= 380 && rect.height >= 600 && rect.width * rect.height > 426 * 488,
                "map canvas stays roomy at 1024x768: {}x{} (was 426x488)",
                rect.width,
                rect.height
            );
        } else {
            assert!(
                rect.width >= 1240 && rect.height >= 910 && rect.width * rect.height > 1322 * 800,
                "map canvas stays roomy at 1920x1080: {}x{} (was 1322x800)",
                rect.width,
                rect.height
            );
        }
        let dock = app.h.app().dock;
        let problems_id = crate::shell::dock::PROBLEMS_ID;
        assert_eq!(
            app.h.ui()[dock].panel_state(problems_id),
            Some(bevel::DockPanelState::AutoHidden),
            "map workspace collapses the bottom dock to its auto-hide strip"
        );
        assert!(
            app.h.ui()[dock].auto_hide_rect(problems_id).is_some(),
            "the collapsed Problems dock keeps an edge tab"
        );
        save_app_screenshot(&mut app.h, &format!("w2-maps-canvas-{suffix}.png"));
        if !app.h.app().problem_state.view.is_empty() {
            app.h
                .send(Msg::Problems(crate::msg::ProblemsMsg::Preview(0)));
            let _ = app.h.render();
            let _ = app.h.render();
            assert_eq!(
                app.h.ui()[dock].panel_state(problems_id),
                Some(bevel::DockPanelState::Docked),
                "selecting a problem re-docks the hidden Problems dock"
            );
        }
    }
}

fn w2_duplicate_map_name_group(project: &Project) -> Vec<Key> {
    let mut by_name: BTreeMap<String, Vec<Key>> = BTreeMap::new();
    for key in project.map_documents.keys() {
        by_name
            .entry(crate::display::map_name(project, key))
            .or_default()
            .push(key.clone());
    }
    by_name
        .into_values()
        .find(|keys| keys.len() >= 2)
        .unwrap_or_default()
}

#[test]
fn w2_map_tabs_with_same_display_name_are_distinguishable_in_tabs_and_go_to() {
    let Some(mut app) = ux_open_width(1100, 720, "w2-tabs") else {
        eprintln!("skipping w2_map_tabs_with_same_display_name: test data is missing");
        return;
    };
    let project = app.project.clone();
    let group = w2_duplicate_map_name_group(&project);
    assert!(
        group.len() >= 2,
        "test project has maps with the same display name"
    );
    let keys = &group[..2];
    for key in keys {
        m47_v1_open_map(&mut app.h, key);
    }
    w2_settle_thumbs(&mut app.h);
    let _ = app.h.render();
    let _ = app.h.render();
    let panels: Vec<_> = keys
        .iter()
        .map(|key| {
            let doc = DocKey::Map(key.clone());
            app.h
                .app()
                .documents
                .iter()
                .find(|document| document.key == doc)
                .expect("map document open")
                .panel
        })
        .collect();
    let titles: Vec<String> = panels
        .iter()
        .map(|panel| app.h.ui()[*panel].title().to_owned())
        .collect();
    let base = crate::display::map_name(&project, &keys[0]);
    assert_ne!(
        titles[0], titles[1],
        "same-name map tabs differ: {titles:?}"
    );
    for (key, title) in keys.iter().zip(titles.iter()) {
        let disambiguator = crate::display::map_disambiguator(&project, key);
        assert_eq!(
            title,
            &format!("{base} ({disambiguator})"),
            "map tab shows its name plus disambiguator"
        );
    }
    let expected = crate::documents::document_titles(
        Some(&project),
        &[DocKey::Map(keys[0].clone()), DocKey::Map(keys[1].clone())],
    );
    assert_eq!(expected, titles);
    // The unified search keeps same-name maps apart through its detail column.
    let _ = &titles;
    app.h.send(Msg::Menu(MenuMsg::GoTo));
    let _ = app.h.render();
    let entries: Vec<(String, String)> = keys
        .iter()
        .map(|key| {
            let doc = DocKey::Map(key.clone());
            let entry = app
                .h
                .app()
                .search_state
                .entries
                .iter()
                .find(|entry| entry.doc.as_ref() == Some(&doc))
                .expect("map entry in search");
            (entry.text.clone(), entry.detail.clone())
        })
        .collect();
    assert_ne!(
        entries[0], entries[1],
        "same-name maps differ in search: {entries:?}"
    );
}

#[test]
fn w2_map_resize_confirmation_and_tab_screenshots_at_both_sizes() {
    for (width, height, suffix) in [(1024u32, 768u32, "1024"), (1920, 1080, "1080")] {
        let Some(mut app) = ux_open_width(width, height, &format!("w2-resize-{suffix}")) else {
            eprintln!("skipping w2_map_resize_confirmation: test data is missing");
            return;
        };
        let project = app.project.clone();
        let key = find_town_map(&project)
            .or_else(|| find_map_with_ground(&project))
            .or_else(|| project.map_documents.keys().next().cloned())
            .expect("a map");
        let doc = m47_v1_open_map(&mut app.h, &key);
        w2_settle_thumbs(&mut app.h);
        let (width_spin, height_spin) = {
            let props = app.h.app().properties_dock.as_ref().expect("properties");
            let size = props.size.as_ref().expect("size widgets");
            (size.width, size.height)
        };
        app.h.ui()[width_spin].set_value(2);
        app.h.ui()[height_spin].set_value(2);
        app.h
            .send(Msg::Map(MapMsg::ResizeRequest { doc: doc.clone() }));
        let _ = app.h.render();
        let _ = app.h.render();
        let dialog_form = app
            .h
            .app()
            .map_resize_dialog
            .expect("resize confirmation dialog opens");
        let client = app
            .h
            .form_client_rect(dialog_form)
            .expect("dialog client rect");
        for caption in ["Resize", "Cancel"] {
            let button = app
                .h
                .widgets::<Button<Msg>>()
                .into_iter()
                .find(|button| {
                    app.h.ui()[*button].caption().replace('&', "") == caption
                        && app.h.widget_rect(*button).is_some_and(|rect| {
                            rect.x >= client.x
                                && rect.y >= client.y
                                && rect.right() <= client.right()
                                && rect.bottom() <= client.bottom()
                        })
                })
                .unwrap_or_else(|| panic!("{caption} button fully inside the dialog client area"));
            let rect = app.h.widget_rect(button).expect("button rect");
            assert!(
                rect.x >= client.x
                    && rect.y >= client.y
                    && rect.right() <= client.right()
                    && rect.bottom() <= client.bottom(),
                "{caption} button inside dialog client at {width}x{height}: {rect:?} in {client:?}"
            );
        }
        save_app_screenshot(&mut app.h, &format!("w2-maps-resize-{suffix}.png"));
        app.h.press_key(InputKey::Escape, Modifiers::NONE);
        let _ = app.h.render();
        let group = w2_duplicate_map_name_group(&project);
        if group.len() >= 2 {
            for key in &group[..2] {
                m47_v1_open_map(&mut app.h, key);
            }
            w2_settle_thumbs(&mut app.h);
            let _ = app.h.render();
            let _ = app.h.render();
            save_app_screenshot(&mut app.h, &format!("w2-maps-tabs-{suffix}.png"));
        }
    }
}

#[test]
fn w3_map_keys_review_screenshots() {
    for (width, height, suffix) in [(1024u32, 768u32, "1024"), (1920, 1080, "1080")] {
        let Some(mut app) = ux_open_width(width, height, &format!("keys-{suffix}")) else {
            eprintln!("skipping w3_map_keys_review_screenshots: test data is missing");
            return;
        };
        let project = app.project.clone();
        let schema = project.map_schema().expect("maps schema").clone();
        let map_schema = schema.map.as_ref().expect("map schema");
        let h = &mut app.h;
        let map_key = find_town_map(&project)
            .or_else(|| find_map_with_ground(&project))
            .unwrap_or_else(|| project.map_documents.keys().next().cloned().expect("map"));
        let doc = m47_v1_open_map(h, &map_key);
        w2_settle_thumbs(h);
        let ground_key = map_schema
            .graphic_layers
            .first()
            .map(|layer| layer.key.clone())
            .expect("ground layer");
        ux_send_map_edit(
            h,
            &doc,
            MapEditMsg::SetActiveLayer(LayerId::Graphic(ground_key.clone())),
        );
        w2_settle_thumbs(h);
        let _ = h.render();

        let layers_canvas = ux_map_doc(h, &doc)
            .layers_ui
            .as_ref()
            .expect("layer list")
            .canvas;
        h.ui().set_keyboard_cues(bevel::KeyboardCues::Always);
        h.ui().focus(layers_canvas);
        h.press_key(InputKey::Down, Modifiers::NONE);
        let _ = h.render();
        save_app_screenshot(h, &format!("w3-map-keys-layers-{suffix}.png"));

        ux_send_map_edit(
            h,
            &doc,
            MapEditMsg::SetActiveLayer(LayerId::Graphic(ground_key)),
        );
        w2_settle_thumbs(h);
        let _ = h.render();
        let palette_canvas = h
            .app()
            .palette_dock
            .as_ref()
            .and_then(|palette| palette.canvas)
            .expect("palette canvas");
        h.ui().focus(palette_canvas);
        h.press_key(InputKey::Right, Modifiers::NONE);
        h.press_key(InputKey::Down, Modifiers::NONE);
        let _ = h.render();
        save_app_screenshot(h, &format!("w3-map-keys-palette-{suffix}.png"));

        h.send(Msg::View(crate::msg::ViewMsg::OpenBrushShapeEditor));
        let _ = h.render();
        let _ = h.render();
        save_app_screenshot(h, &format!("w3-map-keys-brush-shape-{suffix}.png"));
        h.press_key(InputKey::Escape, Modifiers::NONE);
        let _ = h.render();

        h.ui().focus(palette_canvas);
        let _ = h.render();
        h.press_key(InputKey::Char('g'), Modifiers::NONE);
        let _ = h.render();
        save_app_screenshot(h, &format!("w3-map-keys-tool-status-{suffix}.png"));
    }
}

// ---------------------------------------------------------------------------
// r2-maps: before/after review screenshots (item 5 and item 6)
// ---------------------------------------------------------------------------

#[test]
#[ignore = "r2-maps review screenshots; set R2_MAPS_SHOT_PREFIX=before|after"]
fn r2_maps_review_screenshots() {
    let prefix = std::env::var("R2_MAPS_SHOT_PREFIX").unwrap_or_else(|_| "after".to_owned());
    for (width, height, suffix) in [(1024u32, 768u32, "1024"), (1920, 1080, "1080")] {
        let Some(mut app) = ux_open_width(width, height, &format!("r2-{prefix}-{suffix}")) else {
            eprintln!("skipping r2_maps_review_screenshots: test data is missing");
            return;
        };
        let project = app.project.clone();
        let schema = project.map_schema().expect("maps schema").clone();
        let h = &mut app.h;
        let map_key = find_town_map(&project)
            .or_else(|| find_map_with_ground(&project))
            .or_else(|| project.map_documents.keys().next().cloned())
            .expect("a map");
        let doc = m47_v1_open_map(h, &map_key);
        w2_settle_thumbs(h);
        let ground = schema
            .map
            .as_ref()
            .and_then(|map| map.graphic_layers.first())
            .map(|layer| layer.key.clone())
            .expect("ground layer");
        ux_send_map_edit(
            h,
            &doc,
            MapEditMsg::SetActiveLayer(LayerId::Graphic(ground.clone())),
        );
        let center = ux_map_doc(h, &doc).center;
        ux_center(h, &doc, center);
        let _ = h.render();
        save_app_screenshot(h, &format!("r2-maps-{prefix}-specs-default-{suffix}.png"));

        // Active layer with its eye off: ground is active and hidden.
        ux_send_map_edit(
            h,
            &doc,
            MapEditMsg::ToggleLayerVisibility {
                layer: LayerId::Graphic(ground.clone()),
                visible: false,
            },
        );
        let _ = h.render();
        save_app_screenshot(h, &format!("r2-maps-{prefix}-active-hidden-{suffix}.png"));
        ux_send_map_edit(
            h,
            &doc,
            MapEditMsg::ToggleLayerVisibility {
                layer: LayerId::Graphic(ground.clone()),
                visible: true,
            },
        );

        // Active Specs layer with its eye off stays drawn lightly.
        if let Some(grid_layer) = schema.map.as_ref().and_then(|map| map.grid_layers.first()) {
            let specs_key = grid_layer.key.clone();
            ux_send_map_edit(
                h,
                &doc,
                MapEditMsg::SetActiveLayer(LayerId::Grid(specs_key.clone())),
            );
            ux_send_map_edit(
                h,
                &doc,
                MapEditMsg::ToggleLayerVisibility {
                    layer: LayerId::Grid(specs_key),
                    visible: false,
                },
            );
            let _ = h.render();
            save_app_screenshot(h, &format!("r2-maps-{prefix}-specs-active-{suffix}.png"));
        }

        // Item 6: NPC spawns with no NPC chosen.
        if let Some(npc_layer) = entity_layer_by_role(&schema, "npc_spawn") {
            let layer_key = npc_layer.key.clone();
            ux_send_map_edit(
                h,
                &doc,
                MapEditMsg::SetActiveLayer(LayerId::Entity(layer_key.clone())),
            );
            // Ensure the stamp has no NPC chosen.
            ux_send_map_edit(
                h,
                &doc,
                MapEditMsg::StampRefSet {
                    layer: layer_key.clone(),
                    path: npc_layer
                        .fields
                        .iter()
                        .find(|field| field.reference.is_some())
                        .map(|field| field.name.clone())
                        .expect("spawn reference field"),
                    value: eostudio_core::record::RefValue::None,
                },
            );
            let (point, _) = m47_v1_map_tile_point(h, &doc, center).expect("center tile");
            h.pointer_move(point);
            let _ = h.render();
            let _ = h.render();
            let status = ux_map_doc(h, &doc).status;
            let specials = h.ui()[status]
                .text(map_doc::PANEL_SPECIALS)
                .unwrap_or("")
                .to_owned();
            let main_status = h.app().status;
            let main_message = h.ui()[main_status].text(0).unwrap_or("").to_owned();
            eprintln!(
                "R2MAPS {width}x{height}: cursor={:?} specials={specials:?} main={main_message:?}",
                h.cursor()
            );
            save_app_screenshot(h, &format!("r2-maps-{prefix}-spawn-empty-{suffix}.png"));
        }
    }
}
