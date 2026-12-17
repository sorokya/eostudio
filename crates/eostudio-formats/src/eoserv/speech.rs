//! EOSERV/etheos `speech.ini` mapping (etheos extension).
//!
//! Sources: `../etheos/data/speech.ini` (`id.frequency`, `id.chance`,
//! `id.speech.N`); `../etheos/src/npc_data.cpp:297-309` (contiguous
//! `speech.1`, `.2`, ...); `../etheos/src/npc.cpp:378-414` (speaks when its
//! chance succeeds); eo-verity `docs/server/EOSERV_IMPORT.md` §5 (rate =
//! chance percentage, one record per NPC; frequency is a loss because the
//! original's talk timing is fixed).

use std::collections::BTreeMap;

use eostudio_core::keys::KeyAllocator;
use eostudio_core::project::Project;
use eostudio_core::record::{Record, RefValue, Value, default_record};
use eostudio_core::schema::{Field, Role, Schema};

use crate::ConflictPolicy;
use crate::conflict::resolve_key;
use crate::loss::{LossAction, LossEntry, LossReport};

use super::ini::IniDocument;
use super::roles::{default_struct, field_list, field_str, list_struct_fields, require_role};
use super::{EoservError, EoservImportReport, ExportIds, parse_int, parse_number};

const FILE: &str = "speech.ini";
const TABLE: &str = "talk";
const OWNER_TABLE: &str = "npcs";

#[derive(Debug, Clone, PartialEq)]
struct RawSpeech {
    npc: i64,
    frequency: Option<String>,
    chance_raw: Option<String>,
    chance: Option<f64>,
    /// Sequential from 1, as etheos reads them.
    messages: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct UnknownEntry {
    line: usize,
    key: String,
    value: String,
}

struct ParsedSpeech {
    records: Vec<RawSpeech>,
    unknown: Vec<UnknownEntry>,
}

fn speech_mut(records: &mut Vec<RawSpeech>, npc: i64) -> &mut RawSpeech {
    if let Some(index) = records.iter().position(|record| record.npc == npc) {
        return &mut records[index];
    }
    records.push(RawSpeech {
        npc,
        frequency: None,
        chance_raw: None,
        chance: None,
        messages: Vec::new(),
    });
    records.last_mut().expect("just pushed")
}

/// etheos parses chance through `tdparse`, so `90%` is 0.9 and `1` is 1.
fn parse_chance(text: &str, file: &str, line: usize) -> Result<f64, EoservError> {
    let trimmed = text.trim();
    if let Some(number) = trimmed.strip_suffix('%') {
        let value = parse_number(number, file, line, "speech chance")?;
        Ok(value / 100.0)
    } else {
        parse_number(trimmed, file, line, "speech chance")
    }
}

fn chance_to_rate(chance: f64) -> i64 {
    let scaled = chance * 100.0;
    if !scaled.is_finite() {
        return 0;
    }
    // eo-verity world import: nearest whole percent, an exact half up
    // (etheos speaks on `rand <= chance`, so the larger rate keeps that roll).
    (scaled + 0.5).floor().clamp(0.0, 100.0) as i64
}

fn rate_text(rate: i64) -> String {
    format!("{rate}%")
}

fn parse(doc: &IniDocument) -> Result<ParsedSpeech, EoservError> {
    let mut records: Vec<RawSpeech> = Vec::new();
    let mut unknown = Vec::new();
    let mut message_slots: BTreeMap<i64, BTreeMap<usize, (usize, String)>> = BTreeMap::new();
    for entry in doc.entries() {
        let key = entry.key().unwrap_or("");
        let value = entry.value().unwrap_or("");
        let Some((head, tail)) = key.split_once('.') else {
            return Err(EoservError::line(
                FILE,
                entry.line,
                format!("malformed speech key `{key}` (expected `npc.field`)"),
            ));
        };
        let npc = parse_int(head, FILE, entry.line, "NPC id")?;
        match tail {
            "frequency" => {
                speech_mut(&mut records, npc).frequency = Some(value.to_owned());
            }
            "chance" => {
                let chance = parse_chance(value, FILE, entry.line)?;
                let record = speech_mut(&mut records, npc);
                record.chance_raw = Some(value.to_owned());
                record.chance = Some(chance);
            }
            _ => {
                if let Some(index_text) = tail.strip_prefix("speech.") {
                    let index = parse_int(index_text, FILE, entry.line, "speech line number")?;
                    if index < 1 {
                        return Err(EoservError::line(
                            FILE,
                            entry.line,
                            format!("speech line number must be at least 1 (got {index})"),
                        ));
                    }
                    message_slots
                        .entry(npc)
                        .or_default()
                        .insert(index as usize, (entry.line, value.to_owned()));
                    let _ = speech_mut(&mut records, npc);
                } else {
                    unknown.push(UnknownEntry {
                        line: entry.line,
                        key: key.to_owned(),
                        value: value.to_owned(),
                    });
                }
            }
        }
    }
    for record in &mut records {
        if let Some(slots) = message_slots.remove(&record.npc) {
            let mut index = 1usize;
            while let Some((_line, message)) = slots.get(&index) {
                record.messages.push(message.clone());
                index += 1;
            }
            // Gaps are not read by etheos (the loop stops at the first
            // missing index); keep them out of the model.
            for (skipped, (line, text)) in slots {
                if skipped > index {
                    unknown.push(UnknownEntry {
                        line,
                        key: format!("{}.speech.{skipped}", record.npc),
                        value: text,
                    });
                }
            }
        }
    }
    Ok(ParsedSpeech { records, unknown })
}

fn baseline_entries(parsed: &ParsedSpeech) -> BTreeMap<String, String> {
    let mut baseline = BTreeMap::new();
    for record in &parsed.records {
        if let Some(chance) = record.chance {
            baseline.insert(
                format!("{}.chance", record.npc),
                rate_text(chance_to_rate(chance)),
            );
        }
        for (index, message) in record.messages.iter().enumerate() {
            baseline.insert(
                format!("{}.speech.{}", record.npc, index + 1),
                message.clone(),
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
                "speech.ini key has no counterpart in the project talk record; kept in the template only",
            )
            .old(entry.value.clone()),
        );
        let _ = entry.line;
    }
}

fn find_talk_list_field(schema: &Schema) -> Option<&Field> {
    schema.fields.iter().find(|field| {
        list_struct_fields(field)
            .is_some_and(|fields| fields.iter().any(|sub| sub.role(&Role::TalkMessage)))
    })
}

/// Imports `speech.ini` into the project's attached talk records.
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
    let existing_standalone: Vec<eostudio_core::keys::Key> = project
        .tables
        .get(TABLE)
        .map(|records| records.keys().cloned().collect())
        .unwrap_or_default();
    let existing_standalone_set: std::collections::BTreeSet<_> =
        existing_standalone.iter().cloned().collect();
    let mut allocator = KeyAllocator::new(existing_standalone);
    let mut imported = 0usize;

    for raw in &parsed.records {
        let label = raw.npc.to_string();
        let owner_field = require_role(
            &schema.fields,
            &Role::Owner,
            &mut report.losses,
            FILE,
            TABLE,
            &label,
            "schema has no field with the `owner` role; talk ownership not stored",
        );
        let mut record = default_record(&schema);
        if let Some(field) = owner_field {
            record.insert(field.name.clone(), Value::Int(raw.npc));
        }
        if let Some(frequency) = &raw.frequency {
            report.losses.push(
                LossEntry::new(
                    "speech-frequency-dropped",
                    LossAction::Dropped,
                    FILE,
                    TABLE,
                    &label,
                    "frequency",
                    "etheos speech frequency is not carried; the original server's talk timing is fixed",
                )
                .old(frequency.clone()),
            );
        }
        if let Some(field) = require_role(
            &schema.fields,
            &Role::TalkRate,
            &mut report.losses,
            FILE,
            TABLE,
            &label,
            "schema has no `talk_rate` role; speech chance dropped",
        ) {
            let rate = raw.chance.map(chance_to_rate).unwrap_or(0);
            record.insert(field.name.clone(), Value::Int(rate));
            if let (Some(chance), Some(chance_raw)) = (raw.chance, &raw.chance_raw) {
                let expected = chance * 100.0;
                if (expected - rate as f64).abs() > 1e-9 {
                    report.losses.push(
                        LossEntry::new(
                            "value-normalised",
                            LossAction::Normalised,
                            FILE,
                            TABLE,
                            &label,
                            field.name.clone(),
                            "etheos speech chance converted to the original server's whole-percent talk rate",
                        )
                        .old(chance_raw.clone())
                        .new_value(rate_text(rate)),
                    );
                }
            }
        }
        if !raw.messages.is_empty() {
            let field = require_role(
                &schema.fields,
                &Role::TalkMessages,
                &mut report.losses,
                FILE,
                TABLE,
                &label,
                "schema has no `talk_messages` role; talk lines dropped",
            );
            if let Some(field) = field {
                let mut values = Vec::with_capacity(raw.messages.len());
                if let Some(subfields) = list_struct_fields(field) {
                    let message_field = require_role(
                        subfields,
                        &Role::TalkMessage,
                        &mut report.losses,
                        FILE,
                        TABLE,
                        &label,
                        "talk row has no `talk_message` role; talk line dropped",
                    );
                    for message in &raw.messages {
                        let mut row = default_struct(&schema, subfields);
                        if let Some(sub) = message_field {
                            row.insert(sub.name.clone(), Value::Str(message.clone()));
                        }
                        values.push(Value::Struct(row));
                    }
                } else {
                    super::roles::missing_role(
                        &mut report.losses,
                        FILE,
                        TABLE,
                        &label,
                        "talk_messages",
                        "talk_messages field is not a list of structs",
                    );
                }
                record.insert(field.name.clone(), Value::List(values));
            }
        }
        let owner_key = project
            .lock
            .table(OWNER_TABLE)
            .and_then(|lock| u32::try_from(raw.npc).ok().and_then(|id| lock.key_of(id)))
            .cloned();
        let record = super::to_project_refs(&record, &schema, project);
        if let Some(owner_key) = owner_key {
            let existing_attached = project
                .attached
                .get(TABLE)
                .and_then(|owners| owners.get(&owner_key))
                .is_some_and(|records| !records.is_empty());
            if !report.conflicts.decide(existing_attached, policy) {
                continue;
            }
            project.set_attached(TABLE, &owner_key, vec![record]);
        } else {
            let Some(key) = resolve_key(
                &existing_standalone_set,
                &mut allocator,
                "",
                "npc",
                u32::try_from(raw.npc).unwrap_or(0),
                &mut report.conflicts,
                policy,
            ) else {
                continue;
            };
            report.losses.push(
                LossEntry::new(
                    "owner-missing",
                    LossAction::Defaulted,
                    FILE,
                    TABLE,
                    &label,
                    "npc",
                    "talk belongs to an NPC that is not in the project; kept as a standalone record",
                )
                .old(label.clone())
                .new_value(key.to_string()),
            );
            project.insert_record(TABLE, key, record);
        }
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
    if head.parse::<i64>().is_err() {
        return false;
    }
    if tail == "chance" {
        return true;
    }
    tail.strip_prefix("speech.")
        .is_some_and(|index| index.parse::<usize>().is_ok())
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
            Some(Value::Ref(RefValue::Dangling(id))) => i64::from(*id),
            _ => 0,
        }
    }
}

fn owner_id(value: Option<&Value>, ids: &ExportIds, label: &str, losses: &mut LossReport) -> i64 {
    let Some(value) = value else {
        return 0;
    };
    match value {
        Value::Int(id) => *id,
        Value::Ref(RefValue::Dangling(id)) => i64::from(*id),
        Value::Ref(RefValue::None) => 0,
        Value::Ref(RefValue::Key(key)) => match ids.id_of(OWNER_TABLE, key) {
            Some(id) => i64::from(id),
            None => {
                super::roles::missing_role(
                    losses,
                    FILE,
                    TABLE,
                    label,
                    "owner",
                    "owner reference has no locked NPC id; 0 is used",
                );
                0
            }
        },
        _ => 0,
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
            "talk",
            "project has no talk schema; speech.ini is empty",
        );
        return desired;
    };
    let owner_field = require_role(
        &schema.fields,
        &Role::Owner,
        losses,
        FILE,
        TABLE,
        "",
        "schema has no field with the `owner` role; talk ownership cannot be resolved",
    );
    let rate_field = require_role(
        &schema.fields,
        &Role::TalkRate,
        losses,
        FILE,
        TABLE,
        "",
        "schema has no `talk_rate` role; speech chances omitted",
    );
    let list_field = find_talk_list_field(schema);
    if list_field.is_none() {
        super::roles::missing_role(
            losses,
            FILE,
            TABLE,
            "",
            "talk_message",
            "schema has no list-of-struct field with a `talk_message` row role; speech lines omitted",
        );
    }

    struct TalkRow<'a> {
        npc: i64,
        record: &'a Record,
    }
    let mut inputs: Vec<TalkRow<'_>> = Vec::new();
    if let Some(attached) = project.attached.get(TABLE) {
        for (owner_key, records) in attached {
            let npc = ids
                .id_of(OWNER_TABLE, owner_key)
                .map(i64::from)
                .unwrap_or(0);
            for record in records {
                inputs.push(TalkRow { npc, record });
            }
        }
    }
    if let Some(standalone) = project.tables.get(TABLE) {
        for (key, record) in standalone {
            let npc = owner_id(
                owner_field.and_then(|field| record.get(&field.name)),
                ids,
                key.as_str(),
                losses,
            );
            inputs.push(TalkRow { npc, record });
        }
    }
    inputs.sort_by_key(|row| row.npc);

    for input in inputs {
        let label = input.npc.to_string();
        if let Some(field) = rate_field {
            let rate = export_int(field, input.record, None, ids, &label, losses);
            if (0..=100).contains(&rate) {
                let key = format!("{label}.chance");
                if rate != 0 || baseline.is_some_and(|baseline| baseline.contains_key(&key)) {
                    desired.push((key, rate_text(rate)));
                }
            } else {
                losses.push(
                    LossEntry::new(
                        "value-clamped",
                        LossAction::Normalised,
                        FILE,
                        TABLE,
                        &label,
                        field.name.clone(),
                        "talk rate outside 0..100 clamped for etheos speech.ini",
                    )
                    .old(rate.to_string())
                    .new_value(rate.clamp(0, 100).to_string()),
                );
                let key = format!("{label}.chance");
                desired.push((key, rate_text(rate.clamp(0, 100))));
            }
        }
        if let Some(field) = list_field {
            let mut messages: Vec<String> = Vec::new();
            if let Some(subfields) = list_struct_fields(field) {
                let message_field = require_role(
                    subfields,
                    &Role::TalkMessage,
                    losses,
                    FILE,
                    TABLE,
                    &label,
                    "talk row has no `talk_message` role; talk line omitted",
                );
                for element in field_list(input.record, field).unwrap_or(&[]) {
                    let Value::Struct(row) = element else {
                        continue;
                    };
                    let message = message_field
                        .and_then(|sub| field_str(row, sub))
                        .unwrap_or("");
                    messages.push(message.to_owned());
                }
            }
            for (index, message) in messages.iter().enumerate() {
                let key = format!("{label}.speech.{}", index + 1);
                if !message.is_empty()
                    || baseline.is_some_and(|baseline| baseline.contains_key(&key))
                {
                    desired.push((key, message.clone()));
                }
            }
        }
    }
    desired
}

/// Exports the project's talk records as `speech.ini`.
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
        Ok(IniDocument::render_new(
            &[
                "NPC speech information (etheos speech.ini format).",
                "id.chance = percent; id.speech.N = phrase",
            ],
            &driver,
        ))
    }
}
