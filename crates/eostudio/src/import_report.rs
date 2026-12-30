//! Plain-language summary of one finished import for the Import Report tab.
//!
//! Raw counters (`counts: items=490`) and raw skip reasons are turned into
//! readable sentences here so the report says what came in, what was linked,
//! what was replaced or kept, and what was skipped.

use std::collections::BTreeMap;

use eostudio_core::link::LinkReport;
use eostudio_formats::ConflictCounts;

/// One file left out of the import, with the reason shown in the expandable list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportSkippedItem {
    pub name: String,
    pub reason: String,
}

/// The readable import summary shown above the loss table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportSummary {
    /// Plain entries such as `490 items`, `302 NPCs` and `282 maps`.
    pub incoming: Vec<String>,
    /// What the linking pass linked, or that everything was already linked.
    pub linked: String,
    /// What was added, replaced and kept from the project.
    pub conflicts: String,
    /// Files deliberately skipped, shown in an expandable list.
    pub skipped: Vec<ImportSkippedItem>,
}

impl ImportSummary {
    /// The opening sentence: what came in.
    pub fn incoming_sentence(&self) -> String {
        if self.incoming.is_empty() {
            return "Nothing was imported.".to_owned();
        }
        let list = join_words(&self.incoming);
        format!("Imported {list}")
    }
}

/// Formats a count with thousands separators (`14948` -> `14,948`).
pub fn format_count(count: usize) -> String {
    let digits = count.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

fn join_words(parts: &[String]) -> String {
    match parts {
        [] => String::new(),
        [one] => one.clone(),
        [first, second] => format!("{first} and {second}"),
        many => {
            let (last, rest) = many.split_last().expect("non-empty");
            format!("{} and {last}", rest.join(", "))
        }
    }
}

/// Order and plain plural label for the imported data sets.
const COUNT_LABELS: &[(&str, &str)] = &[
    ("items", "items"),
    ("npcs", "NPCs"),
    ("maps", "maps"),
    ("spells", "spells"),
    ("classes", "classes"),
    ("shops", "shops"),
    ("inns", "inns"),
    ("skill_masters", "skill masters"),
    ("quests", "quests"),
    ("drops", "drops"),
    ("talk", "talk lines"),
    ("edf", "client string tables"),
    ("ehf", "help pages"),
    ("gfx_files", "graphics libraries"),
    ("passthrough", "extra client files"),
    ("extra_server_files", "extra server files"),
    ("extra_eoserv_files", "extra EOSERV files"),
    ("extra_deep_files", "extra Deep files"),
];

fn count_label(key: &str) -> Option<&'static str> {
    COUNT_LABELS
        .iter()
        .find(|(candidate, _)| *candidate == key)
        .map(|(_, label)| *label)
}

fn incoming_entries(counts: &BTreeMap<String, usize>) -> Vec<String> {
    let mut entries = Vec::new();
    for (key, lane) in COUNT_LABELS {
        let count = counts.get(*key).copied().unwrap_or(0);
        if count > 0 {
            entries.push(format!("{} {}", format_count(count), lane));
        }
    }
    for (key, count) in counts {
        if *count == 0 || count_label(key).is_some() || key == "gfx_bitmaps" {
            continue;
        }
        let label = eostudio_core::link::sentence_case_label(&crate::display::table_title(key));
        entries.push(format!("{} {}", format_count(*count), label));
    }
    entries
}

fn conflicts_sentence(conflicts: &ConflictCounts) -> String {
    let added = conflicts.added;
    let replaced = conflicts.overwritten;
    let kept = conflicts.skipped;
    let entry = |count: usize| if count == 1 { "entry" } else { "entries" };
    if added == 0 && replaced == 0 && kept == 0 {
        "No records were added, replaced or kept.".to_owned()
    } else if added > 0 && replaced == 0 && kept == 0 {
        format!(
            "Added {} new {}; nothing was replaced or kept.",
            format_count(added),
            entry(added)
        )
    } else if added == 0 && replaced > 0 && kept == 0 {
        format!(
            "Replaced {} existing {}; nothing was added or kept.",
            format_count(replaced),
            entry(replaced)
        )
    } else if added == 0 && replaced == 0 && kept > 0 {
        format!(
            "Kept {} project {}; nothing was added or replaced.",
            format_count(kept),
            entry(kept)
        )
    } else {
        let mut parts = Vec::new();
        if added > 0 {
            parts.push(format!(
                "added {} new {}",
                format_count(added),
                entry(added)
            ));
        }
        if replaced > 0 {
            parts.push(format!(
                "replaced {} existing {}",
                format_count(replaced),
                entry(replaced)
            ));
        }
        if kept > 0 {
            parts.push(format!(
                "kept {} project {}",
                format_count(kept),
                entry(kept)
            ));
        }
        let mut text = join_words(&parts);
        text.push('.');
        let mut chars = text.chars();
        if let Some(first) = chars.next() {
            text = first.to_uppercase().collect::<String>() + chars.as_str();
        }
        text
    }
}

fn linked_sentence(link: &LinkReport) -> String {
    let mut summary = link.summary();
    if !summary.ends_with('.') {
        summary.push('.');
    }
    summary
}

/// Cleans a skip reason into one plain sentence naming the file once.
pub fn plain_skip_reason(name: &str, reason: &str) -> String {
    let mut text = reason.trim().to_owned();
    if text.ends_with('.') {
        text.pop();
    }
    // Paths in detector reasons are replaced by the file name shown in the list.
    if let Some(start) = text.find(name) {
        let prefix = &text[..start];
        // Keep text before a preceding path separator too (`Could not read /tmp/x`).
        if (prefix.ends_with('/') || prefix.ends_with('\\'))
            && let Some(cut) = text[..start].rfind([' ', '(']).map(|index| index + 1)
        {
            text = format!("{}{}", &text[..cut], &text[start..]);
        }
    }
    text = text.replace(
        "per-user client configuration, not tracked",
        "per-user client configuration is not tracked",
    );
    let mut chars = text.chars();
    if let Some(first) = chars.next() {
        let lower = first.to_lowercase().collect::<String>();
        text = lower + chars.as_str();
    }
    let mut chars = text.chars();
    if let Some(first) = chars.next() {
        text = first.to_uppercase().collect::<String>() + chars.as_str();
    }
    if !text.ends_with('.') {
        text.push('.');
    }
    text
}

/// Builds the plain summary for one finished import.
pub fn build_import_summary(
    counts: &BTreeMap<String, usize>,
    link: &LinkReport,
    conflicts: &ConflictCounts,
    skipped: Vec<ImportSkippedItem>,
    imported: usize,
) -> ImportSummary {
    let mut incoming = incoming_entries(counts);
    if incoming.is_empty() && imported > 0 {
        incoming.push(format!(
            "{} data {}",
            format_count(imported),
            if imported == 1 { "set" } else { "sets" }
        ));
    }
    let mut cleaned_skipped: Vec<ImportSkippedItem> = Vec::new();
    for item in skipped {
        let name = item.name.trim().to_owned();
        if name.is_empty() {
            continue;
        }
        let reason = plain_skip_reason(&name, &item.reason);
        if cleaned_skipped
            .iter()
            .any(|existing| existing.name == name && existing.reason == reason)
        {
            continue;
        }
        cleaned_skipped.push(ImportSkippedItem { name, reason });
    }
    ImportSummary {
        incoming,
        linked: linked_sentence(link),
        conflicts: conflicts_sentence(conflicts),
        skipped: cleaned_skipped,
    }
}
