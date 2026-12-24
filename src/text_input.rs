use gpui::{div, prelude::*, px, rgb, ClipboardItem, Context, Div, Keystroke, SharedString};

use crate::theme::Palette;

/// Pure-Rust single-line text input state supporting UTF-8/Arabic/emoji,
/// caret movement, word jumps, selection, and clipboard editing.
#[derive(Debug, Clone, Default)]
pub struct TextInputState {
    pub value: String,
    pub cursor: usize,
    pub anchor: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextInputAction {
    Changed,
    Moved,
    Submit,
    Cancel,
    Tab,
    Unhandled,
}

impl TextInputState {
    pub fn from_value(value: impl Into<String>) -> Self {
        let value = value.into();
        let cursor = value.chars().count();
        Self {
            value,
            cursor,
            anchor: None,
        }
    }

    pub fn len_chars(&self) -> usize {
        self.value.chars().count()
    }

    pub fn clamp(&mut self) {
        let max = self.len_chars();
        self.cursor = self.cursor.min(max);
        if let Some(a) = self.anchor {
            self.anchor = Some(a.min(max));
        }
    }

    pub fn selection(&self) -> Option<(usize, usize)> {
        let a = self.anchor?;
        if a == self.cursor {
            None
        } else if a < self.cursor {
            Some((a, self.cursor))
        } else {
            Some((self.cursor, a))
        }
    }

    pub fn select_all(&mut self) {
        self.anchor = Some(0);
        self.cursor = self.len_chars();
    }

    pub fn selected_text(&self) -> Option<String> {
        let (s, e) = self.selection()?;
        let sb = char_to_byte(&self.value, s);
        let eb = char_to_byte(&self.value, e);
        Some(self.value[sb..eb].to_string())
    }

    pub fn delete_selection(&mut self) -> bool {
        let Some((s, e)) = self.selection() else {
            return false;
        };
        let sb = char_to_byte(&self.value, s);
        let eb = char_to_byte(&self.value, e);
        self.value.replace_range(sb..eb, "");
        self.cursor = s;
        self.anchor = None;
        true
    }

    pub fn cut_selection(&mut self) -> Option<String> {
        let txt = self.selected_text()?;
        self.delete_selection();
        Some(txt)
    }

    pub fn insert_str(&mut self, text: &str) {
        let clean: String = text.chars().filter(|c| *c != '\n' && *c != '\r').collect();
        self.delete_selection();
        let b = char_to_byte(&self.value, self.cursor);
        self.value.insert_str(b, &clean);
        self.cursor += clean.chars().count();
    }

    pub fn backspace(&mut self) {
        if self.delete_selection() {
            return;
        }
        if self.cursor == 0 {
            return;
        }
        let target = self.cursor - 1;
        let sb = char_to_byte(&self.value, target);
        let eb = char_to_byte(&self.value, self.cursor);
        self.value.replace_range(sb..eb, "");
        self.cursor = target;
    }

    pub fn delete(&mut self) {
        if self.delete_selection() {
            return;
        }
        let len = self.len_chars();
        if self.cursor >= len {
            return;
        }
        let sb = char_to_byte(&self.value, self.cursor);
        let eb = char_to_byte(&self.value, self.cursor + 1);
        self.value.replace_range(sb..eb, "");
    }

    pub fn delete_word_backward(&mut self) {
        if self.delete_selection() {
            return;
        }
        let end = self.cursor;
        self.move_word_left(false);
        let start = self.cursor;
        if start < end {
            let sb = char_to_byte(&self.value, start);
            let eb = char_to_byte(&self.value, end);
            self.value.replace_range(sb..eb, "");
        }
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
            if let Some((s, _)) = self.selection() {
                self.cursor = s;
                self.anchor = None;
                return;
            }
        }
        self.prepare_move(extend);
        self.cursor = self.cursor.saturating_sub(1);
    }

    pub fn move_right(&mut self, extend: bool) {
        if !extend {
            if let Some((_, e)) = self.selection() {
                self.cursor = e;
                self.anchor = None;
                return;
            }
        }
        self.prepare_move(extend);
        self.cursor = (self.cursor + 1).min(self.len_chars());
    }

    pub fn move_home(&mut self, extend: bool) {
        self.prepare_move(extend);
        self.cursor = 0;
    }

    pub fn move_end(&mut self, extend: bool) {
        self.prepare_move(extend);
        self.cursor = self.len_chars();
    }

    pub fn move_word_left(&mut self, extend: bool) {
        self.prepare_move(extend);
        let chars: Vec<char> = self.value.chars().collect();
        let mut i = self.cursor.min(chars.len());
        while i > 0 && chars[i - 1].is_whitespace() {
            i -= 1;
        }
        while i > 0 && !chars[i - 1].is_whitespace() {
            i -= 1;
        }
        self.cursor = i;
    }

    pub fn move_word_right(&mut self, extend: bool) {
        self.prepare_move(extend);
        let chars: Vec<char> = self.value.chars().collect();
        let mut i = self.cursor.min(chars.len());
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        while i < chars.len() && !chars[i].is_whitespace() {
            i += 1;
        }
        self.cursor = i;
    }

    pub fn split_caret(&self) -> (&str, &str) {
        let b = char_to_byte(&self.value, self.cursor);
        (&self.value[..b], &self.value[b..])
    }

    pub fn split_selection(&self) -> Option<(&str, &str, &str)> {
        let (s, e) = self.selection()?;
        let sb = char_to_byte(&self.value, s);
        let eb = char_to_byte(&self.value, e);
        Some((&self.value[..sb], &self.value[sb..eb], &self.value[eb..]))
    }
}

/// Handle keyboard events for a single-line `TextInputState`, including clipboard and navigation.
pub fn handle_text_input_key<T>(
    state: &mut TextInputState,
    ks: &Keystroke,
    cx: &mut Context<T>,
) -> TextInputAction {
    state.clamp();
    let cmd = ks.modifiers.platform || ks.modifiers.control;
    let shift = ks.modifiers.shift;
    let alt = ks.modifiers.alt;

    if cmd {
        match ks.key.as_str() {
            "a" => {
                state.select_all();
                return TextInputAction::Moved;
            }
            "c" => {
                if let Some(txt) = state.selected_text() {
                    cx.write_to_clipboard(ClipboardItem::new_string(txt));
                }
                return TextInputAction::Moved;
            }
            "x" => {
                if let Some(txt) = state.cut_selection() {
                    cx.write_to_clipboard(ClipboardItem::new_string(txt));
                    return TextInputAction::Changed;
                }
                return TextInputAction::Moved;
            }
            "v" => {
                if let Some(item) = cx.read_from_clipboard() {
                    if let Some(txt) = item.text() {
                        state.insert_str(&txt);
                        return TextInputAction::Changed;
                    }
                }
                return TextInputAction::Unhandled;
            }
            "left" => {
                state.move_home(shift);
                return TextInputAction::Moved;
            }
            "right" => {
                state.move_end(shift);
                return TextInputAction::Moved;
            }
            "backspace" => {
                state.delete_word_backward();
                return TextInputAction::Changed;
            }
            _ => return TextInputAction::Unhandled,
        }
    }

    match ks.key.as_str() {
        "escape" => TextInputAction::Cancel,
        "enter" => TextInputAction::Submit,
        "tab" => TextInputAction::Tab,
        "left" => {
            if alt {
                state.move_word_left(shift);
            } else {
                state.move_left(shift);
            }
            TextInputAction::Moved
        }
        "right" => {
            if alt {
                state.move_word_right(shift);
            } else {
                state.move_right(shift);
            }
            TextInputAction::Moved
        }
        "home" => {
            state.move_home(shift);
            TextInputAction::Moved
        }
        "end" => {
            state.move_end(shift);
            TextInputAction::Moved
        }
        "backspace" => {
            if alt {
                state.delete_word_backward();
            } else {
                state.backspace();
            }
            TextInputAction::Changed
        }
        "delete" => {
            state.delete();
            TextInputAction::Changed
        }
        _ => {
            if let Some(ch) = ks.key_char.as_deref() {
                state.insert_str(ch);
                TextInputAction::Changed
            } else {
                TextInputAction::Unhandled
            }
        }
    }
}

/// Render a focused or unfocused single-line input box with caret bar and selection highlight.
#[allow(dead_code)]
pub fn render_text_input(
    state: &TextInputState,
    placeholder: &str,
    pal: Palette,
    focused: bool,
) -> Div {
    let mut box_el = div()
        .px_2()
        .py_1()
        .rounded_md()
        .bg(rgb(pal.bg))
        .border_1()
        .border_color(rgb(if focused { pal.accent } else { pal.border }))
        .text_xs()
        .text_color(rgb(pal.text))
        .flex()
        .flex_row()
        .items_center()
        .overflow_hidden();

    if state.value.is_empty() && !focused {
        return box_el.text_color(rgb(pal.muted)).child(SharedString::from(placeholder.to_string()));
    }

    if !focused {
        return box_el.child(SharedString::from(state.value.clone()));
    }

    if state.value.is_empty() {
        return box_el
            .child(div().w(px(1.5)).h(px(13.)).bg(rgb(pal.accent)))
            .child(
                div()
                    .text_color(rgb(pal.muted))
                    .child(SharedString::from(placeholder.to_string())),
            );
    }

    if let Some((before, sel, after)) = state.split_selection() {
        if !before.is_empty() {
            box_el = box_el.child(SharedString::from(before.to_string()));
        }
        box_el = box_el.child(
            div()
                .bg(rgb(0x2a4a82))
                .text_color(rgb(0xffffff))
                .child(SharedString::from(sel.to_string())),
        );
        if !after.is_empty() {
            box_el = box_el.child(SharedString::from(after.to_string()));
        }
    } else {
        let (before, after) = state.split_caret();
        if !before.is_empty() {
            box_el = box_el.child(SharedString::from(before.to_string()));
        }
        box_el = box_el.child(div().w(px(1.5)).h(px(13.)).bg(rgb(pal.accent)));
        if !after.is_empty() {
            box_el = box_el.child(SharedString::from(after.to_string()));
        }
    }
    box_el
}

fn char_to_byte(s: &str, char_idx: usize) -> usize {
    s.char_indices()
        .nth(char_idx)
        .map(|(i, _)| i)
        .unwrap_or(s.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_unicode_selection_cut_and_word_jumps() {
        let mut input = TextInputState::from_value("مرحبا Hello 🚀");
        input.move_word_left(false);
        assert_eq!(input.split_caret().1, "🚀");

        input.move_home(true);
        let sel = input.selected_text().unwrap();
        assert_eq!(sel, "مرحبا Hello ");

        let cut = input.cut_selection().unwrap();
        assert_eq!(cut, "مرحبا Hello ");
        assert_eq!(input.value, "🚀");

        input.insert_str("Done\n!");
        assert_eq!(input.value, "Done!🚀");

        input.move_end(false);
        input.backspace();
        assert_eq!(input.value, "Done!");
    }

    #[test]
    fn delete_and_select_all_work() {
        let mut input = TextInputState::from_value("abcdef");
        input.move_home(false);
        input.delete();
        assert_eq!(input.value, "bcdef");
        input.select_all();
        assert_eq!(input.selected_text().as_deref(), Some("bcdef"));
        input.insert_str("xyz");
        assert_eq!(input.value, "xyz");
    }
}
