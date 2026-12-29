//! Checks that `docs/gui/coverage.md` stays in step with the built-in GUI data.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use eostudio_core::gui::{builtin, builtin_for_preset};

fn coverage_text() -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/gui/coverage.md");
    fs::read_to_string(&path).unwrap_or_else(|error| panic!("reading {}: {error}", path.display()))
}

fn section<'a>(text: &'a str, name: &str) -> &'a str {
    let start_marker = format!("<!-- coverage:{name} -->");
    let end_marker = format!("<!-- coverage:{name}-end -->");
    let start = text
        .find(&start_marker)
        .unwrap_or_else(|| panic!("missing {start_marker}"));
    let rest = &text[start + start_marker.len()..];
    let end = rest
        .find(&end_marker)
        .unwrap_or_else(|| panic!("missing {end_marker}"));
    &rest[..end]
}

fn unquote(token: &str) -> &str {
    token.trim().trim_matches('`')
}

fn table_rows<'a>(text: &'a str, data: &str, label: &str) -> Vec<Vec<&'a str>> {
    section(text, data)
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with('|') && !line.starts_with("|---"))
        .filter(|line| {
            !line.starts_with("| Screen ")
                && !line.starts_with("| Element ")
                && !line.starts_with("| Special ")
                && !line.starts_with("| Message ")
        })
        .map(|line| line.trim_matches('|').split('|').map(str::trim).collect())
        .filter(|cells: &Vec<&str>| cells.len() >= 2)
        .collect::<Vec<_>>()
        .into_iter()
        .map(|cells| {
            assert!(
                cells.iter().all(|cell| !cell.is_empty()),
                "empty cell in {label:?}: {cells:?}"
            );
            cells
        })
        .collect()
}

fn check_recordings_cell(cell: &str, key: &str, label: &str) {
    if cell == "none" || cell.parse::<usize>().is_ok() {
        return;
    }
    let names: Vec<&str> = cell.split(',').map(str::trim).collect();
    assert!(
        !names.is_empty(),
        "{label} {key} has an empty recordings cell"
    );
    for name in names {
        assert!(
            name.len() > 2 && name.starts_with('`') && name.ends_with('`'),
            "{label} {key} recording name must be backticked, got {name:?}"
        );
    }
}

fn assert_title_case(name: &str, context: &str) {
    for word in name.split(|c: char| !c.is_ascii_alphabetic() && c != '\'') {
        let Some(first) = word.chars().next() else {
            continue;
        };
        assert!(
            first.is_uppercase(),
            "{context}: {name:?} is not Title Case (word {word:?})"
        );
    }
}

#[test]
fn screen_and_part_names_are_title_case_and_unique() {
    for (label, data) in [
        ("0.3.29K", builtin()),
        ("0.0.28", builtin_for_preset("0.0.28")),
    ] {
        for (key, screen) in &data.screens {
            assert_title_case(&screen.name, &format!("{label} screen {key}"));
            let mut parts: BTreeMap<String, &str> = BTreeMap::new();
            for element in &screen.elements {
                let context = format!("{label} {key}.{}", element.id);
                assert_title_case(&element.name, &context);
                assert!(
                    parts
                        .insert(element.name.to_lowercase(), element.id.as_str())
                        .is_none(),
                    "{label} screen {key} has duplicate part name {:?} ({} and {})",
                    element.name,
                    parts[&element.name.to_lowercase()],
                    element.id
                );
                for case in &element.cases {
                    if let Some(name) = &case.fields.name {
                        assert_title_case(name, &format!("{context} case"));
                    }
                }
            }
        }
    }
}

#[test]
fn value_and_action_names_are_title_case_and_descriptions_are_plain() {
    for (label, data) in [
        ("0.3.29K", builtin()),
        ("0.0.28", builtin_for_preset("0.0.28")),
    ] {
        let mut names: BTreeMap<String, String> = BTreeMap::new();
        let mut seen = |key: &str, name: &str, context: &str| {
            assert_title_case(name, context);
            let lower = name.to_lowercase();
            assert!(
                names.insert(lower, format!("{context} ({key})")).is_none(),
                "{context}: duplicate value or action name {name:?} (also {})",
                names.get(&name.to_lowercase()).cloned().unwrap_or_default()
            );
        };
        for (key, value) in &data.values {
            seen(key, &value.name, &format!("{label} value {key}"));
            let description = &value.description;
            assert!(
                !description.is_empty(),
                "{label} value {key} has no description"
            );
            assert!(
                !["::", "_", ".cpp", "->"]
                    .iter()
                    .any(|token| description.contains(token)),
                "{label} value {key} description is not plain: {description:?}"
            );
            assert!(
                description.chars().count() <= 120,
                "{label} value {key} description is too long ({} chars): {description:?}",
                description.chars().count()
            );
        }
        for (key, action) in &data.actions {
            seen(key, &action.name, &format!("{label} action {key}"));
            let description = &action.description;
            assert!(
                !description.is_empty(),
                "{label} action {key} has no description"
            );
            assert!(
                !["::", "_", ".cpp", "->"]
                    .iter()
                    .any(|token| description.contains(token)),
                "{label} action {key} description is not plain: {description:?}"
            );
            assert!(
                description.chars().count() <= 120,
                "{label} action {key} description is too long ({} chars): {description:?}",
                description.chars().count()
            );
        }
    }
}

#[test]
fn coverage_lists_every_screen_element_source_message_and_special() {
    let data = builtin();
    let text = coverage_text();

    // Screens: table rows, element counts and kinds must match the built-in data.
    let mut listed_screens = BTreeMap::new();
    for row in table_rows(&text, "screens", "screens") {
        let key = unquote(row[0]).to_owned();
        let elements: usize = row[3]
            .parse()
            .unwrap_or_else(|_| panic!("screen {key} has a non-numeric element count: {row:?}"));
        let recordings = row[4];
        check_recordings_cell(recordings, &key, "screen");
        if recordings == "none" {
            assert!(
                text.lines().any(|line| {
                    line.contains(&format!("`{key}`")) && line.contains("checked against the code:")
                }),
                "screen {key} has no recording and needs a `checked against the code:` line"
            );
        }
        assert!(
            listed_screens.insert(key.clone(), elements).is_none(),
            "duplicate screen row {key}"
        );
    }
    let builtin_screen_keys: Vec<&str> = data.screens.keys().map(String::as_str).collect();
    let mut listed_keys: Vec<&str> = listed_screens.keys().map(String::as_str).collect();
    listed_keys.sort_unstable();
    assert_eq!(
        listed_keys, builtin_screen_keys,
        "coverage screen table does not match the built-in screens"
    );
    for (key, screen) in &data.screens {
        assert_eq!(
            listed_screens[key],
            screen.elements.len(),
            "coverage element count for screen {key} is stale"
        );
    }

    // Every element key is listed under its screen and no listed key is unknown.
    let mut listed_elements: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for line in section(&text, "elements").lines() {
        let line = line.trim();
        let Some(rest) = line.strip_prefix("- `") else {
            continue;
        };
        let Some((screen, keys)) = rest.split_once("`: ") else {
            panic!("bad element list line: {line}");
        };
        let ids: Vec<String> = keys
            .split(',')
            .map(|token| unquote(token).to_owned())
            .filter(|token| !token.is_empty())
            .collect();
        assert!(
            listed_elements.insert(screen.to_owned(), ids).is_none(),
            "duplicate element list for {screen}"
        );
    }
    assert_eq!(
        listed_elements.len(),
        data.screens.len(),
        "coverage element list must have one line per screen"
    );
    for (key, screen) in &data.screens {
        let listed = listed_elements
            .get(key)
            .unwrap_or_else(|| panic!("screen {key} missing from element list"));
        let actual: Vec<&str> = screen.elements.iter().map(|e| e.id.as_str()).collect();
        let listed_refs: Vec<&str> = listed.iter().map(String::as_str).collect();
        assert_eq!(
            listed_refs, actual,
            "element keys for screen {key} do not match the data"
        );
    }

    // Every element source is listed with its exact value and resolves to a value key.
    let mut listed_sources = BTreeMap::new();
    for row in table_rows(&text, "sources", "sources") {
        let element = unquote(row[0]).to_owned();
        let source = unquote(row[1]).to_owned();
        assert!(
            listed_sources
                .insert(element.clone(), source.clone())
                .is_none(),
            "duplicate source row {element}"
        );
    }
    let mut actual_sources = BTreeMap::new();
    for (screen_key, screen) in &data.screens {
        for element in &screen.elements {
            if let Some(source) = &element.source {
                let key = format!("{screen_key}.{}", element.id);
                assert!(
                    data.values.contains_key(source),
                    "element {key} names missing value source {source}"
                );
                actual_sources.insert(key, source.clone());
            }
        }
    }
    assert_eq!(
        listed_sources, actual_sources,
        "coverage source table does not match the element sources"
    );

    // Specials: every special used by an element is listed and no listed special is unknown.
    let mut listed_specials: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for row in table_rows(&text, "specials", "specials") {
        let special = unquote(row[0]).to_owned();
        let mut elements = Vec::new();
        for token in row[1].split(',') {
            let token = unquote(token);
            if !token.is_empty() {
                elements.push(token.to_owned());
            }
        }
        assert!(
            listed_specials.insert(special.clone(), elements).is_none(),
            "duplicate special row {special}"
        );
    }
    let mut actual_specials: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (screen_key, screen) in &data.screens {
        for element in &screen.elements {
            if let Some(special) = &element.special {
                actual_specials
                    .entry(special.clone())
                    .or_default()
                    .push(format!("{screen_key}.{}", element.id));
            }
        }
    }
    for elements in actual_specials.values_mut() {
        elements.sort();
    }
    for elements in listed_specials.values_mut() {
        elements.sort();
    }
    assert_eq!(
        listed_specials, actual_specials,
        "coverage specials table does not match the data"
    );
    for (screen_key, screen) in &data.screens {
        for element in &screen.elements {
            if let Some(special) = &element.special {
                let key = format!("{screen_key}.{}", element.id);
                assert!(
                    listed_specials
                        .get(special)
                        .is_some_and(|entries| entries.iter().any(|entry| entry == &key)),
                    "special {special} element {key} missing from coverage"
                );
            }
        }
    }

    // Messages: every key appears and every listed key exists in the built-in data.
    let mut listed_messages = BTreeMap::new();
    for row in table_rows(&text, "messages", "messages") {
        let key = unquote(row[0]).to_owned();
        let category = unquote(row[1]).to_owned();
        let trigger = unquote(row[2]).to_owned();
        assert!(
            listed_messages
                .insert(key.clone(), (category, trigger))
                .is_none(),
            "duplicate message row {key}"
        );
    }
    let builtin_messages: BTreeMap<String, (String, String)> = data
        .messages
        .messages
        .iter()
        .map(|(key, message)| {
            (
                key.clone(),
                (
                    message.category.clone().unwrap_or_default(),
                    message.trigger.as_str().to_owned(),
                ),
            )
        })
        .collect();
    assert_eq!(
        listed_messages, builtin_messages,
        "coverage message table does not match messages.toml"
    );
}

#[test]
fn coverage_028_lists_every_screen_element_source_message_and_special() {
    let data = builtin_for_preset("0.0.28");
    let text = coverage_text();

    let mut listed_screens = BTreeMap::new();
    for row in table_rows(&text, "028-screens", "028-screens") {
        let key = unquote(row[0]).to_owned();
        let elements: usize = row[3].parse().unwrap_or_else(|_| {
            panic!("0.0.28 screen {key} has a non-numeric element count: {row:?}")
        });
        let recordings = row[4];
        check_recordings_cell(recordings, &key, "0.0.28 screen");
        if recordings == "none" {
            assert!(
                text.lines().any(|line| {
                    line.contains(&format!("`{key}`"))
                        && line.contains("0.0.28")
                        && line.contains("checked against the code:")
                }),
                "0.0.28 screen {key} has no recording and needs a `checked against the code:` line"
            );
        }
        assert!(
            listed_screens.insert(key.clone(), elements).is_none(),
            "duplicate 0.0.28 screen row {key}"
        );
    }
    let builtin_screen_keys: Vec<&str> = data.screens.keys().map(String::as_str).collect();
    let mut listed_keys: Vec<&str> = listed_screens.keys().map(String::as_str).collect();
    listed_keys.sort_unstable();
    assert_eq!(
        listed_keys, builtin_screen_keys,
        "0.0.28 coverage screen table does not match the built-in screens"
    );
    for (key, screen) in &data.screens {
        assert_eq!(
            listed_screens[key],
            screen.elements.len(),
            "0.0.28 coverage element count for screen {key} is stale"
        );
    }

    let mut listed_elements: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for line in section(&text, "028-elements").lines() {
        let line = line.trim();
        let Some(rest) = line.strip_prefix("- `") else {
            continue;
        };
        let Some((screen, keys)) = rest.split_once("`: ") else {
            panic!("bad 0.0.28 element list line: {line}");
        };
        let ids: Vec<String> = keys
            .split(',')
            .map(|token| unquote(token).to_owned())
            .filter(|token| !token.is_empty())
            .collect();
        assert!(
            listed_elements.insert(screen.to_owned(), ids).is_none(),
            "duplicate 0.0.28 element list for {screen}"
        );
    }
    assert_eq!(
        listed_elements.len(),
        data.screens.len(),
        "0.0.28 element list must have one line per screen"
    );
    for (key, screen) in &data.screens {
        let listed = listed_elements
            .get(key)
            .unwrap_or_else(|| panic!("0.0.28 screen {key} missing from element list"));
        let actual: Vec<&str> = screen.elements.iter().map(|e| e.id.as_str()).collect();
        let listed_refs: Vec<&str> = listed.iter().map(String::as_str).collect();
        assert_eq!(
            listed_refs, actual,
            "0.0.28 element keys for screen {key} do not match the data"
        );
    }

    let mut listed_sources = BTreeMap::new();
    for row in table_rows(&text, "028-sources", "028-sources") {
        let element = unquote(row[0]).to_owned();
        let source = unquote(row[1]).to_owned();
        assert!(
            listed_sources
                .insert(element.clone(), source.clone())
                .is_none(),
            "duplicate 0.0.28 source row {element}"
        );
    }
    let mut actual_sources = BTreeMap::new();
    for (screen_key, screen) in &data.screens {
        for element in &screen.elements {
            if let Some(source) = &element.source {
                let key = format!("{screen_key}.{}", element.id);
                assert!(
                    data.values.contains_key(source),
                    "0.0.28 element {key} names missing value source {source}"
                );
                actual_sources.insert(key, source.clone());
            }
        }
    }
    assert_eq!(
        listed_sources, actual_sources,
        "0.0.28 coverage source table does not match the element sources"
    );

    let mut listed_specials: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for row in table_rows(&text, "028-specials", "028-specials") {
        let special = unquote(row[0]).to_owned();
        let mut elements = Vec::new();
        for token in row[1].split(',') {
            let token = unquote(token);
            if !token.is_empty() {
                elements.push(token.to_owned());
            }
        }
        assert!(
            listed_specials.insert(special.clone(), elements).is_none(),
            "duplicate 0.0.28 special row {special}"
        );
    }
    let mut actual_specials: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (screen_key, screen) in &data.screens {
        for element in &screen.elements {
            if let Some(special) = &element.special {
                actual_specials
                    .entry(special.clone())
                    .or_default()
                    .push(format!("{screen_key}.{}", element.id));
            }
        }
    }
    for elements in actual_specials.values_mut() {
        elements.sort();
    }
    for elements in listed_specials.values_mut() {
        elements.sort();
    }
    assert_eq!(
        listed_specials, actual_specials,
        "0.0.28 coverage specials table does not match the data"
    );

    let mut listed_messages = BTreeMap::new();
    for row in table_rows(&text, "028-messages", "028-messages") {
        let key = unquote(row[0]).to_owned();
        let category = unquote(row[1]).to_owned();
        let trigger = unquote(row[2]).to_owned();
        assert!(
            listed_messages
                .insert(key.clone(), (category, trigger))
                .is_none(),
            "duplicate 0.0.28 message row {key}"
        );
    }
    let builtin_messages: BTreeMap<String, (String, String)> = data
        .messages
        .messages
        .iter()
        .map(|(key, message)| {
            (
                key.clone(),
                (
                    message.category.clone().unwrap_or_default(),
                    message.trigger.as_str().to_owned(),
                ),
            )
        })
        .collect();
    assert_eq!(
        listed_messages, builtin_messages,
        "0.0.28 coverage message table does not match messages.toml"
    );
}
