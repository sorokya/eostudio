//! EOSERV/etheos `drops.ini` mapping and drop-rate conversion.
//!
//! Sources: `../etheos/data/drops.ini` (`id = item,min,max,percent`);
//! `../etheos/src/npc_data.cpp:48-94` (groups of four, chance in percent);
//! `../etheos/src/npc.cpp:545-600` (`DropRateMode` 3 rolls once over the
//! summed chances); eo-verity `docs/server/EOSERV_IMPORT.md` §5 (rate =
//! percent × 640, since the original rolls once in 64,000; odds modes and
//! sums over 100% differ and are reported); DESIGN.md §5 "Drop rates".
//!
//! The canonical project rate is out of 64,000 (`eo-verity
//! server/src/game/Npcvalues.cpp:254-280`). Conversion always uses
//! `eostudio_core::drops::effective_drop_rates` so the odds are preserved,
//! and every changed drop gets its own loss entry.

use std::collections::BTreeMap;

use eostudio_core::drops::effective_drop_rates;
use eostudio_core::keys::KeyAllocator;
use eostudio_core::project::Project;
use eostudio_core::record::{Record, RefValue, Value, default_record};
use eostudio_core::schema::{Field, Role, Schema};

use crate::ConflictPolicy;
use crate::conflict::resolve_key;
use crate::loss::{LossAction, LossEntry, LossReport};

use super::ini::IniDocument;
use super::roles::{
    clamp_field_int, default_struct, field_list, find_role, list_struct_fields, require_ref,
    require_role,
};
use super::{EoservError, EoservImportReport, ExportIds, parse_int, parse_number, split_list};

const FILE: &str = "drops.ini";
const TABLE: &str = "drops";
const OWNER_TABLE: &str = "npcs";

/// One EOSERV percent = 640 units out of 64,000.
pub const RATE_PER_PERCENT: f64 = 640.0;
/// Largest canonical drop rate.
pub const MAX_DROP_RATE: i64 = 64_000;

/// Converts an EOSERV chance percentage to the canonical 1/64000 rate,
/// rounding to the nearest integer and clamping to 0..=64000.
pub fn percent_to_rate(percent: f64) -> i64 {
    let scaled = (percent * RATE_PER_PERCENT).round();
    if !scaled.is_finite() {
        return 0;
    }
    scaled.clamp(0.0, MAX_DROP_RATE as f64) as i64
}

/// Formats a canonical rate as an exact EOSERV percentage (rate / 640 has at
/// most seven decimal places: 1/640 = 0.0015625).
pub fn rate_to_percent_string(rate: i64) -> String {
    let rate = rate.clamp(0, MAX_DROP_RATE) as u128;
    // 1 / 640 = 15625 / 10_000_000.
    let scaled = rate * 15_625;
    let whole = scaled / 10_000_000;
    let frac = scaled % 10_000_000;
    if frac == 0 {
        return whole.to_string();
    }
    let digits = format!("{frac:07}");
    let digits = digits.trim_end_matches('0');
    format!("{whole}.{digits}")
}

#[derive(Debug, Clone, PartialEq)]
struct RawDrop {
    item: i64,
    min: i64,
    max: i64,
    percent: f64,
    raw_percent: String,
    line: usize,
}

#[derive(Debug, Clone, PartialEq)]
struct RawNpcDrops {
    npc: i64,
    rows: Vec<RawDrop>,
}

struct ParsedDrops {
    records: Vec<RawNpcDrops>,
}

fn parse(doc: &IniDocument) -> Result<ParsedDrops, EoservError> {
    let mut records: Vec<RawNpcDrops> = Vec::new();
    for entry in doc.entries() {
        let key = entry.key().unwrap_or("");
        let value = entry.value().unwrap_or("");
        let npc = parse_int(key, FILE, entry.line, "NPC id")?;
        let parts = split_list(value);
        if parts.is_empty() {
            if let Some(existing) = records.iter_mut().find(|record| record.npc == npc) {
                existing.rows.clear();
            } else {
                records.push(RawNpcDrops {
                    npc,
                    rows: Vec::new(),
                });
            }
            continue;
        }
        if !parts.len().is_multiple_of(4) {
            return Err(EoservError::line(
                FILE,
                entry.line,
                format!(
                    "drop list for NPC {npc} has {} value(s); expected groups of 4 (item,min,max,percent)",
                    parts.len()
                ),
            ));
        }
        let mut rows = Vec::with_capacity(parts.len() / 4);
        for chunk in parts.chunks(4) {
            let item = parse_int(chunk[0], FILE, entry.line, "drop item id")?;
            let min = parse_int(chunk[1], FILE, entry.line, "drop min amount")?;
            let max = parse_int(chunk[2], FILE, entry.line, "drop max amount")?;
            let raw_percent = chunk[3].trim().to_owned();
            let percent = parse_number(chunk[3], FILE, entry.line, "drop percent")?;
            rows.push(RawDrop {
                item,
                min,
                max,
                percent,
                raw_percent,
                line: entry.line,
            });
        }
        if let Some(existing) = records.iter_mut().find(|record| record.npc == npc) {
            existing.rows = rows;
        } else {
            records.push(RawNpcDrops { npc, rows });
        }
    }
    Ok(ParsedDrops { records })
}

fn converted_rates(rows: &[RawDrop]) -> Vec<i64> {
    let raw: Vec<i64> = rows
        .iter()
        .map(|row| percent_to_rate(row.percent))
        .collect();
    effective_drop_rates(
        &raw.iter()
            .map(|rate| u32::try_from(*rate).unwrap_or(0))
            .collect::<Vec<_>>(),
    )
    .into_iter()
    .map(i64::from)
    .collect()
}

fn format_row(row: &RawDrop, rate: i64) -> String {
    format!(
        "{},{},{},{}",
        row.item,
        row.min,
        row.max,
        rate_to_percent_string(rate)
    )
}

fn baseline_entries(parsed: &ParsedDrops) -> BTreeMap<String, String> {
    let mut baseline = BTreeMap::new();
    for record in &parsed.records {
        let rates = converted_rates(&record.rows);
        let value = record
            .rows
            .iter()
            .zip(rates.iter())
            .map(|(row, rate)| format_row(row, *rate))
            .collect::<Vec<_>>()
            .join(",");
        baseline.insert(record.npc.to_string(), value);
    }
    baseline
}

fn find_drop_list_field(schema: &Schema) -> Option<&Field> {
    schema.fields.iter().find(|field| {
        list_struct_fields(field)
            .is_some_and(|fields| fields.iter().any(|subfield| subfield.role(&Role::DropRate)))
    })
}

/// Imports `drops.ini` into the project's attached drops records.
pub(crate) fn import(
    doc: &IniDocument,
    project: &mut Project,
    report: &mut EoservImportReport,
    policy: ConflictPolicy,
) -> Result<(), EoservError> {
    let parsed = parse(doc)?;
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

    for raw_record in &parsed.records {
        let label = raw_record.npc.to_string();
        let owner_field = require_role(
            &schema.fields,
            &Role::Owner,
            &mut report.losses,
            FILE,
            TABLE,
            &label,
            "schema has no field with the `owner` role; drop ownership not stored",
        );
        let mut record = default_record(&schema);
        if let Some(field) = owner_field {
            record.insert(field.name.clone(), Value::Int(raw_record.npc));
        }
        let list_field = find_drop_list_field(&schema);
        if list_field.is_none() {
            super::roles::missing_role(
                &mut report.losses,
                FILE,
                TABLE,
                &label,
                "drop_rate",
                "schema has no list-of-struct field with a `drop_rate` row role; drops are dropped",
            );
        }
        let rates = converted_rates(&raw_record.rows);
        // Report every drop whose stored effective rate differs from the
        // percent conversion (a list over 100% is truncated by the 64,000
        // roll on the original server).
        for (row, effective) in raw_record.rows.iter().zip(rates.iter()) {
            let raw_rate = percent_to_rate(row.percent);
            let clamped = row.percent < 0.0 || row.percent > 100.0;
            let rounded = ((row.percent * RATE_PER_PERCENT) - raw_rate as f64).abs() > 1e-9;
            if clamped {
                report.losses.push(
                    LossEntry::new(
                        "value-clamped",
                        LossAction::Normalised,
                        FILE,
                        TABLE,
                        &label,
                        "rate",
                        "drop percent outside 0..100 clamped to the canonical range",
                    )
                    .old(format!("{}%", row.raw_percent))
                    .new_value(format!("{raw_rate}/64000")),
                );
            } else if rounded {
                report.losses.push(
                    LossEntry::new(
                        "drop-rate-normalised",
                        LossAction::Normalised,
                        FILE,
                        TABLE,
                        &label,
                        "rate",
                        "EOSERV percent converted to the canonical 1/64000 rate; the percentage was rounded",
                    )
                    .old(format!("{}%", row.raw_percent))
                    .new_value(format!("{raw_rate}/64000")),
                );
            }
            if raw_rate != *effective {
                report.losses.push(
                    LossEntry::new(
                        "drop-rate-normalised",
                        LossAction::Normalised,
                        FILE,
                        TABLE,
                        &label,
                        "rate",
                        "drop rate uses the effective rate after the original server's 64,000 roll; later rows beyond 64,000 never drop",
                    )
                    .old(format!("{raw_rate}/64000"))
                    .new_value(format!("{effective}/64000")),
                );
            }
        }

        if let Some(field) = list_field {
            let Some(subfields) = list_struct_fields(field) else {
                continue;
            };
            let mut values = Vec::with_capacity(raw_record.rows.len());
            for (row, effective) in raw_record.rows.iter().zip(rates.iter()) {
                let mut element = default_struct(&schema, subfields);
                if let Some(sub) = require_ref(
                    subfields,
                    "items",
                    &mut report.losses,
                    FILE,
                    TABLE,
                    &label,
                    "drop row has no reference field to `items`; item id dropped",
                ) {
                    element.insert(sub.name.clone(), Value::Int(row.item));
                }
                if let Some(sub) = require_role(
                    subfields,
                    &Role::MinAmount,
                    &mut report.losses,
                    FILE,
                    TABLE,
                    &label,
                    "drop row has no `min_amount` role; min amount dropped",
                ) {
                    let value =
                        clamp_field_int(sub, row.min, FILE, TABLE, &label, &mut report.losses);
                    element.insert(sub.name.clone(), Value::Int(value));
                }
                if let Some(sub) = require_role(
                    subfields,
                    &Role::MaxAmount,
                    &mut report.losses,
                    FILE,
                    TABLE,
                    &label,
                    "drop row has no `max_amount` role; max amount dropped",
                ) {
                    let value =
                        clamp_field_int(sub, row.max, FILE, TABLE, &label, &mut report.losses);
                    element.insert(sub.name.clone(), Value::Int(value));
                }
                if let Some(sub) = require_role(
                    subfields,
                    &Role::DropRate,
                    &mut report.losses,
                    FILE,
                    TABLE,
                    &label,
                    "drop row has no `drop_rate` role; drop rate dropped",
                ) {
                    let value =
                        clamp_field_int(sub, *effective, FILE, TABLE, &label, &mut report.losses);
                    element.insert(sub.name.clone(), Value::Int(value));
                }
                values.push(Value::Struct(element));
            }
            record.insert(field.name.clone(), Value::List(values));
        }
        let _ = raw_record
            .rows
            .iter()
            .map(|row| row.line)
            .collect::<Vec<_>>();
        let owner_key = project
            .lock
            .table(OWNER_TABLE)
            .and_then(|lock| {
                u32::try_from(raw_record.npc)
                    .ok()
                    .and_then(|id| lock.key_of(id))
            })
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
                u32::try_from(raw_record.npc).unwrap_or(0),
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
                    "drops belong to an NPC that is not in the project; kept as a standalone record",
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
    key.parse::<i64>().is_ok()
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

struct DropInput<'a> {
    npc: i64,
    row: &'a Record,
    /// Project key of the owning record, used in loss report entries.
    record_key: String,
}

fn drop_owner_id(
    value: Option<&Value>,
    field: Option<&Field>,
    ids: &ExportIds,
    label: &str,
    losses: &mut LossReport,
) -> i64 {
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
                if let Some(field) = field {
                    super::roles::missing_role(
                        losses,
                        FILE,
                        TABLE,
                        label,
                        "owner",
                        "owner reference has no locked NPC id; 0 is used",
                    );
                    let _ = field;
                }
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
            "drops",
            "project has no drops schema; drops.ini is empty",
        );
        return desired;
    };
    let owner_field = find_role(&schema.fields, &Role::Owner);
    if owner_field.is_none() {
        super::roles::missing_role(
            losses,
            FILE,
            TABLE,
            "",
            "owner",
            "schema has no field with the `owner` role; drop ownership cannot be resolved",
        );
    }
    let list_field = find_drop_list_field(schema);
    if list_field.is_none() {
        super::roles::missing_role(
            losses,
            FILE,
            TABLE,
            "",
            "drop_rate",
            "schema has no list-of-struct field with a `drop_rate` row role; drops omitted",
        );
    }

    let mut records_inputs: Vec<DropInput<'_>> = Vec::new();
    if let Some(attached) = project.attached.get(TABLE) {
        for (owner_key, records) in attached {
            let npc = ids
                .id_of(OWNER_TABLE, owner_key)
                .map(i64::from)
                .unwrap_or(0);
            for record in records {
                records_inputs.push(DropInput {
                    npc,
                    row: record,
                    record_key: owner_key.as_str().to_owned(),
                });
            }
        }
    }
    if let Some(standalone) = project.tables.get(TABLE) {
        for (key, record) in standalone {
            let npc = drop_owner_id(
                record.get(owner_field.map(|field| field.name.as_str()).unwrap_or("")),
                owner_field,
                ids,
                key.as_str(),
                losses,
            );
            records_inputs.push(DropInput {
                npc,
                row: record,
                record_key: key.as_str().to_owned(),
            });
        }
    }
    records_inputs.sort_by_key(|input| input.npc);

    for input in records_inputs {
        let label = input.npc.to_string();
        let record_label = if input.record_key.is_empty() {
            label.clone()
        } else {
            input.record_key
        };
        let Some(field) = list_field else {
            continue;
        };
        let Some(subfields) = list_struct_fields(field) else {
            super::roles::missing_role(
                losses,
                FILE,
                TABLE,
                &record_label,
                "drop_rate",
                "drop list field is not a list of structs",
            );
            continue;
        };
        let list = field_list(input.row, field).unwrap_or(&[]);
        let mut raw_rates = Vec::with_capacity(list.len());
        let mut row_data: Vec<(i64, i64, i64)> = Vec::with_capacity(list.len());
        for element in list {
            let Value::Struct(row) = element else {
                continue;
            };
            let item = require_ref(
                subfields,
                "items",
                losses,
                FILE,
                TABLE,
                &record_label,
                "drop row has no reference field to `items`; drop row omitted",
            );
            let min = require_role(
                subfields,
                &Role::MinAmount,
                losses,
                FILE,
                TABLE,
                &record_label,
                "drop row has no `min_amount` role; drop row omitted",
            );
            let max = require_role(
                subfields,
                &Role::MaxAmount,
                losses,
                FILE,
                TABLE,
                &record_label,
                "drop row has no `max_amount` role; drop row omitted",
            );
            let rate = require_role(
                subfields,
                &Role::DropRate,
                losses,
                FILE,
                TABLE,
                &record_label,
                "drop row has no `drop_rate` role; drop row omitted",
            );
            let (Some(item), Some(min), Some(max), Some(rate)) = (item, min, max, rate) else {
                continue;
            };
            let item_id = export_int(item, row, Some("items"), ids, &record_label, losses);
            let min_id = export_int(min, row, None, ids, &record_label, losses);
            let max_id = export_int(max, row, None, ids, &record_label, losses);
            let rate_id = export_int(rate, row, None, ids, &record_label, losses);
            raw_rates.push(rate_id.clamp(0, MAX_DROP_RATE));
            row_data.push((item_id, min_id, max_id));
        }
        let effective: Vec<i64> = effective_drop_rates(
            &raw_rates
                .iter()
                .map(|rate| u32::try_from(*rate).unwrap_or(0))
                .collect::<Vec<_>>(),
        )
        .into_iter()
        .map(i64::from)
        .collect();
        let mut parts = Vec::new();
        for ((item, min, max), (raw_rate, eff)) in
            row_data.iter().zip(raw_rates.iter().zip(effective.iter()))
        {
            if raw_rate != eff {
                losses.push(
                    LossEntry::new(
                        "drop-rate-normalised",
                        LossAction::Normalised,
                        FILE,
                        TABLE,
                        &record_label,
                        "rate",
                        "drop rate changed to its effective rate so the odds after the 64,000 roll are kept as EOSERV percentages",
                    )
                    .old(format!("{raw_rate}/64000"))
                    .new_value(format!("{eff}/64000")),
                );
            }
            parts.push(format!(
                "{},{},{},{}",
                item,
                min,
                max,
                rate_to_percent_string(*eff)
            ));
        }
        if !parts.is_empty() || baseline.is_some_and(|baseline| baseline.contains_key(&label)) {
            desired.push((label, parts.join(",")));
        }
    }
    desired
}

/// Exports the project's drops as `drops.ini`, preserving a source template
/// when one exists.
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
                "NPC drop information (EOSERV / etheos format).",
                "Format: id = item,min,max,percent",
            ],
            &driver,
        ))
    }
}
