use super::harness::*;

use std::sync::Arc;

use bevel::{Edit, LinkLabel, ModalResult, MouseButtons, MouseEvent, MouseKind, TooltipOptions};
use eostudio_core::index::Source;
use eostudio_core::project::{QuestDialect, QuestMeta, QuestSource};
use eostudio_quest::{DiagnosticCode, Dialect};

use crate::msg::QuestMsg;

type Fixture<T> = (Harness<App>, TempDir, TestHooks, Arc<Project>, T);

fn load_fixture<T>(label: &str, prepare: impl FnOnce(&mut Project) -> T) -> Option<Fixture<T>> {
    load_fixture_sized(label, 1100, 720, prepare)
}

fn load_fixture_sized<T>(
    label: &str,
    width: u32,
    height: u32,
    prepare: impl FnOnce(&mut Project) -> T,
) -> Option<Fixture<T>> {
    let server = eostudio_testdata::server()?;
    let client_dir = eostudio_testdata::client()?;
    let temp = TempDir::new(label);
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config dir");
    let prepared = super::fixture::prepare_client_project(
        &server,
        &client_dir,
        &project_dir,
        "M8 C Test Project",
        prepare,
    );
    let hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(width, height).expect("a GPU adapter");
    let deadline = Instant::now() + Duration::from_secs(60);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "project load timed out");
        let _ = h.wait_for_message(Duration::from_millis(100));
    }
    let form = h.app().form;
    h.ui().set_form_size(form, width as i32, height as i32);
    let _ = h.render();
    let has_link_prompt = h.widgets::<Button<Msg>>().into_iter().any(|button| {
        h.ui().form_of(button).is_some_and(|form| {
            form != h.app().form && h.ui().form_caption(form) == Some("Link Records")
        })
    });
    if has_link_prompt {
        h.press_key(InputKey::Escape, Modifiers::NONE);
        let _ = h.render();
    }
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
        !selected.is_empty() && !selected.starts_with("Pick on"),
        "item picker offers a record by name, got {selected:?}"
    );
    save_app_screenshot(&mut h, "m8-c-completion.png");
    h.press_key(InputKey::Escape, Modifiers::NONE);
    assert!(!h.ui()[memo].completion_open());
}

#[test]
fn r2_quest_completion_and_signature_work_after_save_and_editing_another_tab() {
    let Some((mut h, _temp, _hooks, _project, (source, item_key, quest_key))) =
        load_fixture("r2-quest-env", |project| {
            let (source, item, _npc, _map) = sample_quest_source(project);
            let quest_key = insert_quest(project, "r2_quest_env", &source);
            (source, item, quest_key)
        })
    else {
        eprintln!(
            "skipping r2_quest_completion_and_signature_work_after_save_and_editing_another_tab: test data is missing"
        );
        return;
    };
    let doc = open_quest(&mut h, &quest_key);
    let memo = quest_memo(&h, &doc);
    let token = format!("@item:{}", item_key.as_str());
    let token_byte = source.find(&token).expect("item reference in sample");
    let token_start = source[..token_byte].chars().count();
    let token_end = source[..token_byte + token.len()].chars().count();
    let caret_byte = token_byte + "@item:".len() + 1;
    let caret_char = source[..caret_byte].chars().count();
    let ask_completion = |h: &mut Harness<App>| {
        h.focus_widget(memo);
        h.ui()[memo].set_caret(caret_char);
        h.press_key(InputKey::Char(' '), Modifiers::CTRL);
        let _ = h.render();
        (
            h.ui()[memo].completion_open(),
            h.ui()[memo].completion_selected().map(str::to_owned),
            h.ui()[memo].completion_visible_rows(),
        )
    };

    let baseline = ask_completion(&mut h);
    assert!(baseline.0, "completion opens before saving");
    assert!(baseline.2 > 0, "completion offers item references");
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();

    // (a) Save, then ask for completion without typing.
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    let after_save = ask_completion(&mut h);
    assert!(
        after_save.0,
        "completion still opens after Save without typing"
    );
    assert_eq!(after_save.1, baseline.1);
    assert_eq!(after_save.2, baseline.2);
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();

    // (c) Type a character that auto-opens completion right after the save.
    h.focus_widget(memo);
    h.ui()[memo].select(token_start, token_end);
    h.type_text("@");
    let _ = h.render();
    assert!(
        h.ui()[memo].completion_open(),
        "typing @ auto-opens completion after Save"
    );
    assert!(
        h.ui()[memo].completion_visible_rows() > 0,
        "auto-opened completion has item references"
    );
    assert!(
        h.ui()[memo]
            .completion_selected()
            .is_some_and(|selected| !selected.is_empty() && !selected.starts_with("Pick on")),
        "auto-opened completion offers item records"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();

    // Undo the typed character so the source stays unchanged for the rest.
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(quest_current(&h, &doc), source);

    // (b) Edit an item in another tab, then ask for completion and signature help.
    let item_doc = DocKey::Record {
        table: "items".to_owned(),
        key: item_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(item_doc.clone())));
    let _ = h.render();
    h.send(Msg::Editor(EditorMsg::Str {
        doc: item_doc,
        path: FieldPath::new("name"),
        value: "Renamed For Quest".to_owned(),
        coalesce: false,
    }));
    let _ = h.render();
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    let after_edit = ask_completion(&mut h);
    assert!(
        after_edit.0,
        "completion still opens after editing a record in another tab"
    );
    assert_eq!(after_edit.1, baseline.1);
    assert_eq!(after_edit.2, baseline.2);
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();

    let call_byte = source.find("ShowHint(").expect("ShowHint call") + "ShowHint".len();
    let call_char = source[..call_byte].chars().count();
    h.focus_widget(memo);
    h.ui()[memo].select(call_char, call_char + 1);
    h.type_text("(");
    let _ = h.render();
    assert!(
        h.ui()[memo].hint_open(),
        "signature help opens after editing a record in another tab"
    );
    assert!(
        h.ui()[memo]
            .hint_doc()
            .is_some_and(|doc| doc.contains("original")),
        "signature help carries the catalog documentation"
    );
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
        Some("Pick on Map\u{2026}"),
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
        "view center tile allowed"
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
        h.app().problem_state.all().iter().any(|problem| {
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
        let (label, heading, title, translate) = {
            let quest = quest_doc_state(&h, &alpha_doc);
            assert_eq!(quest.current, alpha_source);
            (
                quest.dialect_label,
                quest.title_label,
                quest.title_edit,
                quest.translate_button,
            )
        };
        assert_eq!(h.ui()[label].caption(), "Original quest format (.oqf)");
        assert_eq!(h.ui()[heading].caption(), "Title:");
        assert_eq!(h.ui()[title].text(), "Alpha Title");
        assert_eq!(h.ui()[translate].caption(), "Translate to EO+\u{2026}");
    }

    // Header metadata edits coalesce into one project undo step and save canonically.
    let title_edit = {
        let quest = quest_doc_state(&h, &alpha_doc);
        quest.title_edit
    };
    type_into(&mut h, title_edit, "Alpha Edited");
    {
        let open = h.app().open.as_ref().expect("open project");
        let meta = open.project.quest_meta.get(&alpha).expect("meta");
        assert_eq!(meta.title, "Alpha Edited");
    }
    // Undo the title edit from the tree's project stack.
    let tree = h.app().project_tree;
    h.focus_widget(tree);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    {
        let open = h.app().open.as_ref().expect("open project");
        let meta = open.project.quest_meta.get(&alpha).expect("meta");
        assert_eq!(meta.title, "Alpha Title", "title edit undone as one step");
    }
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
        "key = \"m8_d_alpha\"\ndialect = \"original\"\ntitle = \"Alpha Edited\"\n"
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
    assert!(
        newsrc.text.contains("questname \"New Quest\"")
            && newsrc.text.contains("state begin")
            && newsrc.text.contains("action End()"),
        "blank EO+ template: {}",
        newsrc.text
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
            "NPC behavior link rewritten"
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
    let delete_button = button_with_caption(&mut h, "Delete Anyway").expect("Delete Anyway button");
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

    // Plain two-finger scroll zooms the graph as on master (positive y zooms
    // in around the pointer).
    let zoom_before_scroll = quest_doc_state(&h, &doc).graph_zoom;
    let anchor_before = crate::quest_doc::graph::world_at(
        quest_doc_state(&h, &doc).graph_pan,
        quest_doc_state(&h, &doc).graph_zoom,
        Point::new(220, 160),
    );
    h.send(Msg::Quest(QuestMsg::GraphMouse {
        doc: doc.clone(),
        event: MouseEvent {
            kind: MouseKind::WheelPixels {
                x: 4.0,
                y: 10.0,
                source: bevel::ScrollSource::Touchpad,
            },
            position: Point::new(220, 160),
            buttons: MouseButtons::default(),
            modifiers: Modifiers::NONE,
            clicks: 0,
        },
    }));
    let _ = h.render();
    let zoomed_scroll = quest_doc_state(&h, &doc);
    assert!(
        zoomed_scroll.graph_zoom > zoom_before_scroll,
        "plain two-finger scroll zooms the graph as on master"
    );
    let anchor_after = crate::quest_doc::graph::world_at(
        zoomed_scroll.graph_pan,
        zoomed_scroll.graph_zoom,
        Point::new(220, 160),
    );
    assert!(
        (anchor_after.0 - anchor_before.0).abs() < 0.5
            && (anchor_after.1 - anchor_before.1).abs() < 0.5,
        "plain scroll zooms around the pointer: {anchor_before:?} -> {anchor_after:?}"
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
fn polish1_quest_tree_shows_metadata_title_tooltip() {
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
                }),
            );
            (titled, plain)
        },
    ) else {
        eprintln!("skipping polish1_quest_tree_shows_metadata_title_tooltip: test data is missing");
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
        .expect("quest metadata title tooltip");
    assert_eq!(tip.lines()[0], "Harbor Mystery");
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
        .expect("a quest without a metadata title still has identity tooltip");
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
    let title_edit = quest_doc_state(&h, &doc).title_edit;
    assert_eq!(h.ui()[title_label].caption(), "Title:");
    assert_eq!(h.ui()[title_edit].text(), "Final Tour");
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
    let title_edit = quest_doc_state(&h, &doc_meta).title_edit;
    assert_eq!(h.ui()[title_label].caption(), "Title:");
    assert_eq!(h.ui()[title_edit].text(), "Meta Title");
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
        !h.ui().has_tooltip(),
        "the quest graph shows no tooltip over its canvas"
    );
    let status = h.app().status;
    let hint = h.ui()[status].text(0).unwrap_or("").to_owned();
    assert_eq!(
        hint, raw,
        "the status bar shows the raw rule, not the display label"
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
    let (title_edit, title_label, dialect_label) = {
        let quest = quest_doc_state(&h, &doc);
        (quest.title_edit, quest.title_label, quest.dialect_label)
    };
    assert_eq!(
        h.ui()[title_edit].text(),
        "Final Tour",
        "the Title box shows the source questname when no override is set"
    );
    assert_eq!(h.ui()[title_label].caption(), "Title:");
    assert_eq!(
        h.ui()[dialect_label].caption(),
        "Original quest format (.oqf)"
    );
    assert!(
        h.ui()[title_edit]
            .hint_text()
            .contains("questname in the source"),
        "the Title tooltip explains that it overrides the source name"
    );
    let (side_button, translate_button) = {
        let quest = quest_doc_state(&h, &doc);
        (quest.side_button, quest.translate_button)
    };
    let _ = h.render();
    let label_rect = h.widget_rect(title_label).expect("Title: label");
    let edit_rect = h.widget_rect(title_edit).expect("title edit");
    let format_rect = h.widget_rect(dialect_label).expect("format label");
    let side_rect = h.widget_rect(side_button).expect("panel toggle");
    let translate_rect = h.widget_rect(translate_button).expect("translate button");
    assert!(
        label_rect.right() <= edit_rect.x
            && edit_rect.right() <= format_rect.x
            && format_rect.right() <= side_rect.x
            && side_rect.right() <= translate_rect.x,
        "header order is Title:, edit, format, then buttons: {label_rect:?} {edit_rect:?} {format_rect:?} {side_rect:?} {translate_rect:?}"
    );
    assert!(
        edit_rect.width >= 120,
        "title edit is wide enough for real titles: {edit_rect:?}"
    );
    assert_eq!(h.ui()[side_button].caption(), "Used in This Quest");

    // Editing the title overrides it; clearing the box falls back to the source.
    h.ui()[title_edit].set_text("Harbor Tour");
    h.send(Msg::Quest(QuestMsg::MetaTitle {
        doc: doc.clone(),
        text: "Harbor Tour".to_owned(),
    }));
    let _ = h.render();
    assert_eq!(h.ui()[title_label].caption(), "Title:");
    assert_eq!(h.ui()[title_edit].text(), "Harbor Tour");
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
            "skipping m12_quest_npc_record_ids_and_behavior_ids_use_their_own_namespaces: test data is missing"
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

fn rects_intersect(a: bevel::Rect, b: bevel::Rect) -> bool {
    a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height
}

fn segment_hits_node(
    a: (f32, f32),
    b: (f32, f32),
    node: &crate::quest_doc::graph::GraphNode,
) -> bool {
    let x0 = node.x;
    let x1 = node.x + node.width;
    let y0 = node.y;
    let y1 = node.y + node.height;
    let min_x = a.0.min(b.0);
    let max_x = a.0.max(b.0);
    let min_y = a.1.min(b.1);
    let max_y = a.1.max(b.1);
    if (max_y - min_y).abs() <= 0.02 {
        // Horizontal segment.
        min_x < x1 && max_x > x0 && min_y >= y0 && min_y <= y1
    } else if (max_x - min_x).abs() <= 0.02 {
        // Vertical segment.
        min_y < y1 && max_y > y0 && min_x >= x0 && min_x <= x1
    } else {
        // Should not happen (all routes are orthogonal), use bounding boxes.
        min_x <= x1 && max_x >= x0 && min_y <= y1 && max_y >= y0
    }
}

fn point_segment_distance(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let vx = b.0 - a.0;
    let vy = b.1 - a.1;
    let len2 = vx * vx + vy * vy;
    if len2 <= 0.0001 {
        return ((p.0 - a.0).powi(2) + (p.1 - a.1).powi(2)).sqrt();
    }
    let t = (((p.0 - a.0) * vx + (p.1 - a.1) * vy) / len2).clamp(0.0, 1.0);
    let cx = a.0 + t * vx;
    let cy = a.1 + t * vy;
    ((p.0 - cx).powi(2) + (p.1 - cy).powi(2)).sqrt()
}

fn point_rect_distance(p: (f32, f32), r: bevel::Rect) -> f32 {
    let cx = (p.0 - r.x as f32).clamp(0.0, r.width as f32);
    let cy = (p.1 - r.y as f32).clamp(0.0, r.height as f32);
    let dx = p.0 - (r.x as f32 + cx);
    let dy = p.1 - (r.y as f32 + cy);
    (dx * dx + dy * dy).sqrt()
}

fn rect_polyline_distance(rect: bevel::Rect, points: &[(f32, f32)]) -> f32 {
    let corners = [
        (rect.x as f32, rect.y as f32),
        ((rect.x + rect.width) as f32, rect.y as f32),
        (rect.x as f32, (rect.y + rect.height) as f32),
        ((rect.x + rect.width) as f32, (rect.y + rect.height) as f32),
    ];
    let mut best = f32::INFINITY;
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        // If the segment crosses or touches the rectangle, the distance is zero.
        let hits = segment_hits_rect(a, b, rect);
        if hits {
            return 0.0;
        }
        best = best.min(point_rect_distance(a, rect));
        best = best.min(point_rect_distance(b, rect));
        for corner in corners {
            best = best.min(point_segment_distance(corner, a, b));
        }
    }
    best
}

fn segment_hits_rect(a: (f32, f32), b: (f32, f32), r: bevel::Rect) -> bool {
    let x0 = r.x as f32;
    let x1 = (r.x + r.width) as f32;
    let y0 = r.y as f32;
    let y1 = (r.y + r.height) as f32;
    let min_x = a.0.min(b.0);
    let max_x = a.0.max(b.0);
    let min_y = a.1.min(b.1);
    let max_y = a.1.max(b.1);
    if (max_y - min_y).abs() <= 0.02 {
        min_x <= x1 && max_x >= x0 && min_y >= y0 && min_y <= y1
    } else if (max_x - min_x).abs() <= 0.02 {
        min_y <= y1 && max_y >= y0 && min_x >= x0 && min_x <= x1
    } else {
        min_x <= x1 && max_x >= x0 && min_y <= y1 && max_y >= y0
    }
}

#[test]
fn quest_graph_geometry_invariants_sweep_real_quests() {
    use eostudio_quest::QuestEnv as _;
    let Some((mut h, _temp, _hooks, project, _)) =
        load_fixture_sized("quest-edges-geometry", 1024, 768, |_| ())
    else {
        eprintln!(
            "skipping quest_graph_geometry_invariants_sweep_real_quests: test data is missing"
        );
        return;
    };
    let env = project.quest_env();
    let mut canvas_w = 760;
    let mut canvas_h = 360;
    if let Some(key) = project
        .quests
        .iter()
        .find(|(_, source)| source.text.contains("Ayla's Quest"))
        .map(|(key, _)| key.clone())
    {
        let doc = open_quest(&mut h, &key);
        h.send(Msg::Quest(QuestMsg::TabSelected {
            doc: doc.clone(),
            index: 1,
        }));
        wait_graph_ready(&mut h, &doc);
        (canvas_w, canvas_h) = quest_doc_state(&h, &doc).graph_size;
    }
    assert!(project.quests.len() >= 30, "all real quests imported");
    for (key, source) in &project.quests {
        let dialect = match source.dialect {
            QuestDialect::Original => Dialect::Original,
            QuestDialect::EoPlus => Dialect::EoPlus,
        };
        let analysis = eostudio_quest::analyze(&source.text, dialect, env.catalog(), Some(&env));
        let graph = {
            let ui = h.ui();
            let measure = |text: &str| ui.text_size(text, false).width;
            let mut graph = crate::quest_doc::graph::QuestGraph::build(
                &source.text,
                dialect,
                &analysis,
                Some(&project),
                Some(&env),
                &measure,
            );
            graph.layout_for_canvas(canvas_w, canvas_h);
            graph
        };
        assert!(!graph.nodes.is_empty(), "{} has states", key.as_str());
        for (node_index, node) in graph.nodes.iter().enumerate() {
            assert!(
                node.height < 92.0 || !node.desc.trim().is_empty(),
                "{} title-only node {} is compact: {}",
                key.as_str(),
                node_index,
                node.height
            );
            if node.desc.trim().is_empty() && !node.unreachable {
                assert!(
                    node.height <= 30.0,
                    "{} title-only node {} is compact: {}",
                    key.as_str(),
                    node.state,
                    node.height
                );
            }
        }
        // Top-row titles visible at 1024x768 initial view with a margin.
        let (init_pan, init_zoom) =
            crate::quest_doc::graph::initial_view(&graph, canvas_w, canvas_h);
        let top_y = graph
            .nodes
            .iter()
            .map(|node| node.y)
            .fold(f32::INFINITY, f32::min);
        let fits_width =
            init_pan.0 >= 0.0 && init_pan.0 + graph.width * init_zoom <= canvas_w as f32 + 0.5;
        for node in &graph.nodes {
            if (node.y - top_y).abs() < 0.5 {
                let screen_top = init_pan.1 + node.y * init_zoom;
                let screen_left = init_pan.0 + node.x * init_zoom;
                assert!(
                    screen_top >= 4.0 && screen_top + 14.0 <= canvas_h as f32 - 4.0,
                    "{} top-row node {} title is visible with margin: top {screen_top} in {canvas_w}x{canvas_h}",
                    key.as_str(),
                    node.state
                );
                assert!(
                    screen_left >= 4.0,
                    "{} top-left starts with a margin: left {screen_left}",
                    key.as_str()
                );
                if fits_width {
                    assert!(
                        screen_left + node.width * init_zoom <= canvas_w as f32 - 4.0,
                        "{} top-row node {} is fully visible left-to-right: right {} in {canvas_w}",
                        key.as_str(),
                        node.state,
                        screen_left + node.width * init_zoom
                    );
                }
            }
        }
        if let Some(root) = graph
            .nodes
            .iter()
            .find(|node| node.state.eq_ignore_ascii_case("begin"))
            .or_else(|| graph.nodes.first())
        {
            let left = init_pan.0 + root.x * init_zoom;
            let top = init_pan.1 + root.y * init_zoom;
            let right = left + root.width * init_zoom;
            let bottom = top + root.height * init_zoom;
            assert!(
                left >= 0.0 && top >= 0.0 && right <= canvas_w as f32 && bottom <= canvas_h as f32,
                "{} start state is fully visible at 1024x768: ({left}, {top})..({right}, {bottom}) in {canvas_w}x{canvas_h}",
                key.as_str()
            );
        }

        let (pan, zoom) = crate::quest_doc::graph::fit_view(&graph, canvas_w, canvas_h);
        assert!(
            zoom >= 0.18,
            "{} fits readably: zoom {zoom}, size {:?}",
            key.as_str(),
            (graph.width, graph.height)
        );
        let paint = {
            let ui = h.ui();
            let measure = |text: &str, bold: bool| ui.text_size(text, bold).width;
            crate::quest_doc::graph::prepare(
                &graph,
                pan,
                zoom,
                None,
                None,
                None,
                (canvas_w, canvas_h),
                &measure,
                &crate::app_colors::AppColors::from_scheme(&bevel::Scheme::windows_standard()),
            )
        };
        let node_rects: Vec<bevel::Rect> = graph
            .nodes
            .iter()
            .map(|node| {
                bevel::Rect::new(
                    (pan.0 + node.x * zoom).round() as i32,
                    (pan.1 + node.y * zoom).round() as i32,
                    (node.width * zoom).round() as i32,
                    (node.height * zoom).round() as i32,
                )
            })
            .collect();
        for (edge_index, edge) in graph.edges.iter().enumerate() {
            let points = graph.edge_world_points(edge_index);
            assert!(
                points.len() >= 2,
                "{} edge {edge_index} has a route",
                key.as_str()
            );
            for pair in points.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                assert!(
                    (a.0 - b.0).abs() <= 0.02 || (a.1 - b.1).abs() <= 0.02,
                    "{} edge {edge_index} ({}) is orthogonal: {a:?} -> {b:?}",
                    key.as_str(),
                    edge.label
                );
                for (node_index, node) in graph.nodes.iter().enumerate() {
                    if node_index == edge.from || node_index == edge.to {
                        continue;
                    }
                    assert!(
                        !segment_hits_node(a, b, node),
                        "{} edge {edge_index} ({} -> {}) {:?}->{:?} crosses non-endpoint node {}",
                        key.as_str(),
                        graph.nodes[edge.from].state,
                        graph.nodes[edge.to].state,
                        a,
                        b,
                        node.state
                    );
                }
            }
            // The arrow enters the target box side horizontally at its left side.
            let last = points[points.len() - 1];
            let prev = points[points.len() - 2];
            let target = &graph.nodes[edge.to];
            assert!(
                (last.0 - target.x).abs() <= 0.02
                    && last.1 >= target.y
                    && last.1 <= target.y + target.height
                    && last.1 <= prev.1.max(last.1)
                    && last.1 >= prev.1.min(last.1)
                    && (last.1 - prev.1).abs() <= 0.02
                    && prev.0 < last.0,
                "{} edge {edge_index} arrow enters {} left side: {prev:?} -> {last:?} target {:?}",
                key.as_str(),
                target.state,
                (target.x, target.y, target.width, target.height)
            );
        }
        for (label_index, label) in paint.labels.iter().enumerate() {
            assert!(
                label.edge < graph.edges.len(),
                "{} label has an edge index",
                key.as_str()
            );
            for (node_index, node_rect) in node_rects.iter().enumerate() {
                assert!(
                    !rects_intersect(label.rect, *node_rect),
                    "{} label {label_index} {:?} overlaps node {} {:?}",
                    key.as_str(),
                    label.lines,
                    graph.nodes[node_index].state,
                    node_rect
                );
            }
            for other in &paint.labels[label_index + 1..] {
                assert!(
                    !rects_intersect(label.rect, other.rect),
                    "{} labels {:?} and {:?} overlap: {:?} / {:?}",
                    key.as_str(),
                    label.lines,
                    other.lines,
                    label.rect,
                    other.rect
                );
            }
            let edge_points: Vec<(f32, f32)> = graph
                .edge_world_points(label.edge)
                .into_iter()
                .map(|(x, y)| ((pan.0 + x * zoom).round(), (pan.1 + y * zoom).round()))
                .collect();
            let distance = rect_polyline_distance(label.rect, &edge_points);
            assert!(
                distance <= 3.0,
                "{} label {:?} is on its own edge {}: distance {distance}",
                key.as_str(),
                label.lines,
                label.edge
            );
        }
    }
}

#[test]
fn quest_edges_screenshots_four_real_quests_at_both_sizes() {
    let needles = [
        ("ayla", "Ayla's Quest"),
        ("pirate", "Pirate Quest"),
        ("guard-job", "Guard Job"),
        ("maze", "The maze"),
    ];
    for (width, height) in [(1920u32, 1080u32), (1024u32, 768u32)] {
        let label = format!("quest-edges-shots-{width}");
        let Some((mut h, _temp, _hooks, project, _)) =
            load_fixture_sized(&label, width, height, |_| ())
        else {
            eprintln!(
                "skipping quest_edges_screenshots_four_real_quests_at_both_sizes: test data is missing"
            );
            return;
        };
        for (slug, needle) in needles {
            let Some(key) = project
                .quests
                .iter()
                .find(|(_, source)| source.text.contains(needle))
                .map(|(key, _)| key.clone())
            else {
                continue;
            };
            let doc = open_quest(&mut h, &key);
            h.send(Msg::Quest(QuestMsg::TabSelected {
                doc: doc.clone(),
                index: 1,
            }));
            wait_graph_ready(&mut h, &doc);
            save_app_screenshot(&mut h, &format!("quest-edges-{slug}-{width}x{height}.png"));
        }
    }
}

// ---------------------------------------------------------------------------
// W8: the state graph scrolls and zooms (buttons, keys, scroll bars), fits to
// the window, and every node can be brought into view at 1024x768.
// ---------------------------------------------------------------------------

#[test]
fn w8_state_graph_scrolls_zooms_and_reaches_every_node_at_both_sizes() {
    for (width, height) in [(1024i32, 768i32), (1920, 1080)] {
        let label = format!("{width}x{height}");
        let Some((mut h, _temp, _hooks, _project, key)) = load_fixture_sized(
            &format!("w8-graph-{width}"),
            width as u32,
            height as u32,
            |project| {
                project
                    .quests
                    .iter()
                    .find(|(_, source)| source.text.contains("Ayla's Quest"))
                    .or_else(|| {
                        project.quests.iter().find(|(_, source)| {
                            eostudio_quest::parse(&source.text, Dialect::Original)
                                .ast
                                .states
                                .len()
                                >= 6
                        })
                    })
                    .map(|(key, _)| key.clone())
            },
        ) else {
            eprintln!(
                "skipping w8_state_graph_scrolls_zooms_and_reaches_every_node_at_both_sizes: test data is missing"
            );
            return;
        };
        let Some(key) = key else {
            eprintln!("skipping graph test: no multi-state quest found");
            return;
        };
        let doc = open_quest(&mut h, &key);
        h.send(Msg::Quest(QuestMsg::TabSelected {
            doc: doc.clone(),
            index: 1,
        }));
        wait_graph_ready(&mut h, &doc);
        let (canvas, hbar, vbar, zoom_label, graph_size) = {
            let quest = quest_doc_state(&h, &doc);
            (
                quest.graph_canvas,
                quest.graph_hbar,
                quest.graph_vbar,
                quest.graph_zoom_label,
                quest.graph_size,
            )
        };
        let canvas_rect = h.widget_rect(canvas).expect("graph canvas visible");
        let hbar_rect = h.widget_rect(hbar).expect("horizontal graph scrollbar");
        let vbar_rect = h.widget_rect(vbar).expect("vertical graph scrollbar");
        assert!(
            canvas_rect.width >= 500 && canvas_rect.height >= 250,
            "{label}: graph canvas keeps a usable size below the toolbar: {canvas_rect:?}"
        );
        assert!(
            hbar_rect.height > 8
                && hbar_rect.width >= canvas_rect.width
                && hbar_rect.y >= canvas_rect.bottom() - 1,
            "{label}: horizontal scrollbar sits under the canvas: {hbar_rect:?} / {canvas_rect:?}"
        );
        assert!(
            vbar_rect.width > 8
                && vbar_rect.height >= canvas_rect.height
                && vbar_rect.x >= canvas_rect.right() - 1,
            "{label}: vertical scrollbar sits beside the canvas: {vbar_rect:?} / {canvas_rect:?}"
        );
        assert!(
            graph_size.0 > 400 && graph_size.1 > 200,
            "{label}: graph canvas laid out: {graph_size:?}"
        );
        let initial_zoom = quest_doc_state(&h, &doc).graph_zoom;
        assert!(
            h.ui()[zoom_label].caption().ends_with('%'),
            "{label}: zoom percentage shown: {}",
            h.ui()[zoom_label].caption()
        );
        assert!(
            !h.ui()[hbar].is_visible() || h.ui()[hbar].is_enabled() || h.ui()[vbar].is_enabled(),
            "{label}: scrollbars are laid out"
        );
        save_app_screenshot(
            &mut h,
            &format!("w8-editors-quest-graph-{width}x{height}.png"),
        );

        // Keyboard zoom in/out and pan, then fit to the window.
        h.focus_widget(canvas);
        h.press_key(InputKey::Char('+'), Modifiers::NONE);
        let _ = h.render();
        let zoomed_in = quest_doc_state(&h, &doc).graph_zoom;
        assert!(
            zoomed_in > initial_zoom + 0.01,
            "{label}: + key zooms in: {initial_zoom} -> {zoomed_in}"
        );
        assert_eq!(
            h.ui()[zoom_label].caption(),
            format!("{:.0}%", zoomed_in * 100.0),
            "{label}: the zoom label follows the scale"
        );
        h.press_key(InputKey::Char('-'), Modifiers::NONE);
        let _ = h.render();
        let zoomed_out = quest_doc_state(&h, &doc).graph_zoom;
        assert!(
            zoomed_out < zoomed_in - 0.01,
            "{label}: - key zooms out: {zoomed_in} -> {zoomed_out}"
        );
        // Pan with arrows.
        let before_pan = quest_doc_state(&h, &doc).graph_pan;
        h.press_key(InputKey::Right, Modifiers::NONE);
        let _ = h.render();
        let after_pan = quest_doc_state(&h, &doc).graph_pan;
        assert!(
            (after_pan.0 - before_pan.0).abs() > 1.0,
            "{label}: arrow keys pan the graph: {before_pan:?} -> {after_pan:?}"
        );
        // Fit to Window shows the whole graph.
        h.press_key(InputKey::Home, Modifiers::NONE);
        let _ = h.render();
        let (fit_pan, fit_zoom) = {
            let quest = quest_doc_state(&h, &doc);
            (quest.graph_pan, quest.graph_zoom)
        };
        for node in &quest_doc_state(&h, &doc).graph.nodes {
            let left = fit_pan.0 + node.x * fit_zoom;
            let top = fit_pan.1 + node.y * fit_zoom;
            let right = left + node.width * fit_zoom;
            let bottom = top + node.height * fit_zoom;
            assert!(
                left >= -1.0
                    && top >= -1.0
                    && right <= graph_size.0 as f32 + 1.0
                    && bottom <= graph_size.1 as f32 + 1.0,
                "{label}: Fit to Window shows {}: ({left},{top})..({right},{bottom}) in {graph_size:?}",
                node.state
            );
        }

        // Zoom in until the graph scrolls, then move a scroll bar.
        let mut scroll_axis = None;
        for _ in 0..8 {
            h.press_key(InputKey::Char('+'), Modifiers::NONE);
            let _ = h.render();
            let (hbar_enabled, vbar_enabled) =
                (h.ui()[hbar].is_enabled(), h.ui()[vbar].is_enabled());
            if hbar_enabled || vbar_enabled {
                scroll_axis = Some((hbar_enabled, vbar_enabled));
                break;
            }
        }
        let (hbar_enabled, vbar_enabled) =
            scroll_axis.expect("zooming in makes at least one scroll bar active");
        if hbar_enabled {
            let pos = h.ui()[hbar].get_position();
            let before = quest_doc_state(&h, &doc).graph_pan.0;
            h.send(Msg::Quest(QuestMsg::GraphScroll {
                doc: doc.clone(),
                horizontal: true,
                pos: pos + 24,
            }));
            let _ = h.render();
            let after = quest_doc_state(&h, &doc).graph_pan.0;
            assert!(
                (after - before).abs() > 1.0,
                "{label}: horizontal scroll bar pans the graph: {before} -> {after}"
            );
        }
        if vbar_enabled {
            let pos = h.ui()[vbar].get_position();
            let before = quest_doc_state(&h, &doc).graph_pan.1;
            h.send(Msg::Quest(QuestMsg::GraphScroll {
                doc: doc.clone(),
                horizontal: false,
                pos: pos + 24,
            }));
            let _ = h.render();
            let after = quest_doc_state(&h, &doc).graph_pan.1;
            assert!(
                (after - before).abs() > 1.0,
                "{label}: vertical scroll bar pans the graph: {before} -> {after}"
            );
        }

        // Every node can be centred and seen fully at 1024x768 by panning.
        for node_index in 0..quest_doc_state(&h, &doc).graph.nodes.len() {
            let (node, zoom, pan) = {
                let quest = quest_doc_state(&h, &doc);
                (
                    quest.graph.nodes[node_index].clone(),
                    quest.graph_zoom,
                    quest.graph_pan,
                )
            };
            let target_x = graph_size.0 as f32 / 2.0 - (node.x + node.width / 2.0) * zoom;
            let target_y = graph_size.1 as f32 / 2.0 - (node.y + node.height / 2.0) * zoom;
            h.send(Msg::Quest(QuestMsg::GraphPan {
                doc: doc.clone(),
                dx: (target_x - pan.0).round() as i32,
                dy: (target_y - pan.1).round() as i32,
            }));
            let _ = h.render();
            let quest = quest_doc_state(&h, &doc);
            let left = quest.graph_pan.0 + node.x * quest.graph_zoom;
            let top = quest.graph_pan.1 + node.y * quest.graph_zoom;
            let right = left + node.width * quest.graph_zoom;
            let bottom = top + node.height * quest.graph_zoom;
            assert!(
                left >= -1.0
                    && top >= -1.0
                    && right <= graph_size.0 as f32 + 1.0
                    && bottom <= graph_size.1 as f32 + 1.0,
                "{label}: node {} at line {} is reachable: ({left},{top})..({right},{bottom}) in {graph_size:?}",
                node.state,
                node.line
            );
        }
    }
}

#[test]
fn w6_quest_editor_edit_menu_clipboard_and_dirty_caption_after_undo() {
    let source = "state Begin\n{\n}\n";
    let Some((mut h, _temp, _hooks, _project, key)) =
        load_fixture("w6-quest-clipboard", |project| {
            insert_quest(project, "w6_quest_clipboard", source)
        })
    else {
        eprintln!("skipping w6_quest_editor_edit_menu_clipboard: test data missing");
        return;
    };
    let doc = open_quest(&mut h, &key);
    let memo = quest_memo(&h, &doc);
    h.focus_widget(memo);
    let source_chars = source.chars().count();
    let begin_end = source.find("Begin").unwrap() + "Begin".len();
    let begin_start = source[..source.find("Begin").unwrap()].chars().count();
    let begin_end_chars = source[..begin_end].chars().count();
    h.ui()[memo].select(begin_start, begin_end_chars);
    h.send(Msg::Menu(MenuMsg::Copy));
    let _ = h.render();
    assert_eq!(
        h.clipboard(),
        "Begin",
        "Edit > Copy copies quest memo selection"
    );

    h.ui()[memo].set_caret(source_chars);
    h.send(Msg::Menu(MenuMsg::Paste));
    let _ = h.render();
    assert_eq!(
        quest_current(&h, &doc),
        format!("{source}Begin"),
        "Edit > Paste inserts the clipboard text into the quest memo"
    );

    let pasted_end = source_chars + "Begin".chars().count();
    h.ui()[memo].select(source_chars, pasted_end);
    h.send(Msg::Menu(MenuMsg::Delete));
    let _ = h.render();
    assert_eq!(
        quest_current(&h, &doc),
        source,
        "Edit > Delete removes the selected quest text"
    );

    h.ui()[memo].select(begin_start, begin_end_chars);
    h.send(Msg::Menu(MenuMsg::Cut));
    let _ = h.render();
    assert_eq!(h.clipboard(), "Begin", "Edit > Cut copies the selection");
    assert_eq!(
        quest_current(&h, &doc),
        "state \n{\n}\n",
        "Edit > Cut removes the selected quest text"
    );
    assert!(h.app().open.as_ref().unwrap().project.is_dirty());
    let form = h.app().form;
    let caption = h.ui().form_caption(form).expect("caption").to_owned();
    assert!(
        caption.ends_with(" *"),
        "quest edit marks the caption dirty: {caption}"
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(
        quest_current(&h, &doc),
        source,
        "undo restores the quest source"
    );
    assert!(
        !h.app().open.as_ref().unwrap().project.is_dirty(),
        "undo back to the saved quest clears project dirtiness"
    );
    let caption = h.ui().form_caption(form).expect("caption").to_owned();
    assert!(
        !caption.ends_with(" *"),
        "undo back to the saved quest clears the dirty caption: {caption}"
    );
}

#[test]
fn r3_quest_side_panel_states_and_uses() {
    let Some((mut h, _temp, _hooks, _project, (key, item_key))) = load_fixture_sized(
        "r3-side-panel-wide",
        1920,
        1080,
        |project| {
            let item = first_key(project, "items");
            let npc = project
                .tables
                .get("npcs")
                .and_then(|records| {
                    records.keys().find(|key| {
                        eostudio_core::quest::npc_behavior_number(project, key).is_some()
                    })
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
                "Main\n{{\n\tquestname \"Panel Quest\"\n\tversion 2\n}}\n\n\
state Begin\n{{\n\tdesc \"Start\"\n\taction AddNpcText(@npc:{npc}, \"Hello\")\n\taction GiveItem(@item:{item}, 2)\n\taction SetMap(@map:{map}, 5, 6)\n\trule InputNpc(1) goto Middle\n}}\n\n\
state Middle\n{{\n\tdesc \"More\"\n\taction GiveItem(@item:{item}, 1)\n\taction GiveItem(@item:missing_item_key, 1)\n\trule InputNpc(2) goto Done\n}}\n\n\
state Done\n{{\n\tdesc \"Done\"\n\taction End()\n}}\n"
            );
            let key = insert_quest(project, "r3_panel", &source);
            (key, item)
        },
    ) else {
        eprintln!("skipping r3_quest_side_panel_states_and_uses: test data is missing");
        return;
    };
    let doc = open_quest(&mut h, &key);
    let _ = h.render();
    let side = quest_doc_state(&h, &doc).side.panel;
    let used_tree = quest_doc_state(&h, &doc).side.used_tree;
    let states_list = quest_doc_state(&h, &doc).side.states_list;
    let mut shown = false;
    for _ in 0..10 {
        let _ = h.render();
        h.run_timers_after(Duration::from_millis(20));
        if h.ui()[side].is_visible() {
            shown = true;
            break;
        }
    }
    assert!(
        shown,
        "wide quest editor shows the side panel (doc_width={})",
        quest_doc_state(&h, &doc).doc_width
    );
    let quest = quest_doc_state(&h, &doc);
    assert_eq!(quest.side.states.len(), 3, "three states listed");
    assert!(
        quest
            .side
            .records
            .iter()
            .any(|record| record.key == item_key.as_str() && record.uses == 2)
    );
    let item_records: Vec<_> = quest
        .side
        .records
        .iter()
        .filter(|record| record.kind == eostudio_quest::RefKind::Item)
        .collect();
    assert!(
        item_records
            .first()
            .is_some_and(|record| !record.known && record.key == "missing_item_key"),
        "unknown references come first and are marked: {item_records:?}"
    );
    assert_eq!(h.ui()[states_list].len(), 3);
    assert!(h.widget_rect(used_tree).is_some());
    save_app_screenshot(&mut h, "r3-quest-side-check-1920x1080.png");
    // Caret in Middle marks Middle in the states list.
    let source = quest_current(&h, &doc);
    let middle_byte = source.find("state Middle").unwrap() + "state ".len();
    let memo = quest_memo(&h, &doc);
    h.ui()[memo].set_caret_byte(middle_byte);
    let caret = h.ui()[memo].caret();
    h.send(Msg::Quest(QuestMsg::CaretMoved {
        doc: doc.clone(),
        caret,
    }));
    let _ = h.render();
    assert_eq!(
        quest_doc_state(&h, &doc).side.current_state.as_deref(),
        Some("Middle")
    );
    let selected = h.ui()[states_list].selection();
    assert_eq!(selected, Some(1), "the state at the caret is marked");
    let panel_rect = h.widget_rect(side).expect("side panel rect");
    let states_group = quest_doc_state(&h, &doc).side.states_group;
    let group_rect = h.widget_rect(states_group).expect("states group rect");
    assert!(
        group_rect.height <= panel_rect.height / 3,
        "the states list is at most a third of the panel: {:?} in {:?}",
        group_rect,
        panel_rect
    );
    let tree_rect = h.widget_rect(used_tree).expect("used tree rect");
    assert!(
        group_rect.height < 110 && tree_rect.height > panel_rect.height / 2,
        "states take only the height their rows need and Used in This Quest gets the rest: {:?}, {:?}",
        group_rect,
        tree_rect
    );
    let image = h.render();
    let states_rect = h.widget_rect(states_list).expect("states list rect");
    let border = h.ui().theme_metrics().field_border.max(0);
    let x = (states_rect.right() - border - 4).max(0) as u32;
    let unselected_y = (states_rect.y + border + 9).max(0) as u32;
    let selected_y = (states_rect.y + border + 18 + 9).max(0) as u32;
    assert_ne!(
        image.pixel(x, unselected_y),
        image.pixel(x, selected_y),
        "the selected state row is highlighted across the list's whole width"
    );
    // Clicking Done jumps to its definition.
    h.send(Msg::Quest(QuestMsg::StateClick {
        doc: doc.clone(),
        row: 2,
    }));
    let _ = h.render();
    let done_byte = source.find("state Done").unwrap() + "state ".len();
    let done_char = source[..done_byte].chars().count();
    assert_eq!(
        h.ui()[memo].selection().0,
        done_char,
        "clicking a state selects its name in the text"
    );
}

fn chip_center(
    h: &mut Harness<App>,
    memo: bevel::Handle<bevel::Memo<Msg>>,
    text: &str,
    token: &str,
) -> Point {
    let byte = text.find(token).expect("token in source");
    let start_char = text[..byte].chars().count();
    let end_char = start_char + token.chars().count();
    let widget = h.widget_rect(memo).expect("memo visible");
    let start = h.ui()[memo].caret_rect_at(start_char).expect("start rect");
    let end = h.ui()[memo].caret_rect_at(end_char).expect("end rect");
    Point::new(
        widget.x + (start.x + end.x) / 2,
        widget.y + start.y + start.height / 2,
    )
}

#[test]
fn r3_quest_references_are_live_in_text() {
    let Some((mut h, _temp, _hooks, _project, (source, key, item_key, npc_key, map_key))) =
        load_fixture("r3-refs", |project| {
            let (source, item, npc, map) = sample_quest_source(project);
            let key = insert_quest(project, "r3_refs", &source);
            (source, key, item, npc, map)
        })
    else {
        eprintln!("skipping r3_quest_references_are_live_in_text: test data is missing");
        return;
    };
    let doc = open_quest(&mut h, &key);
    let memo = quest_memo(&h, &doc);
    let token = format!("@item:{}", item_key.as_str());
    // Wait for the item's thumbnail so the chip exists.
    wait_for_thumbs(&mut h);
    let _ = h.render();
    assert_eq!(quest_doc_state(&h, &doc).chip_refs.len(), 4);
    let center = chip_center(&mut h, memo, &source, &token);

    // Hover shows the project tree's record card (name, picture data and facts).
    h.ui().set_tooltip_options(TooltipOptions {
        initial: Duration::ZERO,
        reshow: Duration::ZERO,
        autopop: Duration::ZERO,
        max_width: 0,
    });
    h.pointer_move(center);
    h.fire_due_timers();
    let card = h.ui().tooltip_text().unwrap_or("").to_owned();
    let item_name = {
        let open = h.app().open.as_ref().unwrap();
        crate::display::record_name(&open.project, "items", &item_key)
    };
    assert!(
        card.contains(&item_name)
            && (card.contains("ID:") || card.contains("Used by") || card.contains("Type:")),
        "hover card shows the record and facts, not help text: {card}"
    );
    h.pointer_leave();

    // Double-clicking the chip opens the normal record picker with the current record selected.
    h.double_click(center);
    let _ = h.render();
    let session = h
        .app()
        .quest_pick_session
        .clone()
        .expect("record picker opened from chip");
    let pick = h.app().quest_pick;
    assert!(h.ui()[pick].is_open(), "picker popup is open");
    let current_row = session
        .rows
        .iter()
        .position(|row| {
            row.as_ref()
                .is_some_and(|choice| choice.key.as_str() == item_key.as_str())
        })
        .expect("current record is a row");
    assert_eq!(h.ui()[pick].selected(), Some(current_row));
    let other_row = session
        .rows
        .iter()
        .enumerate()
        .find_map(|(index, row)| {
            row.as_ref()
                .filter(|choice| choice.key != item_key)
                .map(|_| index)
        })
        .expect("another item exists");
    let other_key = session.rows[other_row].as_ref().unwrap().key.clone();
    h.send(Msg::Quest(QuestMsg::Picked(other_row)));
    let _ = h.render();
    let updated = quest_current(&h, &doc);
    assert!(
        updated.contains(&format!("@item:{}", other_key.as_str())),
        "{updated}"
    );
    assert!(!updated.contains(&token));
    // One undo step restores the original reference.
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(
        quest_current(&h, &doc),
        source,
        "changing a chip is one undo step"
    );

    // Right-click offers the reference commands and the normal edit commands.
    h.right_click(center);
    let _ = h.render();
    let items = h.menu_items_with_shortcuts();
    let captions: Vec<String> = items
        .iter()
        .map(|(caption, _)| caption.replace('&', ""))
        .collect();
    for expected in [
        format!("Open '{item_name}'"),
        "Change…".to_owned(),
        "Find References".to_owned(),
        format!("Show '{item_name}' in Project Tree"),
        "Insert Reference…".to_owned(),
        "Undo".to_owned(),
        "Redo".to_owned(),
        "Cut".to_owned(),
        "Copy".to_owned(),
        "Paste".to_owned(),
        "Delete".to_owned(),
        "Select All".to_owned(),
    ] {
        assert!(
            captions.iter().any(|caption| caption == &expected),
            "context menu has {expected}: {captions:?}"
        );
    }
    assert!(
        !captions
            .iter()
            .any(|caption| caption.contains("Go to Definition")),
        "chip menu does not duplicate Open with Go to Definition: {captions:?}"
    );
    let shortcut_for = |caption: &str| {
        items
            .iter()
            .find(|(text, _)| text.replace('&', "") == caption)
            .and_then(|(_, shortcut)| shortcut.clone())
    };
    assert_eq!(
        shortcut_for(&format!("Open '{item_name}'")).as_deref(),
        Some(bevel::Shortcut::key(InputKey::F(12)).to_string().as_str()),
        "Open shows F12"
    );
    assert_eq!(
        shortcut_for("Change…").as_deref(),
        Some(
            bevel::Shortcut::new(InputKey::Enter, Modifiers::CTRL)
                .to_string()
                .as_str()
        ),
        "Change shows its key"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();

    // F12 and Ctrl+click open the record; Back returns to the same place.
    let token_byte = source.find(&token).unwrap();
    let token_char = source[..token_byte].chars().count();
    h.focus_widget(memo);
    h.ui()[memo].set_caret(token_char);
    let caret_before = h.ui()[memo].caret();
    h.press_key(InputKey::F(12), Modifiers::NONE);
    let _ = h.render();
    let record_doc = DocKey::Record {
        table: "items".to_owned(),
        key: item_key.clone(),
    };
    let dock = h.app().dock;
    assert_eq!(
        h.ui()[dock].active_document_id().map(str::to_owned),
        Some(record_doc.panel_id()),
        "F12 opens the referenced record"
    );
    h.send(Msg::View(ViewMsg::MapBack));
    let _ = h.render();
    assert_eq!(
        h.ui()[dock].active_document_id().map(str::to_owned),
        Some(doc.panel_id())
    );
    assert_eq!(
        h.ui()[memo].caret(),
        caret_before,
        "Back restores the caret"
    );

    let center = chip_center(&mut h, memo, &source, &token);
    h.hold(Modifiers::CTRL);
    h.click(center);
    h.hold(Modifiers::NONE);
    let _ = h.render();
    assert_eq!(
        h.ui()[dock].active_document_id().map(str::to_owned),
        Some(record_doc.panel_id()),
        "Ctrl+click opens the referenced record"
    );
    h.send(Msg::View(ViewMsg::MapBack));
    let _ = h.render();
    assert_eq!(
        h.ui()[dock].active_document_id().map(str::to_owned),
        Some(doc.panel_id())
    );

    // Ctrl+Enter with the caret on the reference opens the picker too.
    h.focus_widget(memo);
    h.ui()[memo].set_caret(token_char);
    h.press_key(InputKey::Enter, Modifiers::CTRL);
    let _ = h.render();
    assert!(
        h.app().quest_pick_session.is_some(),
        "Ctrl+Enter opens the picker"
    );
    h.send(Msg::Quest(QuestMsg::PickCancelled));
    let _ = h.render();
    // The other reference kinds are chips too.
    assert!(
        source.contains(&format!("@npc:{}", npc_key.as_str()))
            && source.contains(&format!("@map:{}", map_key.as_str()))
    );
}

#[test]
fn r3_squiggles_and_quick_fixes_for_unknown_references() {
    let Some((mut h, _temp, _hooks, _project, (key, item_key, npc_key))) = load_fixture(
        "r3-fixes",
        |project| {
            let item = first_key(project, "items");
            let npc = project
                .tables
                .get("npcs")
                .and_then(|records| {
                    records.keys().find(|key| {
                        eostudio_core::quest::npc_behavior_number(project, key).is_some()
                    })
                })
                .cloned()
                .unwrap_or_else(|| first_key(project, "npcs"));
            let known_id = project
                .lock
                .table("items")
                .and_then(|lock| lock.id_of(&item))
                .expect("item has a locked id");
            let source = format!(
                "Main\n{{\n\tquestname \"Fixes\"\n\tversion 2\n}}\n\n\
state Begin\n{{\n\tdesc \"Fix things\"\n\taction GiveItem(999999, 1)\n\taction GiveItem({known_id}, 1)\n\taction AddNpcText(@npc:missing_npc_key, \"Hi\")\n\taction End()\n}}\n"
            );
            let key = insert_quest(project, "r3_fixes", &source);
            (key, item, npc)
        },
    ) else {
        eprintln!("skipping r3_squiggles_and_quick_fixes: test data is missing");
        return;
    };
    let doc = open_quest(&mut h, &key);
    let memo = quest_memo(&h, &doc);
    let source = quest_current(&h, &doc);
    let _ = h.render();
    let issues = quest_doc_state(&h, &doc).issues.clone();
    assert!(
        !h.ui()[memo].decorations().is_empty(),
        "issues get squiggles"
    );
    let unknown = issues
        .iter()
        .find(|issue| issue.message.contains("999999"))
        .cloned()
        .expect("unknown number issue");
    assert!(
        unknown.message.contains("no item with number 999999"),
        "plain message: {}",
        unknown.message
    );
    let titles: Vec<&str> = unknown.fixes.iter().map(|fix| fix.title.as_str()).collect();
    assert!(titles.contains(&"Choose Item…"), "choose fix: {titles:?}");
    assert!(
        !titles.iter().any(|title| title.starts_with("Link to")),
        "no link when no record has the number"
    );
    let known = issues
        .iter()
        .find(|issue| {
            issue.message.contains("is ")
                && issue
                    .fixes
                    .iter()
                    .any(|fix| fix.title.starts_with("Link to "))
        })
        .cloned()
        .expect("resolved raw number issue");
    let item_name = {
        let open = h.app().open.as_ref().unwrap();
        crate::display::record_name(&open.project, "items", &item_key)
    };
    assert!(known.message.contains(&item_name), "{}", known.message);
    assert!(
        known.fixes.iter().any(|fix| fix.title == "Choose Item…"),
        "resolved numbers also offer the picker"
    );
    let missing = issues
        .iter()
        .find(|issue| issue.message.contains("missing_npc_key"))
        .cloned()
        .expect("missing reference issue");
    assert!(
        missing
            .message
            .contains("No npc named 'missing_npc_key' exists"),
        "{}",
        missing.message
    );
    assert!(
        missing.fixes.iter().any(|fix| fix.title == "Choose NPC…"),
        "missing reference offers the NPC picker"
    );

    // The right-click menu on the unknown number offers its quick fix.
    let number_byte = source.find("999999").unwrap();
    let number_char = source[..number_byte].chars().count() + 2;
    let widget = h.widget_rect(memo).unwrap();
    let caret = h.ui()[memo].caret_rect_at(number_char).unwrap();
    let point = Point::new(widget.x + caret.x, widget.y + caret.y + 4);
    h.right_click(point);
    let _ = h.render();
    let captions: Vec<String> = h
        .menu_items()
        .into_iter()
        .map(|(caption, _)| caption.replace('&', ""))
        .collect();
    assert!(
        captions
            .iter()
            .any(|caption| caption.contains("Choose Item…")),
        "quick fix in context menu: {captions:?}"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();

    // Choosing an item replaces the number as one undo step.
    h.send(Msg::Quest(QuestMsg::ChooseAt {
        doc: doc.clone(),
        span_start: unknown.span.start,
        span_end: unknown.span.end,
        param: eostudio_quest::ParamType::Item,
    }));
    let _ = h.render();
    let session = h.app().quest_pick_session.clone().expect("picker opened");
    let row = session
        .rows
        .iter()
        .position(|row| row.as_ref().is_some_and(|choice| choice.key == item_key))
        .expect("item row");
    h.send(Msg::Quest(QuestMsg::Picked(row)));
    let _ = h.render();
    let updated = quest_current(&h, &doc);
    assert!(
        updated.contains(&format!("@item:{}", item_key.as_str())),
        "{updated}"
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(quest_current(&h, &doc), source);

    // Linking the resolved number uses the analyser's edit.
    let link_fix = known
        .fixes
        .iter()
        .find(|fix| fix.title.starts_with("Link to "))
        .cloned()
        .expect("link fix");
    h.send(Msg::Quest(QuestMsg::RunQuickFix {
        doc: doc.clone(),
        edits: link_fix.edits,
    }));
    let _ = h.render();
    let linked = quest_current(&h, &doc);
    assert!(
        linked.contains(&format!("@item:{}", item_key.as_str())),
        "{linked}"
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();

    // Ctrl+. with a single quick fix applies it (opens the picker for Choose Item…).
    h.focus_widget(memo);
    h.ui()[memo].set_caret(number_char);
    h.press_key(InputKey::Char('.'), Modifiers::CTRL);
    let _ = h.render();
    assert!(
        h.app().quest_pick_session.is_some(),
        "Ctrl+. offers the choose fix"
    );
    h.send(Msg::Quest(QuestMsg::PickCancelled));
    let _ = h.render();

    // The missing NPC reference can be fixed with a real quest NPC.
    h.send(Msg::Quest(QuestMsg::ChooseAt {
        doc: doc.clone(),
        span_start: missing.span.start,
        span_end: missing.span.end,
        param: eostudio_quest::ParamType::NpcBehavior,
    }));
    let _ = h.render();
    let session = h
        .app()
        .quest_pick_session
        .clone()
        .expect("npc picker opened");
    let row = session
        .rows
        .iter()
        .position(|row| row.as_ref().is_some_and(|choice| choice.key == npc_key))
        .expect("quest NPC row");
    h.send(Msg::Quest(QuestMsg::Picked(row)));
    let _ = h.render();
    let fixed = quest_current(&h, &doc);
    assert!(
        fixed.contains(&format!("@npc:{}", npc_key.as_str())),
        "{fixed}"
    );
    assert!(
        !quest_doc_state(&h, &doc)
            .issues
            .iter()
            .any(|issue| issue.message.contains("missing_npc_key")),
        "the missing reference squiggle goes away"
    );
}

#[test]
fn r3_insert_reference_completion_templates_and_used_panel() {
    let Some((mut h, _temp, _hooks, _project, (key, item_key, other_item, npc_key, map_key))) =
        load_fixture_sized("r3-insert-panel", 1920, 1080, |project| {
            let item = first_key(project, "items");
            let other = project
                .tables
                .get("items")
                .and_then(|records| records.keys().find(|key| *key != &item))
                .cloned()
                .expect("a second item");
            let npc = project
                .tables
                .get("npcs")
                .and_then(|records| {
                    records.keys().find(|key| {
                        eostudio_core::quest::npc_behavior_number(project, key).is_some()
                    })
                })
                .cloned()
                .unwrap_or_else(|| first_key(project, "npcs"));
            let map = project.map_documents.keys().next().cloned().expect("a map");
            let source = format!(
                "Main\n{{\n\tquestname \"Insert Quest\"\n\tversion 2\n}}\n\n\
state Begin\n{{\n\tdesc \"Start\"\n\taction GiveItem(@item:{item}, 1)\n\taction AddNpcText(@npc:{npc}, \"Hi\")\n\taction SetMap(@map:{map}, 5, 6)\n\taction End()\n}}\n\n\
state Extra\n{{\n\tdesc \"Extra\"\n\taction GiveItem(@item:{item}, 2)\n}}\n"
            );
            let key = insert_quest(project, "r3_insert", &source);
            (key, item, other, npc, map)
        })
    else {
        eprintln!("skipping r3_insert_reference_completion: test data is missing");
        return;
    };
    let doc = open_quest(&mut h, &key);
    let memo = quest_memo(&h, &doc);
    wait_for_thumbs(&mut h);
    let _ = h.render();
    let source = quest_current(&h, &doc);
    let item_name = {
        let open = h.app().open.as_ref().unwrap();
        crate::display::record_name(&open.project, "items", &item_key)
    };
    let word = item_name
        .split_whitespace()
        .find(|word| word.chars().all(|ch| ch.is_alphanumeric()))
        .unwrap_or(item_name.as_str())
        .to_owned();

    // Completion in an item argument matches a word of the display name and inserts the ref.
    let extra_insert = "\nstate Comp\n{\n\tdesc \"Comp\"\n\taction GiveItem()\n}\n".to_owned();
    let source_with_comp = format!("{source}{extra_insert}");
    h.ui()[memo].set_text(source_with_comp.clone());
    h.send(Msg::Quest(QuestMsg::TextChanged {
        doc: doc.clone(),
        text: source_with_comp.clone(),
    }));
    let _ = h.render();
    let call_pos = source_with_comp.find("GiveItem()").unwrap() + "GiveItem(".len();
    let call_char = source_with_comp[..call_pos].chars().count();
    h.focus_widget(memo);
    h.ui()[memo].set_caret(call_char);
    h.type_text(&word);
    let _ = h.render();
    assert!(
        h.ui()[memo].completion_open(),
        "typing a display name word opens item completion"
    );
    let selected = h.ui()[memo].completion_selected().unwrap_or("").to_owned();
    assert!(
        selected == item_name,
        "completion offers the item by display name, got {selected:?}"
    );
    h.press_key(InputKey::Enter, Modifiers::NONE);
    let _ = h.render();
    let after_ref = quest_current(&h, &doc);
    assert!(
        after_ref.contains(&format!("GiveItem(@item:{}", item_key.as_str())),
        "{after_ref}"
    );

    // A call completion inserts its whole template; the call hint follows the field.
    let comp_text = after_ref.replacen("\tdesc \"Comp\"\n", "\tdesc \"Comp\"\n\taction Show\n", 1);
    h.ui()[memo].set_text(comp_text.clone());
    h.send(Msg::Quest(QuestMsg::TextChanged {
        doc: doc.clone(),
        text: comp_text.clone(),
    }));
    let _ = h.render();
    let show_pos = comp_text.find("\taction Show\n").unwrap() + "\taction Show".len();
    let show_char = comp_text[..show_pos].chars().count();
    h.focus_widget(memo);
    h.ui()[memo].set_caret(show_char);
    h.press_key(InputKey::Char(' '), Modifiers::CTRL);
    let _ = h.render();
    assert!(h.ui()[memo].completion_open());
    assert_eq!(
        h.ui()[memo].completion_selected(),
        Some("ShowHint"),
        "action completion offers ShowHint"
    );
    h.press_key(InputKey::Enter, Modifiers::NONE);
    let _ = h.render();
    let with_template = quest_current(&h, &doc);
    assert!(
        with_template.contains("action ShowHint()"),
        "call template inserted: {with_template}"
    );
    assert!(h.ui()[memo].hint_open(), "call hint opens on the template");
    assert_eq!(h.ui()[memo].hint_argument(), Some(0));
    h.type_text("\"Hi\"");
    let _ = h.render();
    assert!(quest_current(&h, &doc).contains("ShowHint(\"Hi\")"));

    // Insert Reference… via its shortcut opens a grouped picker and inserts at the caret.
    let before_insert = quest_current(&h, &doc);
    let end_char = before_insert.chars().count();
    h.focus_widget(memo);
    h.ui()[memo].set_caret(end_char);
    h.press_key(
        InputKey::Char('i'),
        Modifiers {
            ctrl: true,
            shift: true,
            ..Modifiers::NONE
        },
    );
    let _ = h.render();
    let session = h
        .app()
        .quest_pick_session
        .clone()
        .expect("Insert Reference picker opened");
    assert!(
        session.rows.iter().any(|row| row.is_none()),
        "group headings exist"
    );
    let map_row = session
        .rows
        .iter()
        .position(|row| {
            row.as_ref().is_some_and(|choice| {
                choice.kind == eostudio_quest::RefKind::Map && choice.key == map_key
            })
        })
        .expect("map row");
    h.send(Msg::Quest(QuestMsg::Picked(map_row)));
    let _ = h.render();
    let inserted = quest_current(&h, &doc);
    assert!(
        inserted.ends_with(&format!("@map:{}", map_key.as_str())),
        "reference inserted at the caret: {inserted}"
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(
        quest_current(&h, &doc),
        before_insert,
        "insert is one undo step"
    );

    // Side panel: item has two uses; click jumps, double click opens, menu actions work.
    let side_panel = quest_doc_state(&h, &doc).side.panel;
    let mut shown = false;
    for _ in 0..10 {
        let _ = h.render();
        h.run_timers_after(Duration::from_millis(20));
        if h.ui()[side_panel].is_visible() {
            shown = true;
            break;
        }
    }
    assert!(shown, "wide editor shows the uses panel");
    let quest = quest_doc_state(&h, &doc);
    let used_tree = quest.side.used_tree;
    let item_row = quest
        .side
        .records
        .iter()
        .find(|record| record.key == item_key.as_str())
        .expect("item in used panel");
    assert_eq!(item_row.uses, 3);
    let item_node = quest
        .side
        .nodes
        .iter()
        .find_map(|(node, info)| match info {
            crate::quest_doc::side::UsedNode::Record { kind, key, .. }
                if *kind == eostudio_quest::RefKind::Item && key == item_key.as_str() =>
            {
                Some(*node)
            }
            _ => None,
        })
        .expect("item node");
    h.ui()[used_tree].expand(item_node);
    let use_node = quest_doc_state(&h, &doc)
        .side
        .nodes
        .iter()
        .find_map(|(node, info)| match info {
            crate::quest_doc::side::UsedNode::Use { kind, key, .. }
                if *kind == eostudio_quest::RefKind::Item && key == item_key.as_str() =>
            {
                Some((*node, info.clone()))
            }
            _ => None,
        })
        .expect("use node");
    h.send(Msg::Quest(QuestMsg::UsedClick {
        doc: doc.clone(),
        node: use_node.0,
    }));
    let _ = h.render();
    let token = format!("@item:{}", item_key.as_str());
    assert!(h.ui()[memo].selected_text().starts_with(&token));

    // Used panel context menu offers Open, Replace Everywhere and Copy Name.
    let tree_rect = h.widget_rect(used_tree).unwrap();
    h.send(Msg::Quest(QuestMsg::UsedContext {
        doc: doc.clone(),
        node: item_node,
        point: Point::new(tree_rect.x + 30, tree_rect.y + 30),
    }));
    let _ = h.render();
    let menu: Vec<String> = h
        .menu_items()
        .into_iter()
        .map(|(caption, _)| caption.replace('&', ""))
        .collect();
    for expected in ["Open", "Replace Everywhere in This Quest…", "Copy Name"] {
        assert!(
            menu.iter().any(|caption| caption.contains(expected)),
            "used panel menu has {expected}: {menu:?}"
        );
    }
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();
    h.send(Msg::Quest(QuestMsg::UsedAction {
        doc: doc.clone(),
        node: item_node,
        action: crate::msg::UsedRefAction::CopyName,
    }));
    let _ = h.render();
    assert_eq!(h.clipboard(), item_name);

    // Replace Everywhere replaces every use in one undo step.
    let before_replace = quest_current(&h, &doc);
    h.send(Msg::Quest(QuestMsg::UsedAction {
        doc: doc.clone(),
        node: item_node,
        action: crate::msg::UsedRefAction::ReplaceAll,
    }));
    let _ = h.render();
    let session = h
        .app()
        .quest_pick_session
        .clone()
        .expect("replace picker opened");
    let other_row = session
        .rows
        .iter()
        .position(|row| row.as_ref().is_some_and(|choice| choice.key == other_item))
        .expect("other item row");
    h.send(Msg::Quest(QuestMsg::Picked(other_row)));
    let _ = h.render();
    let replaced = quest_current(&h, &doc);
    assert!(!replaced.contains(&token), "old reference gone: {replaced}");
    assert_eq!(
        replaced
            .matches(&format!("@item:{}", other_item.as_str()))
            .count(),
        3,
        "every use replaced"
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(quest_current(&h, &doc), before_replace, "one undo step");

    // Double-clicking a row opens the record; Back returns to the quest.
    let item_node = quest_doc_state(&h, &doc)
        .side
        .nodes
        .iter()
        .find_map(|(node, info)| match info {
            crate::quest_doc::side::UsedNode::Record { kind, key, .. }
                if *kind == eostudio_quest::RefKind::Item && key == item_key.as_str() =>
            {
                Some(*node)
            }
            _ => None,
        })
        .expect("item node after undo");
    h.send(Msg::Quest(QuestMsg::UsedActivate {
        doc: doc.clone(),
        node: item_node,
    }));
    let _ = h.render();
    let dock = h.app().dock;
    let record_doc = DocKey::Record {
        table: "items".to_owned(),
        key: item_key.clone(),
    };
    assert_eq!(
        h.ui()[dock].active_document_id().map(str::to_owned),
        Some(record_doc.panel_id())
    );
    h.send(Msg::View(ViewMsg::MapBack));
    let _ = h.render();
    assert_eq!(
        h.ui()[dock].active_document_id().map(str::to_owned),
        Some(doc.panel_id())
    );

    // The header button hides the panel and the choice is remembered in settings.
    h.send(Msg::Quest(QuestMsg::ToggleSide { doc: doc.clone() }));
    let _ = h.render();
    assert!(!h.ui()[side_panel].is_visible());
    let project_path = h.app().open.as_ref().unwrap().path.clone();
    let settings_key = Settings::project_key(&project_path);
    assert_eq!(
        h.app()
            .settings
            .quest_side_panels
            .get(&settings_key)
            .and_then(|prefs| prefs.visible),
        Some(false)
    );
    h.send(Msg::Quest(QuestMsg::ToggleSide { doc: doc.clone() }));
    let _ = h.render();
    assert!(h.ui()[side_panel].is_visible());
    let _ = (npc_key, map_key);
}

#[test]
fn r3_typing_indent_comments_undo_and_crlf_line_endings() {
    let crlf = "Main\r\n{\r\n\tquestname \"CRLF Quest\"\r\n\tversion 2\r\n}\r\n\r\nstate Begin\r\n{\r\n\tdesc \"Start\"\r\n\taction\r\n}\r\n";
    let Some((mut h, temp, _hooks, _project, (crlf_key, typing_key))) =
        load_fixture("r3-typing", |project| {
            let crlf_key = insert_quest(project, "r3_crlf", crlf);
            let typing = "Main\n{\n\tquestname \"Typing\"\n\tversion 2\n}\n\nstate Begin\n{\n}\n";
            let typing_key = insert_quest(project, "r3_typing", typing);
            (crlf_key, typing_key)
        })
    else {
        eprintln!("skipping r3_typing_indent_comments_undo: test data is missing");
        return;
    };

    // CRLF files stay CRLF through editing and saving.
    let doc = open_quest(&mut h, &crlf_key);
    let memo = quest_memo(&h, &doc);
    assert_eq!(
        quest_doc_state(&h, &doc).line_ending,
        crate::quest_doc::LineEnding::CrLf
    );
    assert!(
        !h.ui()[memo].text().contains('\r'),
        "the editor works on LF text"
    );
    let end_char = h.ui()[memo].text().chars().count();
    h.focus_widget(memo);
    h.ui()[memo].set_caret(end_char);
    h.type_text("// done");
    let _ = h.render();
    assert!(quest_current(&h, &doc).contains("// done"));
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    let path = temp.path.join("project/quests/r3_crlf.oqf");
    let bytes = fs::read(&path).expect("saved CRLF quest");
    let text = String::from_utf8(bytes.clone()).expect("utf8");
    assert!(text.contains("\r\n"), "saved file keeps CRLF");
    assert!(
        !text
            .char_indices()
            .any(|(i, ch)| ch == '\n' && (i == 0 || bytes[i - 1] != b'\r')),
        "no bare LF was written"
    );
    assert!(text.contains("// done"));

    // Typing and Enter indentation plus Ctrl+/ commenting, all one undo step each.
    let doc = open_quest(&mut h, &typing_key);
    let memo = quest_memo(&h, &doc);
    let original = quest_current(&h, &doc);
    h.focus_widget(memo);
    let end_char = h.ui()[memo].text().chars().count();
    h.ui()[memo].set_caret(end_char);
    h.type_text("abc");
    let _ = h.render();
    assert!(quest_current(&h, &doc).ends_with("abc"));
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(
        quest_current(&h, &doc),
        original,
        "undo removes a typed word, not one letter and not the whole document"
    );
    h.send(Msg::Menu(MenuMsg::Redo));
    let _ = h.render();
    assert!(quest_current(&h, &doc).ends_with("abc"));

    // Enter between braces keeps the indent and leaves `}` on its own line.
    let opened = "Main\n{\n}\n";
    h.ui()[memo].set_text(opened);
    h.send(Msg::Quest(QuestMsg::TextChanged {
        doc: doc.clone(),
        text: opened.to_owned(),
    }));
    let _ = h.render();
    let after_brace = opened.find('{').unwrap() + 1;
    let brace_char = opened[..after_brace].chars().count();
    h.focus_widget(memo);
    h.ui()[memo].set_caret(brace_char);
    h.press_key(InputKey::Enter, Modifiers::NONE);
    let _ = h.render();
    let indented = quest_current(&h, &doc);
    assert_eq!(indented, "Main\n{\n\t\n}\n", "auto-indent between braces");

    // Tab indents the line; Ctrl+/ comments it; undo is one step each.
    let body =
        "Main\n{\n\tquestname \"Typing\"\n\tversion 2\n}\n\nstate Begin\n{\n\taction End()\n}\n";
    h.ui()[memo].set_text(body);
    h.send(Msg::Quest(QuestMsg::TextChanged {
        doc: doc.clone(),
        text: body.to_owned(),
    }));
    let _ = h.render();
    let line_start = body.find("\taction End()").unwrap();
    let line_end = line_start + "\taction End()".len();
    let start_char = body[..line_start].chars().count();
    let end_char = body[..line_end].chars().count();
    h.focus_widget(memo);
    h.ui()[memo].select(start_char, end_char);
    h.press_key(InputKey::Char('/'), Modifiers::CTRL);
    let _ = h.render();
    assert!(
        quest_current(&h, &doc).contains("\t// action End()"),
        "Ctrl+/ comments the selected line"
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(
        quest_current(&h, &doc),
        body,
        "comment toggle is one undo step"
    );
}

#[test]
fn r3_duplicate_names_show_what_differs_in_completion_picker_panel_and_hover() {
    let Some((mut h, _temp, _hooks, project, (key, item_key))) = load_fixture_sized(
        "r3-duplicates",
        1920,
        1080,
        |project| {
            let template = project
                .tables
                .get("items")
                .and_then(|records| records.values().next())
                .cloned()
                .expect("an item record");
            let mut first = None;
            for (key_text, level, id) in
                [("ancient_plate_a", 3, 9001), ("ancient_plate_b", 7, 9002)]
            {
                let key = Key::new(key_text).expect("item key");
                let mut record = template.clone();
                record.insert(
                    "name".into(),
                    eostudio_core::record::Value::Str("R3 Test Plate".into()),
                );
                record.insert(
                    "type".into(),
                    eostudio_core::record::Value::Enum("Weapon".into()),
                );
                record.insert(
                    "level_requirement".into(),
                    eostudio_core::record::Value::Int(level),
                );
                project.insert_record("items", key.clone(), record);
                project
                    .lock
                    .insert_if_missing("items", key.clone(), id)
                    .expect("lock duplicate item id");
                if first.is_none() {
                    first = Some(key);
                }
            }
            let item_key = first.expect("first duplicate");
            let source = "Main\n{\n\tquestname \"Duplicates\"\n\tversion 2\n}\n\nstate Begin\n{\n\taction GiveItem(@item:ancient_plate_a, 1)\n\taction End()\n}\n";
            let key = insert_quest(project, "r3_duplicates", source);
            (key, item_key)
        },
    ) else {
        eprintln!("skipping r3_duplicate_names_show_what_differs: test data is missing");
        return;
    };
    let doc = open_quest(&mut h, &key);
    let memo = quest_memo(&h, &doc);
    let source = quest_current(&h, &doc);
    let _ = h.render();

    // Completion: equal names carry their differing level, and no row repeats the kind word
    // when every row is an item.
    let data = {
        let quest = quest_doc_state(&h, &doc);
        (quest.data.clone(), quest.memo)
    };
    let _ = data.1;
    let completion = crate::quest_doc::completion_source(key.clone(), Dialect::Original, data.0);
    let text =
        "Main\n{\n\tquestname \"D\"\n\tversion 2\n}\nstate Begin\n{\n\taction GiveItem(@item:";
    let context = bevel::CompletionContext {
        text,
        caret: text.chars().count(),
        prefix: "",
        receiver: None,
        trigger: bevel::CompletionTrigger::Explicit,
    };
    let items = completion(&context);
    let plates: Vec<_> = items
        .iter()
        .filter(|item| item.text == "R3 Test Plate")
        .collect();
    assert_eq!(plates.len(), 2, "both duplicate items complete by name");
    let mut details: Vec<_> = plates
        .iter()
        .filter_map(|item| item.detail.clone())
        .collect();
    details.sort();
    assert_eq!(
        details,
        ["Level 3".to_owned(), "Level 7".to_owned()],
        "equal completion names show what differs"
    );
    assert!(
        items
            .iter()
            .all(|item| item.detail.as_deref() != Some("Item")),
        "the kind word is not repeated on every completion row"
    );
    assert!(
        items
            .iter()
            .filter(|item| item.text != "R3 Test Plate")
            .any(|item| item.detail.is_none()),
        "unique names leave the detail column empty"
    );

    // Picker rows use the same duplicate details and no raw keys.
    let entries = crate::editor::ref_field::build_picker_rows(&project, "items", None).0;
    let plate_entries: Vec<_> = entries
        .iter()
        .filter(|entry| entry.label == "R3 Test Plate")
        .collect();
    assert_eq!(plate_entries.len(), 2);
    let mut picker_details: Vec<_> = plate_entries
        .iter()
        .filter_map(|entry| entry.detail.clone())
        .collect();
    picker_details.sort();
    assert_eq!(picker_details, ["Level 3".to_owned(), "Level 7".to_owned()]);
    let mut label_counts: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    for entry in entries.iter().filter(|entry| entry.key.is_some()) {
        *label_counts.entry(entry.label.as_str()).or_default() += 1;
    }
    for entry in entries
        .iter()
        .filter(|entry| entry.key.is_some() && label_counts[entry.label.as_str()] == 1)
    {
        let key = entry.key.as_ref().expect("unique entry key");
        let Some(detail) = entry.detail.as_deref() else {
            continue;
        };
        assert!(
            !detail.contains(key.as_str()) && !detail.eq_ignore_ascii_case(key.as_str()),
            "unique picker detail is never the raw key: {detail:?} for {key}"
        );
        for part in detail.split(" \u{00b7} ") {
            let level = part
                .strip_prefix("Level ")
                .is_some_and(|number| number.parse::<i64>().is_ok());
            let price = part.starts_with(|ch: char| ch.is_ascii_digit())
                && (part.ends_with("gold") || part.chars().all(|ch| ch.is_ascii_digit()));
            let type_name = !part.is_empty() && !part.contains('_') && !part.contains('.');
            assert!(
                level || price || type_name,
                "unique picker detail is type, level, price or empty: {detail:?}"
            );
        }
    }

    // Side panel caption says what differs.
    let side_panel = quest_doc_state(&h, &doc).side.panel;
    let mut shown = false;
    for _ in 0..10 {
        let _ = h.render();
        h.run_timers_after(Duration::from_millis(20));
        if h.ui()[side_panel].is_visible() {
            shown = true;
            break;
        }
    }
    assert!(shown, "side panel is visible at 1920");
    let used_tree = quest_doc_state(&h, &doc).side.used_tree;
    let record_node = quest_doc_state(&h, &doc)
        .side
        .nodes
        .iter()
        .find_map(|(node, info)| match info {
            crate::quest_doc::side::UsedNode::Record { kind, key, .. }
                if *kind == eostudio_quest::RefKind::Item && key == item_key.as_str() =>
            {
                Some(*node)
            }
            _ => None,
        })
        .expect("duplicate item in side panel");
    let caption = h.ui()[used_tree]
        .caption(record_node)
        .unwrap_or("")
        .to_owned();
    assert!(
        caption.contains("R3 Test Plate") && caption.contains("Level 3"),
        "side panel names the duplicate's differing fact: {caption:?}"
    );

    // Hover card names the record and what differs.
    let token = "@item:ancient_plate_a";
    let center = chip_center(&mut h, memo, &source, token);
    h.ui().set_tooltip_options(TooltipOptions {
        initial: Duration::ZERO,
        reshow: Duration::ZERO,
        autopop: Duration::ZERO,
        max_width: 0,
    });
    h.pointer_move(center);
    h.fire_due_timers();
    let card = h.ui().tooltip_text().unwrap_or("").to_owned();
    assert!(
        card.contains("R3 Test Plate") && card.contains("Level 3"),
        "hover card shows the duplicate detail: {card}"
    );
    h.pointer_leave();
    let _ = h.render();
}

#[test]
fn r3_quest_references_have_chip_picker_panel_group_completion_and_hover() {
    let Some((mut h, _temp, _hooks, _project, (key, helper_key))) = load_fixture_sized(
        "r3-quest-ref",
        1920,
        1080,
        |project| {
            let helper_key = Key::new("r3_helper").expect("helper key");
            let helper_source = "Main\n{\n\tquestname \"Helper Quest\"\n\tversion 2\n}\n\nstate Begin\n{\n\tdesc \"Help\"\n\taction End()\n}\n";
            insert_quest(project, "r3_helper", helper_source);
            project
                .lock
                .insert_if_missing("quests", helper_key.clone(), 9100)
                .expect("lock helper quest");
            let source = "Main\n{\n\tquestname \"Caller Quest\"\n\tversion 2\n}\n\nstate Begin\n{\n\taction StartQuest(@quest:r3_helper)\n\taction End()\n}\n";
            let key = insert_quest(project, "r3_caller", source);
            (key, helper_key)
        },
    ) else {
        eprintln!(
            "skipping r3_quest_references_have_chip_picker_panel_group_completion_and_hover: test data is missing"
        );
        return;
    };
    let doc = open_quest(&mut h, &key);
    let memo = quest_memo(&h, &doc);
    let source = quest_current(&h, &doc);
    let _ = h.render();
    let token = "@quest:r3_helper";
    let chips = h.ui()[memo].chips();
    let byte = source.find(token).expect("quest token in source");
    let line = source[..byte].matches('\n').count();
    let line_start = source[..byte].rfind('\n').map_or(0, |index| index + 1);
    let start_col = source[line_start..byte].chars().count();
    let end_col = start_col + token.chars().count();
    let chip = chips
        .iter()
        .find(|chip| chip.label.as_deref() == Some("Helper Quest"))
        .expect("quest reference has a chip with the quest's display name");
    assert_eq!(
        chip.range,
        (line, start_col, end_col),
        "chip covers the @quest token"
    );
    let refs = quest_doc_state(&h, &doc).chip_refs.clone();
    assert!(
        refs.iter()
            .any(|r| r.kind == eostudio_quest::RefKind::Quest && r.key == helper_key.as_str()),
        "quest reference metadata is present: {refs:?}"
    );
    let center = chip_center(&mut h, memo, &source, token);

    // Hover card is the quest's record card.
    h.ui().set_tooltip_options(TooltipOptions {
        initial: Duration::ZERO,
        reshow: Duration::ZERO,
        autopop: Duration::ZERO,
        max_width: 0,
    });
    h.pointer_move(center);
    h.fire_due_timers();
    let card = h.ui().tooltip_text().unwrap_or("").to_owned();
    assert!(
        card.contains("Helper Quest"),
        "quest chip hover shows the quest card: {card}"
    );
    h.pointer_leave();

    // Chip menu names the quest.
    h.right_click(center);
    let _ = h.render();
    let captions: Vec<String> = h
        .menu_items()
        .into_iter()
        .map(|(caption, _)| caption.replace('&', ""))
        .collect();
    assert!(
        captions
            .iter()
            .any(|caption| caption == "Open 'Helper Quest'"),
        "quest chip menu names the quest: {captions:?}"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();

    // Chip picker lists quests and selects the referenced quest.
    h.double_click(center);
    let _ = h.render();
    let session = h
        .app()
        .quest_pick_session
        .clone()
        .expect("quest picker opened from a @quest chip");
    let row = session
        .rows
        .iter()
        .position(|row| {
            row.as_ref().is_some_and(|choice| {
                choice.kind == eostudio_quest::RefKind::Quest && choice.key == helper_key
            })
        })
        .expect("helper quest row");
    let pick = h.app().quest_pick;
    assert_eq!(h.ui()[pick].selected(), Some(row));
    h.send(Msg::Quest(QuestMsg::PickCancelled));
    let _ = h.render();

    // Side panel has a Quests group with the quest's display name.
    let side_panel = quest_doc_state(&h, &doc).side.panel;
    for _ in 0..10 {
        let _ = h.render();
        h.run_timers_after(Duration::from_millis(20));
        if h.ui()[side_panel].is_visible() {
            break;
        }
    }
    let used_tree = quest_doc_state(&h, &doc).side.used_tree;
    let (group, has_record) = {
        let side = &quest_doc_state(&h, &doc).side;
        let group = side
            .nodes
            .iter()
            .find_map(|(node, info)| {
                matches!(
                    info,
                    crate::quest_doc::side::UsedNode::Group(eostudio_quest::RefKind::Quest)
                )
                .then_some(*node)
            })
            .expect("Quests group in the side panel");
        let has_record = side.nodes.values().any(|info| {
            matches!(
                info,
                crate::quest_doc::side::UsedNode::Record { kind, key, display, .. }
                    if *kind == eostudio_quest::RefKind::Quest
                        && key == helper_key.as_str()
                        && display == "Helper Quest"
            )
        });
        (group, has_record)
    };
    assert_eq!(
        h.ui()[used_tree].caption(group),
        Some("Quests"),
        "quest references are grouped under Quests"
    );
    assert!(
        has_record,
        "quest record appears in the Used in This Quest tree"
    );

    // Completion offers the quest by display name.
    let data = quest_doc_state(&h, &doc).data.clone();
    let completion = crate::quest_doc::completion_source(key.clone(), Dialect::Original, data);
    let text =
        "Main\n{\n\tquestname \"C\"\n\tversion 2\n}\nstate Begin\n{\n\taction StartQuest(@quest:";
    let context = bevel::CompletionContext {
        text,
        caret: text.chars().count(),
        prefix: "",
        receiver: None,
        trigger: bevel::CompletionTrigger::Explicit,
    };
    let items = completion(&context);
    let quest_item = items
        .iter()
        .find(|item| item.text == "Helper Quest")
        .unwrap_or_else(|| panic!("quest completion row missing: {items:?}"));
    assert_eq!(quest_item.insert.as_deref(), Some(token));
    assert!(quest_item.image.is_some(), "quest completion has an icon");
    assert_eq!(
        quest_item.detail, None,
        "single-kind rows omit the kind word"
    );
}

#[test]
fn r3_new_quest_templates_and_dialog() {
    let Some((mut h, _temp, _hooks, project, (item_key, npc_key, npc_name, item_name))) =
        load_fixture("r3-new-quest", |project| {
            let item = first_key(project, "items");
            let npc = project
                .tables
                .get("npcs")
                .and_then(|records| {
                    let mut keys: Vec<_> = records.keys().cloned().collect();
                    keys.sort_by(|a, b| a.as_str().cmp(b.as_str()));
                    keys.into_iter().find(|key| {
                        eostudio_core::quest::npc_behavior_number(project, key).is_some()
                    })
                })
                .expect("a quest NPC");
            let npc_name = crate::display::record_name(project, "npcs", &npc);
            let item_name = crate::display::record_name(project, "items", &item);
            (item, npc, npc_name, item_name)
        })
    else {
        eprintln!("skipping r3_new_quest_templates_and_dialog: test data is missing");
        return;
    };
    // Every starting point validates cleanly in both dialects.
    for dialect in [Dialect::Original, Dialect::EoPlus] {
        for point in crate::quest_doc::new_quest::QuestStartingPoint::ALL {
            let input = crate::quest_doc::new_quest::TemplateInput {
                title: format!("{} test", point.label()),
                npc: Some(npc_key.clone()),
                npc_label: npc_name.clone(),
                item: Some(item_key.clone()),
                item_label: item_name.clone(),
                amount: 3,
            };
            let source = crate::quest_doc::new_quest::template(dialect, point, &input);
            let parsed = eostudio_quest::parse(&source, dialect);
            let env = project.quest_env();
            let analysis = eostudio_quest::analyze_parsed(
                parsed,
                eostudio_quest::QuestEnv::catalog(&env),
                Some(&env),
            );
            assert!(
                analysis.diagnostics.is_empty(),
                "{} in {:?} has diagnostics: {:#?}\n{source}",
                point.label(),
                dialect,
                analysis.diagnostics
            );
            let state_section = |name: &str| -> String {
                let name = if dialect == Dialect::EoPlus {
                    name.to_ascii_lowercase()
                } else {
                    name.to_owned()
                };
                let marker = format!("state {name}\n");
                let start = source.find(&marker).unwrap_or_else(|| {
                    panic!("{} in {:?} lacks {marker:?}", point.label(), dialect)
                });
                let body = &source[start + marker.len()..];
                let end = body.find("\n}\n").unwrap_or(body.len() - 2);
                body[..end].to_owned()
            };
            // A state with dialogue text must wait for the player to talk in that state; it
            // must not also run End or RemoveItem when the state is entered.
            let mut section = String::new();
            for line in source.split_inclusive('\n') {
                if line.starts_with("state ") {
                    section.clear();
                    section.push_str(line);
                } else {
                    section.push_str(line);
                }
                if line.starts_with('}') && section.contains("AddNpcText") {
                    assert!(
                        !section.contains("action End()") && !section.contains("action RemoveItem"),
                        "{} in {:?} puts dialog in a state that ends at once:\n{section}",
                        point.label(),
                        dialect
                    );
                    assert!(
                        section.contains("TalkedToNpc") || section.contains("InputNpc"),
                        "{} in {:?} dialog state has no talk rule:\n{section}",
                        point.label(),
                        dialect
                    );
                }
            }
            if point == crate::quest_doc::new_quest::QuestStartingPoint::Deliver {
                let begin = state_section("Begin");
                assert!(
                    begin.contains("AddNpcText") && begin.contains("AddNpcInput"),
                    "Deliver talks to the giver first: {begin}"
                );
                assert!(
                    begin.contains("TalkedToNpc") && begin.contains("InputNpc"),
                    "Deliver accepts from either OK or a link: {begin}"
                );
                assert!(!begin.contains("GotItems"), "begin does not need the items");
                let collect = state_section("Collect");
                assert!(
                    collect.contains("GotItems(")
                        && !collect.contains("action End()")
                        && !collect.contains("RemoveItem"),
                    "Collect waits for the items and does not hand them in yet: {collect}"
                );
                let deliver = state_section("Deliver");
                assert!(
                    deliver.contains("AddNpcText")
                        && deliver.contains("TalkedToNpc")
                        && !deliver.contains("action End()")
                        && !deliver.contains("RemoveItem"),
                    "Deliver shows thanks only when talking to the NPC again: {deliver}"
                );
                let done = state_section("Done");
                assert!(
                    done.contains("RemoveItem(")
                        && done.contains("action End()")
                        && !done.contains("AddNpcText"),
                    "Done gives the items and ends after the thanks was read: {done}"
                );
            }
        }
    }

    // The dialog asks for title, starting point and the needed records.
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::New,
        node_key: "table:quests".to_owned(),
    }));
    let _ = h.render();
    let dialog = h.app().new_quest_dialog.as_ref().expect("dialog open");
    let title_edit = dialog.title_edit;
    let validation = dialog.validation;
    let ok = dialog.ok;
    let cancel = dialog.cancel;
    let form = dialog.form;
    let blank_height = h.form_rect(form).expect("form rect").height;
    assert!(h.has_focus(title_edit), "title starts focused");
    assert_eq!(
        h.ui()[title_edit].selection(),
        (0, "New Quest".chars().count()),
        "the default title is selected so typing replaces it"
    );
    let validation_rect = h.widget_rect(validation).expect("validation visible");
    let ok_rect = h.widget_rect(ok).expect("OK visible");
    assert!(ok_rect.y > validation_rect.y);
    let form_rect = h.form_rect(form).expect("form rect");
    assert!(
        form_rect.bottom() - ok_rect.bottom() <= 40,
        "Blank dialog has no empty gap under its fields: form {form_rect:?}, OK {ok_rect:?}"
    );
    let _ = cancel;
    h.send(Msg::Tree(TreeMsg::NewQuestTemplate(
        crate::quest_doc::new_quest::QuestStartingPoint::Talk.index(),
    )));
    let _ = h.render();
    let dialog = h.app().new_quest_dialog.as_ref().unwrap();
    let talk_height = h.form_rect(dialog.form).unwrap().height;
    assert!(
        talk_height > blank_height,
        "dialog height follows visible fields: blank {blank_height}, talk {talk_height}"
    );
    let message = h.ui()[validation].caption().to_owned();
    assert!(
        message.contains("Choose the NPC who gives the quest."),
        "plain New Quest NPC message: {message}"
    );
    assert!(
        message.contains("quest number"),
        "the kept NPC filter explains itself: {message}"
    );
    h.send(Msg::Tree(TreeMsg::NewQuestPick(0)));
    let _ = h.render();
    let choices = h
        .app()
        .new_quest_dialog
        .as_ref()
        .unwrap()
        .pick_choices
        .clone();
    assert!(!choices.is_empty(), "the quest NPC picker lists NPCs");
    assert!(
        choices
            .iter()
            .all(|(key, _)| eostudio_core::quest::npc_behavior_number(&project, key).is_some()),
        "the picker lists NPCs with a quest number"
    );
    h.send(Msg::Tree(TreeMsg::NewQuestPickCancelled));
    let _ = h.render();

    h.send(Msg::Tree(TreeMsg::NewQuestDialect(1)));
    h.send(Msg::Tree(TreeMsg::NewQuestTitle("Rat Hunt".to_owned())));
    h.send(Msg::Tree(TreeMsg::NewQuestTemplate(
        crate::quest_doc::new_quest::QuestStartingPoint::Kill.index(),
    )));
    let _ = h.render();
    let dialog = h.app().new_quest_dialog.as_ref().unwrap();
    let ok = dialog.ok;
    assert!(!h.ui()[ok].is_enabled(), "OK waits for the NPC");
    h.send(Msg::Tree(TreeMsg::NewQuestPick(0)));
    let _ = h.render();
    let choices = h
        .app()
        .new_quest_dialog
        .as_ref()
        .unwrap()
        .pick_choices
        .clone();
    assert!(!choices.is_empty(), "the NPC picker lists NPCs");
    h.send(Msg::Tree(TreeMsg::NewQuestPicked(0)));
    h.send(Msg::Tree(TreeMsg::NewQuestAmount("4".to_owned())));
    let _ = h.render();
    assert!(h.ui()[ok].is_enabled(), "OK enabled once the NPC is chosen");
    let ok = h.app().new_quest_dialog.as_ref().unwrap().ok;
    h.click_widget(ok);
    let _ = h.render();
    let (key, source) = {
        let open = h.app().open.as_ref().expect("open project");
        let key = Key::new("rat_hunt").expect("key");
        let source = open.project.quests.get(&key).cloned().expect("new quest");
        (key, source)
    };
    assert_eq!(source.dialect, QuestDialect::EoPlus);
    assert!(
        source.text.contains("questname \"Rat Hunt\""),
        "{}",
        source.text
    );
    assert!(source.text.contains("KilledNpcs("), "{}", source.text);
    let env = h.app().open.as_ref().unwrap().project.quest_env();
    let parsed = eostudio_quest::parse(&source.text, Dialect::EoPlus);
    let analysis =
        eostudio_quest::analyze_parsed(parsed, eostudio_quest::QuestEnv::catalog(&env), Some(&env));
    assert!(
        analysis.diagnostics.is_empty(),
        "created quest has no errors: {:#?}",
        analysis.diagnostics
    );
    assert!(
        h.app()
            .documents
            .iter()
            .any(|document| document.key == DocKey::Quest(key.clone()))
    );
}

#[test]
fn r3_new_quest_dialog_focuses_selects_title_and_enter_confirms() {
    let Some((mut h, _temp, _hooks, _project, ())) = load_fixture("r3-new-quest-enter", |_| ())
    else {
        eprintln!(
            "skipping r3_new_quest_dialog_focuses_selects_title_and_enter_confirms: test data is missing"
        );
        return;
    };
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::New,
        node_key: "table:quests".to_owned(),
    }));
    let _ = h.render();
    let (title_edit, form) = {
        let dialog = h.app().new_quest_dialog.as_ref().expect("New Quest dialog");
        (dialog.title_edit, dialog.form)
    };
    assert!(h.has_focus(title_edit), "the title box starts focused");
    assert_eq!(
        h.ui()[title_edit].selection(),
        (0, "New Quest".chars().count()),
        "the default title is selected"
    );
    // Typing replaces the selected title, the way the focused selection implies.
    h.type_text("Enter Quest");
    let _ = h.render();
    assert_eq!(h.ui()[title_edit].text(), "Enter Quest");
    assert_eq!(
        h.app()
            .new_quest_dialog
            .as_ref()
            .map(|dialog| dialog.title.clone()),
        Some("Enter Quest".to_owned())
    );
    // Enter in the title box clicks the default OK button.
    h.press_key(InputKey::Enter, Modifiers::NONE);
    let _ = h.render();
    assert!(
        h.app().new_quest_dialog.is_none(),
        "Enter closes the dialog instead of leaving it open"
    );
    let _ = form;
    let created = h
        .app()
        .open
        .as_ref()
        .expect("project open")
        .project
        .quests
        .values()
        .find(|source| source.text.contains("questname \"Enter Quest\""))
        .cloned();
    assert!(
        created.is_some(),
        "Enter on the default OK button creates the quest"
    );
}

#[test]
fn r3_graph_click_links_and_minus_hint() {
    let Some((mut h, _temp, _hooks, _project, (key, npc_key, npc_name))) =
        load_fixture("r3-graph-links", |project| {
            let npc = project
                .tables
                .get("npcs")
                .and_then(|records| {
                    let mut keys: Vec<_> = records.keys().cloned().collect();
                    keys.sort_by(|a, b| a.as_str().cmp(b.as_str()));
                    keys.into_iter().find(|key| {
                        eostudio_core::quest::npc_behavior_number(project, key).is_some()
                    })
                })
                .expect("a quest NPC");
            let npc_name = crate::display::record_name(project, "npcs", &npc);
            let source = format!(
                "Main\n{{\n\tquestname \"Graph Links\"\n\tversion 2\n}}\n\n\
state Begin\n{{\n\tdesc \"Start\"\n\trule TalkedToNpc(@npc:{npc}) goto Next\n}}\n\n\
state Next\n{{\n\tdesc \"Done\"\n\taction End()\n}}\n"
            );
            let key = insert_quest(project, "r3_graph_links", &source);
            (key, npc, npc_name)
        })
    else {
        eprintln!("skipping r3_graph_click_links: test data is missing");
        return;
    };
    let doc = open_quest(&mut h, &key);
    // Switch to the graph tab first so the canvas is laid out.
    h.send(Msg::Quest(QuestMsg::TabSelected {
        doc: doc.clone(),
        index: 1,
    }));
    wait_graph_ready(&mut h, &doc);
    // The graph hint uses the real middle dot and minus sign, and its zoom controls use
    // the same icon buttons as the map editor.
    let hint_labels: Vec<String> = h
        .widgets::<Label>()
        .into_iter()
        .map(|label| h.ui()[label].caption().to_owned())
        .filter(|caption| caption.contains("Drag to move"))
        .collect();
    assert!(
        hint_labels.iter().any(|caption| {
            caption == "Read-only overview \u{00b7} Drag to move, + and \u{2212} to zoom"
        }),
        "graph hint text: {hint_labels:?}"
    );
    let buttons: Vec<(String, String)> = h
        .widgets::<bevel::Button<Msg>>()
        .into_iter()
        .map(|button| {
            (
                h.ui()[button].caption().to_owned(),
                h.ui()[button].hint_text().to_owned(),
            )
        })
        .collect();
    for expected in ["Zoom out", "Zoom in", "Fit the state graph"] {
        assert!(
            buttons.iter().any(|(caption, hint)| caption.is_empty()
                && hint
                    .to_ascii_lowercase()
                    .contains(&expected.to_ascii_lowercase())),
            "graph zoom icon button '{expected}': {buttons:?}"
        );
    }

    // Switch to the graph tab; its label has a link to the NPC.
    let tab = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.quest.as_ref())
        .map(|quest| (quest.pages, quest.graph_canvas))
        .expect("quest open");
    h.send(Msg::Quest(QuestMsg::TabSelected {
        doc: doc.clone(),
        index: 1,
    }));
    wait_graph_ready(&mut h, &doc);
    let links = quest_doc_state(&h, &doc).graph_links.clone();
    let link = links
        .iter()
        .find(|link| link.kind == eostudio_quest::RefKind::Npc && link.key == npc_key.as_str())
        .unwrap_or_else(|| panic!("NPC link in graph labels: {links:?}"));
    let canvas_rect = h.widget_rect(tab.1).expect("graph canvas visible");
    let point = Point::new(
        canvas_rect.x + link.rect.x + link.rect.width / 2,
        canvas_rect.y + link.rect.y + link.rect.height / 2,
    );
    // Hover shows facts, Ctrl+click opens the record, Back returns to the graph.
    h.ui().set_tooltip_options(TooltipOptions {
        initial: Duration::ZERO,
        reshow: Duration::ZERO,
        autopop: Duration::ZERO,
        max_width: 0,
    });
    h.pointer_move(Point::new(point.x + 1, point.y));
    h.pointer_move(point);
    h.fire_due_timers();
    assert_eq!(h.ui().tooltip_text(), None, "the graph has no tooltip");
    let tip = h.app().status_hint.clone().unwrap_or_default();
    assert!(tip.contains(&npc_name), "graph link status text: {tip}");
    h.hold(Modifiers::CTRL);
    h.click(point);
    h.hold(Modifiers::NONE);
    let _ = h.render();
    let dock = h.app().dock;
    let record_doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: npc_key.clone(),
    };
    assert_eq!(
        h.ui()[dock].active_document_id().map(str::to_owned),
        Some(record_doc.panel_id()),
        "Ctrl+click on a graph label link opens the record"
    );
    h.send(Msg::View(ViewMsg::MapBack));
    let _ = h.render();
    assert_eq!(
        h.ui()[dock].active_document_id().map(str::to_owned),
        Some(doc.panel_id())
    );
    h.send(Msg::Quest(QuestMsg::TabSelected {
        doc: doc.clone(),
        index: 1,
    }));
    wait_graph_ready(&mut h, &doc);
    let canvas_rect = h.widget_rect(tab.1).expect("graph canvas visible again");
    let links = quest_doc_state(&h, &doc).graph_links.clone();
    let link = links
        .iter()
        .find(|link| link.kind == eostudio_quest::RefKind::Npc && link.key == npc_key.as_str())
        .expect("link after back");
    let point = Point::new(
        canvas_rect.x + link.rect.x + link.rect.width / 2,
        canvas_rect.y + link.rect.y + link.rect.height / 2,
    );
    // Double-click opens the change picker.
    h.double_click(point);
    let _ = h.render();
    assert!(
        h.app().quest_pick_session.is_some(),
        "double-click on a graph label link opens the picker"
    );
    h.send(Msg::Quest(QuestMsg::PickCancelled));
    let _ = h.render();

    // Clicking a state shows it in the text (switches to the Source tab and selects it).
    h.send(Msg::Quest(QuestMsg::TabSelected {
        doc: doc.clone(),
        index: 1,
    }));
    wait_graph_ready(&mut h, &doc);
    let (node_rect, pan, zoom) = {
        let quest = quest_doc_state(&h, &doc);
        let node = &quest.graph.nodes[0];
        (
            (node.x, node.y, node.width, node.height),
            quest.graph_pan,
            quest.graph_zoom,
        )
    };
    let node_point = Point::new(
        canvas_rect.x + (pan.0 + (node_rect.0 + node_rect.2 / 2.0) * zoom) as i32,
        canvas_rect.y + (pan.1 + (node_rect.1 + node_rect.3 / 2.0) * zoom) as i32,
    );
    h.click(node_point);
    let _ = h.render();
    let (active_tab, memo_handle, current) = {
        let quest = quest_doc_state(&h, &doc);
        (quest.active_tab, quest.memo, quest.current.clone())
    };
    assert_eq!(active_tab, 0, "clicking a state shows the text tab");
    let definition = current.find("state Begin").expect("Begin definition") + "state ".len();
    let expected_char = current[..definition].chars().count();
    assert_eq!(
        h.ui()[memo_handle].selection().0,
        expected_char,
        "the clicked state is selected in the text"
    );
    // Double-clicking a state also goes to it in the text.
    h.send(Msg::Quest(QuestMsg::TabSelected {
        doc: doc.clone(),
        index: 1,
    }));
    wait_graph_ready(&mut h, &doc);
    let canvas_rect = h.widget_rect(tab.1).expect("graph canvas visible");
    let (node_rect, pan, zoom) = {
        let quest = quest_doc_state(&h, &doc);
        let node = &quest.graph.nodes[1];
        (
            (node.x, node.y, node.width, node.height),
            quest.graph_pan,
            quest.graph_zoom,
        )
    };
    let node_point = Point::new(
        canvas_rect.x + (pan.0 + (node_rect.0 + node_rect.2 / 2.0) * zoom) as i32,
        canvas_rect.y + (pan.1 + (node_rect.1 + node_rect.3 / 2.0) * zoom) as i32,
    );
    let local = Point::new(node_point.x - canvas_rect.x, node_point.y - canvas_rect.y);
    for kind in [
        MouseKind::Down(MouseButton::Left),
        MouseKind::Up(MouseButton::Left),
    ] {
        h.send(Msg::Quest(QuestMsg::GraphMouse {
            doc: doc.clone(),
            event: MouseEvent {
                kind,
                position: local,
                buttons: MouseButtons::default(),
                modifiers: Modifiers::NONE,
                clicks: 2,
            },
        }));
    }
    let _ = h.render();
    let (active_tab, memo_handle, current) = {
        let quest = quest_doc_state(&h, &doc);
        (quest.active_tab, quest.memo, quest.current.clone())
    };
    assert_eq!(active_tab, 0, "double-clicking a state goes to the text");
    let _ = current;
    assert_eq!(h.ui()[memo_handle].selected_text(), "Next");
    let _ = tab;
}

#[test]
fn r3_long_real_quest_screenshots_at_both_sizes() {
    for (width, height) in [(1024u32, 768u32), (1920, 1080)] {
        let Some((mut h, _temp, _hooks, project, ())) =
            load_fixture_sized(&format!("r3-long-{width}"), width, height, |_| ())
        else {
            eprintln!(
                "skipping r3_long_real_quest_screenshots_at_both_sizes: test data is missing"
            );
            continue;
        };
        let long_key = project
            .quests
            .iter()
            .filter_map(|(key, source)| {
                let dialect = match source.dialect {
                    QuestDialect::Original => Dialect::Original,
                    QuestDialect::EoPlus => Dialect::EoPlus,
                };
                let parsed = eostudio_quest::parse(&source.text, dialect);
                let states = parsed.ast.states.len();
                (states >= 10).then_some((states, key.clone()))
            })
            .max_by_key(|(states, _)| *states)
            .map(|(_, key)| key);
        let Some(long_key) = long_key else {
            eprintln!(
                "skipping r3_long_real_quest_screenshots_at_both_sizes: no quest with 10+ states"
            );
            continue;
        };
        let doc = open_quest(&mut h, &long_key);
        let memo = quest_memo(&h, &doc);
        let _ = h.render();
        let side_panel = quest_doc_state(&h, &doc).side.panel;
        for _ in 0..8 {
            let _ = h.render();
            h.run_timers_after(Duration::from_millis(20));
        }
        if !h.ui()[side_panel].is_visible() {
            h.send(Msg::Quest(QuestMsg::ToggleSide { doc: doc.clone() }));
            for _ in 0..4 {
                let _ = h.render();
                h.run_timers_after(Duration::from_millis(20));
            }
        }
        let target_byte = quest_doc_state(&h, &doc)
            .analysis
            .ast()
            .states
            .get(5)
            .map(|state| state.name_span.start)
            .unwrap_or(0);
        h.focus_widget(memo);
        h.ui()[memo].set_caret_byte(target_byte);
        let caret = h.ui()[memo].caret();
        h.send(Msg::Quest(QuestMsg::CaretMoved {
            doc: doc.clone(),
            caret,
        }));
        let _ = h.render();
        assert!(
            h.ui()[side_panel].is_visible(),
            "side panel is shown for the long quest screenshot"
        );
        save_app_screenshot(&mut h, &format!("r3-quest-long-{width}x{height}.png"));
    }
}

#[test]
fn r3_quest_screenshots_at_both_sizes() {
    for (width, height) in [(1024u32, 768u32), (1920, 1080)] {
        let Some((mut h, _temp, _hooks, _project, (key, item_key, npc_key, map_key, known_id))) =
            load_fixture_sized(&format!("r3-shots-{width}"), width, height, |project| {
                let item = first_key(project, "items");
                let other = project
                    .tables
                    .get("items")
                    .and_then(|records| records.keys().find(|key| *key != &item))
                    .cloned()
                    .unwrap_or_else(|| item.clone());
                let npc = project
                    .tables
                    .get("npcs")
                    .and_then(|records| {
                        let mut keys: Vec<_> = records.keys().cloned().collect();
                        keys.sort_by(|a, b| a.as_str().cmp(b.as_str()));
                        keys.into_iter().find(|key| {
                            eostudio_core::quest::npc_behavior_number(project, key).is_some()
                        })
                    })
                    .expect("a quest NPC");
                let map = project.map_documents.keys().next().cloned().expect("a map");
                let known_id = project
                    .lock
                    .table("items")
                    .and_then(|lock| lock.id_of(&item))
                    .expect("item id");
                let source = format!(
                    "Main\n{{\n\tquestname \"Screenshot Quest\"\n\tversion 2\n}}\n\n\
state Begin\n{{\n\tdesc \"Talk to the keeper\"\n\taction AddNpcText(@npc:{npc}, \"Hello there, traveler.\")\n\taction GiveItem(@item:{item}, 2)\n\taction GiveItem({known_id}, 1)\n\taction SetMap(@map:{map}, 5, 6)\n\trule InputNpc(1) goto Talk\n\trule KilledNpcs(@npc:{npc}, 2) goto Done\n}}\n\n\
state Talk\n{{\n\tdesc \"More errands\"\n\taction GiveItem(@item:{other}, 1)\n\trule InputNpc(2) goto Done\n}}\n\n\
state Done\n{{\n\tdesc \"All done\"\n\taction End()\n}}\n"
                );
                let key = insert_quest(project, "r3_shots", &source);
                (key, item, npc, map, known_id)
            })
        else {
            eprintln!("skipping r3_quest_screenshots_at_both_sizes: test data is missing");
            continue;
        };
        let doc = open_quest(&mut h, &key);
        let memo = quest_memo(&h, &doc);
        wait_for_thumbs(&mut h);
        let _ = h.render();
        // Open the references panel at narrow widths so both layouts are reviewed.
        let side_panel = quest_doc_state(&h, &doc).side.panel;
        for _ in 0..8 {
            let _ = h.render();
            h.run_timers_after(Duration::from_millis(20));
            if h.ui()[side_panel].is_visible() {
                break;
            }
        }
        if width < 1100 {
            assert!(
                !h.ui()[side_panel].is_visible(),
                "narrow editor keeps the references panel closed by default"
            );
        } else {
            assert!(
                h.ui()[side_panel].is_visible(),
                "wide editor opens the references panel by default"
            );
        }
        if !h.ui()[side_panel].is_visible() {
            h.send(Msg::Quest(QuestMsg::ToggleSide { doc: doc.clone() }));
        }
        for _ in 0..5 {
            let _ = h.render();
            h.run_timers_after(Duration::from_millis(20));
        }
        assert!(
            h.ui()[side_panel].is_visible(),
            "references panel shown for screenshot"
        );
        let source = quest_current(&h, &doc);
        // Put the caret in the second state so the states list marks it.
        let talk_byte = source.find("state Talk").unwrap() + "state ".len();
        h.focus_widget(memo);
        h.ui()[memo].set_caret_byte(talk_byte);
        let caret = h.ui()[memo].caret();
        h.send(Msg::Quest(QuestMsg::CaretMoved {
            doc: doc.clone(),
            caret,
        }));
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("r3-quest-text-panel-{width}x{height}.png"));

        // Picker from a chip.
        let token = format!("@item:{}", item_key.as_str());
        let center = chip_center(&mut h, memo, &source, &token);
        h.double_click(center);
        let _ = h.render();
        assert!(h.app().quest_pick_session.is_some(), "chip picker open");
        save_app_screenshot(&mut h, &format!("r3-quest-picker-{width}x{height}.png"));
        h.send(Msg::Quest(QuestMsg::PickCancelled));
        let _ = h.render();

        // Context menu on the chip.
        let center = chip_center(&mut h, memo, &source, &token);
        h.right_click(center);
        let _ = h.render();
        assert!(!h.menu_items().is_empty(), "chip context menu open");
        save_app_screenshot(&mut h, &format!("r3-quest-menu-{width}x{height}.png"));
        h.press_key(InputKey::Escape, Modifiers::NONE);
        let _ = h.render();

        // Squiggle with its quick-fix menu on the raw numeric item id.
        let number = known_id.to_string();
        let number_byte = source.find(&format!("GiveItem({number}")).unwrap() + "GiveItem(".len();
        let number_char = source[..number_byte].chars().count() + 1;
        h.focus_widget(memo);
        h.ui()[memo].set_caret(number_char);
        h.send(Msg::Quest(QuestMsg::QuickFix { doc: doc.clone() }));
        let _ = h.render();
        assert!(!h.menu_items().is_empty(), "quick-fix menu open");
        let widget = h.widget_rect(memo).expect("memo visible");
        let form = h.app().form;
        let origin = h.ui().form_client_origin(form).expect("form client origin");
        let caret = h.ui()[memo].caret_rect_at(number_char).expect("caret rect");
        let menu_rect = h.ui().popup_rect(0).expect("quick-fix menu rect");
        assert_eq!(
            menu_rect.y,
            widget.y - origin.y + caret.y + caret.height,
            "quick-fix menu opens directly under the caret's line, not another line"
        );
        save_app_screenshot(&mut h, &format!("r3-quest-squiggle-{width}x{height}.png"));
        h.press_key(InputKey::Escape, Modifiers::NONE);
        let _ = h.render();

        // Completion list in an item argument, with pictures and display names.
        let item_token_byte = source
            .find(&format!("@item:{}", item_key.as_str()))
            .unwrap();
        let inside = source[..item_token_byte].chars().count() + "@item:".chars().count();
        h.focus_widget(memo);
        h.ui()[memo].set_caret(inside);
        h.press_key(InputKey::Char(' '), Modifiers::CTRL);
        let _ = h.render();
        assert!(
            h.ui()[memo].completion_open(),
            "completion open for screenshot"
        );
        save_app_screenshot(&mut h, &format!("r3-quest-completion-{width}x{height}.png"));
        h.press_key(InputKey::Escape, Modifiers::NONE);
        let _ = h.render();

        // New Quest dialog with a starting point chosen.
        h.send(Msg::Tree(TreeMsg::ContextAction {
            action: TreeAction::New,
            node_key: "table:quests".to_owned(),
        }));
        let _ = h.render();
        h.send(Msg::Tree(TreeMsg::NewQuestTemplate(
            crate::quest_doc::new_quest::QuestStartingPoint::Talk.index(),
        )));
        let _ = h.render();
        assert!(h.app().new_quest_dialog.is_some());
        save_app_screenshot(&mut h, &format!("r3-quest-new-quest-{width}x{height}.png"));
        let cancel = button_with_caption(&mut h, "Cancel").expect("Cancel button");
        h.click_widget(cancel);
        let _ = h.render();

        // State graph.
        h.send(Msg::Quest(QuestMsg::TabSelected {
            doc: doc.clone(),
            index: 1,
        }));
        wait_graph_ready(&mut h, &doc);
        save_app_screenshot(&mut h, &format!("r3-quest-graph-{width}x{height}.png"));
        let _ = (npc_key, map_key);
    }
}

fn text_point_at(
    h: &mut Harness<App>,
    memo: bevel::Handle<bevel::Memo<Msg>>,
    text: &str,
    token: &str,
) -> Point {
    let byte = text
        .find(token)
        .unwrap_or_else(|| panic!("token {token:?} in source"));
    let start_char = text[..byte].chars().count();
    let end_char = start_char + token.chars().count();
    let widget = h.widget_rect(memo).expect("memo visible");
    let start = h.ui()[memo].caret_rect_at(start_char).expect("start rect");
    let end = h.ui()[memo].caret_rect_at(end_char).expect("end rect");
    Point::new(
        widget.x + (start.x + end.x) / 2,
        widget.y + start.y + start.height / 2,
    )
}

#[test]
fn r7_ctrl_click_state_names_underlines_and_back_history() {
    let mut source = String::from(
        "main\n{\n\tquestname \"Jump\"\n\tversion 2\n}\n\n\
state begin\n{\n\tdesc \"Start\"\n\trule InputNpc(1) goto finish\n\taction SetState(\"finish\")\n\trule InputNpc(2) goto missing_state\n\taction End()\n}\n\n",
    );
    for index in 0..30 {
        source.push_str(&format!(
            "state filler_{index}\n{{\n\tdesc \"Filler state {index}\"\n\taction ShowHint(\"Line {index}\")\n}}\n\n"
        ));
    }
    source.push_str("state finish\n{\n\tdesc \"Done\"\n\taction End()\n}\n");
    let Some((mut h, _temp, _hooks, _project, (key,))) =
        load_fixture_sized("r7-ctrl-click-states", 1024, 768, |project| {
            let key = Key::new("r7_jump").expect("valid quest key");
            project.insert_quest(
                key.clone(),
                QuestSource {
                    dialect: QuestDialect::EoPlus,
                    text: source.clone(),
                },
            );
            (key,)
        })
    else {
        eprintln!(
            "skipping r7_ctrl_click_state_names_underlines_and_back_history: test data is missing"
        );
        return;
    };
    let doc = open_quest(&mut h, &key);
    let memo = quest_memo(&h, &doc);
    let _ = h.render();
    let _ = h.render();
    h.focus_widget(memo);

    // Ctrl+hover underlines the state name in the link color and uses a hand cursor;
    // releasing Ctrl (without moving the pointer) and leaving remove both.
    let goto_point = text_point_at(&mut h, memo, &source, "finish");
    h.pointer_move(goto_point);
    assert_ne!(h.cursor(), bevel::Cursor::Hand, "plain hover is not a link");
    h.hold(Modifiers::CTRL);
    h.key_down(InputKey::Control, Modifiers::CTRL);
    h.pointer_move(goto_point);
    let _ = h.render();
    assert_eq!(h.cursor(), bevel::Cursor::Hand, "Ctrl+hover uses a hand");
    let name_byte = source.find("goto finish").unwrap() + "goto ".len();
    let name_start = source[..name_byte].chars().count();
    let name_end = name_start + "finish".len();
    let widget = h.widget_rect(memo).expect("memo visible");
    let start_rect = h.ui()[memo].caret_rect_at(name_start).expect("start rect");
    let end_rect = h.ui()[memo].caret_rect_at(name_end).expect("end rect");
    let link_color = bevel::Color::rgb(0x00_00_ff);
    let underline_x = (widget.x + (start_rect.x + end_rect.x) / 2) as u32;
    let underline_y = (widget.y + start_rect.y + start_rect.height - 2) as u32;
    let hover = h.render();
    let pixel = hover.pixel(underline_x, underline_y);
    assert_eq!(
        (pixel[0], pixel[1], pixel[2]),
        (link_color.r, link_color.g, link_color.b),
        "hovered state name is underlined in the link color"
    );
    h.hold(Modifiers::NONE);
    h.key_up(InputKey::Control, Modifiers::NONE);
    let _ = h.render();
    assert_ne!(
        h.cursor(),
        bevel::Cursor::Hand,
        "releasing Ctrl drops the hand cursor without moving"
    );
    let released = h.render();
    let pixel = released.pixel(underline_x, underline_y);
    assert_ne!(
        (pixel[0], pixel[1], pixel[2]),
        (link_color.r, link_color.g, link_color.b),
        "releasing Ctrl removes the underline"
    );
    h.hold(Modifiers::CTRL);
    h.pointer_move(goto_point);
    assert_eq!(
        h.cursor(),
        bevel::Cursor::Hand,
        "Ctrl+hover is a link again"
    );
    h.pointer_leave();
    assert_ne!(h.cursor(), bevel::Cursor::Hand, "leaving removes the hand");
    let left = h.render();
    let pixel = left.pixel(underline_x, underline_y);
    assert_ne!(
        (pixel[0], pixel[1], pixel[2]),
        (link_color.r, link_color.g, link_color.b),
        "leaving removes the underline"
    );

    // An unknown state has no underline or hand; clicking it reports the missing state.
    let missing_point = text_point_at(&mut h, memo, &source, "missing_state");
    h.pointer_move(missing_point);
    let _ = h.render();
    assert_ne!(
        h.cursor(),
        bevel::Cursor::Hand,
        "unknown state is not a link"
    );
    let missing_byte = source.find("missing_state").unwrap();
    let missing_char = source[..missing_byte].chars().count();
    let missing_widget = h.widget_rect(memo).expect("memo visible");
    let missing_start = h.ui()[memo]
        .caret_rect_at(missing_char)
        .expect("missing rect");
    let missing_end = h.ui()[memo]
        .caret_rect_at(missing_char + "missing_state".len())
        .expect("missing end rect");
    let missing_x = (missing_widget.x + (missing_start.x + missing_end.x) / 2) as u32;
    let missing_y = (missing_widget.y + missing_start.y + missing_start.height - 2) as u32;
    let missing_img = h.render();
    let pixel = missing_img.pixel(missing_x, missing_y);
    assert_ne!(
        (pixel[0], pixel[1], pixel[2]),
        (link_color.r, link_color.g, link_color.b),
        "unknown state is not underlined"
    );
    h.hold(Modifiers::CTRL);
    h.click(missing_point);
    h.hold(Modifiers::NONE);
    let _ = h.render();
    assert_eq!(
        status_message_text(&mut h),
        "There is no state 'missing_state'"
    );

    // Ctrl+click a goto target jumps to the definition with the name selected and the
    // destination comfortably in view, and Alt+Left returns to the clicked reference.
    let goto_point = text_point_at(&mut h, memo, &source, "finish");
    h.hold(Modifiers::CTRL);
    h.click(goto_point);
    h.hold(Modifiers::NONE);
    let _ = h.render();
    let definition_byte = source.find("state finish").expect("finish definition") + "state ".len();
    let definition_start = source[..definition_byte].chars().count();
    let definition_end = definition_start + "finish".len();
    let (sel_start, sel_end) = h.ui()[memo].selection();
    assert_eq!(
        (sel_start, sel_end),
        (definition_start, definition_end),
        "Ctrl+click selects the target state name"
    );
    let line = quest_doc_state(&h, &doc)
        .analysis
        .parsed
        .line_col(definition_byte)
        .line;
    let first = h.ui()[memo].first_visible_line();
    let visible = h.ui()[memo].visible_lines();
    let target_line = line.saturating_sub(1) as usize;
    assert!(
        target_line >= first && target_line + 1 < first + visible as usize,
        "target line {target_line} is comfortably in view (first {first}, visible {visible})"
    );
    h.focus_widget(memo);
    h.press_key(InputKey::Left, Modifiers::ALT);
    let _ = h.render();
    let clicked_char = source[..name_byte].chars().count();
    assert_eq!(
        h.ui()[memo].caret(),
        clicked_char,
        "Alt+Left returns to the state reference"
    );

    // Ctrl+click a SetState("...") name jumps to the same definition.
    let setstate_point = text_point_at(&mut h, memo, &source, "\"finish\"");
    h.hold(Modifiers::CTRL);
    h.click(setstate_point);
    h.hold(Modifiers::NONE);
    let _ = h.render();
    assert_eq!(
        h.ui()[memo].selection(),
        (definition_start, definition_end),
        "Ctrl+click in SetState jumps to the definition"
    );

    // On a definition, Ctrl+click opens the references list.
    let definition_point = text_point_at(&mut h, memo, &source, "state finish");
    h.hold(Modifiers::CTRL);
    h.click(definition_point);
    h.hold(Modifiers::NONE);
    let _ = h.render();
    let list = quest_doc_state(&h, &doc)
        .reference_list
        .as_ref()
        .expect("Ctrl+click on a definition opens references");
    assert_eq!(list.state, "finish");
    assert!(
        list.occurrences.len() >= 3,
        "definition, goto and SetState references"
    );
    h.send(Msg::Quest(QuestMsg::ReferenceResult {
        doc: doc.clone(),
        result: ModalResult::Cancel,
    }));
    let _ = h.render();
}

fn choose_open_menu_item(h: &mut Harness<App>, needle: &str) {
    let items = h.menu_items();
    let index = items
        .iter()
        .position(|(caption, enabled)| *enabled && caption.replace('&', "").contains(needle))
        .unwrap_or_else(|| panic!("menu item {needle} in {items:?}"));
    for _ in 0..=index {
        h.press_key(InputKey::Down, Modifiers::NONE);
    }
    h.press_key(InputKey::Enter, Modifiers::NONE);
    let _ = h.render();
}

#[test]
fn r7_quest_text_context_menu_caret_commands_and_quick_fixes() {
    let Some((mut h, _temp, _hooks, _project, (source, key, item_key, item_name))) =
        load_fixture_sized("r7-quest-menu", 1024, 768, |project| {
            let item = first_key(project, "items");
            let source = format!(
                "main\n{{\n\tquestname \"Menu\"\n\tversion 2\n}}\n\n\
state begin\n{{\n\tdesc \"Start\"\n\taction GiveItem(@item:{}, 1)\n\trule InputNpc(1) goto finish\n\taction SetState(\"finish\")\n\trule InputNpc(2) goto missing_state\n\taction End()\n}}\n\n\
state finish\n{{\n\tdesc \"Done\"\n\taction End()\n}}\n",
                item.as_str()
            );
            let key = Key::new("r7_menu").expect("valid quest key");
            project.insert_quest(
                key.clone(),
                QuestSource {
                    dialect: QuestDialect::EoPlus,
                    text: source.clone(),
                },
            );
            let item_name = crate::display::record_name(project, "items", &item);
            (source, key, item, item_name)
        })
    else {
        eprintln!(
            "skipping r7_quest_text_context_menu_caret_commands_and_quick_fixes: test data is missing"
        );
        return;
    };
    let doc = open_quest(&mut h, &key);
    let memo = quest_memo(&h, &doc);
    wait_for_thumbs(&mut h);
    let _ = h.render();
    let _ = h.render();
    h.focus_widget(memo);
    h.ui()[memo].set_caret(0);
    h.ui().set_clipboard_text("");
    let _ = h.render();

    let state_point = text_point_at(&mut h, memo, &source, "finish");
    let state_byte = source.find("goto finish").unwrap() + "goto ".len();
    let state_char = source[..state_byte].chars().count();
    h.right_click(state_point);
    let _ = h.render();
    assert!(
        (state_char..state_char + "finish".len()).contains(&h.ui()[memo].caret()),
        "right-click puts the caret on the state name: {} vs {state_char}",
        h.ui()[memo].caret()
    );
    let raw = h.menu_items_with_shortcuts();
    let captions: Vec<String> = raw
        .iter()
        .map(|(caption, _)| caption.replace('&', ""))
        .collect();
    assert_eq!(
        &captions[..3],
        &[
            "Go to State 'finish'".to_owned(),
            "Find References".to_owned(),
            "Rename State\u{2026}".to_owned(),
        ],
        "state menu starts with the state commands: {captions:?}"
    );
    for expected in ["Cut", "Copy", "Paste", "Delete", "Select All"] {
        assert!(
            captions.iter().any(|caption| caption == expected),
            "state menu has {expected}: {captions:?}"
        );
    }
    assert!(
        !captions
            .iter()
            .any(|caption| caption.contains("Find All Uses")),
        "state menu has no old Find All Uses: {captions:?}"
    );
    for expected in ["Insert Reference…", "Undo", "Redo"] {
        assert!(
            captions.iter().any(|caption| caption == expected),
            "state menu has restored {expected}: {captions:?}"
        );
    }
    let mut access = BTreeSet::new();
    for (caption, _) in &raw {
        let mut chars = caption.chars();
        let mut key_char = None;
        while let Some(ch) = chars.next() {
            if ch == '&'
                && let Some(next) = chars.next()
                && next != '&'
            {
                key_char = Some(next.to_ascii_lowercase());
            }
        }
        let key_char =
            key_char.unwrap_or_else(|| panic!("menu item {caption:?} has an access key"));
        assert!(
            access.insert(key_char),
            "access keys are unique, duplicate {key_char:?} in {captions:?}"
        );
    }
    let shortcut_for = |caption: &str| {
        raw.iter()
            .find(|(text, _)| text.replace('&', "") == caption)
            .and_then(|(_, shortcut)| shortcut.clone())
    };
    assert_eq!(
        shortcut_for("Go to State 'finish'").as_deref(),
        Some(bevel::Shortcut::key(InputKey::F(12)).to_string().as_str()),
        "Go to State shows F12"
    );
    assert_eq!(
        shortcut_for("Find References").as_deref(),
        Some(
            bevel::Shortcut::new(InputKey::F(12), Modifiers::SHIFT)
                .to_string()
                .as_str()
        ),
        "Find References shows Shift+F12"
    );
    assert_eq!(
        shortcut_for("Rename State\u{2026}").as_deref(),
        Some(bevel::Shortcut::key(InputKey::F(2)).to_string().as_str()),
        "Rename State shows F2"
    );
    for edit in ["Cut", "Copy", "Paste", "Delete", "Select All"] {
        assert!(
            shortcut_for(edit).is_some(),
            "{edit} shows its shortcut: {:?}",
            shortcut_for(edit)
        );
    }
    let enabled = |caption: &str| {
        h.menu_items()
            .into_iter()
            .find(|(text, _)| text.replace('&', "") == caption)
            .map(|(_, enabled)| enabled)
            .unwrap_or_else(|| panic!("menu item {caption}"))
    };
    assert!(!enabled("Cut") && !enabled("Copy") && !enabled("Delete"));
    assert!(!enabled("Paste"), "empty clipboard grays Paste");
    assert!(enabled("Select All"));
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();

    // Choosing Go to State uses the same command as F12.
    h.right_click(state_point);
    let _ = h.render();
    choose_open_menu_item(&mut h, "Go to State 'finish'");
    let definition_byte = source.find("state finish").expect("finish definition") + "state ".len();
    let definition_start = source[..definition_byte].chars().count();
    assert_eq!(
        h.ui()[memo].selection(),
        (definition_start, definition_start + "finish".len())
    );

    // A selection under the pointer stays; outside it the click puts the caret there.
    let sel_start = source[..state_byte].chars().count();
    let sel_end = sel_start + "finish".len();
    h.ui()[memo].select(sel_start, sel_end);
    h.right_click(state_point);
    let _ = h.render();
    assert_eq!(
        h.ui()[memo].selection(),
        (sel_start, sel_end),
        "right-click inside the selection keeps it"
    );
    let selection_captions = h.menu_items();
    let enabled_in = |caption: &str| {
        selection_captions
            .iter()
            .find(|(text, _)| text.replace('&', "") == caption)
            .map(|(_, enabled)| *enabled)
            .unwrap_or_else(|| panic!("menu item {caption}"))
    };
    assert!(enabled_in("Cut") && enabled_in("Copy") && enabled_in("Delete"));
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();

    let other_point = text_point_at(&mut h, memo, &source, "state begin");
    h.right_click(other_point);
    let _ = h.render();
    assert_eq!(
        h.ui()[memo].selection(),
        {
            let index = h.ui()[memo].caret();
            (index, index)
        },
        "right-click outside the selection puts the caret there"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();

    // All selected grays Select All; pasting text enables Paste.
    h.ui()[memo].select_all();
    h.ui().set_clipboard_text("clip");
    h.right_click(state_point);
    let _ = h.render();
    let all_captions = h.menu_items();
    let enabled_all = |caption: &str| {
        all_captions
            .iter()
            .find(|(text, _)| text.replace('&', "") == caption)
            .map(|(_, enabled)| *enabled)
            .unwrap_or_else(|| panic!("menu item {caption}"))
    };
    assert!(!enabled_all("Select All"), "all selected grays Select All");
    assert!(enabled_all("Paste"), "clipboard text enables Paste");
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();
    h.ui()[memo].select(0, 0);
    h.ui().set_clipboard_text("");
    let _ = h.render();

    // On a reference the menu opens Open, Change and Find References with the record's name.
    let token = format!("@item:{}", item_key.as_str());
    let chip_point = chip_center(&mut h, memo, &source, &token);
    h.right_click(chip_point);
    let _ = h.render();
    let chip_index = source[..source.find(&token).unwrap()].chars().count();
    assert!(
        (chip_index..chip_index + token.chars().count()).contains(&h.ui()[memo].caret()),
        "right-click on a reference puts the caret on it"
    );
    let chip_raw = h.menu_items_with_shortcuts();
    let chip_captions: Vec<String> = chip_raw
        .iter()
        .map(|(caption, _)| caption.replace('&', ""))
        .collect();
    assert_eq!(
        &chip_captions[..4],
        &[
            format!("Open '{item_name}'"),
            "Change\u{2026}".to_owned(),
            "Find References".to_owned(),
            format!("Show '{item_name}' in Project Tree"),
        ],
        "reference menu starts with the reference commands: {chip_captions:?}"
    );
    assert!(
        !chip_captions
            .iter()
            .any(|caption| caption.contains("Find All Uses")),
        "reference menu has no old Find All Uses: {chip_captions:?}"
    );
    for expected in ["Insert Reference…", "Undo", "Redo"] {
        assert!(
            chip_captions.iter().any(|caption| caption == expected),
            "reference menu has restored {expected}: {chip_captions:?}"
        );
    }
    let chip_shortcut = |caption: &str| {
        chip_raw
            .iter()
            .find(|(text, _)| text.replace('&', "") == caption)
            .and_then(|(_, shortcut)| shortcut.clone())
    };
    assert_eq!(
        chip_shortcut(&format!("Open '{item_name}'")).as_deref(),
        Some(bevel::Shortcut::key(InputKey::F(12)).to_string().as_str())
    );
    assert_eq!(
        chip_shortcut("Change\u{2026}").as_deref(),
        Some(
            bevel::Shortcut::new(InputKey::Enter, Modifiers::CTRL)
                .to_string()
                .as_str()
        )
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();

    // Quick fixes appear on an unknown state, before the edit commands.
    let missing_point = text_point_at(&mut h, memo, &source, "missing_state");
    h.right_click(missing_point);
    let _ = h.render();
    let missing_captions: Vec<String> = h
        .menu_items()
        .into_iter()
        .map(|(caption, _)| caption.replace('&', ""))
        .collect();
    let create_index = missing_captions
        .iter()
        .position(|caption| caption == "Create State 'missing_state'")
        .unwrap_or_else(|| panic!("Create State quick fix in {missing_captions:?}"));
    let cut_index = missing_captions
        .iter()
        .position(|caption| caption == "Cut")
        .expect("Cut");
    assert!(
        create_index < cut_index,
        "quick fixes come before the edit commands"
    );
    choose_open_menu_item(&mut h, "Create State 'missing_state'");
    let created = quest_current(&h, &doc);
    assert!(
        created.contains("state missing_state"),
        "quick fix appends the missing state: {created}"
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(quest_current(&h, &doc), source);

    // Shift+F10 and the Menu key open the menu at the caret.
    h.focus_widget(memo);
    h.ui()[memo].set_caret(state_char);
    h.send(Msg::Quest(QuestMsg::CaretMoved {
        doc: doc.clone(),
        caret: state_char,
    }));
    let _ = h.render();
    h.press_key(InputKey::F(10), Modifiers::SHIFT);
    let _ = h.render();
    let shift_f10: Vec<String> = h
        .menu_items()
        .into_iter()
        .map(|(caption, _)| caption.replace('&', ""))
        .collect();
    assert!(
        shift_f10
            .iter()
            .any(|caption| caption == "Go to State 'finish'"),
        "Shift+F10 opens the state menu at the caret: {shift_f10:?}"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();
    h.press_key(InputKey::ContextMenu, Modifiers::NONE);
    let _ = h.render();
    let menu_key: Vec<String> = h
        .menu_items()
        .into_iter()
        .map(|(caption, _)| caption.replace('&', ""))
        .collect();
    assert!(
        menu_key
            .iter()
            .any(|caption| caption == "Go to State 'finish'"),
        "the Menu key opens the state menu at the caret: {menu_key:?}"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();
}

#[test]
fn r7_jump_quest_menus_and_underlined_state_screenshots() {
    let Some((mut h, _temp, _hooks, _project, (source, key))) = load_fixture_sized(
        "r7-jump-shots",
        1024,
        768,
        |project| {
            let item = first_key(project, "items");
            let source = format!(
                "main\n{{\n\tquestname \"Review Quest\"\n\tversion 2\n}}\n\n\
state begin\n{{\n\tdesc \"Talk to the keeper\"\n\taction AddNpcText(@npc:keeper, \"Hello there.\")\n\taction GiveItem(@item:{}, 2)\n\trule InputNpc(1) goto finish\n\taction SetState(\"finish\")\n\taction End()\n}}\n\n\
state finish\n{{\n\tdesc \"All done\"\n\taction End()\n}}\n",
                item.as_str()
            );
            let key = Key::new("r7_shots").expect("valid quest key");
            project.insert_quest(
                key.clone(),
                QuestSource {
                    dialect: QuestDialect::EoPlus,
                    text: source.clone(),
                },
            );
            (source, key)
        },
    ) else {
        eprintln!(
            "skipping r7_jump_quest_menus_and_underlined_state_screenshots: test data is missing"
        );
        return;
    };
    let doc = open_quest(&mut h, &key);
    let memo = quest_memo(&h, &doc);
    wait_for_thumbs(&mut h);
    let _ = h.render();
    let _ = h.render();
    h.focus_widget(memo);

    // Underlined state while Ctrl is held.
    let state_point = text_point_at(&mut h, memo, &source, "finish");
    h.hold(Modifiers::CTRL);
    h.pointer_move(state_point);
    let _ = h.render();
    assert_eq!(h.cursor(), bevel::Cursor::Hand);
    save_app_screenshot(&mut h, "r7-underlined-state-1024.png");
    h.hold(Modifiers::NONE);
    h.pointer_leave();
    let _ = h.render();

    // Right-click menu on the state name.
    h.right_click(state_point);
    let _ = h.render();
    assert!(!h.menu_items().is_empty());
    save_app_screenshot(&mut h, "r7-quest-state-menu-1024.png");
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();

    // Right-click menu on a reference chip.
    let token_byte = source.find("@item:").unwrap();
    let token_end = source[token_byte..]
        .find(|ch: char| ch == ',' || ch == ')' || ch.is_whitespace())
        .map_or(source.len(), |offset| token_byte + offset);
    let token = &source[token_byte..token_end];
    let chip_point = chip_center(&mut h, memo, &source, token);
    h.right_click(chip_point);
    let _ = h.render();
    assert!(!h.menu_items().is_empty());
    save_app_screenshot(&mut h, "r7-quest-reference-menu-1024.png");
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();
}

#[test]
fn r7_restored_quest_menu_commands() {
    let Some((mut h, _temp, _hooks, _project, (source, key, item_key, item_name))) =
        load_fixture_sized("r7-restored-menu", 1024, 768, |project| {
            let item = first_key(project, "items");
            let source = format!(
                "main\n{{\n\tquestname \"Restored\"\n\tversion 2\n}}\n\n\
state begin\n{{\n\tdesc \"Start\"\n\taction GiveItem(@item:{}, 1)\n\trule InputNpc(1) goto finish\n\taction End()\n}}\n\n\
state finish\n{{\n\tdesc \"Done\"\n\taction End()\n}}\n",
                item.as_str()
            );
            let key = Key::new("r7_restored").expect("valid quest key");
            project.insert_quest(
                key.clone(),
                QuestSource {
                    dialect: QuestDialect::EoPlus,
                    text: source.clone(),
                },
            );
            let item_name = crate::display::record_name(project, "items", &item);
            (source, key, item, item_name)
        })
    else {
        eprintln!("skipping r7_restored_quest_menu_commands: test data is missing");
        return;
    };
    let doc = open_quest(&mut h, &key);
    let memo = quest_memo(&h, &doc);
    wait_for_thumbs(&mut h);
    let _ = h.render();
    let _ = h.render();
    h.focus_widget(memo);
    h.ui()[memo].set_caret(0);
    h.ui().set_clipboard_text("");
    let _ = h.render();

    let token = format!("@item:{}", item_key.as_str());
    let chip_point = chip_center(&mut h, memo, &source, &token);
    h.right_click(chip_point);
    let _ = h.render();
    let raw = h.menu_items_with_shortcuts();
    let captions: Vec<String> = raw
        .iter()
        .map(|(caption, _)| caption.replace('&', ""))
        .collect();
    assert_eq!(
        &captions[..4],
        &[
            format!("Open '{item_name}'"),
            "Change\u{2026}".to_owned(),
            "Find References".to_owned(),
            format!("Show '{item_name}' in Project Tree"),
        ],
        "reference menu starts with the reference commands: {captions:?}"
    );
    let position = |needle: &str| {
        captions
            .iter()
            .position(|caption| caption == needle)
            .unwrap_or_else(|| panic!("menu item {needle:?} in {captions:?}"))
    };
    let insert = position("Insert Reference\u{2026}");
    let undo = position("Undo");
    let redo = position("Redo");
    let cut = position("Cut");
    assert!(
        insert < undo && undo < cut && redo < cut,
        "Insert Reference, Undo and Redo come before Cut: {captions:?}"
    );
    for expected in ["Copy", "Paste", "Delete", "Select All"] {
        let _ = position(expected);
    }
    assert!(
        !captions
            .iter()
            .any(|caption| caption.contains("Find All Uses")),
        "old Find All Uses is gone: {captions:?}"
    );
    let enabled = |h: &Harness<App>, caption: &str| {
        h.menu_items()
            .into_iter()
            .find(|(text, _)| text.replace('&', "") == caption)
            .map(|(_, enabled)| enabled)
            .unwrap_or_else(|| panic!("menu item {caption}"))
    };
    assert!(enabled(&h, "Insert Reference\u{2026}"));
    assert!(!enabled(&h, "Undo"), "no edit yet grays Undo");
    assert!(!enabled(&h, "Redo"), "no undo yet grays Redo");
    let shortcuts: Vec<(String, Option<String>)> = raw
        .iter()
        .map(|(caption, shortcut)| (caption.replace('&', ""), shortcut.clone()))
        .collect();
    let shortcut = |caption: &str| {
        shortcuts
            .iter()
            .find(|(text, _)| text == caption)
            .and_then(|(_, shortcut)| shortcut.clone())
    };
    assert_eq!(
        shortcut("Insert Reference\u{2026}").as_deref(),
        Some(
            bevel::Shortcut::new(
                InputKey::Char('i'),
                Modifiers {
                    ctrl: true,
                    shift: true,
                    ..Modifiers::NONE
                }
            )
            .to_string()
            .as_str()
        )
    );
    assert_eq!(
        shortcut("Undo").as_deref(),
        Some(bevel::Shortcut::command('z').to_string().as_str())
    );
    assert_eq!(
        shortcut("Redo").as_deref(),
        Some(
            bevel::Shortcut::new(InputKey::Char('y'), Modifiers::CTRL)
                .to_string()
                .as_str()
        )
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();

    // Read-only grays Insert Reference.
    h.ui()[memo].set_read_only(true);
    h.right_click(chip_point);
    let _ = h.render();
    assert!(
        !enabled(&h, "Insert Reference\u{2026}"),
        "read-only quest text grays Insert Reference"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();
    h.ui()[memo].set_read_only(false);

    // State menu has the restored Insert Reference, Undo and Redo too.
    let state_point = text_point_at(&mut h, memo, &source, "finish");
    h.right_click(state_point);
    let _ = h.render();
    let state_captions: Vec<String> = h
        .menu_items()
        .into_iter()
        .map(|(caption, _)| caption.replace('&', ""))
        .collect();
    let state_pos = |needle: &str| {
        state_captions
            .iter()
            .position(|caption| caption == needle)
            .unwrap_or_else(|| panic!("state menu item {needle:?} in {state_captions:?}"))
    };
    assert!(state_pos("Insert Reference\u{2026}") < state_pos("Undo"));
    assert!(state_pos("Undo") < state_pos("Cut"));
    assert!(state_pos("Redo") < state_pos("Cut"));
    assert!(
        !state_captions
            .iter()
            .any(|caption| caption.contains("in Project Tree")),
        "state menu has no record tree command: {state_captions:?}"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();

    // Show in Project Tree selects the referenced record and focuses the tree.
    h.right_click(chip_point);
    let _ = h.render();
    choose_open_menu_item(&mut h, &format!("Show '{item_name}' in Project Tree"));
    let tree = h.app().project_tree;
    let node = h.ui()[tree]
        .find(&format!("record:items:{}", item_key.as_str()))
        .expect("item tree node");
    assert!(
        h.ui()[tree].selected_nodes().contains(&node),
        "Show in Project Tree selects the referenced record"
    );
    assert!(
        h.widget_rect(h.app().project_panel).is_some(),
        "Show in Project Tree shows the Project panel"
    );
    let _ = h.render();

    // Insert Reference opens the reference picker at the caret.
    h.right_click(chip_point);
    let _ = h.render();
    choose_open_menu_item(&mut h, "Insert Reference\u{2026}");
    assert!(
        h.app().quest_pick_session.is_some(),
        "Insert Reference opens the picker"
    );
    h.send(Msg::Quest(QuestMsg::PickCancelled));
    let _ = h.render();

    // Undo and Redo in the menu use the quest document stack.
    h.focus_widget(memo);
    let end_char = h.ui()[memo].text().chars().count();
    h.ui()[memo].set_caret(end_char);
    h.type_text("x");
    let _ = h.render();
    let edited = quest_current(&h, &doc);
    assert!(edited.ends_with('x'));
    h.right_click(chip_point);
    let _ = h.render();
    assert!(enabled(&h, "Undo"), "an edit enables Undo");
    assert!(!enabled(&h, "Redo"), "no undo yet grays Redo");
    choose_open_menu_item(&mut h, "Undo");
    assert_eq!(
        quest_current(&h, &doc),
        source,
        "menu Undo reverts the edit"
    );
    h.right_click(chip_point);
    let _ = h.render();
    assert!(!enabled(&h, "Undo"), "nothing left to undo");
    assert!(enabled(&h, "Redo"), "undo enables Redo");
    choose_open_menu_item(&mut h, "Redo");
    assert_eq!(quest_current(&h, &doc), edited, "menu Redo reapplies it");
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(quest_current(&h, &doc), source);
}

#[test]
fn r7_menu_commands_act_on_clicked_state_inside_selection() {
    let source = "Main\n{\n\tquestname \"Selection\"\n\tversion 2\n}\n\n\
state alpha {\n\tdesc \"Alpha\"\n\trule InputNpc(1) goto beta\n}\n\n\
state beta {\n\tdesc \"Beta\"\n\taction End()\n}\n";
    let Some((mut h, _temp, _hooks, _project, key)) =
        load_fixture_sized("r7-menu-selection", 1024, 768, |project| {
            insert_quest(project, "r7_selection", source)
        })
    else {
        eprintln!(
            "skipping r7_menu_commands_act_on_clicked_state_inside_selection: test data is missing"
        );
        return;
    };
    let doc = open_quest(&mut h, &key);
    let memo = quest_memo(&h, &doc);
    let _ = h.render();
    let _ = h.render();
    h.focus_widget(memo);

    let alpha_byte = source.find("state alpha").unwrap() + "state ".len();
    let alpha_char = source[..alpha_byte].chars().count();
    let alpha_end = alpha_char + "alpha".len();
    let alpha_point = text_point_at(&mut h, memo, source, "alpha");
    let selection_start_byte = source[..source.find("state alpha").unwrap()]
        .rfind('\n')
        .map_or(0, |index| index + 1);
    let selection_end_byte = source.find("goto beta").unwrap() + "goto beta".len();
    let selection_start = source[..selection_start_byte].chars().count();
    let selection_end = source[..selection_end_byte].chars().count();
    let select_three_lines = |h: &mut Harness<App>| {
        let selection_start_byte = source[..source.find("state alpha").unwrap()]
            .rfind('\n')
            .map_or(0, |index| index + 1);
        let selection_end_byte = source.find("goto beta").unwrap() + "goto beta".len();
        let selection_start = source[..selection_start_byte].chars().count();
        let selection_end = source[..selection_end_byte].chars().count();
        h.focus_widget(memo);
        h.ui()[memo].select(selection_start, selection_end);
        assert_eq!(h.ui()[memo].selection(), (selection_start, selection_end));
        assert_eq!(
            h.ui()[memo].caret(),
            selection_end,
            "selection runs top down, caret at the bottom line"
        );
    };
    let _ = (selection_start, selection_end);

    // Go to State acts on the clicked state inside the selection, not the caret's state.
    select_three_lines(&mut h);
    h.right_click(alpha_point);
    let _ = h.render();
    assert_eq!(
        h.ui()[memo].selection(),
        (selection_start, selection_end),
        "right-click inside the selection keeps it"
    );
    choose_open_menu_item(&mut h, "Go to State 'alpha'");
    assert_eq!(
        h.ui()[memo].selection(),
        (alpha_char, alpha_end),
        "Go to State uses the clicked state, not the caret"
    );

    // Find References opens the list for the clicked state.
    select_three_lines(&mut h);
    h.right_click(alpha_point);
    let _ = h.render();
    choose_open_menu_item(&mut h, "Find References");
    let list = quest_doc_state(&h, &doc)
        .reference_list
        .as_ref()
        .expect("reference list opened");
    assert_eq!(
        list.state, "alpha",
        "Find References uses the clicked state, not the caret"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();

    // Rename State opens the dialog for the clicked state.
    select_three_lines(&mut h);
    h.right_click(alpha_point);
    let _ = h.render();
    choose_open_menu_item(&mut h, "Rename State\u{2026}");
    let rename = quest_doc_state(&h, &doc)
        .rename
        .as_ref()
        .expect("rename dialog opened");
    assert_eq!(
        rename.old_name, "alpha",
        "Rename State uses the clicked state, not the caret"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();
}

#[test]
fn r7_create_state_quick_fix_both_formats_line_endings_and_caret() {
    let Some((mut h, temp, _hooks, _project, _cases)) = load_fixture_sized(
        "r7-create-state",
        1024,
        768,
        |project| {
            let mut cases: Vec<(String, Key, QuestDialect, String, String)> = Vec::new();
            for (dialect, tag) in [
                (QuestDialect::Original, "orig"),
                (QuestDialect::EoPlus, "plus"),
            ] {
                for (crlf, ending_tag) in [(false, "lf"), (true, "crlf")] {
                    for trailing in [false, true] {
                        let tail = if trailing { "\n" } else { "" };
                        let lf = match dialect {
                            QuestDialect::Original => format!(
                                "Main\n{{\n\tquestname \"Create {tag}\"\n\tversion 2\n}}\n\nstate Begin\n{{\n\tdesc \"Start\"\n\trule InputNpc(1) goto Missing\n\taction End()\n}}{tail}"
                            ),
                            QuestDialect::EoPlus => format!(
                                "main\n{{\n\tquestname \"Create {tag}\"\n\tversion 2\n}}\n\nstate begin\n{{\n\tdesc \"Start\"\n\trule InputNpc(1) goto Missing\n\taction End()\n}}{tail}"
                            ),
                        };
                        let raw = if crlf {
                            lf.replace('\n', "\r\n")
                        } else {
                            lf.clone()
                        };
                        let key_name = format!(
                            "r7_create_{tag}_{ending_tag}_{}",
                            if trailing { "tail" } else { "eof" }
                        );
                        let key = Key::new(key_name).expect("valid quest key");
                        project.insert_quest(
                            key.clone(),
                            QuestSource {
                                dialect,
                                text: raw.clone(),
                            },
                        );
                        let label = format!(
                            "{tag}/{ending_tag}/{}",
                            if trailing { "tail" } else { "eof" }
                        );
                        cases.push((label, key, dialect, raw, lf));
                    }
                }
            }
            cases
        },
    ) else {
        eprintln!(
            "skipping r7_create_state_quick_fix_both_formats_line_endings_and_caret: test data is missing"
        );
        return;
    };
    let cases = _cases;
    let catalog = eostudio_quest::Catalog::default_catalog();
    for (label, key, dialect, raw, normalized) in cases {
        let doc = open_quest(&mut h, &key);
        let memo = quest_memo(&h, &doc);
        let _ = h.render();
        let _ = h.render();
        assert_eq!(
            quest_doc_state(&h, &doc).line_ending == crate::quest_doc::LineEnding::CrLf,
            raw.contains("\r\n"),
            "{label}: line ending detected"
        );
        let fix = quest_doc_state(&h, &doc)
            .issues
            .iter()
            .flat_map(|issue| issue.fixes.iter().cloned())
            .find(|fix| fix.title == "Create State 'Missing'")
            .unwrap_or_else(|| panic!("{label}: Create State quick fix exists"));
        assert!(!fix.edits.is_empty(), "{label}: fix has edits");
        h.send(Msg::Quest(QuestMsg::RunQuickFix {
            doc: doc.clone(),
            edits: fix.edits.clone(),
        }));
        let _ = h.render();
        let _ = h.render();
        let quest = quest_doc_state(&h, &doc);
        let updated = quest.current.clone();
        assert!(
            updated.contains("state Missing"),
            "{label}: adds the state: {updated:?}"
        );
        let analyzed_dialect = match dialect {
            QuestDialect::Original => Dialect::Original,
            QuestDialect::EoPlus => Dialect::EoPlus,
        };
        let analyzed = eostudio_quest::analyze(&updated, analyzed_dialect, &catalog, None);
        assert!(
            analyzed.diagnostics.is_empty(),
            "{label}: added state parses without diagnostics: {:?}\n{updated}",
            analyzed.diagnostics
        );
        let state = analyzed
            .ast()
            .state(analyzed_dialect, "Missing")
            .unwrap_or_else(|| panic!("{label}: goto can find the new state"));
        let name_start = state.name_span.start;
        let state_span = state.span;
        let _ = name_start;
        let caret_char = h.ui()[memo].caret();
        let caret_byte = h.ui()[memo].byte_at_char(caret_char);
        assert!(
            state_span.start <= caret_byte && caret_byte <= state_span.end,
            "{label}: caret {caret_byte} stands in the new state {state_span:?}\n{updated}"
        );
        let line = analyzed.parsed.line_col(caret_byte).line;
        let first = h.ui()[memo].first_visible_line();
        let visible = h.ui()[memo].visible_lines();
        let target_line = line.saturating_sub(1) as usize;
        assert!(
            target_line >= first && target_line < first + visible as usize,
            "{label}: new state line {target_line} is in view (first {first}, visible {visible})"
        );
        h.send(Msg::Menu(MenuMsg::Undo));
        let _ = h.render();
        assert_eq!(
            quest_current(&h, &doc),
            normalized,
            "{label}: one undo removes the created state"
        );
        h.send(Msg::Menu(MenuMsg::Redo));
        let _ = h.render();
        assert_eq!(
            quest_current(&h, &doc),
            updated,
            "{label}: redo restores it"
        );
        h.send(Msg::Menu(MenuMsg::Save));
        let _ = h.render();
        let extension = match dialect {
            QuestDialect::Original => "oqf",
            QuestDialect::EoPlus => "eqf",
        };
        let path = temp
            .path
            .join(format!("project/quests/{}.{extension}", key.as_str()));
        let bytes =
            fs::read(&path).unwrap_or_else(|error| panic!("{label}: save {path:?}: {error}"));
        let text = String::from_utf8(bytes.clone()).expect("utf8 quest");
        if raw.contains("\r\n") {
            assert!(
                text.contains("state Missing\r\n"),
                "{label}: saved new state uses CRLF: {text:?}"
            );
            assert!(
                !text
                    .char_indices()
                    .any(|(index, ch)| ch == '\n' && (index == 0 || bytes[index - 1] != b'\r')),
                "{label}: no bare LF in saved CRLF quest"
            );
        } else {
            assert!(text.contains("state Missing\n"), "{label}: saved LF quest");
            assert!(!text.contains('\r'), "{label}: no CR in saved LF quest");
        }
    }
}

#[test]
fn r7_back_returns_to_start_line_after_menu_and_f12_jumps() {
    let source = "Main\n{\n\tquestname \"History\"\n\tversion 2\n}\n\n\
state alpha\n{\n\trule InputNpc(1) goto beta\n\tdesc \"Alpha\"\n}\n\n\
state beta\n{\n\tdesc \"Beta\"\n\taction End()\n}\n";
    let Some((mut h, _temp, _hooks, _project, key)) =
        load_fixture_sized("r7-back-history", 1024, 768, |project| {
            insert_quest(project, "r7_history", source)
        })
    else {
        eprintln!(
            "skipping r7_back_returns_to_start_line_after_menu_and_f12_jumps: test data is missing"
        );
        return;
    };
    let doc = open_quest(&mut h, &key);
    let memo = quest_memo(&h, &doc);
    let _ = h.render();
    let _ = h.render();
    h.focus_widget(memo);
    let doc_line = |h: &mut Harness<App>, char_index: usize| -> u32 {
        let byte = h.ui()[memo].byte_at_char(char_index);
        let quest = quest_doc_state(h, &doc);
        quest.analysis.parsed.line_col(byte).line
    };

    // F12 from a goto target: Alt+Left returns to the line where F12 was pressed.
    let target_byte = source.find("goto beta").unwrap() + "goto ".len();
    let target_char = source[..target_byte].chars().count();
    h.ui()[memo].set_caret(target_char);
    let f12_line = doc_line(&mut h, target_char);
    h.press_key(InputKey::F(12), Modifiers::NONE);
    let _ = h.render();
    let beta_definition = source.find("state beta").unwrap() + "state ".len();
    let beta_char = source[..beta_definition].chars().count();
    assert_eq!(
        h.ui()[memo].selection(),
        (beta_char, beta_char + "beta".len()),
        "F12 jumps to the beta definition"
    );
    h.press_key(InputKey::Left, Modifiers::ALT);
    let _ = h.render();
    let after_f12_caret = h.ui()[memo].caret();
    assert_eq!(
        doc_line(&mut h, after_f12_caret),
        f12_line,
        "Alt+Left after F12 returns to the line where the jump started"
    );
    assert_eq!(
        h.ui()[memo].caret(),
        target_char,
        "Alt+Left after F12 restores the caret there"
    );

    // Context menu jump while a top-down selection keeps the caret on a lower line:
    // Alt+Left returns to the clicked reference's line, the place the jump started.
    let line_start_byte = source.find("\trule InputNpc(1) goto beta").unwrap();
    let line_end_byte = source.find("\n}\n\nstate beta").unwrap();
    let sel_start = source[..line_start_byte].chars().count();
    let sel_end = source[..line_end_byte].chars().count();
    h.focus_widget(memo);
    h.ui()[memo].select(sel_start, sel_end);
    let beta_point = text_point_at(&mut h, memo, source, "beta");
    h.right_click(beta_point);
    let _ = h.render();
    assert_eq!(h.ui()[memo].selection(), (sel_start, sel_end));
    choose_open_menu_item(&mut h, "Go to State 'beta'");
    assert_eq!(
        h.ui()[memo].selection(),
        (beta_char, beta_char + "beta".len()),
        "the menu jump goes to the clicked state"
    );
    h.press_key(InputKey::Left, Modifiers::ALT);
    let _ = h.render();
    let back_caret = h.ui()[memo].caret();
    let back_line = doc_line(&mut h, back_caret);
    assert_eq!(
        back_line,
        source[..target_byte].lines().count() as u32,
        "Alt+Left after a context-menu jump returns to the clicked reference line"
    );
}

#[test]
#[ignore = "perf: typing in the longest quest with the full project open"]
fn perf_quest_keystroke_longest_quest() {
    let Some((mut h, _temp, _hooks, _, longest)) =
        load_fixture_sized("r3-perf-longest", 1920, 1080, |project| {
            project
                .quests
                .iter()
                .max_by_key(|(_, source)| source.text.len())
                .map(|(key, _)| key.clone())
                .expect("a quest exists")
        })
    else {
        eprintln!("skipping perf_quest_keystroke_longest_quest: test data is missing");
        return;
    };
    let doc = open_quest(&mut h, &longest);
    for _ in 0..5 {
        let _ = h.render();
        h.run_timers_after(Duration::from_millis(20));
    }
    // Keep the longest quest's side panel visible at 1920 so typing includes its update.
    let side_panel = quest_doc_state(&h, &doc).side.panel;
    if !h.ui()[side_panel].is_visible() {
        h.send(Msg::Quest(QuestMsg::ToggleSide { doc: doc.clone() }));
        let _ = h.render();
    }
    let base = quest_current(&h, &doc);
    let mut times = Vec::new();
    for index in 0..7 {
        let text = format!("{base}\n// keystroke {index}\n");
        let started = Instant::now();
        h.send(Msg::Quest(QuestMsg::TextChanged {
            doc: doc.clone(),
            text,
        }));
        times.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    let max = times.iter().copied().fold(0.0, f64::max);
    eprintln!(
        "perf quest keystroke longest quest ({} bytes): {times:?} max {max:.3} ms",
        base.len()
    );
    perf_budget("quest keystroke longest quest", max, 8.0, true);
}
