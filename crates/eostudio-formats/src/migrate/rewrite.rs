//! Pure Rust rewriters for packed player-data strings, used by the
//! `migrate-db` SQLite fallback and by tests of the SQL transformations.

use std::collections::BTreeMap;

use super::Transform;

/// Map an existing integer id, leaving unknown ids and sentinels alone.
pub fn apply_int_mapping(value: i64, map: &BTreeMap<u32, u32>) -> i64 {
    u32::try_from(value)
        .ok()
        .and_then(|id| map.get(&id).copied())
        .map(i64::from)
        .unwrap_or(value)
}

fn rewrite_id_token(token: &str, map: &BTreeMap<u32, u32>) -> String {
    token
        .parse::<u32>()
        .ok()
        .and_then(|id| map.get(&id).copied())
        .map(|id| id.to_string())
        .unwrap_or_else(|| token.to_owned())
}

/// Rewrite a packed string using the same token rules as the generated SQL.
pub fn rewrite_packed(
    text: &str,
    delimiter: char,
    transform: Transform,
    map: &BTreeMap<u32, u32>,
) -> String {
    if map.is_empty() || text.is_empty() {
        return text.to_owned();
    }
    let parts: Vec<&str> = text.split(delimiter).collect();
    let mut out = Vec::with_capacity(parts.len());
    for (index, part) in parts.into_iter().enumerate() {
        let n = (index + 1) as i64;
        let rewritten = match transform {
            Transform::FirstComma => match part.split_once(',') {
                Some((id, rest)) => {
                    let mapped = rewrite_id_token(id, map);
                    if mapped == id {
                        part.to_owned()
                    } else {
                        format!("{mapped},{rest}")
                    }
                }
                None => part.to_owned(),
            },
            Transform::Whole | Transform::ColonPairs | Transform::QuestCache => {
                if transform.position_matches(n) {
                    rewrite_id_token(part, map)
                } else {
                    part.to_owned()
                }
            }
        };
        out.push(rewritten);
    }
    out.join(&delimiter.to_string())
}

/// Split at 255 characters, matching eo-verity's two 255-byte blob columns.
pub fn split_255(text: &str) -> (String, String) {
    match text.char_indices().nth(255) {
        Some((index, _)) => (text[..index].to_owned(), text[index..].to_owned()),
        None => (text.to_owned(), String::new()),
    }
}

/// Rewrite an eo-verity two-column blob pair (`invblob`+`invblob2`, ...).
pub fn rewrite_blob_pair(
    first: &str,
    second: &str,
    delimiter: char,
    transform: Transform,
    map: &BTreeMap<u32, u32>,
) -> (String, String) {
    let mut joined = String::with_capacity(first.len() + second.len());
    joined.push_str(first);
    joined.push_str(second);
    let rewritten = rewrite_packed(&joined, delimiter, transform, map);
    split_255(&rewritten)
}

/// Rewrite the numeric keys of a REOSERV `npc_kills` JSON object, leaving the
/// order and formatting of untouched values intact.
pub fn rewrite_npc_kills(text: &str, map: &BTreeMap<u32, u32>) -> String {
    if map.is_empty() || text.is_empty() {
        return text.to_owned();
    }
    let bytes = text.as_bytes();
    let mut replacements: Vec<(usize, usize, String)> = Vec::new();
    let mut pos = 0usize;
    let skip_ws = |mut at: usize| -> usize {
        while at < bytes.len() && bytes[at].is_ascii_whitespace() {
            at += 1;
        }
        at
    };
    pos = skip_ws(pos);
    if bytes.get(pos) != Some(&b'{') {
        return text.to_owned();
    }
    pos += 1;
    loop {
        pos = skip_ws(pos);
        match bytes.get(pos) {
            Some(b'}') => break,
            Some(b',') => {
                pos += 1;
                continue;
            }
            Some(b'"') => {}
            _ => return text.to_owned(),
        }
        let key_start = pos;
        pos += 1;
        let key_inner_start = pos;
        while pos < bytes.len() && bytes[pos] != b'"' {
            if bytes[pos] == b'\\' {
                return text.to_owned();
            }
            pos += 1;
        }
        if pos >= bytes.len() {
            return text.to_owned();
        }
        let key_inner_end = pos;
        pos += 1;
        let key_end = pos;
        let key = &text[key_inner_start..key_inner_end];
        if let Ok(old_id) = key.parse::<u32>()
            && let Some(&new_id) = map.get(&old_id)
        {
            replacements.push((key_start, key_end, format!("\"{new_id}\"")));
        }
        pos = skip_ws(pos);
        if bytes.get(pos) != Some(&b':') {
            return text.to_owned();
        }
        pos += 1;
        pos = skip_ws(pos);
        // Value: number, string, object or array; scan until the next comma
        // or the closing brace at this nesting level.
        let mut depth = 0usize;
        let mut in_string = false;
        let mut escaped = false;
        while pos < bytes.len() {
            let byte = bytes[pos];
            if in_string {
                if escaped {
                    escaped = false;
                } else if byte == b'\\' {
                    escaped = true;
                } else if byte == b'"' {
                    in_string = false;
                }
            } else {
                match byte {
                    b'"' => in_string = true,
                    b'{' | b'[' => depth += 1,
                    b'}' if depth == 0 => break,
                    b']' => {
                        if depth == 0 {
                            return text.to_owned();
                        }
                        depth -= 1;
                    }
                    b'}' => depth -= 1,
                    b',' if depth == 0 => break,
                    _ => {}
                }
            }
            pos += 1;
        }
    }
    if replacements.is_empty() {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut last = 0usize;
    for (start, end, replacement) in replacements {
        out.push_str(&text[last..start]);
        out.push_str(&replacement);
        last = end;
    }
    out.push_str(&text[last..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(pairs: &[(u32, u32)]) -> BTreeMap<u32, u32> {
        pairs.iter().copied().collect()
    }

    #[test]
    fn first_comma_lists_preserve_delimiters() {
        let changes = map(&[(3, 1), (4, 2)]);
        assert_eq!(
            rewrite_packed("3,5;4,1;", ';', Transform::FirstComma, &changes),
            "1,5;2,1;"
        );
        assert_eq!(
            rewrite_packed("3,1,{x=5};99,2;", ';', Transform::FirstComma, &changes),
            "1,1,{x=5};99,2;"
        );
    }

    #[test]
    fn paperdoll_and_colon_blobs_rewrite_only_id_positions() {
        let changes = map(&[(3, 1), (1, 2)]);
        assert_eq!(
            rewrite_packed("3,1,4,", ',', Transform::Whole, &changes),
            "1,2,4,"
        );
        assert_eq!(
            rewrite_packed("3:5:1:9:EOF", ':', Transform::ColonPairs, &changes),
            "1:5:2:9:EOF"
        );
        assert_eq!(
            rewrite_packed(
                "3:1:2:0:0:0:0:0:1:1:2:0:0:0:0:0:EOF",
                ':',
                Transform::QuestCache,
                &changes
            ),
            "1:1:2:0:0:0:0:0:2:1:2:0:0:0:0:0:EOF"
        );
        assert_eq!(
            rewrite_packed("3:1:EOF", ':', Transform::Whole, &changes),
            "1:2:EOF"
        );
    }

    #[test]
    fn blob_pair_splits_at_255() {
        let repeated = format!("3:1:{}", "9:1:".repeat(70));
        let changes = map(&[(3, 1)]);
        let (first, second) = rewrite_blob_pair(
            &repeated[..255],
            &repeated[255..],
            ':',
            Transform::ColonPairs,
            &changes,
        );
        assert_eq!(first.chars().count(), 255);
        assert!(!second.is_empty());
        assert_eq!(format!("{first}{second}").len(), repeated.len());
    }

    #[test]
    fn npc_kills_json_rewrites_keys_and_keeps_order() {
        let changes = map(&[(5, 2), (6, 3)]);
        assert_eq!(
            rewrite_npc_kills("{\"5\":3,\"6\":1,\"9\":4}", &changes),
            "{\"2\":3,\"3\":1,\"9\":4}"
        );
        assert_eq!(rewrite_npc_kills("{}", &changes), "{}");
    }
}
