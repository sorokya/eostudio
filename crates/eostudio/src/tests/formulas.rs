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
