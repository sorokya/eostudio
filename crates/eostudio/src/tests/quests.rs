use super::harness::*;

use std::sync::Arc;

use bevel::TooltipOptions;
use eostudio_core::project::{QuestDialect, QuestSource};
use eostudio_quest::{DiagnosticCode, Dialect};

use crate::msg::QuestMsg;

type Fixture<T> = (Harness<App>, TempDir, TestHooks, Arc<Project>, T);

fn load_fixture<T>(label: &str, prepare: impl FnOnce(&mut Project) -> T) -> Option<Fixture<T>> {
    let server = eostudio_testdata::server()?;
    let client_dir = eostudio_testdata::client()?;
    let temp = TempDir::new(label);
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config dir");
    let files = read_tree(&server);
    let mut project =
        Project::from_preset("0.0.28", "M8 C Test Project", "0.0.28").expect("create preset");
    vanilla::import(&files, &mut project).expect("import vanilla server test data");
    let clients = read_client_tree(&client_dir);
    client::import(&clients, &mut project).expect("import vanilla client test data");
    let prepared = prepare(&mut project);
    let root = project_dir.to_string_lossy().into_owned();
    project
        .save(&NativeFs, &root)
        .expect("save fixture project");
    let hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    let deadline = Instant::now() + Duration::from_secs(60);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "project load timed out");
        let _ = h.wait_for_message(Duration::from_millis(100));
    }
    let _ = h.render();
    let project = h.app().open.as_ref().unwrap().project.clone();
    Some((h, temp, hooks, project, prepared))
}

fn insert_quest(project: &mut Project, key: &str, source: &str) -> Key {
    let key = Key::new(key).expect("valid quest key");
    project.insert_quest(
        key.clone(),
        QuestSource {
            dialect: QuestDialect::Original,
            text: source.to_owned(),
        },
    );
    key
}

fn open_quest(h: &mut Harness<App>, key: &Key) -> DocKey {
    let doc = DocKey::Quest(key.clone());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    let _ = h.render();
    doc
}

fn quest_memo(h: &Harness<App>, doc: &DocKey) -> bevel::Handle<bevel::Memo<Msg>> {
    h.app()
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .and_then(|document| document.quest.as_ref())
        .map(|quest| quest.memo)
        .expect("quest document open")
}

fn quest_current(h: &Harness<App>, doc: &DocKey) -> String {
    h.app()
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .and_then(|document| document.quest.as_ref())
        .map(|quest| quest.current.clone())
        .expect("quest document open")
}

fn first_key(project: &Project, table: &str) -> Key {
    project
        .tables
        .get(table)
        .and_then(|records| records.keys().next())
        .cloned()
        .unwrap_or_else(|| panic!("{table} has a record"))
}

fn sample_quest_source(project: &Project) -> (String, Key, Key, Key) {
    let item = first_key(project, "items");
    let npc = first_key(project, "npcs");
    let map = project
        .map_documents
        .keys()
        .next()
        .cloned()
        .expect("a map exists");
    let source = format!(
        "// M8 C quest editor sample\n\
Main\n\
{{\n\
\tquestname \"Editor Test\"\n\
\tversion 2\n\
}}\n\
\n\
state Begin\n\
{{\n\
\tdesc \"Talk to the keeper\"\n\
\taction AddNpcText(@npc:{}, \"Hello there\")\n\
\taction GiveItem(@item:{}, 2)\n\
\taction SetMap(@map:{}, 5, 6)\n\
\trule InputNpc(1) goto Next\n\
\trule EnterCoord(@map:{}, 5, 6) goto Next\n\
}}\n\
\n\
state Next\n\
{{\n\
\tdesc \"All done\"\n\
\taction ShowHint(\"All done\")\n\
\taction End()\n\
}}\n",
        npc.as_str(),
        item.as_str(),
        map.as_str(),
        map.as_str()
    );
    (source, item, npc, map)
}

fn wait_for_thumbs(h: &mut Harness<App>) {
    // Let the shared thumbnail worker answer the snapshot's icon requests.
    for _ in 0..20 {
        let _ = h.wait_for_message(Duration::from_millis(25));
    }
    let _ = h.render();
}

#[test]
fn m8_c_quest_editor_highlight_completion_signature_and_screenshots() {
    let Some((mut h, _temp, _hooks, _project, (source, key, item_key))) =
        load_fixture("m8-c-editor", |project| {
            let (source, item, _npc, _map) = sample_quest_source(project);
            let key = insert_quest(project, "m8_c_sample", &source);
            (source, key, item)
        })
    else {
        eprintln!(
            "skipping m8_c_quest_editor_highlight_completion_signature_and_screenshots: test data is missing"
        );
        return;
    };
    let doc = open_quest(&mut h, &key);
    let memo = quest_memo(&h, &doc);

    // Highlighting, chips and diagnostics update from the language core.
    let quest = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.quest.as_ref())
        .expect("quest state");
    assert_eq!(quest.dialect, Dialect::Original);
    assert_eq!(quest.current, source);
    assert!(
        quest.analysis.diagnostics.is_empty(),
        "sample quest has no diagnostics: {:#?}",
        quest.analysis.diagnostics
    );
    assert_eq!(h.ui()[memo].text(), source);
    assert_eq!(h.ui()[memo].chips().len(), 4, "four reference chips");
    save_app_screenshot(&mut h, "m8-c-highlighted.png");

    // Automatic completion at an argument position (typing `(` over the existing one)
    // and the signature hint from the catalogue with its dialect note.
    let call_byte = source.find("ShowHint(").expect("ShowHint call") + "ShowHint".len();
    let call_char = source[..call_byte].chars().count();
    h.focus_widget(memo);
    h.ui()[memo].select(call_char, call_char + 1);
    h.type_text("(");
    let _ = h.render();
    assert!(h.ui()[memo].hint_open(), "signature hint opens at the call");
    assert_eq!(h.ui()[memo].hint_argument(), Some(0));
    assert!(
        h.ui()[memo]
            .hint_doc()
            .is_some_and(|doc| doc.contains("original")),
        "signature hint carries the dialect note and doc"
    );
    // Esc closes an automatically opened argument list and leaves the hint visible.
    if h.ui()[memo].completion_open() {
        h.press_key(InputKey::Escape, Modifiers::NONE);
    }
    let _ = h.render();
    assert!(h.ui()[memo].hint_open());
    save_app_screenshot(&mut h, "m8-c-signature.png");
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();

    // Completion: typed item picker offers symbolic references with item icons.
    let token = format!("@item:{}", item_key.as_str());
    let token_byte = source.find(&token).expect("item reference in sample");
    let token_start = source[..token_byte].chars().count();
    let token_end = source[..token_byte + token.len()].chars().count();
    h.focus_widget(memo);
    h.ui()[memo].select(token_start, token_end);
    wait_for_thumbs(&mut h);
    let prefix = item_key.as_str().chars().next().unwrap_or('g').to_string();
    h.type_text(&format!("@item:{prefix}"));
    let _ = h.render();
    assert!(
        h.ui()[memo].completion_open(),
        "typed reference opens completion"
    );
    assert!(
        h.ui()[memo].completion_visible_rows() > 0,
        "typed item picker has rows"
    );
    let selected = h.ui()[memo]
        .completion_selected()
        .unwrap_or_default()
        .to_owned();
    assert!(
        selected.starts_with("@item:"),
        "item picker offers a symbolic reference, got {selected:?}"
    );
    save_app_screenshot(&mut h, "m8-c-completion.png");
    h.press_key(InputKey::Escape, Modifiers::NONE);
    assert!(!h.ui()[memo].completion_open());
}

#[test]
fn m8_c_quest_editor_diagnostics_goto_references_rename_undo_save_and_squiggle() {
    let source = "// Action test\n\
Main\n\
{\n\
\tquestname \"Actions\"\n\
\tversion 2\n\
}\n\
\n\
state Begin\n\
{\n\
\taction Nope()\n\
\trule InputNpc(1) goto Missing\n\
\trule InputNpc(2) goto Next\n\
}\n\
\n\
state Next\n\
{\n\
\taction End()\n\
}\n";
    let Some((mut h, temp, _hooks, _project, key)) = load_fixture("m8-c-actions", |project| {
        insert_quest(project, "m8_c_actions", source)
    }) else {
        eprintln!(
            "skipping m8_c_quest_editor_diagnostics_goto_references_rename_undo_save_and_squiggle: test data is missing"
        );
        return;
    };
    let doc = open_quest(&mut h, &key);
    let memo = quest_memo(&h, &doc);
    let quest = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.quest.as_ref())
        .expect("quest state");
    let codes: Vec<_> = quest
        .analysis
        .diagnostics
        .iter()
        .map(|diagnostic| diagnostic.code)
        .collect();
    assert!(codes.contains(&DiagnosticCode::UnknownAction), "{codes:?}");
    assert!(codes.contains(&DiagnosticCode::UnknownState), "{codes:?}");
    assert!(!h.ui()[memo].decorations().is_empty());

    // Hover a squiggle: the decoration hint supplies the diagnostic tooltip.
    h.ui().set_tooltip_options(TooltipOptions {
        initial: Duration::ZERO,
        reshow: Duration::ZERO,
        autopop: Duration::ZERO,
        max_width: 0,
    });
    let missing_byte = source.find("Missing").expect("unknown state");
    let missing_char = source[..missing_byte].chars().count();
    let caret = h.ui()[memo]
        .caret_rect_at(missing_char + 2)
        .expect("diagnostic row laid out");
    let widget = h.widget_rect(memo).expect("memo visible");
    let point = Point::new(widget.x + caret.x + 8, widget.y + caret.y + 4);
    h.pointer_move(point);
    h.run_timers_after(Duration::from_millis(1));
    let tooltip = h
        .ui()
        .tooltip_text()
        .expect("diagnostic tooltip visible")
        .to_owned();
    assert!(
        tooltip.contains("unknown state 'Missing'"),
        "tooltip shows diagnostic message: {tooltip}"
    );
    save_app_screenshot(&mut h, "m8-c-squiggle.png");
    h.pointer_move(Point::new(0, 0));

    // F12 go to state: from the goto target to the state definition.
    let goto_byte = source.find("goto Next").expect("goto Next") + "goto ".len();
    h.focus_widget(memo);
    h.ui()[memo].set_caret_byte(goto_byte);
    h.press_key(InputKey::F(12), Modifiers::NONE);
    let _ = h.render();
    let definition_byte = source.find("state Next").expect("Next definition") + "state ".len();
    let definition_char = source[..definition_byte].chars().count();
    let (sel_start, sel_end) = h.ui()[memo].selection();
    assert_eq!(
        (sel_start, sel_end),
        (definition_char, definition_char + "Next".len())
    );

    // Shift+F12 find references lists definition, goto and owner.
    h.ui()[memo].set_caret_byte(definition_byte);
    h.focus_widget(memo);
    h.press_key(InputKey::F(12), Modifiers::SHIFT);
    let _ = h.render();
    let (row_count, goto_row) = {
        let quest = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.quest.as_ref())
            .expect("quest state");
        let list = quest.reference_list.as_ref().expect("references list open");
        let goto_row = list
            .occurrences
            .iter()
            .position(|occurrence| occurrence.kind == eostudio_quest::StateOccurrenceKind::Goto)
            .expect("a goto occurrence");
        (list.occurrences.len(), goto_row)
    };
    assert_eq!(row_count, 2, "definition and goto ref");
    h.send(Msg::Quest(QuestMsg::ReferenceActivate {
        doc: doc.clone(),
        row: goto_row,
    }));
    let _ = h.render();
    let goto_char = source[..goto_byte].chars().count();
    let (sel_start, _) = h.ui()[memo].selection();
    assert_eq!(sel_start, goto_char, "activated occurrence is selected");
    assert!(
        h.app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.quest.as_ref())
            .is_some_and(|quest| quest.reference_list.is_none())
    );

    // F2 rename state updates the definition and all references as one undo step.
    h.focus_widget(memo);
    h.ui()[memo].set_caret_byte(definition_byte);
    h.press_key(InputKey::F(2), Modifiers::NONE);
    let _ = h.render();
    assert!(
        h.app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.quest.as_ref())
            .is_some_and(|quest| quest.rename.is_some()),
        "F2 opens the rename dialog"
    );
    h.send(Msg::Quest(QuestMsg::RenameText {
        doc: doc.clone(),
        text: "Afterwards".to_owned(),
    }));
    let _ = h.render();
    h.send(Msg::Quest(QuestMsg::RenameResult {
        doc: doc.clone(),
        result: bevel::ModalResult::Ok,
    }));
    let _ = h.render();
    let renamed = quest_current(&h, &doc);
    assert!(renamed.contains("state Afterwards"));
    assert!(renamed.contains("goto Afterwards"));
    assert!(!renamed.contains("state Next"));
    assert_eq!(
        h.app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .map(|document| document.dirty),
        Some(true)
    );

    // Document undo/redo through the Edit menu.
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(quest_current(&h, &doc), source);
    assert_eq!(h.ui()[memo].text(), source);
    h.send(Msg::Menu(MenuMsg::Redo));
    let _ = h.render();
    assert_eq!(quest_current(&h, &doc), renamed);
    assert_eq!(h.ui()[memo].text(), renamed);

    // Save writes the quest source through the project save.
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    let dirty = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .map(|document| document.dirty);
    assert_eq!(dirty, Some(false));
    let path = temp.path.join("project/quests/m8_c_actions.oqf");
    let saved = fs::read_to_string(&path).expect("saved quest file");
    assert!(saved.contains("state Afterwards"));

    // A clean save point stays clean and the project's own dirty flag clears.
    assert!(
        !h.app()
            .open
            .as_ref()
            .expect("open project")
            .project
            .is_dirty()
    );
}

#[test]
fn m8_c_quest_editor_coordinate_picker_inserts_map_x_y() {
    let Some((mut h, _temp, _hooks, project, (map_key, source, key))) =
        load_fixture("m8-c-coords", |project| {
            let map_key = project
                .map_documents
                .keys()
                .next()
                .cloned()
                .expect("a map exists");
            let source = format!(
                "state Begin\n{{\n\taction SetMap(@map:{}, 1, 2)\n}}\n",
                map_key.as_str()
            );
            let key = insert_quest(project, "m8_c_coords", &source);
            (map_key, source, key)
        })
    else {
        eprintln!(
            "skipping m8_c_quest_editor_coordinate_picker_inserts_map_x_y: test data is missing"
        );
        return;
    };
    let doc = open_quest(&mut h, &key);
    let memo = quest_memo(&h, &doc);

    // Put the caret inside the X argument (second argument) and open completion.
    let x_byte = source.find("1, 2").expect("X argument");
    h.focus_widget(memo);
    h.ui()[memo].set_caret_byte(x_byte);
    h.press_key(InputKey::Char(' '), Modifiers::CTRL);
    let _ = h.render();
    assert!(h.ui()[memo].completion_open());
    assert_eq!(
        h.ui()[memo].completion_selected(),
        Some("Pick on map\u{2026}"),
        "coordinate arguments offer the map picker"
    );
    h.press_key(InputKey::Enter, Modifiers::NONE);
    let _ = h.render();
    assert!(
        h.app().coord_picker.is_some(),
        "accepting Pick on map opens the M5 coordinate picker"
    );
    assert_eq!(
        quest_current(&h, &doc),
        source,
        "the command completion item leaves the source unchanged until a tile is picked"
    );

    // Pick a valid tile with a click in the viewport.
    let picker = h.app().coord_picker.as_ref().expect("picker open");
    let map = project
        .map_documents
        .get(&picker.map_key)
        .expect("picker map");
    let map_schema = project.map_schema().expect("map schema");
    assert_eq!(picker.map_key, map_key);
    let tile = picker.map_view.center;
    assert!(
        picker.tile_allowed(map, map_schema, tile),
        "view centre tile allowed"
    );
    let (point, _rect) = {
        let view = &picker.map_view;
        let rect = h
            .widget_rect(view.viewport)
            .expect("picker viewport visible");
        let (sx, sy) = view.tile_screen_point(tile);
        (Point::new(rect.x + sx, rect.y + sy), rect)
    };
    h.click(point);
    let _ = h.render();
    assert!(h.app().coord_picker.is_none(), "picking closes the picker");
    let updated = quest_current(&h, &doc);
    assert!(
        updated.contains(&format!(
            "SetMap(@map:{}, {}, {})",
            map_key.as_str(),
            tile.0,
            tile.1
        )),
        "picked map/X/Y text inserted: {updated}"
    );
    assert_eq!(h.ui()[memo].text(), updated);

    // Undo restores the original triple in one step.
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(quest_current(&h, &doc), source);
    assert_eq!(h.ui()[memo].text(), source);
}

#[test]
fn m8_quest_editor_edits_update_refs_problems_and_key_rename() {
    let Some((mut h, _temp, _hooks, _project, (source, key, item_key))) =
        load_fixture("m8-int-refs", |project| {
            let (source, item, _npc, _map) = sample_quest_source(project);
            let key = insert_quest(project, "m8_int_refs", &source);
            (source, key, item)
        })
    else {
        eprintln!(
            "skipping m8_quest_editor_edits_update_refs_problems_and_key_rename: test data is missing"
        );
        return;
    };
    let doc = open_quest(&mut h, &key);
    let memo = quest_memo(&h, &doc);

    let refs_to_item = |h: &Harness<App>, target: &Key| {
        h.app()
            .open
            .as_ref()
            .expect("open project")
            .refs
            .refs_to("items", target)
            .iter()
            .any(|site| matches!(&site.source, eostudio_core::index::Source::Quest { key: quest_key } if quest_key == &key))
    };
    assert!(refs_to_item(&h, &item_key), "quest reference is indexed");

    // Editing the quest updates RefIndex and Problems live.
    let missing = Key::new("definitely_missing_item").expect("key");
    let edited = source.replace(
        &format!("@item:{}", item_key.as_str()),
        &format!("@item:{}", missing.as_str()),
    );
    assert_ne!(edited, source);
    h.send(Msg::Quest(QuestMsg::TextChanged {
        doc: doc.clone(),
        text: edited.clone(),
    }));
    let _ = h.render();
    assert!(!refs_to_item(&h, &item_key), "old quest edge removed");
    assert!(refs_to_item(&h, &missing), "new quest edge indexed");
    h.run_timers_after(Duration::from_millis(300));
    let _ = h.render();
    assert!(
        h.app().problem_state.all.iter().any(|problem| {
            problem.code == eostudio_core::validate::MISSING_REF
                && problem.message.contains(missing.as_str())
                && matches!(
                    &problem.location,
                    eostudio_core::validate::Location::File { path }
                        if path.starts_with("quests/m8_int_refs.oqf:")
                )
        }),
        "Problems reports the missing quest reference live"
    );

    // Rename key of a referenced record rewrites the open quest editor source.
    h.send(Msg::Quest(QuestMsg::TextChanged {
        doc: doc.clone(),
        text: source.clone(),
    }));
    let _ = h.render();
    assert!(refs_to_item(&h, &item_key), "original quest edge restored");
    let new_key_text = format!("{}_renamed", item_key.as_str());
    let new_item = Key::new(&new_key_text).expect("valid new key");
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::RenameKey,
        node_key: format!("record:items:{}", item_key.as_str()),
    }));
    let _ = h.render();
    h.send(Msg::Tree(TreeMsg::RenameKeyText(new_key_text.clone())));
    let _ = h.render();
    h.send(Msg::Tree(TreeMsg::RenameKeyResult(bevel::ModalResult::Ok)));
    let _ = h.render();
    let expected = source.replace(
        &format!("@item:{}", item_key.as_str()),
        &format!("@item:{}", new_item.as_str()),
    );
    assert_eq!(
        quest_current(&h, &doc),
        expected,
        "editor text follows rename"
    );
    assert_eq!(h.ui()[memo].text(), expected, "memo follows rename");
    assert!(
        refs_to_item(&h, &new_item),
        "renamed quest edge points at the new key"
    );
}
