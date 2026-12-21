/// Decoupled, Unicode-safe line-oriented UTF-8 Markdown editor buffer.
/// Cursor positions use char offsets (never raw byte offsets) so Arabic/RTL
/// and emoji text are edited safely without mid-codepoint panics.
#[derive(Debug, Clone)]
pub struct EditorBuffer {
    pub lines: Vec<String>,
    pub row: usize,
    pub col: usize,
    pub dirty: bool,
}

impl Default for EditorBuffer {
    fn default() -> Self {
        Self {
            lines: vec![String::new()],
            row: 0,
            col: 0,
            dirty: false,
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
            row: 0,
            col: 0,
            dirty: false,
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

    pub fn insert_str(&mut self, text: &str) {
        for ch in text.chars() {
            if ch == '\n' || ch == '\r' {
                if ch == '\n' {
                    self.insert_newline();
                }
            } else {
                self.insert_char(ch);
            }
        }
    }

    pub fn insert_char(&mut self, ch: char) {
        let line = &mut self.lines[self.row];
        let byte_idx = char_to_byte_idx(line, self.col);
        line.insert(byte_idx, ch);
        self.col += 1;
        self.dirty = true;
    }

    pub fn insert_newline(&mut self) {
        let byte_idx = char_to_byte_idx(&self.lines[self.row], self.col);
        let tail = self.lines[self.row][byte_idx..].to_string();
        self.lines[self.row].truncate(byte_idx);
        self.row += 1;
        self.lines.insert(self.row, tail);
        self.col = 0;
        self.dirty = true;
    }

    pub fn backspace(&mut self) {
        if self.col > 0 {
            let line = &mut self.lines[self.row];
            let start = char_to_byte_idx(line, self.col - 1);
            let end = char_to_byte_idx(line, self.col);
            line.replace_range(start..end, "");
            self.col -= 1;
            self.dirty = true;
        } else if self.row > 0 {
            let current = self.lines.remove(self.row);
            self.row -= 1;
            self.col = self.lines[self.row].chars().count();
            self.lines[self.row].push_str(&current);
            self.dirty = true;
        }
    }

    pub fn delete(&mut self) {
        let len = self.lines[self.row].chars().count();
        if self.col < len {
            let line = &mut self.lines[self.row];
            let start = char_to_byte_idx(line, self.col);
            let end = char_to_byte_idx(line, self.col + 1);
            line.replace_range(start..end, "");
            self.dirty = true;
        } else if self.row + 1 < self.lines.len() {
            let next = self.lines.remove(self.row + 1);
            self.lines[self.row].push_str(&next);
            self.dirty = true;
        }
    }

    pub fn move_left(&mut self) {
        if self.col > 0 {
            self.col -= 1;
        } else if self.row > 0 {
            self.row -= 1;
            self.col = self.lines[self.row].chars().count();
        }
    }

    pub fn move_right(&mut self) {
        let len = self.lines[self.row].chars().count();
        if self.col < len {
            self.col += 1;
        } else if self.row + 1 < self.lines.len() {
            self.row += 1;
            self.col = 0;
        }
    }

    pub fn move_up(&mut self) {
        if self.row > 0 {
            self.row -= 1;
            let len = self.lines[self.row].chars().count();
            self.col = self.col.min(len);
        }
    }

    pub fn move_down(&mut self) {
        if self.row + 1 < self.lines.len() {
            self.row += 1;
            let len = self.lines[self.row].chars().count();
            self.col = self.col.min(len);
        }
    }

    pub fn move_home(&mut self) {
        self.col = 0;
    }

    pub fn move_end(&mut self) {
        self.col = self.lines[self.row].chars().count();
    }

    /// Return `(before_cursor, after_cursor)` slices for rendering the active line.
    pub fn split_active_line(&self) -> (&str, &str) {
        let line = &self.lines[self.row];
        let byte_idx = char_to_byte_idx(line, self.col);
        (&line[..byte_idx], &line[byte_idx..])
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

        buf.move_end();
        buf.insert_char('!');
        assert!(buf.dirty);
        assert_eq!(buf.lines[0], "# ملاحظة 🚀!");

        buf.backspace();
        assert_eq!(buf.lines[0], "# ملاحظة 🚀");
    }

    #[test]
    fn newline_and_merge_lines() {
        let mut buf = EditorBuffer::from_markdown("abcdef");
        buf.col = 3;
        buf.insert_newline();
        assert_eq!(buf.lines, vec!["abc", "def"]);
        assert_eq!((buf.row, buf.col), (1, 0));

        buf.backspace();
        assert_eq!(buf.lines, vec!["abcdef"]);
        assert_eq!((buf.row, buf.col), (0, 3));
    }
}
