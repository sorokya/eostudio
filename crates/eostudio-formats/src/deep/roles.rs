//! Role-based checks and schema-bound clamping for the Deep mappings
//! (DESIGN.md §4.8 D37; `docs/milestones/M9.md` task B).
//!
//! Deep layouts bind the same canonical field names as the schema, so the
//! generic codec does the byte-level mapping. The Deep record semantics still
//! depend on schema roles (an own `id`, owner/ref links, the drop-rate row,
//! inn coordinate groups, ...): every role the Deep importer/exporter relies
//! on is checked here through the shared EOSERV role helpers, and a missing
//! role becomes a `missing-role` loss entry instead of a panic.
//!
//! Clamping exists because Deep encodes some fields wider than the project
//! model: for example `min_level`/`max_level` are shorts in
//! `serv_shops.epf` and `serv_trainers.epf` but char-capacity 0..=252 fields
//! in the schema (`../reoserv/src/utils/load_shop_file.rs:105-107`,
//! `load_skill_master_file.rs:101-103`). Values outside the schema bounds are
//! clamped with a `value-clamped` loss entry so the project remains loadable.

use eostudio_core::record::{Record, Value};
use eostudio_core::schema::{Field, FieldType, Role, Schema, Stat};

use crate::eoserv::roles::{
    find_role, list_struct_fields, missing_role, require_ref, require_role,
};
use crate::loss::{LossAction, LossEntry, LossReport};

fn require_role_i(
    fields: &[Field],
    role: &Role,
    report: &mut LossReport,
    file: &str,
    table: &str,
    feature: &str,
) {
    let detail = format!(
        "schema has no field with the `{role}` role; the Deep {feature} mapping that needs it is skipped"
    );
    let _ = require_role(fields, role, report, file, table, "", &detail);
}

fn require_ref_i(
    fields: &[Field],
    target: &str,
    report: &mut LossReport,
    file: &str,
    table: &str,
    feature: &str,
) {
    let detail = format!(
        "schema has no reference field to `{target}`; the Deep {feature} mapping that needs it is skipped"
    );
    let _ = require_ref(fields, target, report, file, table, "", &detail);
}

fn struct_fields<'a>(
    fields: &'a [Field],
    role: &Role,
    report: &mut LossReport,
    file: &str,
    table: &str,
    feature: &str,
) -> Option<&'a [Field]> {
    let Some(field) = find_role(fields, role) else {
        missing_role(
            report,
            file,
            table,
            "",
            &role.to_string(),
            &format!(
                "schema has no field with the `{role}` role; the Deep {feature} mapping that needs it is skipped"
            ),
        );
        return None;
    };
    match list_struct_fields(field) {
        Some(subfields) => Some(subfields),
        None => {
            missing_role(
                report,
                file,
                table,
                "",
                &role.to_string(),
                &format!(
                    "`{role}` is not a list of structs; the Deep {feature} mapping is skipped"
                ),
            );
            None
        }
    }
}

/// Checks the schema roles the Deep converter needs for `table` and records a
/// `missing-role` loss entry for each one that is absent.
pub fn report_missing_roles(table: &str, schema: &Schema, file: &str, report: &mut LossReport) {
    let fields = &schema.fields;
    match table {
        "shops" => {
            require_role_i(fields, &Role::Id, report, file, table, "shop id");
            require_role_i(fields, &Role::Name, report, file, table, "shop name");
            require_role_i(
                fields,
                &Role::MinLevel,
                report,
                file,
                table,
                "shop level limit",
            );
            require_role_i(
                fields,
                &Role::MaxLevel,
                report,
                file,
                table,
                "shop level limit",
            );
            require_ref_i(fields, "classes", report, file, table, "shop class");
            if let Some(trades) =
                struct_fields(fields, &Role::TradeList, report, file, table, "shop trades")
            {
                require_ref_i(trades, "items", report, file, table, "shop trade item");
                require_role_i(
                    trades,
                    &Role::BuyPrice,
                    report,
                    file,
                    table,
                    "shop trade buy price",
                );
                require_role_i(
                    trades,
                    &Role::SellPrice,
                    report,
                    file,
                    table,
                    "shop trade sell price",
                );
                require_role_i(
                    trades,
                    &Role::MaxAmount,
                    report,
                    file,
                    table,
                    "shop trade max amount",
                );
            }
            if let Some(crafts) =
                struct_fields(fields, &Role::CraftList, report, file, table, "shop crafts")
            {
                require_ref_i(crafts, "items", report, file, table, "shop crafted item");
                if let Some(ingredients) = struct_fields(
                    crafts,
                    &Role::IngredientList,
                    report,
                    file,
                    table,
                    "shop ingredients",
                ) {
                    require_ref_i(
                        ingredients,
                        "items",
                        report,
                        file,
                        table,
                        "shop ingredient item",
                    );
                    require_role_i(
                        ingredients,
                        &Role::Amount,
                        report,
                        file,
                        table,
                        "shop ingredient amount",
                    );
                }
            }
        }
        "skill_masters" => {
            require_role_i(fields, &Role::Id, report, file, table, "trainer id");
            require_role_i(fields, &Role::Name, report, file, table, "trainer name");
            require_role_i(
                fields,
                &Role::MinLevel,
                report,
                file,
                table,
                "trainer level limit",
            );
            require_role_i(
                fields,
                &Role::MaxLevel,
                report,
                file,
                table,
                "trainer level limit",
            );
            require_ref_i(fields, "classes", report, file, table, "trainer class");
            if let Some(skills) = struct_fields(
                fields,
                &Role::SkillList,
                report,
                file,
                table,
                "trainer skills",
            ) {
                require_ref_i(skills, "spells", report, file, table, "trainer spell");
                require_role_i(
                    skills,
                    &Role::LevelRequirement,
                    report,
                    file,
                    table,
                    "trainer level requirement",
                );
                require_ref_i(
                    skills,
                    "classes",
                    report,
                    file,
                    table,
                    "trainer class requirement",
                );
                require_role_i(skills, &Role::Price, report, file, table, "trainer price");
                require_role_i(
                    skills,
                    &Role::SkillRequirements,
                    report,
                    file,
                    table,
                    "trainer spell requirements",
                );
                for stat in [
                    Stat::Str,
                    Stat::Intl,
                    Stat::Wis,
                    Stat::Agi,
                    Stat::Con,
                    Stat::Cha,
                ] {
                    require_role_i(
                        skills,
                        &Role::Stat(stat),
                        report,
                        file,
                        table,
                        "trainer stat requirement",
                    );
                }
            }
        }
        "drops" => {
            require_role_i(fields, &Role::Owner, report, file, table, "drop owner");
            require_ref_i(fields, "npcs", report, file, table, "drop owner");
            if let Some(drops) = schema.fields.iter().find_map(|field| {
                list_struct_fields(field)
                    .filter(|subfields| find_role(subfields, &Role::DropRate).is_some())
            }) {
                require_ref_i(drops, "items", report, file, table, "drop item");
                require_role_i(
                    drops,
                    &Role::MinAmount,
                    report,
                    file,
                    table,
                    "drop min amount",
                );
                require_role_i(
                    drops,
                    &Role::MaxAmount,
                    report,
                    file,
                    table,
                    "drop max amount",
                );
                require_role_i(drops, &Role::DropRate, report, file, table, "drop rate");
            } else {
                missing_role(
                    report,
                    file,
                    table,
                    "",
                    "drop_rate",
                    "schema has no list-of-struct field with a `drop_rate` row role; the Deep drop table remains a plain record list",
                );
            }
        }
        "inns" => {
            require_role_i(fields, &Role::Id, report, file, table, "inn id");
            require_role_i(fields, &Role::Name, report, file, table, "inn name");
            require_role_i(
                fields,
                &Role::SleepCost,
                report,
                file,
                table,
                "inn sleep cost",
            );
            for group in ["spawn", "sleep", "alternate_spawn"] {
                let group = group.to_owned();
                require_role_i(
                    fields,
                    &Role::CoordMap(Some(group.clone())),
                    report,
                    file,
                    table,
                    "inn spawn coordinates",
                );
                require_role_i(
                    fields,
                    &Role::CoordX(Some(group.clone())),
                    report,
                    file,
                    table,
                    "inn spawn coordinates",
                );
                require_role_i(
                    fields,
                    &Role::CoordY(Some(group)),
                    report,
                    file,
                    table,
                    "inn spawn coordinates",
                );
            }
            require_role_i(
                fields,
                &Role::AlternateSpawnLevel,
                report,
                file,
                table,
                "inn alternate spawn",
            );
            if let Some(questions) = struct_fields(
                fields,
                &Role::QuestionList,
                report,
                file,
                table,
                "inn questions",
            ) {
                require_role_i(
                    questions,
                    &Role::Question,
                    report,
                    file,
                    table,
                    "inn question",
                );
                require_role_i(questions, &Role::Answer, report, file, table, "inn answer");
            }
        }
        "talk" => {
            require_role_i(fields, &Role::Owner, report, file, table, "talk owner");
            require_ref_i(fields, "npcs", report, file, table, "talk owner");
            require_role_i(fields, &Role::TalkRate, report, file, table, "talk rate");
            if let Some(messages) = struct_fields(
                fields,
                &Role::TalkMessages,
                report,
                file,
                table,
                "talk messages",
            ) {
                require_role_i(
                    messages,
                    &Role::TalkMessage,
                    report,
                    file,
                    table,
                    "talk message",
                );
            }
        }
        _ => {}
    }
}

/// Clamps every integer in `record` to its schema field bounds, reporting a
/// `value-clamped` loss entry whenever the value moved.
pub fn clamp_record_to_schema(
    schema: &Schema,
    record: &Record,
    file: &str,
    table: &str,
    label: &str,
    report: &mut LossReport,
) -> Record {
    clamp_record_fields(schema, &schema.fields, record, file, table, label, report)
}

#[allow(clippy::too_many_arguments)]
fn clamp_record_fields(
    schema: &Schema,
    fields: &[Field],
    record: &Record,
    file: &str,
    table: &str,
    label: &str,
    report: &mut LossReport,
) -> Record {
    let mut out = record.clone();
    for field in fields {
        let Some(value) = record.get(&field.name) else {
            continue;
        };
        let clamped = clamp_value(
            schema,
            &field.ty,
            Some(field),
            value,
            file,
            table,
            label,
            report,
        );
        out.insert(field.name.clone(), clamped);
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn clamp_value(
    schema: &Schema,
    ty: &FieldType,
    field: Option<&Field>,
    value: &Value,
    file: &str,
    table: &str,
    label: &str,
    report: &mut LossReport,
) -> Value {
    match (ty, value) {
        (FieldType::Int { min, max }, Value::Int(number)) => {
            let number = *number;
            let min = *min;
            let max = *max;
            if number < min || number > max {
                let clamped = number.clamp(min, max);
                report.push(
                    LossEntry::new(
                        "value-clamped",
                        LossAction::Normalised,
                        file,
                        table,
                        label,
                        field.map(|field| field.name.clone()).unwrap_or_default(),
                        format!(
                            "value {number} is outside the schema field range {min}..={max}; {clamped} is used"
                        ),
                    )
                    .old(number.to_string())
                    .new_value(clamped.to_string()),
                );
                Value::Int(clamped)
            } else {
                Value::Int(number)
            }
        }
        (FieldType::List { item, .. }, Value::List(values)) => Value::List(
            values
                .iter()
                .map(|element| match item.as_ref() {
                    FieldType::Struct(subfields) => match element {
                        Value::Struct(inner) => Value::Struct(clamp_record_fields(
                            schema, subfields, inner, file, table, label, report,
                        )),
                        other => other.clone(),
                    },
                    other_ty => {
                        clamp_value(schema, other_ty, field, element, file, table, label, report)
                    }
                })
                .collect(),
        ),
        (FieldType::Struct(subfields), Value::Struct(inner)) => Value::Struct(clamp_record_fields(
            schema, subfields, inner, file, table, label, report,
        )),
        _ => value.clone(),
    }
}
