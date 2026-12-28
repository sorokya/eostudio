//! Project integration for the quest language core (M8 task B).
//!
//! This module is the glue between [`Project`] and `eostudio-quest`: it implements
//! [`QuestEnv`] over the project model, converts typed numeric arguments to symbolic
//! references on import, substitutes locked ids on export, and collects the typed
//! references a quest source makes for the [`crate::index::RefIndex`].
//!
//! Design references: DESIGN.md §4.4 (quest sources and symbolic references), §6.6
//! (quest editor), D20 (quest NPCs and behaviour ids).

use eostudio_quest::{
    ArgValue, CallKind, Catalog, Dialect, ParamType, QuestEnv, RefCandidate, RefKind, SymbolicRef,
    TextEdit, parse,
};

use crate::keys::Key;
use crate::project::{Project, QuestDialect, QuestSource};
use crate::record::{Record, RefValue, Value};
use crate::schema::{Field, FieldRef, FieldType, Role, Schema};

/// Converts the project's quest dialect enum to the language crate's dialect.
pub fn language_dialect(dialect: QuestDialect) -> Dialect {
    match dialect {
        QuestDialect::Original => Dialect::Original,
        QuestDialect::EoPlus => Dialect::EoPlus,
    }
}

/// The project table behind a symbolic-reference kind.
pub fn table_for_ref_kind(kind: RefKind) -> &'static str {
    match kind {
        RefKind::Item => "items",
        // NPC record ids and quest NPC behaviour ids are both keys in `npcs`.
        RefKind::Npc => "npcs",
        RefKind::Map => "maps",
        RefKind::Class => "classes",
        RefKind::Spell => "spells",
        RefKind::Quest => "quests",
    }
}

/// The symbolic-reference kind for a project table, when it can appear in a quest source.
pub fn ref_kind_for_table(table: &str) -> Option<RefKind> {
    match table {
        "items" => Some(RefKind::Item),
        "npcs" => Some(RefKind::Npc),
        "maps" => Some(RefKind::Map),
        "classes" => Some(RefKind::Class),
        "spells" => Some(RefKind::Spell),
        "quests" => Some(RefKind::Quest),
        _ => None,
    }
}

/// Project lookups for the quest language core (completion, quick fixes and analysis).
#[derive(Debug, Clone, Copy)]
pub struct ProjectQuestEnv<'a> {
    project: &'a Project,
}

impl<'a> ProjectQuestEnv<'a> {
    pub fn new(project: &'a Project) -> Self {
        Self { project }
    }
}

fn reference_table(
    reference: &FieldRef,
    fields: &[Field],
    schema: &Schema,
    record: &Record,
) -> Option<String> {
    match reference {
        FieldRef::Table(table) => Some(table.clone()),
        FieldRef::Polymorphic { by, map } => {
            let by_field = fields.iter().find(|field| field.name == *by)?;
            let FieldType::Enum { name } = &by_field.ty else {
                return None;
            };
            let variant = match record.get(by)? {
                Value::Enum(label) => label.clone(),
                Value::Int(number) => schema
                    .enum_def(name)
                    .and_then(|definition| definition.variant(*number))?
                    .to_owned(),
                _ => return None,
            };
            map.get(&variant).cloned()
        }
    }
}

/// Whether a field's effective roles and reference target make it a quest NPC
/// behaviour id (D20): the `behavior_id` role pointing at the `quests` table.
/// Such numbers are free rule ids, not broken links when no quest has that
/// number.
pub fn is_quest_behavior(roles: &[Role], target_table: Option<&str>) -> bool {
    roles.contains(&Role::BehaviorId) && target_table == Some("quests")
}

/// The numeric behaviour id used by quest rules for an NPC of the schema's quest
/// behaviour type (D20). The NPC's `behavior_id` field points at the quest table
/// for quest NPCs; its numeric value is the quest lock id (or the dangling raw id
/// that import kept).
pub fn npc_behavior_number(project: &Project, key: &Key) -> Option<i64> {
    let schema = project.schema("npcs")?;
    let record = project.tables.get("npcs")?.get(key)?;
    let field = schema
        .fields
        .iter()
        .find(|field| field.role(&Role::BehaviorId))?;
    let presentation = field.presentation_for(record);
    let reference = presentation.reference.as_ref()?;
    let table = reference_table(reference, &schema.fields, schema, record)?;
    if table != "quests" {
        return None;
    }
    let id = match record.get(&field.name)? {
        Value::Ref(RefValue::Key(quest_key)) => project
            .lock
            .table("quests")
            .and_then(|lock| lock.id_of(quest_key))
            .map(i64::from)?,
        Value::Ref(RefValue::Dangling(id)) => i64::from(*id),
        Value::Int(value) => *value,
        _ => return None,
    };
    (id > 0).then_some(id)
}

/// The deterministic NPC key whose quest behaviour id is `id`: the lowest NPC
/// record id when several NPCs share a behaviour id, so import and export stay
/// stable.
pub fn npc_key_for_behavior_number(project: &Project, id: i64) -> Option<Key> {
    if id <= 0 {
        return None;
    }
    let npcs = project.tables.get("npcs")?;
    let lock = project.lock.table("npcs");
    let record_id = |key: &Key| lock.and_then(|lock| lock.id_of(key)).unwrap_or(u32::MAX);
    let mut best: Option<(u32, &Key)> = None;
    for key in npcs.keys() {
        if npc_behavior_number(project, key) != Some(id) {
            continue;
        }
        let candidate = (record_id(key), key);
        if best.is_none_or(|(current_id, current_key)| {
            candidate.0 < current_id
                || (candidate.0 == current_id && candidate.1.as_str() < current_key.as_str())
        }) {
            best = Some(candidate);
        }
    }
    best.map(|(_, key)| key.clone())
}

fn key_from_reference(reference: &SymbolicRef) -> Option<Key> {
    Key::new(reference.key.clone()).ok()
}

fn record_display_name(project: &Project, table: &str, key: &Key) -> Option<String> {
    if table == "maps" {
        let map = project.map_documents.get(key)?;
        let schema = project.map_schema()?;
        return Some(crate::map_model::map_display_name(key, map, schema));
    }
    if table == "quests" {
        let source = project.quests.get(key)?;
        if let Some(title) = project
            .quest_meta
            .get(key)
            .map(|meta| meta.title.trim())
            .filter(|title| !title.is_empty())
        {
            return Some(title.to_owned());
        }
        return Some(
            quest_source_name(&source.text)
                .unwrap_or_else(|| crate::keys::plain_record_name("quests", key)),
        );
    }
    let record = project.tables.get(table)?.get(key)?;
    let schema = project.schema(table)?;
    let name = schema
        .fields
        .iter()
        .find(|field| field.role(&Role::Name))
        .and_then(|field| match record.get(&field.name) {
            Some(Value::Str(name)) if !name.trim().is_empty() => Some(name.clone()),
            _ => None,
        });
    Some(name.unwrap_or_else(|| crate::keys::plain_record_name(table, key)))
}

impl QuestEnv for ProjectQuestEnv<'_> {
    fn resolve_ref(&self, reference: &SymbolicRef, param: ParamType) -> Option<i64> {
        let key = key_from_reference(reference)?;
        let kind = param.ref_kind()?;
        if reference.kind != kind {
            return None;
        }
        if param == ParamType::NpcBehavior {
            return npc_behavior_number(self.project, &key);
        }
        self.project
            .lock
            .table(table_for_ref_kind(kind))
            .and_then(|lock| lock.id_of(&key))
            .map(i64::from)
    }

    fn format_ref(&self, param: ParamType, id: i64) -> Option<SymbolicRef> {
        if id <= 0 {
            return None;
        }
        let kind = param.ref_kind()?;
        if param == ParamType::NpcBehavior {
            let key = npc_key_for_behavior_number(self.project, id)?;
            return Some(SymbolicRef::new(kind, key.as_str()));
        }
        let id = u32::try_from(id).ok()?;
        let key = self
            .project
            .lock
            .table(table_for_ref_kind(kind))
            .and_then(|lock| lock.key_of(id))?;
        Some(SymbolicRef::new(kind, key.as_str()))
    }

    fn list_keys(&self, param: ParamType) -> Vec<RefCandidate> {
        let Some(kind) = param.ref_kind() else {
            return Vec::new();
        };
        let table = table_for_ref_kind(kind);
        let mut keys: Vec<Key> = if kind == RefKind::Map {
            self.project.map_documents.keys().cloned().collect()
        } else if kind == RefKind::Quest {
            self.project.quests.keys().cloned().collect()
        } else if param == ParamType::NpcBehavior {
            // Only quest NPCs have a quest behaviour id (D20).
            self.project
                .tables
                .get(table)
                .map(|records| {
                    records
                        .keys()
                        .filter(|key| npc_behavior_number(self.project, key).is_some())
                        .cloned()
                        .collect()
                })
                .unwrap_or_default()
        } else {
            self.project
                .tables
                .get(table)
                .map(|records| records.keys().cloned().collect())
                .unwrap_or_default()
        };
        keys.sort_by(|left, right| left.as_str().cmp(right.as_str()));
        keys.into_iter()
            .map(|key| {
                let display = record_display_name(self.project, table, &key);
                RefCandidate::new(key.into_string(), display)
            })
            .collect()
    }

    fn display_name(&self, reference: &SymbolicRef, param: ParamType) -> Option<String> {
        let key = key_from_reference(reference)?;
        let kind = param.ref_kind()?;
        if reference.kind != kind {
            return None;
        }
        let table = table_for_ref_kind(kind);
        let exists = if kind == RefKind::Map {
            self.project.map_documents.contains_key(&key)
        } else if kind == RefKind::Quest {
            self.project.quests.contains_key(&key)
        } else if param == ParamType::NpcBehavior {
            npc_behavior_number(self.project, &key).is_some()
        } else {
            self.project
                .tables
                .get(table)
                .is_some_and(|records| records.contains_key(&key))
        };
        exists.then(|| record_display_name(self.project, table, &key))?
    }

    fn catalog(&self) -> &Catalog {
        &self.project.quest_catalog
    }
}

/// The `questname "..."` title from a quest source, if present.
pub fn quest_source_name(text: &str) -> Option<String> {
    for line in text.lines() {
        let trimmed = line.trim_start();
        if trimmed.len() < "questname".len()
            || !trimmed[.."questname".len()].eq_ignore_ascii_case("questname")
        {
            continue;
        }
        let rest = trimmed["questname".len()..].trim_start();
        let Some(quote) = rest.chars().next().filter(|ch| *ch == '"' || *ch == '\'') else {
            continue;
        };
        let rest = &rest[quote.len_utf8()..];
        if let Some(end) = rest.find(quote) {
            let name = rest[..end].trim();
            if !name.is_empty() {
                return Some(name.to_owned());
            }
        }
    }
    None
}

/// One symbolic reference occurrence in a quest source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuestReferenceSite {
    pub reference: SymbolicRef,
    pub state: String,
    pub line: u32,
    pub span: eostudio_quest::Span,
}

/// Path text stored on a `Source::Quest` reference site: the state name, with
/// the call name in parentheses for quest-to-quest references
/// (`StartQuest`, `ResetQuest`, `SetQuestState`).
pub fn quest_site_path(state: &str, call: Option<&str>) -> String {
    match call {
        Some(call) => format!("{state} ({call})"),
        None => state.to_owned(),
    }
}

/// The state name part of a quest site path.
pub fn quest_site_state(path: &str) -> &str {
    path.rsplit_once(" (")
        .and_then(|(state, call)| call.ends_with(')').then_some(state))
        .unwrap_or(path)
}

/// The call label of a quest-to-quest site path, if any.
pub fn quest_site_call(path: &str) -> Option<&str> {
    let (_, call) = path.rsplit_once(" (")?;
    call.strip_suffix(')')
}

/// Collects every symbolic reference argument in a quest source, with its state and line.
pub fn quest_reference_sites(source: &str, dialect: Dialect) -> Vec<QuestReferenceSite> {
    let parsed = parse(source, dialect);
    quest_reference_sites_parsed(&parsed)
}

/// Collects the symbolic reference arguments from an already-parsed quest.
pub fn quest_reference_sites_parsed(
    parsed: &eostudio_quest::ParsedQuest,
) -> Vec<QuestReferenceSite> {
    let mut out = Vec::new();
    for state in &parsed.ast.states {
        for entry in &state.entries {
            for call in entry.calls() {
                for arg in &call.args {
                    if let ArgValue::Ref(reference) = &arg.value {
                        out.push(QuestReferenceSite {
                            reference: reference.clone(),
                            state: state.name.clone(),
                            line: parsed.line_col(arg.span.start).line,
                            span: arg.span,
                        });
                    }
                }
            }
        }
    }
    out
}

pub(crate) fn entry_calls_with_role(
    entry: &eostudio_quest::Entry,
) -> Vec<(&eostudio_quest::Call, CallKind)> {
    match entry.kind {
        eostudio_quest::EntryKind::Action | eostudio_quest::EntryKind::Else => entry
            .action
            .call()
            .map(|call| vec![(call, CallKind::Action)])
            .unwrap_or_default(),
        eostudio_quest::EntryKind::Rule
        | eostudio_quest::EntryKind::Goal
        | eostudio_quest::EntryKind::If
        | eostudio_quest::EntryKind::ElseIf => {
            let mut roles = Vec::new();
            if let Some(condition) = &entry.condition {
                roles.push((condition, CallKind::Rule));
            }
            if let Some(action) = entry.action.call() {
                roles.push((action, CallKind::Action));
            }
            roles
        }
    }
}

/// Converts typed numeric arguments in a quest source to symbolic references where the
/// catalogue knows the argument type and the id resolves in the project (DESIGN.md §4.4).
pub fn convert_numbers_to_refs(
    source: &str,
    dialect: Dialect,
    catalog: &Catalog,
    env: &dyn QuestEnv,
) -> String {
    convert_numbers_to_refs_counted(source, dialect, catalog, env).0
}

/// One typed numeric quest argument that a linking pass would convert: the
/// reference kind and the number it holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuestNumberLink {
    pub kind: &'static str,
    pub id: i64,
}

/// Converts typed numeric arguments to symbolic references and returns the new
/// source together with each converted place and number.
pub fn convert_numbers_to_refs_entries(
    source: &str,
    dialect: Dialect,
    catalog: &Catalog,
    env: &dyn QuestEnv,
) -> (String, Vec<QuestNumberLink>) {
    let parsed = parse(source, dialect);
    let mut edits: Vec<TextEdit> = Vec::new();
    let mut entries: Vec<QuestNumberLink> = Vec::new();
    for state in &parsed.ast.states {
        for entry in &state.entries {
            for (call, role) in entry_calls_with_role(entry) {
                let eostudio_quest::catalog::CallClassification::Valid(definition) =
                    catalog.classify_call(&call.name, role, dialect)
                else {
                    continue;
                };
                for (index, arg) in call.args.iter().enumerate() {
                    let Some(param) = definition.param(index) else {
                        break;
                    };
                    if param.ty.ref_kind().is_none() {
                        continue;
                    }
                    let ArgValue::Int(id) = &arg.value else {
                        continue;
                    };
                    if let Some(reference) = env.format_ref(param.ty, *id) {
                        edits.push(TextEdit::new(arg.span, reference.text()));
                        let kind = param
                            .ty
                            .ref_kind()
                            .map(|kind| kind.name())
                            .unwrap_or_else(|| param.ty.name());
                        entries.push(QuestNumberLink { kind, id: *id });
                    }
                }
            }
        }
    }
    if edits.is_empty() {
        (source.to_owned(), Vec::new())
    } else {
        (TextEdit::apply_all(source, &edits), entries)
    }
}

/// Converts typed numeric arguments to symbolic references and returns the new
/// source together with the number of arguments that changed.
pub fn convert_numbers_to_refs_counted(
    source: &str,
    dialect: Dialect,
    catalog: &Catalog,
    env: &dyn QuestEnv,
) -> (String, usize) {
    let (text, entries) = convert_numbers_to_refs_entries(source, dialect, catalog, env);
    (text, entries.len())
}

/// Substitutes every symbolic reference in a quest source with its numeric id, returning
/// an error message naming the unresolved reference.
pub fn substitute_refs(
    source: &str,
    dialect: Dialect,
    env: &dyn QuestEnv,
) -> Result<String, String> {
    let catalog = env.catalog();
    let parsed = parse(source, dialect);
    let mut edits: Vec<TextEdit> = Vec::new();
    for state in &parsed.ast.states {
        for entry in &state.entries {
            let calls = entry_calls_with_role(entry);
            let mut handled = Vec::new();
            for (call, role) in calls {
                let definition = match catalog.classify_call(&call.name, role, dialect) {
                    eostudio_quest::catalog::CallClassification::Valid(definition) => {
                        Some(definition)
                    }
                    _ => None,
                };
                for (index, arg) in call.args.iter().enumerate() {
                    let ArgValue::Ref(reference) = &arg.value else {
                        continue;
                    };
                    let param = definition
                        .and_then(|definition| definition.param(index))
                        .map(|param| param.ty)
                        .filter(|ty| ty.ref_kind().is_some())
                        .unwrap_or_else(|| ParamType::from_ref_kind(reference.kind));
                    let id = env
                        .resolve_ref(reference, param)
                        .ok_or_else(|| format!("unknown symbolic reference '{reference}'"))?;
                    edits.push(TextEdit::new(arg.span, id.to_string()));
                    handled.push(arg.span);
                }
            }
            // Refs in calls the catalogue does not know still substitute by kind.
            for call in entry.calls() {
                for arg in &call.args {
                    if handled.contains(&arg.span) {
                        continue;
                    }
                    if let ArgValue::Ref(reference) = &arg.value {
                        let param = ParamType::from_ref_kind(reference.kind);
                        let id = env
                            .resolve_ref(reference, param)
                            .ok_or_else(|| format!("unknown symbolic reference '{reference}'"))?;
                        edits.push(TextEdit::new(arg.span, id.to_string()));
                    }
                }
            }
        }
    }
    if edits.is_empty() {
        Ok(source.to_owned())
    } else {
        Ok(TextEdit::apply_all(source, &edits))
    }
}

/// Rewrites a symbolic reference to one target table/key inside a quest source.
pub fn rename_ref_in_source(
    source: &str,
    dialect: Dialect,
    table: &str,
    old: &Key,
    new: &Key,
) -> String {
    let parsed = parse(source, dialect);
    let mut edits: Vec<TextEdit> = Vec::new();
    for state in &parsed.ast.states {
        for entry in &state.entries {
            for call in entry.calls() {
                for arg in &call.args {
                    if let ArgValue::Ref(reference) = &arg.value
                        && table_for_ref_kind(reference.kind) == table
                        && reference.key == old.as_str()
                    {
                        edits.push(TextEdit::new(
                            arg.span,
                            format!("@{}:{}", reference.kind.name(), new.as_str()),
                        ));
                    }
                }
            }
        }
    }
    if edits.is_empty() {
        source.to_owned()
    } else {
        TextEdit::apply_all(source, &edits)
    }
}

/// Converts a quest source in place when importing a Vanilla server folder.
pub fn convert_quest_source_for_import(source: &QuestSource, project: &Project) -> QuestSource {
    let env = ProjectQuestEnv::new(project);
    let dialect = language_dialect(source.dialect);
    let text = convert_numbers_to_refs(&source.text, dialect, &project.quest_catalog, &env);
    QuestSource {
        dialect: source.dialect,
        text,
    }
}

/// Renders a quest source for export by substituting locked ids for symbolic references.
pub fn export_quest_text(source: &QuestSource, project: &Project) -> Result<String, String> {
    let env = ProjectQuestEnv::new(project);
    substitute_refs(&source.text, language_dialect(source.dialect), &env)
}

#[cfg(test)]
mod tests {
    use super::*;
    use eostudio_quest::CallKind;

    use crate::keys::Key;
    use crate::project::{Project, QuestDialect, QuestSource, blank_record};
    use crate::record::{RefValue, Value};

    fn key(name: &str) -> Key {
        Key::new(name).unwrap()
    }

    fn add_npc(
        project: &mut Project,
        name: &str,
        display: &str,
        behavior: Option<Value>,
        id: Option<u32>,
    ) -> Key {
        let key = key(name);
        let npcs = project.schema("npcs").unwrap().clone();
        let mut record = blank_record(&npcs);
        record.insert("name".into(), Value::Str(display.into()));
        if let Some(behavior) = behavior {
            record.insert("type".into(), Value::Enum("Quest".into()));
            record.insert("behavior_id".into(), behavior);
        }
        if let Some(id) = id {
            project
                .lock
                .insert_if_missing("npcs", key.clone(), id)
                .unwrap();
        }
        project.insert_record("npcs", key.clone(), record);
        key
    }

    fn quest_project() -> Project {
        let mut project = Project::from_preset("0.3.x", "Quests").unwrap();
        project
            .lock
            .insert_if_missing("items", key("sword"), 42)
            .unwrap();
        project
            .lock
            .insert_if_missing("quests", key("tutorial"), 7)
            .unwrap();
        project
            .lock
            .insert_if_missing("npcs", key("guard"), 20)
            .unwrap();
        project
            .lock
            .insert_if_missing("spells", key("heal"), 3)
            .unwrap();

        let items = project.schema("items").unwrap().clone();
        let mut sword = blank_record(&items);
        sword.insert("name".into(), Value::Str("Wooden Sword".into()));
        project.insert_record("items", key("sword"), sword);

        let spells = project.schema("spells").unwrap().clone();
        let mut heal = blank_record(&spells);
        heal.insert("name".into(), Value::Str("Heal".into()));
        project.insert_record("spells", key("heal"), heal);

        let npcs = project.schema("npcs").unwrap().clone();
        let mut guard = blank_record(&npcs);
        guard.insert("name".into(), Value::Str("Aeven Guard".into()));
        guard.insert("type".into(), Value::Enum("Quest".into()));
        guard.insert(
            "behavior_id".into(),
            Value::Ref(RefValue::Key(key("tutorial"))),
        );
        project.insert_record("npcs", key("guard"), guard);

        let mut merchant = blank_record(&npcs);
        merchant.insert("name".into(), Value::Str("Merchant".into()));
        merchant.insert("type".into(), Value::Enum("Quest".into()));
        merchant.insert("behavior_id".into(), Value::Int(3));
        project.insert_record("npcs", key("merchant"), merchant);

        let mut villager = blank_record(&npcs);
        villager.insert("name".into(), Value::Str("Villager".into()));
        project.insert_record("npcs", key("villager"), villager);

        project.insert_quest(
            key("tutorial"),
            QuestSource {
                dialect: QuestDialect::Original,
                text: "state Begin\n{\n\taction GiveItem( 42 )\n}\n".to_owned(),
            },
        );
        project
    }

    #[test]
    fn project_quest_env_resolves_formats_lists_and_names() {
        let project = quest_project();
        let env = project.quest_env();
        let item = SymbolicRef::new(RefKind::Item, "sword");
        assert_eq!(env.resolve_ref(&item, ParamType::Item), Some(42));
        assert_eq!(
            env.format_ref(ParamType::Item, 42),
            Some(SymbolicRef::new(RefKind::Item, "sword"))
        );
        assert_eq!(
            env.display_name(&item, ParamType::Item).as_deref(),
            Some("Wooden Sword")
        );

        // One `@npc:` kind; the catalogue parameter type picks the number.
        let npc = SymbolicRef::new(RefKind::Npc, "guard");
        assert_eq!(env.resolve_ref(&npc, ParamType::Npc), Some(20));
        assert_eq!(
            env.format_ref(ParamType::Npc, 20),
            Some(SymbolicRef::new(RefKind::Npc, "guard"))
        );
        assert_eq!(
            env.display_name(&npc, ParamType::Npc).as_deref(),
            Some("Aeven Guard"),
            "KilledNpcs names the NPC record"
        );

        // D20: `npc_behavior` resolves the NPC's behaviour id (the linked quest id
        // for a quest NPC); the two namespaces never mix.
        assert_eq!(env.resolve_ref(&npc, ParamType::NpcBehavior), Some(7));
        assert_eq!(
            env.format_ref(ParamType::NpcBehavior, 7),
            Some(SymbolicRef::new(RefKind::Npc, "guard"))
        );
        assert_eq!(
            env.format_ref(ParamType::NpcBehavior, 3),
            Some(SymbolicRef::new(RefKind::Npc, "merchant"))
        );
        assert_eq!(
            env.resolve_ref(
                &SymbolicRef::new(RefKind::Npc, "merchant"),
                ParamType::NpcBehavior
            ),
            Some(3)
        );
        assert_eq!(
            env.display_name(&npc, ParamType::NpcBehavior).as_deref(),
            Some("Aeven Guard")
        );
        assert_eq!(
            env.list_keys(ParamType::NpcBehavior)
                .into_iter()
                .map(|candidate| candidate.key)
                .collect::<Vec<_>>(),
            vec!["guard".to_owned(), "merchant".to_owned()]
        );
        // A non-quest NPC is a valid record reference but has no behaviour id.
        let villager = SymbolicRef::new(RefKind::Npc, "villager");
        assert_eq!(env.resolve_ref(&villager, ParamType::Npc), None);
        assert_eq!(
            env.display_name(&villager, ParamType::NpcBehavior)
                .as_deref(),
            None
        );
        assert_eq!(
            env.list_keys(ParamType::Npc)
                .into_iter()
                .map(|candidate| candidate.key)
                .collect::<Vec<_>>(),
            vec![
                "guard".to_owned(),
                "merchant".to_owned(),
                "villager".to_owned()
            ]
        );

        let items = env.list_keys(ParamType::Item);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].key, "sword");
        assert_eq!(items[0].display.as_deref(), Some("Wooden Sword"));
        assert_eq!(
            env.catalog()
                .entry(CallKind::Action, "GiveItem")
                .map(|entry| entry.name.as_str()),
            Some("GiveItem")
        );
    }

    #[test]
    fn number_conversion_and_export_substitution_round_trip() {
        let project = quest_project();
        let env = project.quest_env();
        let catalog = &project.quest_catalog;
        let raw = "state Begin\n{\n\taction GiveItem( 42 )\n\taction AddNpcText( 7, \"hi\" )\n\taction AddNpcChat( 999, \"hi\" )\n\trule KilledNpcs( 20, 2 ) goto Begin\n\trule GotItems( 999 ) goto Begin\n}\n";
        let converted = convert_numbers_to_refs(raw, Dialect::Original, catalog, &env);
        assert!(converted.contains("GiveItem( @item:sword )"), "{converted}");
        assert!(
            converted.contains("AddNpcText( @npc:guard, \"hi\" )"),
            "{converted}"
        );
        assert!(
            converted.contains("KilledNpcs( @npc:guard, 2 )"),
            "{converted}"
        );
        assert!(!converted.contains("@npc_behavior"), "{converted}");
        // Unknown raw numbers (including an unknown behaviour id) stay literal
        // (and analysis warns on them).
        assert!(converted.contains("GotItems( 999 )"), "{converted}");
        assert!(
            converted.contains("AddNpcChat( 999, \"hi\" )"),
            "{converted}"
        );
        let analysis = eostudio_quest::analyze(&converted, Dialect::Original, catalog, Some(&env));
        assert!(
            analysis
                .warnings()
                .any(|warning| warning.message.contains("raw number 999")),
            "{:#?}",
            analysis.diagnostics
        );
        let substituted = substitute_refs(&converted, Dialect::Original, &env).unwrap();
        assert!(substituted.contains("GiveItem( 42 )"), "{substituted}");
        assert!(
            substituted.contains("AddNpcText( 7, \"hi\" )"),
            "{substituted}"
        );
        assert!(substituted.contains("KilledNpcs( 20, 2 )"), "{substituted}");
        assert!(!substituted.contains("@npc"), "{substituted}");

        let source = QuestSource {
            dialect: QuestDialect::Original,
            text: converted,
        };
        assert_eq!(export_quest_text(&source, &project).unwrap(), substituted);
    }

    #[test]
    fn renumbering_npc_records_and_behaviour_ids_rewrite_their_own_references() {
        let mut project = quest_project();
        let guard = key("guard");
        let behavior_source = QuestSource {
            dialect: QuestDialect::Original,
            text: "state Begin\n{\n\taction AddNpcChat( @npc:guard, \"hi\" )\n\taction AddNpcText( @npc:guard, \"hi\" )\n\trule TalkedToNpc( @npc:guard ) goto Begin\n\trule KilledNpcs( @npc:guard, 2 ) goto Begin\n}\n".to_owned(),
        };
        let export = |project: &Project| export_quest_text(&behavior_source, project).unwrap();

        let initial = export(&project);
        assert!(initial.contains("AddNpcChat( 7, \"hi\" )"), "{initial}");
        assert!(initial.contains("AddNpcText( 7, \"hi\" )"), "{initial}");
        assert!(initial.contains("TalkedToNpc( 7 )"), "{initial}");
        assert!(initial.contains("KilledNpcs( 20, 2 )"), "{initial}");

        // Renumbering the NPC record moves only KilledNpcs.
        project.lock.remove("npcs", &guard);
        project
            .lock
            .insert_if_missing("npcs", guard.clone(), 55)
            .unwrap();
        let renumbered = export(&project);
        assert!(renumbered.contains("KilledNpcs( 55, 2 )"), "{renumbered}");
        assert!(
            renumbered.contains("AddNpcChat( 7, \"hi\" )"),
            "{renumbered}"
        );
        assert!(
            renumbered.contains("AddNpcText( 7, \"hi\" )"),
            "{renumbered}"
        );
        assert!(renumbered.contains("TalkedToNpc( 7 )"), "{renumbered}");

        // Changing the NPC's behaviour id moves only the behaviour references.
        let npcs_schema = project.schema("npcs").unwrap().clone();
        let mut guard_record = blank_record(&npcs_schema);
        guard_record.insert("name".into(), Value::Str("Aeven Guard".into()));
        guard_record.insert("type".into(), Value::Enum("Quest".into()));
        guard_record.insert("behavior_id".into(), Value::Int(9));
        project.insert_record("npcs", guard, guard_record);
        let behavior_changed = export(&project);
        assert!(
            behavior_changed.contains("KilledNpcs( 55, 2 )"),
            "{behavior_changed}"
        );
        assert!(
            behavior_changed.contains("AddNpcChat( 9, \"hi\" )"),
            "{behavior_changed}"
        );
        assert!(
            behavior_changed.contains("AddNpcText( 9, \"hi\" )"),
            "{behavior_changed}"
        );
        assert!(
            behavior_changed.contains("TalkedToNpc( 9 )"),
            "{behavior_changed}"
        );
        assert!(!behavior_changed.contains("@npc"), "{behavior_changed}");
    }

    #[test]
    fn shared_behaviour_ids_pick_the_lowest_npc_record_id() {
        let mut project = quest_project();
        // Lower record id but lexically later key; the record id decides.
        add_npc(
            &mut project,
            "z_guard",
            "Z Guard",
            Some(Value::Int(7)),
            Some(15),
        );
        add_npc(
            &mut project,
            "a_guard",
            "A Guard",
            Some(Value::Int(7)),
            Some(30),
        );
        let env = project.quest_env();
        assert_eq!(
            env.format_ref(ParamType::NpcBehavior, 7),
            Some(SymbolicRef::new(RefKind::Npc, "z_guard"))
        );
        let raw = "state Begin\n{\n\taction AddNpcText( 7, \"hi\" )\n}\n";
        let converted =
            convert_numbers_to_refs(raw, Dialect::Original, &project.quest_catalog, &env);
        assert!(
            converted.contains("AddNpcText( @npc:z_guard, \"hi\" )"),
            "{converted}"
        );
        let source = QuestSource {
            dialect: QuestDialect::Original,
            text: converted,
        };
        let exported = export_quest_text(&source, &project).unwrap();
        assert!(exported.contains("AddNpcText( 7, \"hi\" )"), "{exported}");
    }

    #[test]
    fn npc_without_a_behaviour_id_is_a_plain_error_in_behaviour_arguments() {
        let mut project = quest_project();
        add_npc(&mut project, "zero", "Zero NPC", Some(Value::Int(0)), None);
        let env = project.quest_env();
        let analyze = |source: &str| {
            eostudio_quest::analyze(
                source,
                Dialect::Original,
                &project.quest_catalog,
                Some(&env),
            )
        };
        let good = analyze("state Begin\n{\n\taction AddNpcChat( @npc:guard, \"hi\" )\n}\n");
        assert!(good.diagnostics.is_empty(), "{:#?}", good.diagnostics);

        for (key, name) in [("villager", "Villager"), ("zero", "Zero NPC")] {
            let source =
                format!("state Begin\n{{\n\taction AddNpcChat( @npc:{key}, \"hi\" )\n}}\n");
            let analysis = analyze(&source);
            let error = analysis
                .errors()
                .find(|diagnostic| {
                    diagnostic.code == eostudio_quest::DiagnosticCode::MissingNpcBehavior
                })
                .unwrap_or_else(|| panic!("expected behavior error: {:#?}", analysis.diagnostics));
            assert_eq!(
                error.message,
                format!("{name} has no quest behavior id, so it can't be used in AddNpcChat")
            );
        }
        // The same NPC record reference is valid in a record-id rule.
        let record =
            analyze("state Begin\n{\n\trule KilledNpcs( @npc:villager, 1 ) goto Begin\n}\n");
        assert!(
            !record
                .errors()
                .any(|diagnostic| diagnostic.code
                    == eostudio_quest::DiagnosticCode::MissingNpcBehavior),
            "{:#?}",
            record.diagnostics
        );
    }

    #[test]
    fn renaming_an_npc_key_rewrites_record_and_behaviour_references() {
        let old = key("guard");
        let new = key("captain");
        let source = "state Begin\n{\n\taction AddNpcChat( @npc:guard, \"hi\" )\n\trule TalkedToNpc( @npc:guard ) goto Begin\n\trule KilledNpcs( @npc:guard, 2 ) goto Begin\n}\n";
        let renamed = rename_ref_in_source(source, Dialect::Original, "npcs", &old, &new);
        assert!(
            renamed.contains("AddNpcChat( @npc:captain, \"hi\" )"),
            "{renamed}"
        );
        assert!(renamed.contains("TalkedToNpc( @npc:captain )"), "{renamed}");
        assert!(
            renamed.contains("KilledNpcs( @npc:captain, 2 )"),
            "{renamed}"
        );
    }

    #[test]
    fn reference_sites_list_state_line_and_key() {
        let source = "state Begin\n{\n\taction GiveItem( @item:sword )\n\trule GotItems( @item:missing ) goto Begin\n}\n";
        let sites = quest_reference_sites(source, Dialect::Original);
        assert_eq!(sites.len(), 2);
        assert_eq!(sites[0].reference, SymbolicRef::new(RefKind::Item, "sword"));
        assert_eq!(sites[0].state, "Begin");
        assert_eq!(sites[0].line, 3);
        assert_eq!(sites[1].reference.key, "missing");
        assert_eq!(sites[1].line, 4);
    }

    #[test]
    fn quest_references_use_the_quest_kind_for_conversion_export_and_rename() {
        let mut project = quest_project();
        let other = key("caller");
        project
            .lock
            .insert_if_missing("quests", other.clone(), 9)
            .unwrap();
        project.insert_quest(
            other.clone(),
            QuestSource {
                dialect: QuestDialect::EoPlus,
                text: "main\n{\n\tquestname \"Caller\"\n\tversion 2\n}\n\nstate begin\n{\n\taction StartQuest( 7, \"begin\" )\n\taction ResetQuest(7)\n\taction SetQuestState( 7, \"begin\" )\n\taction End()\n}\n".to_owned(),
            },
        );
        let env = project.quest_env();
        let catalog = &project.quest_catalog;
        let start = catalog
            .entry(CallKind::Action, "StartQuest")
            .expect("StartQuest in catalog");
        let quest_param = start.param(0).expect("quest parameter").ty;
        assert_eq!(
            quest_param.name(),
            "quest",
            "quest parameter is a quest reference"
        );
        assert!(quest_param.is_reference());
        assert_eq!(
            env.format_ref(quest_param, 7),
            Some(SymbolicRef::new(
                SymbolicRef::parse("@quest:tutorial")
                    .expect("@quest parses")
                    .kind,
                "tutorial"
            ))
        );
        assert_eq!(
            env.list_keys(quest_param)
                .into_iter()
                .map(|candidate| candidate.key)
                .collect::<Vec<_>>(),
            vec!["caller".to_owned(), "tutorial".to_owned()]
        );
        assert_eq!(
            env.resolve_ref(&SymbolicRef::parse("@quest:tutorial").unwrap(), quest_param),
            Some(7)
        );

        let raw = project.quests[&other].text.clone();
        let converted = convert_numbers_to_refs(&raw, Dialect::EoPlus, catalog, &env);
        assert!(
            converted.contains("StartQuest( @quest:tutorial, \"begin\" )"),
            "{converted}"
        );
        assert!(
            converted.contains("ResetQuest(@quest:tutorial)"),
            "{converted}"
        );
        assert!(
            converted.contains("SetQuestState( @quest:tutorial, \"begin\" )"),
            "{converted}"
        );
        assert_eq!(
            convert_numbers_to_refs(&converted, Dialect::EoPlus, catalog, &env),
            converted,
            "conversion is idempotent"
        );

        let source = QuestSource {
            dialect: QuestDialect::EoPlus,
            text: converted.clone(),
        };
        let exported = export_quest_text(&source, &project).unwrap();
        assert!(
            exported.contains("StartQuest( 7, \"begin\" )"),
            "{exported}"
        );
        assert!(exported.contains("ResetQuest(7)"), "{exported}");
        assert!(
            exported.contains("SetQuestState( 7, \"begin\" )"),
            "{exported}"
        );

        // Renumbering the quest's locked id changes the exported number while
        // the source stays symbolic.
        project.lock.remove("quests", &key("tutorial"));
        project
            .lock
            .insert_if_missing("quests", key("tutorial"), 55)
            .unwrap();
        let renumbered = export_quest_text(&source, &project).unwrap();
        assert!(
            renumbered.contains("StartQuest( 55, \"begin\" )"),
            "{renumbered}"
        );
        project.lock.remove("quests", &key("tutorial"));
        project
            .lock
            .insert_if_missing("quests", key("tutorial"), 7)
            .unwrap();

        let renamed = rename_ref_in_source(
            &converted,
            Dialect::EoPlus,
            "quests",
            &key("tutorial"),
            &key("renamed"),
        );
        assert!(
            renamed.contains("StartQuest( @quest:renamed, \"begin\" )"),
            "{renamed}"
        );
        assert!(
            renamed.contains("SetQuestState( @quest:renamed, \"begin\" )"),
            "{renamed}"
        );

        project.insert_quest(
            other.clone(),
            QuestSource {
                dialect: QuestDialect::EoPlus,
                text: converted,
            },
        );
        let refs = crate::index::RefIndex::build(&project);
        let sites = refs.refs_to("quests", &key("tutorial"));
        let quest_sites: Vec<_> = sites
            .iter()
            .filter(|site| {
                matches!(
                    &site.source,
                    crate::index::Source::Quest { key } if key == &other
                )
            })
            .collect();
        assert_eq!(quest_sites.len(), 3, "{sites:?}");
        assert!(
            quest_sites
                .iter()
                .any(|site| site.path.as_str().contains("StartQuest"))
        );
        assert!(
            quest_sites
                .iter()
                .any(|site| site.path.as_str().contains("ResetQuest"))
        );
        assert!(
            quest_sites
                .iter()
                .any(|site| site.path.as_str().contains("SetQuestState"))
        );
    }

    #[test]
    fn a_quest_behaviour_number_without_a_quest_file_keeps_working() {
        let mut project = quest_project();
        // Quest NPC whose behaviour number 3 has no quest file; 3 is not in
        // the quest lock, but the quest text still resolves it to this NPC.
        add_npc(
            &mut project,
            "quest_giver",
            "Quest Giver",
            Some(Value::Ref(RefValue::Dangling(3))),
            Some(40),
        );
        let env = project.quest_env();
        let catalogs = &project.quest_catalog;
        let raw = "state Begin\n{\n\taction AddNpcText( 3, \"hi\" )\n\trule TalkedToNpc( 3 ) goto Begin\n}\n";
        let converted = convert_numbers_to_refs(raw, Dialect::Original, catalogs, &env);
        assert!(
            converted.contains("AddNpcText( @npc:merchant, \"hi\" )")
                || converted.contains("AddNpcText( @npc:quest_giver, \"hi\" )"),
            "behavior number without a quest still becomes @npc: {converted}"
        );
        assert!(
            converted.contains("TalkedToNpc( @npc:merchant )")
                || converted.contains("TalkedToNpc( @npc:quest_giver )"),
            "{converted}"
        );
        let source = QuestSource {
            dialect: QuestDialect::Original,
            text: converted,
        };
        let exported = export_quest_text(&source, &project).unwrap();
        assert!(exported.contains("AddNpcText( 3, \"hi\" )"), "{exported}");
        assert!(exported.contains("TalkedToNpc( 3 )"), "{exported}");
    }
}
