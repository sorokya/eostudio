use super::harness::*;

use std::sync::Arc;

use bevel::{Edit, LinkLabel, ModalResult, MouseButtons, MouseEvent, MouseKind, TooltipOptions};
use eostudio_core::index::Source;
use eostudio_core::project::{QuestDialect, QuestMeta, QuestSource};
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
    let npc = project
        .tables
        .get("npcs")
        .and_then(|records| {
            records
                .keys()
                .find(|key| eostudio_core::quest::npc_behavior_number(project, key).is_some())
        })
        .cloned()
        .unwrap_or_else(|| first_key(project, "npcs"));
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

fn button_with_caption(h: &mut Harness<App>, caption: &str) -> Option<Handle<Button<Msg>>> {
    let widgets = h.widgets::<Button<Msg>>();
    widgets.into_iter().find(|button| {
        h.ui()[*button].caption().replace('&', "") == caption && h.widget_rect(*button).is_some()
    })
}

fn type_into(h: &mut Harness<App>, edit: Handle<Edit<Msg>>, text: &str) {
    h.focus_widget(edit);
    h.ui()[edit].select_all();
    if text.is_empty() {
        h.press_key(InputKey::Backspace, Modifiers::NONE);
    } else {
        h.type_text(text);
    }
    let _ = h.render();
}

fn quest_doc_state<'a>(h: &'a Harness<App>, doc: &DocKey) -> &'a crate::quest_doc::QuestDoc {
    h.app()
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .and_then(|document| document.quest.as_ref())
        .expect("quest document open")
}

fn wait_graph_ready(h: &mut Harness<App>, doc: &DocKey) {
    for _ in 0..40 {
        let _ = h.render();
        let ready = h
            .app()
            .documents
            .iter()
            .find(|document| &document.key == doc)
            .and_then(|document| document.quest.as_ref())
            .is_some_and(|quest| quest.graph_fitted && quest.graph_size.0 > 700);
        if ready {
            let _ = h.render();
            return;
        }
        let _ = h.wait_for_message(Duration::from_millis(10));
    }
    panic!("state graph was not laid out");
}

#[test]
fn m8_d_quest_lifecycle_metadata_rename_delete_and_screenshots() {
    let alpha_source = "// M8 D lifecycle quest\nMain\n{\n\tquestname \"Alpha Quest\"\n\tversion 2\n}\n\nstate Begin\n{\n\tdesc \"Start here\"\n\taction ShowHint(\"Hello\")\n\trule InputNpc(1) goto Next\n}\n\nstate Next\n{\n\tdesc \"Finish\"\n\taction End()\n}\n";
    let other_source = "main\n{\n\tquestname \"Other Quest\"\n\tversion 2\n}\n\nstate begin\n{\n\tdesc \"Calls alpha\"\n\taction StartQuest(9001, \"Begin\")\n\taction SetQuestState(9001, \"Next\")\n\taction End()\n}\n";
    let Some((mut h, temp, _hooks, _project, (alpha, other, npc_key, npc_name))) =
        load_fixture("m8-d-lifecycle", |project| {
            let alpha = insert_quest(project, "m8_d_alpha", alpha_source);
            project
                .lock
                .insert_if_missing("quests", alpha.clone(), 9001)
                .expect("lock alpha id");
            let other = Key::new("m8_d_other").expect("other key");
            project.insert_quest(
                other.clone(),
                QuestSource {
                    dialect: QuestDialect::EoPlus,
                    text: other_source.to_owned(),
                },
            );
            project
                .lock
                .insert_if_missing("quests", other.clone(), 9002)
                .expect("lock other id");
            project.set_quest_meta(
                alpha.clone(),
                Some(QuestMeta {
                    title: "Alpha Title".to_owned(),
                    notes: "Original notes".to_owned(),
                }),
            );
            let npc_key = first_key(project, "npcs");
            let npc_name = {
                let name_field = project
                    .schema("npcs")
                    .and_then(|schema| {
                        schema
                            .fields
                            .iter()
                            .find(|field| field.role(&Role::Name))
                            .map(|field| field.name.clone())
                    })
                    .expect("npc name field");
                let record = project
                    .tables
                    .get_mut("npcs")
                    .and_then(|table| table.get_mut(&npc_key))
                    .expect("npc record");
                let name = match record.get(&name_field) {
                    Some(Value::Str(name)) if !name.trim().is_empty() => name.clone(),
                    _ => npc_key.to_string(),
                };
                record.insert("type".into(), Value::Enum("Quest".into()));
                record.insert(
                    "behavior_id".into(),
                    Value::Ref(RefValue::Key(alpha.clone())),
                );
                name
            };
            (alpha, other, npc_key, npc_name)
        })
    else {
        eprintln!(
            "skipping m8_d_quest_lifecycle_metadata_rename_delete_and_screenshots: test data is missing"
        );
        return;
    };

    let alpha_doc = open_quest(&mut h, &alpha);
    {
        let (label, heading, title, notes, translate) = {
            let quest = quest_doc_state(&h, &alpha_doc);
            assert_eq!(quest.current, alpha_source);
            (
                quest.dialect_label,
                quest.title_label,
                quest.title_edit,
                quest.notes_edit,
                quest.translate_button,
            )
        };
        assert_eq!(h.ui()[label].caption(), "Original quest format (.oqf)");
        assert_eq!(h.ui()[heading].caption(), "Alpha Title");
        assert_eq!(h.ui()[title].text(), "Alpha Title");
        assert_eq!(h.ui()[notes].text(), "Original notes");
        assert_eq!(h.ui()[translate].caption(), "Translate to EO+\u{2026}");
    }

    // Header metadata edits coalesce into one project undo step and save canonically.
    let (title_edit, notes_edit) = {
        let quest = quest_doc_state(&h, &alpha_doc);
        (quest.title_edit, quest.notes_edit)
    };
    type_into(&mut h, title_edit, "Alpha Edited");
    type_into(&mut h, notes_edit, "Saved notes");
    {
        let open = h.app().open.as_ref().expect("open project");
        let meta = open.project.quest_meta.get(&alpha).expect("meta");
        assert_eq!(meta.title, "Alpha Edited");
        assert_eq!(meta.notes, "Saved notes");
    }
    // Undo the notes edit and then the title edit from the tree's project stack.
    let tree = h.app().project_tree;
    h.focus_widget(tree);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    {
        let open = h.app().open.as_ref().expect("open project");
        let meta = open.project.quest_meta.get(&alpha).expect("meta");
        assert_eq!(meta.title, "Alpha Edited", "title edit still applied");
        assert_eq!(meta.notes, "Original notes", "notes edit undone");
    }
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    {
        let open = h.app().open.as_ref().expect("open project");
        let meta = open.project.quest_meta.get(&alpha).expect("meta");
        assert_eq!(meta.title, "Alpha Title", "title edit undone as one step");
    }
    h.send(Msg::Menu(MenuMsg::Redo));
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::Redo));
    let _ = h.render();
    assert_eq!(
        h.app().open.as_ref().unwrap().project.quest_meta[&alpha].title,
        "Alpha Edited"
    );
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    let meta_path = temp.path.join("project/quests/m8_d_alpha.toml");
    let meta_text = fs::read_to_string(&meta_path).expect("saved quest metadata");
    assert_eq!(
        meta_text,
        "key = \"m8_d_alpha\"\ndialect = \"original\"\ntitle = \"Alpha Edited\"\nnotes = \"Saved notes\"\n"
    );

    // Duplicate copies source and metadata under a unique key; undo removes it.
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::Duplicate,
        node_key: format!("quest:{}", alpha.as_str()),
    }));
    let _ = h.render();
    let dup = Key::new("m8_d_alpha_copy").expect("duplicate key");
    {
        let open = h.app().open.as_ref().expect("open project");
        assert_eq!(
            open.project.quests[&dup].text, alpha_source,
            "duplicate copies source"
        );
        let meta = open.project.quest_meta.get(&dup).expect("duplicate meta");
        assert_eq!(meta.title, "Alpha Edited copy");
        assert_eq!(meta.notes, "Saved notes");
    }
    h.focus_widget(tree);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    {
        let open = h.app().open.as_ref().expect("open project");
        assert!(!open.project.quests.contains_key(&dup));
        assert!(!open.project.quest_meta.contains_key(&dup));
    }

    // New quest dialog: EO+ dialect and minimal template.
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::New,
        node_key: "table:quests".to_owned(),
    }));
    let _ = h.render();
    assert!(h.app().new_quest_dialog.is_some(), "new quest dialog opens");
    h.send(Msg::Tree(TreeMsg::NewQuestDialect(1)));
    let _ = h.render();
    let ok = button_with_caption(&mut h, "OK").expect("OK button");
    h.click_widget(ok);
    let _ = h.render();
    let (new_key, newsrc) = {
        let open = h.app().open.as_ref().expect("open project");
        let key = open
            .project
            .quests
            .keys()
            .find(|key| key.as_str() == "new_quest")
            .cloned()
            .expect("new quest key");
        let source = open.project.quests[&key].clone();
        (key, source)
    };
    assert_eq!(newsrc.dialect, QuestDialect::EoPlus);
    assert_eq!(
        newsrc.text,
        eostudio_core::edit::quest_template(QuestDialect::EoPlus)
    );
    let parsed = eostudio_quest::parse(&newsrc.text, Dialect::EoPlus);
    assert!(!parsed.has_errors(), "template parses cleanly");
    assert!(
        h.app()
            .documents
            .iter()
            .any(|document| document.key == DocKey::Quest(new_key.clone()))
    );
    h.focus_widget(tree);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert!(
        !h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .quests
            .contains_key(&new_key),
        "undo removes new quest"
    );
    assert!(
        !h.app()
            .documents
            .iter()
            .any(|document| document.key == DocKey::Quest(new_key.clone())),
        "new quest document closes on undo"
    );

    // Rename key rewrites NPC behaviour links, keeps numeric quest references valid
    // through the lock, moves metadata, and updates open documents.
    let renamed = Key::new("m8_d_alpha_renamed").expect("new key");
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::RenameKey,
        node_key: format!("quest:{}", alpha.as_str()),
    }));
    let _ = h.render();
    h.send(Msg::Tree(TreeMsg::RenameKeyText(
        renamed.as_str().to_owned(),
    )));
    let _ = h.render();
    h.send(Msg::Tree(TreeMsg::RenameKeyResult(ModalResult::Ok)));
    let _ = h.render();
    {
        let open = h.app().open.as_ref().expect("open project");
        assert!(!open.project.quests.contains_key(&alpha));
        assert_eq!(open.project.quests[&renamed].text, alpha_source);
        assert_eq!(
            open.project
                .lock
                .table("quests")
                .and_then(|lock| lock.id_of(&renamed)),
            Some(9001),
            "locked id follows the rename"
        );
        assert!(open.project.quest_meta.contains_key(&renamed));
        assert!(!open.project.quest_meta.contains_key(&alpha));
        let npc = open.project.tables["npcs"].get(&npc_key).expect("npc");
        assert_eq!(
            npc.get("behavior_id"),
            Some(&Value::Ref(RefValue::Key(renamed.clone()))),
            "NPC behaviour link rewritten"
        );
        assert_eq!(
            open.project.quests[&other].text, other_source,
            "numeric quest reference text is unchanged"
        );
        let sites = open.refs.refs_to("quests", &renamed);
        assert!(
            sites.iter().any(|site| matches!(
                &site.source,
                Source::Quest { key } if key == &other
            )),
            "other quest's StartQuest/SetQuestState link moved to the new key: {sites:?}"
        );
        assert!(sites.iter().any(|site| matches!(
            &site.source,
            Source::Record { table, key } if table == "npcs" && key == &npc_key
        )));
    }
    assert!(
        h.app()
            .documents
            .iter()
            .any(|document| document.key == DocKey::Quest(renamed.clone())),
        "open quest document follows the rename"
    );
    h.focus_widget(tree);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    {
        let open = h.app().open.as_ref().expect("open project");
        assert!(open.project.quests.contains_key(&alpha));
        assert!(!open.project.quests.contains_key(&renamed));
        assert_eq!(
            open.project
                .lock
                .table("quests")
                .and_then(|lock| lock.id_of(&alpha)),
            Some(9001)
        );
        let npc = open.project.tables["npcs"].get(&npc_key).expect("npc");
        assert_eq!(
            npc.get("behavior_id"),
            Some(&Value::Ref(RefValue::Key(alpha.clone())))
        );
        assert!(
            open.refs
                .refs_to("quests", &alpha)
                .iter()
                .any(|site| matches!(
                    &site.source,
                    Source::Quest { key } if key == &other
                )),
            "undo restores other quest reference edge"
        );
    }

    // Delete dialog (D17) lists the NPC behaviour link and other quest's
    // StartQuest/SetQuestState links; nothing cascades.
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::Delete,
        node_key: format!("quest:{}", alpha.as_str()),
    }));
    let _ = h.render();
    assert!(h.app().delete_dialog.is_some(), "delete dialog opens");
    let links: Vec<Handle<LinkLabel<Msg>>> = h
        .widgets::<LinkLabel<Msg>>()
        .into_iter()
        .filter(|link| h.widget_rect(*link).is_some())
        .collect();
    let captions: Vec<String> = links
        .iter()
        .map(|link| h.ui()[*link].caption().to_owned())
        .collect();
    assert_eq!(
        captions.len(),
        3,
        "NPC + StartQuest + SetQuestState: {captions:?}"
    );
    assert!(
        captions.iter().any(|c| c.contains(&npc_name)),
        "{captions:?}"
    );
    assert!(
        captions
            .iter()
            .any(|c| c.contains("StartQuest") && c.contains("Quest Other Quest")),
        "{captions:?}"
    );
    assert!(
        captions
            .iter()
            .any(|c| c.contains("SetQuestState") && c.contains("Quest Other Quest")),
        "{captions:?}"
    );
    save_app_screenshot(&mut h, "m8-d-quest-delete-dialog.png");
    let delete_button = button_with_caption(&mut h, "Delete").expect("Delete button");
    h.click_widget(delete_button);
    let _ = h.render();
    {
        let open = h.app().open.as_ref().expect("open project");
        assert!(!open.project.quests.contains_key(&alpha));
        assert!(!open.project.quest_meta.contains_key(&alpha));
        assert_eq!(
            open.project
                .lock
                .table("quests")
                .and_then(|lock| lock.id_of(&alpha)),
            None
        );
        assert_eq!(
            open.refs.refs_to("quests", &alpha).len(),
            3,
            "references stay dangling"
        );
    }
    assert!(
        !h.app()
            .documents
            .iter()
            .any(|document| document.key == DocKey::Quest(alpha.clone())),
        "deleted quest document closes"
    );
    h.focus_widget(tree);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    {
        let open = h.app().open.as_ref().expect("open project");
        assert_eq!(open.project.quests[&alpha].text, alpha_source);
        assert_eq!(open.project.quest_meta[&alpha].title, "Alpha Edited");
        assert_eq!(
            open.project
                .lock
                .table("quests")
                .and_then(|lock| lock.id_of(&alpha)),
            Some(9001)
        );
        assert_eq!(open.refs.refs_to("quests", &alpha).len(), 3);
    }
}

#[test]
fn m8_d_quest_translation_loss_report_apply_undo_and_screenshot() {
    let source = "// M8 D translation quest\nMain\n{\n\tquestname \"Translate Me\"\n\tversion 2\n}\n\nstate Begin\n{\n\tdesc \"Start\"\n\taction PlayMusic(1)\n\trule InputNpc(1) goto Next\n}\n\nstate Next\n{\n\tdesc \"Done\"\n\taction End()\n}\n";
    let Some((mut h, temp, _hooks, _project, key)) = load_fixture("m8-d-translate", |project| {
        insert_quest(project, "m8_d_translate", source)
    }) else {
        eprintln!(
            "skipping m8_d_quest_translation_loss_report_apply_undo_and_screenshot: test data is missing"
        );
        return;
    };
    let doc = open_quest(&mut h, &key);
    let translate_button = quest_doc_state(&h, &doc).translate_button;
    h.click_widget(translate_button);
    let _ = h.render();
    let (loss_count, loss_lines, expected_text) = {
        let dialog = h
            .app()
            .quest_translate_dialog
            .as_ref()
            .expect("loss report dialog opens");
        assert!(
            !dialog.result.losses.is_empty(),
            "translation reports losses"
        );
        let expected = eostudio_quest::translate(
            source,
            Dialect::Original,
            Dialect::EoPlus,
            &h.app().open.as_ref().unwrap().project.quest_catalog,
        )
        .text;
        (
            dialog.result.losses.len(),
            dialog.loss_lines.clone(),
            expected,
        )
    };
    assert!(
        loss_lines.iter().any(|line| line.is_some()),
        "losses carry source line links"
    );
    let links: Vec<Handle<LinkLabel<Msg>>> = h
        .widgets::<LinkLabel<Msg>>()
        .into_iter()
        .filter(|link| h.widget_rect(*link).is_some())
        .collect();
    let captions: Vec<String> = links
        .iter()
        .map(|link| h.ui()[*link].caption().to_owned())
        .collect();
    assert_eq!(
        captions.iter().filter(|c| c.starts_with("Line ")).count(),
        loss_count,
        "one line link per loss: {captions:?}"
    );
    assert!(
        captions
            .iter()
            .any(|caption| caption.contains("unsupported action")),
        "{captions:?}"
    );
    save_app_screenshot(&mut h, "m8-d-translation-loss-report.png");

    // A loss line link jumps the source editor to that line while the report stays open.
    let first_line = loss_lines
        .iter()
        .flatten()
        .next()
        .copied()
        .expect("first loss line");
    let first_link = links
        .iter()
        .find(|link| {
            let caption = h.ui()[**link].caption().to_owned();
            caption.starts_with(&format!("Line {first_line} "))
        })
        .copied()
        .expect("first loss link");
    h.click_widget(first_link);
    let _ = h.render();
    assert!(
        h.app().quest_translate_dialog.is_some(),
        "line link keeps the report open"
    );
    {
        let memo = quest_doc_state(&h, &doc).memo;
        let text = h.ui()[memo].text().to_owned();
        let target = source
            .match_indices('\n')
            .nth(first_line as usize - 2)
            .map(|(index, _)| index + 1)
            .unwrap_or(0);
        let target = if first_line <= 1 { 0 } else { target };
        assert_eq!(
            h.ui()[memo].caret_byte(),
            target.min(text.len()),
            "caret moved to loss line {first_line}"
        );
    }

    // Applying the translation is one undoable edit and changes dialect/extension.
    let apply = button_with_caption(&mut h, "Apply Translation").expect("Apply Translation");
    h.click_widget(apply);
    let _ = h.render();
    assert!(h.app().quest_translate_dialog.is_none());
    {
        let quest = quest_doc_state(&h, &doc);
        assert_eq!(quest.dialect, Dialect::EoPlus);
        assert_eq!(quest.current, expected_text);
        let dialog_button = quest.translate_button;
        assert_eq!(
            h.ui()[dialog_button].caption(),
            "Translate to Original\u{2026}"
        );
    }
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(open.project.quests[&key].dialect, QuestDialect::EoPlus);
        assert_eq!(open.project.quests[&key].text, expected_text);
    }
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    {
        let quest = quest_doc_state(&h, &doc);
        assert_eq!(quest.dialect, Dialect::Original);
        assert_eq!(quest.current, source);
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(open.project.quests[&key].dialect, QuestDialect::Original);
        assert_eq!(open.project.quests[&key].text, source);
    }
    h.send(Msg::Menu(MenuMsg::Redo));
    let _ = h.render();
    assert_eq!(quest_doc_state(&h, &doc).dialect, Dialect::EoPlus);
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    assert!(
        !temp.path.join("project/quests/m8_d_translate.oqf").exists(),
        "old dialect source is removed on save"
    );
    assert_eq!(
        fs::read_to_string(temp.path.join("project/quests/m8_d_translate.eqf"))
            .expect("translated source saved"),
        expected_text
    );
}

#[test]
fn m8_d_state_graph_layout_pan_zoom_click_and_real_quest_screenshot() {
    let unreachable_source = "Main\n{\n\tquestname \"Unreachable\"\n\tversion 2\n}\n\nstate Begin\n{\n\tdesc \"Start\"\n\trule InputNpc(1) goto Next\n}\n\nstate Next\n{\n\tdesc \"Done\"\n\taction End()\n}\n\nstate Orphan\n{\n\tdesc \"Nobody goes here\"\n\taction End()\n}\n";
    let Some((mut h, _temp, _hooks, project, orphan_key)) = load_fixture("m8-d-graph", |project| {
        insert_quest(project, "m8_d_unreachable", unreachable_source)
    }) else {
        eprintln!(
            "skipping m8_d_state_graph_layout_pan_zoom_click_and_real_quest_screenshot: test data is missing"
        );
        return;
    };

    // Unreachable state marking and transitions from rules.
    let orphan_doc = open_quest(&mut h, &orphan_key);
    h.send(Msg::Quest(QuestMsg::TabSelected {
        doc: orphan_doc.clone(),
        index: 1,
    }));
    wait_graph_ready(&mut h, &orphan_doc);
    {
        let quest = quest_doc_state(&h, &orphan_doc);
        assert_eq!(quest.graph.nodes.len(), 3);
        let orphan = quest
            .graph
            .nodes
            .iter()
            .find(|node| node.state == "Orphan")
            .expect("orphan node");
        assert!(orphan.unreachable, "unreachable state is marked");
        let begin = quest
            .graph
            .nodes
            .iter()
            .find(|node| node.state == "Begin")
            .expect("begin node");
        assert!(!begin.unreachable);
        assert!(
            quest
                .graph
                .edges
                .iter()
                .any(|edge| edge.label == "Choose answer 1" && edge.raw.contains("InputNpc(1)")),
            "the rule label is plain text and keeps the raw rule: {:?}",
            quest.graph.edges
        );
    }

    // A real quest: layered graph, pan/zoom and click-to-source.
    let real_key = project
        .quests
        .iter()
        .find(|(_, source)| {
            source.dialect == QuestDialect::Original && source.text.contains("LostItems")
        })
        .map(|(key, _)| key.clone())
        .or_else(|| {
            project
                .quests
                .iter()
                .find(|(_, source)| {
                    let parsed = eostudio_quest::parse(&source.text, Dialect::Original);
                    parsed.ast.states.len() >= 4 && parsed.ast.states.len() <= 10
                })
                .map(|(key, _)| key.clone())
        })
        .expect("a real multi-state quest");
    let doc = open_quest(&mut h, &real_key);
    h.send(Msg::Quest(QuestMsg::TabSelected {
        doc: doc.clone(),
        index: 1,
    }));
    wait_graph_ready(&mut h, &doc);
    let (node_count, edge_count) = {
        let quest = quest_doc_state(&h, &doc);
        assert_eq!(quest.active_tab, 1);
        assert!(quest.graph.nodes.len() >= 4);
        assert!(!quest.graph.edges.is_empty());
        (quest.graph.nodes.len(), quest.graph.edges.len())
    };
    assert!(node_count > 0 && edge_count > 0);
    save_app_screenshot(&mut h, "m8-d-quest-graph.png");

    // Wheel zoom around the pointer.
    let before_zoom = quest_doc_state(&h, &doc).graph_zoom;
    h.send(Msg::Quest(QuestMsg::GraphMouse {
        doc: doc.clone(),
        event: MouseEvent {
            kind: MouseKind::Wheel(2),
            position: Point::new(220, 160),
            buttons: MouseButtons::default(),
            modifiers: Modifiers::NONE,
            clicks: 0,
        },
    }));
    let _ = h.render();
    assert!(
        quest_doc_state(&h, &doc).graph_zoom > before_zoom,
        "wheel zooms the graph"
    );

    // Left-drag pans without activating a node.
    let before_pan = quest_doc_state(&h, &doc).graph_pan;
    let down = Point::new(120, 120);
    let moved = Point::new(165, 145);
    h.send(Msg::Quest(QuestMsg::GraphMouse {
        doc: doc.clone(),
        event: MouseEvent {
            kind: MouseKind::Down(MouseButton::Left),
            position: down,
            buttons: MouseButtons {
                left: true,
                ..MouseButtons::default()
            },
            modifiers: Modifiers::NONE,
            clicks: 1,
        },
    }));
    h.send(Msg::Quest(QuestMsg::GraphMouse {
        doc: doc.clone(),
        event: MouseEvent {
            kind: MouseKind::Move,
            position: moved,
            buttons: MouseButtons {
                left: true,
                ..MouseButtons::default()
            },
            modifiers: Modifiers::NONE,
            clicks: 0,
        },
    }));
    h.send(Msg::Quest(QuestMsg::GraphMouse {
        doc: doc.clone(),
        event: MouseEvent {
            kind: MouseKind::Up(MouseButton::Left),
            position: moved,
            buttons: MouseButtons::default(),
            modifiers: Modifiers::NONE,
            clicks: 1,
        },
    }));
    let _ = h.render();
    let after_pan = quest_doc_state(&h, &doc).graph_pan;
    assert!(
        (after_pan.0 - before_pan.0 - 45.0).abs() < 0.5,
        "{before_pan:?} -> {after_pan:?}"
    );
    assert!(
        (after_pan.1 - before_pan.1 - 25.0).abs() < 0.5,
        "{before_pan:?} -> {after_pan:?}"
    );
    assert_eq!(quest_doc_state(&h, &doc).active_tab, 1);

    // Clicking a state box opens its definition in the source tab.
    let (click_point, state_name, name_start, name_end) = {
        let quest = quest_doc_state(&h, &doc);
        let node = &quest.graph.nodes[0];
        let local = Point::new(
            (quest.graph_pan.0 + (node.x + node.width / 2.0) * quest.graph_zoom).round() as i32,
            (quest.graph_pan.1 + (node.y + node.height / 2.0) * quest.graph_zoom).round() as i32,
        );
        (
            local,
            node.state.clone(),
            node.name_span.start,
            node.name_span.end,
        )
    };
    for kind in [
        MouseKind::Down(MouseButton::Left),
        MouseKind::Up(MouseButton::Left),
    ] {
        h.send(Msg::Quest(QuestMsg::GraphMouse {
            doc: doc.clone(),
            event: MouseEvent {
                kind,
                position: click_point,
                buttons: MouseButtons::default(),
                modifiers: Modifiers::NONE,
                clicks: 1,
            },
        }));
    }
    let _ = h.render();
    let (memo, pages, source_text) = {
        let quest = quest_doc_state(&h, &doc);
        assert_eq!(quest.active_tab, 0);
        (
            quest.memo,
            quest.pages,
            h.app().open.as_ref().unwrap().project.quests[&real_key]
                .text
                .clone(),
        )
    };
    assert_eq!(h.ui()[pages].active_page(), 0);
    let start_char = source_text[..name_start.min(source_text.len())]
        .chars()
        .count();
    let end_char = source_text[..name_end.min(source_text.len())]
        .chars()
        .count();
    assert_eq!(
        h.ui()[memo].selection(),
        (start_char, end_char),
        "clicking state {state_name} selects it in the source"
    );
}

#[test]
fn polish1_quest_tree_shows_metadata_title_and_notes_tooltip() {
    let Some((mut h, _temp, _hooks, _project, (titled, plain))) = load_fixture(
        "polish1-quest-tree",
        |project| {
            let source = "Main\n{\n\tquestname \"Source Title\"\n\tversion 2\n}\n\nstate Begin\n{\n\taction End()\n}\n";
            let titled = insert_quest(project, "polish1_titled", source);
            let plain = insert_quest(project, "polish1_plain", source);
            project.set_quest_meta(
                titled.clone(),
                Some(QuestMeta {
                    title: "Harbor Mystery".to_owned(),
                    notes: "Talk to the captain first.".to_owned(),
                }),
            );
            (titled, plain)
        },
    ) else {
        eprintln!(
            "skipping polish1_quest_tree_shows_metadata_title_and_notes_tooltip: test data is missing"
        );
        return;
    };

    let tree = h.app().project_tree;
    let root = h.ui()[tree].find("table:quests").expect("Quests root");
    h.send(Msg::Tree(TreeMsg::Expand(root)));
    let _ = h.render();
    let titled_node = h.ui()[tree]
        .find(&format!("quest:{}", titled.as_str()))
        .expect("titled quest node");
    assert_eq!(h.ui()[tree].caption(titled_node), Some("Harbor Mystery"));
    let plain_node = h.ui()[tree]
        .find(&format!("quest:{}", plain.as_str()))
        .expect("plain quest node");
    assert_eq!(h.ui()[tree].caption(plain_node), Some("Source Title"));

    let tip = h
        .app()
        .tree
        .tooltip_for_node(titled_node)
        .expect("quest metadata notes tooltip");
    assert_eq!(tip.lines()[0], "Harbor Mystery");
    assert!(
        tip.lines()
            .iter()
            .any(|line| line == "Talk to the captain first.")
    );
    assert!(
        tip.lines()
            .iter()
            .any(|line| line.starts_with("ID: ") || line.starts_with("Key: ")),
        "quest tooltip carries its hidden identity: {:?}",
        tip.lines()
    );
    let plain_tip = h
        .app()
        .tree
        .tooltip_for_node(plain_node)
        .expect("a quest without notes still has identity tooltip");
    assert_eq!(plain_tip.lines()[0], "Source Title");
}

#[test]
fn m11_final_quest_documents_show_display_name_in_tab_header_status_and_tooltip() {
    let source = "Main\n{\n\tquestname \"Final Tour\"\n\tversion 2\n}\n\nstate Begin\n{\n\taction End()\n}\n";
    let Some((mut h, _temp, _hooks, _project, (named, titled))) =
        load_fixture("m11-final-quest-names", |project| {
            let named = insert_quest(project, "m11_display", source);
            let titled = insert_quest(project, "m11_meta", source);
            project.set_quest_meta(
                titled.clone(),
                Some(QuestMeta {
                    title: "Meta Title".to_owned(),
                    notes: String::new(),
                }),
            );
            (named, titled)
        })
    else {
        eprintln!("skipping m11_final_quest_documents_show_display_name: test data missing");
        return;
    };

    let doc = open_quest(&mut h, &named);
    let panel = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .map(|document| document.panel)
        .expect("quest document panel");
    assert_eq!(
        h.ui()[panel].title(),
        "Final Tour",
        "tab shows the quest name"
    );
    assert_eq!(
        document_title(
            h.app().open.as_ref().map(|open| open.project.as_ref()),
            &doc
        ),
        "Final Tour"
    );
    let dialect_label = quest_doc_state(&h, &doc).dialect_label;
    assert_eq!(
        h.ui()[dialect_label].caption(),
        "Original quest format (.oqf)"
    );
    let title_label = quest_doc_state(&h, &doc).title_label;
    assert_eq!(h.ui()[title_label].caption(), "Final Tour");
    let status = h.app().status;
    assert_eq!(
        h.ui()[status].text(0).map(str::to_owned),
        Some("Opened Final Tour".to_owned())
    );

    // The quest key is in the document tab's tooltip.
    let dock = h.app().dock;
    let dock_rect = h.widget_rect(dock).expect("dock host visible");
    let tab = h.ui()[dock]
        .tab_rect(&doc.panel_id())
        .expect("quest tab rectangle");
    h.pointer_move(Point::new(
        dock_rect.x + tab.x + tab.width / 2,
        dock_rect.y + tab.y + tab.height / 2,
    ));
    let _ = h.render();
    h.run_timers_after(Duration::from_millis(800));
    let _ = h.render();
    assert!(h.ui().has_tooltip(), "the document tab shows its tooltip");
    let tip = h.ui().tooltip_text().unwrap_or("").to_owned();
    assert!(
        tip.contains("m11_display"),
        "the quest tab tooltip includes the key: {tip:?}"
    );
    h.pointer_leave();
    let _ = h.render();

    // Metadata title wins over the source questname in the tab and header.
    let doc_meta = open_quest(&mut h, &titled);
    let panel = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc_meta)
        .map(|document| document.panel)
        .expect("titled quest panel");
    assert_eq!(h.ui()[panel].title(), "Meta Title");
    let dialect_label = quest_doc_state(&h, &doc_meta).dialect_label;
    assert_eq!(
        h.ui()[dialect_label].caption(),
        "Original quest format (.oqf)"
    );
    let title_label = quest_doc_state(&h, &doc_meta).title_label;
    assert_eq!(h.ui()[title_label].caption(), "Meta Title");
    let status = h.app().status;
    assert_eq!(
        h.ui()[status].text(0).map(str::to_owned),
        Some("Opened Meta Title".to_owned())
    );
}

#[test]
fn m11_final_quest_graph_full_edges_and_hover_tooltip() {
    let source = "Main\n{\n\tquestname \"Graph Edges\"\n\tversion 2\n}\n\nstate Begin\n{\n\tdesc \"Start\"\n\trule KilledNpcs(@npc:aeven_guard, 20) goto Next\n}\n\nstate Next\n{\n\tdesc \"Done\"\n\taction End()\n}\n";
    let Some((mut h, _temp, _hooks, _project, key)) =
        load_fixture("m11-final-graph-tips", |project| {
            insert_quest(project, "m11_graph_tips", source)
        })
    else {
        eprintln!("skipping m11_final_quest_graph_full_edges_and_hover_tooltip: test data missing");
        return;
    };
    let doc = open_quest(&mut h, &key);
    h.send(Msg::Quest(QuestMsg::TabSelected {
        doc: doc.clone(),
        index: 1,
    }));
    wait_graph_ready(&mut h, &doc);
    let (canvas, pan, zoom, label, raw) = {
        let quest = quest_doc_state(&h, &doc);
        let edge = quest.graph.edges.first().expect("transition edge");
        (
            quest.graph_canvas,
            quest.graph_pan,
            quest.graph_zoom,
            edge.label.clone(),
            edge.raw.clone(),
        )
    };
    assert!(
        label.starts_with("Kill 20 \u{00d7} "),
        "the edge label is a plain-language phrase: {label:?}"
    );
    assert!(
        !label.contains("KilledNpcs"),
        "the edge label is not raw rule text: {label:?}"
    );
    assert_eq!(
        raw, "KilledNpcs(@npc:aeven_guard, 20)",
        "the edge model keeps the full raw rule for its tooltip"
    );
    let rect = h.widget_rect(canvas).expect("graph canvas visible");
    let mut hit = None;
    'search: for y in (8..rect.height - 8).step_by(4) {
        for x in (8..rect.width - 8).step_by(4) {
            let local = Point::new(x, y);
            if quest_doc_state(&h, &doc)
                .graph
                .edge_at(pan, zoom, local)
                .is_some()
            {
                hit = Some(local);
                break 'search;
            }
        }
    }
    let local = hit.expect("a hit point on a graph edge");
    let point = Point::new(rect.x + local.x, rect.y + local.y);
    h.pointer_move(point);
    let _ = h.render();
    h.pointer_move(point);
    let _ = h.render();
    h.run_timers_after(Duration::from_millis(800));
    let _ = h.render();
    assert!(
        h.ui().has_tooltip(),
        "hovering an edge shows its rule tooltip"
    );
    assert_eq!(
        h.ui().tooltip_text(),
        Some(raw.as_str()),
        "the edge tooltip shows the raw rule, not the display label"
    );
    assert_eq!(
        quest_doc_state(&h, &doc).hover_edge,
        Some(0),
        "hovering an edge marks it as highlighted"
    );
    h.pointer_leave();
    let _ = h.render();
}

#[test]
fn m11_final_quest_chips_only_render_resolved_references() {
    let Some((mut h, _temp, _hooks, _project, (key, source))) = load_fixture(
        "m11-final-chips",
        |project| {
            let item = first_key(project, "items");
            let source = format!(
                "Main\n{{\n\tquestname \"Chip Test\"\n\tversion 2\n}}\n\nstate Begin\n{{\n\taction GiveItem(@item:{}, 1)\n\taction GiveItem(@item:not_a_real_item_key, 1)\n\taction End()\n}}\n",
                item.as_str()
            );
            let key = insert_quest(project, "m11_chips", &source);
            (key, source)
        },
    ) else {
        eprintln!(
            "skipping m11_final_quest_chips_only_render_resolved_references: test data missing"
        );
        return;
    };
    let doc = open_quest(&mut h, &key);
    let memo = quest_memo(&h, &doc);
    assert_eq!(
        h.ui()[memo].chips().len(),
        1,
        "only the complete resolved reference becomes a chip"
    );
    let typed = source.replace("@item:not_a_real_item_key", "@item:a");
    h.ui()[memo].set_text(typed.clone());
    h.send(Msg::Quest(QuestMsg::TextChanged {
        doc: doc.clone(),
        text: typed,
    }));
    let _ = h.render();
    assert_eq!(
        h.ui()[memo].chips().len(),
        1,
        "a partial or unresolved reference is not rendered as a chip"
    );
}

#[test]
fn ux_maps_quest_title_falls_back_to_source_and_graph_is_layered_left_to_right() {
    let source = "Main\n{\n\tquestname \"Final Tour\"\n\tversion 2\n}\n\nstate Begin\n{\n\tdesc \"Start\"\n\trule InputNpc(1) goto Left\n\trule InputNpc(2) goto Right\n}\n\nstate Left\n{\n\tdesc \"Left path\"\n\trule KilledNpcs(20) goto Join\n}\n\nstate Right\n{\n\tdesc \"Right path\"\n\trule ActionDone(UseItem, 3) goto Join\n}\n\nstate Join\n{\n\tdesc \"Done\"\n\taction End()\n}\n";
    let Some((mut h, _temp, _hooks, _project, key)) = load_fixture("ux-maps-quest", |project| {
        insert_quest(project, "ux_final_tour", source)
    }) else {
        eprintln!("skipping ux_maps_quest_title test: test data is missing");
        return;
    };
    let doc = open_quest(&mut h, &key);
    let (title_edit, notes_edit, title_label, dialect_label) = {
        let quest = quest_doc_state(&h, &doc);
        (
            quest.title_edit,
            quest.notes_edit,
            quest.title_label,
            quest.dialect_label,
        )
    };
    assert_eq!(
        h.ui()[title_edit].text(),
        "Final Tour",
        "the Title box shows the source questname when no override is set"
    );
    assert_eq!(h.ui()[title_label].caption(), "Final Tour");
    assert_eq!(
        h.ui()[dialect_label].caption(),
        "Original quest format (.oqf)"
    );
    assert_eq!(h.ui()[notes_edit].text(), "");
    assert!(
        h.ui()[title_edit]
            .hint_text()
            .contains("questname in the source"),
        "the Title tooltip explains that it overrides the source name"
    );
    assert!(
        h.ui()[notes_edit].hint_text().contains("never exported"),
        "the Notes tooltip explains that notes stay project metadata"
    );

    // Editing the title overrides it; clearing the box falls back to the source.
    h.ui()[title_edit].set_text("Harbor Tour");
    h.send(Msg::Quest(QuestMsg::MetaTitle {
        doc: doc.clone(),
        text: "Harbor Tour".to_owned(),
    }));
    let _ = h.render();
    assert_eq!(h.ui()[title_label].caption(), "Harbor Tour");
    assert_eq!(
        h.app()
            .open
            .as_ref()
            .expect("open")
            .project
            .quest_meta
            .get(&key)
            .map(|meta| meta.title.as_str()),
        Some("Harbor Tour")
    );
    h.ui()[title_edit].set_text("");
    h.send(Msg::Quest(QuestMsg::MetaTitle {
        doc: doc.clone(),
        text: String::new(),
    }));
    let _ = h.render();
    assert_eq!(
        h.ui()[title_edit].text(),
        "Final Tour",
        "an empty override falls back to the source questname"
    );
    assert!(
        !h.app()
            .open
            .as_ref()
            .expect("open")
            .project
            .quest_meta
            .contains_key(&key),
        "clearing the override removes the metadata record"
    );

    // State graph: layered left-to-right from Begin through Left/Right to Join.
    h.send(Msg::Quest(QuestMsg::TabSelected {
        doc: doc.clone(),
        index: 1,
    }));
    for _ in 0..40 {
        let _ = h.render();
        if quest_doc_state(&h, &doc).graph_fitted {
            break;
        }
        let _ = h.wait_for_message(Duration::from_millis(10));
    }
    let graph = &quest_doc_state(&h, &doc).graph;
    let node = |name: &str| {
        graph
            .nodes
            .iter()
            .find(|node| node.state == name)
            .unwrap_or_else(|| panic!("node {name}"))
    };
    let begin = node("Begin");
    let left = node("Left");
    let right = node("Right");
    let join = node("Join");
    assert_eq!(left.x, right.x, "same BFS layer shares one column");
    assert!(
        (left.y - right.y).abs() >= left.height,
        "nodes in one column stack vertically without overlapping"
    );
    assert!(
        left.x >= begin.x + begin.width + 100.0,
        "columns leave room for wrapped edge labels: begin {:?}, left {:?}",
        (begin.x, begin.width),
        left.x
    );
    assert!(
        join.x >= left.x + left.width + 100.0,
        "Join sits in the next column with label room"
    );
    let nodes = &graph.nodes;
    for (i, a) in nodes.iter().enumerate() {
        for b in &nodes[i + 1..] {
            let overlap = a.x < b.x + b.width
                && b.x < a.x + a.width
                && a.y < b.y + b.height
                && b.y < a.y + a.height;
            assert!(
                !overlap,
                "state boxes do not overlap: {} / {}",
                a.state, b.state
            );
        }
    }
    assert!(
        graph.edges.iter().all(|edge| !edge.label.is_empty()),
        "edges keep their rule labels"
    );
}

#[test]
fn m12_quest_npc_record_ids_and_behaviour_ids_use_their_own_namespaces() {
    let Some((mut h, _temp, _hooks, project, key)) = load_fixture("m12-quest-npc-ids", |project| {
        project
            .quests
            .iter()
            .find(|(_, source)| source.text.contains("Ayla's Quest (rep)"))
            .map(|(key, _)| key.clone())
            .expect("Ayla's Quest (rep) is in the test data")
    }) else {
        eprintln!(
            "skipping m12_quest_npc_record_ids_and_behaviour_ids_use_their_own_namespaces: test data is missing"
        );
        return;
    };
    // Real import converts KilledNpcs(2, 20) to the NPC record #2 key and
    // AddNpcText(2, ..)/AddNpcChat(2, ..) to the quest NPC behaviour keys.
    let npc_lock = project.lock.table("npcs").expect("npcs lock");
    let npc_key = npc_lock.key_of(2).expect("NPC record id 2").clone();
    let npc_schema = project.schema("npcs").expect("npcs schema");
    let name_field = npc_schema
        .fields
        .iter()
        .find(|field| field.role(&eostudio_core::schema::Role::Name))
        .expect("npc name field")
        .name
        .clone();
    let npc_name = match project.tables["npcs"][&npc_key].get(&name_field) {
        Some(eostudio_core::record::Value::Str(name)) => name.clone(),
        other => panic!("NPC record #2 has a name, got {other:?}"),
    };
    let source = &project.quests[&key].text;
    assert!(
        source.contains(&format!("KilledNpcs( @npc:{}, 20)", npc_key.as_str())),
        "KilledNpcs stores the NPC record reference: {source}"
    );
    assert!(
        source.contains("AddNpcText( @npc:"),
        "AddNpcText stores the single @npc reference: {source}"
    );
    for source in project.quests.values() {
        assert!(
            !source.text.contains("@npc_behavior"),
            "no quest source uses a second @npc_behavior sigil: {}",
            source.text
        );
    }

    let doc = open_quest(&mut h, &key);
    h.send(Msg::Quest(QuestMsg::TabSelected {
        doc: doc.clone(),
        index: 1,
    }));
    wait_graph_ready(&mut h, &doc);
    let graph = &quest_doc_state(&h, &doc).graph;
    let begin = graph
        .nodes
        .iter()
        .position(|node| node.state == "Begin")
        .expect("Begin state");
    let talk1 = graph
        .nodes
        .iter()
        .position(|node| node.state == "Talk1")
        .expect("Talk1 state");
    let edge = graph
        .edges
        .iter()
        .find(|edge| edge.from == begin && edge.to == talk1)
        .expect("Begin -> Talk1 transition");
    assert_eq!(
        edge.label,
        format!("Kill 20 \u{00d7} {npc_name}"),
        "the graph labels KilledNpcs with the NPC record's name"
    );
    assert!(
        edge.raw.contains(&format!("@npc:{}", npc_key.as_str())),
        "the tooltip keeps the raw NPC record reference: {}",
        edge.raw
    );
}
