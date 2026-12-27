//! Project-wide linking and the "Link Numbers to Records" command.

use super::harness::*;

fn settle(h: &mut Harness<App>) {
    let _ = h.render();
    let _ = h.render();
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

    h.send(Msg::Menu(MenuMsg::LinkNumbers));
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
            .expect("behaviour field")
        {
            FieldBinding::Ref { field } => field.clone(),
            other => panic!("behaviour field is a reference: {other:?}"),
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

    // Running it again says everything is already linked and adds no undo step.
    let undo_before = format!(
        "{:?}",
        h.app().project_undo.undo_command().map(Command::label)
    );
    h.send(Msg::Menu(MenuMsg::LinkNumbers));
    settle(&mut h);
    let message = h.ui()[status].text(0).unwrap_or_default().to_owned();
    assert_eq!(message, "Everything is already linked");
    assert_eq!(
        format!(
            "{:?}",
            h.app().project_undo.undo_command().map(Command::label)
        ),
        undo_before,
        "a second run is a no-op"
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
