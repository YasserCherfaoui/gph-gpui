/// Cursor coordinate in `(line_index, char_index_in_line)`.
/// Using char indices (never raw byte indices) keeps Arabic/RTL and emoji
/// editing completely safe from mid-codepoint panics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Cursor {
    pub row: usize,
    pub col: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Snapshot {
    lines: Vec<String>,
    cursor: Cursor,
    anchor: Option<Cursor>,
}

const MAX_UNDO_DEPTH: usize = 200;

/// Decoupled, Unicode-safe Markdown editor buffer with undo/redo,
/// selection ranges, word-wise navigation, and clipboard helpers.
#[derive(Debug, Clone)]
pub struct EditorBuffer {
    pub lines: Vec<String>,
    pub cursor: Cursor,
    /// Selection anchor when a range is selected (`None` when collapsed).
    pub anchor: Option<Cursor>,
    pub dirty: bool,
    undo_stack: Vec<Snapshot>,
    redo_stack: Vec<Snapshot>,
}

impl Default for EditorBuffer {
    fn default() -> Self {
        Self {
            lines: vec![String::new()],
            cursor: Cursor::default(),
            anchor: None,
            dirty: false,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }
}

impl EditorBuffer {
    pub fn from_markdown(raw: &str) -> Self {
        let lines = if raw.is_empty() {
            vec![String::new()]
        } else {
            let trimmed = raw.strip_suffix('\n').unwrap_or(raw);
            trimmed.split('\n').map(ToString::to_string).collect()
        };
        Self {
            lines,
            cursor: Cursor::default(),
            anchor: None,
            dirty: false,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    pub fn to_markdown(&self) -> String {
        let mut out = self.lines.join("\n");
        out.push('\n');
        out
    }

    pub fn mark_clean(&mut self) {
        self.dirty = false;
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            lines: self.lines.clone(),
            cursor: self.cursor,
            anchor: self.anchor,
        }
    }

    fn push_undo(&mut self) {
        let snap = self.snapshot();
        if self.undo_stack.len() >= MAX_UNDO_DEPTH {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(snap);
        self.redo_stack.clear();
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            return false;
        };
        self.redo_stack.push(self.snapshot());
        self.lines = prev.lines;
        self.cursor = prev.cursor;
        self.anchor = prev.anchor;
        self.dirty = true;
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        self.undo_stack.push(self.snapshot());
        self.lines = next.lines;
        self.cursor = next.cursor;
        self.anchor = next.anchor;
        self.dirty = true;
        true
    }

    /// Return normalized `(start, end)` selection range if any text is selected.
    pub fn selection(&self) -> Option<(Cursor, Cursor)> {
        let anchor = self.anchor?;
        if anchor == self.cursor {
            return None;
        }
        if anchor < self.cursor {
            Some((anchor, self.cursor))
        } else {
            Some((self.cursor, anchor))
        }
    }

    pub fn select_all(&mut self) {
        self.anchor = Some(Cursor { row: 0, col: 0 });
        let last_row = self.lines.len().saturating_sub(1);
        let last_col = self.line_len(last_row);
        self.cursor = Cursor {
            row: last_row,
            col: last_col,
        };
    }

    pub fn clear_selection(&mut self) {
        self.anchor = None;
    }

    pub fn selected_text(&self) -> Option<String> {
        let (start, end) = self.selection()?;
        if start.row == end.row {
            let line = &self.lines[start.row];
            let s = char_to_byte_idx(line, start.col);
            let e = char_to_byte_idx(line, end.col);
            return Some(line[s..e].to_string());
        }
        let mut parts = Vec::with_capacity(end.row - start.row + 1);
        let first = &self.lines[start.row];
        parts.push(first[char_to_byte_idx(first, start.col)..].to_string());
        for row in (start.row + 1)..end.row {
            parts.push(self.lines[row].clone());
        }
        let last = &self.lines[end.row];
        parts.push(last[..char_to_byte_idx(last, end.col)].to_string());
        Some(parts.join("\n"))
    }

    fn delete_selection_inner(&mut self) -> bool {
        let Some((start, end)) = self.selection() else {
            return false;
        };
        if start.row == end.row {
            let line = &mut self.lines[start.row];
            let s = char_to_byte_idx(line, start.col);
            let e = char_to_byte_idx(line, end.col);
            line.replace_range(s..e, "");
        } else {
            let first_prefix = {
                let first = &self.lines[start.row];
                first[..char_to_byte_idx(first, start.col)].to_string()
            };
            let last_suffix = {
                let last = &self.lines[end.row];
                last[char_to_byte_idx(last, end.col)..].to_string()
            };
            self.lines[start.row] = format!("{first_prefix}{last_suffix}");
            self.lines.drain((start.row + 1)..=end.row);
        }
        self.cursor = start;
        self.anchor = None;
        self.dirty = true;
        true
    }

    pub fn cut_selection(&mut self) -> Option<String> {
        let text = self.selected_text()?;
        self.push_undo();
        self.delete_selection_inner();
        Some(text)
    }

    pub fn insert_str(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        self.push_undo();
        self.delete_selection_inner();
        for ch in text.chars() {
            if ch == '\r' {
                continue;
            }
            if ch == '\n' {
                self.insert_newline_inner();
            } else {
                self.insert_char_inner(ch);
            }
        }
    }

    #[cfg(test)]
    pub fn insert_char(&mut self, ch: char) {
        self.push_undo();
        self.delete_selection_inner();
        self.insert_char_inner(ch);
    }

    fn insert_char_inner(&mut self, ch: char) {
        let line = &mut self.lines[self.cursor.row];
        let byte_idx = char_to_byte_idx(line, self.cursor.col);
        line.insert(byte_idx, ch);
        self.cursor.col += 1;
        self.dirty = true;
    }

    pub fn insert_newline(&mut self) {
        self.push_undo();
        self.delete_selection_inner();
        self.insert_newline_inner();
    }

    fn insert_newline_inner(&mut self) {
        let byte_idx = char_to_byte_idx(&self.lines[self.cursor.row], self.cursor.col);
        let tail = self.lines[self.cursor.row][byte_idx..].to_string();
        self.lines[self.cursor.row].truncate(byte_idx);
        self.cursor.row += 1;
        self.lines.insert(self.cursor.row, tail);
        self.cursor.col = 0;
        self.dirty = true;
    }

    pub fn backspace(&mut self) {
        if self.selection().is_some() {
            self.push_undo();
            self.delete_selection_inner();
            return;
        }
        if self.cursor.row == 0 && self.cursor.col == 0 {
            return;
        }
        self.push_undo();
        if self.cursor.col > 0 {
            let line = &mut self.lines[self.cursor.row];
            let start = char_to_byte_idx(line, self.cursor.col - 1);
            let end = char_to_byte_idx(line, self.cursor.col);
            line.replace_range(start..end, "");
            self.cursor.col -= 1;
        } else {
            let current = self.lines.remove(self.cursor.row);
            self.cursor.row -= 1;
            self.cursor.col = self.line_len(self.cursor.row);
            self.lines[self.cursor.row].push_str(&current);
        }
        self.dirty = true;
    }

    pub fn delete_word_backward(&mut self) {
        if self.selection().is_some() {
            self.push_undo();
            self.delete_selection_inner();
            return;
        }
        if self.cursor.row == 0 && self.cursor.col == 0 {
            return;
        }
        self.push_undo();
        let end = self.cursor;
        self.move_word_left_inner();
        self.anchor = Some(end);
        self.delete_selection_inner();
    }

    pub fn delete(&mut self) {
        if self.selection().is_some() {
            self.push_undo();
            self.delete_selection_inner();
            return;
        }
        let len = self.line_len(self.cursor.row);
        if self.cursor.col >= len && self.cursor.row + 1 >= self.lines.len() {
            return;
        }
        self.push_undo();
        if self.cursor.col < len {
            let line = &mut self.lines[self.cursor.row];
            let start = char_to_byte_idx(line, self.cursor.col);
            let end = char_to_byte_idx(line, self.cursor.col + 1);
            line.replace_range(start..end, "");
        } else {
            let next = self.lines.remove(self.cursor.row + 1);
            self.lines[self.cursor.row].push_str(&next);
        }
        self.dirty = true;
    }

    fn prepare_move(&mut self, extend: bool) {
        if extend {
            if self.anchor.is_none() {
                self.anchor = Some(self.cursor);
            }
        } else {
            self.anchor = None;
        }
    }

    pub fn move_left(&mut self, extend: bool) {
        if !extend {
            if let Some((start, _)) = self.selection() {
                self.cursor = start;
                self.anchor = None;
                return;
            }
        }
        self.prepare_move(extend);
        if self.cursor.col > 0 {
            self.cursor.col -= 1;
        } else if self.cursor.row > 0 {
            self.cursor.row -= 1;
            self.cursor.col = self.line_len(self.cursor.row);
        }
    }

    pub fn move_right(&mut self, extend: bool) {
        if !extend {
            if let Some((_, end)) = self.selection() {
                self.cursor = end;
                self.anchor = None;
                return;
            }
        }
        self.prepare_move(extend);
        let len = self.line_len(self.cursor.row);
        if self.cursor.col < len {
            self.cursor.col += 1;
        } else if self.cursor.row + 1 < self.lines.len() {
            self.cursor.row += 1;
            self.cursor.col = 0;
        }
    }

    pub fn move_word_left(&mut self, extend: bool) {
        self.prepare_move(extend);
        self.move_word_left_inner();
    }

    fn move_word_left_inner(&mut self) {
        if self.cursor.col == 0 {
            if self.cursor.row > 0 {
                self.cursor.row -= 1;
                self.cursor.col = self.line_len(self.cursor.row);
            }
            return;
        }
        let chars: Vec<char> = self.lines[self.cursor.row].chars().collect();
        let mut i = self.cursor.col.min(chars.len());
        while i > 0 && chars[i - 1].is_whitespace() {
            i -= 1;
        }
        while i > 0 && !chars[i - 1].is_whitespace() {
            i -= 1;
        }
        self.cursor.col = i;
    }

    pub fn move_word_right(&mut self, extend: bool) {
        self.prepare_move(extend);
        let chars: Vec<char> = self.lines[self.cursor.row].chars().collect();
        if self.cursor.col >= chars.len() {
            if self.cursor.row + 1 < self.lines.len() {
                self.cursor.row += 1;
                self.cursor.col = 0;
            }
            return;
        }
        let mut i = self.cursor.col;
        while i < chars.len() && !chars[i].is_whitespace() {
            i += 1;
        }
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        self.cursor.col = i;
    }

    pub fn move_up(&mut self, extend: bool) {
        self.prepare_move(extend);
        if self.cursor.row > 0 {
            self.cursor.row -= 1;
            let len = self.line_len(self.cursor.row);
            self.cursor.col = self.cursor.col.min(len);
        }
    }

    pub fn move_down(&mut self, extend: bool) {
        self.prepare_move(extend);
        if self.cursor.row + 1 < self.lines.len() {
            self.cursor.row += 1;
            let len = self.line_len(self.cursor.row);
            self.cursor.col = self.cursor.col.min(len);
        }
    }

    pub fn move_home(&mut self, extend: bool) {
        self.prepare_move(extend);
        self.cursor.col = 0;
    }

    pub fn move_end(&mut self, extend: bool) {
        self.prepare_move(extend);
        self.cursor.col = self.line_len(self.cursor.row);
    }

    pub fn set_cursor_row(&mut self, row: usize) {
        let clamped = row.min(self.lines.len().saturating_sub(1));
        self.cursor.row = clamped;
        self.cursor.col = self.cursor.col.min(self.line_len(clamped));
        self.anchor = None;
    }

    pub fn line_len(&self, row: usize) -> usize {
        self.lines[row].chars().count()
    }

    /// Return `(before_cursor, after_cursor)` slices for rendering the active line.
    pub fn split_active_line(&self) -> (&str, &str) {
        let line = &self.lines[self.cursor.row];
        let byte_idx = char_to_byte_idx(line, self.cursor.col);
        (&line[..byte_idx], &line[byte_idx..])
    }

    /// Whether any part of `row` falls inside the active selection.
    pub fn is_row_selected(&self, row: usize) -> bool {
        let Some((start, end)) = self.selection() else {
            return false;
        };
        row >= start.row && row <= end.row
    }
}

fn char_to_byte_idx(s: &str, char_idx: usize) -> usize {
    s.char_indices()
        .nth(char_idx)
        .map(|(i, _)| i)
        .unwrap_or(s.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrips_unicode_and_emojis() {
        let raw = "# ملاحظة 🚀\nHello world\n";
        let mut buf = EditorBuffer::from_markdown(raw);
        assert_eq!(buf.to_markdown(), raw);

        buf.move_end(false);
        buf.insert_char('!');
        assert!(buf.dirty);
        assert_eq!(buf.lines[0], "# ملاحظة 🚀!");

        buf.backspace();
        assert_eq!(buf.lines[0], "# ملاحظة 🚀");
    }

    #[test]
    fn newline_and_merge_lines() {
        let mut buf = EditorBuffer::from_markdown("abcdef");
        buf.cursor.col = 3;
        buf.insert_newline();
        assert_eq!(buf.lines, vec!["abc", "def"]);
        assert_eq!((buf.cursor.row, buf.cursor.col), (1, 0));

        buf.backspace();
        assert_eq!(buf.lines, vec!["abcdef"]);
        assert_eq!((buf.cursor.row, buf.cursor.col), (0, 3));
    }

    #[test]
    fn undo_redo_and_selection_work() {
        let mut buf = EditorBuffer::from_markdown("hello world");
        buf.select_all();
        assert_eq!(buf.selected_text().as_deref(), Some("hello world"));

        let cut = buf.cut_selection();
        assert_eq!(cut.as_deref(), Some("hello world"));
        assert_eq!(buf.lines, vec![""]);

        assert!(buf.undo());
        assert_eq!(buf.lines, vec!["hello world"]);

        assert!(buf.redo());
        assert_eq!(buf.lines, vec![""]);
    }

    #[test]
    fn word_navigation_and_delete() {
        let mut buf = EditorBuffer::from_markdown("one two three");
        buf.move_end(false);
        buf.delete_word_backward();
        assert_eq!(buf.lines, vec!["one two "]);
        buf.move_word_left(false);
        assert_eq!(buf.cursor.col, 4);
    }
}
