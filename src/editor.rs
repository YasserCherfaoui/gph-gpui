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
        let prefix = self.current_list_continuation();
        if let Some(ListContinuation::Clear) = prefix {
            self.lines[self.cursor.row].clear();
            self.cursor.col = 0;
            self.dirty = true;
            return;
        }
        self.insert_newline_inner();
        if let Some(ListContinuation::Insert(p)) = prefix {
            for ch in p.chars() {
                self.insert_char_inner(ch);
            }
        }
    }

    fn current_list_continuation(&self) -> Option<ListContinuation> {
        let line = &self.lines[self.cursor.row];
        let trimmed = line.trim_start();
        let indent_len = line.len() - trimmed.len();
        let indent = &line[..indent_len];

        for marker in ["- [ ] ", "- [x] ", "- [X] ", "- ", "* "] {
            if let Some(rest) = trimmed.strip_prefix(marker) {
                if rest.trim().is_empty() {
                    return Some(ListContinuation::Clear);
                }
                let next_marker = if marker.starts_with("- [") {
                    "- [ ] "
                } else {
                    marker
                };
                return Some(ListContinuation::Insert(format!("{indent}{next_marker}")));
            }
        }

        // Ordered list: e.g. "1. item" -> "2. "
        let digits_len = trimmed.chars().take_while(|c| c.is_ascii_digit()).count();
        if digits_len > 0 {
            let after_digits = &trimmed[digits_len..];
            if let Some(rest) = after_digits.strip_prefix(". ") {
                if rest.trim().is_empty() {
                    return Some(ListContinuation::Clear);
                }
                if let Ok(num) = trimmed[..digits_len].parse::<usize>() {
                    return Some(ListContinuation::Insert(format!("{indent}{}. ", num + 1)));
                }
            }
        }
        None
    }

    /// Wrap the active selection (or insert empty pair and place cursor inside) with `delim`.
    pub fn wrap_selection(&mut self, delim: &str) {
        self.push_undo();
        if let Some(selected) = self.selected_text() {
            self.delete_selection_inner();
            let wrapped = format!("{delim}{selected}{delim}");
            for ch in wrapped.chars() {
                self.insert_char_inner(ch);
            }
        } else {
            let pair = format!("{delim}{delim}");
            for ch in pair.chars() {
                self.insert_char_inner(ch);
            }
            let delim_chars = delim.chars().count();
            self.cursor.col = self.cursor.col.saturating_sub(delim_chars);
        }
    }

    /// Toggle a Markdown task checkbox (`- [ ]` <-> `- [x]`) on the active line.
    pub fn toggle_checkbox_on_active_line(&mut self) {
        let line = &self.lines[self.cursor.row];
        let replaced = if let Some(pos) = line.find("- [ ]") {
            let mut s = line.clone();
            s.replace_range(pos..pos + 5, "- [x]");
            Some(s)
        } else if let Some(pos) = line.find("- [x]") {
            let mut s = line.clone();
            s.replace_range(pos..pos + 5, "- [ ]");
            Some(s)
        } else if let Some(pos) = line.find("- [X]") {
            let mut s = line.clone();
            s.replace_range(pos..pos + 5, "- [ ]");
            Some(s)
        } else {
            None
        };
        if let Some(next) = replaced {
            self.push_undo();
            self.lines[self.cursor.row] = next;
            self.dirty = true;
        }
    }

    /// If the cursor is right inside an unclosed `[[query`, return the query text after `[[`.
    pub fn wiki_link_query(&self) -> Option<String> {
        let (before, _) = self.split_active_line();
        let open = before.rfind("[[")?;
        let after_open = &before[open + 2..];
        if after_open.contains("]]") || after_open.contains('\n') {
            return None;
        }
        Some(after_open.to_string())
    }

    /// Replace the active `[[query` prefix before the cursor with `[[target]]`.
    pub fn insert_wiki_link_completion(&mut self, target: &str) {
        let (before, _) = self.split_active_line();
        let Some(open_byte) = before.rfind("[[") else {
            return;
        };
        let open_char = before[..open_byte].chars().count();
        self.push_undo();
        self.anchor = Some(Cursor {
            row: self.cursor.row,
            col: open_char,
        });
        self.delete_selection_inner();
        let text = format!("[[{target}]]");
        for ch in text.chars() {
            self.insert_char_inner(ch);
        }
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

    pub fn move_doc_start(&mut self, extend: bool) {
        self.prepare_move(extend);
        self.cursor = Cursor { row: 0, col: 0 };
    }

    pub fn move_doc_end(&mut self, extend: bool) {
        self.prepare_move(extend);
        let last_row = self.lines.len().saturating_sub(1);
        let last_col = self.line_len(last_row);
        self.cursor = Cursor {
            row: last_row,
            col: last_col,
        };
    }

    pub fn delete_to_line_start(&mut self) {
        if self.selection().is_some() {
            self.push_undo();
            self.delete_selection_inner();
            return;
        }
        if self.cursor.col == 0 {
            return;
        }
        self.push_undo();
        let end = self.cursor;
        self.cursor.col = 0;
        self.anchor = Some(end);
        self.delete_selection_inner();
    }

    pub fn set_cursor(&mut self, row: usize, col: usize, extend: bool) {
        self.prepare_move(extend);
        let clamped_row = row.min(self.lines.len().saturating_sub(1));
        let clamped_col = col.min(self.line_len(clamped_row));
        self.cursor = Cursor {
            row: clamped_row,
            col: clamped_col,
        };
    }

    pub fn select_word_at(&mut self, row: usize, col: usize) {
        let clamped_row = row.min(self.lines.len().saturating_sub(1));
        let chars: Vec<char> = self.lines[clamped_row].chars().collect();
        if chars.is_empty() {
            self.set_cursor(clamped_row, 0, false);
            return;
        }
        let idx = col.min(chars.len().saturating_sub(1));
        let is_word = |c: char| c.is_alphanumeric() || c == '_';
        let target_word = is_word(chars[idx]);
        let mut start = idx;
        while start > 0 && is_word(chars[start - 1]) == target_word {
            start -= 1;
        }
        let mut end = idx + 1;
        while end < chars.len() && is_word(chars[end]) == target_word {
            end += 1;
        }
        self.anchor = Some(Cursor {
            row: clamped_row,
            col: start,
        });
        self.cursor = Cursor {
            row: clamped_row,
            col: end,
        };
    }

    pub fn select_line(&mut self, row: usize) {
        let clamped_row = row.min(self.lines.len().saturating_sub(1));
        self.anchor = Some(Cursor {
            row: clamped_row,
            col: 0,
        });
        self.cursor = Cursor {
            row: clamped_row,
            col: self.line_len(clamped_row),
        };
    }

    /// Split `row` into `(before, selected, after)` slices for exact selection rendering.
    #[cfg(test)]
    pub fn split_row_selection(&self, row: usize) -> (&str, &str, &str) {
        let line = self.lines[row].as_str();
        let Some((start, end)) = self.selection() else {
            return (line, "", "");
        };
        if row < start.row || row > end.row {
            return (line, "", "");
        }
        let s_col = if row == start.row { start.col } else { 0 };
        let e_col = if row == end.row {
            end.col
        } else {
            self.line_len(row)
        };
        let s_byte = char_to_byte_idx(line, s_col);
        let e_byte = char_to_byte_idx(line, e_col);
        (&line[..s_byte], &line[s_byte..e_byte], &line[e_byte..])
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
}

enum ListContinuation {
    Clear,
    Insert(String),
}

/// Heuristic: returns true when the first strong directional letter in `line` is Arabic/Hebrew.
pub fn is_rtl_line(line: &str) -> bool {
    for ch in line.chars() {
        if ('\u{0590}'..='\u{08FF}').contains(&ch)
            || ('\u{FB1D}'..='\u{FDFF}').contains(&ch)
            || ('\u{FE70}'..='\u{FEFF}').contains(&ch)
        {
            return true;
        }
        if ch.is_ascii_alphabetic() {
            return false;
        }
    }
    false
}

fn char_to_byte_idx(s: &str, char_idx: usize) -> usize {
    s.char_indices()
        .nth(char_idx)
        .map(|(i, _)| i)
        .unwrap_or(s.len())
}

impl EditorBuffer {
    /// Indent the active line or every line covered by the current selection by 2 spaces.
    pub fn indent_lines(&mut self) {
        self.push_undo();
        let (start_row, end_row) = match self.selection() {
            Some((s, e)) => (s.row, e.row),
            None => (self.cursor.row, self.cursor.row),
        };
        for r in start_row..=end_row {
            if let Some(line) = self.lines.get_mut(r) {
                line.insert_str(0, "  ");
            }
        }
        self.cursor.col += 2;
        if let Some(ref mut a) = self.anchor {
            a.col += 2;
        }
        self.dirty = true;
    }

    /// Outdent the active line or every line covered by the current selection by up to 2 spaces.
    pub fn outdent_lines(&mut self) {
        let (start_row, end_row) = match self.selection() {
            Some((s, e)) => (s.row, e.row),
            None => (self.cursor.row, self.cursor.row),
        };
        let mut any = false;
        self.push_undo();
        let mut cursor_removed = 0usize;
        let mut anchor_removed = 0usize;
        for r in start_row..=end_row {
            if let Some(line) = self.lines.get_mut(r) {
                let remove = if line.starts_with("  ") {
                    2
                } else if line.starts_with(' ') || line.starts_with('\t') {
                    1
                } else {
                    0
                };
                if remove > 0 {
                    line.drain(..remove);
                    any = true;
                    if r == self.cursor.row {
                        cursor_removed = remove;
                    }
                    if self.anchor.map(|a| a.row) == Some(r) {
                        anchor_removed = remove;
                    }
                }
            }
        }
        if any {
            self.cursor.col = self.cursor.col.saturating_sub(cursor_removed);
            if let Some(ref mut a) = self.anchor {
                a.col = a.col.saturating_sub(anchor_removed);
            }
            self.dirty = true;
        } else {
            self.undo_stack.pop();
        }
    }

    /// Auto-pair opening delimiters or skip over an already-present closing delimiter.
    /// Returns `true` if handled.
    pub fn insert_paired_char(&mut self, ch: char) -> bool {
        let close = match ch {
            '(' => Some(')'),
            '[' => Some(']'),
            '{' => Some('}'),
            '"' => Some('"'),
            '\'' => Some('\''),
            '`' => Some('`'),
            _ => None,
        };
        let is_closing = matches!(ch, ')' | ']' | '}' | '"' | '\'' | '`');

        // Wrap active selection in pair
        if let Some(closer) = close {
            if self.selection().is_some() {
                if let Some(sel) = self.selected_text() {
                    self.push_undo();
                    self.delete_selection_inner();
                    let wrapped = format!("{ch}{sel}{closer}");
                    self.insert_raw_no_undo(&wrapped);
                    self.dirty = true;
                    return true;
                }
            }
        }

        // Skip over matching closing character directly ahead of cursor
        if is_closing {
            let line = &self.lines[self.cursor.row];
            if line.chars().nth(self.cursor.col) == Some(ch) {
                self.cursor.col += 1;
                return true;
            }
        }

        if let Some(closer) = close {
            // Avoid auto-pairing apostrophes inside words (e.g. don't)
            if ch == '\'' && self.cursor.col > 0 {
                let prev = self.lines[self.cursor.row]
                    .chars()
                    .nth(self.cursor.col - 1);
                if prev.map(|c| c.is_alphanumeric()).unwrap_or(false) {
                    return false;
                }
            }
            self.push_undo();
            self.delete_selection_inner();
            let row = self.cursor.row;
            let byte = char_to_byte_idx(&self.lines[row], self.cursor.col);
            self.lines[row].insert(byte, closer);
            self.lines[row].insert(byte, ch);
            self.cursor.col += 1;
            self.dirty = true;
            return true;
        }
        false
    }

    fn insert_raw_no_undo(&mut self, text: &str) {
        for ch in text.chars() {
            if ch == '\n' {
                self.insert_newline_inner();
            } else {
                self.insert_char_inner(ch);
            }
        }
    }

    /// Delete an empty matching pair `()`, `[]`, `{}`, `""`, `''`, `` `` `` around the cursor.
    pub fn backspace_pair(&mut self) -> bool {
        if self.selection().is_some() || self.cursor.col == 0 {
            return false;
        }
        let line = &self.lines[self.cursor.row];
        let prev = line.chars().nth(self.cursor.col - 1);
        let next = line.chars().nth(self.cursor.col);
        let matched = matches!(
            (prev, next),
            (Some('('), Some(')'))
                | (Some('['), Some(']'))
                | (Some('{'), Some('}'))
                | (Some('"'), Some('"'))
                | (Some('\''), Some('\''))
                | (Some('`'), Some('`'))
        );
        if !matched {
            return false;
        }
        self.push_undo();
        let row = self.cursor.row;
        let next_byte = char_to_byte_idx(&self.lines[row], self.cursor.col);
        let prev_byte = char_to_byte_idx(&self.lines[row], self.cursor.col - 1);
        self.lines[row].remove(next_byte);
        self.lines[row].remove(prev_byte);
        self.cursor.col -= 1;
        self.dirty = true;
        true
    }

    /// Case-insensitive search returning `(row, start_char_col, end_char_col)` tuples.
    pub fn find_matches(&self, query: &str) -> Vec<(usize, usize, usize)> {
        if query.is_empty() {
            return Vec::new();
        }
        let q_lower = query.to_lowercase();
        let q_chars = q_lower.chars().count();
        let mut matches = Vec::new();
        for (row, line) in self.lines.iter().enumerate() {
            let l_chars: Vec<char> = line.chars().collect();
            let lower_chars: Vec<char> = line.to_lowercase().chars().collect();
            if lower_chars.len() != l_chars.len() {
                // Fallback byte scan for rare multi-char lowercase expansions
                let line_lower = line.to_lowercase();
                let mut start = 0;
                while let Some(pos) = line_lower[start..].find(&q_lower) {
                    let abs = start + pos;
                    let sc = line_lower[..abs].chars().count();
                    let ec = sc + q_chars;
                    matches.push((row, sc, ec.min(l_chars.len())));
                    start = abs + q_lower.len().max(1);
                }
                continue;
            }
            let q_vec: Vec<char> = q_lower.chars().collect();
            if q_vec.len() > lower_chars.len() {
                continue;
            }
            let mut c = 0;
            while c + q_vec.len() <= lower_chars.len() {
                if lower_chars[c..c + q_vec.len()] == q_vec[..] {
                    matches.push((row, c, c + q_vec.len()));
                    c += q_vec.len();
                } else {
                    c += 1;
                }
            }
        }
        matches
    }

    /// Replace a single match at `(row, start_col..end_col)` with `replacement`.
    pub fn replace_match(
        &mut self,
        row: usize,
        start_col: usize,
        end_col: usize,
        replacement: &str,
    ) -> bool {
        if row >= self.lines.len() || end_col <= start_col {
            return false;
        }
        self.push_undo();
        let sb = char_to_byte_idx(&self.lines[row], start_col);
        let eb = char_to_byte_idx(&self.lines[row], end_col);
        self.lines[row].replace_range(sb..eb, replacement);
        self.cursor = Cursor {
            row,
            col: start_col + replacement.chars().count(),
        };
        self.anchor = None;
        self.dirty = true;
        true
    }

    /// Replace every match of `query` across the buffer. Returns number of replacements made.
    pub fn replace_all(&mut self, query: &str, replacement: &str) -> usize {
        let matches = self.find_matches(query);
        if matches.is_empty() {
            return 0;
        }
        self.push_undo();
        let count = matches.len();
        for (row, start_col, end_col) in matches.into_iter().rev() {
            let sb = char_to_byte_idx(&self.lines[row], start_col);
            let eb = char_to_byte_idx(&self.lines[row], end_col);
            self.lines[row].replace_range(sb..eb, replacement);
        }
        self.anchor = None;
        self.dirty = true;
        count
    }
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

    #[test]
    fn wrap_smart_list_checkbox_and_rtl() {
        let mut buf = EditorBuffer::from_markdown("word");
        buf.select_all();
        buf.wrap_selection("**");
        assert_eq!(buf.lines, vec!["**word**"]);

        let mut list = EditorBuffer::from_markdown("- [ ] first");
        list.move_end(false);
        list.insert_newline();
        assert_eq!(list.lines, vec!["- [ ] first", "- [ ] "]);
        list.insert_newline();
        assert_eq!(list.lines, vec!["- [ ] first", ""]);

        list.cursor.row = 0;
        list.toggle_checkbox_on_active_line();
        assert_eq!(list.lines[0], "- [x] first");

        assert!(is_rtl_line("مرحبا بالعالم"));
        assert!(!is_rtl_line("Hello world"));

        let mut wl = EditorBuffer::from_markdown("See [[Arch");
        wl.move_end(false);
        assert_eq!(wl.wiki_link_query().as_deref(), Some("Arch"));
        wl.insert_wiki_link_completion("Architecture");
        assert_eq!(wl.lines, vec!["See [[Architecture]]"]);
    }

    #[test]
    fn line_doc_navigation_and_exact_selection_slices() {
        let mut buf = EditorBuffer::from_markdown("alpha beta\ngamma delta\nepsilon");
        buf.move_doc_end(false);
        assert_eq!((buf.cursor.row, buf.cursor.col), (2, 7));

        buf.move_home(true);
        assert_eq!(buf.split_row_selection(2), ("", "epsilon", ""));

        buf.move_doc_start(false);
        buf.move_end(false);
        assert_eq!((buf.cursor.row, buf.cursor.col), (0, 10));

        buf.set_cursor(0, 2, false);
        buf.set_cursor(0, 7, true);
        assert_eq!(buf.split_row_selection(0), ("al", "pha b", "eta"));

        buf.set_cursor(0, 5, false);
        buf.delete_to_line_start();
        assert_eq!(buf.lines[0], " beta");
        assert_eq!(buf.cursor.col, 0);
    }

    #[test]
    fn indent_outdent_autopair_and_find_replace() {
        let mut buf = EditorBuffer::from_markdown("hello\nworld");
        buf.select_all();
        buf.indent_lines();
        assert_eq!(buf.lines, vec!["  hello", "  world"]);
        buf.outdent_lines();
        assert_eq!(buf.lines, vec!["hello", "world"]);

        let mut pair = EditorBuffer::from_markdown("");
        assert!(pair.insert_paired_char('('));
        assert_eq!(pair.lines, vec!["()"]);
        assert_eq!(pair.cursor.col, 1);
        assert!(pair.backspace_pair());
        assert_eq!(pair.lines, vec![""]);

        let mut finder = EditorBuffer::from_markdown("Foo bar foo\nFOO");
        let m = finder.find_matches("foo");
        assert_eq!(m, vec![(0, 0, 3), (0, 8, 11), (1, 0, 3)]);
        assert_eq!(finder.replace_all("foo", "baz"), 3);
        assert_eq!(finder.lines, vec!["baz bar baz", "baz"]);
    }
}
