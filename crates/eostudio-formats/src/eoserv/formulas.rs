//! EOSERV/etheos `formulas.ini` mapping, reusing the M4.5 converter.
//!
//! Sources: `../etheos/data/formulas.ini` (RPN tokens);
//! `../etheos/src/util/rpn.cpp:41-180` (evaluator and reversed token order);
//! `eostudio_core::eoserv_formulas` (`eoserv_rpn_to_infix`,
//! `formulas_from_eoserv_ini`, `formulas_to_eoserv_ini` and their loss
//! entries; `docs/combat.md` §6).

use std::collections::{BTreeMap, BTreeSet};

use eostudio_core::eoserv_formulas::{
    ConversionLoss, eoserv_rpn_to_infix, formula_field_for_eoserv_key, formulas_from_eoserv_ini,
    formulas_to_eoserv_ini, infix_to_eoserv_rpn,
};
use eostudio_core::formulas::Formulas;
use eostudio_core::project::Project;

use crate::ConflictPolicy;

use crate::loss::{LossAction, LossEntry, LossReport};

use super::ini::IniDocument;
use super::{EoservError, EoservImportReport};

const FILE: &str = "formulas.ini";
const TABLE: &str = "formulas";

fn conversion_losses(losses: &[ConversionLoss], report: &mut LossReport) {
    for loss in losses {
        let dropped = loss.reason.contains("omitted")
            || loss.reason.contains("no key")
            || loss.reason.contains("no such function");
        report.push(LossEntry::new(
            "formula-conversion",
            if dropped {
                LossAction::Dropped
            } else {
                LossAction::Approximated
            },
            FILE,
            TABLE,
            "",
            loss.construct.clone(),
            loss.reason.clone(),
        ));
    }
}

/// Imports `formulas.ini` into `project.formulas`, keeping the converter's
/// loss entries.
pub(crate) fn import(
    doc: &IniDocument,
    project: &mut Project,
    report: &mut EoservImportReport,
    policy: ConflictPolicy,
    has_existing_data: bool,
) -> Result<(), EoservError> {
    let mut text = String::new();
    for entry in doc.entries() {
        text.push_str(entry.key().unwrap_or(""));
        text.push_str(" = ");
        text.push_str(entry.value().unwrap_or(""));
        text.push('\n');
    }
    let (formulas, losses) = formulas_from_eoserv_ini(&text)
        .map_err(|error| EoservError::invalid(FILE, error.to_string()))?;
    let exists = has_existing_data || project.formulas != Formulas::defaults();
    if !report.conflicts.decide(exists, policy) {
        report.counts.insert("formulas".to_owned(), 0);
        return Ok(());
    }
    conversion_losses(&losses, &mut report.losses);
    let count = doc.entries().count();
    project.formulas = formulas;
    project.mark_formulas_dirty();
    report.counts.insert("formulas".to_owned(), count);
    Ok(())
}

// Mirrors the variable renaming in `eostudio_core::eoserv_formulas`
// (`adj_str` -> `str`, ...); kept here so template baselines and exported
// values use the same token mapping.
fn map_variables(rpn: &str) -> String {
    rpn.split_whitespace()
        .map(|token| match token {
            "adj_str" => "str",
            "adj_int" => "int",
            "adj_wis" => "wis",
            "adj_agi" => "agi",
            "adj_con" => "con",
            "adj_cha" => "cha",
            other => other,
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn canonical_for_expr(expr: &str) -> Option<String> {
    let converted = infix_to_eoserv_rpn(expr).ok()?;
    Some(map_variables(&converted.text))
}

fn expr_for_key(formulas: &Formulas, key: &str) -> Option<String> {
    if let Some(field) = formula_field_for_eoserv_key(key) {
        return formulas.get(&field).map(str::to_owned);
    }
    formulas.formulas.get(key).map(|def| def.expr.clone())
}

fn baseline_entries(doc: &IniDocument) -> Result<BTreeMap<String, String>, EoservError> {
    let mut baseline = BTreeMap::new();
    for entry in doc.entries() {
        let key = entry.key().unwrap_or("");
        let value = entry.value().unwrap_or("");
        let converted = eoserv_rpn_to_infix(value)
            .map_err(|error| EoservError::invalid(FILE, format!("`{key}`: {error}")))?;
        let canonical = canonical_for_expr(&converted.text).ok_or_else(|| {
            EoservError::invalid(FILE, format!("`{key}` cannot be converted back to RPN"))
        })?;
        baseline.insert(key.to_owned(), canonical);
    }
    Ok(baseline)
}

fn desired_entries(
    project: &Project,
    template_keys: Option<&BTreeSet<String>>,
    baseline: Option<&BTreeMap<String, String>>,
) -> Vec<(String, String)> {
    let formulas = &project.formulas;
    let defaults = Formulas::defaults();
    let mut desired = Vec::new();
    let mut seen = BTreeSet::new();

    if let Some(keys) = template_keys {
        for key in keys {
            if let Some(expr) = expr_for_key(formulas, key)
                && let Some(rpn) = canonical_for_expr(&expr)
            {
                desired.push((key.clone(), rpn));
                seen.insert(key.clone());
            }
        }
    }

    // Add formulas that differ from the defaults (a vanilla project has no
    // template, so all EOSERV keys are emitted there).
    let names: Vec<String> = formulas.formulas.keys().cloned().collect();
    for name in names {
        let Some(key) = eostudio_core::eoserv_formulas::eoserv_key_for_formula(&name) else {
            continue;
        };
        let key = key.to_owned();
        if seen.contains(&key) {
            continue;
        }
        let expr = formulas.formulas[&name].expr.clone();
        let is_default = defaults
            .formulas
            .get(&name)
            .is_some_and(|def| def.expr == expr);
        if template_keys.is_some() && is_default {
            continue;
        }
        if let Some(rpn) = canonical_for_expr(&expr) {
            desired.push((key.clone(), rpn));
            seen.insert(key);
        }
    }
    for (id, group) in &formulas.stat_groups {
        for (stat, expr) in [
            (eostudio_core::formulas::StatField::Damage, &group.damage),
            (
                eostudio_core::formulas::StatField::Accuracy,
                &group.accuracy,
            ),
            (eostudio_core::formulas::StatField::Evade, &group.evade),
            (eostudio_core::formulas::StatField::Armor, &group.armor),
        ] {
            let key = eostudio_core::eoserv_formulas::eoserv_key_for_group(*id, stat);
            if seen.contains(&key) {
                continue;
            }
            let is_default = defaults.stat_groups.get(id).is_some_and(|default| {
                let default_expr = match stat {
                    eostudio_core::formulas::StatField::Damage => &default.damage,
                    eostudio_core::formulas::StatField::Accuracy => &default.accuracy,
                    eostudio_core::formulas::StatField::Evade => &default.evade,
                    eostudio_core::formulas::StatField::Armor => &default.armor,
                };
                default_expr == expr
            });
            if template_keys.is_some() && is_default {
                continue;
            }
            if let Some(rpn) = canonical_for_expr(expr) {
                desired.push((key.clone(), rpn));
                seen.insert(key);
            }
        }
    }
    let _ = baseline;
    desired
}

fn filter_losses(
    losses: &[ConversionLoss],
    project: &Project,
    template_exists: bool,
    report: &mut LossReport,
) {
    let defaults = Formulas::defaults();
    let mut kept = Vec::new();
    for loss in losses {
        if template_exists
            && loss.reason.contains("no key for this formula")
            && let Some(rest) = loss.construct.strip_prefix("formula `")
            && let Some(name) = rest.strip_suffix('`')
        {
            let is_default = project
                .formulas
                .formulas
                .get(name)
                .zip(defaults.formulas.get(name))
                .is_some_and(|(current, default)| current.expr == default.expr);
            if is_default {
                continue;
            }
        }
        kept.push(loss.clone());
    }
    conversion_losses(&kept, report);
}

/// Exports `project.formulas` as `formulas.ini`.
pub(crate) fn export(
    project: &Project,
    template: Option<&IniDocument>,
    losses: &mut LossReport,
) -> Result<Vec<u8>, EoservError> {
    let core_export = formulas_to_eoserv_ini(&project.formulas);
    if let Some(doc) = template {
        let baseline = baseline_entries(doc)?;
        let keys: BTreeSet<String> = doc
            .entries()
            .filter_map(|entry| entry.key().map(str::to_owned))
            .collect();
        let desired = desired_entries(project, Some(&keys), Some(&baseline));
        let managed: BTreeSet<String> = keys
            .iter()
            .chain(desired.iter().map(|(key, _)| key))
            .cloned()
            .collect();
        let rendered = doc.render_updates(&desired, &baseline, &|key| managed.contains(key))?;
        filter_losses(&core_export.losses, project, true, losses);
        Ok(rendered)
    } else {
        filter_losses(&core_export.losses, project, false, losses);
        Ok(core_export.text.into_bytes())
    }
}
