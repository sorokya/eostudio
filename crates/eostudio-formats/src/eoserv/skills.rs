//! EOSERV/etheos `skills.ini` mapping.
//!
//! Sources: `../etheos/data/skills.ini` format comments;
//! `../etheos/src/npc_data.cpp:181-236` (learn rows of 14 values:
//! spell,cost,level,class,4 required spells,6 stat requirements);
//! `../etheos/src/handlers/StatSkill.cpp:30-111` (what the fields mean);
//! eo-verity `docs/server/EOSERV_IMPORT.md` §5 (field for field).
//!
//! Field lookup is by schema roles only: `id`/`behavior_id`, `name`,
//! `skill_list`, the `spells`/`classes` references, `price`,
//! `level_requirement`, `skill_requirements`, `stats.*`, and
//! `min_level`/`max_level`. A missing role is reported.

use std::collections::BTreeMap;

use eostudio_core::keys::KeyAllocator;
use eostudio_core::project::Project;
use eostudio_core::record::{Record, Value, default_record};
use eostudio_core::schema::{Field, FieldType, Role, Stat};

use crate::ConflictPolicy;
use crate::conflict::{resolve_numbered_key, seed_lock};
use crate::loss::{LossAction, LossEntry, LossReport};

use super::ini::IniDocument;
use super::roles::{
    clamp_field_int, default_struct, field_int, field_list, field_str, find_role,
    list_struct_fields, require_ref, require_role,
};
use super::{EoservError, EoservImportReport, ExportIds, parse_int, split_list};

const FILE: &str = "skills.ini";
const TABLE: &str = "skill_masters";

#[derive(Debug, Clone, PartialEq, Eq)]
struct RawLearn {
    spell: i64,
    cost: i64,
    level: i64,
    class: i64,
    spell_reqs: [i64; 4],
    stats: [i64; 6], // str, int, wis, agi, con, cha
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct RawMaster {
    id: i64,
    name: Option<String>,
    learn: Option<Vec<RawLearn>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct UnknownEntry {
    line: usize,
    key: String,
    value: String,
}

struct ParsedSkills {
    masters: Vec<RawMaster>,
    unknown: Vec<UnknownEntry>,
}

fn master_mut(masters: &mut Vec<RawMaster>, id: i64) -> &mut RawMaster {
    if let Some(index) = masters.iter().position(|master| master.id == id) {
        return &mut masters[index];
    }
    masters.push(RawMaster {
        id,
        name: None,
        learn: None,
    });
    masters.last_mut().expect("just pushed")
}

fn parse_learn(file: &str, line: usize, value: &str) -> Result<Option<Vec<RawLearn>>, EoservError> {
    let parts = split_list(value);
    if parts.is_empty() {
        return Ok(Some(Vec::new()));
    }
    if !parts.len().is_multiple_of(14) {
        return Err(EoservError::line(
            file,
            line,
            format!(
                "learn list has {} value(s); expected groups of 14",
                parts.len()
            ),
        ));
    }
    let mut rows = Vec::with_capacity(parts.len() / 14);
    for chunk in parts.chunks(14) {
        let mut values = [0i64; 14];
        for (index, slot) in values.iter_mut().enumerate() {
            *slot = parse_int(chunk[index], file, line, "learn value")?;
        }
        rows.push(RawLearn {
            spell: values[0],
            cost: values[1],
            level: values[2],
            class: values[3],
            spell_reqs: [values[4], values[5], values[6], values[7]],
            stats: [
                values[8], values[9], values[10], values[11], values[12], values[13],
            ],
        });
    }
    Ok(Some(rows))
}

fn parse(doc: &IniDocument) -> Result<ParsedSkills, EoservError> {
    let mut masters = Vec::new();
    let mut unknown = Vec::new();
    for entry in doc.entries() {
        let key = entry.key().unwrap_or("");
        let value = entry.value().unwrap_or("");
        if key == "Version" {
            let _ = parse_int(value, FILE, entry.line, "Version")?;
            continue;
        }
        let Some((head, field)) = key.split_once('.') else {
            return Err(EoservError::line(
                FILE,
                entry.line,
                format!("malformed skill key `{key}` (expected `id.field`)"),
            ));
        };
        let id = parse_int(head, FILE, entry.line, "skill master id")?;
        let master = master_mut(&mut masters, id);
        match field {
            "name" => master.name = Some(value.to_owned()),
            "learn" => master.learn = parse_learn(FILE, entry.line, value)?,
            _ => unknown.push(UnknownEntry {
                line: entry.line,
                key: key.to_owned(),
                value: value.to_owned(),
            }),
        }
    }
    Ok(ParsedSkills { masters, unknown })
}

fn format_learn(rows: &[RawLearn]) -> Option<String> {
    if rows.is_empty() {
        return None;
    }
    let mut parts = Vec::new();
    for row in rows {
        parts.push(row.spell.to_string());
        parts.push(row.cost.to_string());
        parts.push(row.level.to_string());
        parts.push(row.class.to_string());
        for req in row.spell_reqs {
            parts.push(req.to_string());
        }
        for stat in row.stats {
            parts.push(stat.to_string());
        }
    }
    Some(parts.join(","))
}

fn baseline_entries(parsed: &ParsedSkills) -> BTreeMap<String, String> {
    let mut baseline = BTreeMap::new();
    for master in &parsed.masters {
        let prefix = master.id.to_string();
        if let Some(name) = &master.name {
            baseline.insert(format!("{prefix}.name"), name.clone());
        }
        if let Some(rows) = &master.learn {
            baseline.insert(
                format!("{prefix}.learn"),
                format_learn(rows).unwrap_or_default(),
            );
        }
    }
    baseline
}

fn report_unknown(unknown: &[UnknownEntry], report: &mut EoservImportReport) {
    for entry in unknown {
        report.losses.push(
            LossEntry::new(
                "unknown-ini-key",
                LossAction::Dropped,
                FILE,
                TABLE,
                entry.key.split('.').next().unwrap_or(""),
                entry.key.clone(),
                "EOSERV skills.ini has no field with this name; kept in the template only",
            )
            .old(entry.value.clone()),
        );
        let _ = entry.line;
    }
}

#[allow(clippy::too_many_arguments)]
fn clamp_i64(
    value: i64,
    min: i64,
    max: i64,
    file: &str,
    table: &str,
    record: &str,
    field: &str,
    report: &mut LossReport,
) -> i64 {
    if value < min || value > max {
        let used = value.clamp(min, max);
        report.push(
            LossEntry::new(
                "value-clamped",
                LossAction::Normalised,
                file,
                table,
                record,
                field,
                format!("value {value} is outside {min}..={max}; {used} is used"),
            )
            .old(value.to_string())
            .new_value(used.to_string()),
        );
        used
    } else {
        value
    }
}

fn set_stat_rows(
    subfields: &[Field],
    row: &mut Record,
    raw: &RawLearn,
    label: &str,
    report: &mut LossReport,
) {
    let wanted = [
        (Stat::Str, raw.stats[0]),
        (Stat::Intl, raw.stats[1]),
        (Stat::Wis, raw.stats[2]),
        (Stat::Agi, raw.stats[3]),
        (Stat::Con, raw.stats[4]),
        (Stat::Cha, raw.stats[5]),
    ];
    for (stat, value) in wanted {
        let role = Role::Stat(stat);
        if let Some(field) = require_role(
            subfields,
            &role,
            report,
            FILE,
            TABLE,
            label,
            &format!("skill row has no `{role}` role; requirement dropped"),
        ) {
            let value = clamp_field_int(field, value, FILE, TABLE, label, report);
            row.insert(field.name.clone(), Value::Int(value));
        }
    }
}

/// Imports `skills.ini` into the project's skill_masters table.
pub(crate) fn import(
    doc: &IniDocument,
    project: &mut Project,
    report: &mut EoservImportReport,
    policy: ConflictPolicy,
) -> Result<(), EoservError> {
    let parsed = parse(doc)?;
    report_unknown(&parsed.unknown, report);
    let schema = project
        .schema(TABLE)
        .cloned()
        .ok_or_else(|| EoservError::MissingSchema {
            table: TABLE.to_owned(),
        })?;
    let existing: Vec<eostudio_core::keys::Key> = project
        .tables
        .get(TABLE)
        .map(|records| records.keys().cloned().collect())
        .unwrap_or_default();
    let master_lock = project.lock.table(TABLE).cloned();
    let mut allocator = KeyAllocator::new(existing);
    let mut imported = 0usize;

    for master in &parsed.masters {
        let label = master.id.to_string();
        let id_field = schema
            .id_field()
            .or_else(|| find_role(&schema.fields, &Role::BehaviorId));
        if id_field.is_none() {
            super::roles::missing_role(
                &mut report.losses,
                FILE,
                TABLE,
                &label,
                "id",
                "schema has no field with the `id`/`behavior_id` role; trainer id not stored",
            );
        }
        let name_field = require_role(
            &schema.fields,
            &Role::Name,
            &mut report.losses,
            FILE,
            TABLE,
            &label,
            "schema has no field with the `name` role; trainer names are dropped",
        );
        let mut record = default_record(&schema);
        if let Some(field) = id_field {
            record.insert(field.name.clone(), Value::Int(master.id));
        }
        if let Some(field) = name_field {
            record.insert(
                field.name.clone(),
                Value::Str(master.name.clone().unwrap_or_default()),
            );
        }
        if let Some(field) = require_role(
            &schema.fields,
            &Role::MinLevel,
            &mut report.losses,
            FILE,
            TABLE,
            &label,
            "schema has no `min_level` role; EOSERV's 0 limit not stored",
        ) {
            record.insert(field.name.clone(), Value::Int(0));
        }
        if let Some(field) = require_role(
            &schema.fields,
            &Role::MaxLevel,
            &mut report.losses,
            FILE,
            TABLE,
            &label,
            "schema has no `max_level` role; EOSERV's 0 limit not stored",
        ) {
            record.insert(field.name.clone(), Value::Int(0));
        }
        if let Some(field) = require_ref(
            &schema.fields,
            "classes",
            &mut report.losses,
            FILE,
            TABLE,
            &label,
            "schema has no reference field to `classes`; EOSERV's 0 class limit not stored",
        ) {
            record.insert(field.name.clone(), Value::Int(0));
        }

        let skills_field = require_role(
            &schema.fields,
            &Role::SkillList,
            &mut report.losses,
            FILE,
            TABLE,
            &label,
            "schema has no field with the `skill_list` role; taught spells are dropped",
        );
        if let Some(field) = skills_field {
            let rows = master.learn.clone().unwrap_or_default();
            if rows.is_empty() && master.learn.is_some() {
                record.insert(field.name.clone(), Value::List(Vec::new()));
            } else {
                let mut values = Vec::with_capacity(rows.len());
                if let Some(subfields) = list_struct_fields(field) {
                    for raw in &rows {
                        let mut row = default_struct(&schema, subfields);
                        if let Some(sub) = require_ref(
                            subfields,
                            "spells",
                            &mut report.losses,
                            FILE,
                            TABLE,
                            &label,
                            "skill row has no reference field to `spells`; spell id dropped",
                        ) {
                            row.insert(sub.name.clone(), Value::Int(raw.spell));
                        }
                        if let Some(sub) = require_role(
                            subfields,
                            &Role::Price,
                            &mut report.losses,
                            FILE,
                            TABLE,
                            &label,
                            "skill row has no `price` role; price dropped",
                        ) {
                            let value = clamp_field_int(
                                sub,
                                raw.cost,
                                FILE,
                                TABLE,
                                &label,
                                &mut report.losses,
                            );
                            row.insert(sub.name.clone(), Value::Int(value));
                        }
                        if let Some(sub) = require_role(
                            subfields,
                            &Role::LevelRequirement,
                            &mut report.losses,
                            FILE,
                            TABLE,
                            &label,
                            "skill row has no `level_requirement` role; level requirement dropped",
                        ) {
                            let value = clamp_field_int(
                                sub,
                                raw.level,
                                FILE,
                                TABLE,
                                &label,
                                &mut report.losses,
                            );
                            row.insert(sub.name.clone(), Value::Int(value));
                        }
                        if let Some(sub) = require_ref(
                            subfields,
                            "classes",
                            &mut report.losses,
                            FILE,
                            TABLE,
                            &label,
                            "skill row has no reference field to `classes`; class requirement dropped",
                        ) {
                            let value = clamp_field_int(
                                sub,
                                raw.class,
                                FILE,
                                TABLE,
                                &label,
                                &mut report.losses,
                            );
                            row.insert(sub.name.clone(), Value::Int(value));
                        }
                        if let Some(sub) = require_role(
                            subfields,
                            &Role::SkillRequirements,
                            &mut report.losses,
                            FILE,
                            TABLE,
                            &label,
                            "skill row has no `skill_requirements` role; required spells dropped",
                        ) {
                            let (min, max) = match &sub.ty {
                                FieldType::List { item, .. } => match item.as_ref() {
                                    FieldType::Int { min, max } => (*min, *max),
                                    _ => (0, i64::MAX),
                                },
                                _ => (0, i64::MAX),
                            };
                            let values = raw
                                .spell_reqs
                                .iter()
                                .enumerate()
                                .map(|(index, value)| {
                                    Value::Int(clamp_i64(
                                        *value,
                                        min,
                                        max,
                                        FILE,
                                        TABLE,
                                        &label,
                                        &format!("{}[{index}]", sub.name),
                                        &mut report.losses,
                                    ))
                                })
                                .collect();
                            row.insert(sub.name.clone(), Value::List(values));
                        }
                        set_stat_rows(subfields, &mut row, raw, &label, &mut report.losses);
                        values.push(Value::Struct(row));
                    }
                } else {
                    super::roles::missing_role(
                        &mut report.losses,
                        FILE,
                        TABLE,
                        &label,
                        "skill_list",
                        "skill_list field is not a list of structs",
                    );
                }
                record.insert(field.name.clone(), Value::List(values));
            }
        }

        let resolved = resolve_numbered_key(
            master_lock.as_ref(),
            &mut allocator,
            master.name.as_deref().unwrap_or(""),
            "skill_master",
            u32::try_from(master.id).unwrap_or(0),
            &mut report.conflicts,
            policy,
        );
        if !resolved.write {
            continue;
        }
        let key = resolved.key;
        if master.id > 0 {
            seed_lock(&mut project.lock, TABLE, &key, master.id as u32)
                .map_err(EoservError::Lock)?;
        }
        let record = super::to_project_refs(&record, &schema, project);
        project.insert_record(TABLE, key, record);
        imported += 1;
    }
    report.counts.insert(TABLE.to_owned(), imported);
    project.mark_lock_dirty();
    Ok(())
}

fn managed_key(key: &str) -> bool {
    let Some((head, tail)) = key.split_once('.') else {
        return false;
    };
    head.parse::<i64>().is_ok() && matches!(tail, "name" | "learn")
}

fn export_int(
    field: &Field,
    record: &Record,
    target: Option<&str>,
    ids: &ExportIds,
    label: &str,
    losses: &mut LossReport,
) -> i64 {
    let value = record.get(&field.name);
    if field.reference.is_some() && target.is_some() {
        super::export_ref_id(
            value,
            target.unwrap_or(""),
            ids,
            field,
            FILE,
            TABLE,
            label,
            losses,
        )
    } else {
        match value {
            Some(Value::Int(value)) => *value,
            Some(Value::Enum(label)) => label.parse().unwrap_or(0),
            Some(Value::Ref(eostudio_core::record::RefValue::Dangling(id))) => i64::from(*id),
            _ => 0,
        }
    }
}

fn desired_entries(
    project: &Project,
    baseline: Option<&BTreeMap<String, String>>,
    ids: &ExportIds,
    losses: &mut LossReport,
) -> Vec<(String, String)> {
    let mut desired = Vec::new();
    let Some(schema) = project.schema(TABLE) else {
        super::roles::missing_role(
            losses,
            FILE,
            TABLE,
            "",
            "skill_masters",
            "project has no skill_masters schema; skills.ini is empty",
        );
        return desired;
    };
    let Some(records) = project.tables.get(TABLE) else {
        return desired;
    };
    let mut rows: Vec<(u32, &eostudio_core::keys::Key, &Record)> = Vec::new();
    for (key, record) in records {
        let Some(id) = project.lock.table(TABLE).and_then(|lock| lock.id_of(key)) else {
            super::roles::missing_role(
                losses,
                FILE,
                TABLE,
                key.as_str(),
                "id",
                "record has no locked id; skill master omitted from skills.ini",
            );
            continue;
        };
        rows.push((id, key, record));
    }
    rows.sort_by_key(|(id, key, _)| (*id, (*key).clone()));

    for (id, _key, record) in rows {
        let label = id.to_string();
        let name_field = require_role(
            &schema.fields,
            &Role::Name,
            losses,
            FILE,
            TABLE,
            &label,
            "schema has no field with the `name` role; skill master name omitted",
        );
        let name = name_field
            .and_then(|field| field_str(record, field))
            .unwrap_or("");
        let name_key = format!("{label}.name");
        if !name.is_empty() || baseline.is_some_and(|baseline| baseline.contains_key(&name_key)) {
            desired.push((name_key, name.to_owned()));
        }
        // EOSERV masters have no trainer-level limits: report non-zero values.
        for role in [Role::MinLevel, Role::MaxLevel] {
            if let Some(field) = require_role(
                &schema.fields,
                &role,
                losses,
                FILE,
                TABLE,
                &label,
                &format!("schema has no `{role}` role"),
            ) {
                let value = field_int(record, field).unwrap_or(0);
                if value != 0 {
                    losses.push(
                        LossEntry::new(
                            "field-normalised",
                            LossAction::Normalised,
                            FILE,
                            TABLE,
                            &label,
                            field.name.clone(),
                            "EOSERV skills.ini has no trainer level limit; 0 is stored",
                        )
                        .old(value.to_string())
                        .new_value("0"),
                    );
                }
            }
        }
        if let Some(field) = require_ref(
            &schema.fields,
            "classes",
            losses,
            FILE,
            TABLE,
            &label,
            "schema has no reference field to `classes`",
        ) {
            let value = field_int(record, field).unwrap_or(0);
            if value != 0 {
                losses.push(
                    LossEntry::new(
                        "field-normalised",
                        LossAction::Normalised,
                        FILE,
                        TABLE,
                        &label,
                        field.name.clone(),
                        "EOSERV skills.ini has no trainer class limit; 0 is stored",
                    )
                    .old(value.to_string())
                    .new_value("0"),
                );
            }
        }

        let skills_field = require_role(
            &schema.fields,
            &Role::SkillList,
            losses,
            FILE,
            TABLE,
            &label,
            "schema has no field with the `skill_list` role; taught spells omitted",
        );
        if let Some(field) = skills_field {
            let Some(subfields) = list_struct_fields(field) else {
                super::roles::missing_role(
                    losses,
                    FILE,
                    TABLE,
                    &label,
                    "skill_list",
                    "skill_list field is not a list of structs",
                );
                continue;
            };
            let mut parts = Vec::new();
            let list = field_list(record, field).unwrap_or(&[]);
            for element in list {
                let Value::Struct(row) = element else {
                    continue;
                };
                let spell = require_ref(
                    subfields,
                    "spells",
                    losses,
                    FILE,
                    TABLE,
                    &label,
                    "skill row has no reference field to `spells`; row omitted",
                );
                let Some(spell) = spell else {
                    continue;
                };
                let cost = require_role(
                    subfields,
                    &Role::Price,
                    losses,
                    FILE,
                    TABLE,
                    &label,
                    "skill row has no `price` role; row omitted",
                );
                let level = require_role(
                    subfields,
                    &Role::LevelRequirement,
                    losses,
                    FILE,
                    TABLE,
                    &label,
                    "skill row has no `level_requirement` role; row omitted",
                );
                let class = require_ref(
                    subfields,
                    "classes",
                    losses,
                    FILE,
                    TABLE,
                    &label,
                    "skill row has no reference field to `classes`; row omitted",
                );
                let (Some(cost), Some(level), Some(class)) = (cost, level, class) else {
                    continue;
                };
                parts.push(export_int(spell, row, Some("spells"), ids, &label, losses).to_string());
                parts.push(export_int(cost, row, None, ids, &label, losses).to_string());
                parts.push(export_int(level, row, None, ids, &label, losses).to_string());
                parts
                    .push(export_int(class, row, Some("classes"), ids, &label, losses).to_string());
                if let Some(field) = require_role(
                    subfields,
                    &Role::SkillRequirements,
                    losses,
                    FILE,
                    TABLE,
                    &label,
                    "skill row has no `skill_requirements` role; required spells omitted",
                ) {
                    let mut reqs = vec![0i64; 4];
                    if let Some(values) = field_list(row, field) {
                        for (index, value) in values.iter().take(4).enumerate() {
                            reqs[index] = match value {
                                Value::Int(id) => *id,
                                Value::Ref(eostudio_core::record::RefValue::Dangling(id)) => {
                                    i64::from(*id)
                                }
                                Value::Ref(eostudio_core::record::RefValue::Key(key)) => {
                                    ids.id_of("spells", key).map(i64::from).unwrap_or(0)
                                }
                                _ => 0,
                            };
                        }
                    }
                    for req in reqs {
                        parts.push(req.to_string());
                    }
                } else {
                    parts.extend([
                        "0".to_owned(),
                        "0".to_owned(),
                        "0".to_owned(),
                        "0".to_owned(),
                    ]);
                }
                let stats = [
                    Stat::Str,
                    Stat::Intl,
                    Stat::Wis,
                    Stat::Agi,
                    Stat::Con,
                    Stat::Cha,
                ];
                for stat in stats {
                    let role = Role::Stat(stat);
                    if let Some(field) = require_role(
                        subfields,
                        &role,
                        losses,
                        FILE,
                        TABLE,
                        &label,
                        &format!("skill row has no `{role}` role; requirement omitted"),
                    ) {
                        parts.push(export_int(field, row, None, ids, &label, losses).to_string());
                    } else {
                        parts.push("0".to_owned());
                    }
                }
            }
            let learn_key = format!("{label}.learn");
            if !parts.is_empty()
                || baseline.is_some_and(|baseline| baseline.contains_key(&learn_key))
            {
                desired.push((learn_key, parts.join(",")));
            }
        }
    }
    desired
}

/// Exports the project's skill masters as `skills.ini`.
pub(crate) fn export(
    project: &Project,
    template: Option<&IniDocument>,
    ids: &ExportIds,
    losses: &mut LossReport,
) -> Result<Vec<u8>, EoservError> {
    if let Some(doc) = template {
        let parsed = parse(doc)?;
        let baseline = baseline_entries(&parsed);
        let driver = desired_entries(project, Some(&baseline), ids, losses);
        Ok(doc.render_updates(&driver, &baseline, &managed_key)?)
    } else {
        let driver = desired_entries(project, None, ids, losses);
        let mut entries = vec![("Version".to_owned(), "2".to_owned())];
        entries.extend(driver);
        Ok(IniDocument::render_new(
            &[
                "Skill master information (EOSERV / etheos format).",
                "Version 2: ids are NPC vendor ids.",
            ],
            &entries,
        ))
    }
}
