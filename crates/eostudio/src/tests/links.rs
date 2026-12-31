//! Project-wide linking, the open-project question and the Problems action.

use super::harness::*;

fn settle(h: &mut Harness<App>) {
    h.paint();
    h.paint();
}

#[test]
fn r3_link_numbers_command_links_everything_in_one_undo_step() {
    let temp = TempDir::new("r3-link-command");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("config dir");
    let root = project_dir.to_string_lossy().into_owned();

    let mut project = Project::from_preset("0.3.x", "Link Command").expect("preset");
    for (table, key_name, id) in [
        ("classes", "priest", 2),
        ("shops", "witch", 14),
        ("quests", "tutorial", 7),
        ("quests", "caller", 9),
    ] {
        project
            .lock
            .insert_if_missing(table, Key::new(key_name).unwrap(), id)
            .unwrap();
    }

    let classes = project.schema("classes").unwrap().clone();
    let mut priest = eostudio_core::project::blank_record(&classes);
    priest.insert("name".into(), Value::Str("Priest".into()));
    project.insert_record("classes", Key::new("priest").unwrap(), priest);

    let shops = project.schema("shops").unwrap().clone();
    let mut shop = eostudio_core::project::blank_record(&shops);
    shop.insert("name".into(), Value::Str("Witch Shop".into()));
    project.insert_record("shops", Key::new("witch").unwrap(), shop);

    let npcs = project.schema("npcs").unwrap().clone();
    let mut npc = eostudio_core::project::blank_record(&npcs);
    npc.insert("name".into(), Value::Str("Witch".into()));
    npc.insert("type".into(), Value::Enum("Shop".into()));
    npc.insert("behavior_id".into(), Value::Int(14));
    let npc_key = Key::new("witch").unwrap();
    project.insert_record("npcs", npc_key.clone(), npc);

    let items = project.schema("items").unwrap().clone();
    let mut sword = eostudio_core::project::blank_record(&items);
    sword.insert("name".into(), Value::Str("Sword".into()));
    sword.insert("class_requirement".into(), Value::Int(2));
    let sword_key = Key::new("sword").unwrap();
    project.insert_record("items", sword_key.clone(), sword);

    // A user-made link must never be repointed.
    let mut keeps = eostudio_core::project::blank_record(&items);
    keeps.insert("name".into(), Value::Str("Keeps Its Link".into()));
    keeps.insert(
        "class_requirement".into(),
        Value::Ref(RefValue::Key(Key::new("priest").unwrap())),
    );
    let keeps_key = Key::new("keeps_its_link").unwrap();
    project.insert_record("items", keeps_key.clone(), keeps);

    let tutorial_key = Key::new("tutorial").unwrap();
    project.insert_quest(
        tutorial_key.clone(),
        eostudio_core::project::QuestSource {
            dialect: eostudio_core::project::QuestDialect::EoPlus,
            text: "main\n{\n\tquestname \"Tutorial\"\n}\n\nstate begin\n{\n\taction End()\n}\n"
                .to_owned(),
        },
    );
    let caller_key = Key::new("caller").unwrap();
    project.insert_quest(
        caller_key.clone(),
        eostudio_core::project::QuestSource {
            dialect: eostudio_core::project::QuestDialect::EoPlus,
            text: "main\n{\n\tquestname \"Caller\"\n}\n\nstate begin\n{\n\taction StartQuest( 7 )\n\taction End()\n}\n"
                .to_owned(),
        },
    );
    project.save(&NativeFs, &root).expect("save project");

    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    settle(&mut h);
    if r7_link_prompt_form(&mut h).is_some() {
        h.press_key(InputKey::Escape, Modifiers::NONE);
        settle(&mut h);
    }
    let npc_doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: npc_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(npc_doc.clone())));
    settle(&mut h);
    select_doc_tab(&mut h, &npc_doc, "General");
    let quest_doc = DocKey::Quest(caller_key.clone());
    h.send(Msg::Document(DocumentMsg::Open(quest_doc.clone())));
    settle(&mut h);

    let row = h
        .app()
        .problem_state
        .view
        .iter()
        .position(|row| row.problem.code == eostudio_core::validate::LINKABLE_NUMBERS)
        .expect("linkable numbers hint");
    h.send(Msg::Problems(ProblemsMsg::ContextAction {
        row,
        action: ProblemAction::LinkNumbers,
    }));
    settle(&mut h);

    let status = h.app().status;
    let message = h.ui()[status].text(0).unwrap_or_default().to_owned();
    assert!(
        message.starts_with("Linked "),
        "the command says what it linked: {message}"
    );
    assert!(
        message.contains("quest entr"),
        "the command counts quest entries: {message}"
    );

    let open = h.app().open.as_ref().expect("open project");
    assert_eq!(
        open.project.tables["npcs"][&npc_key]["behavior_id"],
        Value::Ref(RefValue::Key(Key::new("witch").unwrap()))
    );
    assert_eq!(
        open.project.tables["items"][&sword_key]["class_requirement"],
        Value::Ref(RefValue::Key(Key::new("priest").unwrap()))
    );
    assert_eq!(
        open.project.tables["items"][&keeps_key]["class_requirement"],
        Value::Ref(RefValue::Key(Key::new("priest").unwrap())),
        "an already linked reference is not touched"
    );
    assert!(
        open.project.quests[&caller_key]
            .text
            .contains("StartQuest( @quest:tutorial )"),
        "{}",
        open.project.quests[&caller_key].text
    );
    assert!(open.project.is_dirty(), "the command marks files unsaved");

    // The open NPC editor now shows the linked shop, not a broken number.
    let field = {
        let editor = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == npc_doc)
            .and_then(|document| document.editor.as_ref())
            .expect("NPC editor");
        match editor
            .fields
            .get(&FieldPath::new("behavior_id"))
            .expect("behavior field")
        {
            FieldBinding::Ref { field } => field.clone(),
            other => panic!("behavior field is a reference: {other:?}"),
        }
    };
    assert!(
        h.ui()[field.link].is_visible(),
        "the linked NPC shows its shop link"
    );
    assert_eq!(h.ui()[field.link].caption(), "Witch Shop");
    // The open quest document refreshed its text too.
    {
        let document = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == quest_doc)
            .expect("quest document");
        assert!(
            document
                .quest
                .as_ref()
                .is_some_and(|quest| quest.current.contains("StartQuest( @quest:tutorial )")),
            "open quest editor follows the linked source"
        );
    }

    // Recovery captures the dirty linked files.
    crate::recovery::snapshot_now_for_test(h.app()).expect("snapshot");
    let sessions = crate::recovery::session_dirs_for_test(&project_dir);
    assert!(
        sessions
            .iter()
            .any(|dir| crate::recovery::newest_snapshot_dir_for_test(dir).is_some()),
        "a recovery snapshot was written for the linked files"
    );

    // One undo restores all records and quests.
    let tree = h.app().project_tree;
    h.focus_widget(tree);
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    let open = h.app().open.as_ref().expect("open project");
    assert_eq!(
        open.project.tables["npcs"][&npc_key]["behavior_id"],
        Value::Ref(RefValue::Dangling(14))
    );
    assert_eq!(
        open.project.tables["items"][&sword_key]["class_requirement"],
        Value::Ref(RefValue::Dangling(2))
    );
    assert!(
        open.project.quests[&caller_key]
            .text
            .contains("StartQuest( 7 )"),
        "{}",
        open.project.quests[&caller_key].text
    );
    assert!(
        !open.project.is_dirty(),
        "undo returns the project to its saved state"
    );
}

/// Writes a small project whose NPC behaviour, item class and quest argument
/// are all still numeric and ready to link.
fn write_link_undo_fixture(config: &Path, project_dir: &Path) {
    fs::create_dir_all(config).expect("config dir");
    let mut project = Project::from_preset("0.3.x", "Link Undo").expect("preset");
    for (table, key_name, id) in [
        ("classes", "priest", 2),
        ("shops", "witch", 14),
        ("quests", "tutorial", 7),
        ("quests", "caller", 9),
    ] {
        project
            .lock
            .insert_if_missing(table, Key::new(key_name).unwrap(), id)
            .unwrap();
    }
    let classes = project.schema("classes").unwrap().clone();
    let mut priest = eostudio_core::project::blank_record(&classes);
    priest.insert("name".into(), Value::Str("Priest".into()));
    project.insert_record("classes", Key::new("priest").unwrap(), priest);

    let shops = project.schema("shops").unwrap().clone();
    let mut shop = eostudio_core::project::blank_record(&shops);
    shop.insert("name".into(), Value::Str("Witch Shop".into()));
    project.insert_record("shops", Key::new("witch").unwrap(), shop);

    let npcs = project.schema("npcs").unwrap().clone();
    let mut npc = eostudio_core::project::blank_record(&npcs);
    npc.insert("name".into(), Value::Str("Witch".into()));
    npc.insert("type".into(), Value::Enum("Shop".into()));
    npc.insert("behavior_id".into(), Value::Int(14));
    project.insert_record("npcs", Key::new("witch").unwrap(), npc);

    let items = project.schema("items").unwrap().clone();
    let mut sword = eostudio_core::project::blank_record(&items);
    sword.insert("name".into(), Value::Str("Sword".into()));
    sword.insert("class_requirement".into(), Value::Int(2));
    project.insert_record("items", Key::new("sword").unwrap(), sword);

    let tutorial = Key::new("tutorial").unwrap();
    project.insert_quest(
        tutorial,
        eostudio_core::project::QuestSource {
            dialect: eostudio_core::project::QuestDialect::EoPlus,
            text: "main\n{\n\tquestname \"Tutorial\"\n}\n\nstate begin\n{\n\taction End()\n}\n"
                .to_owned(),
        },
    );
    let caller = Key::new("caller").unwrap();
    project.insert_quest(
        caller,
        eostudio_core::project::QuestSource {
            dialect: eostudio_core::project::QuestDialect::EoPlus,
            text: "main\n{\n\tquestname \"Caller\"\n}\n\nstate begin\n{\n\taction StartQuest( 7 )\n\taction End()\n}\n"
                .to_owned(),
        },
    );
    let root = project_dir.to_string_lossy().into_owned();
    project.save(&NativeFs, &root).expect("save project");
}

fn open_link_undo_fixture(
    label: &str,
    size: (u32, u32),
) -> (Harness<App>, TempDir, TestHooks, DocKey, DocKey) {
    let temp = TempDir::new(label);
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    write_link_undo_fixture(&config, &project_dir);
    let hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(size.0, size.1).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let form = h.app().form;
    {
        let __r = h.ui().form_rect(form).unwrap_or_default();
        h.ui()
            .set_form_bounds(form, __r.x, __r.y, size.0 as i32, size.1 as i32)
    };
    h.paint();
    if r7_link_prompt_form(&mut h).is_some() {
        h.press_key(InputKey::Escape, Modifiers::NONE);
        settle(&mut h);
    }
    let npc_doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: Key::new("witch").unwrap(),
    };
    let quest_doc = DocKey::Quest(Key::new("caller").unwrap());
    h.send(Msg::Document(DocumentMsg::Open(npc_doc.clone())));
    settle(&mut h);
    select_doc_tab(&mut h, &npc_doc, "General");
    h.send(Msg::Document(DocumentMsg::Open(quest_doc.clone())));
    settle(&mut h);
    (h, temp, hooks, npc_doc, quest_doc)
}

fn link_once(h: &mut Harness<App>) {
    let row = h
        .app()
        .problem_state
        .view
        .iter()
        .position(|row| row.problem.code == eostudio_core::validate::LINKABLE_NUMBERS)
        .expect("linkable numbers hint");
    h.send(Msg::Problems(ProblemsMsg::Activate(row)));
    settle(h);
}

fn quest_text(h: &Harness<App>) -> String {
    h.app().open.as_ref().expect("open").project.quests[&Key::new("caller").unwrap()]
        .text
        .clone()
}

#[test]
fn r3_link_undo_from_tree_keeps_edits_made_after_linking() {
    let (mut h, _temp, _hooks, _npc_doc, quest_doc) =
        open_link_undo_fixture("r3-undo-tree", (1100, 720));
    link_once(&mut h);
    assert!(quest_text(&h).contains("StartQuest( @quest:tutorial )"));

    // User types in an open quest document after linking.
    let edited = quest_text(&h).replace("Caller", "Caller Edited");
    h.send(Msg::Quest(crate::msg::QuestMsg::TextChanged {
        doc: quest_doc.clone(),
        text: edited.clone(),
    }));
    settle(&mut h);
    assert_eq!(quest_text(&h), edited);

    // Undo Link Records from the project tree: unmodified linked fields revert,
    // while the later quest edit is not overwritten.
    let tree = h.app().project_tree;
    h.focus_widget(tree);
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);

    let open = h.app().open.as_ref().expect("open project");
    assert_eq!(
        open.project.tables["npcs"][&Key::new("witch").unwrap()]["behavior_id"],
        Value::Ref(RefValue::Dangling(14)),
        "the unedited NPC link was undone"
    );
    assert_eq!(
        open.project.tables["items"][&Key::new("sword").unwrap()]["class_requirement"],
        Value::Ref(RefValue::Dangling(2)),
        "the unedited item link was undone"
    );
    assert_eq!(
        quest_text(&h),
        edited,
        "the quest edit made after linking is kept"
    );
    assert!(quest_text(&h).contains("StartQuest( @quest:tutorial )"));
    assert!(
        open.project.is_dirty(),
        "the kept user edit keeps the project dirty"
    );
}

#[test]
fn r3_link_undo_from_open_npc_tab_preserves_later_quest_edit() {
    let (mut h, _temp, _hooks, npc_doc, quest_doc) =
        open_link_undo_fixture("r3-undo-npc-tab", (1100, 720));
    link_once(&mut h);

    // Edit the quest after linking, then undo from the open NPC tab.
    let edited = quest_text(&h).replace("Caller", "Caller Edited");
    h.send(Msg::Quest(crate::msg::QuestMsg::TextChanged {
        doc: quest_doc.clone(),
        text: edited.clone(),
    }));
    settle(&mut h);

    h.send(Msg::Document(DocumentMsg::Activate(npc_doc.clone())));
    settle(&mut h);
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);

    assert_eq!(
        quest_text(&h),
        edited,
        "the quest edit survives the project undo"
    );
    let open = h.app().open.as_ref().expect("open project");
    assert_eq!(
        open.project.tables["npcs"][&Key::new("witch").unwrap()]["behavior_id"],
        Value::Ref(RefValue::Dangling(14)),
        "the NPC link was undone from its open tab"
    );
    assert_eq!(
        open.project.tables["items"][&Key::new("sword").unwrap()]["class_requirement"],
        Value::Ref(RefValue::Dangling(2)),
        "other unedited links were undone too"
    );
}

#[test]
fn r3_link_undo_from_open_quest_tab_preserves_later_npc_edit() {
    let (mut h, _temp, _hooks, npc_doc, quest_doc) =
        open_link_undo_fixture("r3-undo-quest-tab", (1100, 720));
    link_once(&mut h);

    // Edit the NPC name after linking, then undo from the open quest tab.
    h.send(Msg::Editor(EditorMsg::Str {
        doc: npc_doc.clone(),
        path: FieldPath::new("name"),
        value: "Witch Renamed".into(),
        coalesce: false,
    }));
    settle(&mut h);
    assert_eq!(
        h.app().open.as_ref().unwrap().project.tables["npcs"][&Key::new("witch").unwrap()]["name"],
        Value::Str("Witch Renamed".into())
    );

    h.send(Msg::Document(DocumentMsg::Activate(quest_doc.clone())));
    settle(&mut h);
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);

    let open = h.app().open.as_ref().expect("open project");
    assert_eq!(
        open.project.tables["npcs"][&Key::new("witch").unwrap()]["name"],
        Value::Str("Witch Renamed".into()),
        "the NPC edit made after linking survives"
    );
    assert_eq!(
        open.project.tables["npcs"][&Key::new("witch").unwrap()]["behavior_id"],
        Value::Ref(RefValue::Dangling(14)),
        "the NPC behavior link was undone from the open quest tab"
    );
    assert!(
        quest_text(&h).contains("StartQuest( 7 )"),
        "the quest link was undone too: {}",
        quest_text(&h)
    );
}

#[test]
fn r3_link_undo_in_open_quest_tab_after_quest_typing_does_not_mix_edits() {
    let (mut h, _temp, _hooks, _npc_doc, quest_doc) =
        open_link_undo_fixture("r3-undo-quest-typing", (1100, 720));
    link_once(&mut h);
    let linked = quest_text(&h);
    assert!(linked.contains("StartQuest( @quest:tutorial )"));

    // Typing in the quest document is the newest edit; the first Undo in that
    // tab takes back only the typing.
    let edited = linked.replace("Caller", "Caller Edited");
    h.send(Msg::Quest(crate::msg::QuestMsg::TextChanged {
        doc: quest_doc.clone(),
        text: edited,
    }));
    settle(&mut h);
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert_eq!(quest_text(&h), linked, "the typed quest edit was undone");
    assert_eq!(
        h.app().open.as_ref().unwrap().project.tables["npcs"][&Key::new("witch").unwrap()]["behavior_id"],
        Value::Ref(RefValue::Key(Key::new("witch").unwrap())),
        "the link was not undone by the quest edit's undo"
    );

    // The next Undo from the quest tab undoes Link Records itself.
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert!(quest_text(&h).contains("StartQuest( 7 )"));
    assert_eq!(
        h.app().open.as_ref().unwrap().project.tables["npcs"][&Key::new("witch").unwrap()]["behavior_id"],
        Value::Ref(RefValue::Dangling(14))
    );
}

#[test]
fn r3_problems_linkable_hint_double_click_links_and_disappears() {
    let (mut h, _temp, _hooks, _npc_doc, _quest_doc) =
        open_link_undo_fixture("r3-problems-hint", (1100, 720));
    let row = {
        let view = &h.app().problem_state.view;
        let row = view
            .iter()
            .position(|row| row.problem.code == eostudio_core::validate::LINKABLE_NUMBERS)
            .expect("linkable numbers info row");
        assert_eq!(view[row].category, "Link records");
        assert_eq!(view[row].location, "Project");
        assert_eq!(
            view[row].message,
            "3 numbers can be linked to their records"
        );
        row
    };

    h.send(Msg::Problems(ProblemsMsg::Activate(row)));
    settle(&mut h);

    assert!(
        !h.app()
            .problem_state
            .view
            .iter()
            .any(|row| row.problem.code == eostudio_core::validate::LINKABLE_NUMBERS),
        "the hint disappears after linking"
    );
    assert_eq!(
        h.app().open.as_ref().unwrap().project.tables["npcs"][&Key::new("witch").unwrap()]["behavior_id"],
        Value::Ref(RefValue::Key(Key::new("witch").unwrap()))
    );
    assert_eq!(
        h.app().open.as_ref().unwrap().project.tables["items"][&Key::new("sword").unwrap()]["class_requirement"],
        Value::Ref(RefValue::Key(Key::new("priest").unwrap()))
    );
    assert!(quest_text(&h).contains("StartQuest( @quest:tutorial )"));
}

#[test]
fn r3_problems_linkable_hint_context_action_links() {
    let (mut h, _temp, _hooks, _npc_doc, _quest_doc) =
        open_link_undo_fixture("r3-problems-context", (1100, 720));
    let row = h
        .app()
        .problem_state
        .view
        .iter()
        .position(|row| row.problem.code == eostudio_core::validate::LINKABLE_NUMBERS)
        .expect("linkable numbers info row");
    h.send(Msg::Problems(ProblemsMsg::ContextAction {
        row,
        action: ProblemAction::LinkNumbers,
    }));
    settle(&mut h);
    assert!(
        !h.app()
            .problem_state
            .view
            .iter()
            .any(|row| row.problem.code == eostudio_core::validate::LINKABLE_NUMBERS)
    );
    assert!(quest_text(&h).contains("StartQuest( @quest:tutorial )"));
}

#[test]
fn r3_links_problems_line_screenshots_both_sizes() {
    for (width, height) in [(1024u32, 768u32), (1920, 1080)] {
        let label = format!("{width}x{height}");
        let (_h, _temp, _hooks, _npc_doc, _quest_doc) =
            open_link_undo_fixture(&format!("r3-problems-shot-{label}"), (width, height));
        let mut h = _h;
        let row = h
            .app()
            .problem_state
            .view
            .iter()
            .position(|row| row.problem.code == eostudio_core::validate::LINKABLE_NUMBERS)
            .expect("linkable numbers hint row");
        let list = h.app().problem_state.list;
        h.ui()[list].set_selected(Some(row));
        h.paint();
        save_app_screenshot(
            &mut h,
            &format!("r3-links-problems-line-{width}x{height}.png"),
        );
    }
}

#[test]
fn r3_links_npc_free_quest_number_screenshots_both_sizes() {
    for (width, height) in [(1024u32, 768u32), (1920, 1080)] {
        let temp = TempDir::new(&format!("r3-npc-free-shot-{width}"));
        let config = temp.path.join("config");
        let project_dir = temp.path.join("project");
        fs::create_dir_all(&config).expect("config dir");
        let mut project = Project::from_preset("0.3.x", "Free Number").expect("preset");
        let npcs = project.schema("npcs").unwrap().clone();
        let mut npc = eostudio_core::project::blank_record(&npcs);
        npc.insert("name".into(), Value::Str("Hermit".into()));
        npc.insert("type".into(), Value::Enum("Quest".into()));
        npc.insert("behavior_id".into(), Value::Ref(RefValue::Dangling(3)));
        let npc_key = Key::new("hermit").unwrap();
        project.insert_record("npcs", npc_key.clone(), npc);
        project
            .save(&NativeFs, &project_dir.to_string_lossy())
            .expect("save project");
        let _hooks = TestHooks::set(Some(config), Some(project_dir));
        let mut h = Harness::<App>::new(width, height).expect("a GPU adapter");
        while h.app().open.is_none() {
            assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
        }
        let form = h.app().form;
        {
            let __r = h.ui().form_rect(form).unwrap_or_default();
            h.ui()
                .set_form_bounds(form, __r.x, __r.y, width as i32, height as i32)
        };
        let doc = DocKey::Record {
            table: "npcs".to_owned(),
            key: npc_key,
        };
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        settle(&mut h);
        select_doc_tab(&mut h, &doc, "General");
        let field = {
            let editor = h
                .app()
                .documents
                .iter()
                .find(|document| document.key == doc)
                .and_then(|document| document.editor.as_ref())
                .expect("NPC editor");
            match editor
                .fields
                .get(&FieldPath::new("behavior_id"))
                .expect("behavior field")
            {
                FieldBinding::Ref { field } => field.clone(),
                other => panic!("behavior field is a reference: {other:?}"),
            }
        };
        assert!(h.ui()[field.none].is_visible());
        assert_eq!(
            h.ui()[field.none].caption(),
            "3 (no quest with this number)"
        );
        assert!(!h.ui()[field.broken].is_visible());
        h.paint();
        save_app_screenshot(
            &mut h,
            &format!("r3-links-npc-free-number-{width}x{height}.png"),
        );
    }
}

#[test]
fn r3_links_import_summary_screenshots_both_sizes() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping r3_links_import_summary_screenshots: server test data is missing");
        return;
    };
    for (width, height) in [(1024u32, 768u32), (1920, 1080)] {
        let label = format!("{width}x{height}");
        let temp = TempDir::new(&format!("r3-import-summary-shot-{width}"));
        let config = temp.path.join("config");
        fs::create_dir_all(&config).expect("config dir");
        let target = temp.path.join("imported");
        let _hooks = TestHooks::set(Some(config), None);
        let mut h = Harness::<App>::new(width, height).expect("a GPU adapter");
        h.send(Msg::Menu(MenuMsg::ImportProject));
        h.paint();
        let (target_edit, name_edit, ok) = {
            let dialog = h.app().import_dialog.as_ref().expect("import dialog");
            (dialog.target_edit, dialog.name_edit, dialog.ok)
        };
        let target_text = target.to_string_lossy().into_owned();
        h.ui()[target_edit].set_text(&target_text);
        h.send(Msg::Work(
            crate::dialogs::messages::WorkMsg::ImportProjectFolder(target_text),
        ));
        h.ui()[name_edit].set_text("Imported World");
        h.send(Msg::Work(
            crate::dialogs::messages::WorkMsg::ImportProjectName("Imported World".to_owned()),
        ));
        h.send(Msg::Work(
            crate::dialogs::messages::WorkMsg::ImportAddPaths(vec![server.clone()]),
        ));
        h.paint();
        wait_for_import_scan(&mut h);
        h.click_widget(ok);
        let deadline = Instant::now() + Duration::from_secs(120);
        while !(h
            .app()
            .open
            .as_ref()
            .is_some_and(|open| open.path == target)
            && h.app().import_dialog.is_none()
            && h.app().build_state.active_token.is_none())
        {
            assert!(Instant::now() < deadline, "{label}: import did not finish");
            let _ = h.wait_for_message(Duration::from_millis(50));
        }
        let deadline = Instant::now() + Duration::from_secs(30);
        while !h
            .app()
            .documents
            .iter()
            .any(|document| document.key == DocKey::LossReport && document.loss.is_some())
        {
            assert!(
                Instant::now() < deadline,
                "{label}: import report did not open"
            );
            let _ = h.wait_for_message(Duration::from_millis(50));
        }
        let loss = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == DocKey::LossReport)
            .and_then(|document| document.loss.as_ref())
            .expect("loss report");
        assert!(
            loss.content
                .notes
                .iter()
                .any(|note| note.starts_with("Linked ")),
            "{label}: import report has linked summary: {:?}",
            loss.content.notes
        );
        let form = h.app().form;
        {
            let __r = h.ui().form_rect(form).unwrap_or_default();
            h.ui()
                .set_form_bounds(form, __r.x, __r.y, width as i32, height as i32)
        };
        h.paint();
        h.paint();
        save_app_screenshot(
            &mut h,
            &format!("r3-links-import-summary-{width}x{height}.png"),
        );
    }
}

#[test]
fn r6_import_report_plain_words_screenshots_both_sizes() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping r6_import_report: server test data is missing");
        return;
    };
    for (width, height, label) in [(1024u32, 768u32, "1024x768"), (1920, 1080, "1920x1080")] {
        let temp = TempDir::new(&format!("r6-import-report-{label}"));
        let config = temp.path.join("config");
        fs::create_dir_all(&config).expect("config dir");
        let target = temp.path.join("imported");
        let bad_dir = temp.path.join("bad_data");
        fs::create_dir_all(bad_dir.join("pub")).expect("create bad pub folder");
        fs::write(bad_dir.join("pub/dat001.eif"), [0u8, 1, 2, 3, 4, 5]).expect("write damaged pub");
        let _hooks = TestHooks::set(Some(config), None);
        let mut h = Harness::<App>::new(width, height).expect("a GPU adapter");
        h.send(Msg::Menu(MenuMsg::ImportProject));
        h.paint();
        let (target_edit, name_edit, ok) = {
            let dialog = h.app().import_dialog.as_ref().expect("import dialog");
            (dialog.target_edit, dialog.name_edit, dialog.ok)
        };
        let target_text = target.to_string_lossy().into_owned();
        h.ui()[target_edit].set_text(&target_text);
        h.send(Msg::Work(
            crate::dialogs::messages::WorkMsg::ImportProjectFolder(target_text),
        ));
        h.ui()[name_edit].set_text("Imported World");
        h.send(Msg::Work(
            crate::dialogs::messages::WorkMsg::ImportProjectName("Imported World".to_owned()),
        ));
        h.send(Msg::Work(
            crate::dialogs::messages::WorkMsg::ImportAddPaths(vec![
                server.clone(),
                bad_dir.clone(),
            ]),
        ));
        h.paint();
        wait_for_import_scan(&mut h);
        h.click_widget(ok);
        let deadline = Instant::now() + Duration::from_secs(120);
        while !(h
            .app()
            .open
            .as_ref()
            .is_some_and(|open| open.path == target)
            && h.app().import_dialog.is_none()
            && h.app().build_state.active_token.is_none())
        {
            assert!(Instant::now() < deadline, "{label}: import did not finish");
            let _ = h.wait_for_message(Duration::from_millis(50));
        }
        let deadline = Instant::now() + Duration::from_secs(30);
        while !h
            .app()
            .documents
            .iter()
            .any(|document| document.key == DocKey::LossReport && document.loss.is_some())
        {
            assert!(
                Instant::now() < deadline,
                "{label}: import report did not open"
            );
            let _ = h.wait_for_message(Duration::from_millis(50));
        }
        let form = h.app().form;
        {
            let __r = h.ui().form_rect(form).unwrap_or_default();
            h.ui()
                .set_form_bounds(form, __r.x, __r.y, width as i32, height as i32)
        };
        h.paint();
        h.paint();

        let (
            summary,
            summary_handle,
            import_lines,
            list_handle,
            skipped_link,
            skipped_panel,
            skipped_list,
            details_link,
            details_panel,
            details_memo,
        ) = {
            let loss = h
                .app()
                .documents
                .iter()
                .find(|document| document.key == DocKey::LossReport)
                .and_then(|document| document.loss.as_ref())
                .expect("loss report");
            (
                loss.content.import.clone().expect("plain import summary"),
                loss.summary,
                loss.import_lines.expect("plain lines"),
                loss.list,
                loss.skipped_link.expect("skipped link"),
                loss.skipped_panel.expect("skipped panel"),
                loss.skipped_list.expect("skipped list"),
                loss.details_link.expect("details link"),
                loss.details_panel.expect("details panel"),
                loss.details_memo.expect("details memo"),
            )
        };
        assert!(
            summary.incoming.iter().any(|entry| entry == "490 items"),
            "incoming lists items: {:?}",
            summary.incoming
        );
        assert!(
            summary.incoming.iter().any(|entry| entry == "302 NPCs")
                && summary.incoming.iter().any(|entry| entry == "282 maps"),
            "incoming lists NPCs and maps: {:?}",
            summary.incoming
        );
        assert!(
            summary.incoming.iter().any(|entry| entry == "8 classes"),
            "incoming lists classes: {:?}",
            summary.incoming
        );
        assert!(
            !summary.incoming.iter().any(|entry| entry.contains('=')),
            "incoming is plain words, not raw counts: {:?}",
            summary.incoming
        );
        assert!(
            summary.linked.starts_with("Linked ") || summary.linked.contains("already linked"),
            "linked summary is plain: {}",
            summary.linked
        );
        for label in ["shops", "quests", "inns"] {
            assert!(
                summary.linked.contains(label),
                "linked summary names {label} records too: {}",
                summary.linked
            );
        }
        let conflicts_lower = summary.conflicts.to_lowercase();
        assert!(
            conflicts_lower.contains("added")
                && conflicts_lower.contains("replaced")
                && conflicts_lower.contains("kept"),
            "conflicts say what was added, replaced and kept: {}",
            summary.conflicts
        );
        let summary_caption = h.ui()[summary_handle].caption().to_owned();
        assert!(
            summary_caption.contains("Imported 490 items")
                && !summary_caption.contains("no changes"),
            "report heading says what came in: {summary_caption}"
        );
        let lines = h.ui()[import_lines].caption().to_owned();
        assert!(
            lines.contains(&summary.linked)
                && lines.contains(&summary.conflicts)
                && lines.contains("Nothing was lost"),
            "report lines show linked, conflicts and losses: {lines}"
        );
        assert!(
            !h.ui()[list_handle].is_visible(),
            "no empty loss table when nothing was lost"
        );

        // Skipped files are a list to expand, with plain reasons.
        assert!(
            !summary.skipped.is_empty(),
            "damaged data file is listed as skipped"
        );
        assert!(!h.ui()[skipped_panel].is_visible());
        let caption = h.ui()[skipped_link].caption().replace('&', "");
        assert!(
            caption.starts_with("Show skipped files (") && !caption.contains('_'),
            "skipped link caption: {caption}"
        );
        assert!(!h.ui()[details_panel].is_visible());
        save_app_screenshot(&mut h, &format!("r6-import-report-{label}.png"));

        h.click_widget(skipped_link);
        h.paint();
        h.paint();
        let skipped_expanded = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == DocKey::LossReport)
            .and_then(|document| document.loss.as_ref())
            .is_some_and(|loss| loss.skipped_expanded);
        assert!(skipped_expanded);
        assert!(h.ui()[skipped_panel].is_visible());
        let skipped_rect = h
            .widget_rect(skipped_panel)
            .expect("expanded skipped panel visible");
        assert!(
            skipped_rect.height > 220,
            "{label}: skipped list fills the page instead of four rows: {skipped_rect:?}"
        );
        assert_eq!(
            h.ui()[skipped_link].caption().replace('&', ""),
            "Hide skipped files"
        );
        for (index, item) in summary.skipped.iter().enumerate() {
            let row = h.ui()[skipped_list].item(index);
            assert_eq!(row.caption(), item.name);
            assert!(
                row.text(1).contains(&item.reason),
                "skip reason is shown: {:?}",
                row.text(1)
            );
        }
        save_app_screenshot(&mut h, &format!("r6-import-report-skipped-{label}.png"));

        h.click_widget(details_link);
        h.paint();
        h.paint();
        let details_expanded = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == DocKey::LossReport)
            .and_then(|document| document.loss.as_ref())
            .is_some_and(|loss| loss.details_expanded);
        assert!(details_expanded);
        assert!(h.ui()[details_panel].is_visible());
        let details_text = h.ui()[details_memo].text();
        assert!(
            details_text.contains("counts:") && details_text.contains("items=490"),
            "details hold the raw counts: {details_text}"
        );
        save_app_screenshot(&mut h, &format!("r6-import-report-details-{label}.png"));
    }
}

fn r7_link_prompt_form(h: &mut Harness<App>) -> Option<bevel::FormId> {
    let main = h.app().form;
    let buttons = h.widgets::<Button<Msg>>();
    let ui = h.ui();
    buttons.into_iter().find_map(|button| {
        let form = ui.form_of(button)?;
        (form != main
            && ui.form_caption(form) == Some("Link Records")
            && ui[button].caption().replace('&', "") == "Yes")
            .then_some(form)
    })
}

fn r7_dialog_text(h: &mut Harness<App>, form: bevel::FormId) -> String {
    let labels = h.widgets::<Label>();
    let ui = h.ui();
    labels
        .into_iter()
        .filter(|label| ui.form_of(*label) == Some(form))
        .map(|label| ui[label].caption().to_owned())
        .collect::<Vec<_>>()
        .join("\n")
}

fn r7_wait_for_open(h: &mut Harness<App>) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "project load timed out");
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
    h.paint();
    h.paint();
}

#[test]
fn r7_link_question_yes_links_everything_in_one_undo_step() {
    let temp = TempDir::new("r7-link-yes");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    write_link_undo_fixture(&config, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
    r7_wait_for_open(&mut h);

    let form = r7_link_prompt_form(&mut h).expect("the Link Records question opens");
    assert_eq!(h.ui().form_caption(form), Some("Link Records"));
    let text = r7_dialog_text(&mut h, form);
    assert!(
        text.contains("3 references in this project are stored as plain numbers"),
        "{text}"
    );
    assert!(
        text.contains("but they match existing records. Link them now? You can undo this."),
        "{text}"
    );
    assert!(
        text.contains("NPCs: 1") && text.contains("Quests: 1") && text.contains("Items: 1"),
        "the question names the kinds: {text}"
    );
    save_app_screenshot(&mut h, "r7-link-box-1024x768.png");

    h.press_key(InputKey::Enter, Modifiers::NONE);
    settle(&mut h);
    assert!(
        r7_link_prompt_form(&mut h).is_none(),
        "Enter is Yes and closes the question"
    );

    let open = h.app().open.as_ref().expect("open project");
    assert_eq!(
        open.project.tables["npcs"][&Key::new("witch").unwrap()]["behavior_id"],
        Value::Ref(RefValue::Key(Key::new("witch").unwrap()))
    );
    assert_eq!(
        open.project.tables["items"][&Key::new("sword").unwrap()]["class_requirement"],
        Value::Ref(RefValue::Key(Key::new("priest").unwrap()))
    );
    assert!(quest_text(&h).contains("StartQuest( @quest:tutorial )"));
    assert!(
        open.project.is_dirty(),
        "linking leaves the project unsaved"
    );
    assert_eq!(
        h.app().project_undo.undo_command().map(Command::label),
        Some("Link Records".to_owned())
    );
    let message = status_message_text(&mut h);
    assert!(message.starts_with("Linked "), "status summary: {message}");
    let output = h.app().output_lines.join("\n");
    assert!(output.contains(&message), "Output summary: {output}");

    // One undo brings every linked value back.
    let tree = h.app().project_tree;
    h.focus_widget(tree);
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    let open = h.app().open.as_ref().expect("open project");
    assert_eq!(
        open.project.tables["npcs"][&Key::new("witch").unwrap()]["behavior_id"],
        Value::Ref(RefValue::Dangling(14))
    );
    assert_eq!(
        open.project.tables["items"][&Key::new("sword").unwrap()]["class_requirement"],
        Value::Ref(RefValue::Dangling(2))
    );
    assert!(quest_text(&h).contains("StartQuest( 7 )"));
    assert!(
        !open.project.is_dirty(),
        "one undo returns to the saved state"
    );
}

#[test]
fn r7_link_question_waits_behind_recovery_question() {
    let temp = TempDir::new("r7-link-recovery");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    write_link_undo_fixture(&config, &project_dir);
    let hooks = TestHooks::set(Some(config.clone()), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
    r7_wait_for_open(&mut h);
    assert!(
        r7_link_prompt_form(&mut h).is_some(),
        "the link question opens first"
    );

    // Make an unsaved edit and simulate a crash so the next open asks to restore.
    let item_doc = DocKey::Record {
        table: "items".to_owned(),
        key: Key::new("sword").unwrap(),
    };
    h.send(Msg::Document(DocumentMsg::Open(item_doc.clone())));
    h.send(Msg::Editor(EditorMsg::Str {
        doc: item_doc,
        path: FieldPath::new("name"),
        value: "Recovered Sword".to_owned(),
        coalesce: false,
    }));
    h.paint();
    crate::recovery::snapshot_now_for_test(h.app()).expect("snapshot");
    h.send(Msg::Recovery(crate::msg::RecoveryMsg::CrashForTest));
    h.paint();
    drop(h);
    drop(hooks);

    let hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
    r7_wait_for_open(&mut h);
    assert!(h.app().recovery_has_offer(), "recovery asks first");
    assert!(
        r7_link_prompt_form(&mut h).is_none(),
        "the link question is not on top of the recovery question"
    );

    // Enter restores; the link question then appears.
    h.press_key(InputKey::Enter, Modifiers::NONE);
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        while h.wait_for_message(Duration::ZERO) {}
        h.paint();
        if !h.app().recovery_has_offer() && r7_link_prompt_form(&mut h).is_some() {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the link question follows once the recovery question is answered"
        );
        let _ = h.wait_for_message(Duration::from_millis(20));
    }
    assert!(r7_link_prompt_form(&mut h).is_some());
    drop(hooks);
    drop(temp);
}

fn r7_add_unlinked_item(project_dir: &Path, key_name: &str) {
    let root = project_dir.to_string_lossy().into_owned();
    let mut project = Project::load(&NativeFs, &root).expect("load project from disk");
    let mage = Key::new("mage").unwrap();
    project
        .lock
        .insert_if_missing("classes", mage.clone(), 3)
        .expect("lock mage id");
    project.mark_lock_dirty();
    if !project
        .tables
        .get("classes")
        .is_some_and(|classes| classes.contains_key(&mage))
    {
        let classes = project.schema("classes").expect("classes schema").clone();
        let mut record = eostudio_core::project::blank_record(&classes);
        record.insert("name".into(), Value::Str("Mage".to_owned()));
        project.insert_record("classes", mage, record);
    }
    let items = project.schema("items").expect("items schema").clone();
    let mut record = eostudio_core::project::blank_record(&items);
    record.insert("name".into(), Value::Str(key_name.to_owned()));
    record.insert("class_requirement".into(), Value::Int(3));
    project.insert_record("items", Key::new(key_name).unwrap(), record);
    project.save(&NativeFs, &root).expect("save project");
}

#[test]
fn r7_link_question_no_is_remembered_and_new_numbers_ask_again() {
    let temp = TempDir::new("r7-link-no");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    write_link_undo_fixture(&config, &project_dir);
    let hooks = TestHooks::set(Some(config.clone()), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
    r7_wait_for_open(&mut h);
    assert!(
        r7_link_prompt_form(&mut h).is_some(),
        "first open asks the question"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);
    assert!(
        r7_link_prompt_form(&mut h).is_none(),
        "Esc is No and closes the question"
    );
    assert_eq!(
        h.app().open.as_ref().unwrap().project.tables["items"][&Key::new("sword").unwrap()]["class_requirement"],
        Value::Ref(RefValue::Dangling(2)),
        "No leaves the numbers unlinked"
    );
    assert!(!h.app().open.as_ref().unwrap().project.is_dirty());
    let settings = Settings::load();
    let project_key = Settings::project_key(&project_dir);
    let declined = settings.declined_link_items(&project_key);
    assert_eq!(
        declined.len(),
        3,
        "one hash per distinct declined item, not the number list: {declined:?}"
    );
    assert!(
        declined
            .iter()
            .all(|hash| hash.len() == 8 && hash.chars().all(|ch| ch.is_ascii_hexdigit())),
        "each item is a short 8-digit hex hash: {declined:?}"
    );
    assert!(
        declined.windows(2).all(|pair| pair[0] < pair[1]),
        "the hashes are sorted: {declined:?}"
    );
    assert!(
        declined
            .iter()
            .all(|hash| !hash.contains("witch") && !hash.contains("sword")),
        "only hashes are stored: {declined:?}"
    );
    drop(h);
    drop(hooks);

    // Reopening the same project with the same numbers does not ask again.
    let hooks = TestHooks::set(Some(config.clone()), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
    r7_wait_for_open(&mut h);
    assert!(
        r7_link_prompt_form(&mut h).is_none(),
        "No is remembered for this project folder"
    );
    assert!(
        h.app()
            .problem_state
            .view
            .iter()
            .any(|row| row.problem.code == eostudio_core::validate::LINKABLE_NUMBERS),
        "the Problems hint stays available"
    );
    drop(h);
    drop(hooks);

    // A new unlinked number on disk changes the question and asks again.
    r7_add_unlinked_item(&project_dir, "shield");
    let hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
    r7_wait_for_open(&mut h);
    assert!(
        r7_link_prompt_form(&mut h).is_some(),
        "a new linkable number asks again"
    );
    let form = r7_link_prompt_form(&mut h).expect("question form");
    let text = r7_dialog_text(&mut h, form);
    assert!(
        text.contains("4 references") && text.contains("Items: 2"),
        "the new question counts the new number: {text}"
    );
    h.press_key(InputKey::Enter, Modifiers::NONE);
    settle(&mut h);
    let open = h.app().open.as_ref().unwrap();
    assert_eq!(
        open.project.tables["items"][&Key::new("shield").unwrap()]["class_requirement"],
        Value::Ref(RefValue::Key(Key::new("mage").unwrap()))
    );
    drop(hooks);
    drop(temp);
}

#[test]
fn r7_link_question_after_reload_from_disk_asks_once_for_new_numbers() {
    let temp = TempDir::new("r7-link-reload");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    write_link_undo_fixture(&config, &project_dir);
    {
        let root = project_dir.to_string_lossy().into_owned();
        let mut project = Project::load(&NativeFs, &root).expect("load fixture");
        let report = eostudio_core::link::link_project(&mut project);
        assert!(!report.is_empty());
        project.save(&NativeFs, &root).expect("save linked project");
    }
    let hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    crate::watch::set_watching_off_for_test(true);
    let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
    r7_wait_for_open(&mut h);
    assert!(
        r7_link_prompt_form(&mut h).is_none(),
        "nothing to link means no question"
    );

    // An external edit brings a plain number back on disk.
    {
        let root = project_dir.to_string_lossy().into_owned();
        let mut project = Project::load(&NativeFs, &root).expect("load project");
        let sword = Key::new("sword").unwrap();
        if let Some(record) = project
            .tables
            .get_mut("items")
            .and_then(|items| items.get_mut(&sword))
        {
            record.insert("class_requirement".into(), Value::Int(2));
        }
        project.mark_record_dirty("items", &sword);
        project.save(&NativeFs, &root).expect("save changed item");
    }
    h.send(Msg::Watch(crate::msg::WatchMsg::Changed {
        paths: vec!["items/sword.toml".to_owned()],
    }));
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        while h.wait_for_message(Duration::ZERO) {}
        h.paint();
        if r7_link_prompt_form(&mut h).is_some() {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "reload from disk with new linkable numbers asks once"
        );
        let _ = h.wait_for_message(Duration::from_millis(20));
    }
    let form = r7_link_prompt_form(&mut h).expect("question after reload");
    let text = r7_dialog_text(&mut h, form);
    assert!(
        text.contains("1 reference in this project is stored as a plain number"),
        "{text}"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);
    assert!(r7_link_prompt_form(&mut h).is_none());
    drop(hooks);
    drop(temp);
}

#[test]
fn r7_link_question_not_asked_after_import_into_open_project() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!(
            "skipping r7_link_question_not_asked_after_import_into_open_project: server data missing"
        );
        return;
    };
    let temp = TempDir::new("r7-link-import-open");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("config dir");
    real_import_test_project(&server, &project_dir);
    let hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    r7_wait_for_open(&mut h);
    assert!(r7_link_prompt_form(&mut h).is_none());

    use crate::dialogs::messages::WorkMsg;
    h.send(Msg::Menu(MenuMsg::ImportProject));
    h.paint();
    h.send(Msg::Work(WorkMsg::ImportAddPaths(vec![
        server.join("pub/dat001.eif"),
    ])));
    h.paint();
    wait_for_import_scan(&mut h);
    let row = h
        .app()
        .import_dialog
        .as_ref()
        .expect("Import dialog open")
        .rows
        .iter()
        .position(|row| row.info.label == "Items")
        .expect("Items row");
    let list = h.app().import_dialog.as_ref().unwrap().list;
    h.ui()[list].set_selected(Some(row));
    h.send(Msg::Work(WorkMsg::ImportSelect(Some(row))));
    h.send(Msg::Work(WorkMsg::ImportExisting(true)));
    h.paint();
    let ok = h.app().import_dialog.as_ref().unwrap().ok;
    h.click_widget(ok);
    let deadline = Instant::now() + Duration::from_secs(180);
    while !(h.app().import_dialog.is_none()
        && h.app().build_state.active_token.is_none()
        && h.app().open.as_ref().is_some_and(|open| {
            open.project
                .tables
                .get("items")
                .is_some_and(|items| items.len() == 490)
        }))
    {
        assert!(
            Instant::now() < deadline,
            "import into open project timed out"
        );
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
    // Let any background linking check finish too.
    let deadline = Instant::now() + Duration::from_secs(20);
    while Instant::now() < deadline {
        if !h.wait_for_message(Duration::from_millis(50)) {
            break;
        }
    }
    settle(&mut h);
    assert!(
        r7_link_prompt_form(&mut h).is_none(),
        "no question follows an import into the open project"
    );
    let open = h.app().open.as_ref().unwrap();
    assert_eq!(
        eostudio_core::link::linkable_count(&open.project),
        0,
        "the import linked everything by itself"
    );
    drop(hooks);
    drop(temp);
}

#[test]
fn r7_link_question_not_asked_after_new_project_with_import() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!(
            "skipping r7_link_question_not_asked_after_new_project_with_import: server data missing"
        );
        return;
    };
    let temp = TempDir::new("r7-link-import-new");
    let config = temp.path.join("config");
    fs::create_dir_all(&config).expect("config dir");
    let target = temp.path.join("imported");
    let _hooks = TestHooks::set(Some(config), None);
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    use crate::dialogs::messages::WorkMsg;
    h.send(Msg::Menu(MenuMsg::ImportProject));
    h.paint();
    let (target_edit, name_edit, ok) = {
        let dialog = h.app().import_dialog.as_ref().expect("import dialog");
        (dialog.target_edit, dialog.name_edit, dialog.ok)
    };
    let target_text = target.to_string_lossy().into_owned();
    h.ui()[target_edit].set_text(&target_text);
    h.send(Msg::Work(WorkMsg::ImportProjectFolder(target_text)));
    h.ui()[name_edit].set_text("Imported World");
    h.send(Msg::Work(WorkMsg::ImportProjectName(
        "Imported World".to_owned(),
    )));
    h.send(Msg::Work(WorkMsg::ImportAddPaths(vec![server])));
    h.paint();
    wait_for_import_scan(&mut h);
    h.click_widget(ok);
    let deadline = Instant::now() + Duration::from_secs(180);
    while !(h
        .app()
        .open
        .as_ref()
        .is_some_and(|open| open.path == target)
        && h.app().import_dialog.is_none()
        && h.app().build_state.active_token.is_none())
    {
        assert!(Instant::now() < deadline, "new project import timed out");
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
    let deadline = Instant::now() + Duration::from_secs(20);
    while Instant::now() < deadline {
        if !h.wait_for_message(Duration::from_millis(50)) {
            break;
        }
    }
    settle(&mut h);
    assert!(
        r7_link_prompt_form(&mut h).is_none(),
        "no question follows a new project import"
    );
    let open = h.app().open.as_ref().unwrap();
    assert_eq!(
        eostudio_core::link::linkable_count(&open.project),
        0,
        "the import linked everything by itself"
    );
}

#[test]
fn r7_link_has_no_project_menu_or_palette_command() {
    let (mut h, _temp, _hooks, _npc_doc, _quest_doc) =
        open_link_undo_fixture("r7-link-no-menu", (1100, 720));

    open_main_menu(&mut h, 'p');
    settle(&mut h);
    let project_menu = h.menu_items();
    assert!(
        project_menu
            .iter()
            .any(|(caption, _)| caption.replace('&', "") == "Validate"),
        "the Project menu opens: {project_menu:?}"
    );
    assert!(
        !project_menu.iter().any(|(caption, _)| {
            let text = caption.replace('&', "").to_lowercase();
            text.contains("link numbers") || text.contains("link records")
        }),
        "the Project menu has no link numbers item: {project_menu:?}"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);

    h.send(Msg::Menu(MenuMsg::ShowPalette));
    settle(&mut h);
    let labels: Vec<String> = h
        .app()
        .search_state
        .entries
        .iter()
        .filter(|entry| matches!(entry.group, crate::shell::search::SearchGroup::Commands))
        .map(|entry| entry.text.clone())
        .collect();
    assert!(
        !labels
            .iter()
            .any(|label| label.to_lowercase().contains("link numbers")
                || label.to_lowercase().contains("link records")),
        "the command palette has no link numbers command: {labels:?}"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);
}

fn r7_open_declined_fixture(label: &str) -> (TempDir, PathBuf, PathBuf) {
    let temp = TempDir::new(label);
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    write_link_undo_fixture(&config, &project_dir);
    {
        let hooks = TestHooks::set(Some(config.clone()), Some(project_dir.clone()));
        let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
        r7_wait_for_open(&mut h);
        assert!(
            r7_link_prompt_form(&mut h).is_some(),
            "first open asks the Link Records question"
        );
        h.press_key(InputKey::Escape, Modifiers::NONE);
        settle(&mut h);
        assert!(
            r7_link_prompt_form(&mut h).is_none(),
            "No closes the Link Records question"
        );
        assert!(
            h.app().link_prompt.pending.is_none(),
            "No leaves nothing pending"
        );
        drop(h);
        drop(hooks);
    }
    (temp, config, project_dir)
}

fn r7_reopen(config: &Path, project_dir: &Path) -> (Harness<App>, TestHooks) {
    let hooks = TestHooks::set(Some(config.to_path_buf()), Some(project_dir.to_path_buf()));
    let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
    r7_wait_for_open(&mut h);
    (h, hooks)
}

#[test]
fn r7_link_declined_set_survives_quest_typing_above_the_number() {
    let (_temp, config, project_dir) = r7_open_declined_fixture("r7-link2-quest-typing");
    let root = project_dir.to_string_lossy().into_owned();
    let mut project = Project::load(&NativeFs, &root).expect("load project");
    let caller = Key::new("caller").unwrap();
    let old = project.quests[&caller].clone();
    let new_text = old
        .text
        .replace("state begin\n{", "state begin\n{\n\t// typed above\n");
    assert_ne!(new_text, old.text);
    project.insert_quest(
        caller,
        eostudio_core::project::QuestSource {
            dialect: old.dialect,
            text: new_text,
        },
    );
    project.save(&NativeFs, &root).expect("save changed quest");

    let (mut h, hooks) = r7_reopen(&config, &project_dir);
    assert!(
        r7_link_prompt_form(&mut h).is_none(),
        "a quest byte offset change is not a new linkable item"
    );
    drop(hooks);
}

#[test]
fn r7_link_declined_set_survives_linking_one_number_by_hand() {
    let (_temp, config, project_dir) = r7_open_declined_fixture("r7-link2-manual-link");
    let root = project_dir.to_string_lossy().into_owned();
    let mut project = Project::load(&NativeFs, &root).expect("load project");
    let sword = Key::new("sword").unwrap();
    project
        .tables
        .get_mut("items")
        .and_then(|items| items.get_mut(&sword))
        .expect("sword record")
        .insert(
            "class_requirement".into(),
            Value::Ref(RefValue::Key(Key::new("priest").unwrap())),
        );
    project.mark_record_dirty("items", &sword);
    project.save(&NativeFs, &root).expect("save linked item");

    let (mut h, hooks) = r7_reopen(&config, &project_dir);
    assert!(
        r7_link_prompt_form(&mut h).is_none(),
        "linking one declined number by hand does not ask about the rest"
    );
    drop(hooks);
}

#[test]
fn r7_link_declined_set_survives_removing_a_record() {
    let (_temp, config, project_dir) = r7_open_declined_fixture("r7-link2-remove-record");
    let root = project_dir.to_string_lossy().into_owned();
    let mut project = Project::load(&NativeFs, &root).expect("load project");
    let sword = Key::new("sword").unwrap();
    project.remove_record("items", &sword);
    project.save(&NativeFs, &root).expect("save removed item");

    let (mut h, hooks) = r7_reopen(&config, &project_dir);
    assert!(
        r7_link_prompt_form(&mut h).is_none(),
        "removing a record does not ask about the remaining declined numbers"
    );
    drop(hooks);
}

#[test]
fn r7_link_declined_set_asks_for_a_new_number_with_total_count() {
    let (_temp, config, project_dir) = r7_open_declined_fixture("r7-link2-new-number");
    r7_add_unlinked_item(&project_dir, "shield");

    let (mut h, hooks) = r7_reopen(&config, &project_dir);
    let form = r7_link_prompt_form(&mut h).expect("a new number asks again");
    let text = r7_dialog_text(&mut h, form);
    assert!(
        text.contains("4 references") && text.contains("Items: 2"),
        "the question counts all current linkable numbers: {text}"
    );
    drop(hooks);
}

#[test]
fn r7_link_prompt_pending_is_cleared_on_every_way_out() {
    // 1. Yes clears pending and the box cannot appear a second time.
    {
        let temp = TempDir::new("r7-link2-yes-pending");
        let config = temp.path.join("config");
        let project_dir = temp.path.join("project");
        write_link_undo_fixture(&config, &project_dir);
        let hooks = TestHooks::set(Some(config), Some(project_dir));
        let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
        r7_wait_for_open(&mut h);
        assert!(r7_link_prompt_form(&mut h).is_some());
        h.press_key(InputKey::Enter, Modifiers::NONE);
        settle(&mut h);
        assert!(
            h.app().link_prompt.pending.is_none(),
            "Yes clears link_prompt.pending"
        );
        assert!(h.app().link_prompt.form.is_none());
        h.run_timers();
        settle(&mut h);
        assert!(
            r7_link_prompt_form(&mut h).is_none(),
            "the box cannot appear a second time after Yes"
        );
        assert!(h.app().link_prompt.pending.is_none());
        drop(h);
        drop(hooks);
    }

    // 2. Closing the box (Esc / No) clears pending too.
    {
        let temp = TempDir::new("r7-link2-close-pending");
        let config = temp.path.join("config");
        let project_dir = temp.path.join("project");
        write_link_undo_fixture(&config, &project_dir);
        let hooks = TestHooks::set(Some(config), Some(project_dir));
        let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
        r7_wait_for_open(&mut h);
        assert!(r7_link_prompt_form(&mut h).is_some());
        h.press_key(InputKey::Escape, Modifiers::NONE);
        settle(&mut h);
        assert!(
            h.app().link_prompt.pending.is_none(),
            "closing the box clears link_prompt.pending"
        );
        assert!(h.app().link_prompt.form.is_none());
        h.run_timers();
        settle(&mut h);
        assert!(r7_link_prompt_form(&mut h).is_none());
        drop(h);
        drop(hooks);
    }

    // 3. Switching to another project clears pending and closes the box.
    {
        let temp = TempDir::new("r7-link2-switch-pending");
        let config = temp.path.join("config");
        let first_dir = temp.path.join("first");
        let second_dir = temp.path.join("second");
        write_link_undo_fixture(&config, &first_dir);
        {
            let root = second_dir.to_string_lossy().into_owned();
            let mut project = Project::from_preset("0.3.x", "Second").expect("preset");
            let items = project.schema("items").expect("items schema").clone();
            let mut item = eostudio_core::project::blank_record(&items);
            item.insert("name".into(), Value::Str("Plain Item".to_owned()));
            project.insert_record("items", Key::new("plain_item").unwrap(), item);
            project.save(&NativeFs, &root).expect("save second project");
        }
        let hooks = TestHooks::set(Some(config), Some(first_dir));
        let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
        r7_wait_for_open(&mut h);
        assert!(r7_link_prompt_form(&mut h).is_some());
        h.send(Msg::Menu(MenuMsg::OpenRecent(second_dir)));
        let deadline = Instant::now() + Duration::from_secs(30);
        while h
            .app()
            .open
            .as_ref()
            .is_none_or(|open| open.project.manifest.name != "Second")
        {
            assert!(Instant::now() < deadline, "project switch timed out");
            let _ = h.wait_for_message(Duration::from_millis(50));
        }
        settle(&mut h);
        assert!(
            h.app().link_prompt.pending.is_none(),
            "project switch clears link_prompt.pending"
        );
        assert!(h.app().link_prompt.form.is_none());
        assert!(r7_link_prompt_form(&mut h).is_none());
        h.run_timers();
        settle(&mut h);
        assert!(r7_link_prompt_form(&mut h).is_none());
        drop(h);
        drop(hooks);
    }

    // 4. Linking by hand while the question waits behind another question
    //    clears pending, and the box never appears afterwards.
    {
        let temp = TempDir::new("r7-link2-manual-pending");
        let config = temp.path.join("config");
        let project_dir = temp.path.join("project");
        write_link_undo_fixture(&config, &project_dir);
        {
            let hooks = TestHooks::set(Some(config.clone()), Some(project_dir.clone()));
            let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
            r7_wait_for_open(&mut h);
            let item_doc = DocKey::Record {
                table: "items".to_owned(),
                key: Key::new("sword").unwrap(),
            };
            h.send(Msg::Document(DocumentMsg::Open(item_doc.clone())));
            h.send(Msg::Editor(EditorMsg::Str {
                doc: item_doc,
                path: FieldPath::new("name"),
                value: "Recovered Sword".to_owned(),
                coalesce: false,
            }));
            h.paint();
            crate::recovery::snapshot_now_for_test(h.app()).expect("snapshot");
            h.send(Msg::Recovery(crate::msg::RecoveryMsg::CrashForTest));
            h.paint();
            drop(h);
            drop(hooks);
        }
        let hooks = TestHooks::set(Some(config), Some(project_dir));
        let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
        r7_wait_for_open(&mut h);
        assert!(h.app().recovery_has_offer(), "recovery question is on top");
        assert!(
            h.app().link_prompt.pending.is_some(),
            "the link question is waiting behind recovery"
        );
        assert!(h.app().link_prompt.form.is_none());
        let row = h
            .app()
            .problem_state
            .view
            .iter()
            .position(|row| row.problem.code == eostudio_core::validate::LINKABLE_NUMBERS)
            .expect("linkable numbers hint");
        h.send(Msg::Problems(ProblemsMsg::Activate(row)));
        settle(&mut h);
        assert!(
            h.app().link_prompt.pending.is_none(),
            "linking through Problems clears the waiting link prompt"
        );
        assert!(h.app().link_prompt.form.is_none());
        // Decide later on recovery: the waiting link box must not appear now.
        h.press_key(InputKey::Escape, Modifiers::NONE);
        settle(&mut h);
        h.run_timers();
        settle(&mut h);
        assert!(r7_link_prompt_form(&mut h).is_none());
        assert!(h.app().link_prompt.pending.is_none());
        drop(h);
        drop(hooks);
    }
}

#[test]
fn r7_link_prompt_manual_link_while_waiting_clears_pending() {
    let temp = TempDir::new("r7-link2-manual-edit-pending");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    write_link_undo_fixture(&config, &project_dir);
    {
        let hooks = TestHooks::set(Some(config.clone()), Some(project_dir.clone()));
        let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
        r7_wait_for_open(&mut h);
        let item_doc = DocKey::Record {
            table: "items".to_owned(),
            key: Key::new("sword").unwrap(),
        };
        h.send(Msg::Document(DocumentMsg::Open(item_doc.clone())));
        h.send(Msg::Editor(EditorMsg::Str {
            doc: item_doc,
            path: FieldPath::new("name"),
            value: "Recovered Sword".to_owned(),
            coalesce: false,
        }));
        h.paint();
        crate::recovery::snapshot_now_for_test(h.app()).expect("snapshot");
        h.send(Msg::Recovery(crate::msg::RecoveryMsg::CrashForTest));
        h.paint();
        drop(h);
        drop(hooks);
    }
    let hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
    r7_wait_for_open(&mut h);
    assert!(h.app().recovery_has_offer());
    assert!(
        h.app().link_prompt.pending.is_some(),
        "the link question waits behind recovery"
    );
    assert!(h.app().link_prompt.form.is_none());

    // The user links one number by hand while the question is waiting.
    let sword = Key::new("sword").unwrap();
    let old =
        h.app().open.as_ref().unwrap().project.tables["items"][&sword]["class_requirement"].clone();
    h.send(Msg::Command(CommandMsg::ApplyProjectForTest {
        command: Command::SetValue {
            target: RecordRef::new("items".to_owned(), sword),
            path: FieldPath::new("class_requirement"),
            old,
            new: Value::Ref(RefValue::Key(Key::new("priest").unwrap())),
        },
        coalesce: false,
    }));
    settle(&mut h);
    assert!(
        h.app().link_prompt.pending.is_none(),
        "linking by hand while the question waits clears link_prompt.pending"
    );
    // Answer recovery Decide Later: no link box appears afterwards.
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);
    h.run_timers();
    settle(&mut h);
    assert!(r7_link_prompt_form(&mut h).is_none());
    assert!(h.app().link_prompt.pending.is_none());
    drop(h);
    drop(hooks);
}
