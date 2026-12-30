//! EOSERV/etheos `shops.ini` mapping.
//!
//! Sources: `../etheos/data/shops.ini` format comments;
//! `../etheos/src/npc_data.cpp:97-179` (trade/craft parsing, MaxShopBuy);
//! `../etheos/src/handlers/Shop.cpp:169-205` (MaxShopBuy sent per trade);
//! eo-verity `docs/server/EOSERV_IMPORT.md` §5 (the shop id is the NPC's
//! vendor id in Version 2, levels and class limits are 0, a trade's
//! `max_amount` is EOSERV's `MaxShopBuy`).
//!
//! The project fields are found by schema roles only (D37): `id`/
//! `behavior_id`, `name`, `trade_list`, `buy_price`, `sell_price`,
//! `max_amount`, `craft_list`, `ingredient_list`, `amount`, the `ref` to
//! `items`, and the `min_level`/`max_level`/class roles. A missing role is a
//! `missing-role` loss entry.

use std::collections::BTreeMap;

use eostudio_core::keys::KeyAllocator;
use eostudio_core::project::Project;
use eostudio_core::record::{Record, Value, default_record};
use eostudio_core::schema::{Field, Role};

use crate::ConflictPolicy;
use crate::conflict::{resolve_numbered_key, seed_lock};
use crate::loss::{LossAction, LossEntry, LossReport};

use super::ini::IniDocument;
use super::roles::{
    clamp_field_int, default_struct, field_int, field_list, field_str, find_role,
    list_struct_fields, require_ref, require_role,
};
use super::{EoservError, EoservImportReport, ExportIds, parse_int, split_list};

/// EOSERV's default `MaxShopBuy` (`../etheos/src/eoserv_config.cpp:150`,
/// `../etheos/config/limits.ini:80`).
pub const DEFAULT_MAX_SHOP_BUY: i64 = 4;

const FILE: &str = "shops.ini";
const TABLE: &str = "shops";

#[derive(Debug, Clone, PartialEq, Eq)]
struct TradeRow {
    item: i64,
    buy: i64,
    sell: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CraftRow {
    item: i64,
    ingredients: [(i64, i64); 4],
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct RawShop {
    id: i64,
    name: Option<String>,
    trades: Option<Vec<TradeRow>>,
    crafts: Option<Vec<CraftRow>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct UnknownEntry {
    line: usize,
    key: String,
    value: String,
}

struct ParsedShops {
    shops: Vec<RawShop>,
    unknown: Vec<UnknownEntry>,
}

fn shop_mut(shops: &mut Vec<RawShop>, id: i64) -> &mut RawShop {
    if let Some(index) = shops.iter().position(|shop| shop.id == id) {
        return &mut shops[index];
    }
    shops.push(RawShop {
        id,
        name: None,
        trades: None,
        crafts: None,
    });
    shops.last_mut().expect("just pushed")
}

fn parse_trades(
    file: &str,
    line: usize,
    value: &str,
) -> Result<Option<Vec<TradeRow>>, EoservError> {
    let parts = split_list(value);
    if parts.is_empty() {
        return Ok(Some(Vec::new()));
    }
    if !parts.len().is_multiple_of(3) {
        return Err(EoservError::line(
            file,
            line,
            format!(
                "trade list has {} value(s); expected groups of 3 (item,buy,sell)",
                parts.len()
            ),
        ));
    }
    let mut rows = Vec::with_capacity(parts.len() / 3);
    for chunk in parts.chunks(3) {
        rows.push(TradeRow {
            item: parse_int(chunk[0], file, line, "trade item id")?,
            buy: parse_int(chunk[1], file, line, "trade buy price")?,
            sell: parse_int(chunk[2], file, line, "trade sell price")?,
        });
    }
    Ok(Some(rows))
}

fn parse_crafts(
    file: &str,
    line: usize,
    value: &str,
) -> Result<Option<Vec<CraftRow>>, EoservError> {
    let parts = split_list(value);
    if parts.is_empty() {
        return Ok(Some(Vec::new()));
    }
    if !parts.len().is_multiple_of(9) {
        return Err(EoservError::line(
            file,
            line,
            format!(
                "craft list has {} value(s); expected groups of 9 (item + 4 ingredient/amount pairs)",
                parts.len()
            ),
        ));
    }
    let mut rows = Vec::with_capacity(parts.len() / 9);
    for chunk in parts.chunks(9) {
        let item = parse_int(chunk[0], file, line, "craft item id")?;
        let mut ingredients = [(0i64, 0i64); 4];
        for (index, slot) in ingredients.iter_mut().enumerate() {
            slot.0 = parse_int(chunk[1 + index * 2], file, line, "craft ingredient item id")?;
            slot.1 = parse_int(chunk[2 + index * 2], file, line, "craft ingredient amount")?;
        }
        rows.push(CraftRow { item, ingredients });
    }
    Ok(Some(rows))
}

fn parse(doc: &IniDocument) -> Result<ParsedShops, EoservError> {
    let mut shops = Vec::new();
    let mut unknown = Vec::new();
    for entry in doc.entries() {
        let key = entry.key().unwrap_or("");
        let value = entry.value().unwrap_or("");
        if key == "Version" {
            // The version only chooses whether ids are NPC ids or vendor ids;
            // the project stores the id on the record and the template keeps
            // the line unchanged.
            let _ = parse_int(value, FILE, entry.line, "Version")?;
            continue;
        }
        let Some((head, field)) = key.split_once('.') else {
            return Err(EoservError::line(
                FILE,
                entry.line,
                format!("malformed shop key `{key}` (expected `id.field`)"),
            ));
        };
        let id = parse_int(head, FILE, entry.line, "shop id")?;
        let shop = shop_mut(&mut shops, id);
        match field {
            "name" => shop.name = Some(value.to_owned()),
            "trade" => shop.trades = parse_trades(FILE, entry.line, value)?,
            "craft" => shop.crafts = parse_crafts(FILE, entry.line, value)?,
            _ => unknown.push(UnknownEntry {
                line: entry.line,
                key: key.to_owned(),
                value: value.to_owned(),
            }),
        }
    }
    Ok(ParsedShops { shops, unknown })
}

fn id_string(id: i64) -> String {
    id.to_string()
}

fn format_trades(rows: &[TradeRow]) -> Option<String> {
    if rows.is_empty() {
        return None;
    }
    Some(
        rows.iter()
            .map(|row| format!("{},{},{}", row.item, row.buy, row.sell))
            .collect::<Vec<_>>()
            .join(","),
    )
}

fn format_crafts(rows: &[CraftRow]) -> Option<String> {
    if rows.is_empty() {
        return None;
    }
    let mut out = Vec::new();
    for row in rows {
        out.push(row.item.to_string());
        for (item, amount) in row.ingredients {
            out.push(item.to_string());
            out.push(amount.to_string());
        }
    }
    Some(out.join(","))
}

fn baseline_entries(parsed: &ParsedShops) -> BTreeMap<String, String> {
    let mut baseline = BTreeMap::new();
    for shop in &parsed.shops {
        let prefix = id_string(shop.id);
        if let Some(name) = &shop.name {
            baseline.insert(format!("{prefix}.name"), name.clone());
        }
        if let Some(rows) = &shop.trades {
            let value = format_trades(rows).unwrap_or_default();
            baseline.insert(format!("{prefix}.trade"), value);
        }
        if let Some(rows) = &shop.crafts {
            let value = format_crafts(rows).unwrap_or_default();
            baseline.insert(format!("{prefix}.craft"), value);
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
                "EOSERV shops.ini has no field with this name; the line is kept in the template but not imported",
            )
            .old(entry.value.clone()),
        );
        let _ = entry.line;
    }
}

/// Imports `shops.ini` into the project's shops table.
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
    let shop_lock = project.lock.table(TABLE).cloned();
    let mut allocator = KeyAllocator::new(existing);
    let mut imported = 0usize;

    for shop in &parsed.shops {
        let id_label = id_string(shop.id);
        let id_field = schema
            .id_field()
            .or_else(|| find_role(&schema.fields, &Role::BehaviorId));
        if id_field.is_none() {
            super::roles::missing_role(
                &mut report.losses,
                FILE,
                TABLE,
                &id_label,
                "id",
                "schema has no field with the `id`/`behavior_id` role; shop id not stored",
            );
        }
        let name_field = require_role(
            &schema.fields,
            &Role::Name,
            &mut report.losses,
            FILE,
            TABLE,
            &id_label,
            "schema has no field with the `name` role; shop names are dropped",
        );
        let mut record = default_record(&schema);
        if let Some(field) = id_field {
            record.insert(field.name.clone(), Value::Int(shop.id));
        }
        if let Some(field) = name_field {
            let name = shop.name.clone().unwrap_or_default();
            record.insert(field.name.clone(), Value::Str(name));
        } else if let Some(name) = &shop.name {
            report.losses.push(
                LossEntry::new(
                    "field-dropped",
                    LossAction::Dropped,
                    FILE,
                    TABLE,
                    &id_label,
                    "name",
                    "shop name has no schema field",
                )
                .old(name.clone()),
            );
        }
        // EOSERV stores zero level and class limits for shops
        // (EOSERV_IMPORT.md §5).
        if let Some(field) = require_role(
            &schema.fields,
            &Role::MinLevel,
            &mut report.losses,
            FILE,
            TABLE,
            &id_label,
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
            &id_label,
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
            &id_label,
            "schema has no reference field to `classes`; EOSERV's 0 class limit not stored",
        ) {
            record.insert(field.name.clone(), Value::Int(0));
        }

        // Trades.
        let trades_field = require_role(
            &schema.fields,
            &Role::TradeList,
            &mut report.losses,
            FILE,
            TABLE,
            &id_label,
            "schema has no field with the `trade_list` role; shop trades are dropped",
        );
        if let Some(field) = trades_field {
            let rows = shop.trades.clone().unwrap_or_default();
            if rows.is_empty() && shop.trades.is_some() {
                record.insert(field.name.clone(), Value::List(Vec::new()));
            } else {
                let Some(subfields) = list_struct_fields(field) else {
                    super::roles::missing_role(
                        &mut report.losses,
                        FILE,
                        TABLE,
                        &id_label,
                        "trade_list",
                        "trade_list field is not a list of structs",
                    );
                    record.insert(field.name.clone(), Value::List(Vec::new()));
                    continue;
                };
                let mut values = Vec::with_capacity(rows.len());
                for row in &rows {
                    let mut item = default_struct(&schema, subfields);
                    if let Some(sub) = require_ref(
                        subfields,
                        "items",
                        &mut report.losses,
                        FILE,
                        TABLE,
                        &id_label,
                        "trade row has no reference field to `items`; item id dropped",
                    ) {
                        item.insert(sub.name.clone(), Value::Int(row.item));
                    }
                    if let Some(sub) = require_role(
                        subfields,
                        &Role::BuyPrice,
                        &mut report.losses,
                        FILE,
                        TABLE,
                        &id_label,
                        "trade row has no `buy_price` role; buy price dropped",
                    ) {
                        let value = clamp_field_int(
                            sub,
                            row.buy,
                            FILE,
                            TABLE,
                            &id_label,
                            &mut report.losses,
                        );
                        item.insert(sub.name.clone(), Value::Int(value));
                    }
                    if let Some(sub) = require_role(
                        subfields,
                        &Role::SellPrice,
                        &mut report.losses,
                        FILE,
                        TABLE,
                        &id_label,
                        "trade row has no `sell_price` role; sell price dropped",
                    ) {
                        let value = clamp_field_int(
                            sub,
                            row.sell,
                            FILE,
                            TABLE,
                            &id_label,
                            &mut report.losses,
                        );
                        item.insert(sub.name.clone(), Value::Int(value));
                    }
                    if let Some(sub) = require_role(
                        subfields,
                        &Role::MaxAmount,
                        &mut report.losses,
                        FILE,
                        TABLE,
                        &id_label,
                        "trade row has no `max_amount` role; EOSERV's MaxShopBuy not stored",
                    ) {
                        let value = clamp_field_int(
                            sub,
                            DEFAULT_MAX_SHOP_BUY,
                            FILE,
                            TABLE,
                            &id_label,
                            &mut report.losses,
                        );
                        item.insert(sub.name.clone(), Value::Int(value));
                        report.losses.push(
                            LossEntry::new(
                                "field-defaulted",
                                LossAction::Defaulted,
                                FILE,
                                TABLE,
                                &id_label,
                                sub.name.clone(),
                                "EOSERV shops.ini has no per-row max amount; the server's MaxShopBuy default is used",
                            )
                            .old("")
                            .new_value(value.to_string()),
                        );
                    }
                    values.push(Value::Struct(item));
                }
                record.insert(field.name.clone(), Value::List(values));
            }
        }

        // Crafts.
        let crafts_field = require_role(
            &schema.fields,
            &Role::CraftList,
            &mut report.losses,
            FILE,
            TABLE,
            &id_label,
            "schema has no field with the `craft_list` role; shop crafts are dropped",
        );
        if let Some(field) = crafts_field {
            let rows = shop.crafts.clone().unwrap_or_default();
            if rows.is_empty() && shop.crafts.is_some() {
                record.insert(field.name.clone(), Value::List(Vec::new()));
            } else {
                let Some(subfields) = list_struct_fields(field) else {
                    super::roles::missing_role(
                        &mut report.losses,
                        FILE,
                        TABLE,
                        &id_label,
                        "craft_list",
                        "craft_list field is not a list of structs",
                    );
                    record.insert(field.name.clone(), Value::List(Vec::new()));
                    continue;
                };
                let mut values = Vec::with_capacity(rows.len());
                for row in &rows {
                    let mut craft = default_struct(&schema, subfields);
                    if let Some(sub) = require_ref(
                        subfields,
                        "items",
                        &mut report.losses,
                        FILE,
                        TABLE,
                        &id_label,
                        "craft row has no reference field to `items`; crafted item dropped",
                    ) {
                        craft.insert(sub.name.clone(), Value::Int(row.item));
                    }
                    if let Some(sub) = require_role(
                        subfields,
                        &Role::IngredientList,
                        &mut report.losses,
                        FILE,
                        TABLE,
                        &id_label,
                        "craft row has no `ingredient_list` role; ingredients dropped",
                    ) {
                        if let Some(ifields) = list_struct_fields(sub) {
                            let mut ingredients = Vec::with_capacity(4);
                            for (item, amount) in row.ingredients {
                                let mut ingredient = default_struct(&schema, ifields);
                                if let Some(field) = require_ref(
                                    ifields,
                                    "items",
                                    &mut report.losses,
                                    FILE,
                                    TABLE,
                                    &id_label,
                                    "ingredient has no reference field to `items`; item id dropped",
                                ) {
                                    ingredient.insert(field.name.clone(), Value::Int(item));
                                }
                                if let Some(field) = require_role(
                                    ifields,
                                    &Role::Amount,
                                    &mut report.losses,
                                    FILE,
                                    TABLE,
                                    &id_label,
                                    "ingredient has no `amount` role; amount dropped",
                                ) {
                                    let value = clamp_field_int(
                                        field,
                                        amount,
                                        FILE,
                                        TABLE,
                                        &id_label,
                                        &mut report.losses,
                                    );
                                    ingredient.insert(field.name.clone(), Value::Int(value));
                                }
                                ingredients.push(Value::Struct(ingredient));
                            }
                            craft.insert(sub.name.clone(), Value::List(ingredients));
                        } else {
                            super::roles::missing_role(
                                &mut report.losses,
                                FILE,
                                TABLE,
                                &id_label,
                                "ingredient_list",
                                "ingredient_list field is not a list of structs",
                            );
                            craft.insert(sub.name.clone(), Value::List(Vec::new()));
                        }
                    }
                    values.push(Value::Struct(craft));
                }
                record.insert(field.name.clone(), Value::List(values));
            }
        }

        let resolved = resolve_numbered_key(
            shop_lock.as_ref(),
            &mut allocator,
            shop.name.as_deref().unwrap_or(""),
            "shop",
            u32::try_from(shop.id).unwrap_or(0),
            &mut report.conflicts,
            policy,
        );
        if !resolved.write {
            continue;
        }
        let key = resolved.key;
        if shop.id > 0 {
            seed_lock(&mut project.lock, TABLE, &key, shop.id as u32).map_err(EoservError::Lock)?;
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
    head.parse::<i64>().is_ok() && matches!(tail, "name" | "trade" | "craft")
}

struct ExportRow<'a> {
    id: i64,
    record: &'a Record,
    key: &'a eostudio_core::keys::Key,
}

fn export_int(
    field: &Field,
    record: &Record,
    target: Option<&str>,
    ids: &ExportIds,
    record_label: &str,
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
            record_label,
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
) -> (Vec<(String, String)>, BTreeMap<String, i64>) {
    let mut desired = Vec::new();
    let mut ids_out = BTreeMap::new();
    let Some(schema) = project.schema(TABLE) else {
        super::roles::missing_role(
            losses,
            FILE,
            TABLE,
            "",
            "shops",
            "project has no shops schema; shops.ini is empty",
        );
        return (desired, ids_out);
    };
    let Some(records) = project.tables.get(TABLE) else {
        return (desired, ids_out);
    };
    let mut rows: Vec<ExportRow<'_>> = Vec::new();
    for (key, record) in records {
        let Some(id) = project.lock.table(TABLE).and_then(|lock| lock.id_of(key)) else {
            super::roles::missing_role(
                losses,
                FILE,
                TABLE,
                key.as_str(),
                "id",
                "record has no locked id; shop omitted from shops.ini",
            );
            continue;
        };
        rows.push(ExportRow {
            id: i64::from(id),
            record,
            key,
        });
    }
    rows.sort_by_key(|row| (row.id, row.key.clone()));

    for row in rows {
        let label = id_string(row.id);
        ids_out.insert(label.clone(), row.id);
        let name_field = require_role(
            &schema.fields,
            &Role::Name,
            losses,
            FILE,
            TABLE,
            &label,
            "schema has no field with the `name` role; shop name omitted",
        );
        let name = name_field
            .and_then(|field| field_str(row.record, field))
            .unwrap_or("");
        let name_key = format!("{label}.name");
        if !name.is_empty() || baseline.is_some_and(|baseline| baseline.contains_key(&name_key)) {
            desired.push((name_key, name.to_owned()));
        }

        // EOSERV has no shop level or class limits: EOSERV_IMPORT.md §5 says
        // they are 0. Non-zero project values are normalised and reported.
        if let Some(field) = require_role(
            &schema.fields,
            &Role::MinLevel,
            losses,
            FILE,
            TABLE,
            &label,
            "schema has no `min_level` role",
        ) {
            let value = field_int(row.record, field).unwrap_or(0);
            if value != 0 {
                losses.push(
                    LossEntry::new(
                        "field-normalised",
                        LossAction::Normalised,
                        FILE,
                        TABLE,
                        &label,
                        field.name.clone(),
                        "EOSERV shops have no level limit; 0 is stored",
                    )
                    .old(value.to_string())
                    .new_value("0"),
                );
            }
        }
        if let Some(field) = require_role(
            &schema.fields,
            &Role::MaxLevel,
            losses,
            FILE,
            TABLE,
            &label,
            "schema has no `max_level` role",
        ) {
            let value = field_int(row.record, field).unwrap_or(0);
            if value != 0 {
                losses.push(
                    LossEntry::new(
                        "field-normalised",
                        LossAction::Normalised,
                        FILE,
                        TABLE,
                        &label,
                        field.name.clone(),
                        "EOSERV shops have no level limit; 0 is stored",
                    )
                    .old(value.to_string())
                    .new_value("0"),
                );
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
            let value = field_int(row.record, field).unwrap_or(0);
            if value != 0 {
                losses.push(
                    LossEntry::new(
                        "field-normalised",
                        LossAction::Normalised,
                        FILE,
                        TABLE,
                        &label,
                        field.name.clone(),
                        "EOSERV shops have no class limit; 0 is stored",
                    )
                    .old(value.to_string())
                    .new_value("0"),
                );
            }
        }

        // Trades.
        let trades_field = require_role(
            &schema.fields,
            &Role::TradeList,
            losses,
            FILE,
            TABLE,
            &label,
            "schema has no field with the `trade_list` role; shop trades omitted",
        );
        if let Some(field) = trades_field {
            let Some(subfields) = list_struct_fields(field) else {
                super::roles::missing_role(
                    losses,
                    FILE,
                    TABLE,
                    &label,
                    "trade_list",
                    "trade_list field is not a list of structs",
                );
                continue;
            };
            let mut rows_text = Vec::new();
            let list = field_list(row.record, field).unwrap_or(&[]);
            for element in list {
                let Value::Struct(trade) = element else {
                    continue;
                };
                let item_field = require_ref(
                    subfields,
                    "items",
                    losses,
                    FILE,
                    TABLE,
                    &label,
                    "trade row has no reference field to `items`; trade row omitted",
                );
                let buy_field = require_role(
                    subfields,
                    &Role::BuyPrice,
                    losses,
                    FILE,
                    TABLE,
                    &label,
                    "trade row has no `buy_price` role; trade row omitted",
                );
                let sell_field = require_role(
                    subfields,
                    &Role::SellPrice,
                    losses,
                    FILE,
                    TABLE,
                    &label,
                    "trade row has no `sell_price` role; trade row omitted",
                );
                let (Some(item_field), Some(buy_field), Some(sell_field)) =
                    (item_field, buy_field, sell_field)
                else {
                    continue;
                };
                let item = export_int(item_field, trade, Some("items"), ids, &label, losses);
                let buy = export_int(buy_field, trade, None, ids, &label, losses);
                let sell = export_int(sell_field, trade, None, ids, &label, losses);
                if let Some(max_field) = require_role(
                    subfields,
                    &Role::MaxAmount,
                    losses,
                    FILE,
                    TABLE,
                    &label,
                    "trade row has no `max_amount` role",
                ) {
                    let max = export_int(max_field, trade, None, ids, &label, losses);
                    if max != DEFAULT_MAX_SHOP_BUY {
                        losses.push(
                            LossEntry::new(
                                "field-normalised",
                                LossAction::Normalised,
                                FILE,
                                TABLE,
                                &label,
                                max_field.name.clone(),
                                "EOSERV shops.ini stores no per-row max amount; the server's MaxShopBuy default (4) is used",
                            )
                            .old(max.to_string())
                            .new_value(DEFAULT_MAX_SHOP_BUY.to_string()),
                        );
                    }
                }
                rows_text.push(format!("{item},{buy},{sell}"));
            }
            let trade_key = format!("{label}.trade");
            if !rows_text.is_empty()
                || baseline.is_some_and(|baseline| baseline.contains_key(&trade_key))
            {
                desired.push((trade_key, rows_text.join(",")));
            }
        }

        // Crafts.
        let crafts_field = require_role(
            &schema.fields,
            &Role::CraftList,
            losses,
            FILE,
            TABLE,
            &label,
            "schema has no field with the `craft_list` role; shop crafts omitted",
        );
        if let Some(field) = crafts_field {
            let Some(subfields) = list_struct_fields(field) else {
                super::roles::missing_role(
                    losses,
                    FILE,
                    TABLE,
                    &label,
                    "craft_list",
                    "craft_list field is not a list of structs",
                );
                continue;
            };
            let mut rows_text = Vec::new();
            let list = field_list(row.record, field).unwrap_or(&[]);
            for element in list {
                let Value::Struct(craft) = element else {
                    continue;
                };
                let item_field = require_ref(
                    subfields,
                    "items",
                    losses,
                    FILE,
                    TABLE,
                    &label,
                    "craft row has no reference field to `items`; craft row omitted",
                );
                let Some(item_field) = item_field else {
                    continue;
                };
                let mut parts = vec![
                    export_int(item_field, craft, Some("items"), ids, &label, losses).to_string(),
                ];
                if let Some(ingredients_field) = require_role(
                    subfields,
                    &Role::IngredientList,
                    losses,
                    FILE,
                    TABLE,
                    &label,
                    "craft row has no `ingredient_list` role; ingredients omitted",
                ) {
                    let Some(ifields) = list_struct_fields(ingredients_field) else {
                        super::roles::missing_role(
                            losses,
                            FILE,
                            TABLE,
                            &label,
                            "ingredient_list",
                            "ingredient_list field is not a list of structs",
                        );
                        continue;
                    };
                    let mut slots = [[0i64; 2]; 4];
                    let list = field_list(craft, ingredients_field).unwrap_or(&[]);
                    for (index, element) in list.iter().take(4).enumerate() {
                        let Value::Struct(ingredient) = element else {
                            continue;
                        };
                        if let Some(field) = require_ref(
                            ifields,
                            "items",
                            losses,
                            FILE,
                            TABLE,
                            &label,
                            "ingredient has no reference field to `items`",
                        ) {
                            slots[index][0] =
                                export_int(field, ingredient, Some("items"), ids, &label, losses);
                        }
                        if let Some(field) = require_role(
                            ifields,
                            &Role::Amount,
                            losses,
                            FILE,
                            TABLE,
                            &label,
                            "ingredient has no `amount` role",
                        ) {
                            slots[index][1] =
                                export_int(field, ingredient, None, ids, &label, losses);
                        }
                    }
                    for slot in slots {
                        parts.push(slot[0].to_string());
                        parts.push(slot[1].to_string());
                    }
                }
                rows_text.push(parts.join(","));
            }
            let craft_key = format!("{label}.craft");
            if !rows_text.is_empty()
                || baseline.is_some_and(|baseline| baseline.contains_key(&craft_key))
            {
                desired.push((craft_key, rows_text.join(",")));
            }
        }
    }
    (desired, ids_out)
}

/// Exports the project's shops as `shops.ini`, preserving a source template's
/// comments, key order and formatting when one exists.
pub(crate) fn export(
    project: &Project,
    template: Option<&IniDocument>,
    ids: &ExportIds,
    losses: &mut LossReport,
) -> Result<Vec<u8>, EoservError> {
    if let Some(doc) = template {
        let parsed = parse(doc)?;
        let baseline = baseline_entries(&parsed);
        let (driver, _) = desired_entries(project, Some(&baseline), ids, losses);
        Ok(doc.render_updates(&driver, &baseline, &managed_key)?)
    } else {
        let (driver, _) = desired_entries(project, None, ids, losses);
        let mut entries = vec![("Version".to_owned(), "2".to_owned())];
        entries.extend(driver);
        Ok(IniDocument::render_new(
            &[
                "Shop information (EOSERV / etheos format).",
                "Version 2: shop ids are NPC vendor ids.",
            ],
            &entries,
        ))
    }
}
