use std::ops::Range;

use gpui::{
    point, px, size, Bounds, Context, EntityInputHandler, Pixels, Point, UTF16Selection, Window,
};

use crate::app::GrapheneApp;

/// Convert a full-document UTF-16 offset into `(row, char_col)`.
pub fn utf16_offset_to_pos(lines: &[String], offset: usize) -> (usize, usize) {
    let mut rem = offset;
    for (row, line) in lines.iter().enumerate() {
        let mut utf16_col = 0usize;
        let mut char_col = 0usize;
        for ch in line.chars() {
            let len16 = ch.len_utf16();
            if rem < utf16_col + len16 {
                return (row, char_col);
            }
            utf16_col += len16;
            char_col += 1;
        }
        if rem == utf16_col {
            return (row, char_col);
        }
        // Account for the `\n` separator between lines.
        if row + 1 < lines.len() {
            if rem == utf16_col + 1 {
                return (row + 1, 0);
            }
            rem = rem.saturating_sub(utf16_col + 1);
        } else {
            return (row, char_col);
        }
    }
    (0, 0)
}

/// Convert `(row, char_col)` into a full-document UTF-16 offset.
pub fn pos_to_utf16_offset(lines: &[String], row: usize, col: usize) -> usize {
    let clamped_row = row.min(lines.len().saturating_sub(1));
    let mut offset = 0usize;
    for line in &lines[..clamped_row] {
        offset += line.encode_utf16().count() + 1;
    }
    if let Some(line) = lines.get(clamped_row) {
        for ch in line.chars().take(col) {
            offset += ch.len_utf16();
        }
    }
    offset
}

impl EntityInputHandler for GrapheneApp {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let full = self.buffer.to_markdown();
        let utf16: Vec<u16> = full.encode_utf16().collect();
        let start = range.start.min(utf16.len());
        let end = range.end.min(utf16.len()).max(start);
        *adjusted_range = Some(start..end);
        String::from_utf16(&utf16[start..end]).ok()
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let cursor_off =
            pos_to_utf16_offset(&self.buffer.lines, self.buffer.cursor.row, self.buffer.cursor.col);
        let range = if let Some((s, e)) = self.buffer.selection() {
            let so = pos_to_utf16_offset(&self.buffer.lines, s.row, s.col);
            let eo = pos_to_utf16_offset(&self.buffer.lines, e.row, e.col);
            so..eo
        } else {
            cursor_off..cursor_off
        };
        Some(UTF16Selection {
            range,
            reversed: false,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.ime_marked_range.clone()
    }

    fn unmark_text(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {
        self.ime_marked_range = None;
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let replace_range = range.or_else(|| self.ime_marked_range.take());
        if let Some(r) = replace_range {
            let (sr, sc) = utf16_offset_to_pos(&self.buffer.lines, r.start);
            let (er, ec) = utf16_offset_to_pos(&self.buffer.lines, r.end);
            self.buffer.set_cursor(sr, sc, false);
            self.buffer.set_cursor(er, ec, true);
        }
        self.buffer.insert_str(text);
        self.ime_marked_range = None;
        self.mark_edited();
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        new_text: &str,
        _new_selected_range: Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let replace_range = range.or_else(|| self.ime_marked_range.take());
        let start_off = if let Some(r) = replace_range {
            let (sr, sc) = utf16_offset_to_pos(&self.buffer.lines, r.start);
            let (er, ec) = utf16_offset_to_pos(&self.buffer.lines, r.end);
            self.buffer.set_cursor(sr, sc, false);
            self.buffer.set_cursor(er, ec, true);
            r.start
        } else {
            pos_to_utf16_offset(&self.buffer.lines, self.buffer.cursor.row, self.buffer.cursor.col)
        };
        self.buffer.insert_str(new_text);
        let len16 = new_text.encode_utf16().count();
        self.ime_marked_range = if len16 > 0 {
            Some(start_off..start_off + len16)
        } else {
            None
        };
        self.mark_edited();
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        _range_utf16: Range<usize>,
        element_bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let row = self.buffer.cursor.row;
        let map = self.editor_layout_cache.0.borrow();
        let entry = map.get(&row)?;
        let line = &self.buffer.lines[row];
        let byte_idx = line
            .char_indices()
            .nth(self.buffer.cursor.col)
            .map(|(i, _)| i)
            .unwrap_or(line.len());
        let pos = entry
            .layout
            .position_for_index(byte_idx, entry.line_height)
            .unwrap_or_else(|| point(px(0.), px(0.)));
        Some(Bounds::new(
            point(
                element_bounds.origin.x + entry.bounds.origin.x + pos.x,
                element_bounds.origin.y + entry.bounds.origin.y + pos.y,
            ),
            size(px(2.), entry.line_height),
        ))
    }

    fn character_index_for_point(
        &mut self,
        pt: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        if let Some((row, col)) = self.editor_layout_cache.pos_for_point(pt) {
            return Some(pos_to_utf16_offset(&self.buffer.lines, row, col));
        }
        let row = self.buffer.cursor.row;
        let col = self.editor_layout_cache.col_for_position(row, pt)?;
        Some(pos_to_utf16_offset(&self.buffer.lines, row, col))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf16_roundtrip_handles_arabic_english_and_emoji() {
        let lines = vec!["مرحبا Hello 🚀".to_string(), "Line 2".to_string()];
        // Offset at end of line 0
        let end_l0 = lines[0].encode_utf16().count();
        assert_eq!(pos_to_utf16_offset(&lines, 0, lines[0].chars().count()), end_l0);
        assert_eq!(utf16_offset_to_pos(&lines, end_l0), (0, lines[0].chars().count()));
        // Offset at start of line 1
        let start_l1 = end_l0 + 1;
        assert_eq!(pos_to_utf16_offset(&lines, 1, 0), start_l1);
        assert_eq!(utf16_offset_to_pos(&lines, start_l1), (1, 0));
    }
}
