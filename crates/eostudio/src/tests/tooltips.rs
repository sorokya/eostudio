use super::harness::*;

#[test]
fn f7a_tree_tooltips_picker_hover_thumbnails_and_screenshots() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping f7a graphics polish test: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping f7a graphics polish test: client test data is missing");
        return;
    };
    let temp = TempDir::new("f7a-gfx");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    import_test_project_with_client(&server, &client_dir, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let scratch = review_dir();

    let project = (*h.app().open.as_ref().unwrap().project).clone();
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let item_key = f7_find_graphic_record(&project, &source, "items");
    let npc_key = f7_find_graphic_record(&project, &source, "npcs");
    let class_key = project
        .tables
        .get("classes")
        .and_then(|classes| {
            let mut keys: Vec<&Key> = classes.keys().collect();
            keys.sort_by(|left, right| left.as_str().cmp(right.as_str()));
            keys.first().copied().cloned()
        })
        .expect("a class record");

    // 1. Tree tooltips: hovering an item and an NPC node shows a rich tooltip
    // with that record's full-size graphic; a class tooltip is text-only.
    let tree = h.app().project_tree;

    let (item_node, item_point) = f7_hover_tree_record(&mut h, &project, "items", &item_key);
    let item_tip = h
        .app()
        .tree
        .tooltip_for_node(item_node)
        .expect("item tree tooltip content");
    assert!(
        item_tip.picture().is_some(),
        "item tooltip includes its inventory icon"
    );
    assert!(
        item_tip
            .lines()
            .iter()
            .any(|line| line.starts_with("Graphic:")),
        "item tooltip keeps details: {:?}",
        item_tip.lines()
    );
    h.pointer_move(item_point);
    assert_eq!(
        h.ui().tooltip_text(),
        Some(item_tip.lines().join("\n").as_str()),
        "hovering an item row builds its tooltip lazily via tooltip_for"
    );
    h.run_timers_after(Duration::from_millis(700));
    assert!(h.ui().has_tooltip(), "item tooltip is shown");
    h.render()
        .save_png(&scratch.join("f7-tree-tooltip-item.png"))
        .expect("save f7-tree-tooltip-item.png");
    h.pointer_leave();

    let (npc_node, npc_point) = f7_hover_tree_record(&mut h, &project, "npcs", &npc_key);
    let npc_tip = h
        .app()
        .tree
        .tooltip_for_node(npc_node)
        .expect("NPC tree tooltip content");
    assert!(
        npc_tip.picture().is_some(),
        "NPC tooltip includes its standing frame"
    );
    h.pointer_move(npc_point);
    h.run_timers_after(Duration::from_millis(700));
    assert!(h.ui().has_tooltip(), "NPC tooltip is shown");
    h.render()
        .save_png(&scratch.join("f7-tree-tooltip-npc.png"))
        .expect("save f7-tree-tooltip-npc.png");
    h.pointer_leave();

    let (class_node, class_point) = f7_hover_tree_record(&mut h, &project, "classes", &class_key);
    let class_tip = h
        .app()
        .tree
        .tooltip_for_node(class_node)
        .expect("class tree tooltip content");
    assert!(
        class_tip.picture().is_none(),
        "class tooltip is text-only because classes have no graphic role"
    );
    assert!(
        class_tip
            .lines()
            .iter()
            .any(|line| line.starts_with("ID: ") && line.contains("Key: ")),
        "class tooltip carries the hidden id/key: {:?}",
        class_tip.lines()
    );
    h.pointer_move(class_point);
    assert_eq!(
        h.ui().tooltip_text(),
        Some(class_tip.lines().join("\n").as_str())
    );
    h.pointer_leave();
    let _ = tree;

    // 2. Smart picker: opens with the field's current graphic selected; hovering
    // another row updates the Used by line.
    let item_doc = DocKey::Record {
        table: "items".to_owned(),
        key: item_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(item_doc.clone())));
    h.paint();
    let (picker_button, item_scroll, current_graphic) = {
        let index = doc_index(&h, &item_doc);
        let editor = h.app().documents[index]
            .editor
            .as_ref()
            .expect("item editor");
        let path = FieldPath::new("graphic_id");
        let button = *editor
            .gfx_picker_buttons
            .get(&path)
            .expect("graphic picker button");
        let record = &h.app().open.as_ref().unwrap().project.tables["items"][&item_key];
        let current = match record.get("graphic_id") {
            Some(Value::Int(value)) => *value,
            _ => 0,
        };
        (button, editor.scroll, current)
    };
    crate::editor::record::focus_and_reveal(h.ui(), item_scroll, picker_button);
    h.paint();
    h.click_widget(picker_button);
    let (picker_list, picker_used) = {
        let picker = h.app().gfx_picker.as_ref().expect("picker open");
        (picker.list, picker.used_label)
    };
    let expected_row = gfx_lib::group_entries("gfx023", &project.gfx_ids("gfx023"))
        .iter()
        .position(|entry| i64::from(entry.id) == current_graphic)
        .expect("current graphic exists in the item library");
    assert_eq!(
        h.ui()[picker_list].selection(),
        Some(expected_row),
        "picker opens with the field's current graphic selected"
    );
    h.render()
        .save_png(&scratch.join("f7-picker.png"))
        .expect("save f7-picker.png");

    let initial_used = picker_used_signature(&mut h, picker_used);
    let list_rect = h.widget_rect(picker_list).expect("picker list visible");
    let mut hovered_change = None;
    'scan: for y in (0..list_rect.height).step_by(8) {
        for x in (0..list_rect.width).step_by(8) {
            let local = Point::new(x, y);
            let row = {
                let font = h.ui().font().cloned();
                let metrics = h.ui().theme_metrics();
                h.ui()[picker_list].hit_test(local, font.as_ref(), &metrics)
            };
            let Some(row) = row else {
                continue;
            };
            h.pointer_move(Point::new(list_rect.x + x, list_rect.y + y));
            let signature = picker_used_signature(&mut h, picker_used);
            if signature != initial_used {
                hovered_change = Some((row, signature));
                break 'scan;
            }
        }
    }
    assert!(
        hovered_change.is_some(),
        "hovering a picker row updates Used by from {initial_used:?}"
    );
    let (hovered_row, _hovered_signature) = hovered_change.unwrap();
    assert_eq!(h.ui()[picker_list].hovered_row(), Some(hovered_row));
    assert!(h.ui()[picker_used].caption().starts_with("Used by:"));
    h.send(Msg::Gfx(GfxMsg::PickerResult(bevel::ModalResult::Cancel)));

    // 3. Graphics documents: 64x64 hat thumbnails have non-trivial opaque
    // coverage of the cell; save the hat and NPC document screenshots.
    let hat_doc = DocKey::Gfx("gfx015".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(hat_doc.clone())));
    h.paint();
    w2_settle_thumbs(&mut h);
    let hat_index = doc_index(&h, &hat_doc);
    let hat_list = h.app().documents[hat_index]
        .gfx
        .as_ref()
        .expect("hat graphics document")
        .list;
    let images = h.ui()[hat_list]
        .image_list()
        .cloned()
        .expect("hat list images");
    assert!(!images.is_empty(), "hat library has thumbnails");
    for index in 0..images.len() {
        let image = images.get(index).expect("thumbnail image");
        let mut opaque = 0usize;
        let mut min_x = u32::MAX;
        let mut min_y = u32::MAX;
        let mut max_x = 0u32;
        let mut max_y = 0u32;
        for y in 0..image.height() {
            for x in 0..image.width() {
                let at = ((y * image.width() + x) * 4) as usize;
                if image.rgba()[at + 3] != 0 {
                    opaque += 1;
                    min_x = min_x.min(x);
                    min_y = min_y.min(y);
                    max_x = max_x.max(x);
                    max_y = max_y.max(y);
                }
            }
        }
        let cell_area = (image.width() * image.height()) as f64;
        let coverage = opaque as f64 / cell_area;
        assert!(
            coverage > 0.25,
            "hat thumbnail {index} has opaque coverage {coverage:.3} of its cell"
        );
        assert!(
            opaque > 0 && max_x >= min_x && max_y >= min_y,
            "hat thumbnail {index} has non-transparent pixels"
        );
    }
    h.render()
        .save_png(&scratch.join("f7-gfx-hats.png"))
        .expect("save f7-gfx-hats.png");

    let npc_doc = DocKey::Gfx("gfx021".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(npc_doc)));
    h.paint();
    w2_settle_thumbs(&mut h);
    h.render()
        .save_png(&scratch.join("f7-gfx-npcs.png"))
        .expect("save f7-gfx-npcs.png");
}

#[test]
fn f7a_tree_tooltip_survives_edits_and_undo() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping f7a tree tooltip persistence test: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping f7a tree tooltip persistence test: client test data is missing");
        return;
    };
    let temp = TempDir::new("f7a-tooltip-edit");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    import_test_project_with_client(&server, &client_dir, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let project = (*h.app().open.as_ref().unwrap().project).clone();
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let item_key = f7_find_graphic_record(&project, &source, "items");
    let old_name = f7_record_name(&project, "items", &item_key);
    let new_name = format!("{old_name} Renamed");
    let item_doc = DocKey::Record {
        table: "items".to_owned(),
        key: item_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(item_doc.clone())));

    let (node, point) = f7_hover_tree_record(&mut h, &project, "items", &item_key);
    let before = h
        .app()
        .tree
        .tooltip_for_node(node)
        .expect("initial tree tooltip");
    assert!(before.picture().is_some(), "initial tooltip has an image");
    assert!(
        before.lines().iter().any(|line| line.contains(&old_name)),
        "initial tooltip lines: {:?}",
        before.lines()
    );
    h.pointer_move(point);
    assert_eq!(
        h.ui().tooltip_text(),
        Some(before.lines().join("\n").as_str())
    );
    h.pointer_leave();

    // Edit the name through the normal editor message path.
    h.send(Msg::Editor(EditorMsg::Str {
        doc: item_doc.clone(),
        path: FieldPath::new("name"),
        value: new_name.clone(),
        coalesce: false,
    }));
    assert_eq!(
        f7_record_name(&h.app().open.as_ref().unwrap().project, "items", &item_key),
        new_name
    );
    let after_edit = h
        .app()
        .tree
        .tooltip_for_node(node)
        .expect("tree tooltip survives an edit");
    assert!(
        after_edit.picture().is_some(),
        "tooltip image survives an edit"
    );
    assert!(
        after_edit
            .lines()
            .iter()
            .any(|line| line.contains(&new_name)),
        "tooltip reflects the edited name: {:?}",
        after_edit.lines()
    );
    h.pointer_move(point);
    assert_eq!(
        h.ui().tooltip_text(),
        Some(after_edit.lines().join("\n").as_str())
    );
    h.pointer_leave();

    // Saving must not disassociate the weak project handles either.
    h.send(Msg::Menu(MenuMsg::Save));
    let after_save = h
        .app()
        .tree
        .tooltip_for_node(node)
        .expect("tree tooltip survives save");
    assert!(after_save.picture().is_some());
    assert!(
        after_save
            .lines()
            .iter()
            .any(|line| line.contains(&new_name))
    );

    // Undo restores the old name and the tooltip follows it.
    h.send(Msg::Menu(MenuMsg::Undo));
    assert_eq!(
        f7_record_name(&h.app().open.as_ref().unwrap().project, "items", &item_key),
        old_name
    );
    let after_undo = h
        .app()
        .tree
        .tooltip_for_node(node)
        .expect("tree tooltip survives undo");
    assert!(
        after_undo.picture().is_some(),
        "tooltip image survives undo"
    );
    assert!(
        after_undo
            .lines()
            .iter()
            .any(|line| line.contains(&old_name)),
        "tooltip reflects the undone name: {:?}",
        after_undo.lines()
    );
    h.pointer_move(point);
    assert_eq!(
        h.ui().tooltip_text(),
        Some(after_undo.lines().join("\n").as_str())
    );
}

#[test]
fn m46_tooltip_type_aware_screenshots() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping M4.6 tooltip test: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping M4.6 tooltip test: client test data is missing");
        return;
    };
    let temp = TempDir::new("m46-tooltips");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    import_test_project_with_client(&server, &client_dir, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let project = (*h.app().open.as_ref().unwrap().project).clone();

    let shop_key = m46_find_shop_npc(&project).expect("a shopkeeper NPC");
    let shop_lines = m46_show_tooltip(&mut h, &project, "npcs", &shop_key);
    let shop_text = shop_lines.join("\n");
    assert!(shop_text.contains("Type: Shop"), "{shop_text}");
    assert!(shop_text.contains("Shop:"), "{shop_text}");
    assert!(shop_text.contains("Trades:"), "{shop_text}");
    assert!(!shop_text.contains("Drops"), "{shop_text}");
    assert!(!shop_text.contains("Damage"), "{shop_text}");
    h.paint();
    save_app_screenshot(&mut h, "m46-t1-tooltip-shopkeeper.png");
    h.pointer_leave();

    let monster_key = m46_find_monster_with_drops(&project).expect("a monster NPC with drops");
    let monster_lines = m46_show_tooltip(&mut h, &project, "npcs", &monster_key);
    let monster_text = monster_lines.join("\n");
    assert!(monster_text.contains("Drops:"), "{monster_text}");
    assert!(monster_text.contains("Minimum damage:"), "{monster_text}");
    assert!(!monster_text.contains("Shop:"), "{monster_text}");
    h.paint();
    save_app_screenshot(&mut h, "m46-t1-tooltip-monster.png");
    h.pointer_leave();

    let heal_key = m46_find_heal_spell(&project).expect("a heal spell");
    let heal_lines = m46_show_tooltip(&mut h, &project, "spells", &heal_key);
    let heal_text = heal_lines.join("\n");
    assert!(heal_text.contains("Type: Heal"), "{heal_text}");
    assert!(heal_text.contains("HP heal:"), "{heal_text}");
    assert!(!heal_text.contains("Damage"), "{heal_text}");
    assert!(!heal_text.contains("Attack"), "{heal_text}");
    h.paint();
    save_app_screenshot(&mut h, "m46-t1-tooltip-heal-spell.png");
    h.pointer_leave();
}

#[test]
fn m49_g_schema_tooltips_and_screenshots() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping m49_g tooltips: server test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping m49_g tooltips: client test data is missing");
        return;
    };
    let temp = TempDir::new("m49-g-tooltips");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let initial = import_test_project_with_client(&server, &client_dir, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let project = (*h.app().open.as_ref().unwrap().project).clone();

    // Item: a Teleport scroll shows its schema coordinate triple as a named map.
    let teleport_key = m47_v1_sorted_keys(&initial, "items")
        .into_iter()
        .find(|key| {
            let record = &initial.tables["items"][key];
            matches!(record.get("type"), Some(Value::Enum(name)) if name == "Teleport")
                && matches!(record.get("spec1"), Some(Value::Int(id)) if *id > 0)
        })
        .or_else(|| m47_v1_find_by_enum(&initial, "items", "type", "Teleport"))
        .expect("a Teleport item");
    let item_lines = m46_show_tooltip(&mut h, &project, "items", &teleport_key);
    let item_text = item_lines.join("\n");
    assert!(item_text.contains("Type: Teleport"), "{item_text}");
    let map_line = item_lines
        .iter()
        .find(|line| line.starts_with("Map:"))
        .unwrap_or_else(|| panic!("Teleport tooltip has a Map line: {item_text}"));
    assert!(
        map_line.contains('('),
        "Map line shows coordinates: {map_line}"
    );
    h.paint();
    save_app_screenshot(&mut h, "m49-g-tooltip-item.png");
    h.pointer_leave();
    h.paint();

    // NPC: a fightable NPC with drops shows stats, respawn and the drop summary.
    let npc_key = m46_find_monster_with_drops(&project)
        .or_else(|| m46_find_shop_npc(&project))
        .expect("an NPC");
    let npc_lines = m46_show_tooltip(&mut h, &project, "npcs", &npc_key);
    let npc_text = npc_lines.join("\n");
    assert!(npc_text.contains("Type:"), "{npc_text}");
    assert!(npc_text.contains("Graphic:"), "{npc_text}");
    h.paint();
    save_app_screenshot(&mut h, "m49-g-tooltip-npc.png");
    h.pointer_leave();
    h.paint();

    // Spell: a heal spell shows only its applicable healing and cost fields.
    let heal_key = m46_find_heal_spell(&project).expect("a heal spell");
    let spell_lines = m46_show_tooltip(&mut h, &project, "spells", &heal_key);
    let spell_text = spell_lines.join("\n");
    assert!(spell_text.contains("Type: Heal"), "{spell_text}");
    assert!(spell_text.contains("HP heal:"), "{spell_text}");
    assert!(!spell_text.contains("Minimum damage:"), "{spell_text}");
    h.paint();
    save_app_screenshot(&mut h, "m49-g-tooltip-spell.png");
    h.pointer_leave();
    h.paint();
}

fn assert_no_surface_tooltips(h: &mut Harness<App>, label: &str) {
    for canvas in h.widgets::<bevel::Canvas<Msg>>() {
        assert!(
            h.ui()[canvas].hint_text().is_empty(),
            "{label}: a Canvas has a tooltip: {:?}",
            h.ui()[canvas].hint_text()
        );
        assert!(
            h.ui()[canvas].tooltip_content().is_none(),
            "{label}: a Canvas has a rich tooltip"
        );
    }
    for viewport in h.widgets::<bevel::Viewport<Msg, eostudio_render::gpu::SceneViewport>>() {
        assert!(
            h.ui()[viewport].hint_text().is_empty(),
            "{label}: a Viewport has a tooltip: {:?}",
            h.ui()[viewport].hint_text()
        );
        assert!(
            h.ui()[viewport].tooltip_content().is_none(),
            "{label}: a Viewport has a rich tooltip"
        );
    }
}

fn walk_all_document_types(
    h: &mut Harness<App>,
    project: &Project,
    visit: &mut impl FnMut(&mut Harness<App>, &str),
) {
    h.paint();
    visit(h, "shell with no document open");

    let item_key = project
        .tables
        .get("items")
        .and_then(|items| items.keys().next().cloned());
    if let Some(key) = item_key {
        h.send(Msg::Document(DocumentMsg::Open(DocKey::Record {
            table: "items".to_owned(),
            key,
        })));
        h.paint();
        h.paint();
        visit(h, "record editor");
    }
    if let Some(map_key) = project.map_documents.keys().next().cloned() {
        h.send(Msg::Document(DocumentMsg::Open(DocKey::Map(map_key))));
        h.paint();
        h.paint();
        visit(h, "map editor with its docks");
    }
    if let Some(quest_key) = project.quests.keys().next().cloned() {
        h.send(Msg::Document(DocumentMsg::Open(DocKey::Quest(quest_key))));
        h.paint();
        h.paint();
        visit(h, "quest editor and graph");
    }
    if let Some(gfx) = project
        .graphics
        .files
        .keys()
        .find(|file| file.as_str() == "gfx021")
        .cloned()
        .or_else(|| project.graphics.files.keys().next().cloned())
    {
        h.send(Msg::Document(DocumentMsg::Open(DocKey::Gfx(gfx.clone()))));
        h.paint();
        h.paint();
        visit(h, "graphics library");
        let with_entry = project.gfx_ids(&gfx).into_iter().next();
        if let Some(id) = with_entry {
            for key in [
                DocKey::GfxSheet {
                    file: gfx.clone(),
                    id,
                },
                DocKey::GfxPaint {
                    file: gfx.clone(),
                    id,
                },
            ] {
                h.send(Msg::Document(DocumentMsg::Open(key)));
                h.paint();
                h.paint();
                visit(h, "graphics sheet/paint editor");
            }
        }
    }
    if let Some(help) = project
        .client_files
        .keys()
        .find(|path| path.starts_with("help/"))
        .cloned()
    {
        h.send(Msg::Document(DocumentMsg::Open(DocKey::Text(help))));
        h.paint();
        h.paint();
        visit(h, "help page preview");
    }
    if let Some(strings) = project
        .client_files
        .keys()
        .find(|path| path.starts_with("strings/"))
        .cloned()
    {
        h.send(Msg::Document(DocumentMsg::Open(DocKey::Text(strings))));
        h.paint();
        h.paint();
        visit(h, "client strings");
    }
    for key in [DocKey::Formulas, DocKey::Schema("items".to_owned())] {
        h.send(Msg::Document(DocumentMsg::Open(key)));
        h.paint();
        h.paint();
        visit(h, "generated editor");
    }
}

#[test]
fn no_document_puts_a_tooltip_on_a_canvas_or_viewport() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r3-shell-no-canvas-tooltips")
    else {
        eprintln!(
            "skipping no_document_puts_a_tooltip_on_a_canvas_or_viewport: test data is missing"
        );
        return;
    };
    walk_all_document_types(&mut h, &project, &mut |h, label| {
        assert_no_surface_tooltips(h, label);
    });
}

fn short_tooltip_violations(h: &Harness<App>, label: &str) -> Vec<String> {
    let mut violations = Vec::new();
    for (name, hint, rich) in h.widget_tooltips() {
        // Record cards are the deliberate multi-line rich tooltips; cut-off texts repeat
        // the widget's own caption as a hint so the full value can be read.
        let cut_off = !name.is_empty() && hint == name;
        if !hint.is_empty()
            && !cut_off
            && (hint.chars().count() > 80 || hint.contains('\n') || hint.contains('\r'))
        {
            violations.push(format!(
                "{label}: {name:?} tooltip ({} chars): {hint:?}",
                hint.chars().count()
            ));
        }
        if rich.len() > 1 || rich.iter().any(|line| line.chars().count() > 80) {
            violations.push(format!("{label}: {name:?} rich tooltip: {rich:?}"));
        }
    }
    violations
}

#[test]
fn every_document_keeps_tooltips_one_short_line() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r3-shell-short-tooltips") else {
        eprintln!("skipping every_document_keeps_tooltips_one_short_line: test data is missing");
        return;
    };
    let mut violations = short_tooltip_violations(&h, "shell with no document open");
    walk_all_document_types(&mut h, &project, &mut |h, label| {
        violations.extend(short_tooltip_violations(h, label));
    });
    assert!(
        violations.is_empty(),
        "tooltips must be one line of at most 80 characters:\n{}",
        violations.join("\n")
    );
}

fn r12_near_pointer(
    h: &mut Harness<App>,
    form: bevel::FormId,
    at: bevel::Point,
    label: &str,
) -> bevel::Rect {
    let client = h.form_client_rect(form).expect("form client");
    let tip = h.ui().popup_rect(0).expect("tooltip popup");
    let shot = h.render();
    let desktop_tip = tip.translate(client.origin());
    assert!(
        desktop_tip.x >= 0
            && desktop_tip.y >= 0
            && desktop_tip.right() <= shot.width as i32
            && desktop_tip.bottom() <= shot.height as i32,
        "{label}: tooltip {desktop_tip:?} inside the window {}x{}",
        shot.width,
        shot.height
    );
    let pointer = bevel::Point::new(at.x - client.x, at.y - client.y);
    let pointer_rect = bevel::Rect::new(pointer.x - 2, pointer.y - 2, 5, 5);
    let intersects = |a: bevel::Rect, b: bevel::Rect| {
        a.x < b.right() && a.right() > b.x && a.y < b.bottom() && a.bottom() > b.y
    };
    assert!(
        !intersects(tip, pointer_rect),
        "{label}: tooltip {tip:?} hides pointer {pointer:?}"
    );
    let dx = if pointer.x < tip.x {
        tip.x - pointer.x
    } else if pointer.x >= tip.right() {
        pointer.x - tip.right() + 1
    } else {
        0
    };
    let dy = if pointer.y < tip.y {
        tip.y - pointer.y
    } else if pointer.y >= tip.bottom() {
        pointer.y - tip.bottom() + 1
    } else {
        0
    };
    assert!(
        dx <= 32 && dy <= 32,
        "{label}: tooltip {tip:?} far from pointer {pointer:?} (dx {dx}, dy {dy})"
    );
    tip
}

#[test]
fn r12_npc_table_graphic_tooltip_stays_near_the_pointer() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r12-npc-tooltip") else {
        eprintln!("skipping r12_npc_table_graphic_tooltip: test data is missing");
        return;
    };
    h.ui().set_tooltip_options(bevel::TooltipOptions {
        initial: Duration::ZERO,
        reshow: Duration::ZERO,
        autopop: Duration::ZERO,
        max_width: 0,
    });
    let Some(npc_key) = project.tables.get("npcs").and_then(|npcs| {
        let mut keys: Vec<&Key> = npcs.keys().collect();
        keys.sort_by(|a, b| a.as_str().cmp(b.as_str()));
        keys.into_iter()
            .find(|key| {
                matches!(
                    npcs.get(*key).and_then(|record| record.get("graphic_id")),
                    Some(Value::Int(value)) if *value > 0
                )
            })
            .cloned()
    }) else {
        eprintln!("skipping r12_npc_table_graphic_tooltip: no NPC with a graphic");
        return;
    };
    let doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: npc_key,
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    h.paint();
    let (button, scroll) = {
        let index = doc_index(&h, &doc);
        let editor = h.app().documents[index].editor.as_ref().expect("editor");
        let path = FieldPath::new("graphic_id");
        let button = *editor
            .gfx_picker_buttons
            .get(&path)
            .expect("NPC graphic picker button");
        (button, editor.scroll)
    };
    crate::editor::record::focus_and_reveal(h.ui(), scroll, button);
    h.paint();
    h.click_widget(button);
    h.paint();
    let (form, list) = {
        let picker = h.app().gfx_picker.as_ref().expect("picker open");
        (picker.form, picker.list)
    };
    let list_rect = h.widget_rect(list).expect("picker list visible");

    // Find one visible row near the top of the grid and one near the bottom.
    let hit_at = |h: &mut Harness<App>, local: bevel::Point| -> bool {
        let font = h.ui().font().cloned();
        let metrics = h.ui().theme_metrics();
        h.ui()[list]
            .hit_test(local, font.as_ref(), &metrics)
            .is_some()
    };
    let top = (12..list_rect.height)
        .find_map(|y| {
            let local = bevel::Point::new(16, y);
            hit_at(&mut h, local).then_some(bevel::Point::new(list_rect.x + 16, list_rect.y + y))
        })
        .expect("a top picker row");
    let bottom = (12..list_rect.height)
        .rev()
        .find_map(|y| {
            (8..list_rect.width).rev().find_map(|x| {
                let local = bevel::Point::new(x, y);
                hit_at(&mut h, local).then_some(bevel::Point::new(list_rect.x + x, list_rect.y + y))
            })
        })
        .expect("a bottom picker row");

    h.pointer_move(top);
    h.run_timers_after(Duration::from_millis(20));
    assert!(h.ui().has_tooltip(), "NPC picker tooltip is shown");
    assert!(
        h.ui().tooltip_text().is_some_and(|text| !text.is_empty()),
        "the NPC picker shows its graphic preview tooltip"
    );
    let top_tip = r12_near_pointer(&mut h, form, top, "NPC picker top");
    h.paint();
    save_app_screenshot(&mut h, "r12-bugs-tooltip-npc-picker-top.png");

    h.pointer_move(bottom);
    h.run_timers_after(Duration::from_millis(20));
    assert!(h.ui().has_tooltip(), "NPC picker tooltip near bottom");
    let bottom_tip = r12_near_pointer(&mut h, form, bottom, "NPC picker bottom");
    assert!(
        bottom_tip.y > top_tip.y,
        "the tooltip follows the pointer down the NPC table: {top_tip:?} -> {bottom_tip:?}"
    );
    h.paint();
    save_app_screenshot(&mut h, "r12-bugs-tooltip-npc-picker-bottom.png");
}
