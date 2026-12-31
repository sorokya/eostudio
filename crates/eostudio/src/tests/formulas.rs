use super::harness::*;

#[test]
fn formulas_document_edit_error_fix_undo_and_save() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping formulas_document_edit_error_fix_undo_and_save: test data is missing");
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
    h.press_key(InputKey::Char('a'), command_modifiers());
    h.type_text("accuracy <");
    assert!(
        h.ui()[err_label].is_visible(),
        "parse error should be visible"
    );
    let error_text = h.ui()[err_label].caption().to_owned();
    assert!(
        error_text.contains("can't be read") || error_text.contains("can't be calculated"),
        "{error_text}"
    );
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
    h.press_key(InputKey::Char('a'), command_modifiers());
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

    // Undo walks back word by word to the default; redo restores the edit.
    let default_expr = eostudio_core::formulas::Formulas::default_expr(
        &eostudio_core::formulas::FormulaField::Named("hit_rate".into()),
    )
    .expect("default hit_rate");
    let mut undo_steps = 0;
    while {
        let open = h.app().open.as_ref().unwrap();
        open.project
            .formulas
            .get(&eostudio_core::formulas::FormulaField::Named(
                "hit_rate".into(),
            ))
            .is_some_and(|expr| expr != default_expr)
    } && undo_steps < 20
    {
        h.send(Msg::Menu(MenuMsg::Undo));
        h.paint();
        undo_steps += 1;
    }
    assert_eq!(
        h.app().open.as_ref().unwrap().project.formulas.get(
            &eostudio_core::formulas::FormulaField::Named("hit_rate".into())
        ),
        Some(default_expr.as_str()),
        "undo should restore the default hit_rate expression"
    );
    assert!(undo_steps > 1, "typing is undone by words, not one session");
    for _ in 0..undo_steps {
        h.send(Msg::Menu(MenuMsg::Redo));
        h.paint();
    }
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

    // Undo removes one typed word at a time.
    h.focus_widget(expr_edit);
    h.press_key(InputKey::Char('a'), command_modifiers());
    h.type_text("1 2");
    h.paint();
    h.send(Msg::Menu(MenuMsg::Undo));
    h.paint();
    let after_word_undo = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .formulas
        .get(&eostudio_core::formulas::FormulaField::Named(
            "hit_rate".into(),
        ))
        .map(str::to_owned)
        .unwrap_or_default();
    assert_eq!(
        after_word_undo, "1 ",
        "undo removes the last word, not one letter and not the whole typing"
    );

    // The Tools menu keeps Options and has no simulator entry.
    open_main_menu(&mut h, 't');
    h.paint();
    let tools: Vec<String> = h
        .menu_items()
        .into_iter()
        .map(|(caption, _)| caption.replace('&', ""))
        .collect();
    assert!(
        tools.iter().any(|caption| caption.contains("Options")),
        "Tools menu has Options: {tools:?}"
    );
    assert!(
        !tools
            .iter()
            .any(|caption| caption.to_lowercase().contains("simulat")),
        "Tools menu has no simulator entry: {tools:?}"
    );
    save_app_screenshot(&mut h, "fb5-nosim-tools-menu.png");
    h.press_key(InputKey::Escape, Modifiers::NONE);
    h.paint();
    save_app_screenshot(&mut h, "fb5-nosim-formulas.png");
}

#[test]
#[ignore = "fb5-nosim screen review screenshots (run with --ignored)"]
fn fb5_nosim_formulas_layout_screenshots() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping fb5_nosim_formulas_layout_screenshots: test data is missing");
        return;
    };
    for (width, height) in [(1024, 768), (1920, 1080)] {
        let temp = TempDir::new(&format!("fb5-nosim-formulas-{width}"));
        let config = temp.path.join("config");
        let project_dir = temp.path.join("project");
        fs::create_dir_all(&config).expect("create test config directory");
        import_test_project(&server, &project_dir);
        let _hooks = TestHooks::set(Some(config), Some(project_dir));
        let mut h = Harness::<App>::new(width, height).expect("a GPU adapter");
        assert!(
            h.wait_for_message(Duration::from_secs(30)),
            "project load did not deliver a message"
        );
        let main_form = h.app().form;
        {
            let __r = h.ui().form_rect(main_form).unwrap_or_default();
            h.ui()
                .set_form_bounds(main_form, __r.x, __r.y, width as i32, height as i32)
        };
        h.paint();
        h.paint();
        h.send(Msg::Document(DocumentMsg::Open(DocKey::Formulas)));
        h.paint();
        h.paint();
        save_app_screenshot(&mut h, &format!("fb5-nosim-formulas-{width}x{height}.png"));
    }
}

// ---------------------------------------------------------------------------
// W8: result directly under the sample variables, reset with the expression,
// and expression scrolling instead of mid-token wrapping.
// ---------------------------------------------------------------------------

#[test]
fn w8_formula_editor_result_position_reset_and_scrolling_both_sizes() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!(
            "skipping w8_formula_editor_result_position_reset_and_scrolling_both_sizes: test data is missing"
        );
        return;
    };
    for (width, height) in [(1024i32, 768i32), (1920, 1080)] {
        let label = format!("{width}x{height}");
        let temp = TempDir::new(&format!("w8-formulas-{width}"));
        let config = temp.path.join("config");
        let project_dir = temp.path.join("project");
        fs::create_dir_all(&config).expect("create config");
        import_test_project(&server, &project_dir);
        let _hooks = TestHooks::set(Some(config), Some(project_dir));
        let mut h = Harness::<App>::new(width as u32, height as u32).expect("a GPU adapter");
        assert!(
            h.wait_for_message(Duration::from_secs(30)),
            "project load did not deliver a message"
        );
        let form = h.app().form;
        {
            let __r = h.ui().form_rect(form).unwrap_or_default();
            h.ui().set_form_bounds(form, __r.x, __r.y, width, height)
        };
        h.paint();
        let doc = DocKey::Formulas;
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        h.paint();
        h.paint();
        let hit_rate = h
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
            .expect("hit_rate formula");
        h.send(Msg::Formula(FormulaMsg::Select {
            doc: doc.clone(),
            row: hit_rate,
        }));
        h.paint();
        h.paint();
        let state = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.formula.as_ref())
            .expect("formulas document");
        let (
            scroll,
            list_group,
            expression_group,
            sample_group,
            expression_edit,
            variables_grid,
            result_label,
            reset_button,
            reset_samples_button,
            doc_label,
            error_label,
        ) = (
            state.scroll,
            state.list_group,
            state.formula_group,
            state.sample_group,
            state.expression_edit,
            state.variables_grid,
            state.result_label,
            state.reset_button,
            state.reset_samples_button,
            state.doc_label,
            state.error_label,
        );
        let scroll_rect = h.widget_rect(scroll).expect("formulas scroll");
        let list_rect = h.widget_rect(list_group).expect("Formulas group");
        let expr_group_rect = h.widget_rect(expression_group).expect("Expression group");
        let sample_group_rect = h.widget_rect(sample_group).expect("Sample Values group");
        let expression_rect = h.widget_rect(expression_edit).expect("expression edit");
        let grid_rect = h.widget_rect(variables_grid).expect("variables grid");
        let result_rect = h.widget_rect(result_label).expect("result label");
        let reset_rect = h.widget_rect(reset_button).expect("reset formula");
        let reset_samples_rect = h
            .widget_rect(reset_samples_button)
            .expect("reset sample values");
        assert_eq!(
            h.ui()[list_group].caption(),
            "Formulas",
            "{label}: matching group caption"
        );
        assert_eq!(
            h.ui()[expression_group].caption(),
            "Expression",
            "{label}: matching group caption"
        );
        assert_eq!(
            h.ui()[sample_group].caption(),
            "Sample Values",
            "{label}: matching group caption"
        );
        for (name, rect) in [
            ("Formulas", list_rect),
            ("Expression", expr_group_rect),
            ("Sample Values", sample_group_rect),
        ] {
            assert!(
                rect.x >= scroll_rect.x
                    && rect.y >= scroll_rect.y
                    && rect.right() <= scroll_rect.right()
                    && rect.bottom() <= scroll_rect.bottom(),
                "{label}: {name} group {rect:?} is clipped by the pane {scroll_rect:?}"
            );
        }
        assert!(
            expr_group_rect.right() <= sample_group_rect.x,
            "{label}: Expression and Sample Values sit side by side without overlap"
        );
        // The result is directly under the variables grid in the same column.
        assert!(
            result_rect.x >= grid_rect.x - 1 && result_rect.right() <= grid_rect.right() + 1,
            "{label}: result {result_rect:?} is not aligned with the variables grid {grid_rect:?}"
        );
        assert!(
            result_rect.y >= grid_rect.bottom() && result_rect.y - grid_rect.bottom() <= 12,
            "{label}: result {result_rect:?} is not directly under the variables grid {grid_rect:?}"
        );
        assert!(
            result_rect.x >= expression_rect.right() && result_rect.y < sample_group_rect.bottom(),
            "{label}: result {result_rect:?} is not next to the variables"
        );
        assert!(
            h.ui()[result_label].is_bold(),
            "{label}: the result label is bold"
        );
        assert!(
            h.ui()[result_label].caption().starts_with("Result: "),
            "{label}: result caption: {}",
            h.ui()[result_label].caption()
        );
        // Reset formula belongs to the Expression group, not below the sample grid.
        assert!(
            reset_rect.x >= expr_group_rect.x
                && reset_rect.y >= expr_group_rect.y
                && reset_rect.right() <= expr_group_rect.right()
                && reset_rect.bottom() <= expr_group_rect.bottom(),
            "{label}: Reset Formula {reset_rect:?} is not in the Expression group {expr_group_rect:?}"
        );
        assert!(
            !(reset_rect.x >= sample_group_rect.x && reset_rect.x < sample_group_rect.right()),
            "{label}: Reset Formula {reset_rect:?} sits under the sample values"
        );
        assert_eq!(
            h.ui()[reset_button].caption(),
            "Reset Formula to Default",
            "{label}: plain reset caption"
        );
        assert!(
            h.ui()[reset_button].hint().contains("Hit chance"),
            "{label}: reset tooltip names the selected formula: {}",
            h.ui()[reset_button].hint()
        );
        assert!(
            reset_samples_rect.x >= sample_group_rect.x
                && reset_samples_rect.right() <= sample_group_rect.right()
                && reset_samples_rect.y >= grid_rect.bottom(),
            "{label}: Reset Sample Values {reset_samples_rect:?} is with the sample grid {grid_rect:?}"
        );
        // Long expressions wrap so the whole formula stays readable.
        assert!(
            h.ui()[expression_edit].is_word_wrap(),
            "{label}: long expressions wrap instead of running off one line"
        );
        assert_eq!(
            h.ui()[expression_edit].scroll_bars(),
            bevel::ScrollBars::Vertical,
            "{label}: the expression editor scrolls vertically"
        );
        let full_expression = h.ui()[expression_edit].text().to_owned();
        assert!(
            full_expression.contains("target_evade"),
            "{label}: expression text is complete: {full_expression:?}"
        );
        assert!(
            h.ui()[doc_label].caption().len() > 10,
            "{label}: description is visible"
        );
        save_app_screenshot(&mut h, &format!("w8-editors-formula-{width}x{height}.png"));

        // Sample inputs can be reset without touching the formula.
        let original_result = h.ui()[result_label].caption().to_owned();
        h.send(Msg::Formula(FormulaMsg::VariableEdited {
            doc: doc.clone(),
            row: 0,
            text: "not a number".into(),
        }));
        h.paint();
        assert!(
            h.ui()[expression_edit].is_visible(),
            "{label}: expression remains visible"
        );
        let error = h.ui()[error_label].caption().to_owned();
        assert!(
            error.contains("number, true or false") && !error.contains("Parse error"),
            "{label}: plain sample error: {error}"
        );
        h.click_widget(reset_samples_button);
        h.paint();
        assert_eq!(
            h.ui()[result_label].caption(),
            original_result,
            "{label}: Reset Sample Values restores the preview"
        );
        let formula_expr = h
            .app()
            .open
            .as_ref()
            .expect("open project")
            .project
            .formulas
            .get(&eostudio_core::formulas::FormulaField::Named(
                "hit_rate".into(),
            ))
            .map(str::to_owned)
            .expect("hit_rate formula in project");
        assert_eq!(
            h.ui()[expression_edit].text(),
            formula_expr,
            "{label}: resetting samples leaves the expression alone"
        );
        // Reset Formula to Default sits with the expression and resets it.
        h.send(Msg::Formula(FormulaMsg::ExpressionChanged {
            doc: doc.clone(),
            text: "1".into(),
        }));
        h.paint();
        assert_eq!(h.ui()[result_label].caption(), "Result: 1");
        h.click_widget(reset_button);
        h.paint();
        assert!(
            h.ui()[expression_edit].text().contains("target_evade"),
            "{label}: Reset Formula to Default restores the default expression"
        );
    }
}

// ---------------------------------------------------------------------------
// r4-texts: formula validation, squiggles, completion, catalog, wrapping,
// level comparisons and build refusal.
// ---------------------------------------------------------------------------

#[test]
fn r4_formula_errors_problems_squiggles_wrapping_and_build_refusal() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping r4_formula_errors: test data is missing");
        return;
    };
    let temp = TempDir::new("r4-formula-errors");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config");
    import_test_project(&server, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1100, 760).expect("a GPU adapter");
    assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    let form = h.app().form;
    {
        let __r = h.ui().form_rect(form).unwrap_or_default();
        h.ui().set_form_bounds(form, __r.x, __r.y, 1100, 760)
    };
    let doc = DocKey::Formulas;
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    h.paint();
    h.paint();
    let hit_rate = h
        .app()
        .documents
        .iter()
        .find(|d| d.key == doc)
        .and_then(|d| d.formula.as_ref())
        .and_then(|f| {
            f.items
                .iter()
                .position(|(field, _)| field.to_string() == "hit_rate")
        })
        .expect("hit_rate formula");
    h.send(Msg::Formula(FormulaMsg::Select {
        doc: doc.clone(),
        row: hit_rate,
    }));
    h.paint();
    let expr_edit = h
        .app()
        .documents
        .iter()
        .find(|d| d.key == doc)
        .and_then(|d| d.formula.as_ref())
        .expect("formulas doc")
        .expression_edit;
    assert!(
        h.ui()[expr_edit].is_word_wrap(),
        "long formulas wrap instead of running off one line"
    );
    // Variables and functions complete with their meanings, and the clickable
    // catalogue lists them beside the formula.
    h.focus_widget(expr_edit);
    h.press_key(InputKey::Char('a'), command_modifiers());
    h.type_text("acc");
    h.press_key(InputKey::Char(' '), Modifiers::CTRL);
    h.paint();
    assert!(
        h.ui()[expr_edit].completion_open(),
        "completion opens on Ctrl+Space"
    );
    assert_eq!(
        h.ui()[expr_edit].completion_selected(),
        Some("accuracy"),
        "typing the start of a variable completes it"
    );
    h.press_key(InputKey::Enter, Modifiers::NONE);
    h.paint();
    assert!(
        h.ui()[expr_edit].text().starts_with("accuracy"),
        "completion inserts the variable: {:?}",
        h.ui()[expr_edit].text()
    );
    let (catalog_list, levels_grid) = {
        let formula = h
            .app()
            .documents
            .iter()
            .find(|d| d.key == doc)
            .and_then(|d| d.formula.as_ref())
            .expect("formulas doc");
        (formula.catalog_list, formula.levels_grid)
    };
    assert!(
        h.ui()[catalog_list].len() > 80,
        "the clickable list carries variables and functions"
    );
    h.send(Msg::Formula(FormulaMsg::InsertSymbol {
        doc: doc.clone(),
        name: "level".to_owned(),
        function: false,
    }));
    h.paint();
    assert!(
        h.ui()[expr_edit].text().contains("level"),
        "a clicked catalog name inserts into the expression"
    );

    // An unknown variable is marked while typing and reported in Problems.
    h.focus_widget(expr_edit);
    h.press_key(InputKey::Char('a'), command_modifiers());
    h.type_text("accuracy + nope");
    h.paint();
    assert!(
        !h.ui()[expr_edit].decorations().is_empty(),
        "the unknown name is squiggled while typing"
    );
    h.run_timers_after(Duration::from_millis(300));
    let deadline = Instant::now() + Duration::from_secs(10);
    while !h
        .app()
        .problem_state
        .all()
        .iter()
        .any(|problem| problem.message.contains("nope"))
    {
        assert!(Instant::now() < deadline, "formula validation timed out");
        let _ = h.wait_for_message(Duration::from_millis(100));
    }
    let problem = h
        .app()
        .problem_state
        .all()
        .iter()
        .find(|problem| problem.message.contains("nope"))
        .cloned()
        .expect("unknown formula variable appears in Problems");
    assert_eq!(
        crate::display::problem_location(
            h.app().open.as_ref().map(|open| open.project.as_ref()),
            &problem
        ),
        "Hit chance",
        "Problems names the formula by display name"
    );
    let row = h
        .app()
        .problem_state
        .view
        .iter()
        .position(|row| row.problem.message.contains("nope"))
        .expect("problem row");
    h.send(Msg::Problems(ProblemsMsg::Activate(row)));
    h.paint();
    let selected = h
        .app()
        .documents
        .iter()
        .find(|d| d.key == doc)
        .and_then(|d| d.formula.as_ref())
        .map(|f| f.selected);
    assert_eq!(selected, Some(hit_rate), "Problems jumps to the formula");

    // The level table compares default and edited results and marks changes.
    let exp_to_level = h
        .app()
        .documents
        .iter()
        .find(|d| d.key == doc)
        .and_then(|d| d.formula.as_ref())
        .and_then(|f| {
            f.items
                .iter()
                .position(|(field, _)| field.to_string() == "exp_to_level")
        })
        .expect("exp_to_level formula");
    h.send(Msg::Formula(FormulaMsg::Select {
        doc: doc.clone(),
        row: exp_to_level,
    }));
    h.send(Msg::Formula(FormulaMsg::ExpressionChanged {
        doc: doc.clone(),
        text: "1".to_owned(),
    }));
    h.paint();
    assert!(h.ui()[levels_grid].rows() > 2, "level comparison has rows");
    let changed_row = (0..h.ui()[levels_grid].rows())
        .find(|row| h.ui()[levels_grid].cell(*row, 1) != h.ui()[levels_grid].cell(*row, 2));
    let changed_row = changed_row.expect("edited formula differs from default at some level");
    assert_ne!(h.ui()[levels_grid].cell(changed_row, 3), "");
    assert_eq!(
        h.ui()[levels_grid].cell_color(changed_row, 2),
        Some(TextColor::Role(ColorRole::Link)),
        "changed results are marked"
    );

    // A formula with an unknown variable cannot be calculated: Edited and
    // Difference show a dash at every level, matching Result.
    h.send(Msg::Formula(FormulaMsg::ExpressionChanged {
        doc: doc.clone(),
        text: "1 + nope".to_owned(),
    }));
    h.paint();
    let result_label = h
        .app()
        .documents
        .iter()
        .find(|d| d.key == doc)
        .and_then(|d| d.formula.as_ref())
        .map(|f| f.result_label)
        .expect("formula result label");
    assert_eq!(h.ui()[result_label].caption(), "Result: \u{2014}");
    for row in 0..h.ui()[levels_grid].rows() {
        assert_eq!(
            h.ui()[levels_grid].cell(row, 2),
            "\u{2014}",
            "Edited shows a dash at row {row}"
        );
        assert_eq!(
            h.ui()[levels_grid].cell(row, 3),
            "\u{2014}",
            "Difference shows a dash at row {row}"
        );
    }

    // An unparseable formula is refused by the build with a plain explanation.
    let mut project = (*h.app().open.as_ref().unwrap().project).clone();
    project.formulas.set(
        &eostudio_core::formulas::FormulaField::Named("hit_rate".into()),
        "accuracy <".into(),
    );
    let target = project.manifest.targets["vanilla"].clone();
    let fs = eostudio_core::project::MemoryFs::default();
    let result = eostudio_formats::build::run_export(
        &mut project,
        &target,
        &eostudio_formats::build::BuildOptions {
            fs: &fs,
            project_root: "/project",
            allow_errors: false,
            renumber: false,
        },
    );
    let summary = match result {
        Err(eostudio_formats::build::BuildError::Validation(summary)) => summary,
        Err(other) => panic!("the broken formula was not a validation refusal: {other}"),
        Ok(_) => panic!("the broken formula did not block the build"),
    };
    let formula_problem = summary
        .problems
        .iter()
        .find(|problem| problem.message.contains("cannot be read"))
        .expect("broken formula is in the build validation summary");
    let display_project = Some(h.app().open.as_ref().unwrap().project.as_ref());
    let location = crate::display::problem_location(display_project, formula_problem);
    let message = crate::display::problem_message(display_project, formula_problem);
    assert_eq!(
        location, "Hit chance",
        "build refusal names the formula plainly"
    );
    assert!(
        !location.contains("hit_rate") && !message.contains('`'),
        "plain build message: {location}: {message}"
    );
    assert!(message.contains("read"), "clear explanation: {message}");
}

#[test]
fn r4_formula_context_scopes_variables_catalog_and_status_meaning() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping r4_formula_context: test data is missing");
        return;
    };
    let temp = TempDir::new("r4-formula-context");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config");
    import_test_project(&server, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
    assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    let form = h.app().form;
    {
        let __r = h.ui().form_rect(form).unwrap_or_default();
        h.ui().set_form_bounds(form, __r.x, __r.y, 1024, 768)
    };
    let doc = DocKey::Formulas;
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    h.paint();
    h.paint();
    let catalog_list = {
        let formula = h
            .app()
            .documents
            .iter()
            .find(|d| d.key == doc)
            .and_then(|d| d.formula.as_ref())
            .expect("formulas doc");
        formula.catalog_list
    };
    let select = |h: &mut Harness<App>, name: &str| {
        let row = h
            .app()
            .documents
            .iter()
            .find(|d| d.key == doc)
            .and_then(|d| d.formula.as_ref())
            .and_then(|f| {
                f.items
                    .iter()
                    .position(|(field, _)| field.to_string() == name)
            })
            .expect("formula item");
        h.send(Msg::Formula(FormulaMsg::Select {
            doc: doc.clone(),
            row,
        }));
        h.paint();
    };

    // The selected formula's received variables are listed first.
    select(&mut h, "hp");
    let first_rows: Vec<String> = (0..4)
        .map(|row| h.ui()[catalog_list].item(row).text(0).to_owned())
        .collect();
    assert_eq!(
        first_rows,
        ["base_hp", "level", "adj_con", "equip_bonus_hp"],
        "Maximum HP lists its own inputs first"
    );
    // At 1024 the meaning column fits the full meaning text.
    let meaning_width = h.ui()[catalog_list].columns()[1].width();
    let longest = "Adjusted CON (base, class and equipment).";
    let needed = h.ui().text_size(longest, false).width;
    assert!(
        meaning_width >= needed,
        "meaning column fits the longest meaning at 1024: {meaning_width} < {needed}"
    );

    // Selecting a line shows its whole meaning in the status bar.
    h.focus_widget(catalog_list);
    h.press_key(InputKey::Down, Modifiers::NONE);
    h.paint();
    let status_handle = h.app().status;
    let status = h.ui()[status_handle]
        .text(crate::shell::status::MESSAGE)
        .unwrap_or("")
        .to_owned();
    assert!(
        status.contains("Stored base maximum HP") || status.contains("Adjusted"),
        "selected helper line shows its meaning: {status:?}"
    );

    // A known variable this formula does not receive is only a warning.
    h.send(Msg::Formula(FormulaMsg::ExpressionChanged {
        doc: doc.clone(),
        text: "npc_armor".to_owned(),
    }));
    h.paint();
    h.run_timers_after(Duration::from_millis(300));
    let deadline = Instant::now() + Duration::from_secs(10);
    while !h
        .app()
        .problem_state
        .all()
        .iter()
        .any(|problem| problem.message.contains("does not receive npc_armor"))
    {
        assert!(
            Instant::now() < deadline,
            "formula context validation timed out"
        );
        let _ = h.wait_for_message(Duration::from_millis(100));
    }
    let problem = h
        .app()
        .problem_state
        .all()
        .iter()
        .find(|problem| problem.message.contains("does not receive npc_armor"))
        .cloned()
        .expect("unexpected variable problem");
    assert_eq!(problem.severity, eostudio_core::validate::Severity::Warning);
    assert_eq!(
        problem.code,
        eostudio_core::validate::FORMULA_UNEXPECTED_VARIABLE
    );
    assert_eq!(
        crate::display::problem_location(
            h.app().open.as_ref().map(|open| open.project.as_ref()),
            &problem
        ),
        "Maximum HP"
    );
}

#[test]
fn r4_round2_formula_contexts_accept_original_and_eoserv_variables() {
    use eostudio_core::formulas::{FormulaDiagnosticKind, FormulaField};
    let hp = FormulaField::Named("hp".into());
    let warnings = |field: &FormulaField, expr: &str| -> Vec<String> {
        eostudio_core::formulas::check_expression_for(field, expr)
            .into_iter()
            .filter(|issue| issue.kind == FormulaDiagnosticKind::UnexpectedVariable)
            .map(|issue| issue.message)
            .collect()
    };
    assert!(
        warnings(&hp, "base_hp + adj_str").is_empty(),
        "hp receives adjusted stats from EOSERV"
    );
    assert_eq!(
        warnings(&hp, "npc_armor"),
        vec!["this formula does not receive npc_armor".to_owned()]
    );
    assert_eq!(
        warnings(&hp, "base_hp + level + adj_con + equip_bonus_hp"),
        Vec::<String>::new()
    );

    let defaults = eostudio_core::formulas::Formulas::defaults();
    for (field, _) in defaults.items() {
        let expr = defaults.get(&field).expect("default formula");
        assert!(
            warnings(&field, expr).is_empty(),
            "{} default formula warns: {:?}",
            field,
            warnings(&field, expr)
        );
    }

    let candidates = [
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../../etheos/data/formulas.ini"),
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../etheos/data/formulas.ini"),
    ];
    let Some(path) = candidates.iter().find(|path| path.is_file()) else {
        eprintln!("skipping etheos formulas.ini import check: file not found");
        return;
    };
    let text = fs::read_to_string(path).expect("read etheos formulas.ini");
    let (imported, _) = eostudio_core::eoserv_formulas::formulas_from_eoserv_ini(&text)
        .expect("import formulas.ini");
    for (field, _) in imported.items() {
        let expr = imported.get(&field).expect("imported formula");
        assert!(
            warnings(&field, expr).is_empty(),
            "imported {} formula warns: {:?} ({expr})",
            field,
            warnings(&field, expr)
        );
    }
    let mut project = Project::from_preset("0.3.x", "Formula context test").expect("preset");
    project.formulas = imported;
    let refs = eostudio_core::index::RefIndex::build(&project);
    let problems = eostudio_core::validate::validate(&project, &refs);
    let context_warnings: Vec<&eostudio_core::validate::Problem> = problems
        .iter()
        .filter(|problem| problem.code == eostudio_core::validate::FORMULA_UNEXPECTED_VARIABLE)
        .collect();
    assert!(
        context_warnings.is_empty(),
        "imported formulas.ini produces no context warnings: {context_warnings:?}"
    );
}
