//! Shared grouping for text-box undo steps: one step per word or typing pause,
//! never one character and never a whole session.
//!
//! The same rule the quest editor uses for `Memo` typing is applied to the
//! text editors whose edits go through a document or project undo stack.

use std::time::{Duration, Instant};

/// A pause longer than this starts a new undo step.
pub const TEXT_UNDO_PAUSE: Duration = Duration::from_millis(600);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EditKind {
    Insert,
    Delete,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LastEdit {
    kind: EditKind,
    end: usize,
    ch: char,
}

/// Remembers the previous text edit of one text box so consecutive characters
/// of a word within a short pause share an undo step.
#[derive(Debug, Clone, Default)]
pub struct TextEditState {
    last: Option<LastEdit>,
    at: Option<Instant>,
    /// The text after the previous edit, for callers whose widget already
    /// shows the new text when the change message arrives.
    last_text: String,
}

impl TextEditState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Records `old -> new` and returns whether it continues the current undo
    /// step (same word, within the pause). A paste, replacement, newline or
    /// jump starts a new step.
    pub fn observe(&mut self, old: &str, new: &str) -> bool {
        self.observe_at(old, new, Instant::now())
    }

    pub fn observe_at(&mut self, old: &str, new: &str, now: Instant) -> bool {
        let elapsed = self.at.map(|at| now.saturating_duration_since(at));
        let continues = self.last.zip(elapsed).is_some_and(|(last, elapsed)| {
            elapsed <= TEXT_UNDO_PAUSE && continues_edit(last, old, new)
        });
        self.last = single_edit_kind(old, new);
        self.at = Some(now);
        self.last_text = new.to_owned();
        continues
    }

    /// Observes `new` against the text remembered from the previous edit. This
    /// is for widgets whose change callback fires after the widget already
    /// shows the new text.
    pub fn observe_next(&mut self, new: &str) -> bool {
        let old = self.last_text.clone();
        self.observe_at(&old, new, Instant::now())
    }

    /// Ends the current run, for example after moving to another cell or field.
    pub fn reset(&mut self) {
        self.last = None;
        self.at = None;
        self.last_text.clear();
    }
}

fn word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

fn diff_counts(old_chars: &[char], new_chars: &[char]) -> (usize, usize, usize) {
    let mut prefix = 0;
    while prefix < old_chars.len()
        && prefix < new_chars.len()
        && old_chars[prefix] == new_chars[prefix]
    {
        prefix += 1;
    }
    let mut suffix = 0;
    while suffix < old_chars.len().saturating_sub(prefix)
        && suffix < new_chars.len().saturating_sub(prefix)
        && old_chars[old_chars.len() - 1 - suffix] == new_chars[new_chars.len() - 1 - suffix]
    {
        suffix += 1;
    }
    let removed = old_chars
        .len()
        .saturating_sub(prefix)
        .saturating_sub(suffix);
    let inserted = new_chars
        .len()
        .saturating_sub(prefix)
        .saturating_sub(suffix);
    (prefix, removed, inserted)
}

fn single_edit_kind(old: &str, new: &str) -> Option<LastEdit> {
    let old_chars: Vec<char> = old.chars().collect();
    let new_chars: Vec<char> = new.chars().collect();
    let (prefix, removed, inserted) = diff_counts(&old_chars, &new_chars);
    if inserted == 1 {
        let ch = *new_chars.get(prefix)?;
        Some(LastEdit {
            kind: EditKind::Insert,
            end: prefix + 1,
            ch,
        })
    } else if inserted == 0 && removed == 1 {
        let ch = *old_chars.get(prefix)?;
        Some(LastEdit {
            kind: EditKind::Delete,
            end: prefix,
            ch,
        })
    } else {
        None
    }
}

fn continues_edit(last: LastEdit, old: &str, new: &str) -> bool {
    let old_chars: Vec<char> = old.chars().collect();
    let new_chars: Vec<char> = new.chars().collect();
    let (prefix, removed, inserted) = diff_counts(&old_chars, &new_chars);
    if inserted == 1 && removed == 0 {
        let Some(ch) = new_chars.get(prefix).copied() else {
            return false;
        };
        return last.kind == EditKind::Insert
            && last.end == prefix
            && word_char(last.ch)
            && (word_char(ch) || ch == ' ' || ch == '\t');
    }
    if inserted == 0 && removed == 1 {
        let Some(ch) = old_chars.get(prefix).copied() else {
            return false;
        };
        return last.kind == EditKind::Delete
            && (last.end == prefix || last.end == prefix + 1)
            && word_char(last.ch)
            && word_char(ch);
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_a_word_is_one_step_and_a_space_attaches_to_it() {
        let mut state = TextEditState::new();
        let mut text = String::new();
        let base = Instant::now();
        let mut now = base;
        for ch in "hello".chars() {
            let old = text.clone();
            text.push(ch);
            let continued = state.observe_at(&old, &text, now);
            assert_eq!(continued, !old.is_empty(), "typing {ch:?} continues a word");
            now += Duration::from_millis(30);
        }
        let old = text.clone();
        text.push(' ');
        assert!(state.observe_at(&old, &text, now), "space attaches to word");
        now += Duration::from_millis(30);
        let old = text.clone();
        text.push('w');
        assert!(
            !state.observe_at(&old, &text, now),
            "the next word starts a new step"
        );
    }

    #[test]
    fn a_pause_replacement_or_newline_starts_a_new_step() {
        let mut state = TextEditState::new();
        let base = Instant::now();
        assert!(!state.observe_at("", "a", base));
        let after_pause = base + TEXT_UNDO_PAUSE + Duration::from_millis(10);
        assert!(
            !state.observe_at("a", "ab", after_pause),
            "a pause starts a new step"
        );
        let after_pause2 = after_pause + TEXT_UNDO_PAUSE + Duration::from_millis(10);
        assert!(!state.observe_at("ab", "abc", after_pause2));
        let after_pause3 = after_pause2 + TEXT_UNDO_PAUSE + Duration::from_millis(10);
        assert!(
            !state.observe_at("abc", "abc\n", after_pause3),
            "a newline starts a new step"
        );
        let after_pause4 = after_pause3 + Duration::from_millis(20);
        assert!(
            !state.observe_at("abc\n", "whole replacement", after_pause4),
            "a replacement starts a new step"
        );
    }
}
