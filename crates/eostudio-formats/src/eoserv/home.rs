//! EOSERV/etheos `home.ini` mapping.
//!
//! Sources: `../etheos/data/home.ini` format comments;
//! `../etheos/src/world.cpp:999-1080` (home fields, location/sleep, level and
//! race keys); `../etheos/src/npc_data.cpp:238-295` (innkeeper and questions);
//! `../etheos/src/handlers/Citizen.cpp:82-91` (sleep defaults to location);
//! eo-verity `docs/server/EOSERV_IMPORT.md` §5 (level.N tiers and etheos
//! race.N spawns are losses; the inn record carries name, spawn and sleep
//! points and up to three questions/answers).
//!
//! Mapping uses schema roles: `name`, `coord_map/x/y:spawn`,
//! `coord_map/x/y:sleep`, `question_list` with `question`/`answer` rows,
//! `alternate_spawn_level` and `sleep_cost`. A missing role is reported.

use std::collections::BTreeMap;

use eostudio_core::keys::KeyAllocator;
use eostudio_core::project::Project;
use eostudio_core::record::{Record, Value, default_record};
use eostudio_core::schema::{Field, Role, Schema};

use crate::ConflictPolicy;
use crate::conflict::{resolve_key, seed_lock};
use crate::loss::{LossAction, LossEntry, LossReport};

use super::ini::IniDocument;
use super::roles::{
    clamp_field_int, default_struct, field_int, field_list, field_str, find_role,
    list_struct_fields, require_role,
};
use super::{EoservError, EoservImportReport, ExportIds, parse_int};

const FILE: &str = "home.ini";
const TABLE: &str = "inns";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Coord {
    map: i64,
    x: i64,
    y: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct RawHome {
    id: String,
    name: Option<String>,
    location: Option<Coord>,
    sleep: Option<Coord>,
    innkeeper: Option<i64>,
    questions: [Option<String>; 3],
    answers: [Option<String>; 3],
}

impl RawHome {
    fn new(id: String) -> Self {
        Self {
            id,
            name: None,
            location: None,
            sleep: None,
            innkeeper: None,
            questions: [None, None, None],
            answers: [None, None, None],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct TierEntry {
    line: usize,
    kind: &'static str, // "level" or "race"
    number: i64,
    home: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct UnknownEntry {
    line: usize,
    key: String,
    value: String,
}

struct ParsedHomes {
    homes: Vec<RawHome>,
    tiers: Vec<TierEntry>,
    unknown: Vec<UnknownEntry>,
}

fn home_mut<'a>(homes: &'a mut Vec<RawHome>, id: &str) -> &'a mut RawHome {
    if let Some(index) = homes.iter().position(|home| home.id == id) {
        return &mut homes[index];
    }
    homes.push(RawHome::new(id.to_owned()));
    homes.last_mut().expect("just pushed")
}

fn parse_coord(file: &str, line: usize, value: &str, what: &str) -> Result<Coord, EoservError> {
    let parts: Vec<&str> = value.split(',').map(str::trim).collect();
    let map = if parts.first().is_some_and(|part| !part.is_empty()) {
        parse_int(parts[0], file, line, what)?
    } else if value.trim().is_empty() {
        0
    } else {
        return Err(EoservError::line(
            file,
            line,
            format!("invalid {what} `{}` (expected map, x, y)", value.trim()),
        ));
    };
    let x = if parts.get(1).is_some_and(|part| !part.is_empty()) {
        parse_int(parts[1], file, line, what)?
    } else {
        0
    };
    let y = if parts.get(2).is_some_and(|part| !part.is_empty()) {
        parse_int(parts[2], file, line, what)?
    } else {
        0
    };
    if parts.len() > 3 {
        return Err(EoservError::line(
            file,
            line,
            format!("invalid {what} `{}` (expected map, x, y)", value.trim()),
        ));
    }
    Ok(Coord { map, x, y })
}

fn parse(doc: &IniDocument) -> Result<ParsedHomes, EoservError> {
    let mut homes = Vec::new();
    let mut tiers = Vec::new();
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
                format!("malformed home key `{key}` (expected `name.field` or `level.N`/`race.N`)"),
            ));
        };
        if head == "level" || head == "race" {
            let kind = if head == "level" { "level" } else { "race" };
            let number = parse_int(field, FILE, entry.line, &format!("{kind} tier"))?;
            tiers.push(TierEntry {
                line: entry.line,
                kind,
                number,
                home: value.to_owned(),
            });
            // EOSERV creates/touches the referenced home.
            let _ = home_mut(&mut homes, value);
            continue;
        }
        let home = home_mut(&mut homes, head);
        match field {
            "name" => home.name = Some(value.to_owned()),
            "location" => home.location = Some(parse_coord(FILE, entry.line, value, "location")?),
            "sleep" => home.sleep = Some(parse_coord(FILE, entry.line, value, "sleep")?),
            "innkeeper" => home.innkeeper = Some(parse_int(value, FILE, entry.line, "innkeeper")?),
            other => {
                let mut handled = false;
                for prefix in ["question", "answer"] {
                    if let Some(index_text) = other.strip_prefix(prefix)
                        && let Ok(index) = index_text.parse::<usize>()
                        && (1..=3).contains(&index)
                    {
                        if prefix == "question" {
                            home.questions[index - 1] = Some(value.to_owned());
                        } else {
                            home.answers[index - 1] = Some(value.to_owned());
                        }
                        handled = true;
                        break;
                    }
                }
                if !handled {
                    unknown.push(UnknownEntry {
                        line: entry.line,
                        key: key.to_owned(),
                        value: value.to_owned(),
                    });
                }
            }
        }
    }
    Ok(ParsedHomes {
        homes,
        tiers,
        unknown,
    })
}

fn format_coord(coord: Coord) -> String {
    format!("{}, {}, {}", coord.map, coord.x, coord.y)
}

fn baseline_entries(parsed: &ParsedHomes) -> BTreeMap<String, String> {
    let mut baseline = BTreeMap::new();
    for home in &parsed.homes {
        // Marker so a home touched only by a dropped tier still counts as an
        // existing home when deciding whether to add an innkeeper line.
        baseline.insert(format!("{}.__home", home.id), String::new());
        if let Some(name) = &home.name {
            baseline.insert(format!("{}.name", home.id), name.clone());
        }
        if let Some(location) = home.location {
            baseline.insert(format!("{}.location", home.id), format_coord(location));
        }
        if let Some(sleep) = home.sleep {
            baseline.insert(format!("{}.sleep", home.id), format_coord(sleep));
        }
        if let Some(innkeeper) = home.innkeeper {
            baseline.insert(format!("{}.innkeeper", home.id), innkeeper.to_string());
        }
        for index in 0..3 {
            let n = index + 1;
            if let Some(question) = &home.questions[index] {
                baseline.insert(format!("{}.question{n}", home.id), question.clone());
            }
            if let Some(answer) = &home.answers[index] {
                baseline.insert(format!("{}.answer{n}", home.id), answer.clone());
            }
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
                "home.ini field has no counterpart in the project inn model; kept in the template only",
            )
            .old(entry.value.clone()),
        );
        let _ = entry.line;
    }
}

fn coord_field<'a>(
    fields: &'a [Field],
    group: &str,
    axis: CoordAxis,
    report: &mut LossReport,
    label: &str,
) -> Option<&'a Field> {
    let role = match axis {
        CoordAxis::Map => Role::CoordMap(Some(group.to_owned())),
        CoordAxis::X => Role::CoordX(Some(group.to_owned())),
        CoordAxis::Y => Role::CoordY(Some(group.to_owned())),
    };
    require_role(
        fields,
        &role,
        report,
        FILE,
        TABLE,
        label,
        &format!("schema has no `{role}` role; coordinate dropped"),
    )
}

#[derive(Clone, Copy)]
enum CoordAxis {
    Map,
    X,
    Y,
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

fn read_coord(
    schema: &Schema,
    record: &Record,
    group: &str,
    ids: &ExportIds,
    label: &str,
    losses: &mut LossReport,
) -> Option<Coord> {
    let map_field = coord_field(&schema.fields, group, CoordAxis::Map, losses, label)?;
    let x_field = coord_field(&schema.fields, group, CoordAxis::X, losses, label)?;
    let y_field = coord_field(&schema.fields, group, CoordAxis::Y, losses, label)?;
    Some(Coord {
        map: export_int(map_field, record, Some("maps"), ids, label, losses),
        x: export_int(x_field, record, None, ids, label, losses),
        y: export_int(y_field, record, None, ids, label, losses),
    })
}

fn write_coord(
    schema: &Schema,
    record: &mut Record,
    group: &str,
    coord: Option<Coord>,
    label: &str,
    report: &mut LossReport,
) {
    let Some(coord) = coord else {
        return;
    };
    if let Some(field) = coord_field(&schema.fields, group, CoordAxis::Map, report, label) {
        let value = clamp_field_int(field, coord.map, FILE, TABLE, label, report);
        record.insert(field.name.clone(), Value::Int(value));
    }
    if let Some(field) = coord_field(&schema.fields, group, CoordAxis::X, report, label) {
        let value = clamp_field_int(field, coord.x, FILE, TABLE, label, report);
        record.insert(field.name.clone(), Value::Int(value));
    }
    if let Some(field) = coord_field(&schema.fields, group, CoordAxis::Y, report, label) {
        let value = clamp_field_int(field, coord.y, FILE, TABLE, label, report);
        record.insert(field.name.clone(), Value::Int(value));
    }
}

/// Imports `home.ini` into the project's inns table.
pub(crate) fn import(
    doc: &IniDocument,
    project: &mut Project,
    report: &mut EoservImportReport,
    policy: ConflictPolicy,
) -> Result<(), EoservError> {
    let parsed = parse(doc)?;
    report_unknown(&parsed.unknown, report);
    for tier in &parsed.tiers {
        report.losses.push(
            LossEntry::new(
                "home-tier-dropped",
                LossAction::Dropped,
                FILE,
                TABLE,
                "",
                format!("{}.{}", tier.kind, tier.number),
                match tier.kind {
                    "level" => {
                        "EOSERV/etheos level.N home tiers are not carried; the inn model has one spawn and one alternate level"
                    }
                    _ => "etheos race.N spawn points are not carried; an inn has one spawn per home",
                },
            )
            .old(tier.home.clone()),
        );
        let _ = tier.line;
    }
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
    let existing_set: std::collections::BTreeSet<_> = existing.iter().cloned().collect();
    let home_lock = project.lock.table(TABLE).cloned();
    let mut allocator = KeyAllocator::new(existing);
    let mut claimed: std::collections::BTreeSet<eostudio_core::keys::Key> =
        std::collections::BTreeSet::new();
    let mut imported = 0usize;

    for (home_index, home) in parsed.homes.iter().enumerate() {
        let label = home.id.clone();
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
                "schema has no field with the `id`/`behavior_id` role; innkeeper id not stored",
            );
        }
        let name_field = require_role(
            &schema.fields,
            &Role::Name,
            &mut report.losses,
            FILE,
            TABLE,
            &label,
            "schema has no field with the `name` role; home name dropped",
        );
        let mut record = default_record(&schema);
        let innkeeper = home.innkeeper.unwrap_or(0);
        if let Some(field) = id_field {
            record.insert(field.name.clone(), Value::Int(innkeeper));
        }
        if let Some(field) = name_field {
            record.insert(
                field.name.clone(),
                Value::Str(home.name.clone().unwrap_or_default()),
            );
        }
        if let Some(field) = require_role(
            &schema.fields,
            &Role::SleepCost,
            &mut report.losses,
            FILE,
            TABLE,
            &label,
            "schema has no `sleep_cost` role; EOSERV's sleep charge (config driven) not stored",
        ) {
            record.insert(field.name.clone(), Value::Int(0));
        }
        let spawn = home.location.unwrap_or(Coord { map: 1, x: 0, y: 0 });
        write_coord(
            &schema,
            &mut record,
            "spawn",
            Some(spawn),
            &label,
            &mut report.losses,
        );
        write_coord(
            &schema,
            &mut record,
            "sleep",
            home.sleep,
            &label,
            &mut report.losses,
        );

        let has_questions =
            home.questions.iter().any(Option::is_some) || home.answers.iter().any(Option::is_some);
        if has_questions {
            let field = require_role(
                &schema.fields,
                &Role::QuestionList,
                &mut report.losses,
                FILE,
                TABLE,
                &label,
                "schema has no `question_list` role; home citizenship questions dropped",
            );
            if let Some(field) = field {
                if let Some(subfields) = list_struct_fields(field) {
                    let last = (0..3)
                        .filter(|index| {
                            home.questions[*index].is_some() || home.answers[*index].is_some()
                        })
                        .max()
                        .unwrap_or(0);
                    let mut values = Vec::with_capacity(last + 1);
                    for index in 0..=last {
                        let mut pair = default_struct(&schema, subfields);
                        if let Some(sub) = require_role(
                            subfields,
                            &Role::Question,
                            &mut report.losses,
                            FILE,
                            TABLE,
                            &label,
                            "question row has no `question` role; question dropped",
                        ) {
                            pair.insert(
                                sub.name.clone(),
                                Value::Str(home.questions[index].clone().unwrap_or_default()),
                            );
                        }
                        if let Some(sub) = require_role(
                            subfields,
                            &Role::Answer,
                            &mut report.losses,
                            FILE,
                            TABLE,
                            &label,
                            "question row has no `answer` role; answer dropped",
                        ) {
                            pair.insert(
                                sub.name.clone(),
                                Value::Str(home.answers[index].clone().unwrap_or_default()),
                            );
                        }
                        values.push(Value::Struct(pair));
                    }
                    record.insert(field.name.clone(), Value::List(values));
                } else {
                    super::roles::missing_role(
                        &mut report.losses,
                        FILE,
                        TABLE,
                        &label,
                        "question_list",
                        "question_list field is not a list of structs",
                    );
                    record.insert(field.name.clone(), Value::List(Vec::new()));
                }
            }
        }

        let number = innkeeper.try_into().ok().filter(|id: &u32| *id > 0);
        let key = if let Some(id) = number {
            let matched = home_lock
                .as_ref()
                .and_then(|lock| lock.key_of(id))
                .filter(|key| !claimed.contains(*key))
                .cloned();
            if let Some(existing_key) = matched {
                let _ = allocator.reserve(existing_key.clone());
                if !report.conflicts.decide(true, policy) {
                    continue;
                }
                existing_key
            } else {
                report.conflicts.decide(false, policy);
                allocator.allocate(&home.id, "inn", id)
            }
        } else {
            let Some(resolved) = resolve_key(
                &existing_set,
                &mut allocator,
                &home.id,
                "inn",
                (home_index as u32) + 1,
                &mut report.conflicts,
                policy,
            ) else {
                continue;
            };
            if claimed.contains(&resolved) {
                report.conflicts.decide(false, policy);
                // The conflict above was decided before we knew the key was
                // already claimed in this import; allocate a fresh unique key.
                allocator.allocate(&home.id, "inn", (home_index as u32) + 1)
            } else {
                resolved
            }
        };
        claimed.insert(key.clone());
        if innkeeper > 0 {
            seed_lock(&mut project.lock, TABLE, &key, innkeeper as u32)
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
    if head == "level" || head == "race" {
        return false;
    }
    if matches!(
        tail,
        "name"
            | "location"
            | "sleep"
            | "innkeeper"
            | "question1"
            | "question2"
            | "question3"
            | "answer1"
            | "answer2"
            | "answer3"
    ) {
        return true;
    }
    matches!(tail.strip_prefix("question"), Some(s) if matches!(s, "1" | "2" | "3"))
        || matches!(tail.strip_prefix("answer"), Some(s) if matches!(s, "1" | "2" | "3"))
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
            "inns",
            "project has no inns schema; home.ini is empty",
        );
        return desired;
    };
    let Some(records) = project.tables.get(TABLE) else {
        return desired;
    };
    let mut rows: Vec<(&eostudio_core::keys::Key, &Record)> = records.iter().collect();
    rows.sort_by_key(|(key, _)| (*key).clone());

    for (key, record) in rows {
        let label = key.as_str().to_owned();
        let existing_home = baseline.is_some_and(|baseline| {
            baseline
                .keys()
                .any(|candidate| candidate.starts_with(&format!("{label}.")))
        });
        let name_field = require_role(
            &schema.fields,
            &Role::Name,
            losses,
            FILE,
            TABLE,
            &label,
            "schema has no field with the `name` role; home name omitted",
        );
        let name = name_field
            .and_then(|field| field_str(record, field))
            .unwrap_or("");
        let name_key = format!("{label}.name");
        if !name.is_empty() || baseline.is_some_and(|baseline| baseline.contains_key(&name_key)) {
            desired.push((name_key, name.to_owned()));
        }
        if let Some(spawn) = read_coord(schema, record, "spawn", ids, &label, losses) {
            let location_key = format!("{label}.location");
            let is_default = spawn == (Coord { map: 1, x: 0, y: 0 });
            if !is_default || baseline.is_some_and(|baseline| baseline.contains_key(&location_key))
            {
                desired.push((location_key, format_coord(spawn)));
            }
        }
        if let Some(sleep) = read_coord(schema, record, "sleep", ids, &label, losses) {
            let sleep_key = format!("{label}.sleep");
            let is_zero = sleep == (Coord { map: 0, x: 0, y: 0 });
            if !is_zero || baseline.is_some_and(|baseline| baseline.contains_key(&sleep_key)) {
                desired.push((sleep_key, format_coord(sleep)));
            }
        }
        // `innkeeper` is the inn behaviour id in the lock. New homes get the
        // locked id; imported homes without an innkeeper stay without one.
        let locked_id = project
            .lock
            .table(TABLE)
            .and_then(|lock| lock.id_of(key))
            .map(i64::from);
        let innkeeper_key = format!("{label}.innkeeper");
        let baseline_has_key =
            baseline.is_some_and(|baseline| baseline.contains_key(&innkeeper_key));
        if let Some(id) = locked_id {
            if baseline.is_none() || baseline_has_key || !existing_home {
                desired.push((innkeeper_key, id.to_string()));
            }
        } else if baseline_has_key {
            // Keep an explicit zero if the source had one.
            desired.push((innkeeper_key, "0".to_owned()));
        }

        // EOSERV home.ini has no sleep cost or alternate spawn level tiers.
        if let Some(field) = require_role(
            &schema.fields,
            &Role::SleepCost,
            losses,
            FILE,
            TABLE,
            &label,
            "schema has no `sleep_cost` role",
        ) {
            let value = field_int(record, field).unwrap_or(0);
            if value != 0 {
                losses.push(
                    LossEntry::new(
                        "field-dropped",
                        LossAction::Dropped,
                        FILE,
                        TABLE,
                        &label,
                        field.name.clone(),
                        "EOSERV home.ini has no sleep cost; the server charges by its config",
                    )
                    .old(value.to_string()),
                );
            }
        }
        if let Some(field) = require_role(
            &schema.fields,
            &Role::AlternateSpawnLevel,
            losses,
            FILE,
            TABLE,
            &label,
            "schema has no `alternate_spawn_level` role",
        ) {
            let value = field_int(record, field).unwrap_or(0);
            if value != 0 {
                losses.push(
                    LossEntry::new(
                        "field-dropped",
                        LossAction::Dropped,
                        FILE,
                        TABLE,
                        &label,
                        field.name.clone(),
                        "EOSERV home.ini level.N tiers are not exported; the alternate spawn level is dropped",
                    )
                    .old(value.to_string()),
                );
            }
        }

        let question_field = require_role(
            &schema.fields,
            &Role::QuestionList,
            losses,
            FILE,
            TABLE,
            &label,
            "schema has no `question_list` role; questions omitted",
        );
        if let Some(field) = question_field {
            let Some(subfields) = list_struct_fields(field) else {
                super::roles::missing_role(
                    losses,
                    FILE,
                    TABLE,
                    &label,
                    "question_list",
                    "question_list field is not a list of structs",
                );
                continue;
            };
            let question_sub = require_role(
                subfields,
                &Role::Question,
                losses,
                FILE,
                TABLE,
                &label,
                "question row has no `question` role",
            );
            let answer_sub = require_role(
                subfields,
                &Role::Answer,
                losses,
                FILE,
                TABLE,
                &label,
                "question row has no `answer` role",
            );
            let list = field_list(record, field).unwrap_or(&[]);
            for (index, element) in list.iter().take(3).enumerate() {
                let Value::Struct(pair) = element else {
                    continue;
                };
                let n = index + 1;
                let qkey = format!("{label}.question{n}");
                let akey = format!("{label}.answer{n}");
                let question = question_sub
                    .and_then(|sub| field_str(pair, sub))
                    .unwrap_or("");
                let answer = answer_sub
                    .and_then(|sub| field_str(pair, sub))
                    .unwrap_or("");
                let pair_present =
                    baseline.is_none() && (!question.is_empty() || !answer.is_empty());
                if question_sub.is_some()
                    && (!question.is_empty()
                        || pair_present
                        || baseline.is_some_and(|baseline| baseline.contains_key(&qkey)))
                {
                    desired.push((qkey, question.to_owned()));
                }
                if answer_sub.is_some()
                    && (!answer.is_empty()
                        || pair_present
                        || baseline.is_some_and(|baseline| baseline.contains_key(&akey)))
                {
                    desired.push((akey, answer.to_owned()));
                }
            }
        }
    }
    desired
}

/// Exports the project's inns as `home.ini`.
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
                "Innkeeper/spawn point information (EOSERV / etheos format).",
                "Version 2: innkeeper ids are NPC vendor ids.",
            ],
            &entries,
        ))
    }
}
