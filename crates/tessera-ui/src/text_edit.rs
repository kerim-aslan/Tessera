//! Shared rich text editing state for `TextInput`, `TextArea`, and editable `CodeView`.
//!
//! Provides multi-character selection (anchor + caret, word double-click, drag),
//! bounded per-field undo/redo stacks, word boundary navigation, and IME composition
//! pre-edit preview (supporting Turkish dead keys, accents, and CJK input).

use std::time::Instant;

const MAX_UNDO_ENTRIES: usize = 64;
const DOUBLE_CLICK_MS: u128 = 450;

/// Per-field editing state stored inside `TextInputState`, `TextAreaState`, and `CodeViewState`.
#[derive(Debug, Clone, Default)]
pub struct TextEditState {
    pub cursor: usize,
    pub anchor: Option<usize>,
    pub preedit: String,
    /// Optional byte-offset cursor/selection range inside `preedit` (from winit/OS IME).
    pub preedit_cursor: Option<(usize, usize)>,
    undo_stack: Vec<(String, usize)>,
    redo_stack: Vec<(String, usize)>,
    last_click_time: Option<Instant>,
    last_click_cursor: Option<usize>,
    click_count: u8,
}

impl TextEditState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_cursor(cursor: usize) -> Self {
        Self {
            cursor,
            ..Self::default()
        }
    }

    #[inline]
    pub fn char_len(s: &str) -> usize {
        s.chars().count()
    }

    /// Returns ordered selection `(start, end)` in char indices when non-empty.
    pub fn selection_range(&self, value_len: usize) -> Option<(usize, usize)> {
        let a = self.anchor?.min(value_len);
        let b = self.cursor.min(value_len);
        if a == b {
            None
        } else {
            Some((a.min(b), a.max(b)))
        }
    }

    pub fn has_selection(&self) -> bool {
        self.anchor.is_some_and(|a| a != self.cursor)
    }

    pub fn selected_text(&self, value: &str) -> Option<String> {
        let chars: Vec<char> = value.chars().collect();
        let (start, end) = self.selection_range(chars.len())?;
        Some(chars[start..end].iter().collect())
    }

    pub fn clear_selection(&mut self) {
        self.anchor = None;
    }

    pub fn select_all(&mut self, value: &str) {
        let len = Self::char_len(value);
        self.anchor = Some(0);
        self.cursor = len;
    }

    pub fn select_word_at(&mut self, value: &str, char_idx: usize) {
        let chars: Vec<char> = value.chars().collect();
        if chars.is_empty() {
            self.cursor = 0;
            self.anchor = None;
            return;
        }
        let idx = char_idx.min(chars.len() - 1);
        let is_word = |c: char| c.is_alphanumeric() || c == '_';
        let target_is_word = is_word(chars[idx]);
        let mut start = idx;
        while start > 0 && is_word(chars[start - 1]) == target_is_word {
            start -= 1;
        }
        let mut end = idx + 1;
        while end < chars.len() && is_word(chars[end]) == target_is_word {
            end += 1;
        }
        self.anchor = Some(start);
        self.cursor = end;
    }

    /// Registers a mouse press inside a text field and handles single/double/triple click selection.
    /// Returns the click streak (`1`, `2`, or `3`).
    pub fn register_click(&mut self, value: &str, char_idx: usize) -> u8 {
        let now = Instant::now();
        let within_time = self
            .last_click_time
            .is_some_and(|t| now.duration_since(t).as_millis() <= DOUBLE_CLICK_MS);
        let same_spot = self
            .last_click_cursor
            .is_some_and(|prev| prev.abs_diff(char_idx) <= 1);
        let count = if within_time && same_spot {
            self.click_count.saturating_add(1).min(3)
        } else {
            1
        };
        self.last_click_time = Some(now);
        self.last_click_cursor = Some(char_idx);
        self.click_count = count;

        let len = Self::char_len(value);
        let idx = char_idx.min(len);
        match count {
            2 => self.select_word_at(value, idx),
            3 => self.select_all(value),
            _ => {
                self.cursor = idx;
                self.anchor = None;
            }
        }
        count
    }

    /// Updates cursor during mouse drag selection.
    pub fn drag_to(&mut self, value: &str, char_idx: usize) {
        let len = Self::char_len(value);
        if self.anchor.is_none() {
            self.anchor = Some(self.cursor.min(len));
        }
        self.cursor = char_idx.min(len);
    }

    /// Moves the caret to `target`; if `extend` is true (`Shift` held), preserves/creates anchor.
    pub fn move_cursor(&mut self, value: &str, target: usize, extend: bool) {
        let len = Self::char_len(value);
        let next = target.min(len);
        if extend {
            if self.anchor.is_none() {
                self.anchor = Some(self.cursor.min(len));
            }
        } else {
            self.anchor = None;
        }
        self.cursor = next;
    }

    pub fn word_boundary_left(value: &str, from: usize) -> usize {
        let chars: Vec<char> = value.chars().collect();
        let mut i = from.min(chars.len());
        while i > 0 && chars[i - 1].is_whitespace() {
            i -= 1;
        }
        while i > 0 && !chars[i - 1].is_whitespace() {
            i -= 1;
        }
        i
    }

    pub fn word_boundary_right(value: &str, from: usize) -> usize {
        let chars: Vec<char> = value.chars().collect();
        let mut i = from.min(chars.len());
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        while i < chars.len() && !chars[i].is_whitespace() {
            i += 1;
        }
        i
    }

    /// Snapshots the current `(value, cursor)` onto the undo stack and clears redo.
    pub fn push_undo(&mut self, value: &str) {
        if let Some((last_val, _)) = self.undo_stack.last() {
            if last_val == value {
                return;
            }
        }
        self.undo_stack.push((value.to_string(), self.cursor));
        if self.undo_stack.len() > MAX_UNDO_ENTRIES {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    pub fn undo(&mut self, value: &mut String) -> bool {
        let Some((prev_val, prev_cur)) = self.undo_stack.pop() else {
            return false;
        };
        self.redo_stack.push((value.clone(), self.cursor));
        if self.redo_stack.len() > MAX_UNDO_ENTRIES {
            self.redo_stack.remove(0);
        }
        *value = prev_val;
        self.cursor = prev_cur.min(Self::char_len(value));
        self.anchor = None;
        true
    }

    pub fn redo(&mut self, value: &mut String) -> bool {
        let Some((next_val, next_cur)) = self.redo_stack.pop() else {
            return false;
        };
        self.undo_stack.push((value.clone(), self.cursor));
        if self.undo_stack.len() > MAX_UNDO_ENTRIES {
            self.undo_stack.remove(0);
        }
        *value = next_val;
        self.cursor = next_cur.min(Self::char_len(value));
        self.anchor = None;
        true
    }

    pub fn delete_selection(&mut self, value: &mut String) -> bool {
        let mut chars: Vec<char> = value.chars().collect();
        let Some((start, end)) = self.selection_range(chars.len()) else {
            return false;
        };
        self.push_undo(value);
        chars.drain(start..end);
        self.cursor = start;
        self.anchor = None;
        *value = chars.into_iter().collect();
        true
    }

    pub fn insert_text(&mut self, value: &mut String, text: &str) -> bool {
        if text.is_empty() {
            return false;
        }
        self.push_undo(value);
        let mut chars: Vec<char> = value.chars().collect();
        self.cursor = self.cursor.min(chars.len());
        if let Some((start, end)) = self.selection_range(chars.len()) {
            chars.drain(start..end);
            self.cursor = start;
        }
        self.anchor = None;
        for ch in text.chars() {
            chars.insert(self.cursor, ch);
            self.cursor += 1;
        }
        *value = chars.into_iter().collect();
        true
    }

    pub fn backspace(&mut self, value: &mut String, word: bool) -> bool {
        if self.has_selection() {
            return self.delete_selection(value);
        }
        let mut chars: Vec<char> = value.chars().collect();
        self.cursor = self.cursor.min(chars.len());
        if self.cursor == 0 {
            return false;
        }
        self.push_undo(value);
        if word {
            let start = Self::word_boundary_left(value, self.cursor);
            chars.drain(start..self.cursor);
            self.cursor = start;
        } else {
            chars.remove(self.cursor - 1);
            self.cursor -= 1;
        }
        self.anchor = None;
        *value = chars.into_iter().collect();
        true
    }

    pub fn delete(&mut self, value: &mut String, word: bool) -> bool {
        if self.has_selection() {
            return self.delete_selection(value);
        }
        let mut chars: Vec<char> = value.chars().collect();
        self.cursor = self.cursor.min(chars.len());
        if self.cursor >= chars.len() {
            return false;
        }
        self.push_undo(value);
        if word {
            let end = Self::word_boundary_right(value, self.cursor);
            chars.drain(self.cursor..end);
        } else {
            chars.remove(self.cursor);
        }
        self.anchor = None;
        *value = chars.into_iter().collect();
        true
    }

    pub fn set_preedit(&mut self, text: String, cursor: Option<(usize, usize)>) {
        self.preedit = text;
        self.preedit_cursor = cursor;
    }

    pub fn clear_preedit(&mut self) {
        self.preedit.clear();
        self.preedit_cursor = None;
    }

    pub fn commit_ime(&mut self, value: &mut String, text: &str) -> bool {
        self.clear_preedit();
        let filtered: String = text.chars().filter(|c| !c.is_control() || *c == '\n').collect();
        if filtered.is_empty() {
            return false;
        }
        self.insert_text(value, &filtered)
    }

    /// Returns `(display_text, preedit_char_range, preedit_caret_char_range)` for rendering
    /// inline IME composition with underline and caret inside `TextInput` / `TextArea` / `CodeView`.
    pub fn display_with_preedit(
        &self,
        value: &str,
    ) -> (String, Option<(usize, usize)>, Option<(usize, usize)>) {
        if self.preedit.is_empty() {
            return (value.to_string(), None, None);
        }
        let chars: Vec<char> = value.chars().collect();
        let insert_at = self.cursor.min(chars.len());
        let pre_chars: Vec<char> = self.preedit.chars().collect();
        let pre_len = pre_chars.len();

        let mut out = String::with_capacity(value.len() + self.preedit.len());
        for &c in &chars[..insert_at] {
            out.push(c);
        }
        out.push_str(&self.preedit);
        for &c in &chars[insert_at..] {
            out.push(c);
        }

        let caret_span = self.preedit_cursor.map(|(b0, b1)| {
            let c0 = self.preedit[..b0.min(self.preedit.len())].chars().count();
            let c1 = self.preedit[..b1.min(self.preedit.len())].chars().count();
            (insert_at + c0, insert_at + c1)
        });

        (out, Some((insert_at, insert_at + pre_len)), caret_span)
    }

    pub fn sync_external_value(&mut self, value: &str) {
        let len = Self::char_len(value);
        self.cursor = self.cursor.min(len);
        if let Some(a) = self.anchor {
            if a > len {
                self.anchor = Some(len);
            }
        }
    }
}
