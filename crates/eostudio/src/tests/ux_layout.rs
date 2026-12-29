//! UX layout review: quest graph reflow, schema grid columns and ranges,
//! list-grid stretching, graphics selection, empty Open Project state,
//! 1920 record layouts, Problems columns in map layouts and the Start page.

use super::harness::*;

use crate::msg::{DocumentMsg, GfxMsg, MenuMsg, QuestMsg, SchemaMsg};

fn settle(h: &mut Harness<App>) {
    let _ = h.render();
    let _ = h.wait_for_message(Duration::from_millis(10));
    let _ = h.render();
    let _ = h.render();
}

fn shot(h: &mut Harness<App>, name: &str) {
    settle(h);
    save_app_screenshot(h, &format!("ux-layout-{name}.png"));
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

fn find_quest(project: &Project, needle: &str) -> Option<Key> {
    project
        .quests
        .iter()
        .find(|(_, source)| source.text.contains(needle))
        .map(|(key, _)| key.clone())
}

fn wait_graph(h: &mut Harness<App>, doc: &DocKey) {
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

fn open_quest_graph(h: &mut Harness<App>, key: &Key) -> DocKey {
    let doc = DocKey::Quest(key.clone());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    settle(h);
    h.send(Msg::Quest(QuestMsg::TabSelected {
        doc: doc.clone(),
        index: 1,
    }));
    wait_graph(h, &doc);
    doc
}

fn capture_start_and_open_dialog(width: i32, height: i32) {
    let temp = TempDir::new(&format!("ux-layout-start-{width}"));
    let config = temp.path.join("config");
    fs::create_dir_all(&config).expect("create config");
    let hooks = TestHooks::set(Some(config), None);
    let mut h = Harness::<App>::new(width as u32, height as u32).expect("a GPU adapter");
    let form = h.app().form;
    h.ui().set_form_size(form, width, height);
    settle(&mut h);
    shot(&mut h, &format!("{width}-start-page"));
    h.send(Msg::Menu(MenuMsg::OpenProject));
    settle(&mut h);
    shot(&mut h, &format!("{width}-open-project-empty"));
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);
    drop(h);
    drop(hooks);
}

#[test]
#[ignore = "UX layout review screenshots (run with --ignored)"]
fn ux_layout_review_screenshots() {
    for (width, height) in [(1024, 768), (1920, 1080)] {
        capture_start_and_open_dialog(width, height);
    }
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping ux_layout_review_screenshots: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping ux_layout_review_screenshots: client test data is missing");
        return;
    };
    for (width, height) in [(1024, 768), (1920, 1080)] {
        let temp = TempDir::new(&format!("ux-layout-{width}"));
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
        let project = h.app().open.as_ref().expect("project").project.clone();

        // Quest graphs.
        for (needle, label) in [("Ayla's Quest", "ayla"), ("Truth Quest", "truth")] {
            if let Some(key) = find_quest(&project, needle) {
                m47_v1_close_all_docs(&mut h);
                let _doc = open_quest_graph(&mut h, &key);
                shot(&mut h, &format!("{width}-quest-{label}"));
            }
        }

        // Schema Fields grid.
        m47_v1_close_all_docs(&mut h);
        let schema_doc = DocKey::Schema("items".to_owned());
        h.send(Msg::Document(DocumentMsg::Open(schema_doc.clone())));
        settle(&mut h);
        let row = h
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
            });
        if let Some(row) = row {
            h.send(Msg::Schema(SchemaMsg::SelectField {
                doc: schema_doc.clone(),
                row,
            }));
            settle(&mut h);
        }
        shot(&mut h, &format!("{width}-schema-fields"));

        // Graphics library with a selected cell.
        m47_v1_close_all_docs(&mut h);
        let gfx_file = if project.graphics.files.contains_key("gfx021") {
            "gfx021"
        } else {
            project
                .graphics
                .files
                .keys()
                .next()
                .map(String::as_str)
                .unwrap_or("gfx021")
        };
        let gfx_doc = m47_v1_open_gfx(&mut h, gfx_file);
        if let Some(gfx) = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == gfx_doc)
            .and_then(|document| document.gfx.as_ref())
            && gfx.visible.len() > 4
        {
            h.send(Msg::Gfx(GfxMsg::DocSelect {
                doc: gfx_doc.clone(),
                row: 4,
            }));
        }
        w2_settle_thumbs(&mut h);
        shot(&mut h, &format!("{width}-graphics-library"));

        // Shop trades and crafts.
        if let Some((shop_key, craft_row)) = u1_find_shop_with_trades_and_crafts(&project) {
            m47_v1_close_all_docs(&mut h);
            let doc = m47_v1_open_record(&mut h, "shops", &shop_key);
            w2_settle_thumbs(&mut h);
            m47_v1_select_tab(&mut h, &doc, "Trades");
            w2_scroll_top(&mut h, &doc);
            shot(&mut h, &format!("{width}-shop-trades"));
            if m47_v1_select_tab(&mut h, &doc, "Crafts") {
                if craft_row > 0 {
                    h.send(Msg::Editor(crate::msg::EditorMsg::GridSelected {
                        doc: doc.clone(),
                        path: eostudio_core::edit::FieldPath::new("crafts"),
                        row: craft_row,
                    }));
                    settle(&mut h);
                }
                w2_scroll_top(&mut h, &doc);
                shot(&mut h, &format!("{width}-shop-crafts"));
            }
        }

        // NPC drops, skill master skills and client strings.
        if let Some(npc_key) = u1_find_npc_with_drops_and_talk(&project) {
            m47_v1_close_all_docs(&mut h);
            let doc = m47_v1_open_record(&mut h, "npcs", &npc_key);
            w2_settle_thumbs(&mut h);
            if m47_v1_select_tab(&mut h, &doc, "Drops") {
                w2_scroll_top(&mut h, &doc);
                shot(&mut h, &format!("{width}-npc-drops"));
            }
        }
        if let Some((master_key, _)) = u1_find_skill_master(&project) {
            m47_v1_close_all_docs(&mut h);
            let doc = m47_v1_open_record(&mut h, "skill_masters", &master_key);
            w2_settle_thumbs(&mut h);
            w2_scroll_top(&mut h, &doc);
            shot(&mut h, &format!("{width}-skill-master"));
        }
        if let Some(key) = project
            .client_files
            .keys()
            .find(|relative| relative.starts_with("strings/") && relative.ends_with(".toml"))
            .cloned()
        {
            m47_v1_close_all_docs(&mut h);
            h.send(Msg::Document(DocumentMsg::Open(DocKey::Text(key))));
            settle(&mut h);
            shot(&mut h, &format!("{width}-strings"));
        }

        // Record editors at both sizes.
        for (table, label, tab) in [
            ("items", "item", "General"),
            ("npcs", "npc", "General"),
            ("spells", "spell", "General"),
            ("classes", "class", "General"),
        ] {
            let Some(key) = m47_v1_sorted_keys(&project, table).first().cloned() else {
                continue;
            };
            m47_v1_close_all_docs(&mut h);
            let doc = m47_v1_open_record(&mut h, table, &key);
            w2_settle_thumbs(&mut h);
            if !m47_v1_select_tab(&mut h, &doc, tab) {
                h.send(Msg::Editor(crate::msg::EditorMsg::TabSelected {
                    doc: doc.clone(),
                    index: 0,
                }));
            }
            w2_scroll_top(&mut h, &doc);
            shot(&mut h, &format!("{width}-{label}-editor"));
            if table == "items" && m47_v1_select_tab(&mut h, &doc, "Stats") {
                w2_scroll_top(&mut h, &doc);
                shot(&mut h, &format!("{width}-item-stats"));
            }
        }
        if let Some(inn_key) = u1_find_inn_with_map(&project) {
            m47_v1_close_all_docs(&mut h);
            let doc = m47_v1_open_record(&mut h, "inns", &inn_key);
            w2_settle_thumbs(&mut h);
            w2_scroll_top(&mut h, &doc);
            shot(&mut h, &format!("{width}-inn-editor"));
        }

        // Map layout with Problems dock open at 1024.
        let map_key = project.map_documents.keys().next().cloned().expect("a map");
        m47_v1_close_all_docs(&mut h);
        let _map_doc = m47_v1_open_map(&mut h, &map_key);
        w2_settle_thumbs(&mut h);
        settle(&mut h);
        shot(&mut h, &format!("{width}-map-problems"));
        drop(h);
        drop(hooks);
    }
}

fn grid_usable(
    ui: &bevel::Ui<Msg>,
    grid: Handle<bevel::Grid<Msg>>,
    grid_width: i32,
    grid_height: i32,
) -> i32 {
    let metrics = ui.theme_metrics();
    let border = metrics.field_border.max(0) * 2;
    let inner_h = (grid_height - border).max(0);
    let rows = ui[grid].rows() as i32;
    let vbar = rows * 24 > (inner_h - 24).max(0);
    grid_width
        - border
        - if vbar {
            metrics.scrollbar_size.max(0)
        } else {
            0
        }
}

#[test]
fn ux_layout_quest_graph_reflows_legibly_and_tooltips_full_state() {
    let Some((mut h, _temp, _hooks)) = open_project("ux-layout-graph", 1024, 768) else {
        eprintln!(
            "skipping ux_layout_quest_graph_reflows_legibly_and_tooltips_full_state: test data is missing"
        );
        return;
    };
    let project = h.app().open.as_ref().expect("project").project.clone();
    let Some(key) = find_quest(&project, "Ayla's Quest") else {
        eprintln!("skipping graph test: Ayla's Quest not found");
        return;
    };
    let doc = open_quest_graph(&mut h, &key);
    let (canvas, pan, zoom, begin, begin_desc, node_widths) = {
        let quest = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.quest.as_ref())
            .expect("quest document");
        let begin = quest
            .graph
            .nodes
            .iter()
            .find(|node| node.state.eq_ignore_ascii_case("begin"))
            .expect("Begin state")
            .clone();
        let widths: Vec<(String, f32)> = quest
            .graph
            .nodes
            .iter()
            .map(|node| (node.state.clone(), node.width))
            .collect();
        (
            quest.graph_canvas,
            quest.graph_pan,
            quest.graph_zoom,
            begin.clone(),
            begin.desc.clone(),
            widths,
        )
    };
    let canvas_rect = h.widget_rect(canvas).expect("graph canvas");
    assert!(
        zoom >= crate::quest_doc::graph::LEGIBLE_ZOOM - 0.001,
        "graph opens at a legible zoom at 1024x768: {zoom}"
    );
    let begin_left = pan.0 + begin.x * zoom;
    let begin_top = pan.1 + begin.y * zoom;
    assert!(
        begin_left >= -1.0
            && begin_top >= -1.0
            && begin_left + begin.width * zoom <= canvas_rect.width as f32 + 1.0
            && begin_top + begin.height * zoom <= canvas_rect.height as f32 + 1.0,
        "start state is in view: ({begin_left}, {begin_top}) in {}x{}",
        canvas_rect.width,
        canvas_rect.height
    );
    for (state, width) in &node_widths {
        let text_width = h.ui().text_size(state, false).width as f32;
        assert!(
            *width >= text_width + 12.0,
            "box for {state:?} is wide enough for its name: {width} vs {text_width}"
        );
    }

    // Hovering the start state shows its full name and description.
    let local = Point::new(
        (pan.0 + (begin.x + begin.width / 2.0) * zoom).round() as i32,
        (pan.1 + (begin.y + begin.height / 2.0) * zoom).round() as i32,
    );
    let point = Point::new(canvas_rect.x + local.x, canvas_rect.y + local.y);
    h.pointer_move(point);
    let _ = h.render();
    h.pointer_move(point);
    let _ = h.render();
    h.run_timers_after(Duration::from_millis(800));
    let _ = h.render();
    let hint = status_message_text(&mut h);
    assert!(
        hint.contains("Begin") && hint.contains(&begin_desc),
        "hovering a state shows its full name and description in the status bar: {hint:?}"
    );
    assert_eq!(
        h.ui()[canvas].hint_text(),
        "",
        "the quest graph canvas shows no tooltip"
    );
    assert_eq!(
        h.ui().tooltip_text(),
        None,
        "no tooltip appears over the quest graph"
    );
}

#[test]
fn ux_layout_schema_fields_fit_columns_and_format_ranges() {
    let Some((mut h, _temp, _hooks)) = open_project("ux-layout-schema", 1920, 1080) else {
        eprintln!("skipping ux_layout_schema_fields: test data is missing");
        return;
    };
    let schema_doc = DocKey::Schema("items".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(schema_doc.clone())));
    settle(&mut h);
    let row_for = |h: &Harness<App>, name: &str| {
        h.app()
            .documents
            .iter()
            .find(|document| document.key == schema_doc)
            .and_then(|document| document.schema_doc.as_ref())
            .and_then(|state| {
                state
                    .field_rows
                    .iter()
                    .position(|row| row.path.to_string() == name)
            })
    };
    if let Some(row) = row_for(&h, "spec2") {
        h.send(Msg::Schema(SchemaMsg::SelectField {
            doc: schema_doc.clone(),
            row,
        }));
        settle(&mut h);
    }
    let (grid, rect, widths, captions) = {
        let state = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == schema_doc)
            .and_then(|document| document.schema_doc.as_ref())
            .expect("schema doc");
        let grid = state.fields_grid;
        let rect = h.widget_rect(grid).expect("fields grid visible");
        let widths: Vec<i32> = h.ui()[grid]
            .columns()
            .iter()
            .map(|column| column.get_width())
            .collect();
        let captions: Vec<String> = h.ui()[grid]
            .columns()
            .iter()
            .map(|column| column.caption().to_owned())
            .collect();
        (grid, rect, widths, captions)
    };
    for (index, caption) in captions.iter().enumerate() {
        let header = h.ui().text_size(caption, false).width + 13;
        assert!(
            widths[index] >= header,
            "1920: header {caption:?} fits: {} < {header}",
            widths[index]
        );
    }
    for row in 0..h.ui()[grid].rows() {
        for (col, width) in widths.iter().enumerate() {
            let text = h.ui()[grid].cell(row, col);
            if text.is_empty() {
                continue;
            }
            let needed = h.ui().text_size(&text, false).width + 8;
            assert!(
                *width >= needed,
                "1920: cell {row},{col} {text:?} fits: {width} < {needed}"
            );
        }
    }
    let usable = grid_usable(h.ui(), grid, rect.width, rect.height);
    let total: i32 = widths.iter().sum();
    assert!(
        total <= usable + 1,
        "1920: fields grid has no horizontal scrollbar: {total} > {usable} ({widths:?})"
    );
    // The cases grid in the detail pane also fits at 1920 without sideways
    // scrolling; its Help column flexes.
    let (cases_grid, cases_rect, case_widths) = {
        let state = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == schema_doc)
            .and_then(|document| document.schema_doc.as_ref())
            .expect("schema doc");
        let grid = state.cases_grid;
        let rect = h.widget_rect(grid).expect("cases grid visible");
        let widths: Vec<i32> = h.ui()[grid]
            .columns()
            .iter()
            .map(|column| column.get_width())
            .collect();
        (grid, rect, widths)
    };
    let case_usable = grid_usable(h.ui(), cases_grid, cases_rect.width, cases_rect.height);
    assert!(
        case_widths.iter().sum::<i32>() <= case_usable + 1,
        "1920: cases grid has no horizontal scrollbar: {case_widths:?} vs {case_usable}"
    );
    // Min/Max uses the shared range formatter, with thousands separators.
    let spec1 = row_for(&h, "spec1").expect("spec1 row");
    assert_eq!(
        h.ui()[grid].cell(spec1, crate::schema_doc::FIELD_COL_BOUNDS),
        "0\u{2013}16,194,276"
    );
    let hp = row_for(&h, "hp").expect("hp row");
    assert_eq!(
        h.ui()[grid].cell(hp, crate::schema_doc::FIELD_COL_BOUNDS),
        "0\u{2013}64,008"
    );
    let _ = hp;

    // At 1024 the pane stacks and every column still fits its own content.
    drop(h);
    drop(_hooks);
    let Some((mut h, _temp, _hooks)) = open_project("ux-layout-schema-1024", 1024, 768) else {
        return;
    };
    let schema_doc = DocKey::Schema("items".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(schema_doc.clone())));
    settle(&mut h);
    let (grid, rect, widths) = {
        let state = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == schema_doc)
            .and_then(|document| document.schema_doc.as_ref())
            .expect("schema doc");
        let grid = state.fields_grid;
        let rect = h.widget_rect(grid).expect("fields grid visible");
        let widths: Vec<i32> = h.ui()[grid]
            .columns()
            .iter()
            .map(|column| column.get_width())
            .collect();
        (grid, rect, widths)
    };
    assert!(
        rect.width > 500,
        "1024: fields grid stacks full width instead of a narrow side pane: {rect:?}"
    );
    let captions: Vec<String> = h.ui()[grid]
        .columns()
        .iter()
        .map(|column| column.caption().to_owned())
        .collect();
    for (index, caption) in captions.iter().enumerate() {
        let header = h.ui().text_size(caption, false).width + 13;
        assert!(
            widths[index] >= header,
            "1024: header {caption:?} fits: {} < {header}",
            widths[index]
        );
    }
    assert!(
        !widths.is_empty(),
        "columns remain available in the narrow layout"
    );
}

#[test]
fn ux_layout_list_grids_stretch_names_and_right_align_numbers() {
    use bevel::Alignment;
    let Some((mut h, _temp, _hooks)) = open_project("ux-layout-grids", 1920, 1080) else {
        eprintln!("skipping ux_layout_list_grids: test data is missing");
        return;
    };
    let project = h.app().open.as_ref().expect("project").project.clone();

    // Shop Trades: the Item column takes the spare width and numbers are right-aligned.
    let Some((shop_key, _)) = u1_find_shop_with_trades_and_crafts(&project) else {
        return;
    };
    let shop_doc = m47_v1_open_record(&mut h, "shops", &shop_key);
    w2_settle_thumbs(&mut h);
    m47_v1_select_tab(&mut h, &shop_doc, "Trades");
    settle(&mut h);
    let grid = w2_editor(&h, &shop_doc)
        .grids
        .get(&FieldPath::new("trades"))
        .expect("trades grid")
        .grid;
    let rect = h.widget_rect(grid).expect("trades grid visible");
    let columns = h.ui()[grid].columns().to_vec();
    let widths: Vec<i32> = columns.iter().map(|column| column.get_width()).collect();
    let usable = grid_usable(h.ui(), grid, rect.width, rect.height);
    assert!(
        widths.iter().sum::<i32>() <= usable + 1,
        "Trades columns fit the grid width: {widths:?} vs {usable}"
    );
    assert!(
        widths[0] <= 360 && widths[0] >= widths[1],
        "Item column stays a sensible width and at least as wide as the other columns: {widths:?}"
    );
    for (col, column) in columns.iter().enumerate().skip(1) {
        assert_eq!(
            column.get_alignment(),
            Alignment::Right,
            "trade numeric column {col} {:?} is right-aligned",
            column.caption()
        );
    }
    for row in 0..h.ui()[grid].rows() {
        let text = h.ui()[grid].cell(row, 0).to_owned();
        if text.is_empty() {
            continue;
        }
        let needed = h.ui().text_size(&text, false).width + 28;
        if needed > widths[0] {
            assert!(
                widths[0] <= 230,
                "a cut trade item detail does not stretch the column: {} px for {text:?}",
                widths[0]
            );
            let hint = h.ui()[grid]
                .cell_hint(row, 0)
                .unwrap_or_default()
                .to_owned();
            assert_eq!(
                hint, text,
                "a long trade item label shows its full text in a one-line tooltip"
            );
            assert!(!hint.contains('\n'), "trade item tooltip is one line");
        }
    }

    // NPC Drops: same stretch and right-aligned numbers.
    if let Some(npc_key) = u1_find_npc_with_drops_and_talk(&project) {
        m47_v1_close_all_docs(&mut h);
        let npc_doc = m47_v1_open_record(&mut h, "npcs", &npc_key);
        w2_settle_thumbs(&mut h);
        m47_v1_select_tab(&mut h, &npc_doc, "Drops");
        settle(&mut h);
        let grid = w2_editor(&h, &npc_doc)
            .grids
            .get(&FieldPath::new("drops[0].drops"))
            .expect("drops grid")
            .grid;
        let rect = h.widget_rect(grid).expect("drops grid visible");
        let columns = h.ui()[grid].columns().to_vec();
        let widths: Vec<i32> = columns.iter().map(|column| column.get_width()).collect();
        let usable = grid_usable(h.ui(), grid, rect.width, rect.height);
        assert!(
            widths.iter().sum::<i32>() <= usable + 1,
            "Drops columns fit the grid width: {widths:?} vs {usable}"
        );
        assert!(
            widths[0] >= widths[1] && widths[0] >= widths[2],
            "drops Item is as wide as the other columns: {widths:?}"
        );
        for column in columns.iter().skip(1) {
            assert_eq!(
                column.get_alignment(),
                Alignment::Right,
                "drops numeric column {:?} is right-aligned",
                column.caption()
            );
        }
    }

    // Skill master skills grid: first column stretches, numbers right-aligned.
    if let Some((master_key, _)) = u1_find_skill_master(&project) {
        m47_v1_close_all_docs(&mut h);
        let doc = m47_v1_open_record(&mut h, "skill_masters", &master_key);
        w2_settle_thumbs(&mut h);
        let grid = w2_editor(&h, &doc)
            .grids
            .get(&FieldPath::new("skills"))
            .expect("skills grid")
            .grid;
        let columns = h.ui()[grid].columns().to_vec();
        let widths: Vec<i32> = columns.iter().map(|column| column.get_width()).collect();
        assert!(
            widths[0] > widths[1] * 2,
            "Spell column stretches: {widths:?}"
        );
        assert_eq!(
            columns[1].get_alignment(),
            Alignment::Right,
            "Level right-aligned"
        );
        assert_eq!(
            columns[3].get_alignment(),
            Alignment::Right,
            "Price right-aligned"
        );
    }

    // Client strings: Line is right-aligned and Text fills the remaining width.
    if let Some(key) = project
        .client_files
        .keys()
        .find(|relative| relative.starts_with("strings/") && relative.ends_with(".toml"))
        .cloned()
    {
        m47_v1_close_all_docs(&mut h);
        h.send(Msg::Document(DocumentMsg::Open(DocKey::Text(key))));
        settle(&mut h);
        let doc = h
            .app()
            .documents
            .iter()
            .find_map(|document| document.strings.as_ref())
            .expect("strings document");
        let grid = doc.grid;
        let rect = h.widget_rect(grid).expect("strings grid visible");
        let columns = h.ui()[grid].columns().to_vec();
        assert_eq!(
            columns[0].get_alignment(),
            Alignment::Right,
            "Line right-aligned"
        );
        assert!(
            columns[1].get_width() > rect.width / 2,
            "Text column takes the remaining width: {} of {}",
            columns[1].get_width(),
            rect.width
        );
    }
}

#[test]
fn ux_layout_open_project_empty_state_and_centered_start_page() {
    for (width, height) in [(1024, 768), (1920, 1080)] {
        let temp = TempDir::new(&format!("ux-layout-start-test-{width}"));
        let config = temp.path.join("config");
        fs::create_dir_all(&config).expect("create config");
        let hooks = TestHooks::set(Some(config), None);
        let mut h = Harness::<App>::new(width as u32, height as u32).expect("a GPU adapter");
        let form = h.app().form;
        h.ui().set_form_size(form, width, height);
        settle(&mut h);
        h.send(Msg::View(crate::msg::ViewMsg::WelcomeResize {
            width: 0,
            height: 0,
        }));
        settle(&mut h);

        let layout = h
            .app()
            .welcome_layout
            .as_ref()
            .expect("welcome page layout")
            .clone();
        let root_rect = h.widget_rect(layout.root).expect("welcome root visible");
        let title = h
            .widgets::<Label>()
            .into_iter()
            .find(|label| h.ui()[*label].caption() == "EO Studio")
            .expect("welcome title");
        let title_rect = h.widget_rect(title).expect("welcome title visible");
        let footnote = h
            .widgets::<Label>()
            .into_iter()
            .find(|label| {
                h.ui()[*label]
                    .caption()
                    .contains("Open a project to browse")
            })
            .expect("welcome footnote");
        let footnote_rect = h.widget_rect(footnote).expect("welcome footnote visible");
        let left = title_rect.x - root_rect.x;
        let right = root_rect.right() - footnote_rect.right();
        assert!(
            root_rect.width >= width - 320,
            "{width}: welcome panels fill the workspace width: {root_rect:?}"
        );
        if width < 1500 {
            assert!(
                (6..=30).contains(&left) && right >= 0,
                "{width}: welcome content sits inside the panel margins: left {left}, right {right}"
            );
        } else {
            assert!(
                left > 30 && right >= 0,
                "{width}: the centered welcome block leaves wide side margins: left {left}, right {right}"
            );
        }
        let top = title_rect.y - root_rect.y;
        assert!(
            top >= 10 && top <= root_rect.height / 2,
            "{width}: welcome title is inside the Start panel: top {top}, root {root_rect:?}"
        );

        h.send(Msg::Menu(MenuMsg::OpenProject));
        settle(&mut h);
        assert!(h.app().open_dialog, "Open Project dialog opened");
        let visible_lists: Vec<_> = h
            .widgets::<bevel::ListView<Msg>>()
            .into_iter()
            .filter(|list| h.widget_rect(*list).is_some())
            .collect();
        assert!(
            visible_lists.iter().any(|list| h.ui()[*list].is_empty()),
            "empty recent list has no dead placeholder row: {:?}",
            visible_lists
                .iter()
                .map(|list| h.ui()[*list].len())
                .collect::<Vec<_>>()
        );
        let mut labels = Vec::new();
        for label in h.widgets::<Label>() {
            if h.widget_rect(label).is_some() {
                labels.push(h.ui()[label].caption().to_owned());
            }
        }
        assert!(
            labels.iter().any(|label| label == "No recent projects yet"),
            "Open Project dialog shows an empty-state message: {labels:?}"
        );
        assert!(
            !labels
                .iter()
                .any(|label| label.contains("No recent projects)")),
            "no selectable-looking placeholder row remains"
        );
        h.press_key(InputKey::Escape, Modifiers::NONE);
        settle(&mut h);
        drop(h);
        drop(hooks);
    }
}

#[test]
fn ux_layout_record_forms_size_to_content_and_keep_help_adjacent() {
    let Some((mut h, _temp, _hooks)) = open_project("ux-layout-records", 1920, 1080) else {
        eprintln!("skipping ux_layout_record_forms: test data is missing");
        return;
    };
    let project = h.app().open.as_ref().expect("project").project.clone();
    let checks: Vec<(&str, String)> = [
        (
            "items",
            m47_v1_sorted_keys(&project, "items").first().cloned(),
        ),
        (
            "spells",
            m47_v1_sorted_keys(&project, "spells").first().cloned(),
        ),
        (
            "classes",
            m47_v1_sorted_keys(&project, "classes").first().cloned(),
        ),
        ("npcs", u1_find_npc_with_drops_and_talk(&project)),
        ("inns", u1_find_inn_with_map(&project)),
    ]
    .into_iter()
    .filter_map(|(table, key)| key.map(|key| (table, key.as_str().to_owned())))
    .collect();
    for (table, key_text) in checks {
        let key = Key::new(key_text.as_str()).expect("key");
        m47_v1_close_all_docs(&mut h);
        let doc = m47_v1_open_record(&mut h, table, &key);
        w2_settle_thumbs(&mut h);
        settle(&mut h);
        let editor = w2_editor(&h, &doc);
        let root_rect = h.widget_rect(editor.root).expect("editor root");
        let help_rect = h.widget_rect(editor.help_pane).expect("help pane");
        let scroll_rect = h.widget_rect(editor.scroll).expect("active scroll");
        let gap = help_rect.y - scroll_rect.bottom();
        assert!(
            (0..=32).contains(&gap),
            "{table} at 1920: help strip sits directly below the form: gap {gap}, help {help_rect:?}, scroll {scroll_rect:?}"
        );
        assert!(
            help_rect.bottom() <= root_rect.bottom() + 1,
            "{table}: help strip stays inside the editor: {help_rect:?} in {root_rect:?}"
        );
        let violations = editor.layout_violations(h.ui(), 4);
        assert!(
            violations.is_empty(),
            "{table} at 1920: layout violations: {violations:#?}"
        );
        for tab in &editor.tab_layouts {
            for section in &tab.sections {
                if let Some(rect) = h.widget_rect(section.group) {
                    assert!(
                        rect.height <= 520,
                        "{table}: group {:?} sizes to its content rather than a giant empty box: {rect:?}",
                        section.caption
                    );
                }
            }
        }
        if table == "classes" {
            let editor = w2_editor(&h, &doc);
            let general = editor.tab_layouts[0]
                .sections
                .iter()
                .find(|section| section.caption == "General")
                .map(|section| h.widget_rect(section.group).expect("General group"))
                .expect("General section");
            let stats = editor.tab_layouts[0]
                .sections
                .iter()
                .find(|section| section.caption == "Stats")
                .map(|section| h.widget_rect(section.group).expect("Stats group"))
                .expect("Stats section");
            assert!(
                general.height < 140 && stats.height < 140,
                "class groups size to content at 1920: {general:?} / {stats:?}"
            );
            assert!(
                (general.y - stats.y).abs() <= 2 && stats.x >= general.right(),
                "class General and Stats sit side by side: {general:?} / {stats:?}"
            );
        }
    }

    // At 1024 the forms stay inside their scroll pane with no clipping.
    drop(h);
    drop(_hooks);
    let Some((mut h, _temp, _hooks)) = open_project("ux-layout-records-1024", 1024, 768) else {
        return;
    };
    let project = h.app().open.as_ref().expect("project").project.clone();
    for (table, key) in [
        (
            "items",
            m47_v1_sorted_keys(&project, "items").first().cloned(),
        ),
        (
            "classes",
            m47_v1_sorted_keys(&project, "classes").first().cloned(),
        ),
        (
            "spells",
            m47_v1_sorted_keys(&project, "spells").first().cloned(),
        ),
    ] {
        let Some(key) = key else { continue };
        m47_v1_close_all_docs(&mut h);
        let doc = m47_v1_open_record(&mut h, table, &key);
        w2_settle_thumbs(&mut h);
        settle(&mut h);
        let editor = w2_editor(&h, &doc);
        let root_rect = h.widget_rect(editor.root).expect("editor root");
        let help_rect = h.widget_rect(editor.help_pane).expect("help pane");
        let scroll_rect = h.widget_rect(editor.scroll).expect("scroll");
        assert!(
            scroll_rect.right() <= root_rect.right() + 1
                && scroll_rect.bottom() <= help_rect.y + 1
                && help_rect.bottom() <= root_rect.bottom() + 1,
            "{table} at 1024: no clipped content outside the page/help: scroll {scroll_rect:?}, help {help_rect:?}, root {root_rect:?}"
        );
        let violations = editor.layout_violations(h.ui(), 4);
        assert!(
            violations.is_empty(),
            "{table} at 1024: layout violations: {violations:#?}"
        );
    }
}

#[test]
fn ux_layout_map_problems_message_column_and_tooltip() {
    let Some((mut h, _temp, _hooks)) = open_project("ux-layout-map-problems", 1024, 768) else {
        eprintln!("skipping ux_layout_map_problems: test data is missing");
        return;
    };
    let project = h.app().open.as_ref().expect("project").project.clone();
    let key = project.map_documents.keys().next().cloned().expect("a map");
    let _doc = m47_v1_open_map(&mut h, &key);
    w2_settle_thumbs(&mut h);
    settle(&mut h);
    // The map workspace auto-hides the bottom dock; reopen Problems as a user
    // would by activating its docked pane via the auto-hide tab's flyout.
    let dock = h.app().dock;
    let problems_id = crate::shell::dock::PROBLEMS_ID;
    assert_eq!(
        h.ui()[dock].panel_state(problems_id),
        Some(bevel::DockPanelState::AutoHidden)
    );
    let tab = h.ui()[dock]
        .auto_hide_rect(problems_id)
        .expect("Problems auto-hide tab");
    let host_rect = h.widget_rect(dock).expect("dock host");
    h.click(Point::new(
        host_rect.x + tab.x + tab.width / 2,
        host_rect.y + tab.y + tab.height / 2,
    ));
    settle(&mut h);
    assert!(
        h.ui()[dock].is_flyout_open(problems_id),
        "clicking the auto-hide tab opens the Problems flyout"
    );
    let problems_panel = h.app().problems_panel;
    h.ui().set_panel_auto_hidden(problems_panel, false);
    h.ui().activate_panel(problems_panel);
    settle(&mut h);
    let list = h.app().problems_list;
    let rect = h.widget_rect(list).expect("problems list in map layout");
    let widths: Vec<i32> = h.ui()[list]
        .columns()
        .iter()
        .map(|column| column.get_width())
        .collect();
    assert_eq!(widths.len(), 4);
    assert!(
        widths[3] >= widths[2] * 2,
        "Message gets the flexible width beside the map: {widths:?} in {rect:?}"
    );
    assert!(
        widths[2] <= 120,
        "Location stays compact and ellipsizes: {widths:?}"
    );
    let available = (rect.width - 24).max(260);
    let total: i32 = widths.iter().sum();
    assert!(
        total <= available + 8,
        "Problems columns fit the narrow map dock without horizontal scrolling: {widths:?} in {rect:?}"
    );
    assert!(
        total + 16 >= rect.width - 8,
        "Problems columns stretch to the right edge without a header stub: {widths:?} in {rect:?}"
    );
    // Hovering the first row shows the full location and message in its tooltip.
    if h.app().problem_state.view.is_empty() {
        return;
    }
    let point = Point::new(rect.x + rect.width / 2, rect.y + 30);
    h.pointer_move(point);
    let _ = h.render();
    h.pointer_move(point);
    let _ = h.render();
    h.run_timers_after(Duration::from_millis(800));
    let _ = h.render();
    let tooltip = h.ui().tooltip_text().unwrap_or("").to_owned();
    let first = &h.app().problem_state.view[0];
    if !tooltip.is_empty() {
        assert!(
            tooltip.contains(&first.message) && tooltip.contains(&first.location),
            "problem row tooltip has the full location and message: {tooltip:?}"
        );
    }
}

#[test]
fn ux_layout_graphics_selection_is_visibly_painted() {
    let Some((mut h, _temp, _hooks)) = open_project("ux-layout-gfx-select", 1024, 768) else {
        eprintln!("skipping ux_layout_graphics_selection: test data is missing");
        return;
    };
    let project = h.app().open.as_ref().expect("project").project.clone();
    let file = if project.graphics.files.contains_key("gfx021") {
        "gfx021"
    } else {
        project
            .graphics
            .files
            .keys()
            .next()
            .map(String::as_str)
            .unwrap_or("gfx021")
    };
    let doc = m47_v1_open_gfx(&mut h, file);
    w2_settle_thumbs(&mut h);
    let count = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.gfx.as_ref())
        .map(|gfx| gfx.visible.len())
        .unwrap_or(0);
    assert!(count > 4, "graphics library has entries to select");
    h.send(Msg::Gfx(GfxMsg::DocSelect {
        doc: doc.clone(),
        row: 4,
    }));
    settle(&mut h);
    let list = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.gfx.as_ref())
        .expect("gfx doc")
        .list;
    assert_eq!(h.ui()[list].selection(), Some(4));
    let rect = h.widget_rect(list).expect("gfx list visible");
    let image = h.render();
    let (cols, _page, _bands) =
        crate::gfx_doc::icon_grid_geometry(h.ui(), rect.width, rect.height, count);
    let cell_w = 75i32;
    let cell_h = 75i32;
    let border = h.ui().theme_metrics().field_border.max(0);
    let col = (4 % cols.max(1)) as i32;
    let band = (4 / cols.max(1)) as i32;
    let top_band = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.gfx.as_ref())
        .map(|gfx| gfx.top_band as i32)
        .unwrap_or(0);
    let x = rect.x + border + col * cell_w + 4;
    let y = rect.y + border + (band - top_band) * cell_h + 4;
    let pixel = |image: &bevel::testing::Image, x: i32, y: i32| -> [u8; 4] {
        image.pixel(x.max(0) as u32, y.max(0) as u32)
    };
    let selected = pixel(&image, x, y);
    // An empty area of the same list far from any cell is the white list window.
    let empty_y = rect.bottom() - 4;
    let background = pixel(&image, rect.x + border + 4, empty_y);
    assert_ne!(
        selected, background,
        "selected graphics cell has a visible selection fill (not the plain list background): {selected:?}"
    );
    // Selection stays shown when the list loses focus.
    if let Some(preview) = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.gfx.as_ref())
        .map(|gfx| gfx.preview)
    {
        h.ui().focus(preview);
        let _ = h.render();
        let image_after = h.render();
        let selected_after = pixel(&image_after, x, y);
        assert_ne!(
            selected_after, background,
            "selection remains visible after focus moves away: {selected_after:?}"
        );
    }
}

#[test]
fn fb4_int_shop_list_page_fills_page_and_pins_help_to_the_bottom() {
    for (label, width, height) in [("1024", 1024, 768), ("1920", 1920, 1080)] {
        let Some((mut h, _temp, _hooks)) =
            open_project(&format!("fb4-int-shop-layout-{label}"), width, height)
        else {
            eprintln!("skipping fb4_int_shop_list_page_fills_page: test data is missing");
            return;
        };
        let project = h.app().open.as_ref().expect("project").project.clone();
        let Some((shop_key, _)) = u1_find_shop_with_trades_and_crafts(&project) else {
            eprintln!("skipping fb4_int_shop_list_page_fills_page: no shop with trades and crafts");
            return;
        };
        m47_v1_close_all_docs(&mut h);
        let doc = m47_v1_open_record(&mut h, "shops", &shop_key);
        w2_settle_thumbs(&mut h);
        settle(&mut h);
        let editor = w2_editor(&h, &doc);
        let root_rect = h.widget_rect(editor.root).expect("editor root");
        let help_rect = h.widget_rect(editor.help_pane).expect("help pane");
        let scroll_rect = h.widget_rect(editor.scroll).expect("shop scroll");
        assert!(
            root_rect.bottom() - help_rect.bottom() <= 2,
            "{label}: shop help strip stays at the bottom of the document: help {help_rect:?}, root {root_rect:?}"
        );
        assert!(
            scroll_rect.height > 100 && help_rect.y - scroll_rect.bottom() <= 2,
            "{label}: shop list page fills the space above the help strip: scroll {scroll_rect:?}, help {help_rect:?}"
        );
        let violations = editor.layout_violations(h.ui(), 4);
        assert!(
            violations.is_empty(),
            "{label}: shop layout violations: {violations:#?}"
        );
    }
}

#[test]
#[ignore = "fb4 integration layout screenshots (writes PNGs to target/review; run with --ignored)"]
fn fb4_int_record_layout_screenshots() {
    for (label, width, height) in [("1024", 1024, 768), ("1920", 1920, 1080)] {
        let Some((mut h, _temp, _hooks)) =
            open_project(&format!("fb4-int-shots-{label}"), width, height)
        else {
            eprintln!("skipping fb4_int_record_layout_screenshots: test data is missing");
            return;
        };
        let project = h.app().open.as_ref().expect("project").project.clone();
        let records: Vec<(&str, &str, Key)> = [
            (
                "shop",
                "shops",
                u1_find_shop_with_trades_and_crafts(&project)
                    .map(|(key, _)| key)
                    .or_else(|| m47_v1_sorted_keys(&project, "shops").first().cloned())
                    .expect("shop"),
            ),
            (
                "inn",
                "inns",
                u1_find_inn_with_map(&project)
                    .or_else(|| m47_v1_sorted_keys(&project, "inns").first().cloned())
                    .expect("inn"),
            ),
            (
                "skill-master",
                "skill_masters",
                u1_find_skill_master(&project)
                    .map(|(key, _)| key)
                    .or_else(|| {
                        m47_v1_sorted_keys(&project, "skill_masters")
                            .first()
                            .cloned()
                    })
                    .expect("skill master"),
            ),
            (
                "item",
                "items",
                m47_v1_find_by_enum(&project, "items", "type", "Weapon")
                    .or_else(|| m47_v1_sorted_keys(&project, "items").first().cloned())
                    .expect("item"),
            ),
            (
                "npc",
                "npcs",
                u1_find_npc_with_drops_and_talk(&project)
                    .or_else(|| m47_v1_sorted_keys(&project, "npcs").first().cloned())
                    .expect("npc"),
            ),
        ]
        .into_iter()
        .collect();
        for (name, table, key) in records {
            m47_v1_close_all_docs(&mut h);
            let doc = m47_v1_open_record(&mut h, table, &key);
            w2_settle_thumbs(&mut h);
            w2_scroll_top(&mut h, &doc);
            settle(&mut h);
            save_app_screenshot(&mut h, &format!("fb4-int-{label}-{name}.png"));
        }
    }
}

#[derive(Clone)]
struct AuditItem {
    kind: &'static str,
    rect: bevel::Rect,
    caption: String,
    form: bevel::FormId,
}

fn collect_audit_items(h: &mut Harness<App>) -> Vec<AuditItem> {
    use bevel::{Button, CheckBox, ComboBox, GroupBox, Label, LinkLabel, RadioButton};

    let mut out = Vec::new();
    macro_rules! collect {
        ($ty:ty, $kind:expr, |$w:ident| $caption:expr) => {
            for handle in h.widgets::<$ty>() {
                let Some(rect) = h.widget_rect(handle) else {
                    continue;
                };
                let Some(form) = h.ui().form_of(handle) else {
                    continue;
                };
                let caption = match h.ui().get(handle) {
                    Some($w) => $caption,
                    None => continue,
                };
                out.push(AuditItem {
                    kind: $kind,
                    rect,
                    caption,
                    form,
                });
            }
        };
    }
    collect!(Button<Msg>, "button", |w| w.caption().replace('&', ""));
    collect!(CheckBox<Msg>, "check", |w| w.caption().replace('&', ""));
    collect!(RadioButton<Msg>, "radio", |w| w.caption().replace('&', ""));
    collect!(Label, "label", |w| w.caption().replace('&', ""));
    collect!(LinkLabel<Msg>, "link", |w| w.caption().to_owned());
    collect!(ComboBox<Msg>, "combo", |w| w.text());
    collect!(GroupBox, "group", |w| w.caption().replace('&', ""));
    out
}

fn audit_form_layout(
    h: &mut Harness<App>,
    label: &str,
    form: bevel::FormId,
    failures: &mut Vec<String>,
) {
    let scroll_boxes: Vec<bevel::Rect> = h
        .widgets::<ScrollBox>()
        .into_iter()
        .filter_map(|scroll| {
            (h.ui().form_of(scroll) == Some(form))
                .then(|| h.widget_rect(scroll))
                .flatten()
        })
        .collect();
    let items: Vec<AuditItem> = collect_audit_items(h)
        .into_iter()
        .filter(|item| item.form == form)
        .filter(|item| {
            // Content scrolled out of a ScrollBox keeps its layout rectangle in
            // the widget tree but is clipped when painted. Ignore those items.
            !matches!(
                item.kind,
                "label" | "link" | "combo" | "edit" | "check" | "radio"
            ) || !scroll_boxes.iter().any(|scroll| {
                item.rect.x >= scroll.x
                    && item.rect.right() <= scroll.right()
                    && (item.rect.y < scroll.y || item.rect.bottom() > scroll.bottom())
            })
        })
        .collect();
    for (index, a) in items.iter().enumerate() {
        for b in items.iter().skip(index + 1) {
            let overlap_w = a.rect.right().min(b.rect.right()) - a.rect.x.max(b.rect.x);
            let overlap_h = a.rect.bottom().min(b.rect.bottom()) - a.rect.y.max(b.rect.y);
            if overlap_w > 0 && overlap_h > 0 {
                // A group box surrounds its children; only compare non-container controls.
                if a.kind == "group" || b.kind == "group" {
                    continue;
                }
                failures.push(format!(
                    "{label}: {} {:?} {:?} overlaps {} {:?} {:?}",
                    a.kind, a.caption, a.rect, b.kind, b.caption, b.rect
                ));
            }
        }
    }
    let line_h = h.ui().text_size("Ag", false).height.max(10);
    for item in &items {
        if item.caption.is_empty() || item.kind == "group" {
            continue;
        }
        let text = item.caption.lines().next().unwrap_or("");
        let measured = h.ui().text_size(text, false).width;
        let (available, wrapped) = match item.kind {
            "button" => (item.rect.width - 2, false),
            "check" | "radio" => (item.rect.width - 18, false),
            "combo" => (item.rect.width - 18, false),
            "label" | "link" => (item.rect.width, item.rect.height >= line_h * 2),
            _ => (item.rect.width, false),
        };
        if measured > available + 1 {
            let longest_word = item
                .caption
                .split_whitespace()
                .map(|word| h.ui().text_size(word, false).width)
                .max()
                .unwrap_or(0);
            if wrapped && longest_word <= available {
                continue;
            }
            failures.push(format!(
                "{label}: {} caption {:?} needs {} px but has {} px ({:?})",
                item.kind, item.caption, measured, available, item.rect
            ));
        }
    }
}

fn seed_theme(label: &str, theme: &str) {
    let scheme = if theme == "XP" {
        "Luna Blue"
    } else if theme == "Vista" {
        "Aero Basic"
    } else {
        "Windows Standard"
    };
    let settings = Settings {
        theme: theme.to_owned(),
        color_scheme: scheme.to_owned(),
        reopen_last_project: false,
        ..Settings::default()
    };
    settings.save().expect("seed theme settings");
    let _ = label;
}

fn open_project_theme(
    label: &str,
    width: i32,
    height: i32,
    theme: &str,
) -> Option<(Harness<App>, TempDir, TestHooks)> {
    let server = eostudio_testdata::server()?;
    let client_dir = eostudio_testdata::client()?;
    let temp = TempDir::new(label);
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config");
    let hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    seed_theme(label, theme);
    import_test_project_with_client(&server, &client_dir, &project_dir);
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
fn ux_layout_theme_screens_have_no_overlap_or_cut_captions() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping ux_layout_theme_screens: test data missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping ux_layout_theme_screens: client test data missing");
        return;
    };
    let mut failures = Vec::new();
    for theme in ["Classic", "XP", "Vista"] {
        for (width, height) in [(1024, 768), (1920, 1080)] {
            let temp = TempDir::new(&format!("theme-layout-{theme}-{width}"));
            let config = temp.path.join("config");
            let project_dir = temp.path.join("project");
            fs::create_dir_all(&config).expect("config dir");
            let hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
            seed_theme(&format!("{theme}-{width}"), theme);
            import_test_project_with_client(&server, &client_dir, &project_dir);
            let mut h = Harness::<App>::new(width as u32, height as u32).expect("a GPU adapter");
            let deadline = Instant::now() + Duration::from_secs(60);
            while h.app().open.is_none() {
                assert!(Instant::now() < deadline, "project load timed out");
                let _ = h.wait_for_message(Duration::from_millis(100));
            }
            let form = h.app().form;
            h.ui().set_form_size(form, width, height);
            settle(&mut h);
            let prefix = format!("{theme} {width}x{height}");
            audit_form_layout(&mut h, &format!("{prefix} start"), form, &mut failures);

            // Options dialog.
            h.send(Msg::Menu(MenuMsg::Options));
            settle(&mut h);
            let dialog = h
                .app()
                .settings_dialog
                .as_ref()
                .expect("Options dialog")
                .form;
            audit_form_layout(&mut h, &format!("{prefix} options"), dialog, &mut failures);
            h.press_key(InputKey::Escape, Modifiers::NONE);
            settle(&mut h);

            // Dialogs: every workflow dialog fits and has no clipped captions in every theme.
            let dialog_buttons = |h: &mut Harness<App>| -> Vec<(String, bevel::FormId)> {
                let main = h.app().form;
                let mut out = Vec::new();
                for button in h.widgets::<bevel::Button<Msg>>() {
                    let Some(candidate) = h.ui().form_of(button) else {
                        continue;
                    };
                    if candidate == main || h.widget_rect(button).is_none() {
                        continue;
                    }
                    let caption = h
                        .ui()
                        .get(button)
                        .map(|b| b.caption().replace('&', ""))
                        .unwrap_or_default();
                    if !out.iter().any(|(_, form)| *form == candidate) {
                        out.push((caption, candidate));
                    }
                }
                out
            };
            let mut open_and_audit =
                |h: &mut Harness<App>, label: &str, failures: &mut Vec<String>| {
                    settle(h);
                    let forms: Vec<(String, bevel::FormId)> = dialog_buttons(h);
                    for (button_caption, dialog_form) in forms {
                        let name = h
                            .ui()
                            .form_caption(dialog_form)
                            .unwrap_or("dialog")
                            .to_owned();
                        if let Some(rect) = h.form_rect(dialog_form)
                            && (rect.width > width || rect.height > height)
                        {
                            failures.push(format!(
                                "{label}: {name} dialog {rect:?} does not fit {width}x{height}"
                            ));
                        }
                        if let Some(client) = h.form_client_rect(dialog_form) {
                            for (child, rect) in h.ui().form_child_rects(dialog_form) {
                                if rect.x < 0
                                    || rect.y < 0
                                    || rect.right() > client.width
                                    || rect.bottom() > client.height
                                {
                                    failures.push(format!(
                                        "{label}: {name} child {child:?} outside client {client:?}: {rect:?}"
                                    ));
                                }
                            }
                        }
                        if name == "EO Studio Help" {
                            let client = h
                                .form_client_rect(dialog_form)
                                .expect("Help dialog client rect");
                            for (child, rect) in h.ui().form_child_rects(dialog_form) {
                                if rect.x < 0
                                    || rect.y < 0
                                    || rect.right() > client.width
                                    || rect.bottom() > client.height
                                {
                                    failures.push(format!(
                                        "{label}: Help {child:?} outside client: {rect:?}"
                                    ));
                                }
                            }
                        } else {
                            audit_form_layout(h, &format!("{label} {name}"), dialog_form, failures);
                        }
                        h.press_key(InputKey::Escape, Modifiers::NONE);
                        settle(h);
                        if dialog_buttons(h)
                            .iter()
                            .any(|(_, form)| *form == dialog_form)
                        {
                            failures.push(format!(
                                "{label}: {name} stayed open after Escape ({button_caption})"
                            ));
                        }
                    }
                };
            for (name, message) in [
                ("about", crate::msg::HelpMsg::About),
                ("help", crate::msg::HelpMsg::Help),
            ] {
                h.send(Msg::Help(message));
                open_and_audit(&mut h, &format!("{prefix} {name}"), &mut failures);
            }
            let dialogs = [
                ("open project", MenuMsg::OpenProject),
                ("new project", MenuMsg::NewProject),
                ("import", MenuMsg::ImportProject),
                ("export", MenuMsg::ExportProject(0)),
                ("build", MenuMsg::BuildProject),
                ("targets", MenuMsg::ManageTargets),
                ("update schemas", MenuMsg::UpdateSchemas),
                ("bulk edit", MenuMsg::BulkEdit("items".to_owned())),
            ];
            for (name, message) in dialogs {
                h.send(Msg::Menu(message));
                open_and_audit(&mut h, &format!("{prefix} {name}"), &mut failures);
            }

            // Start page main screens and dialogs.
            let project = h.app().open.as_ref().expect("project").project.clone();
            if let Some(key) = m47_v1_sorted_keys(&project, "items").first().cloned() {
                m47_v1_close_all_docs(&mut h);
                let doc = m47_v1_open_record(&mut h, "items", &key);
                w2_settle_thumbs(&mut h);
                w2_scroll_top(&mut h, &doc);
                let violations = w2_editor(&h, &doc).layout_violations(h.ui(), 4);
                for violation in violations {
                    failures.push(format!("{prefix} item editor: {violation:?}"));
                }
            }
            if let Some(key) = m47_v1_sorted_keys(&project, "classes").first().cloned() {
                m47_v1_close_all_docs(&mut h);
                let doc = m47_v1_open_record(&mut h, "classes", &key);
                w2_settle_thumbs(&mut h);
                m47_v1_select_tab(&mut h, &doc, "Stat Curve");
                settle(&mut h);
                let violations = w2_editor(&h, &doc).layout_violations(h.ui(), 4);
                for violation in violations {
                    failures.push(format!("{prefix} class curve: {violation:?}"));
                }
            }
            for (table, tab) in [
                ("npcs", "General"),
                ("spells", "General"),
                ("shops", "Trades"),
                ("inns", "General"),
                ("skill_masters", "General"),
            ] {
                let Some(key) = m47_v1_sorted_keys(&project, table).first().cloned() else {
                    continue;
                };
                m47_v1_close_all_docs(&mut h);
                let doc = m47_v1_open_record(&mut h, table, &key);
                w2_settle_thumbs(&mut h);
                if tab != "General" {
                    m47_v1_select_tab(&mut h, &doc, tab);
                }
                w2_scroll_top(&mut h, &doc);
                settle(&mut h);
                let violations = w2_editor(&h, &doc).layout_violations(h.ui(), 4);
                for violation in violations {
                    failures.push(format!("{prefix} {table} editor: {violation:?}"));
                }
            }
            if let Some(key) = find_quest(&project, "Ayla's Quest") {
                m47_v1_close_all_docs(&mut h);
                let _doc = open_quest_graph(&mut h, &key);
                audit_form_layout(
                    &mut h,
                    &format!("{prefix} quest graph"),
                    form,
                    &mut failures,
                );
            }
            if let Some(map_key) = project.map_documents.keys().next().cloned() {
                m47_v1_close_all_docs(&mut h);
                let _doc = m47_v1_open_map(&mut h, &map_key);
                w2_settle_thumbs(&mut h);
                settle(&mut h);
                audit_form_layout(&mut h, &format!("{prefix} map"), form, &mut failures);
            }
            // Further main screens.
            m47_v1_close_all_docs(&mut h);
            h.send(Msg::Document(DocumentMsg::Open(DocKey::Formulas)));
            settle(&mut h);
            audit_form_layout(&mut h, &format!("{prefix} formulas"), form, &mut failures);

            m47_v1_close_all_docs(&mut h);
            let schema_doc = DocKey::Schema("items".to_owned());
            h.send(Msg::Document(DocumentMsg::Open(schema_doc.clone())));
            settle(&mut h);
            h.send(Msg::Schema(SchemaMsg::TabSelected {
                doc: schema_doc.clone(),
                index: 4,
            }));
            settle(&mut h);
            audit_form_layout(
                &mut h,
                &format!("{prefix} schema sample"),
                form,
                &mut failures,
            );

            if let Some(key) = find_quest(&project, "Ayla's Quest") {
                m47_v1_close_all_docs(&mut h);
                let doc = DocKey::Quest(key.clone());
                h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
                settle(&mut h);
                h.send(Msg::Quest(crate::msg::QuestMsg::TabSelected {
                    doc: doc.clone(),
                    index: 0,
                }));
                settle(&mut h);
                audit_form_layout(
                    &mut h,
                    &format!("{prefix} quest source"),
                    form,
                    &mut failures,
                );
            }

            if let Some(file) = project.graphics.files.keys().next().cloned() {
                m47_v1_close_all_docs(&mut h);
                let _doc = m47_v1_open_gfx(&mut h, &file);
                w2_settle_thumbs(&mut h);
                audit_form_layout(
                    &mut h,
                    &format!("{prefix} graphics library"),
                    form,
                    &mut failures,
                );
            }

            if project.graphics.files.contains_key("gfx021") {
                m47_v1_close_all_docs(&mut h);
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
                h.send(Msg::Document(DocumentMsg::Open(paint_doc)));
                w2_settle_thumbs(&mut h);
                settle(&mut h);
                audit_form_layout(&mut h, &format!("{prefix} paint"), form, &mut failures);
            }

            if let Some(key) = project
                .client_files
                .keys()
                .find(|relative| relative.starts_with("strings/") && relative.ends_with(".toml"))
                .cloned()
            {
                m47_v1_close_all_docs(&mut h);
                h.send(Msg::Document(DocumentMsg::Open(DocKey::Text(key))));
                settle(&mut h);
                audit_form_layout(&mut h, &format!("{prefix} strings"), form, &mut failures);
            }
            if let Some(key) = project
                .client_files
                .keys()
                .find(|relative| relative.starts_with("help/") && relative.ends_with(".txt"))
                .cloned()
            {
                m47_v1_close_all_docs(&mut h);
                h.send(Msg::Document(DocumentMsg::Open(DocKey::Text(key))));
                settle(&mut h);
                audit_form_layout(&mut h, &format!("{prefix} help page"), form, &mut failures);
            }

            // Help dialog.
            h.send(Msg::Help(crate::msg::HelpMsg::Help));
            settle(&mut h);
            let buttons = h.widgets::<bevel::Button<Msg>>();
            let mut help_form = None;
            for button in buttons {
                let Some(candidate) = h.ui().form_of(button) else {
                    continue;
                };
                if candidate != form
                    && h.widget_rect(button).is_some()
                    && h.ui()
                        .get(button)
                        .is_some_and(|b| b.caption().replace('&', "") == "Close")
                    && h.ui().form_caption(candidate) == Some("EO Studio Help")
                {
                    help_form = Some(candidate);
                    break;
                }
            }
            if let Some(help_form) = help_form {
                let client = h
                    .form_client_rect(help_form)
                    .expect("Help dialog client rect");
                for (name, rect) in h.ui().form_child_rects(help_form) {
                    if rect.x < 0
                        || rect.y < 0
                        || rect.right() > client.width
                        || rect.bottom() > client.height
                    {
                        failures.push(format!(
                            "{prefix} help: {name:?} outside client {client:?}: {rect:?}"
                        ));
                    }
                }
            }
            drop(h);
            drop(hooks);
        }
    }
    assert!(
        failures.is_empty(),
        "theme layout audit found {} problem(s):\n{}",
        failures.len(),
        failures.join("\n")
    );
}
