use gpui::{div, prelude::*, px, rgb, Context, FontWeight, SharedString};

use crate::app::{FocusArea, GrapheneApp, ViewMode};
use crate::editor::is_rtl_line;
use crate::editor_element;
use crate::theme::{Palette, ACCENT, QUOTE_COLOR};

impl GrapheneApp {
    fn editor_col_from_x(&self, x: f32) -> usize {
        // Estimate column from Menlo monospace advance width (~0.60 * font_size)
        let sidebar_w = if self.show_left { 250.0 } else { 0.0 };
        let text_left = 40.0 + sidebar_w + 16.0 + 8.0 + 28.0 + 12.0;
        let rel_x = (x - text_left).max(0.0);
        let char_w = (self.font_size * 0.60).max(6.0);
        (rel_x / char_w).round() as usize
    }

    pub(crate) fn render_editor_pane(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = Palette::from_config(&self.theme_config);
        let is_editing = self.focus_area == FocusArea::Editor;
        let line_count = self.buffer.lines.len();
        let suggestions = if is_editing {
            self.autocomplete_suggestions()
        } else {
            Vec::new()
        };
        let ac_sel = self.ac_selected.min(suggestions.len().saturating_sub(1));

        div()
            .id("editor-scroll")
            .flex_1()
            .h_full()
            .min_h_0()
            .min_w_0()
            .overflow_y_scroll()
            .bg(rgb(pal.bg))
            .p_4()
            .font_family("Menlo")
            .flex()
            .flex_col()
            .gap_0p5()
            .cursor_text()
            .on_mouse_up(
                gpui::MouseButton::Left,
                cx.listener(|this, _, _, _| {
                    this.is_selecting_text = false;
                }),
            )
            .on_mouse_up_out(
                gpui::MouseButton::Left,
                cx.listener(|this, _, _, _| {
                    this.is_selecting_text = false;
                }),
            )
            .when(!suggestions.is_empty(), |el| {
                el.child(
                    div()
                        .mb_2()
                        .p_1()
                        .rounded_md()
                        .bg(rgb(pal.bg_elev))
                        .border_1()
                        .border_color(rgb(pal.accent))
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .child(
                            div()
                                .px_2()
                                .text_xs()
                                .text_color(rgb(pal.muted))
                                .child("Link note (↑/↓ + Enter)"),
                        )
                        .children(suggestions.into_iter().enumerate().map(|(i, (target, title))| {
                            let is_sel = i == ac_sel;
                            let ins = target.clone();
                            div()
                                .id(("ac-item", i))
                                .px_2()
                                .py_0p5()
                                .rounded_sm()
                                .bg(rgb(if is_sel { pal.bg_active } else { pal.bg_elev }))
                                .text_color(rgb(if is_sel { pal.accent } else { pal.text }))
                                .cursor_pointer()
                                .hover(|s| s.bg(rgb(pal.bg_hover)))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.buffer.insert_wiki_link_completion(&ins);
                                    this.ac_selected = 0;
                                    this.mark_edited();
                                    cx.notify();
                                }))
                                .child(SharedString::from(format!("[[{target}]] — {title}")))
                        })),
                )
            })
            .children((0..line_count).map(|row_idx| {
                let line = &self.buffer.lines[row_idx];
                let is_active = is_editing && row_idx == self.buffer.cursor.row;
                let rtl = is_rtl_line(line);
                let line_num = format!("{:>3}", row_idx + 1);
                let color = if line.trim_start().starts_with('#') {
                    pal.accent
                } else if line.trim_start().starts_with('>') {
                    pal.muted
                } else {
                    pal.text
                };

                let row_selection = self.buffer.selection().and_then(|(s, e)| {
                    if row_idx < s.row || row_idx > e.row {
                        return None;
                    }
                    let sc = if row_idx == s.row { s.col } else { 0 };
                    let ec = if row_idx == e.row {
                        e.col
                    } else {
                        self.buffer.line_len(row_idx)
                    };
                    (ec > sc).then_some((sc, ec))
                });
                let cursor_col = is_active.then_some(self.buffer.cursor.col);
                let line_height_px =
                    px((self.font_size * self.theme_config.typography.line_height).max(18.0));
                let mono_family = SharedString::from(
                    if self.theme_config.typography.font_mono.trim().is_empty() {
                        "Menlo".to_string()
                    } else {
                        self.theme_config.typography.font_mono.clone()
                    },
                );

                let is_live_rendered = self.view_mode == ViewMode::LivePreview
                    && !is_active
                    && row_selection.is_none();

                let content_el: gpui::AnyElement = if is_live_rendered {
                    let t = line.trim_start();
                    let hashes = t.bytes().take_while(|&b| b == b'#').count();
                    if (1..=6).contains(&hashes) && t[hashes..].starts_with(' ') {
                        let txt = t[hashes..].trim().to_string();
                        let sz = match hashes {
                            1 => self.font_size * 1.45,
                            2 => self.font_size * 1.25,
                            _ => self.font_size * 1.1,
                        };
                        div()
                            .w_full()
                            .min_w_0()
                            .whitespace_normal()
                            .text_size(px(sz))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(if hashes <= 2 { pal.text } else { pal.accent }))
                            .child(SharedString::from(txt))
                            .into_any_element()
                    } else if let Some(q) = t.strip_prefix("> ") {
                        div()
                            .w_full()
                            .min_w_0()
                            .whitespace_normal()
                            .pl_3()
                            .border_l_2()
                            .border_color(rgb(pal.accent))
                            .text_color(rgb(QUOTE_COLOR))
                            .child(SharedString::from(q.to_string()))
                            .into_any_element()
                    } else if t == "---" || t == "***" {
                        div()
                            .w_full()
                            .h(px(1.))
                            .my_2()
                            .bg(rgb(pal.border))
                            .into_any_element()
                    } else if let Some(rest) = t.strip_prefix("- [x] ").or_else(|| t.strip_prefix("- [X] ")) {
                        div()
                            .w_full()
                            .min_w_0()
                            .whitespace_normal()
                            .text_color(rgb(pal.muted))
                            .child(SharedString::from(format!("☑  {rest}")))
                            .into_any_element()
                    } else if let Some(rest) = t.strip_prefix("- [ ] ") {
                        div()
                            .w_full()
                            .min_w_0()
                            .whitespace_normal()
                            .text_color(rgb(pal.text))
                            .child(SharedString::from(format!("☐  {rest}")))
                            .into_any_element()
                    } else {
                        div()
                            .w_full()
                            .min_w_0()
                            .whitespace_normal()
                            .text_color(rgb(color))
                            .child(SharedString::from(if line.is_empty() {
                                " ".to_string()
                            } else {
                                line.clone()
                            }))
                            .into_any_element()
                    }
                } else {
                    editor_element::EditorLineElement {
                        row: row_idx,
                        text: line.clone(),
                        font_family: mono_family,
                        font_size: px(self.font_size),
                        line_height: line_height_px,
                        text_color: color,
                        selection_color: 0x2a4a82,
                        cursor_color: pal.accent,
                        selection: row_selection,
                        cursor_col,
                        rtl,
                        cache: self.editor_layout_cache.clone(),
                    }
                    .into_any_element()
                };

                div()
                    .id(("ed-line", row_idx))
                    .w_full()
                    .min_w_0()
                    .flex()
                    .flex_row()
                    .items_start()
                    .gap_3()
                    .px_2()
                    .py_0p5()
                    .rounded_sm()
                    .bg(if is_active {
                        rgb(pal.bg_elev)
                    } else {
                        rgb(pal.bg)
                    })
                    .on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                            this.focus_area = FocusArea::Editor;
                            this.is_selecting_text = true;
                            let col = this
                                .editor_layout_cache
                                .col_for_position(row_idx, ev.position)
                                .unwrap_or_else(|| this.editor_col_from_x(f32::from(ev.position.x)));
                            if ev.click_count >= 3 {
                                this.buffer.select_line(row_idx);
                            } else if ev.click_count == 2 {
                                this.buffer.select_word_at(row_idx, col);
                            } else {
                                this.buffer.set_cursor(row_idx, col, ev.modifiers.shift);
                            }
                            cx.notify();
                        }),
                    )
                    .on_mouse_move(cx.listener(move |this, ev: &gpui::MouseMoveEvent, _, cx| {
                        if this.is_selecting_text
                            && ev.pressed_button == Some(gpui::MouseButton::Left)
                        {
                            let col = this
                                .editor_layout_cache
                                .col_for_position(row_idx, ev.position)
                                .unwrap_or_else(|| this.editor_col_from_x(f32::from(ev.position.x)));
                            this.buffer.set_cursor(row_idx, col, true);
                            cx.notify();
                        }
                    }))
                    .child(
                        div()
                            .w(px(28.))
                            .flex_shrink_0()
                            .text_xs()
                            .text_color(if is_active { rgb(ACCENT) } else { rgb(0x4b5263) })
                            .child(SharedString::from(line_num)),
                    )
                    .child(div().flex_1().min_w_0().child(content_el))
            }))
    }

}
