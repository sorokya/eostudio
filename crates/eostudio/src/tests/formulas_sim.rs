use super::harness::*;

#[test]
fn formulas_document_edit_error_fix_undo_save_and_simulator_snapshot() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!(
            "skipping formulas_document_edit_error_fix_undo_save_and_simulator_snapshot: test data is missing"
        );
        return;
    };
    let temp = TempDir::new("formulas");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    import_test_project(&server, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    assert!(
        h.wait_for_message(Duration::from_secs(30)),
        "project load did not deliver a message"
    );
    let dock = h.app().dock;
    let form = h.app().form;
    let status = h.app().status;
    let doc = DocKey::Formulas;
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let doc_id = doc.panel_id();
    assert_eq!(h.ui()[dock].active_document_id(), Some(doc_id.as_str()));
    assert_eq!(
        document_title(
            h.app().open.as_ref().map(|open| open.project.as_ref()),
            &doc
        ),
        "Formulas"
    );

    let (expr_edit, err_label, result_label, var_grid) = {
        let formula = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.formula.as_ref())
            .expect("formulas document");
        assert!(formula.items.len() >= 40);
        assert_eq!(
            formula.items[formula.selected].0,
            eostudio_core::formulas::FormulaField::Named("damage".into())
        );
        (
            formula.expression_edit,
            formula.error_label,
            formula.result_label,
            formula.variables_grid,
        )
    };
    assert_eq!(h.ui()[var_grid].rows(), 4);
    let initial_result = h.ui()[result_label].caption().to_owned();
    assert!(
        initial_result.starts_with("Result: "),
        "result: {initial_result}"
    );

    // Select hit_rate so all three variables fit in the screenshot.
    let hit_rate_row = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.formula.as_ref())
        .and_then(|formula| {
            formula
                .items
                .iter()
                .position(|(field, _)| field.to_string() == "hit_rate")
        })
        .expect("hit_rate item");
    h.send(Msg::Formula(FormulaMsg::Select {
        doc: doc.clone(),
        row: hit_rate_row,
    }));
    assert_eq!(h.ui()[result_label].caption(), "Result: 66");

    // Typing an invalid expression shows a live parse error in red.
    h.focus_widget(expr_edit);
    h.press_key(InputKey::Char('a'), Modifiers::CTRL);
    h.type_text("accuracy <");
    assert!(
        h.ui()[err_label].is_visible(),
        "parse error should be visible"
    );
    let error_text = h.ui()[err_label].caption().to_owned();
    assert!(error_text.contains("Parse error"), "{error_text}");
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(
            open.project
                .formulas
                .get(&eostudio_core::formulas::FormulaField::Named(
                    "hit_rate".into()
                )),
            Some("accuracy <")
        );
    }

    // Fixing it clears the error and evaluates.
    h.press_key(InputKey::Char('a'), Modifiers::CTRL);
    h.type_text("accuracy + 1");
    assert!(!h.ui()[err_label].is_visible());
    assert_eq!(h.ui()[result_label].caption(), "Result: 9");
    assert_eq!(
        h.ui()[dock].is_panel_dirty(&doc_id),
        Some(true),
        "the formula edit dirties the document"
    );
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(
            open.project
                .formulas
                .get(&eostudio_core::formulas::FormulaField::Named(
                    "hit_rate".into()
                )),
            Some("accuracy + 1")
        );
    }

    // Undo reverts the typing burst; redo brings the fixed expression back.
    h.send(Msg::Menu(MenuMsg::Undo));
    {
        let open = h.app().open.as_ref().unwrap();
        assert!(
            open.project
                .formulas
                .get(&eostudio_core::formulas::FormulaField::Named(
                    "hit_rate".into()
                ))
                .unwrap()
                .contains("target_evade"),
            "undo should restore the default hit_rate expression"
        );
    }
    h.send(Msg::Menu(MenuMsg::Redo));
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(
            open.project
                .formulas
                .get(&eostudio_core::formulas::FormulaField::Named(
                    "hit_rate".into()
                )),
            Some("accuracy + 1")
        );
    }
    assert_eq!(h.ui()[dock].is_panel_dirty(&doc_id), Some(true));

    // Save writes formulas.toml with the edited expression.
    h.send(Msg::Menu(MenuMsg::Save));
    assert!(!h.app().open.as_ref().unwrap().project.is_dirty());
    let saved = fs::read_to_string(project_dir.join("formulas.toml"))
        .expect("formulas.toml was written by save");
    assert!(saved.contains("accuracy + 1"), "{saved}");
    assert!(saved.contains("[formulas.hit_rate]"), "{saved}");

    // Reset to default button restores the original expression.
    let reset_button = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.formula.as_ref())
        .map(|formula| formula.reset_button)
        .unwrap();
    h.click_widget(reset_button);
    assert!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .formulas
            .get(&eostudio_core::formulas::FormulaField::Named(
                "hit_rate".into()
            ))
            .unwrap()
            .contains("target_evade")
    );

    // Pick a real class, weapon, armor and fightable NPC from the imported test data.
    let (class_key, weapon_key, armor_key, npc_key) = {
        let project = &h.app().open.as_ref().unwrap().project;
        let class_key = project
            .tables
            .get("classes")
            .and_then(|table| table.keys().next().cloned())
            .expect("a class in test data");
        let mut weapon_key = None;
        let mut armor_key = None;
        if let Some(items) = project.tables.get("items") {
            for (key, record) in items {
                let stats = eostudio_core::combat::ItemStats::from_record(project, None, record);
                if weapon_key.is_none() && stats.item_type == 10 {
                    weapon_key = Some(key.clone());
                }
                if armor_key.is_none() && stats.item_type == 12 {
                    armor_key = Some(key.clone());
                }
                if weapon_key.is_some() && armor_key.is_some() {
                    break;
                }
            }
        }
        let weapon_key = weapon_key.expect("a weapon in test data");
        let npcs = project.tables.get("npcs").expect("npcs table");
        let fightable = |record: &Record| {
            let npc = eostudio_core::combat::NpcStats::from_record(project, None, record);
            project.npc_is_fightable(record).then_some(npc.experience)
        };
        let npc_key = npcs
            .iter()
            .find_map(|(key, record)| {
                fightable(record)
                    .filter(|experience| *experience > 0)
                    .map(|_| key.clone())
            })
            .or_else(|| {
                npcs.iter()
                    .find_map(|(key, record)| fightable(record).map(|_| key.clone()))
            })
            .expect("a fightable NPC in test data");
        (class_key, weapon_key, armor_key, npc_key)
    };
    // The Formulas document has no embedded simulator: its button opens the
    // standalone Tools > Combat Simulator document.
    let open_simulator_button = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.formula.as_ref())
        .map(|formula| formula.open_simulator_button)
        .expect("Formulas document has an Open Combat Simulator button");
    assert_eq!(
        h.ui()[open_simulator_button].caption(),
        "Open Combat Simulator"
    );
    h.click_widget(open_simulator_button);
    let _ = h.render();
    let sim_doc = DocKey::Simulator;
    assert!(
        h.app()
            .documents
            .iter()
            .any(|document| document.key == sim_doc && document.sim_doc.is_some()),
        "the button opens the standalone Combat Simulator document"
    );
    assert!(
        !h.app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.formula.as_ref())
            .is_some_and(|formula| {
                // The formulas doc is still open and active switch works.
                formula.items.is_empty()
            }),
        "Formulas document remains open"
    );
    // Selecting the same button again focuses the one simulator document.
    h.send(Msg::Document(DocumentMsg::Activate(doc.clone())));
    let _ = h.render();
    h.click_widget(open_simulator_button);
    let _ = h.render();
    assert_eq!(
        h.app()
            .documents
            .iter()
            .filter(|document| document.key == sim_doc)
            .count(),
        1,
        "opening the simulator from Formulas reuses one document"
    );

    for (pick, key) in [
        (FormulaPick::Class, Some(class_key.clone())),
        (FormulaPick::Weapon, Some(weapon_key.clone())),
        (FormulaPick::Armor, armor_key.clone()),
        (FormulaPick::Defender, Some(npc_key.clone())),
    ] {
        h.send(Msg::Sim(SimMsg::Picked {
            owner: sim_doc.clone(),
            pick,
            key,
        }));
    }
    // The class picker uses the existing reusable record picker.
    let class_button = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == sim_doc)
        .and_then(|document| document.sim_doc.as_ref())
        .map(|sim| sim.sim.class_button)
        .unwrap();
    let pick_list = h.app().ref_ui.picker.pick_list();
    h.click_widget(class_button);
    assert!(
        h.ui()[pick_list].is_open(),
        "class picker reuses the record picker"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    assert!(!h.ui()[pick_list].is_open());

    // Run 5000 rounds with seed 12345 and check the result table/histogram state.
    let run_button = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == sim_doc)
        .and_then(|document| document.sim_doc.as_ref())
        .map(|sim| sim.sim.run_button)
        .unwrap();
    for (msg, value) in [("rounds", 5000), ("seed", 12_345), ("party", 1)] {
        match msg {
            "rounds" => h.send(Msg::Sim(SimMsg::Rounds {
                owner: sim_doc.clone(),
                value,
            })),
            "seed" => h.send(Msg::Sim(SimMsg::Seed {
                owner: sim_doc.clone(),
                value,
            })),
            _ => h.send(Msg::Sim(SimMsg::Party {
                owner: sim_doc.clone(),
                value,
            })),
        }
    }
    h.click_widget(run_button);
    let (result_grid, result) = {
        let sim = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == sim_doc)
            .and_then(|document| document.sim_doc.as_ref())
            .expect("simulator document");
        let result = sim.sim.last_result.clone().expect("simulator result");
        assert!(result.hits > 0);
        assert!(result.damage_avg > 0.0);
        assert!(result.histogram.len() > 1);
        assert_eq!(result.rounds, 5000);
        assert_eq!(result.seed, 12_345);
        (sim.sim.result_grid, result)
    };
    assert!(h.ui()[result_grid].rows() >= 5);
    assert!(
        h.ui()[result_grid].cell(0, 0).contains("Hit chance"),
        "result table shows hit chance"
    );
    // Class/weapon/NPC labels show real names.
    let (class_button, weapon_button, defender_button) = {
        let sim = &h
            .app()
            .documents
            .iter()
            .find(|document| document.key == sim_doc)
            .and_then(|document| document.sim_doc.as_ref())
            .expect("simulator document")
            .sim;
        (sim.class_button, sim.weapon_button, sim.defender_button)
    };
    let captions = [
        h.ui()[class_button].caption().to_owned(),
        h.ui()[weapon_button].caption().to_owned(),
        h.ui()[defender_button].caption().to_owned(),
    ];
    assert!(captions[0].starts_with("Class: ") && captions[0] != "Class: (none)");
    assert!(captions[1].starts_with("Weapon: ") && captions[1] != "Weapon: (none)");
    assert!(captions[2].starts_with("NPC: ") && captions[2] != "NPC: (none)");
    assert!(result.exp_per_kill >= 0);

    h.send(Msg::Document(DocumentMsg::Activate(doc.clone())));
    let _ = h.render();

    let _ = (form, status);

    // Render the required screenshot with the formula selected and simulator results.
    let snapshot = Path::new("/tmp/claude-1000/s/063824200243/scratchpad/f6-formulas.png");
    if let Some(parent) = snapshot.parent() {
        fs::create_dir_all(parent).expect("create scratch snapshot directory");
    }
    h.render()
        .save_png(snapshot)
        .expect("save Formulas document snapshot");
}

#[test]
fn m46_c1_combat_simulator_document_and_screenshots() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping M4.6 C1 combat simulator test: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping M4.6 C1 combat simulator test: client test data is missing");
        return;
    };
    let temp = TempDir::new("m46-c1-sim");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let initial_project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));

    // Pick test records: a fightable NPC, a weapon and armour, and attack/heal spells.
    let (npc_key, npc_name) = initial_project
        .tables
        .get("npcs")
        .into_iter()
        .flat_map(|npcs| npcs.iter())
        .find_map(|(key, record)| {
            let npc = NpcStats::from_record(&initial_project, None, record);
            (initial_project.npc_is_fightable(record) && !npc.name.trim().is_empty())
                .then(|| (key.clone(), npc.name.trim().to_owned()))
        })
        .expect("a fightable NPC in test data");
    let items = initial_project.tables.get("items").expect("items table");
    let weapon_key = items
        .iter()
        .find_map(|(key, record)| {
            let item = ItemStats::from_record(&initial_project, None, record);
            (item.item_type == 10 && (item.min_damage > 0 || item.max_damage > 0))
                .then(|| key.clone())
        })
        .expect("a weapon in test data");
    let armor_key = items
        .iter()
        .find_map(|(key, record)| {
            let item = ItemStats::from_record(&initial_project, None, record);
            (item.item_type == 12).then(|| key.clone())
        })
        .expect("armour in test data");
    let class_key = initial_project
        .tables
        .get("classes")
        .and_then(|classes| classes.keys().next().cloned())
        .expect("a class in test data");
    let spells = initial_project.tables.get("spells").expect("spells table");
    let heal_spell = spells
        .iter()
        .find_map(|(key, record)| {
            (SpellStats::from_record(&initial_project, None, record).skill_type == 0)
                .then(|| key.clone())
        })
        .expect("a heal spell in test data");
    let attack_spell = spells
        .iter()
        .find_map(|(key, record)| {
            (SpellStats::from_record(&initial_project, None, record).skill_type == 1)
                .then(|| key.clone())
        })
        .expect("an attack spell in test data");

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(
            h.wait_for_message(Duration::from_secs(30)),
            "project load did not deliver a message"
        );
    }
    // Give the simulator document the available centre height.
    h.send(Msg::View(ViewMsg::TogglePanel(PanelKind::Problems)));
    h.send(Msg::View(ViewMsg::TogglePanel(PanelKind::Output)));
    let _ = h.render();

    // 1. Tools > Combat Simulator opens one docked document.
    let sim_key = DocKey::Simulator;
    let sim_panel_id = sim_key.panel_id();
    h.send(Msg::Menu(MenuMsg::CombatSimulator));
    let _ = h.render();
    let dock = h.app().dock;
    assert_eq!(
        h.app()
            .documents
            .iter()
            .filter(|document| document.key == sim_key)
            .count(),
        1,
        "the Tools menu opens one Combat Simulator document"
    );
    assert_eq!(
        document_title(
            h.app().open.as_ref().map(|open| open.project.as_ref()),
            &sim_key
        ),
        "Combat Simulator"
    );
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(sim_panel_id.as_str())
    );
    let (attacker_rect, defender_rect, results_rect, initial_result) = {
        let sim_doc = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == sim_key)
            .and_then(|document| document.sim_doc.as_ref())
            .expect("simulator document");
        assert!(
            sim_doc.width > 500,
            "document laid out at width {}",
            sim_doc.width
        );
        assert!(
            sim_doc.height > 300,
            "document laid out at height {}",
            sim_doc.height
        );
        let result = sim_doc
            .sim
            .last_result
            .clone()
            .expect("initial simulator result");
        assert!(result.hits > 0);
        (
            h.widget_rect(sim_doc.sim.attacker_label)
                .expect("attacker label"),
            h.widget_rect(sim_doc.sim.defender_label)
                .expect("defender label"),
            h.widget_rect(sim_doc.sim.results_label)
                .expect("results label"),
            result,
        )
    };
    assert!(
        defender_rect.x > attacker_rect.x && defender_rect.y == attacker_rect.y,
        "attacker and defender columns sit side by side: {attacker_rect:?} vs {defender_rect:?}"
    );
    assert!(
        results_rect.y > attacker_rect.y,
        "results sit below the attacker column: {results_rect:?} vs {attacker_rect:?}"
    );
    assert!(initial_result.rounds > 0);

    // Resize re-layouts the document without losing the result.
    h.send(Msg::Sim(SimMsg::Resize {
        owner: sim_key.clone(),
    }));
    let _ = h.render();
    {
        let sim_doc = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == sim_key)
            .and_then(|document| document.sim_doc.as_ref())
            .expect("simulator document");
        assert!(sim_doc.sim.last_result.is_some());
    }

    // 2. Reopening focuses the existing document rather than making another.
    let formula_key = DocKey::Formulas;
    h.send(Msg::Document(DocumentMsg::Open(formula_key.clone())));
    let _ = h.render();
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(formula_key.panel_id().as_str())
    );
    h.send(Msg::Menu(MenuMsg::CombatSimulator));
    let _ = h.render();
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(sim_panel_id.as_str()),
        "opening the simulator again focuses the existing document"
    );
    assert_eq!(
        h.app()
            .documents
            .iter()
            .filter(|document| document.key == sim_key)
            .count(),
        1,
        "reopening does not create a second simulator document"
    );

    // 3. Context menu on an NPC row prefills it as the defender.
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::Simulate,
        node_key: format!("record:npcs:{npc_key}"),
    }));
    let _ = h.render();
    {
        let sim = &h
            .app()
            .documents
            .iter()
            .find(|document| document.key == sim_key)
            .and_then(|document| document.sim_doc.as_ref())
            .expect("simulator document")
            .sim;
        assert_eq!(sim.defender, Some(npc_key.clone()));
        assert_eq!(sim.mode, crate::sim_panel::SimMode::PlayerMeleeNpc);
        let result = sim.last_result.clone().expect("NPC-prefilled result");
        assert_eq!(result.defender_name.trim(), npc_name);
    }

    // Context menu on an item row equips it in its slot on the attacker.
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::Simulate,
        node_key: format!("record:items:{weapon_key}"),
    }));
    {
        let sim = &h
            .app()
            .documents
            .iter()
            .find(|document| document.key == sim_key)
            .and_then(|document| document.sim_doc.as_ref())
            .expect("simulator document")
            .sim;
        let slot = EquipSlot::Weapon;
        assert_eq!(sim.equipment.get(&slot), Some(&Some(weapon_key.clone())));
        assert_eq!(sim.mode, crate::sim_panel::SimMode::PlayerMeleeNpc);
        assert!(sim.last_result.is_some(), "item context runs the simulator");
    }
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::Simulate,
        node_key: format!("record:items:{armor_key}"),
    }));
    {
        let sim = &h
            .app()
            .documents
            .iter()
            .find(|document| document.key == sim_key)
            .and_then(|document| document.sim_doc.as_ref())
            .expect("simulator document")
            .sim;
        let slot = EquipSlot::Armor;
        assert_eq!(sim.equipment.get(&slot), Some(&Some(armor_key.clone())));
        assert_eq!(sim.defender, Some(npc_key.clone()));
    }
    h.send(Msg::Sim(SimMsg::Picked {
        owner: sim_key.clone(),
        pick: FormulaPick::Class,
        key: Some(class_key.clone()),
    }));
    let run_button = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == sim_key)
        .and_then(|document| document.sim_doc.as_ref())
        .expect("simulator document")
        .sim
        .run_button;
    let _ = h.render();
    h.click_widget(run_button);
    let _ = h.render();

    // Required screenshot: an NPC defender and a geared attacker with results shown.
    save_app_screenshot(&mut h, "m46-c1-simulator.png");

    // 4. Every equipment slot selector lists only items whose type fits the slot,
    // with the item's icon and name and no raw ids.
    let project = h.app().open.as_ref().expect("open project").project.clone();
    let item_table = project.tables.get("items").expect("items table");
    for slot in EquipSlot::ALL {
        h.send(Msg::Sim(SimMsg::Pick {
            owner: sim_key.clone(),
            pick: FormulaPick::Slot(slot),
        }));
        let pick = h.app().ref_ui.picker.pick_list();
        assert!(h.ui()[pick].is_open(), "picker for {slot:?} opens");
        let entries = h
            .app()
            .ref_ui
            .picker
            .entries()
            .expect("active picker session")
            .to_vec();
        let expected: BTreeSet<Key> = item_table
            .iter()
            .filter(|(_, record)| project.item_equip_slot_kind(record) == Some(slot.kind()))
            .map(|(key, _)| key.clone())
            .collect();
        let actual: BTreeSet<Key> = entries
            .iter()
            .filter_map(|entry| entry.key.clone())
            .collect();
        assert_eq!(
            actual,
            expected,
            "slot {slot:?} lists only items with equip_slot {}",
            slot.kind().name()
        );
        for entry in &entries {
            let Some(key) = &entry.key else {
                assert_eq!(entry.label, "(none)");
                continue;
            };
            let record = item_table.get(key).expect("listed item exists");
            let item = ItemStats::from_record(&project, Some(key.clone()), record);
            let expected_name = if item.name.trim().is_empty() {
                "Unnamed item".to_owned()
            } else {
                item.name.trim().to_owned()
            };
            assert_eq!(entry.label, expected_name, "entry shows the item name");
            assert!(
                entry.detail.is_none(),
                "item selector entries show no raw ids: {entry:?}"
            );
            assert!(
                entry.icon_key.is_some(),
                "item selector entry carries its icon: {entry:?}"
            );
        }
        h.press_key(InputKey::Escape, Modifiers::NONE);
        assert!(!h.ui()[pick].is_open());
    }
    // Required screenshot: the weapon slot selector open with filtered items.
    h.send(Msg::Sim(SimMsg::Pick {
        owner: sim_key.clone(),
        pick: FormulaPick::Slot(EquipSlot::Weapon),
    }));
    for _ in 0..20 {
        if !h.wait_for_message(Duration::from_millis(50)) {
            break;
        }
    }
    let _ = h.render();
    save_app_screenshot(&mut h, "m46-c1-slot-filter.png");
    h.press_key(InputKey::Escape, Modifiers::NONE);

    // 5. The item editor has no simulator-only Combat tab; the NPC Combat tab
    // remains for its combat fields without an embedded simulator.
    let item_doc = DocKey::Record {
        table: "items".to_owned(),
        key: weapon_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(item_doc.clone())));
    let _ = h.render();
    let item_captions = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == item_doc)
        .and_then(|document| document.editor.as_ref())
        .expect("item editor")
        .tab_captions();
    assert_eq!(
        item_captions,
        vec!["General".to_owned(), "Stats".to_owned()],
        "item editor has General and Stats tabs (no Combat/Equipment tabs)"
    );
    let npc_doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: npc_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(npc_doc.clone())));
    let _ = h.render();
    let npc_captions = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == npc_doc)
        .and_then(|document| document.editor.as_ref())
        .expect("NPC editor")
        .tab_captions();
    assert!(
        npc_captions.iter().any(|caption| caption == "Combat"),
        "NPC keeps its Combat fields tab: {npc_captions:?}"
    );
    assert!(
        h.app()
            .documents
            .iter()
            .find(|document| document.key == npc_doc)
            .is_some_and(|document| document.sim_doc.is_none()),
        "NPC Combat tab has no embedded simulator document"
    );
    select_doc_tab(&mut h, &npc_doc, "Combat");
    let _ = h.render();

    // 6. All four modes still run in the standalone document.
    h.send(Msg::Document(DocumentMsg::Activate(sim_key.clone())));
    let _ = h.render();
    let run = |h: &mut Harness<App>, mode: crate::sim_panel::SimMode| {
        h.send(Msg::Sim(SimMsg::Mode {
            owner: sim_key.clone(),
            row: mode.index(),
        }));
        h.send(Msg::Sim(SimMsg::Run {
            owner: sim_key.clone(),
        }));
    };
    run(&mut h, crate::sim_panel::SimMode::PlayerMeleeNpc);
    {
        let result = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == sim_key)
            .and_then(|document| document.sim_doc.as_ref())
            .and_then(|document| document.sim.last_result.clone())
            .expect("player melee result");
        assert!(result.hits > 0);
    }
    run(&mut h, crate::sim_panel::SimMode::NpcMeleePlayer);
    {
        let result = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == sim_key)
            .and_then(|document| document.sim_doc.as_ref())
            .and_then(|document| document.sim.last_result.clone())
            .expect("NPC melee result");
        assert!(result.hits > 0);
    }
    h.send(Msg::Sim(SimMsg::Mode {
        owner: sim_key.clone(),
        row: crate::sim_panel::SimMode::SpellNpc.index(),
    }));
    h.send(Msg::Sim(SimMsg::Picked {
        owner: sim_key.clone(),
        pick: FormulaPick::Spell,
        key: Some(attack_spell.clone()),
    }));
    h.send(Msg::Sim(SimMsg::Run {
        owner: sim_key.clone(),
    }));
    {
        let sim = &h
            .app()
            .documents
            .iter()
            .find(|document| document.key == sim_key)
            .and_then(|document| document.sim_doc.as_ref())
            .expect("simulator document")
            .sim;
        assert!(sim.last_result.is_some(), "spell vs NPC result");
    }
    h.send(Msg::Sim(SimMsg::Mode {
        owner: sim_key.clone(),
        row: crate::sim_panel::SimMode::Heal.index(),
    }));
    h.send(Msg::Sim(SimMsg::Picked {
        owner: sim_key.clone(),
        pick: FormulaPick::Spell,
        key: Some(heal_spell.clone()),
    }));
    h.send(Msg::Sim(SimMsg::Run {
        owner: sim_key.clone(),
    }));
    {
        let sim = &h
            .app()
            .documents
            .iter()
            .find(|document| document.key == sim_key)
            .and_then(|document| document.sim_doc.as_ref())
            .expect("simulator document")
            .sim;
        assert!(sim.last_heal.is_some(), "heal result");
    }

    // 7. Formula edits in the Formulas document are picked up by the simulator.
    h.send(Msg::Sim(SimMsg::Mode {
        owner: sim_key.clone(),
        row: crate::sim_panel::SimMode::PlayerMeleeNpc.index(),
    }));
    h.send(Msg::Sim(SimMsg::Run {
        owner: sim_key.clone(),
    }));
    let baseline = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == sim_key)
        .and_then(|document| document.sim_doc.as_ref())
        .and_then(|document| document.sim.last_result.clone())
        .expect("baseline melee result");
    let damage_row = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == formula_key)
        .and_then(|document| document.formula.as_ref())
        .and_then(|formula| {
            formula
                .items
                .iter()
                .position(|(field, _)| field.to_string() == "damage")
        })
        .expect("damage formula in Formulas document");
    h.send(Msg::Formula(FormulaMsg::Select {
        doc: formula_key.clone(),
        row: damage_row,
    }));
    h.send(Msg::Formula(FormulaMsg::ExpressionChanged {
        doc: formula_key.clone(),
        text: "1".to_owned(),
    }));
    h.run_timers();
    let edited = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == sim_key)
        .and_then(|document| document.sim_doc.as_ref())
        .and_then(|document| document.sim.last_result.clone())
        .expect("result after formula edit");
    assert!(
        edited.damage_max <= 1 && baseline.damage_max > 1,
        "formula edit changes simulator damage: baseline {:?} vs edited {:?}",
        baseline.damage_max,
        edited.damage_max
    );
}

#[test]
fn combat_sim_spell_picker_filters_by_mode() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping combat_sim_spell_picker_filters_by_mode: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping combat_sim_spell_picker_filters_by_mode: client test data is missing");
        return;
    };
    let temp = TempDir::new("sim-spell-picker");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let initial_project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let spells = initial_project.tables.get("spells").expect("spells table");
    let heal_spells: BTreeSet<Key> = spells
        .iter()
        .filter(|(_, record)| {
            SpellStats::from_record(&initial_project, None, record).skill_type == 0
        })
        .map(|(key, _)| key.clone())
        .collect();
    let attack_spells: BTreeSet<Key> = spells
        .iter()
        .filter(|(_, record)| {
            SpellStats::from_record(&initial_project, None, record).skill_type == 1
        })
        .map(|(key, _)| key.clone())
        .collect();
    assert!(!heal_spells.is_empty(), "test data has heal spells");
    assert!(!attack_spells.is_empty(), "test data has attack spells");
    let _hooks = TestHooks::set(Some(config), Some(project_dir));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    assert!(
        h.wait_for_message(Duration::from_secs(30)),
        "project load did not deliver a message"
    );
    let doc = DocKey::Simulator;
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();

    // Heal mode lists only Heal (SkillType 0) spells.
    h.send(Msg::Sim(SimMsg::Mode {
        owner: doc.clone(),
        row: crate::sim_panel::SimMode::Heal.index(),
    }));
    h.send(Msg::Sim(SimMsg::Pick {
        owner: doc.clone(),
        pick: FormulaPick::Spell,
    }));
    let pick = h.app().ref_ui.picker.pick_list();
    assert!(h.ui()[pick].is_open(), "Heal spell picker opens");
    let entries = h
        .app()
        .ref_ui
        .picker
        .entries()
        .expect("active picker session")
        .to_vec();
    let actual_heal: BTreeSet<Key> = entries
        .iter()
        .filter_map(|entry| entry.key.clone())
        .collect();
    assert_eq!(
        actual_heal, heal_spells,
        "Heal mode lists only Heal (SkillType 0) spells"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    assert!(!h.ui()[pick].is_open());

    // Spell -> NPC mode lists only Attack (SkillType 1) spells.
    h.send(Msg::Sim(SimMsg::Mode {
        owner: doc.clone(),
        row: crate::sim_panel::SimMode::SpellNpc.index(),
    }));
    h.send(Msg::Sim(SimMsg::Pick {
        owner: doc.clone(),
        pick: FormulaPick::Spell,
    }));
    assert!(h.ui()[pick].is_open(), "Spell -> NPC picker opens");
    let entries = h
        .app()
        .ref_ui
        .picker
        .entries()
        .expect("active picker session")
        .to_vec();
    let actual_attack: BTreeSet<Key> = entries
        .iter()
        .filter_map(|entry| entry.key.clone())
        .collect();
    assert_eq!(
        actual_attack, attack_spells,
        "Spell -> NPC mode lists only Attack (SkillType 1) spells"
    );
}
