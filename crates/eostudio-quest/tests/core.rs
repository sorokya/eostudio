//! Unit-style tests for diagnostics, completion, signature help, rename and translation.

use eostudio_quest::{
    Catalog, CompletionContext, CompletionItemKind, DiagnosticCode, Dialect, LossKind, ParamType,
    QuestEnv, RefCandidate, Severity, SymbolicRef, TextEdit, analyze, complete, find_references,
    goto_state, parse, rename_state, rename_state_in_source, signature_help, state_at, translate,
};

struct MockEnv {
    catalog: Catalog,
}

impl MockEnv {
    fn new() -> Self {
        Self {
            catalog: Catalog::default_catalog(),
        }
    }
}

impl QuestEnv for MockEnv {
    fn resolve_ref(&self, reference: &SymbolicRef, param: ParamType) -> Option<i64> {
        if reference.kind != param.ref_kind()? {
            return None;
        }
        match (param, reference.key.as_str()) {
            (ParamType::Item, "gold") => Some(1),
            (ParamType::Item, "sword") => Some(42),
            (ParamType::Npc, "guard") => Some(20),
            (ParamType::NpcBehavior, "guard") => Some(7),
            (ParamType::Map, "aeven") => Some(5),
            (ParamType::Class, "priest") => Some(2),
            (ParamType::Spell, "heal") => Some(3),
            (ParamType::Quest, "alpha") => Some(9),
            _ => None,
        }
    }

    fn format_ref(&self, param: ParamType, id: i64) -> Option<SymbolicRef> {
        let kind = param.ref_kind()?;
        match (param, id) {
            (ParamType::Item, 42) => Some(SymbolicRef::new(kind, "sword")),
            (ParamType::Npc, 20) => Some(SymbolicRef::new(kind, "guard")),
            (ParamType::NpcBehavior, 7) => Some(SymbolicRef::new(kind, "guard")),
            (ParamType::Quest, 9) => Some(SymbolicRef::new(kind, "alpha")),
            _ => None,
        }
    }

    fn list_keys(&self, param: ParamType) -> Vec<RefCandidate> {
        match param {
            ParamType::Item => vec![
                RefCandidate::new("sword", Some("Wooden Sword".to_owned())),
                RefCandidate::new("gold", Some("Gold".to_owned())),
            ],
            ParamType::Npc | ParamType::NpcBehavior => {
                vec![RefCandidate::new("guard", Some("Aeven Guard".to_owned()))]
            }
            ParamType::Map => vec![RefCandidate::new("aeven", Some("Aeven".to_owned()))],
            ParamType::Class => vec![RefCandidate::new("priest", None)],
            ParamType::Spell => vec![RefCandidate::new("heal", None)],
            ParamType::Quest => vec![RefCandidate::new("alpha", Some("Alpha Quest".to_owned()))],
            _ => Vec::new(),
        }
    }

    fn display_name(&self, reference: &SymbolicRef, param: ParamType) -> Option<String> {
        self.resolve_ref(reference, param)?;
        Some(reference.key.clone())
    }

    fn catalog(&self) -> &Catalog {
        &self.catalog
    }
}

fn catalog() -> Catalog {
    Catalog::try_default_catalog().expect("built-in catalog parses")
}

fn codes(source: &str, dialect: Dialect) -> Vec<DiagnosticCode> {
    let catalog = catalog();
    analyze(source, dialect, &catalog, None)
        .diagnostics
        .iter()
        .map(|diagnostic| diagnostic.code)
        .collect()
}

#[test]
fn catalogue_loads_with_citations_and_both_dialects() {
    let catalog = catalog();
    assert!(catalog.action_count() >= 30);
    assert!(catalog.rule_count() >= 25);
    for entry in catalog.entries() {
        assert!(!entry.doc.is_empty(), "{} has a doc", entry.name);
        assert!(!entry.source.is_empty(), "{} cites a source", entry.name);
        assert!(!entry.dialects.is_empty(), "{} has dialects", entry.name);
    }
    assert!(
        catalog
            .entry_for(
                eostudio_quest::CallKind::Action,
                "AddNpcText",
                Dialect::Original
            )
            .is_some()
    );
    assert!(
        catalog
            .entry_for(
                eostudio_quest::CallKind::Action,
                "AddNpcText",
                Dialect::EoPlus
            )
            .is_some()
    );
    assert!(
        catalog
            .entry_for(
                eostudio_quest::CallKind::Action,
                "SetState",
                Dialect::EoPlus
            )
            .is_some()
    );
    assert!(
        catalog
            .entry_for(
                eostudio_quest::CallKind::Action,
                "SetState",
                Dialect::Original
            )
            .is_none()
    );
    assert!(
        catalog
            .entry_for(
                eostudio_quest::CallKind::Action,
                "PlayMusic",
                Dialect::Original
            )
            .is_some()
    );
    assert!(
        catalog
            .entry_for(
                eostudio_quest::CallKind::Action,
                "PlayMusic",
                Dialect::EoPlus
            )
            .is_none()
    );
    let give_item = catalog
        .entry(eostudio_quest::CallKind::Action, "GiveItem")
        .expect("GiveItem");
    assert_eq!(give_item.params[0].ty, ParamType::Item);
    assert_eq!(give_item.params[1].ty, ParamType::Int);
    assert!(give_item.params[1].optional);
    assert_eq!(give_item.params[1].default.as_deref(), Some("1"));
}

#[test]
fn catalogue_separates_npc_record_ids_from_quest_behaviour_ids() {
    let catalog = catalog();
    let param = |kind, name: &str, param: usize| {
        catalog
            .entry(kind, name)
            .unwrap_or_else(|| panic!("{name} in catalogue"))
            .params[param]
            .ty
    };
    // KilledNpcs compares args[0] with the NPC record id
    // (eo-verity server/src/game/Packets.cpp:6893-6904,9407,9864; etheos
    // src/npc.cpp:946, src/quest.cpp:1095-1107).
    assert_eq!(
        param(eostudio_quest::CallKind::Rule, "KilledNpcs", 0),
        ParamType::Npc
    );
    // Dialogue actions and TalkedToNpc use the quest NPC behaviour/vendor id
    // (etheos src/quest.cpp:421,1057; src/quest.cpp:86-89,118).
    for action in ["AddNpcText", "AddNpcInput", "AddNpcChat"] {
        assert_eq!(
            param(eostudio_quest::CallKind::Action, action, 0),
            ParamType::NpcBehavior,
            "{action}"
        );
    }
    assert_eq!(
        param(eostudio_quest::CallKind::Rule, "TalkedToNpc", 0),
        ParamType::NpcBehavior
    );
    // Items, maps, classes and spells are record ids.
    assert_eq!(
        param(eostudio_quest::CallKind::Action, "GiveItem", 0),
        ParamType::Item
    );
    assert_eq!(
        param(eostudio_quest::CallKind::Action, "SetMap", 0),
        ParamType::Map
    );
    assert_eq!(
        param(eostudio_quest::CallKind::Action, "SetClass", 0),
        ParamType::Class
    );
    assert_eq!(
        param(eostudio_quest::CallKind::Rule, "GotSpell", 0),
        ParamType::Spell
    );
}

#[test]
fn catalogue_merge_overrides_and_extends() {
    let base = catalog();
    let override_toml = r#"
[[actions]]
name = "AddNpcText"
dialects = ["eqf"]
doc = "Custom doc."
source = "custom"
params = [
  { name = "who", type = "npc_behavior" },
  { name = "text", type = "string" },
]

[[actions]]
name = "CustomAction"
dialects = ["eqf"]
doc = "A project extension."
source = "project"
params = [{ name = "flag", type = "int" }]
"#;
    let merged = base.merged(override_toml).expect("merge");
    let add = merged
        .entry(eostudio_quest::CallKind::Action, "AddNpcText")
        .expect("overridden");
    assert_eq!(add.doc, "Custom doc.");
    assert!(!add.supports(Dialect::Original));
    assert!(
        merged
            .entry_for(
                eostudio_quest::CallKind::Action,
                "CustomAction",
                Dialect::EoPlus
            )
            .is_some()
    );
    assert!(Catalog::from_toml("[[actions]]\nname = \"X\"\n").is_err());
    let invalid_type = r#"
[[actions]]
name = "X"
dialects = ["eqf"]
doc = "d"
source = "s"
params = [{ name = "p", type = "nonsense" }]
"#;
    assert!(base.merged(invalid_type).is_err());
}

#[test]
fn parse_reprint_is_lossless_with_comments_and_line_endings() {
    let source = "// header\r\nMain\r\n{\r\n\tquestname \"Q\" // inline\r\n\tversion 2\r\n}\r\n\r\nstate Begin\r\n{\r\n\tdesc \"d\"\r\n}\r\n";
    let parsed = parse(source, Dialect::Original);
    assert!(!parsed.has_errors());
    assert_eq!(parsed.reprint(), source);
    assert_eq!(parsed.ast.states.len(), 1);
}

#[test]
fn parse_always_returns_ast_and_spans() {
    let source = "state begin { action Broken(1, } state next { rule Always() goto begin }";
    let parsed = parse(source, Dialect::EoPlus);
    assert!(parsed.has_errors());
    assert_eq!(parsed.ast.states.len(), 2);
    let diagnostic = &parsed.diagnostics[0];
    assert!(diagnostic.span.start <= diagnostic.span.end);
    assert!(diagnostic.line >= 1 && diagnostic.column >= 1);
    assert_eq!(parsed.reprint(), source);
}

#[test]
fn diagnostic_unknown_action_and_rule() {
    let source = "state begin { action Nope() rule Nada() goto begin }";
    let catalog = catalog();
    let analysis = analyze(source, Dialect::EoPlus, &catalog, None);
    assert!(
        analysis
            .diagnostics
            .iter()
            .any(|d| d.code == DiagnosticCode::UnknownAction && d.severity == Severity::Error)
    );
    assert!(
        analysis
            .diagnostics
            .iter()
            .any(|d| d.code == DiagnosticCode::UnknownRule && d.severity == Severity::Error)
    );
}

#[test]
fn diagnostic_argument_count_and_type() {
    assert!(
        codes("state begin { action GiveItem() }", Dialect::EoPlus)
            .contains(&DiagnosticCode::ArgumentCount)
    );
    assert!(
        codes("state begin { action AddNpcText(1) }", Dialect::EoPlus)
            .contains(&DiagnosticCode::ArgumentCount)
    );
    assert!(
        codes("state begin { action GiveItem(\"x\") }", Dialect::EoPlus)
            .contains(&DiagnosticCode::ArgumentType)
    );
    assert!(
        codes("state begin { action ShowHint(12) }", Dialect::EoPlus)
            .contains(&DiagnosticCode::ArgumentType)
    );
    assert!(
        codes(
            "state begin { action SetMap(@item:gold, 1, 2) }",
            Dialect::EoPlus
        )
        .contains(&DiagnosticCode::ArgumentType)
    );
}

#[test]
fn diagnostic_unknown_duplicate_and_unreachable_states() {
    assert!(
        codes(
            "state begin { rule Always() goto nowhere }",
            Dialect::EoPlus
        )
        .contains(&DiagnosticCode::UnknownState)
    );
    assert!(
        codes("state begin { } state begin { }", Dialect::EoPlus)
            .contains(&DiagnosticCode::DuplicateState)
    );
    let analysis = analyze(
        "state begin { } state island { }",
        Dialect::EoPlus,
        &catalog(),
        None,
    );
    let unreachable: Vec<_> = analysis
        .diagnostics
        .iter()
        .filter(|d| d.code == DiagnosticCode::UnreachableState)
        .collect();
    assert_eq!(unreachable.len(), 1);
    assert_eq!(unreachable[0].severity, Severity::Warning);
    assert!(unreachable[0].message.contains("island"));
}

#[test]
fn diagnostic_dialect_unsupported_features() {
    let original_if = codes(
        "state Begin { if Always() ShowHint(\"x\") }",
        Dialect::Original,
    );
    assert!(original_if.contains(&DiagnosticCode::DialectUnsupported));
    let original_setstate = codes(
        "state Begin { action SetState(\"Begin\") }",
        Dialect::Original,
    );
    assert!(original_setstate.contains(&DiagnosticCode::DialectUnsupported));
    let five_args = codes(
        "state Begin { action AddNpcText(1, \"a\", 3, 4, 5) }",
        Dialect::Original,
    );
    assert!(five_args.contains(&DiagnosticCode::DialectUnsupported));
    let eqf_playmusic = codes("state begin { action PlayMusic(1) }", Dialect::EoPlus);
    assert!(eqf_playmusic.contains(&DiagnosticCode::DialectUnsupported));
}

#[test]
fn diagnostic_raw_number_has_quick_fix_data() {
    let env = MockEnv::new();
    let source = "state begin { action GiveItem(42) rule KilledNpcs(20, 2) goto begin rule TalkedToNpc(7) goto begin }";
    let catalog = catalog();
    let analysis = analyze(source, Dialect::EoPlus, &catalog, Some(&env));
    let warnings: Vec<_> = analysis
        .diagnostics
        .iter()
        .filter(|d| d.code == DiagnosticCode::RawNumber)
        .collect();
    assert_eq!(warnings.len(), 3);
    assert!(warnings.iter().all(|d| d.severity == Severity::Warning));
    let item_fix = warnings[0]
        .quick_fix
        .as_ref()
        .expect("raw number carries quick-fix data");
    let convert = item_fix.convert_number.as_ref().expect("number data");
    assert_eq!(convert.param, ParamType::Item);
    assert_eq!(convert.id, 42);
    assert_eq!(item_fix.edits.len(), 1);
    assert_eq!(item_fix.edits[0].new_text, "@item:sword");
    let npc_fix = warnings[1].quick_fix.as_ref().expect("npc record fix");
    assert_eq!(
        npc_fix.convert_number.as_ref().expect("param").param,
        ParamType::Npc
    );
    assert_eq!(npc_fix.edits[0].new_text, "@npc:guard");
    let behavior_fix = warnings[2].quick_fix.as_ref().expect("npc behaviour fix");
    assert_eq!(
        behavior_fix.convert_number.as_ref().expect("param").param,
        ParamType::NpcBehavior
    );
    assert_eq!(behavior_fix.edits[0].new_text, "@npc:guard");

    // Without an environment the warning still carries the conversion data.
    let without_env = analyze(source, Dialect::EoPlus, &catalog, None);
    let warning = without_env
        .diagnostics
        .iter()
        .find(|d| d.code == DiagnosticCode::RawNumber)
        .expect("raw number warning");
    assert!(
        warning
            .quick_fix
            .as_ref()
            .and_then(|fix| fix.convert_number.as_ref())
            .is_some()
    );
}

#[test]
fn completion_global_main_and_state_positions() {
    let env = MockEnv::new();
    let catalog = catalog();

    let global = complete("", 0, Dialect::EoPlus, &catalog, Some(&env));
    assert_eq!(global.context, CompletionContext::Global);
    assert!(global.items.iter().any(|item| item.label == "main"));
    assert!(global.items.iter().any(|item| item.label == "state"));

    let main_src = "main { ";
    let main = complete(
        main_src,
        main_src.len(),
        Dialect::EoPlus,
        &catalog,
        Some(&env),
    );
    assert_eq!(main.context, CompletionContext::Main);
    assert!(main.items.iter().any(|item| item.label == "questname"));
    assert!(main.items.iter().any(|item| item.label == "hidden"));
    // Original main does not have hidden.
    let main_orig = complete(
        main_src,
        main_src.len(),
        Dialect::Original,
        &catalog,
        Some(&env),
    );
    assert!(!main_orig.items.iter().any(|item| item.label == "hidden"));

    let state_src = "state begin { rule Always() goto begin } state next { ";
    let state = complete(
        state_src,
        state_src.len(),
        Dialect::EoPlus,
        &catalog,
        Some(&env),
    );
    assert!(matches!(state.context, CompletionContext::State { ref name } if name == "next"));
    assert!(state.items.iter().any(|item| item.label == "action"));
    assert!(state.items.iter().any(|item| item.label == "elseif"));
}

#[test]
fn completion_actions_and_rules_valid_at_cursor() {
    let env = MockEnv::new();
    let catalog = catalog();

    let action_src = "state begin { action AddNpc";
    let action = complete(
        action_src,
        action_src.len(),
        Dialect::EoPlus,
        &catalog,
        Some(&env),
    );
    assert_eq!(action.context, CompletionContext::Action);
    assert!(
        action
            .items
            .iter()
            .all(|item| item.kind == CompletionItemKind::Action)
    );
    assert!(action.items.iter().any(|item| item.label == "AddNpcText"));
    assert!(action.items.iter().any(|item| item.label == "AddNpcInput"));
    assert!(!action.items.iter().any(|item| item.label == "GiveItem"));

    let rule_src = "state begin { rule Got";
    let rule = complete(
        rule_src,
        rule_src.len(),
        Dialect::EoPlus,
        &catalog,
        Some(&env),
    );
    assert_eq!(rule.context, CompletionContext::Rule);
    assert!(
        rule.items
            .iter()
            .all(|item| item.kind == CompletionItemKind::Rule)
    );
    assert!(rule.items.iter().any(|item| item.label == "GotItems"));

    // PlayMusic is original-only; SetState is EO+-only.
    let orig_action_src = "state Begin { action Play";
    let orig = complete(
        orig_action_src,
        orig_action_src.len(),
        Dialect::Original,
        &catalog,
        Some(&env),
    );
    assert!(orig.items.iter().any(|item| item.label == "PlayMusic"));
    let eqf_action_src = "state begin { action Set";
    let eqf = complete(
        eqf_action_src,
        eqf_action_src.len(),
        Dialect::EoPlus,
        &catalog,
        Some(&env),
    );
    assert!(eqf.items.iter().any(|item| item.label == "SetState"));
    assert!(!eqf.items.iter().any(|item| item.label == "PlayMusic"));

    // Original bare calls inside a state offer actions and rules.
    let bare_src = "state Begin { Show";
    let bare = complete(
        bare_src,
        bare_src.len(),
        Dialect::Original,
        &catalog,
        Some(&env),
    );
    assert!(matches!(bare.context, CompletionContext::State { .. }));
    assert!(bare.items.iter().any(|item| item.label == "ShowHint"));
}

#[test]
fn completion_rule_action_and_state_names() {
    let env = MockEnv::new();
    let catalog = catalog();
    let source = "state begin { rule TalkedToNpc(1)  } state next { }";
    let offset = source.find(")  ").expect("cursor spot") + 2;
    let after_rule = complete(source, offset, Dialect::EoPlus, &catalog, Some(&env));
    assert_eq!(after_rule.context, CompletionContext::RuleAction);
    assert!(after_rule.items.iter().any(|item| item.label == "goto"));
    assert!(after_rule.items.iter().any(|item| item.label == "ShowHint"));

    // After goto, state names.
    let goto_src = "state Begin { rule Always() goto nex } state Next { }";
    let offset = goto_src.find(" nex }").expect("goto target") + 4;
    let goto = complete(goto_src, offset, Dialect::Original, &catalog, Some(&env));
    assert_eq!(goto.context, CompletionContext::StateName);
    assert_eq!(goto.items.len(), 1);
    assert_eq!(goto.items[0].label, "Next");
    assert_eq!(goto.replace.text(goto_src), "nex");
}

#[test]
fn completion_typed_arguments_via_env() {
    let env = MockEnv::new();
    let catalog = catalog();

    let item_src = "state begin { action GiveItem(@it";
    let item = complete(
        item_src,
        item_src.len(),
        Dialect::EoPlus,
        &catalog,
        Some(&env),
    );
    assert_eq!(
        item.context,
        CompletionContext::Argument {
            function: "GiveItem".to_owned(),
            kind: eostudio_quest::CallKind::Action,
            index: 0,
            param: Some(ParamType::Item),
        }
    );
    // Env lists keys sorted: gold, sword.
    assert!(
        item.items
            .iter()
            .all(|entry| entry.kind == CompletionItemKind::Reference)
    );
    let labels: Vec<&str> = item
        .items
        .iter()
        .map(|entry| entry.label.as_str())
        .collect();
    assert_eq!(labels, vec!["@item:gold", "@item:sword"]);
    assert_eq!(item.replace.text(item_src), "@it");

    let item_src = "state begin { action GiveItem(";
    let item = complete(
        item_src,
        item_src.len(),
        Dialect::EoPlus,
        &catalog,
        Some(&env),
    );
    let labels: Vec<&str> = item
        .items
        .iter()
        .map(|entry| entry.label.as_str())
        .collect();
    assert_eq!(labels, vec!["@item:gold", "@item:sword"]);

    let npc_src = "state begin { action AddNpcText(@np";
    let npc = complete(
        npc_src,
        npc_src.len(),
        Dialect::EoPlus,
        &catalog,
        Some(&env),
    );
    assert_eq!(npc.items.len(), 1);
    assert_eq!(npc.items[0].label, "@npc:guard");
    assert_eq!(npc.replace.text(npc_src), "@np");

    let record_src = "state begin { rule KilledNpcs(@np";
    let record = complete(
        record_src,
        record_src.len(),
        Dialect::EoPlus,
        &catalog,
        Some(&env),
    );
    assert_eq!(record.items.len(), 1);
    assert_eq!(record.items[0].label, "@npc:guard");
    assert_eq!(record.replace.text(record_src), "@np");

    let state_src = "state begin { action SetState(\"ne\") } state next { }";
    let offset = state_src.find("\"ne\"").expect("string cursor") + 3;
    let state = complete(state_src, offset, Dialect::EoPlus, &catalog, Some(&env));
    assert!(matches!(
        state.context,
        CompletionContext::Argument {
            param: Some(ParamType::State),
            index: 0,
            ..
        }
    ));
    assert_eq!(state.items.len(), 1);
    assert_eq!(state.items[0].label, "next");
    assert_eq!(state.replace.text(state_src), "ne");

    // Coordinate argument exposes the parameter type for the map picker and offers no text.
    let coord_src = "state begin { rule EnterCoord(@map:aeven, ";
    let coord = complete(
        coord_src,
        coord_src.len(),
        Dialect::EoPlus,
        &catalog,
        Some(&env),
    );
    assert!(matches!(
        coord.context,
        CompletionContext::Argument {
            param: Some(ParamType::CoordX),
            index: 1,
            ..
        }
    ));
    assert!(coord.items.is_empty());
}

#[test]
fn signature_help_tracks_active_parameter() {
    let catalog = catalog();
    let source = "state begin { action AddNpcText(7, \"hi\") rule TalkedToNpc(7) goto begin }";
    let offset = source.find(", \"hi\"").expect("second arg") + 2;
    let help = signature_help(source, offset, Dialect::EoPlus, &catalog).expect("signature");
    assert_eq!(help.name, "AddNpcText");
    assert_eq!(help.kind, eostudio_quest::CallKind::Action);
    assert_eq!(help.active_parameter, Some(1));
    assert_eq!(help.parameters.len(), 2);
    assert_eq!(help.parameters[0].ty, ParamType::NpcBehavior);
    assert!(help.signature.contains("text: string"));
    assert!(help.supported);

    let rule_offset = source.find("TalkedToNpc(").expect("rule call") + "TalkedToNpc(".len();
    let rule_help =
        signature_help(source, rule_offset, Dialect::EoPlus, &catalog).expect("rule hint");
    assert_eq!(rule_help.name, "TalkedToNpc");
    assert_eq!(rule_help.kind, eostudio_quest::CallKind::Rule);
    assert_eq!(rule_help.active_parameter, Some(0));

    let optional_src = "state begin { action GiveItem(1, ";
    let optional = signature_help(optional_src, optional_src.len(), Dialect::EoPlus, &catalog)
        .expect("optional param hint");
    assert_eq!(optional.active_parameter, Some(1));
    assert!(optional.parameters[1].optional);

    let end_src = "state begin { action End(";
    let end_help =
        signature_help(end_src, end_src.len(), Dialect::EoPlus, &catalog).expect("End hint");
    assert_eq!(end_help.active_parameter, None);

    let map_src = "state begin { action SetMap(1, 2, ";
    let map_help =
        signature_help(map_src, map_src.len(), Dialect::EoPlus, &catalog).expect("coords");
    assert_eq!(map_help.active_parameter, Some(2));
    assert_eq!(map_help.parameters[2].ty, ParamType::CoordY);

    let unsupported_src = "state begin { action PlayMusic(";
    let unsupported = signature_help(
        unsupported_src,
        unsupported_src.len(),
        Dialect::EoPlus,
        &catalog,
    )
    .expect("catalogue still knows PlayMusic");
    assert!(!unsupported.supported);
    assert!(unsupported.dialect_note.contains("original"));

    assert!(signature_help("state begin { }", 16, Dialect::EoPlus, &catalog).is_none());
    assert!(signature_help("state begin { action Nope(", 27, Dialect::EoPlus, &catalog).is_none());
}

#[test]
fn goto_state_find_references_and_rename() {
    let source = "main { }\nstate begin { rule TalkedToNpc(1) goto next action SetState(\"next\") }\nstate next { rule Always() goto begin }\n";
    let parsed = parse(source, Dialect::EoPlus);
    assert!(!parsed.has_errors(), "{:#?}", parsed.diagnostics);

    let def_offset = source.find("state next").expect("next def") + "state ".len();
    let from_ref =
        goto_state(&parsed, source.find("goto next").expect("ref")).expect("goto location");
    assert_eq!(from_ref.name, "next");
    assert_eq!(from_ref.span, parsed.ast.states[1].name_span);
    let from_def = goto_state(&parsed, def_offset).expect("definition location");
    assert_eq!(from_def.name, "next");

    let refs = find_references(&parsed, "NEXT");
    // EO+ matches state names case-insensitively: definition, goto and SetState.
    assert_eq!(refs.len(), 3);
    assert!(
        refs.iter()
            .any(|occurrence| occurrence.kind == eostudio_quest::StateOccurrenceKind::Definition)
    );
    assert!(
        refs.iter()
            .any(|occurrence| occurrence.kind == eostudio_quest::StateOccurrenceKind::Goto)
    );
    assert!(
        refs.iter()
            .any(|occurrence| occurrence.kind == eostudio_quest::StateOccurrenceKind::SetState)
    );
    assert!(state_at(&parsed, def_offset).is_some());

    let edits = rename_state(&parsed, "next", "destination").expect("rename");
    assert_eq!(edits.len(), 3);
    let renamed = TextEdit::apply_all(source, &edits);
    assert_eq!(
        renamed,
        "main { }\nstate begin { rule TalkedToNpc(1) goto destination action SetState(\"destination\") }\nstate destination { rule Always() goto begin }\n"
    );
    assert!(rename_state(&parsed, "missing", "x").is_err());
    assert!(rename_state(&parsed, "next", "not valid").is_err());
    assert!(rename_state(&parsed, "next", "begin").is_err());

    let (renamed_again, _) =
        rename_state_in_source(source, Dialect::EoPlus, "next", "dest2").expect("in source");
    assert!(renamed_again.contains("state dest2"));
}

#[test]
fn rename_original_is_case_sensitive_and_respects_keywords() {
    let source = "state Begin { rule Always() goto End }\r\nstate End { action End() }\r\nstate begin { }\r\n";
    let parsed = parse(source, Dialect::Original);
    let edits = rename_state(&parsed, "End", "Finish").expect("rename");
    assert_eq!(edits.len(), 2);
    let renamed = TextEdit::apply_all(source, &edits);
    assert!(renamed.contains("goto Finish"));
    assert!(renamed.contains("state Finish"));
    assert!(renamed.contains("state begin"));
    assert!(rename_state(&parsed, "state", "x").is_err());
    // Case-sensitive: `begin` is a different state from `Begin`.
    let edits_lower = rename_state(&parsed, "begin", "lower").expect("rename lower");
    assert_eq!(edits_lower.len(), 1);
}

#[test]
fn translate_original_to_eoplus_adds_begin_and_sanitises_names() {
    let catalog = catalog();
    let source = "Main\r\n{\r\n\tquestname\t\"Q\"\r\n\tversion\t1\r\n}\r\n\r\nstate Start\r\n{\r\n\taction ShowHint(\"hello\");\r\n\tReset();\r\n\trule TalkedToNpc(1) goto Done-1\r\n}\r\n\r\nstate Done-1\r\n{\r\n\taction End();\r\n}\r\n";
    let result = translate(source, Dialect::Original, Dialect::EoPlus, &catalog);
    assert_eq!(
        result.text,
        translate(source, Dialect::Original, Dialect::EoPlus, &catalog).text
    );
    assert!(
        result
            .losses
            .iter()
            .any(|loss| loss.kind == LossKind::BeginStateAdded)
    );
    assert!(
        result
            .losses
            .iter()
            .any(|loss| loss.kind == LossKind::StateRenamed)
    );
    assert!(result.text.contains("state begin"));
    assert!(result.text.contains("state Done_1"));
    assert!(result.text.contains("goto Done_1"));
    assert!(result.text.contains("goto Start"));
    let parsed = parse(&result.text, Dialect::EoPlus);
    assert!(
        !parsed.has_errors(),
        "{:#?}\n{}",
        parsed.diagnostics,
        result.text
    );

    // No losses for a simple first-state-begin quest.
    let clean = translate(
        "Main\n{\n\tquestname \"Q\"\n\tversion 1\n}\nstate Begin\n{\n\taction ShowHint(\"hi\")\n\trule Always() goto Begin\n}\n",
        Dialect::Original,
        Dialect::EoPlus,
        &catalog,
    );
    assert!(clean.losses.is_empty(), "{:#?}", clean.losses);
    assert!(clean.text.contains("state Begin"));
}

#[test]
fn translate_eoplus_to_original_reports_losses() {
    let catalog = catalog();
    let source = r#"
main
{
	questname "Lossy"
	version 2.3
	hidden
	disabled
}

state begin
{
	desc "Try \"quoted\""
	action ShowHint("hello \"world\"")
	action SetState("next")
	rule TalkedToNpc(1) End()
}

state next
{
	goal GotItems(1) goto begin
	if IsClass(1) ShowHint("x")
	rule UsedItem(1) goto begin
	rule Always() GiveExp(4)
	action GiveItem(3)
}

state end
{
	action ShowHint("done")
}

state state
{
	action Nope()
}
"#;
    let result = translate(source, Dialect::EoPlus, Dialect::Original, &catalog);
    let kinds: Vec<LossKind> = result.losses.iter().map(|loss| loss.kind).collect();
    assert!(kinds.contains(&LossKind::TextSanitized));
    assert!(kinds.contains(&LossKind::HiddenDropped));
    assert!(kinds.contains(&LossKind::DisabledDropped));
    assert!(kinds.contains(&LossKind::VersionPacked));
    assert!(kinds.contains(&LossKind::BranchDropped));
    assert!(kinds.contains(&LossKind::UnsupportedRule));
    assert!(kinds.contains(&LossKind::RuleActionDropped));
    assert!(kinds.contains(&LossKind::GoalMarkerDropped));
    assert!(kinds.contains(&LossKind::StateRenamed));
    assert!(kinds.contains(&LossKind::UnsupportedAction));
    assert!(kinds.contains(&LossKind::SemanticNote));
    assert_eq!(
        result.losses,
        translate(source, Dialect::EoPlus, Dialect::Original, &catalog).losses
    );
    let parsed = parse(&result.text, Dialect::Original);
    let errors: Vec<_> = parsed.errors().collect();
    assert!(errors.is_empty(), "{errors:#?}\n{}", result.text);
    assert!(result.text.contains("Main\r\n"));
    assert!(result.text.contains("state state_state"));
    assert!(result.text.contains("hello 'world'"));
    assert!(result.text.contains("GiveItem(3, 1)"));
    assert!(kinds.contains(&LossKind::DefaultAdded));
    assert!(result.text.contains("goto next"));
    assert!(!result.text.contains("UsedItem"));
    assert!(!result.text.contains("IsClass"));
    assert!(!result.text.contains("GiveExp(4)"));
}

#[test]
fn translate_same_dialect_is_unchanged() {
    let catalog = catalog();
    let source = "// keep\r\nstate Begin { }\r\n";
    let result = translate(source, Dialect::Original, Dialect::Original, &catalog);
    assert_eq!(result.text, source);
    assert!(result.losses.is_empty());
}

#[test]
fn quest_references_are_typed_completed_parsed_and_warned() {
    let catalog = catalog();
    let parsed_ref = SymbolicRef::parse("@quest:alpha").expect("@quest:key parses");
    assert_eq!(parsed_ref.kind.name(), "quest");

    let start = catalog
        .entry(eostudio_quest::CallKind::Action, "StartQuest")
        .expect("StartQuest is catalogued");
    let quest_param = start.param(0).expect("quest parameter").ty;
    assert_eq!(quest_param.name(), "quest");
    assert!(quest_param.is_reference());
    for action in ["StartQuest", "ResetQuest", "SetQuestState"] {
        let entry = catalog
            .entry(eostudio_quest::CallKind::Action, action)
            .unwrap_or_else(|| panic!("{action} is catalogued"));
        assert_eq!(
            entry.param(0).expect("quest parameter").ty.name(),
            "quest",
            "{action}"
        );
    }

    // Both dialects parse @quest references without lexical errors.
    for (dialect, source) in [
        (
            Dialect::EoPlus,
            "main { questname \"Caller\" } state begin { action StartQuest(@quest:alpha) action End() }",
        ),
        (
            Dialect::Original,
            "state Begin { action SetQuestState(@quest:alpha, \"Begin\") }",
        ),
    ] {
        let parsed = parse(source, dialect);
        assert!(
            !parsed.has_errors(),
            "{dialect:?}: {:#?}",
            parsed.diagnostics
        );
        assert!(
            parsed.tokens.iter().any(|token| matches!(
                &token.kind,
                eostudio_quest::TokenKind::Ref(reference) if reference == &parsed_ref
            )),
            "{dialect:?}: @quest token kept"
        );
    }

    // Raw quest numbers warn and offer the symbolic form.
    let source = "main { questname \"Caller\" } state begin { action ResetQuest(42) action End() }";
    let analysis = analyze(source, Dialect::EoPlus, &catalog, None);
    let warning = analysis
        .warnings()
        .find(|diagnostic| diagnostic.code == DiagnosticCode::RawNumber)
        .unwrap_or_else(|| panic!("raw quest number warns: {:#?}", analysis.diagnostics));
    assert!(
        warning.message.contains("@quest:key"),
        "{}",
        warning.message
    );
}

#[test]
fn completion_offers_quest_references_for_quest_parameters() {
    let catalog = Catalog::try_default_catalog().unwrap();
    let env = MockEnv { catalog };
    let quest_param = env
        .catalog
        .entry(eostudio_quest::CallKind::Action, "StartQuest")
        .expect("StartQuest")
        .param(0)
        .expect("quest param")
        .ty;
    let keys = env.list_keys(quest_param);
    assert!(
        keys.iter().any(|candidate| candidate.key == "alpha"),
        "quest parameters list quest keys: {keys:?}"
    );
    let source = "main { questname \"Caller\" } state begin { action StartQuest() }";
    let offset = source.find("StartQuest(").unwrap() + "StartQuest(".len();
    let completion = complete(source, offset, Dialect::EoPlus, &env.catalog, Some(&env));
    assert!(
        completion
            .items
            .iter()
            .any(|item| item.insert_text == "@quest:alpha"),
        "completion offers @quest:alpha: {:?}",
        completion.items
    );
}
