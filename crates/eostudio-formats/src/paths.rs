//! Path helpers shared by the format importers.
//!
//! File and folder names are matched without regard to ASCII case, while
//! unknown passthrough files keep their original spelling. Importers call
//! [`claim_source_path`] for every recognised file so two source files that
//! differ only in case are reported instead of silently overwriting data.

use std::collections::BTreeMap;

/// Normalises path separators and ASCII case for recognition.
pub(crate) fn lower_path(path: &str) -> String {
    path.replace('\\', "/").to_ascii_lowercase()
}

/// Records a recognised source path; returns both original paths when another
/// file already claimed the same spelled-without-case path.
pub(crate) fn claim_source_path(
    seen: &mut BTreeMap<String, String>,
    original: &str,
) -> Result<(), (String, String)> {
    let key = lower_path(original);
    if let Some(first) = seen.get(&key) {
        return Err((first.clone(), original.to_owned()));
    }
    seen.insert(key, original.to_owned());
    Ok(())
}

/// A plain-language error for two source files that differ only in case.
pub(crate) fn case_conflict_message(first: &str, second: &str) -> String {
    format!("`{first}` and `{second}` are the same data file; their names differ only in case")
}
