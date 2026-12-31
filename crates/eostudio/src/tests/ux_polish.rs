//! UX polish review screenshots (U10, U31-U35 and the record-label sweep).

use super::harness::*;

fn settle(h: &mut Harness<App>) {
    h.paint();
    h.paint();
}

fn shot(h: &mut Harness<App>, size: &str, name: &str) {
    settle(h);
    save_app_screenshot(h, &format!("ux-polish-{size}-{name}.png"));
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
    {
        let __r = h.ui().form_rect(form).unwrap_or_default();
        h.ui().set_form_bounds(form, __r.x, __r.y, width, height)
    };
    settle(&mut h);
    Some((h, temp, hooks))
}

fn capture_size(width: i32, height: i32, size: &str) {
    // Start page without a project: the Project tree filter is hidden.
    let temp = TempDir::new(&format!("ux-polish-start-{size}"));
    let config = temp.path.join("config");
    fs::create_dir_all(&config).expect("create config");
    let hooks = TestHooks::set(Some(config), None);
    let mut h = Harness::<App>::new(width as u32, height as u32).expect("a GPU adapter");
    let form = h.app().form;
    {
        let __r = h.ui().form_rect(form).unwrap_or_default();
        h.ui().set_form_bounds(form, __r.x, __r.y, width, height)
    };
    shot(&mut h, size, "start");
    drop(h);
    drop(hooks);

    let Some((mut h, _temp, _hooks)) = open_project(&format!("ux-polish-{size}"), width, height)
    else {
        return;
    };
    let project = h.app().open.as_ref().expect("project").project.clone();

    shot(&mut h, size, "tree");

    // About dialog: even spacing, plain MIT licence.
    h.send(Msg::Help(HelpMsg::About));
    shot(&mut h, size, "about");
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);

    // Item and NPC preview labels.
    let item_key = m47_v1_sorted_keys(&project, "items")
        .into_iter()
        .find(|key| {
            project
                .tables
                .get("items")
                .and_then(|items| items.get(key))
                .is_some_and(|record| {
                    let previews = project.item_previews(record);
                    previews.contains(&eostudio_core::schema::PreviewPane::Inventory)
                        && previews.contains(&eostudio_core::schema::PreviewPane::Ground)
                        && previews.contains(&eostudio_core::schema::PreviewPane::Equipment)
                })
        })
        .or_else(|| m47_v1_sorted_keys(&project, "items").first().cloned())
        .expect("an item");
    let item_doc = m47_v1_open_record(&mut h, "items", &item_key);
    w2_settle_thumbs(&mut h);
    w2_scroll_top(&mut h, &item_doc);
    shot(&mut h, size, "item");

    m47_v1_close_all_docs(&mut h);
    let npc_key = m47_v1_sorted_keys(&project, "npcs")
        .first()
        .cloned()
        .expect("an npc");
    let npc_doc = m47_v1_open_record(&mut h, "npcs", &npc_key);
    w2_settle_thumbs(&mut h);
    w2_scroll_top(&mut h, &npc_doc);
    shot(&mut h, size, "npc");

    // Spell effect preview group caption.
    m47_v1_close_all_docs(&mut h);
    let spell_key = m47_v1_sorted_keys(&project, "spells")
        .first()
        .cloned()
        .expect("a spell");
    let spell_doc = m47_v1_open_record(&mut h, "spells", &spell_key);
    w2_settle_thumbs(&mut h);
    w2_scroll_top(&mut h, &spell_doc);
    shot(&mut h, size, "spell");

    // Inn group captions.
    m47_v1_close_all_docs(&mut h);
    let inn_key = u1_find_inn_with_map(&project)
        .or_else(|| m47_v1_sorted_keys(&project, "inns").first().cloned())
        .expect("an inn");
    let inn_doc = m47_v1_open_record(&mut h, "inns", &inn_key);
    w2_settle_thumbs(&mut h);
    w2_scroll_top(&mut h, &inn_doc);
    shot(&mut h, size, "inn");

    // Class Stat Curve tab caption.
    m47_v1_close_all_docs(&mut h);
    let class_key = m47_v1_sorted_keys(&project, "classes")
        .first()
        .cloned()
        .expect("a class");
    let class_doc = m47_v1_open_record(&mut h, "classes", &class_key);
    w2_settle_thumbs(&mut h);
    m47_v1_select_tab(&mut h, &class_doc, "Stat Curve");
    shot(&mut h, size, "class-stat-curve");

    // Skill master grid: clear headers, distributed widths, dashes.
    m47_v1_close_all_docs(&mut h);
    let (master_key, master_row) = u1_find_skill_master(&project)
        .or_else(|| {
            m47_v1_sorted_keys(&project, "skill_masters")
                .first()
                .cloned()
                .map(|key| (key, 0))
        })
        .expect("a skill master");
    let master_doc = m47_v1_open_record(&mut h, "skill_masters", &master_key);
    if let Some(grid) = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == master_doc)
        .and_then(|document| document.editor.as_ref())
        .and_then(|editor| editor.grids.get(&FieldPath::new("skills")))
        .map(|grid| grid.grid)
    {
        h.ui()[grid].set_selected(Some((master_row, 0)));
    }
    h.send(Msg::Editor(EditorMsg::GridSelected {
        doc: master_doc.clone(),
        path: FieldPath::new("skills"),
        row: master_row,
    }));
    w2_settle_thumbs(&mut h);
    w2_scroll_top(&mut h, &master_doc);
    shot(&mut h, size, "skill-master");

    // Schema editor tab title.
    m47_v1_close_all_docs(&mut h);
    let schema_doc = DocKey::Schema("items".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(schema_doc)));
    settle(&mut h);
    shot(&mut h, size, "schema");

    // Graphics library filter placeholder.
    m47_v1_close_all_docs(&mut h);
    let _ = m47_v1_open_gfx(&mut h, "gfx024");
    w2_settle_thumbs(&mut h);
    shot(&mut h, size, "graphics");

    // Client strings filter placeholder, no separate label.
    m47_v1_close_all_docs(&mut h);
    let strings_file = project
        .client_files
        .keys()
        .find(|path| path.starts_with("strings/") && path.ends_with(".toml"))
        .cloned()
        .expect("a string table");
    h.send(Msg::Document(DocumentMsg::Open(DocKey::Text(strings_file))));
    settle(&mut h);
    shot(&mut h, size, "strings");

    // Find results bar with placeholder and no separate label.
    let find_panel = h.app().find_panel;
    h.ui().show_panel(find_panel);
    h.ui().activate_panel(find_panel);
    settle(&mut h);
    shot(&mut h, size, "find");
    h.ui().close_panel(find_panel);
    settle(&mut h);

    // Map editor: Entity List filter and Map Properties name placeholder.
    m47_v1_close_all_docs(&mut h);
    let map_schema = project.map_schema().expect("maps schema").clone();
    let map_key = project
        .map_documents
        .iter()
        .find_map(|(key, map)| {
            let name = eostudio_core::map_model::map_name(map, &map_schema);
            name.trim().is_empty().then(|| key.clone())
        })
        .or_else(|| find_town_map(&project))
        .or_else(|| find_map_with_ground(&project))
        .or_else(|| project.map_documents.keys().next().cloned())
        .expect("a map");
    let map_doc = m47_v1_open_map(&mut h, &map_key);
    w2_settle_thumbs(&mut h);
    if h.app()
        .properties_dock
        .as_ref()
        .and_then(|dock| {
            dock.widgets.iter().find_map(|widget| match widget {
                crate::map_edit::properties::HeaderWidget::Text { field, edit }
                    if field == "name" =>
                {
                    Some(*edit)
                }
                _ => None,
            })
        })
        .is_some_and(|edit| !h.ui()[edit].text().trim().is_empty())
    {
        h.send(Msg::Map(MapMsg::HeaderEdit {
            doc: map_doc.clone(),
            path: FieldPath::new("name"),
            value: Value::Str(String::new()),
            coalesce: false,
        }));
        settle(&mut h);
    }
    if let Some(panel) = h.app().entity_list_dock.as_ref().map(|dock| dock.panel) {
        h.ui().activate_panel(panel);
        settle(&mut h);
        shot(&mut h, size, "map-entities");
    }
    if let Some(panel) = h.app().properties_dock.as_ref().map(|dock| dock.panel) {
        h.ui().activate_panel(panel);
        settle(&mut h);
        shot(&mut h, size, "map-properties-unnamed");
    }
}

#[test]
#[ignore = "UX polish review screenshots (writes ux-polish-*.png to target/review; run with --ignored)"]
fn ux_polish_review_screenshots() {
    if eostudio_testdata::server().is_none() || eostudio_testdata::client().is_none() {
        eprintln!("skipping ux_polish_review_screenshots: test data is missing");
        return;
    }
    for (width, height, size) in [(1024, 768, "1024"), (1920, 1080, "1920")] {
        capture_size(width, height, size);
    }
}

// ---------------------------------------------------------------------------
// r4-texts: review screenshots for the four text editors at both sizes.
// ---------------------------------------------------------------------------

#[test]
#[ignore = "r4-texts review screenshots (writes r4-text-*.png to target/review; run with --ignored)"]
fn r4_text_editor_screenshots() {
    if eostudio_testdata::server().is_none() || eostudio_testdata::client().is_none() {
        eprintln!("skipping r4_text_editor_screenshots: test data is missing");
        return;
    }
    for (width, height, size) in [(1024, 768, "1024x768"), (1920, 1080, "1920x1080")] {
        let Some((mut h, _temp, _hooks, _project)) =
            open_review_project(&format!("r4-text-shots-{size}"), width, height)
        else {
            return;
        };
        let shot = |h: &mut Harness<App>, name: &str| {
            h.paint();
            h.paint();
            save_app_screenshot(h, &format!("r4-text-{name}-{size}.png"));
        };

        // Formulas: long expression wraps, helper list and level comparison.
        h.send(Msg::Document(DocumentMsg::Open(DocKey::Formulas)));
        h.paint();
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
                    .position(|(field, _)| field.to_string() == "exp_to_level")
            })
        {
            h.send(Msg::Formula(FormulaMsg::Select {
                doc: DocKey::Formulas,
                row,
            }));
            h.send(Msg::Formula(FormulaMsg::ExpressionChanged {
                doc: DocKey::Formulas,
                text: "1".to_owned(),
            }));
            h.paint();
            h.send(Msg::Menu(MenuMsg::Save));
        }
        shot(&mut h, "formulas");
        // A formula with a mistake: squiggle and a Problems entry.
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
            h.send(Msg::Formula(FormulaMsg::ExpressionChanged {
                doc: DocKey::Formulas,
                text: "accuracy + nope".to_owned(),
            }));
            h.paint();
            h.run_timers_after(Duration::from_millis(300));
            let deadline = Instant::now() + Duration::from_secs(10);
            while !h
                .app()
                .problem_state
                .all()
                .iter()
                .any(|problem| problem.code == eostudio_core::validate::FORMULA_UNKNOWN_NAME)
            {
                if Instant::now() >= deadline {
                    break;
                }
                let _ = h.wait_for_message(Duration::from_millis(100));
            }
            let category =
                crate::display::problem_category(eostudio_core::validate::FORMULA_UNKNOWN_NAME);
            if let Some(index) = h
                .app()
                .problem_state
                .rule_categories
                .iter()
                .position(|name| name == &category)
            {
                h.send(Msg::Problems(crate::msg::ProblemsMsg::SetRuleFilter(Some(
                    index + 1,
                ))));
            }
            shot(&mut h, "formulas-mistake");
            h.send(Msg::Problems(crate::msg::ProblemsMsg::ClearFilters));
            // Put the formula back and save so closing the documents needs no prompt.
            h.send(Msg::Formula(FormulaMsg::ResetDefault {
                doc: DocKey::Formulas,
            }));
            h.paint();
            h.send(Msg::Menu(MenuMsg::Save));
            h.paint();
            h.run_timers_after(Duration::from_millis(300));
        }
        m47_v1_close_all_docs(&mut h);

        // Client Strings translator view.
        h.send(Msg::Document(DocumentMsg::Open(DocKey::Text(
            "strings/dat005.toml".to_owned(),
        ))));
        h.paint();
        shot(&mut h, "strings");
        m47_v1_close_all_docs(&mut h);

        // Help page editor with its buttons and preview.
        h.send(Msg::Document(DocumentMsg::Open(DocKey::Text(
            "help/index.txt".to_owned(),
        ))));
        h.paint();
        shot(&mut h, "help");
        m47_v1_close_all_docs(&mut h);

        // Schema fields table and the Add Field dialog.
        let schema = DocKey::Schema("items".to_owned());
        h.send(Msg::Document(DocumentMsg::Open(schema.clone())));
        h.paint();
        h.paint();
        shot(&mut h, "schema");
        h.send(Msg::Schema(crate::msg::SchemaMsg::AddField {
            doc: schema.clone(),
            name: None,
        }));
        h.paint();
        h.send(Msg::Schema(crate::msg::SchemaMsg::AddFieldOption {
            doc: schema.clone(),
            key: crate::msg::AddFieldOption::Label,
            value: "Mana Regen".to_owned(),
        }));
        h.send(Msg::Schema(crate::msg::SchemaMsg::AddFieldOption {
            doc: schema.clone(),
            key: crate::msg::AddFieldOption::Ref,
            value: "spells".to_owned(),
        }));
        h.send(Msg::Schema(crate::msg::SchemaMsg::AddFieldOption {
            doc: schema.clone(),
            key: crate::msg::AddFieldOption::Store,
            value: "vanilla".to_owned(),
        }));
        h.paint();
        h.paint();
        assert!(
            h.app()
                .documents
                .iter()
                .find(|document| document.key == schema)
                .and_then(|document| document.schema_doc.as_ref())
                .is_some_and(|state| state.add_field_dialog.is_some()),
            "Add Field dialog is open for the review picture"
        );
        shot(&mut h, "schema-add-field");
        h.send(Msg::Schema(crate::msg::SchemaMsg::AddFieldResult {
            doc: schema.clone(),
            result: bevel::ModalResult::Cancel,
        }));
        h.paint();
        m47_v1_close_all_docs(&mut h);
    }
}
