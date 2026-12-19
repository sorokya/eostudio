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
    h.press_key(InputKey::Char('a'), Modifiers::CTRL);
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

    // The Tools menu keeps Options and has no simulator entry.
    h.press_key(InputKey::Char('t'), Modifiers::ALT);
    let _ = h.render();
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
    let _ = h.render();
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
        h.ui().set_form_size(main_form, width as i32, height as i32);
        let _ = h.render();
        let _ = h.render();
        h.send(Msg::Document(DocumentMsg::Open(DocKey::Formulas)));
        let _ = h.render();
        let _ = h.render();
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
        h.ui().set_form_size(form, width, height);
        let _ = h.render();
        let doc = DocKey::Formulas;
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        let _ = h.render();
        let _ = h.render();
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
        let _ = h.render();
        let _ = h.render();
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
            h.ui()[reset_button].hint_text().contains("Hit chance"),
            "{label}: reset tooltip names the selected formula: {}",
            h.ui()[reset_button].hint_text()
        );
        assert!(
            reset_samples_rect.x >= sample_group_rect.x
                && reset_samples_rect.right() <= sample_group_rect.right()
                && reset_samples_rect.y >= grid_rect.bottom(),
            "{label}: Reset Sample Values {reset_samples_rect:?} is with the sample grid {grid_rect:?}"
        );
        // The expression scrolls horizontally instead of breaking mid-token.
        assert!(
            !h.ui()[expression_edit].word_wrap_on(),
            "{label}: the expression editor should scroll rather than wrap tokens"
        );
        assert_eq!(
            h.ui()[expression_edit].scroll_bars_value(),
            bevel::ScrollBars::Both,
            "{label}: the expression editor has both scroll bars"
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
        let _ = h.render();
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
        let _ = h.render();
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
        let _ = h.render();
        assert_eq!(h.ui()[result_label].caption(), "Result: 1");
        h.click_widget(reset_button);
        let _ = h.render();
        assert!(
            h.ui()[expression_edit].text().contains("target_evade"),
            "{label}: Reset Formula to Default restores the default expression"
        );
    }
}
