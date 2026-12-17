//! Record keys (slugs) and key allocation.
//!
//! A key is a lowercase slug matching `[a-z0-9][a-z0-9_-]*`, at most 64 characters. It is the
//! file stem of a record and is unique within its table (DESIGN.md §4.2).

use std::borrow::Borrow;
use std::collections::BTreeSet;
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use thiserror::Error;

/// Maximum length of a key in characters.
pub const MAX_KEY_LEN: usize = 64;

/// An error returned when a string is not a valid record key.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum KeyError {
    #[error("key must not be empty")]
    Empty,
    #[error("key is {len} characters long; the maximum is {max}")]
    TooLong { len: usize, max: usize },
    #[error("key `{key}` must start with a lowercase letter or digit")]
    InvalidStart { key: String },
    #[error("key `{key}` contains invalid character `{ch}`")]
    InvalidChar { key: String, ch: char },
}

/// A validated record key: a lowercase slug of at most 64 characters.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Key(String);

impl Key {
    /// Validate `value` as a key.
    pub fn new(value: impl Into<String>) -> Result<Self, KeyError> {
        let value = value.into();
        validate_key(&value)?;
        Ok(Self(value))
    }

    /// The key as a string slice.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Consume the key and return the underlying string.
    pub fn into_string(self) -> String {
        self.0
    }
}

fn validate_key(value: &str) -> Result<(), KeyError> {
    if value.is_empty() {
        return Err(KeyError::Empty);
    }
    let len = value.chars().count();
    if len > MAX_KEY_LEN {
        return Err(KeyError::TooLong {
            len,
            max: MAX_KEY_LEN,
        });
    }
    for (index, ch) in value.chars().enumerate() {
        let valid = if index == 0 {
            ch.is_ascii_lowercase() || ch.is_ascii_digit()
        } else {
            ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_' || ch == '-'
        };
        if !valid {
            return if index == 0 {
                Err(KeyError::InvalidStart {
                    key: value.to_owned(),
                })
            } else {
                Err(KeyError::InvalidChar {
                    key: value.to_owned(),
                    ch,
                })
            };
        }
    }
    Ok(())
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl AsRef<str> for Key {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl Borrow<str> for Key {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl FromStr for Key {
    type Err = KeyError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::new(s)
    }
}

impl TryFrom<String> for Key {
    type Error = KeyError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        validate_key(&value)?;
        Ok(Self(value))
    }
}

impl Serialize for Key {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for Key {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        Key::new(value).map_err(serde::de::Error::custom)
    }
}

/// The singular fallback prefix for a table name (`items` -> `item`, `npcs`
/// -> `npc`, `classes` -> `class`). Used only when a record name has no slug.
pub fn table_singular(table: &str) -> &str {
    if let Some(stem) = table.strip_suffix("es")
        && stem.ends_with("ss")
    {
        return stem;
    }
    table
        .strip_suffix('s')
        .filter(|stem| !stem.is_empty())
        .unwrap_or(table)
}

/// Plain-language label for one record in a table, used when a record has no
/// display name. Auto keys such as `item_0491` or `quest_0001` become
/// `Unnamed item 491` / `Unnamed quest 1`; readable slug keys such as
/// `wooden_sword` become `Wooden sword` instead of exposing the raw key.
pub fn plain_record_name(table: &str, key: &Key) -> String {
    let singular = match table {
        "npcs" => "NPC",
        "skill_masters" => "skill master",
        other => table_singular(other),
    };
    let raw = key.as_str();
    if let Some((prefix, digits)) = raw.rsplit_once('_')
        && !digits.is_empty()
        && digits.bytes().all(|byte| byte.is_ascii_digit())
        && (prefix == table_singular(table) || prefix == "record")
    {
        let number = digits.trim_start_matches('0');
        let number = if number.is_empty() { "0" } else { number };
        return format!("Unnamed {singular} {number}");
    }
    let words = raw.replace(['_', '-'], " ");
    let trimmed = words.trim();
    if trimmed.is_empty() {
        return format!("Unnamed {singular}");
    }
    let mut chars = trimmed.chars();
    match chars.next() {
        Some(first) => {
            let mut out = first.to_uppercase().collect::<String>();
            out.push_str(chars.as_str());
            out
        }
        None => format!("Unnamed {singular}"),
    }
}

/// Plain-language fallback for a map key with an empty header name:
/// `map_0002` becomes `Unnamed map 2`; other keys become `Unnamed map`.
pub fn plain_map_name(key: &Key) -> String {
    let raw = key.as_str();
    let number = raw
        .rsplit_once('_')
        .map(|(_, digits)| digits)
        .filter(|digits| !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()))
        .map(|digits| {
            let trimmed = digits.trim_start_matches('0');
            if trimmed.is_empty() { "0" } else { trimmed }
        });
    match number {
        Some(number) => format!("Unnamed map {number}"),
        None => "Unnamed map".to_owned(),
    }
}

/// Fold a lowercase Latin-1 / Windows-1252 letter to its ASCII spelling.
///
/// The game text is Windows-1252 (é, ü, ß, æ, ø, ...). Characters not listed here are treated
/// as separators by [`slugify`]. Uppercase forms are lowercased before this function is called.
fn fold_latin(c: char) -> Option<&'static str> {
    Some(match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => "a",
        'æ' => "ae",
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => "c",
        'ď' | 'đ' | 'ð' => "d",
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => "e",
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => "g",
        'ĥ' | 'ħ' => "h",
        'ì' | 'í' | 'î' | 'ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => "i",
        'ĵ' => "j",
        'ķ' => "k",
        'ĺ' | 'ļ' | 'ľ' | 'ŀ' | 'ł' => "l",
        'ñ' | 'ń' | 'ņ' | 'ň' => "n",
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => "o",
        'œ' => "oe",
        'ŕ' | 'ŗ' | 'ř' => "r",
        'ś' | 'ŝ' | 'ş' | 'š' => "s",
        'ß' => "ss",
        'ţ' | 'ť' | 'ŧ' | 'þ' => "t",
        'ù' | 'ú' | 'û' | 'ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => "u",
        'ŵ' => "w",
        'ý' | 'ÿ' | 'ŷ' => "y",
        'ź' | 'ż' | 'ž' => "z",
        _ => return None,
    })
}

/// Turn a record name into a key slug.
///
/// The name is lowercased, common Latin-1 / Windows-1252 letters are ASCII-folded (`é` → `e`,
/// `ß` → `ss`, ...), runs of non-alphanumeric characters become a single `_`, leading and
/// trailing `_` are removed, and the result is truncated to 64 characters. An empty name (or a
/// name with no alphanumeric characters) produces an empty string; the caller supplies a
/// fallback key then.
pub fn slugify(name: &str) -> String {
    let mut folded = String::with_capacity(name.len());
    for ch in name.chars().flat_map(char::to_lowercase) {
        if ch.is_ascii_alphanumeric() {
            folded.push(ch);
        } else if let Some(replacement) = fold_latin(ch) {
            folded.push_str(replacement);
        } else {
            folded.push(' ');
        }
    }

    let mut slug = String::with_capacity(folded.len());
    let mut pending_separator = false;
    for ch in folded.chars() {
        if ch.is_ascii_alphanumeric() {
            if pending_separator && !slug.is_empty() {
                slug.push('_');
            }
            pending_separator = false;
            slug.push(ch);
        } else {
            pending_separator = true;
        }
    }

    truncate_chars(&slug, MAX_KEY_LEN)
}

/// Keep at most `max` characters, at a character boundary, and drop a trailing separator left
/// by the cut.
fn truncate_chars(value: &str, max: usize) -> String {
    let truncated: String = value.chars().take(max).collect();
    truncated.trim_end_matches(['_', '-']).to_owned()
}

/// Allocates unique keys for a table while importing or creating records.
///
/// Existing keys are reserved up front. Each [`allocate`](Self::allocate) call produces the
/// name's slug, or `<prefix>_<id:04>` when the slug is empty, appending `_2`, `_3`, ... on a
/// collision while keeping the result within 64 characters.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KeyAllocator {
    taken: BTreeSet<Key>,
}

impl KeyAllocator {
    /// Create an allocator seeded with the keys already present in a table.
    pub fn new<I, K>(keys: I) -> Self
    where
        I: IntoIterator<Item = K>,
        K: Borrow<Key>,
    {
        let taken = keys
            .into_iter()
            .map(|key| key.borrow().clone())
            .collect::<BTreeSet<_>>();
        Self { taken }
    }

    /// Create an empty allocator.
    pub fn empty() -> Self {
        Self::default()
    }

    /// The keys allocated or already reserved so far.
    pub fn keys(&self) -> impl Iterator<Item = &Key> {
        self.taken.iter()
    }

    /// Whether `key` is already taken.
    pub fn contains(&self, key: &Key) -> bool {
        self.taken.contains(key)
    }

    /// Reserve an existing key without allocating it.
    pub fn reserve(&mut self, key: Key) -> bool {
        self.taken.insert(key)
    }

    /// The preferred key for `name` before collision suffixes are added.
    ///
    /// `fallback_prefix` is the table's singular name (for example `item`) and `id` the
    /// record's numeric id, used only when the slug is empty: `item_0123`.
    pub fn base_key(name: &str, fallback_prefix: &str, id: u32) -> Key {
        let slug = slugify(name);
        let base = if slug.is_empty() {
            let prefix = slugify(fallback_prefix);
            let prefix = if prefix.is_empty() { "record" } else { &prefix };
            let suffix = format!("_{id:04}");
            let keep = MAX_KEY_LEN.saturating_sub(suffix.len());
            format!("{}{}", truncate_base(prefix, keep), suffix)
        } else {
            truncate_base(&slug, MAX_KEY_LEN)
        };
        Key::new(&base).unwrap_or_else(|_| Key::new("record").expect("static key"))
    }

    /// Allocate a key for `name`.
    ///
    /// `fallback_prefix` is the table's singular name (for example `item`) and `id` the
    /// record's numeric id, used only when the slug is empty: `item_0123`.
    pub fn allocate(&mut self, name: &str, fallback_prefix: &str, id: u32) -> Key {
        let base = Self::base_key(name, fallback_prefix, id)
            .as_str()
            .to_owned();

        if let Ok(key) = Key::new(&base)
            && self.taken.insert(key.clone())
        {
            return key;
        }

        let mut suffix_number: u64 = 2;
        loop {
            let suffix = format!("_{suffix_number}");
            let keep = MAX_KEY_LEN.saturating_sub(suffix.len());
            let candidate = format!("{}{}", truncate_base(&base, keep), suffix);
            if let Ok(key) = Key::new(&candidate)
                && self.taken.insert(key.clone())
            {
                return key;
            }
            suffix_number += 1;
        }
    }
}

/// Truncate an ASCII slug for use as a base, dropping separators left dangling by the cut.
fn truncate_base(base: &str, max: usize) -> String {
    truncate_chars(base, max)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_singular_strips_plural_endings() {
        assert_eq!(table_singular("items"), "item");
        assert_eq!(table_singular("npcs"), "npc");
        assert_eq!(table_singular("spells"), "spell");
        assert_eq!(table_singular("classes"), "class");
        assert_eq!(table_singular("shops"), "shop");
        assert_eq!(table_singular("skill_masters"), "skill_master");
        assert_eq!(table_singular("maps"), "map");
        assert_eq!(table_singular("talk"), "talk");
    }

    #[test]
    fn key_accepts_valid_slugs() {
        for valid in [
            "a",
            "0",
            "wooden_sword",
            "item-0123",
            "a_b-c9",
            &"a".repeat(MAX_KEY_LEN),
        ] {
            let key: Key = valid.parse().unwrap();
            assert_eq!(key.as_str(), valid);
            assert_eq!(key.to_string(), valid);
        }
    }

    #[test]
    fn key_rejects_invalid_slugs() {
        assert!(matches!("".parse::<Key>(), Err(KeyError::Empty)));
        assert!(matches!(
            "Wooden".parse::<Key>(),
            Err(KeyError::InvalidStart { .. })
        ));
        assert!(matches!(
            "_item".parse::<Key>(),
            Err(KeyError::InvalidStart { .. })
        ));
        assert!(matches!(
            "-item".parse::<Key>(),
            Err(KeyError::InvalidStart { .. })
        ));
        assert!(matches!(
            "item name".parse::<Key>(),
            Err(KeyError::InvalidChar { ch: ' ', .. })
        ));
        assert!(matches!(
            "item.name".parse::<Key>(),
            Err(KeyError::InvalidChar { ch: '.', .. })
        ));
        let too_long = "a".repeat(MAX_KEY_LEN + 1);
        assert!(matches!(
            too_long.parse::<Key>(),
            Err(KeyError::TooLong {
                max: MAX_KEY_LEN,
                ..
            })
        ));
    }

    #[test]
    fn key_ordering_and_display() {
        let mut keys = [
            "b".parse::<Key>().unwrap(),
            "a".parse::<Key>().unwrap(),
            "a_2".parse::<Key>().unwrap(),
        ];
        keys.sort();
        assert_eq!(
            keys.iter().map(Key::as_str).collect::<Vec<_>>(),
            vec!["a", "a_2", "b"]
        );
        assert_eq!(keys[0].to_string(), "a");
    }

    #[test]
    fn key_serde_is_a_string() {
        #[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
        struct Wrapper {
            key: Key,
        }

        let value = Wrapper {
            key: "wooden_sword".parse().unwrap(),
        };
        let encoded = toml::to_string(&value).unwrap();
        assert_eq!(encoded, "key = \"wooden_sword\"\n");
        let decoded: Wrapper = toml::from_str(&encoded).unwrap();
        assert_eq!(decoded, value);

        let bad: Result<Wrapper, _> = toml::from_str("key = \"Not A Key\"\n");
        assert!(bad.is_err());
    }

    #[test]
    fn slugify_basic_and_punctuation() {
        assert_eq!(slugify("Wooden Sword"), "wooden_sword");
        assert_eq!(slugify("  Hello, world!! -- again  "), "hello_world_again");
        assert_eq!(slugify("dr-rot;x"), "dr_rot_x");
        assert_eq!(slugify("a__b"), "a_b");
        assert_eq!(slugify("item_0123"), "item_0123");
    }

    #[test]
    fn slugify_latin1_and_windows1252() {
        assert_eq!(slugify("Café"), "cafe");
        assert_eq!(slugify("Straße"), "strasse");
        assert_eq!(slugify("ÀÉÎÕÜ"), "aeiou");
        assert_eq!(slugify("ç ñ æ œ ß"), "c_n_ae_oe_ss");
        assert_eq!(slugify("Crème Brûlée"), "creme_brulee");
        // Curly quotes and dashes from Windows-1252 are separators.
        assert_eq!(slugify("“Wise” — guy"), "wise_guy");
    }

    #[test]
    fn slugify_empty_and_punctuation_only() {
        assert_eq!(slugify(""), "");
        assert_eq!(slugify("   "), "");
        assert_eq!(slugify("!!! --- ..."), "");
    }

    #[test]
    fn slugify_truncates_to_64_chars() {
        let long = "a".repeat(100);
        let slug = slugify(&long);
        assert_eq!(slug.len(), MAX_KEY_LEN);
        assert_eq!(slug, "a".repeat(MAX_KEY_LEN));
        assert!(slug.parse::<Key>().is_ok());

        let accented = "é".repeat(40);
        assert_eq!(slugify(&accented), "e".repeat(40));

        // Truncation at a separator drops the dangling separator.
        let mut with_separator = "a".repeat(MAX_KEY_LEN - 1);
        with_separator.push_str(" bbb");
        assert_eq!(slugify(&with_separator), "a".repeat(MAX_KEY_LEN - 1));
    }

    #[test]
    fn allocator_uses_slug_and_collision_suffixes() {
        let existing: Key = "wooden_sword".parse().unwrap();
        let mut allocator = KeyAllocator::new([&existing]);
        let second = allocator.allocate("Wooden Sword", "item", 1);
        let third = allocator.allocate("wooden sword!", "item", 2);
        assert_eq!(second.as_str(), "wooden_sword_2");
        assert_eq!(third.as_str(), "wooden_sword_3");
        assert!(allocator.contains(&second));
    }

    #[test]
    fn allocator_uses_fallback_for_empty_names() {
        let mut allocator = KeyAllocator::empty();
        assert_eq!(allocator.allocate("", "item", 123).as_str(), "item_0123");
        assert_eq!(
            allocator.allocate("!!!", "item", 123).as_str(),
            "item_0123_2"
        );
        assert_eq!(allocator.allocate("", "item", 12345).as_str(), "item_12345");
        assert_eq!(allocator.allocate("", "npc", 7).as_str(), "npc_0007");
    }

    #[test]
    fn allocator_respects_64_chars_on_collision() {
        let long = "a".repeat(MAX_KEY_LEN);
        let mut allocator = KeyAllocator::empty();
        let first = allocator.allocate(&long, "item", 1);
        let second = allocator.allocate(&long, "item", 2);
        assert_eq!(first.as_str(), long);
        assert_eq!(first.as_str().len(), MAX_KEY_LEN);
        assert_eq!(second.as_str().len(), MAX_KEY_LEN);
        assert_eq!(second.as_str().chars().filter(|&c| c == 'a').count(), 62);
        assert!(second.as_str().ends_with("_2"));
        assert!(second.as_str().parse::<Key>().is_ok());
    }

    #[test]
    fn allocator_handles_long_fallback_prefixes() {
        let long_prefix = "p".repeat(100);
        let mut allocator = KeyAllocator::empty();
        let key = allocator.allocate("", &long_prefix, 42);
        assert_eq!(key.as_str().len(), MAX_KEY_LEN);
        assert!(key.as_str().ends_with("_0042"));
        assert!(key.as_str().parse::<Key>().is_ok());
    }
}
