//! UX review: plain wording, no raw keys/ids and consistent labels.

use super::harness::*;

use std::process::Command;
use std::time::Duration;

use eostudio_core::edit::FieldPath;
use eostudio_core::project::{ServerSchema, SqlEngine, Target, TargetFormat};
use eostudio_core::schema::presets;
use eostudio_core::validate::{DANGLING_REF, Location, Problem, Severity, WARP_TARGET_BLOCKED};

use crate::display;
use crate::msg::{DocumentMsg, FindMsg};

fn settle(h: &mut Harness<App>) {
    h.paint();
    h.paint();
}

fn open_app(label: &str, width: i32, height: i32) -> Option<(Harness<App>, TempDir, TestHooks)> {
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

fn open_app_with_target(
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
    import_test_project_with_client_full(&server, &client_dir, &project_dir);
    for args in [
        vec!["init", "-q"],
        vec!["add", "."],
        vec!["commit", "-q", "-m", "base project"],
    ] {
        let status = Command::new("git")
            .arg("-C")
            .arg(&project_dir)
            .args(&args)
            .env("GIT_CONFIG_GLOBAL", null_config_path())
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_NAME", "UX Words")
            .env("GIT_AUTHOR_EMAIL", "ux-words@example.test")
            .env("GIT_COMMITTER_NAME", "UX Words")
            .env("GIT_COMMITTER_EMAIL", "ux-words@example.test")
            .env("GIT_AUTHOR_DATE", "2026-01-02T03:04:05+0000")
            .env("GIT_COMMITTER_DATE", "2026-01-02T03:04:05+0000")
            .status()
            .expect("run git");
        assert!(status.success(), "git {args:?} failed");
    }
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

fn drive_find(h: &mut Harness<App>) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let done = {
            let find = &h.app().find;
            !find.is_searching() && find.finished
        };
        if done {
            break;
        }
        assert!(Instant::now() < deadline, "find search timed out");
        h.run_timers();
    }
    while h.app().find.pending_count() > 0 {
        assert!(
            h.wait_for_message(Duration::from_millis(100)),
            "find thumbnails did not arrive"
        );
    }
}

fn has_snake_case(text: &str) -> bool {
    let mut token = String::new();
    for ch in text.chars().chain(std::iter::once(' ')) {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            token.push(ch);
        } else {
            if token.contains('_')
                && token.chars().any(|c| c.is_ascii_alphabetic())
                && !token.starts_with('_')
                && !token.ends_with('_')
            {
                return true;
            }
            token.clear();
        }
    }
    // The `map_0107)`-style raw key pattern is covered by the underscore check,
    // but also catch a trailing key suffix even in otherwise plain text.
    text.contains("(quest_") || text.contains("(map_") || text.contains("(item_")
}

/// Returns the first British spelling in `text`, if any (American spelling is
/// used throughout the UI and preset text).
fn british_spelling(text: &str) -> Option<String> {
    for token in text.split(|c: char| !c.is_ascii_alphabetic()) {
        if token.is_empty() {
            continue;
        }
        let word = token.to_ascii_lowercase();
        const PREFIXES: &[&str] = &[
            "behaviour",
            "colour",
            "centre",
            "centring",
            "licence",
            "defence",
            "offence",
            "grey",
            "catalogue",
            "cancelled",
            "cancelling",
            "travell",
            "modell",
            "labell",
            "signall",
            "levell",
            "marvell",
            "jewell",
            "counsell",
            "fuell",
            "instalment",
            "skilful",
            "wilful",
            "judgement",
            "acknowledgement",
            "ageing",
            "favour",
            "flavour",
            "honour",
            "labour",
            "neighbour",
            "rumour",
            "humour",
            "vapour",
            "odour",
            "armour",
            "harbour",
            "endeavour",
            "saviour",
            "splendour",
            "tumour",
            "valour",
            "vigour",
            "archaeolog",
            "plough",
            "draught",
            "mould",
            "smoulder",
            "moult",
            "moustache",
            "sceptic",
            "storey",
            "kerb",
            "pyjama",
            "artefact",
            "tyre",
            "doughnut",
            "manoeuvre",
            "dialogue",
            "metre",
            "litre",
            "theatre",
            "fibre",
            "calibre",
            "lustre",
            "sceptre",
            "spectre",
            "chequer",
        ];
        if PREFIXES.iter().any(|prefix| word.starts_with(prefix)) {
            return Some(token.to_owned());
        }
        if matches!(
            word.as_str(),
            "mediaeval"
                | "whilst"
                | "amongst"
                | "towards"
                | "learnt"
                | "spelt"
                | "dreamt"
                | "leapt"
                | "focussed"
                | "focussing"
                | "practise"
                | "gaol"
                | "cosy"
                | "sombre"
                | "cheque"
                | "cheques"
                | "dialling"
                | "dialled"
                | "cypher"
                | "fulfil"
                | "fulfils"
                | "fulfilment"
                | "fulfilments"
                | "enrol"
                | "enrols"
                | "enrolment"
                | "enrolments"
                | "programme"
                | "programmes"
        ) {
            return Some(token.to_owned());
        }
        const ISE_ROOTS: &[&str] = &[
            "normal",
            "recogn",
            "serial",
            "initial",
            "priorit",
            "minim",
            "maxim",
            "optim",
            "visual",
            "custom",
            "local",
            "synchron",
            "styl",
            "summar",
            "util",
            "author",
            "real",
            "final",
            "stabil",
            "standard",
            "memor",
            "capital",
            "central",
            "special",
            "commercial",
            "critic",
            "apolog",
            "organ",
            "emphas",
        ];
        for root in ISE_ROOTS {
            if let Some(rest) = word.strip_prefix(root)
                && matches!(
                    rest,
                    "ise"
                        | "ised"
                        | "ises"
                        | "ising"
                        | "iser"
                        | "isers"
                        | "isation"
                        | "isations"
                        | "isational"
                )
            {
                return Some(token.to_owned());
            }
        }
    }
    None
}

fn has_lowercase_word(text: &str, needle: &str) -> bool {
    text.split(|ch: char| !ch.is_alphanumeric())
        .any(|word| word == needle)
}

fn scan_visible_text(h: &mut Harness<App>, context: &str, problems: &mut Vec<String>) {
    let mut check = |widget: &str, text: &str| {
        if text.trim().is_empty() {
            return;
        }
        if has_snake_case(text) {
            problems.push(format!(
                "{context}: {widget} exposes a raw internal name: {text:?}"
            ));
        }
        if text.contains('&') {
            problems.push(format!("{context}: {widget} renders a literal &: {text:?}"));
        }
        if text.contains('?') {
            problems.push(format!(
                "{context}: {widget} has a question-mark glyph: {text:?}"
            ));
        }
        if let Some(word) = british_spelling(text) {
            problems.push(format!(
                "{context}: {widget} uses British spelling {word:?}: {text:?}"
            ));
        }
        if has_lowercase_word(text, "npc") {
            problems.push(format!(
                "{context}: {widget} lower-cases the NPC abbreviation: {text:?}"
            ));
        }
    };
    macro_rules! scan {
        ($ty:ty, $label:expr) => {{
            for handle in h.widgets::<$ty>() {
                if !h.ui()[handle].is_visible() {
                    continue;
                }
                if let Some(acc) = h.accessible(handle) {
                    check($label, &acc.name);
                    if let Some(value) = acc.value.as_deref() {
                        check($label, value);
                    }
                }
            }
        }};
    }
    scan!(bevel::Label, "Label");
    scan!(bevel::Button<Msg>, "Button");
    scan!(bevel::CheckBox<Msg>, "CheckBox");
    scan!(bevel::RadioButton<Msg>, "RadioButton");
    scan!(bevel::LinkLabel<Msg>, "LinkLabel");
    scan!(bevel::GroupBox, "GroupBox");
    scan!(bevel::ComboBox<Msg>, "ComboBox");
    for list in h.widgets::<bevel::ListView<Msg>>() {
        if !h.ui()[list].is_visible() {
            continue;
        }
        for column in h.ui()[list].columns() {
            check("ListView column", column.caption());
        }
    }
    for tree in h.widgets::<bevel::TreeView<Msg>>() {
        if !h.ui()[tree].is_visible() {
            continue;
        }
        let nodes = h.ui()[tree].visible_nodes();
        for node in nodes.into_iter().take(240) {
            if let Some(caption) = h.ui()[tree].caption(node) {
                check("TreeView row", caption);
            }
        }
    }
}

fn visible_captions_problems(h: &mut Harness<App>, context: &str) -> Vec<String> {
    let mut problems = Vec::new();
    scan_visible_text(h, context, &mut problems);
    problems
}

// ---------------------------------------------------------------------------
// Unit tests for the shared display helper
// ---------------------------------------------------------------------------

#[test]
fn display_labels_use_title_case_plain_names_and_consistent_multiplication() {
    let maps = presets::load_table("0.3.x", "maps").expect("maps schema");
    assert_eq!(display::enum_label(&maps, "MapType", "normal"), "Normal");
    assert_eq!(display::enum_label(&maps, "TimedEffect", "none"), "None");
    assert_eq!(
        display::enum_label(&maps, "MusicControl", "interrupt_if_different_play_once"),
        "If Different, Once"
    );
    assert_eq!(
        display::enum_label(&maps, "NpcSpawnType", "very_fast"),
        "Very Fast"
    );
    let items = presets::load_table("0.3.x", "items").expect("items schema");
    assert_eq!(
        display::enum_label(&items, "ItemSize", "Size2x3"),
        "2 \u{00d7} 3"
    );
    assert_eq!(
        display::enum_label(&items, "ItemSize", "Size1x1"),
        "1 \u{00d7} 1"
    );
    assert_eq!(
        display::enum_variant_from_label(&items, "ItemSize", "2 \u{00d7} 3").as_deref(),
        Some("Size2x3")
    );
    assert_eq!(display::table_title("skill_masters"), "Skill Masters");
    assert_eq!(display::problem_category(DANGLING_REF), "Missing reference");
    assert_eq!(
        display::problem_category("warp-target-off-map"),
        "Warp leads off the map"
    );
    assert_eq!(
        display::problem_category("chest-off-map"),
        "Item spawn off the map"
    );
    assert_eq!(display::humanize_slug("getting_started"), "Getting started");
    assert_eq!(
        display::formula_label(&eostudio_core::formulas::FormulaField::Named(
            "hit_rate".to_owned()
        )),
        "Hit chance"
    );
    let size_help = items
        .field("size")
        .and_then(|field| field.hints.help.as_deref())
        .unwrap_or("");
    assert!(
        size_help.contains("\u{00d7}") && !size_help.contains("1x1"),
        "inventory size help uses the multiplication sign: {size_help}"
    );
    let relog_help = maps
        .field("relog_x")
        .and_then(|field| field.hints.help.as_deref())
        .unwrap_or("");
    assert!(
        relog_help.contains("reappear after reconnecting"),
        "relog help explains reconnecting: {relog_help}"
    );
}

#[test]
fn display_problem_message_resolves_dangling_reference_to_names() {
    let mut project = Project::from_preset("0.3.x", "Display Test").expect("preset");
    let schema = project.schema("npcs").expect("npcs schema").clone();
    let mut npc = eostudio_core::project::blank_record(&schema);
    npc.insert("name".into(), Value::Str("Archeologist".to_owned()));
    let key = Key::new("archeologist").expect("key");
    project.insert_record("npcs", key.clone(), npc);
    let problem = Problem {
        severity: Severity::Error,
        code: DANGLING_REF,
        location: Location::Record {
            table: "npcs".to_owned(),
            key,
            path: FieldPath::new("behavior.quest"),
        },
        message: "dangling reference id 8 in `quests`".to_owned(),
    };
    let message = display::problem_message(Some(&project), &problem);
    assert_eq!(
        message, "Archeologist refers to a quest that no longer exists (id 8)",
        "dangling reference names the owner and target kind: {message}"
    );
    let missing = Problem {
        severity: Severity::Error,
        code: eostudio_core::validate::MISSING_REF,
        location: problem.location.clone(),
        message: "`items` record `old_sword` does not exist".to_owned(),
    };
    let message = display::problem_message(Some(&project), &missing);
    assert!(
        message.starts_with("Archeologist refers to an item that no longer exists")
            && !message.contains("old_sword"),
        "missing reference hides the raw key: {message}"
    );
}

#[test]
fn display_blocked_warp_message_names_the_map_tile_and_what_is_there() {
    let mut project = Project::from_preset("0.3.x", "Display Test").expect("preset");
    let maps = project.map_schema().expect("maps schema").clone();
    let mut destination = eostudio_core::map_model::MapDocument::empty(&maps);
    eostudio_core::map_model::set_map_name(&mut destination, &maps, "Aeven Grocery");
    eostudio_core::map_model::set_map_size(&mut destination, &maps, 20, 20);
    let destination_key = Key::new("aeven_grocery").expect("key");
    project.insert_map_document(destination_key.clone(), destination);
    let location = Location::Map {
        key: Key::new("source").expect("key"),
        x: Some(2),
        y: Some(3),
        path: FieldPath::new("warps[2,3]"),
    };
    let grouped = Problem {
        severity: Severity::Warning,
        code: WARP_TARGET_BLOCKED,
        location: location.clone(),
        message: "36 warps land on `aeven_grocery` (0, 0), which is blocked by a wall".to_owned(),
    };
    assert_eq!(
        display::problem_message(Some(&project), &grouped),
        "36 warps land on Aeven Grocery (0, 0), which is blocked by a wall"
    );
    let single = Problem {
        severity: Severity::Warning,
        code: WARP_TARGET_BLOCKED,
        location,
        message: "warp lands on `aeven_grocery` (0, 0), which is blocked by a chair".to_owned(),
    };
    assert_eq!(
        display::problem_message(Some(&project), &single),
        "Warp lands on Aeven Grocery (0, 0), which is blocked by a chair"
    );
    assert_eq!(
        display::problem_category(WARP_TARGET_BLOCKED),
        "Warp lands on a blocked tile"
    );
}

#[test]
fn display_build_target_summary_uses_plain_server_schema_label() {
    let target = Target {
        format: TargetFormat::Eoserv,
        output: "build/eoserv".to_owned(),
        id_policy: eostudio_core::idlock::IdPolicy::Stable,
        server_schema: Some(ServerSchema::Eoserv),
        engines: vec![SqlEngine::Sqlite],
    };
    let summary = crate::dialogs::build::target_summary(&target, "0.0.28");
    assert!(
        summary.contains("EOSERV / etheos") && !summary.contains("for eoserv."),
        "build summary names the server schema plainly: {summary}"
    );
    assert!(
        summary.contains("EOSERV Server") && !summary.contains("REOSERV"),
        "build summary uses the plain target name: {summary}"
    );
}

// ---------------------------------------------------------------------------
// App regression test
// ---------------------------------------------------------------------------

#[test]
fn ux_words_no_raw_keys_or_internal_wording_in_screens() {
    let Some((mut h, _temp, _hooks)) = open_app("ux-words-regression", 1024, 768) else {
        eprintln!(
            "skipping ux_words_no_raw_keys_or_internal_wording_in_screens: test data missing"
        );
        return;
    };
    let project = h.app().open.as_ref().expect("open").project.clone();
    let mut failures: Vec<String> = Vec::new();

    // Item editor: no "Key: ..." header row, plain Inventory size enum label.
    let item_key = project
        .tables
        .get("items")
        .and_then(|items| {
            items.iter().find_map(|(key, record)| {
                (record.get("size") == Some(&Value::Enum("Size2x3".to_owned())))
                    .then(|| key.clone())
            })
        })
        .or_else(|| m47_v1_sorted_keys(&project, "items").first().cloned())
        .expect("an item");
    let item_doc = m47_v1_open_record(&mut h, "items", &item_key);
    m47_v1_select_tab(&mut h, &item_doc, "General");
    w2_settle_thumbs(&mut h);
    settle(&mut h);
    {
        let editor = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == item_doc)
            .and_then(|document| document.editor.as_ref())
            .expect("item editor");
        let group = editor.record_group();
        assert!(
            h.ui()[group]
                .hint()
                .contains(&format!("Key: {}", item_key.as_str())),
            "the record key moved to the Record group tooltip: {:?}",
            h.ui()[group].hint()
        );
        for handle in h.widgets::<bevel::Label>() {
            if h.ui()[handle].is_visible()
                && h.ui()[handle].caption() == format!("Key: {}", item_key.as_str())
            {
                failures.push("item editor still shows the raw Key row in the header".to_owned());
            }
        }
        for combo in h.widgets::<bevel::ComboBox<Msg>>() {
            if h.ui()[combo].is_visible() {
                let text = h.ui()[combo].text();
                if text.contains("Size2x3") || text.contains("Size1x1") {
                    failures.push(format!("enum combo shows a code-like value: {text:?}"));
                }
            }
        }
    }
    failures.extend(visible_captions_problems(&mut h, "item editor"));
    m47_v1_close_all_docs(&mut h);

    // Quest header shows one title: the "Title:" label and edit box with the display name.
    if let Some(key) = project.quests.keys().next().cloned() {
        let doc = DocKey::Quest(key.clone());
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        settle(&mut h);
        let (title_label, title_edit, panel) = {
            let document = h
                .app()
                .documents
                .iter()
                .find(|document| document.key == doc)
                .expect("quest document");
            let quest = document.quest.as_ref().expect("quest state");
            (quest.title_label, quest.title_edit, document.panel)
        };
        let display_name = display::quest_name(&project, &key);
        assert_eq!(h.ui()[title_label].caption(), "Title:");
        assert_eq!(h.ui()[title_edit].text(), display_name);
        assert_eq!(h.ui()[panel].caption(), display_name);
        assert!(!h.ui()[title_edit].text().contains(key.as_str()));
        let memo = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.quest.as_ref())
            .map(|quest| quest.memo)
            .expect("quest memo");
        for chip in h.ui()[memo].chips() {
            if let Some(label) = chip.label.as_deref() {
                assert!(
                    !label.contains('@') && !has_snake_case(label),
                    "reference chip shows icon + display name, not raw syntax: {label:?}"
                );
            }
        }
        failures.extend(visible_captions_problems(&mut h, "quest source"));
        m47_v1_close_all_docs(&mut h);
    }

    // Client strings and help headers: display name only, one plain detail line.
    let strings_key = DocKey::Text("strings/dat001.toml".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(strings_key.clone())));
    settle(&mut h);
    {
        let (info, panel) = {
            let document = h
                .app()
                .documents
                .iter()
                .find(|document| document.key == strings_key)
                .expect("strings document");
            let doc = document.strings.as_ref().expect("strings state");
            (doc.info, document.panel)
        };
        let detail = h.ui()[info].caption().to_owned();
        assert_eq!(h.ui()[panel].caption(), "Credits");
        assert_eq!(detail, "Text lines \u{00b7} 28 lines");
        assert!(!detail.contains("dat001") && !detail.contains("toml"));
        assert!(
            !detail.to_lowercase().contains("scrambl")
                && !detail.to_lowercase().contains("variant"),
            "plain header detail: {detail}"
        );
    }
    failures.extend(visible_captions_problems(&mut h, "client strings"));
    m47_v1_close_all_docs(&mut h);

    let help_key = DocKey::Text("help/index.txt".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(help_key.clone())));
    settle(&mut h);
    {
        let (info, title_label, panel) = {
            let document = h
                .app()
                .documents
                .iter()
                .find(|document| document.key == help_key)
                .expect("help document");
            let help = document.help.as_ref().expect("help state");
            (help.info, help.title_label, document.panel)
        };
        let detail = h.ui()[info].caption().to_owned();
        assert_eq!(h.ui()[panel].caption(), "Index");
        assert_eq!(h.ui()[title_label].caption(), "Index");
        assert!(
            detail.contains("Help page") && detail.contains("preview matches the game window"),
            "{detail}"
        );
        assert!(!detail.contains("help/index.txt"));
    }
    failures.extend(visible_captions_problems(&mut h, "help page"));
    m47_v1_close_all_docs(&mut h);

    // Formulas description has no internal documentation references.
    h.send(Msg::Document(DocumentMsg::Open(DocKey::Formulas)));
    settle(&mut h);
    let hit_rate_row = h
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
        .expect("hit rate formula");
    h.send(Msg::Formula(crate::msg::FormulaMsg::Select {
        doc: DocKey::Formulas,
        row: hit_rate_row,
    }));
    settle(&mut h);
    let doc_label = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == DocKey::Formulas)
        .and_then(|document| document.formula.as_ref())
        .expect("formula doc")
        .doc_label;
    let formula_doc = h.ui()[doc_label].caption().to_owned();
    for forbidden in [
        "combat.md",
        "\u{00a7}",
        "Combat_CalcHitRate",
        "original-server",
    ] {
        assert!(
            !formula_doc.contains(forbidden),
            "formula description leaks {forbidden:?}: {formula_doc}"
        );
    }
    failures.extend(visible_captions_problems(&mut h, "formulas"));
    m47_v1_close_all_docs(&mut h);

    // Map editor: no Legacy Door Keys label; hidden when there is no door data;
    // renamed with one-line help when present; Map Properties hides the empty
    // clipped line; Entity List warps lead with the source tile.
    let schema = project.map_schema().expect("maps schema").clone();
    let map_without_doors = project
        .map_documents
        .iter()
        .find(|(_, map)| {
            schema
                .map
                .as_ref()
                .and_then(|map_schema| {
                    map_schema
                        .entity_layers
                        .iter()
                        .find(|layer| layer.role.as_deref() == Some("door_key"))
                })
                .is_some_and(|layer| map_model::entity_layer_records(map, &layer.key).is_empty())
        })
        .map(|(key, _)| key.clone());
    let map_with_doors = project
        .map_documents
        .iter()
        .find(|(_, map)| {
            schema
                .map
                .as_ref()
                .and_then(|map_schema| {
                    map_schema
                        .entity_layers
                        .iter()
                        .find(|layer| layer.role.as_deref() == Some("door_key"))
                })
                .is_some_and(|layer| !map_model::entity_layer_records(map, &layer.key).is_empty())
        })
        .map(|(key, _)| key.clone());
    if let Some(key) = map_without_doors.clone() {
        let doc = m47_v1_open_map(&mut h, &key);
        w2_settle_thumbs(&mut h);
        settle(&mut h);
        let map_doc = m47_v1_map_doc(&h, &doc).expect("map doc");
        assert!(
            map_doc
                .layer_entries
                .iter()
                .all(|entry| entry.role.as_deref() != Some("door_key")),
            "legacy door layer is hidden when the map has no door keys"
        );
        let clipped = h
            .app()
            .properties_dock
            .as_ref()
            .and_then(|props| props.size.as_ref().map(|size| size.clipped));
        if let Some(clipped) = clipped {
            assert!(
                !h.ui()[clipped].is_visible() && h.ui()[clipped].caption().is_empty(),
                "Map Properties does not show an empty clipped-entities line"
            );
        }
        failures.extend(visible_captions_problems(&mut h, "map editor"));
        m47_v1_close_all_docs(&mut h);
    }
    if let Some(key) = map_with_doors.clone() {
        let doc = m47_v1_open_map(&mut h, &key);
        w2_settle_thumbs(&mut h);
        settle(&mut h);
        let map_doc = m47_v1_map_doc(&h, &doc).expect("map doc");
        let doors = map_doc
            .layer_entries
            .iter()
            .find(|entry| entry.role.as_deref() == Some("door_key"))
            .expect("door key layer is shown when the map has door data");
        assert_eq!(doors.label, "Door Keys (old format)");
        failures.extend(visible_captions_problems(&mut h, "map with door keys"));
        m47_v1_close_all_docs(&mut h);
    }
    // Entity List warp rows use the source tile first and plain destination names.
    for (key, map) in &project.map_documents {
        let rows = crate::map_edit::entity_list::collect_entities(&project, key, map, &schema);
        if rows
            .iter()
            .any(|row| row.description.starts_with("Warp to "))
        {
            for row in rows
                .iter()
                .filter(|row| row.description.starts_with("Warp to "))
            {
                assert!(
                    row.caption.starts_with("Warp to ")
                        && row.detail().starts_with('(')
                        && row.detail().contains(", "),
                    "warp caption names the destination and detail holds the tile: {:?} / {:?}",
                    row.caption,
                    row.detail()
                );
                assert!(
                    !row.caption.contains("map_") && !row.description.contains("map_"),
                    "warp row has no raw map key: {:?} / {:?}",
                    row.caption,
                    row.description
                );
            }
            break;
        }
        let _ = key;
    }

    // Find results: plain field labels, friendly names, no raw keys.
    h.send(Msg::Find(FindMsg::QueryChanged("wraith".to_owned())));
    drive_find(&mut h);
    {
        let list = h.app().find.widgets.list;
        let rows = h.ui()[list].len().min(80);
        for row in 0..rows {
            let item = h.ui()[list].item(row);
            let caption = item.caption().to_owned();
            let matched = item.text(1).to_owned();
            assert!(
                !caption.contains(" \u{2014} "),
                "Find caption uses a plain separator: {caption:?}"
            );
            assert!(
                !has_snake_case(&caption),
                "Find caption has a raw key: {caption:?}"
            );
            if matches!(
                h.app().find.results.get(h.app().find.view_rows.get(row).copied().unwrap_or(usize::MAX)),
                Some(found) if matches!(found.location, eostudio_core::search::SearchLocation::Record { path: None, .. })
            ) {
                assert!(
                    !has_snake_case(&matched),
                    "Find key match shows a humanised text: {matched:?}"
                );
            }
        }
    }
    settle(&mut h);
    failures.extend(visible_captions_problems(&mut h, "find results"));

    // Problems: plain categories and names in messages, raw code only in tooltip.
    {
        let view = h.app().problem_state.view.clone();
        let list = h.app().problems_list;
        let columns: Vec<String> = h.ui()[list]
            .columns()
            .iter()
            .map(|column| column.caption().to_owned())
            .collect();
        assert_eq!(columns, ["Severity", "Category", "Location", "Message"]);
        for row in view.iter() {
            assert!(
                !row.category.contains('-') && !row.category.contains('_'),
                "problem category is plain: {:?}",
                row.category
            );
            assert!(!row.message.contains('`'), "no backticks: {}", row.message);
            assert!(!row.message.contains("..="), "no ranges: {}", row.message);
            assert!(
                !row.message.starts_with("Dangling reference"),
                "dangling messages resolve names: {}",
                row.message
            );
        }
        // Quest NPC behaviour ids are free rule ids, so the real fixture has
        // no dangling quest references after validation; the formatting of a
        // dangling-ref message is covered by the display unit test.
        if let Some(row) = view.iter().find(|row| row.problem.code == DANGLING_REF) {
            let tooltip = row.tooltip_text();
            assert!(
                tooltip.contains("Code: dangling-ref"),
                "the raw code stays in the tooltip: {tooltip}"
            );
        }
    }
    settle(&mut h);
    failures.extend(visible_captions_problems(&mut h, "problems"));

    // Build dialog summary (and Options recent list) use plain names.
    let target = Target {
        format: TargetFormat::Eoserv,
        output: "build/eoserv".to_owned(),
        id_policy: eostudio_core::idlock::IdPolicy::Stable,
        server_schema: Some(ServerSchema::Eoserv),
        engines: vec![SqlEngine::Sqlite],
    };
    let summary = crate::dialogs::build::target_summary(&target, "0.0.28");
    assert!(summary.contains("EOSERV / etheos"), "{summary}");
    assert!(!summary.contains("for eoserv."), "{summary}");
    assert!(summary.contains("EOSERV Server"), "{summary}");

    assert!(
        failures.is_empty(),
        "visible wording defects:\n{}",
        failures.join("\n")
    );
}

// ---------------------------------------------------------------------------
// Screenshot tour for manual review (ignored; writes ux-words-*.png)
// ---------------------------------------------------------------------------

fn capture_size(width: u32, height: u32, size: &str) {
    let Some((mut h, _temp, _hooks)) = open_app_with_target(
        &format!("ux-words-shots-{size}"),
        width as i32,
        height as i32,
    ) else {
        return;
    };
    let project = h.app().open.as_ref().expect("open").project.clone();
    let shot = |h: &mut Harness<App>, name: &str| {
        settle(h);
        save_app_screenshot(h, &format!("ux-words-{size}-{name}.png"));
    };

    // Item editor with the code-like size enum shown as a friendly label.
    let item_key = project
        .tables
        .get("items")
        .and_then(|items| {
            items.iter().find_map(|(key, record)| {
                (record.get("size") == Some(&Value::Enum("Size2x3".to_owned())))
                    .then(|| key.clone())
            })
        })
        .or_else(|| m47_v1_sorted_keys(&project, "items").first().cloned())
        .expect("item");
    let doc = m47_v1_open_record(&mut h, "items", &item_key);
    m47_v1_select_tab(&mut h, &doc, "General");
    w2_settle_thumbs(&mut h);
    shot(&mut h, "item");
    m47_v1_close_all_docs(&mut h);

    // Quest header + source chips.
    if let Some(key) = project.quests.keys().next().cloned() {
        let doc = DocKey::Quest(key);
        h.send(Msg::Document(DocumentMsg::Open(doc)));
        settle(&mut h);
        shot(&mut h, "quest");
        m47_v1_close_all_docs(&mut h);
    }

    // Strings + help headers.
    h.send(Msg::Document(DocumentMsg::Open(DocKey::Text(
        "strings/dat001.toml".to_owned(),
    ))));
    settle(&mut h);
    shot(&mut h, "strings");
    m47_v1_close_all_docs(&mut h);
    h.send(Msg::Document(DocumentMsg::Open(DocKey::Text(
        "help/index.txt".to_owned(),
    ))));
    settle(&mut h);
    shot(&mut h, "help");
    m47_v1_close_all_docs(&mut h);

    // Formulas.
    h.send(Msg::Document(DocumentMsg::Open(DocKey::Formulas)));
    settle(&mut h);
    let row = h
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
        });
    if let Some(row) = row {
        h.send(Msg::Formula(crate::msg::FormulaMsg::Select {
            doc: DocKey::Formulas,
            row,
        }));
    }
    shot(&mut h, "formulas");
    m47_v1_close_all_docs(&mut h);

    // Map with warps: layers, Entity List and Map Properties.
    let map_key = find_town_map(&project)
        .or_else(|| find_map_with_ground(&project))
        .or_else(|| project.map_documents.keys().next().cloned())
        .expect("map");
    let map_doc_key = m47_v1_open_map(&mut h, &map_key);
    w2_settle_thumbs(&mut h);
    shot(&mut h, "map-editor");
    if let Some(panel) = h.app().entity_list_dock.as_ref().map(|dock| dock.panel) {
        h.ui().activate_panel(panel);
        settle(&mut h);
        shot(&mut h, "map-entities");
    }
    if let Some(panel) = h.app().properties_dock.as_ref().map(|dock| dock.panel) {
        h.ui().activate_panel(panel);
        settle(&mut h);
        shot(&mut h, "map-properties");
    }
    let _ = map_doc_key;
    m47_v1_close_all_docs(&mut h);

    // Findings and Problems.
    let find_panel = h.app().find_panel;
    h.ui().show_panel(find_panel);
    h.ui().activate_panel(find_panel);
    h.send(Msg::Find(FindMsg::QueryChanged("wraith".to_owned())));
    drive_find(&mut h);
    settle(&mut h);
    shot(&mut h, "find");
    let problems_panel = h.app().problems_panel;
    h.ui().activate_panel(problems_panel);
    settle(&mut h);
    shot(&mut h, "problems");

    // Build dialog with a plain EOSERV / etheos summary.
    h.send(Msg::Menu(MenuMsg::BuildProject));
    settle(&mut h);
    if h.app().build_dialog.is_some() {
        shot(&mut h, "build");
        h.press_key(InputKey::Escape, Modifiers::NONE);
        settle(&mut h);
    }

    // Options dialog: recent project name + short path.
    h.send(Msg::Menu(MenuMsg::Options));
    settle(&mut h);
    if h.app().settings_dialog.is_some() {
        shot(&mut h, "options");
        h.press_key(InputKey::Escape, Modifiers::NONE);
        settle(&mut h);
    }

    // Git panel with a modified map row using its plain display name.
    let project_dir = h.app().open.as_ref().expect("open").path.clone();
    let map_path = project_dir
        .join("maps")
        .join(format!("{}.toml", map_key.as_str()));
    let mut map_text = fs::read_to_string(&map_path).unwrap_or_default();
    map_text.push_str("\n# changed for the UX words screenshot\n");
    let _ = fs::write(&map_path, map_text);
    let git_panel = h.app().git_panel;
    h.ui().activate_panel(git_panel);
    h.send(Msg::Git(crate::msg::GitMsg::Refresh));
    settle(&mut h);
    let deadline = Instant::now() + Duration::from_secs(20);
    while h.app().git.status_task.is_some() || h.app().git.rows.is_empty() {
        assert!(Instant::now() < deadline, "git status timed out");
        let _ = h.wait_for_message(Duration::from_millis(100));
    }
    settle(&mut h);
    shot(&mut h, "git");
}

#[test]
fn shell_and_dialog_captions_are_title_case_with_unicode_ellipsis() {
    let temp = TempDir::new("ux-words-captions");
    let config = temp.path.join("config");
    fs::create_dir_all(&config).expect("create test config directory");
    let _hooks = TestHooks::set(Some(config), None);
    let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
    maximize_main_form(&mut h);
    settle(&mut h);

    let visible_texts = |h: &mut Harness<App>| -> Vec<String> {
        let mut texts = Vec::new();
        for label in h.widgets::<bevel::Label>() {
            if h.widget_rect(label).is_some() {
                texts.push(h.ui()[label].caption().replace('&', ""));
            }
        }
        for button in h.widgets::<Button<Msg>>() {
            if h.widget_rect(button).is_some() {
                texts.push(button_text(&h.ui()[button]));
            }
        }
        for group in h.widgets::<bevel::GroupBox>() {
            if h.widget_rect(group).is_some() {
                texts.push(h.ui()[group].caption().to_owned());
            }
        }
        for check in h.widgets::<bevel::CheckBox<Msg>>() {
            if h.widget_rect(check).is_some() {
                texts.push(h.ui()[check].caption().replace('&', ""));
            }
        }
        for radio in h.widgets::<bevel::RadioButton<Msg>>() {
            if h.widget_rect(radio).is_some() {
                texts.push(h.ui()[radio].caption().replace('&', ""));
            }
        }
        texts
    };
    fn button_text(button: &Button<Msg>) -> String {
        button.caption().replace('&', "")
    }
    let assert_no_ascii_ellipsis = |context: &str, texts: &[String]| {
        for text in texts {
            assert!(
                !text.contains("..."),
                "{context}: visible caption uses three periods instead of an ellipsis: {text:?}"
            );
        }
    };

    // Welcome start page.
    let welcome = visible_texts(&mut h);
    assert!(
        welcome.iter().any(|text| text == "Recent Projects"),
        "welcome recent heading is Title Case: {welcome:?}"
    );
    assert!(
        welcome
            .iter()
            .any(|text| text.contains("Vanilla") && text.contains("REOSERV")),
        "welcome lists all export formats including REOSERV: {welcome:?}"
    );
    assert_no_ascii_ellipsis("welcome", &welcome);

    // Options: Title Case group captions and buttons matching Help's Reset Layout.
    h.send(Msg::Menu(crate::msg::MenuMsg::Options));
    settle(&mut h);
    assert!(h.app().settings_dialog.is_some(), "Options dialog opened");
    let options = visible_texts(&mut h);
    for expected in [
        "Default Folders",
        "Recent Projects",
        "Clear Recent",
        "Reset Layout",
    ] {
        assert!(
            options.iter().any(|text| text == expected),
            "Options shows {expected:?}: {options:?}"
        );
    }
    assert_no_ascii_ellipsis("Options", &options);
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);
    if h.app().settings_dialog.is_some() {
        h.send(Msg::Work(
            crate::dialogs::messages::WorkMsg::SettingsResult(bevel::ModalResult::Cancel),
        ));
        settle(&mut h);
    }

    // Help summary heading.
    h.send(Msg::Help(crate::msg::HelpMsg::Help));
    settle(&mut h);
    let help = visible_texts(&mut h);
    assert!(
        help.iter().any(|text| text == "Keyboard Shortcuts"),
        "Help shows the Keyboard Shortcuts heading: {help:?}"
    );
    assert_no_ascii_ellipsis("Help", &help);
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);

    // Dialog titles/buttons/labels use an ellipsis and plain labels.
    for (menu, dialog, open) in [
        (
            crate::msg::MenuMsg::NewProject,
            "new project",
            (|h: &Harness<App>| h.app().new_project_dialog.is_some()) as fn(&Harness<App>) -> bool,
        ),
        (
            crate::msg::MenuMsg::ImportProject,
            "import",
            |h: &Harness<App>| h.app().import_dialog.is_some(),
        ),
        (
            crate::msg::MenuMsg::OpenProject,
            "open project",
            |h: &Harness<App>| h.app().open_dialog,
        ),
    ] {
        h.send(Msg::Menu(menu));
        settle(&mut h);
        if open(&h) {
            let texts = visible_texts(&mut h);
            assert_no_ascii_ellipsis(dialog, &texts);
            if dialog == "import" {
                for expected in [
                    "Add Files\u{2026}",
                    "Add Folder\u{2026}",
                    "Project Folder:",
                    "Name:",
                    "Game Version:",
                ] {
                    assert!(
                        texts.iter().any(|text| text == expected),
                        "Import shows {expected:?}: {texts:?}"
                    );
                }
            }
            if dialog == "new project" {
                for expected in ["Game Version:", "Track Changes with Git"] {
                    assert!(
                        texts.iter().any(|text| text == expected),
                        "New Project shows {expected:?}: {texts:?}"
                    );
                }
            }
            if dialog == "open project" {
                for expected in ["Project Folder:", "Recent Projects:"] {
                    assert!(
                        texts.iter().any(|text| text == expected),
                        "Open Project shows {expected:?}: {texts:?}"
                    );
                }
            }
        }
        h.press_key(InputKey::Escape, Modifiers::NONE);
        settle(&mut h);
        if h.app().new_project_dialog.is_some() {
            h.send(Msg::Work(
                crate::dialogs::messages::WorkMsg::NewProjectResult(bevel::ModalResult::Cancel),
            ));
            settle(&mut h);
        }
        if h.app().import_dialog.is_some() {
            h.send(Msg::Work(crate::dialogs::messages::WorkMsg::ImportResult(
                bevel::ModalResult::Cancel,
            )));
            settle(&mut h);
        }
        if h.app().open_dialog {
            h.send(Msg::Project(crate::msg::ProjectMsg::OpenDialogResult(
                bevel::ModalResult::Cancel,
            )));
            settle(&mut h);
        }
    }

    // Commands and the Find Results dock tab: Title Case and unicode ellipsis.
    let find_panel = h.app().find_panel;
    assert_eq!(h.ui()[find_panel].caption(), "Find Results");
    for id in crate::shell::commands::CommandId::ALL {
        let spec = crate::shell::commands::spec_for(*id);
        assert!(
            !spec.caption.contains("..."),
            "command {id:?} uses an ellipsis: {:?}",
            spec.caption
        );
    }
    assert_eq!(
        crate::shell::commands::plain_caption(
            &crate::shell::commands::spec_for(crate::shell::commands::CommandId::GoTo).caption
        ),
        "Go To\u{2026}"
    );
}

#[test]
fn r6_map_brush_title_and_visible_text_keep_npc_caps() {
    let Some((mut h, _temp, _hooks)) = open_app("r6-npc-caps", 1024, 768) else {
        eprintln!("skipping r6_map_brush_title_and_visible_text_keep_npc_caps: test data missing");
        return;
    };
    let project = h.app().open.as_ref().expect("open").project.clone();
    let schema = project.map_schema().expect("maps schema").clone();
    let layer = schema
        .map
        .as_ref()
        .and_then(|map| {
            map.entity_layers
                .iter()
                .find(|layer| layer.role.as_deref() == Some("npc_spawn"))
        })
        .expect("NPC Spawn layer");
    let map_key = project.map_documents.keys().next().cloned().expect("map");
    let doc = m47_v1_open_map(&mut h, &map_key);
    w2_settle_thumbs(&mut h);
    settle(&mut h);
    h.send(Msg::Map(MapMsg::Edit {
        doc,
        edit: crate::map_edit::MapEditMsg::SetActiveLayer(
            crate::map_edit::layers::LayerId::Entity(layer.key.clone()),
        ),
    }));
    settle(&mut h);
    let title = {
        let palette = h.app().palette_dock.as_ref().expect("palette dock");
        palette
            .help_title
            .map(|label| h.ui()[label].caption().to_owned())
            .unwrap_or_default()
    };
    assert_eq!(
        title, "Brush: new NPC spawn",
        "the brush mode title keeps NPC uppercase"
    );
    let problems = visible_captions_problems(&mut h, "map NPC spawn brush");
    assert!(
        problems.is_empty(),
        "visible interface text has no lower-case npc word:\n{}",
        problems.join("\n")
    );
}

#[test]
fn options_clear_recent_stays_inside_its_group_frame() {
    let temp = TempDir::new("ux-options-clear-recent");
    let config = temp.path.join("config");
    fs::create_dir_all(&config).expect("create config directory");
    let _hooks = TestHooks::set(Some(config), None);
    let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
    maximize_main_form(&mut h);
    settle(&mut h);
    h.send(Msg::Menu(crate::msg::MenuMsg::Options));
    settle(&mut h);
    assert!(h.app().settings_dialog.is_some(), "Options dialog opened");
    let clear = h
        .widgets::<bevel::Button<Msg>>()
        .into_iter()
        .find(|button| h.ui()[*button].caption().replace('&', "") == "Clear Recent")
        .expect("Clear Recent button");
    let group = h
        .widgets::<bevel::GroupBox>()
        .into_iter()
        .find(|group| h.ui()[*group].caption() == "Recent Projects")
        .expect("Recent Projects group");
    let clear_rect = h.widget_rect(clear).expect("Clear Recent rect");
    let group_rect = h.widget_rect(group).expect("Recent Projects rect");
    assert!(
        clear_rect.right() <= group_rect.right() - 8,
        "Clear Recent stays clear of the group frame: button {clear_rect:?}, group {group_rect:?}"
    );
    assert!(
        clear_rect.x >= group_rect.x + 8
            && clear_rect.y >= group_rect.y + 8
            && clear_rect.bottom() <= group_rect.bottom() - 8,
        "Clear Recent has a margin on every side: button {clear_rect:?}, group {group_rect:?}"
    );
    let ok = h
        .widgets::<bevel::Button<Msg>>()
        .into_iter()
        .find(|button| h.ui()[*button].caption().replace('&', "") == "OK")
        .expect("Options OK button");
    let layout_group = h
        .widgets::<bevel::GroupBox>()
        .into_iter()
        .find(|group| h.ui()[*group].caption() == "Layout")
        .expect("Layout group");
    let ok_rect = h.widget_rect(ok).expect("OK rect");
    let layout_rect = h.widget_rect(layout_group).expect("Layout group rect");
    let gap = ok_rect.y - layout_rect.bottom();
    assert!(
        (8..=16).contains(&gap),
        "Options OK/Cancel sit a normal distance under the Layout group: gap {gap}, button {ok_rect:?}, group {layout_rect:?}"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);
    if h.app().settings_dialog.is_some() {
        h.send(Msg::Work(
            crate::dialogs::messages::WorkMsg::SettingsResult(bevel::ModalResult::Cancel),
        ));
        settle(&mut h);
    }
}

fn rust_string_literals(source: &str) -> Vec<String> {
    let bytes = source.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if c == b'/' && bytes.get(i + 1) == Some(&b'/') {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if c == b'/' && bytes.get(i + 1) == Some(&b'*') {
            i += 2;
            let mut depth = 1usize;
            while i < bytes.len() && depth > 0 {
                if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
                    depth += 1;
                    i += 2;
                } else if bytes[i] == b'*' && bytes.get(i + 1) == Some(&b'/') {
                    depth -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            continue;
        }
        // Raw strings: r"..." / r#"..."#, br#"..."#, cr#"..."#.
        let raw_prefix = match c {
            b'r' => Some(1usize),
            b'b' | b'c' if bytes.get(i + 1) == Some(&b'r') => Some(2usize),
            _ => None,
        };
        if let Some(mut prefix) = raw_prefix {
            let mut hashes = 0usize;
            while bytes.get(i + prefix) == Some(&b'#') {
                hashes += 1;
                prefix += 1;
            }
            if bytes.get(i + prefix) == Some(&b'"') {
                let start = i + prefix + 1;
                let mut end = start;
                let mut found = None;
                while end < bytes.len() {
                    if bytes[end] == b'"'
                        && bytes
                            .get(end + 1..end + 1 + hashes)
                            .is_some_and(|rest| rest.iter().all(|b| *b == b'#'))
                    {
                        found = Some(end);
                        break;
                    }
                    end += 1;
                }
                if let Some(end) = found {
                    out.push(String::from_utf8_lossy(&bytes[start..end]).into_owned());
                    i = end + 1 + hashes;
                } else {
                    i += prefix + 1;
                }
                continue;
            }
        }
        if c == b'"' {
            let start = i + 1;
            let mut end = start;
            let mut escaped = false;
            while end < bytes.len() {
                let b = bytes[end];
                if escaped {
                    escaped = false;
                } else if b == b'\\' {
                    escaped = true;
                } else if b == b'"' {
                    break;
                }
                end += 1;
            }
            if end >= bytes.len() {
                break;
            }
            out.push(String::from_utf8_lossy(&bytes[start..end]).into_owned());
            i = end + 1;
            continue;
        }
        if c == b'\'' {
            // Skip char literals; leave lifetimes alone.
            if let Some(rel) = bytes
                .get(i + 1..bytes.len().min(i + 9))
                .and_then(|rest| rest.iter().position(|b| *b == b'\''))
            {
                i += rel + 2;
                continue;
            }
        }
        i += 1;
    }
    out
}

fn toml_string_literals(source: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in source.lines() {
        let bytes = line.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'#' {
                break;
            }
            if bytes[i] != b'"' {
                i += 1;
                continue;
            }
            let start = i + 1;
            let mut end = start;
            let mut escaped = false;
            while end < bytes.len() {
                let b = bytes[end];
                if escaped {
                    escaped = false;
                } else if b == b'\\' {
                    escaped = true;
                } else if b == b'"' {
                    break;
                }
                end += 1;
            }
            if end >= bytes.len() {
                break;
            }
            out.push(String::from_utf8_lossy(&bytes[start..end]).into_owned());
            i = end + 1;
        }
    }
    out
}

fn strip_format_placeholders(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '{' {
            if chars.get(i + 1) == Some(&'{') {
                i += 2;
                continue;
            }
            if let Some(rel) = chars[i + 1..].iter().position(|c| *c == '}') {
                let end = i + 1 + rel;
                let inner: String = chars[i + 1..end].iter().collect();
                let placeholder = inner.is_empty()
                    || inner
                        .chars()
                        .next()
                        .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == ':');
                if placeholder {
                    i = end + 1;
                    continue;
                }
            }
            out.push('{');
            i += 1;
        } else if chars[i] == '}' && chars.get(i + 1) == Some(&'}') {
            i += 2;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

fn collect_files(dir: &std::path::Path, extension: &str, out: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_files(&path, extension, out);
        } else if path.extension().and_then(|ext| ext.to_str()) == Some(extension) {
            out.push(path);
        }
    }
}

#[test]
fn r5_source_strings_and_presets_use_american_spelling() {
    let crates_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates directory");
    let mut files = Vec::new();
    for entry in std::fs::read_dir(crates_dir)
        .expect("read crates directory")
        .flatten()
    {
        let src = entry.path().join("src");
        if src.is_dir() {
            collect_files(&src, "rs", &mut files);
        }
    }
    files.sort();
    let mut problems = Vec::new();
    let mut checked = 0usize;
    for path in &files {
        let path_text = path.to_string_lossy().replace('\\', "/");
        if path_text.ends_with("tests/ux_words.rs") {
            // This test's own British-spelling word list is not UI text.
            continue;
        }
        let source = std::fs::read_to_string(path).expect("read source file");
        let is_loss = path
            .to_string_lossy()
            .replace('\\', "/")
            .ends_with("eostudio-formats/src/loss.rs");
        let is_formulas = path
            .to_string_lossy()
            .replace('\\', "/")
            .ends_with("eostudio-core/src/eoserv_formulas.rs");
        for literal in rust_string_literals(&source) {
            checked += 1;
            if is_loss && literal == "normalised" {
                continue;
            }
            let mut text = strip_format_placeholders(&literal)
                .replace("drop-rate-normalised", " ")
                .replace("value-normalised", " ")
                .replace("field-normalised", " ");
            if is_formulas {
                text = text.replace("defence", " ");
            }
            if let Some(word) = british_spelling(&text) {
                problems.push(format!("{}: {word:?} in {literal:?}", path.display()));
            }
        }
    }
    let mut presets = Vec::new();
    collect_files(
        &crates_dir.join("eostudio-core").join("presets"),
        "toml",
        &mut presets,
    );
    presets.sort();
    for path in &presets {
        let source = std::fs::read_to_string(path).expect("read preset file");
        for literal in toml_string_literals(&source) {
            checked += 1;
            if let Some(word) = british_spelling(&literal) {
                problems.push(format!("{}: {word:?} in {literal:?}", path.display()));
            }
        }
    }
    assert!(
        checked > 1000,
        "the spelling scan covered source strings and presets ({checked} strings)"
    );
    assert!(
        problems.is_empty(),
        "source strings and presets use American spelling:\n{}",
        problems.join("\n")
    );
}

#[test]
#[ignore = "UX words screenshot tour (writes PNGs to target/review; run with --ignored)"]
fn ux_words_screenshots() {
    let Some(_) = eostudio_testdata::server() else {
        eprintln!("skipping ux_words_screenshots: server test data missing");
        return;
    };
    let Some(_) = eostudio_testdata::client() else {
        eprintln!("skipping ux_words_screenshots: client test data missing");
        return;
    };
    for (size, width, height) in [("1024", 1024u32, 768u32), ("1920", 1920u32, 1080u32)] {
        capture_size(width, height, size);
    }
}
