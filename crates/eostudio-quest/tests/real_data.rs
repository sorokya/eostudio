//! Tests against the real vanilla quest files in the test data (skipped when missing).

use std::path::PathBuf;

use eostudio_quest::{Catalog, Dialect, Severity, analyze, parse, translate};

fn quests_dir() -> Option<PathBuf> {
    let root = eostudio_testdata::server()?;
    let dir = root.join("quests");
    dir.is_dir().then_some(dir)
}

fn decode_cp1252(bytes: &[u8]) -> String {
    const HIGH: [char; 32] = [
        '\u{20ac}', '\u{0081}', '\u{201a}', '\u{0192}', '\u{201e}', '\u{2026}', '\u{2020}',
        '\u{2021}', '\u{02c6}', '\u{2030}', '\u{0160}', '\u{2039}', '\u{0152}', '\u{008d}',
        '\u{017d}', '\u{008f}', '\u{0090}', '\u{2018}', '\u{2019}', '\u{201c}', '\u{201d}',
        '\u{2022}', '\u{2013}', '\u{2014}', '\u{02dc}', '\u{2122}', '\u{0161}', '\u{203a}',
        '\u{0153}', '\u{009d}', '\u{017e}', '\u{0178}',
    ];
    bytes
        .iter()
        .map(|&byte| {
            if (0x80..=0x9f).contains(&byte) {
                HIGH[usize::from(byte - 0x80)]
            } else {
                char::from(byte)
            }
        })
        .collect()
}

#[test]
fn real_quest_files_parse_and_reprint() {
    let Some(dir) = quests_dir() else {
        eprintln!("skipping real_quest_files_parse_and_reprint: test data is missing");
        return;
    };
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .expect("read quests dir")
        .map(|entry| entry.expect("dir entry").path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "txt"))
        .collect();
    files.sort();
    assert!(!files.is_empty(), "no quest files in {}", dir.display());
    let catalog = Catalog::try_default_catalog().expect("default catalogue");
    for path in files {
        let name = path
            .file_name()
            .expect("file name")
            .to_string_lossy()
            .to_string();
        let bytes = std::fs::read(&path).expect("read quest");
        let text = decode_cp1252(&bytes);
        let parsed = parse(&text, Dialect::Original);
        let errors: Vec<_> = parsed
            .diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.severity == Severity::Error)
            .collect();
        assert!(errors.is_empty(), "{name}: parse errors: {errors:#?}");
        assert_eq!(parsed.reprint(), text, "{name}: reprint changed bytes");
        // Report semantic diagnostics for information; real files may carry raw-number
        // warnings and unknown-state errors.
        let analysis = analyze(&text, Dialect::Original, &catalog, None);
        let semantic_errors: Vec<_> = analysis
            .diagnostics
            .iter()
            .filter(|diagnostic| {
                diagnostic.severity == Severity::Error
                    && !parsed.diagnostics.iter().any(|parse_diag| {
                        parse_diag.span == diagnostic.span && parse_diag.code == diagnostic.code
                    })
            })
            .collect();
        if !semantic_errors.is_empty() {
            eprintln!("{name}: semantic errors: {semantic_errors:#?}");
        }
    }
}

#[test]
fn real_quest_files_translate_round_trip_deterministically() {
    let Some(dir) = quests_dir() else {
        eprintln!(
            "skipping real_quest_files_translate_round_trip_deterministically: test data is missing"
        );
        return;
    };
    let catalog = Catalog::try_default_catalog().expect("default catalogue");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .expect("read quests dir")
        .map(|entry| entry.expect("dir entry").path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "txt"))
        .collect();
    files.sort();
    for path in files {
        let name = path
            .file_name()
            .expect("file name")
            .to_string_lossy()
            .to_string();
        let bytes = std::fs::read(&path).expect("read quest");
        let text = decode_cp1252(&bytes);

        let eqf_a = translate(&text, Dialect::Original, Dialect::EoPlus, &catalog);
        let eqf_b = translate(&text, Dialect::Original, Dialect::EoPlus, &catalog);
        assert_eq!(eqf_a, eqf_b, "{name}: original -> eqf is deterministic");
        assert!(eqf_a.diagnostics.iter().all(|d| !d.is_error()));
        let parsed_eqf = parse(&eqf_a.text, Dialect::EoPlus);
        let eqf_errors: Vec<_> = parsed_eqf.errors().collect();
        assert!(
            eqf_errors.is_empty(),
            "{name}: translated eqf has parse errors: {eqf_errors:#?}\n{}",
            eqf_a.text
        );
        assert_eq!(parsed_eqf.reprint(), eqf_a.text);

        let original_a = translate(&eqf_a.text, Dialect::EoPlus, Dialect::Original, &catalog);
        let original_b = translate(&eqf_a.text, Dialect::EoPlus, Dialect::Original, &catalog);
        assert_eq!(
            original_a, original_b,
            "{name}: eqf -> original is deterministic"
        );
        let parsed_original = parse(&original_a.text, Dialect::Original);
        let original_errors: Vec<_> = parsed_original
            .diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .collect();
        assert!(
            original_errors.is_empty(),
            "{name}: round-tripped original has parse errors: {original_errors:#?}\n{}",
            original_a.text
        );
        assert_eq!(parsed_original.reprint(), original_a.text);
    }
}
