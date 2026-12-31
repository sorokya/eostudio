//! EOSERV/etheos `formulas.ini` mapping, reusing the M4.5 converter.
//!
//! Sources: `../etheos/data/formulas.ini` (RPN tokens);
//! `../etheos/src/util/rpn.cpp:41-180` (evaluator and reversed token order);
//! `eostudio_core::eoserv_formulas` (`eoserv_rpn_to_infix`,
//! `formulas_from_eoserv_ini`, `formulas_to_eoserv_ini` and their loss
//! entries; `docs/combat.md` §6).

use eostudio_core::eoserv_formulas::{
    ConversionLoss, formulas_from_eoserv_ini, formulas_to_eoserv_ini,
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

/// Exports `project.formulas` as freshly written `formulas.ini`.
pub(crate) fn export(project: &Project, losses: &mut LossReport) -> Result<Vec<u8>, EoservError> {
    let core_export = formulas_to_eoserv_ini(&project.formulas);
    conversion_losses(&core_export.losses, losses);
    Ok(core_export.text.into_bytes())
}
