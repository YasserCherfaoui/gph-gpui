use gpui::{div, prelude::*, px, rgb, Context, FontWeight, SharedString};

use crate::app::{FocusArea, GrapheneApp, ViewMode};
use crate::editor::is_rtl_line;
use crate::editor_element;
use crate::syntax::{build_fenced_code_runs, build_markdown_runs};
use crate::theme::{Palette, ACCENT, QUOTE_COLOR};
use crate::widgets::{action_btn, scrollbar_overlay};

impl GrapheneApp {
    fn editor_col_from_x(&self, x: f32) -> usize {
        // Estimate column from Menlo monospace advance width (~0.60 * font_size)
        let sidebar_w = if self.show_left { self.left_width } else { 0.0 };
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
        let buf_hash = crate::syntax::lines_hash(&self.buffer.lines);
        let code_runs_map = {
            let mut cache = self.syntax_cache.borrow_mut();
            if let Some((h, d, ref map)) = *cache {
                if h == buf_hash && d == self.dark_mode {
                    map.clone()
                } else {
                    let built = build_fenced_code_runs(&self.buffer.lines, self.dark_mode);
                    *cache = Some((buf_hash, self.dark_mode, built.clone()));
                    built
                }
            } else {
                let built = build_fenced_code_runs(&self.buffer.lines, self.dark_mode);
                *cache = Some((buf_hash, self.dark_mode, built.clone()));
                built
            }
        };
        let find_matches = if self.find_open && !self.find_query.is_empty() {
            self.buffer.find_matches(&self.find_query)
        } else {
            Vec::new()
        };
        let active_match = if !find_matches.is_empty() {
            Some(find_matches[self.find_match_idx.min(find_matches.len() - 1)])
        } else {
            None
        };
        let match_color = if self.dark_mode { 0x4b4218 } else { 0xfef08a };
        let active_match_color = if self.dark_mode { 0x856a12 } else { 0xfacc15 };

        div()
            .flex_1()
            .h_full()
            .min_h_0()
            .min_w_0()
            .flex()
            .flex_col()
            .bg(rgb(pal.bg))
            .when(self.find_open, |el| {
                let total = find_matches.len();
                let count_label = if self.find_query.is_empty() {
                    String::new()
                } else if total == 0 {
                    "0/0".to_string()
                } else {
                    format!("{}/{}", self.find_match_idx.min(total - 1) + 1, total)
                };
                el.child(
                    div()
                        .px_3()
                        .py_2()
                        .bg(rgb(pal.bg_elev))
                        .border_b_1()
                        .border_color(rgb(pal.border))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child({
                            let q_state = self.input_state_for(FocusArea::FindQuery, &self.find_query);
                            crate::text_input::render_text_input(
                                &q_state,
                                "Find in note…",
                                pal,
                                self.focus_area == FocusArea::FindQuery,
                            )
                            .id("find-query-box")
                            .w(px(180.))
                            .cursor_text()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.focus_area = FocusArea::FindQuery;
                                cx.notify();
                            }))
                        })
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(pal.muted))
                                .min_w(px(34.))
                                .child(SharedString::from(count_label)),
                        )
                        .child(action_btn("find-prev", "↑").on_click(cx.listener(|this, _, _, cx| {
                            this.jump_to_find_match(-1);
                            cx.notify();
                        })))
                        .child(action_btn("find-next", "↓").on_click(cx.listener(|this, _, _, cx| {
                            this.jump_to_find_match(1);
                            cx.notify();
                        })))
                        .child({
                            let r_state =
                                self.input_state_for(FocusArea::FindReplace, &self.find_replace);
                            crate::text_input::render_text_input(
                                &r_state,
                                "Replace with…",
                                pal,
                                self.focus_area == FocusArea::FindReplace,
                            )
                            .id("find-replace-box")
                            .w(px(150.))
                            .cursor_text()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.focus_area = FocusArea::FindReplace;
                                cx.notify();
                            }))
                        })
                        .child(action_btn("find-rep-one", "Replace").on_click(cx.listener(
                            |this, _, _, cx| {
                                let ms = this.buffer.find_matches(&this.find_query);
                                if let Some(&(row, sc, ec)) = ms.get(this.find_match_idx) {
                                    let repl = this.find_replace.clone();
                                    this.buffer.replace_match(row, sc, ec, &repl);
                                    this.mark_edited();
                                    this.jump_to_find_match(0);
                                    cx.notify();
                                }
                            },
                        )))
                        .child(action_btn("find-rep-all", "All").on_click(cx.listener(
                            |this, _, _, cx| {
                                let q = this.find_query.clone();
                                let repl = this.find_replace.clone();
                                let n = this.buffer.replace_all(&q, &repl);
                                if n > 0 {
                                    this.status = format!("Replaced {n} occurrences");
                                    this.mark_edited();
                                }
                                cx.notify();
                            },
                        )))
                        .child(action_btn("find-close", "×").on_click(cx.listener(
                            |this, _, _, cx| {
                                this.find_open = false;
                                this.focus_area = FocusArea::Editor;
                                cx.notify();
                            },
                        ))),
                )
            })
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .on_drop(cx.listener(|this, paths: &gpui::ExternalPaths, _, cx| {
                        let mut inserted = 0usize;
                        for path in paths.paths() {
                            let ext = path
                                .extension()
                                .and_then(|e| e.to_str())
                                .unwrap_or("")
                                .to_ascii_lowercase();
                            if matches!(
                                ext.as_str(),
                                "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "bmp"
                            ) {
                                if let Ok(bytes) = std::fs::read(path) {
                                    let name = path
                                        .file_name()
                                        .and_then(|n| n.to_str())
                                        .unwrap_or("image.png");
                                    if let Ok(rel) = this.vault.save_attachment(&bytes, name) {
                                        this.buffer.insert_str(&format!("![[{rel}]]\n"));
                                        this.mark_edited();
                                        inserted += 1;
                                    }
                                }
                            }
                        }
                        if inserted > 0 {
                            this.status = format!("Embedded {inserted} dropped image(s)");
                            cx.notify();
                        }
                    }))
                    .on_mouse_down(
                        gpui::MouseButton::Right,
                        cx.listener(|this, ev: &gpui::MouseDownEvent, _, cx| {
                            this.context_menu = Some(crate::app::ContextMenuState {
                                x: f32::from(ev.position.x),
                                y: f32::from(ev.position.y),
                                target: crate::app::ContextMenuTarget::Editor,
                            });
                            cx.notify();
                        }),
                    )
                    .child(
                        div()
                            .id("editor-scroll")
                            .track_scroll(&self.editor_scroll)
                            .size_full()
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
                                .children(suggestions.into_iter().enumerate().map(
                                    |(i, (target, title))| {
                                        let is_sel = i == ac_sel;
                                        let ins = target.clone();
                                        div()
                                            .id(("ac-item", i))
                                            .px_2()
                                            .py_0p5()
                                            .rounded_sm()
                                            .bg(rgb(if is_sel {
                                                pal.bg_active
                                            } else {
                                                pal.bg_elev
                                            }))
                                            .text_color(rgb(if is_sel {
                                                pal.accent
                                            } else {
                                                pal.text
                                            }))
                                            .cursor_pointer()
                                            .hover(|s| s.bg(rgb(pal.bg_hover)))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.buffer.insert_wiki_link_completion(&ins);
                                                this.ac_selected = 0;
                                                this.mark_edited();
                                                cx.notify();
                                            }))
                                            .child(SharedString::from(format!(
                                                "[[{target}]] — {title}"
                                            )))
                                    },
                                )),
                        )
                    })
                    .children((0..line_count).map(|row_idx| {
                        let line = &self.buffer.lines[row_idx];
                        let is_active = is_editing && row_idx == self.buffer.cursor.row;
                        let rtl = is_rtl_line(line);
                        let line_num = format!("{:>3}", row_idx + 1);
                        let color = pal.text;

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
                        let row_matches: Vec<(usize, usize)> = find_matches
                            .iter()
                            .filter(|(r, _, _)| *r == row_idx)
                            .map(|(_, s, e)| (*s, *e))
                            .collect();
                        let row_active_match = active_match.and_then(|(r, s, e)| {
                            (r == row_idx).then_some((s, e))
                        });
                        let cursor_col = is_active.then_some(self.buffer.cursor.col);
                        let line_height_px = px(
                            (self.font_size * self.theme_config.typography.line_height).max(18.0),
                        );
                        let mono_family = SharedString::from(
                            if self.theme_config.typography.font_mono.trim().is_empty() {
                                "Menlo".to_string()
                            } else {
                                self.theme_config.typography.font_mono.clone()
                            },
                        );

                        let is_live_rendered = self.view_mode == ViewMode::LivePreview
                            && !is_active
                            && row_selection.is_none()
                            && row_matches.is_empty();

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
                                    .text_color(rgb(if hashes <= 2 {
                                        pal.text
                                    } else {
                                        pal.accent
                                    }))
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
                            } else if let Some(rest) =
                                t.strip_prefix("- [x] ").or_else(|| t.strip_prefix("- [X] "))
                            {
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
                            } else if let Some(inner) = t
                                .strip_prefix("![[")
                                .and_then(|s| s.strip_suffix("]]"))
                            {
                                let target = inner
                                    .split('|')
                                    .next()
                                    .unwrap_or(inner)
                                    .split('#')
                                    .next()
                                    .unwrap_or(inner)
                                    .trim();
                                let active_rel = self.active_path.as_deref().unwrap_or("");
                                if gph_core::classify_embed(target) == gph_core::EmbedKind::Image {
                                    if let Some(abs) =
                                        gph_core::resolve_embed_path(&self.vault, active_rel, target)
                                    {
                                        let (iw, ih) = crate::media::probe_image_dimensions(&abs)
                                            .map(|(w, h)| {
                                                crate::media::fit_image_size(
                                                    w as f32,
                                                    h as f32,
                                                    360.0,
                                                )
                                            })
                                            .unwrap_or((320.0, 180.0));
                                        div()
                                            .self_start()
                                            .p_1()
                                            .rounded_md()
                                            .bg(rgb(pal.bg_elev))
                                            .border_1()
                                            .border_color(rgb(pal.border))
                                            .child(
                                                gpui::img(abs)
                                                    .w(px(iw))
                                                    .h(px(ih))
                                                    .object_fit(gpui::ObjectFit::Contain),
                                            )
                                            .into_any_element()
                                    } else {
                                        div()
                                            .text_xs()
                                            .text_color(rgb(pal.muted))
                                            .child(SharedString::from(format!(
                                                "Image not found: {target}"
                                            )))
                                            .into_any_element()
                                    }
                                } else {
                                    div()
                                        .text_xs()
                                        .text_color(rgb(pal.accent))
                                        .child(SharedString::from(format!("↗ {target}")))
                                        .into_any_element()
                                }
                            } else {
                                let runs = code_runs_map
                                    .get(&row_idx)
                                    .cloned()
                                    .unwrap_or_else(|| {
                                        build_markdown_runs(line, &pal, self.dark_mode)
                                    });
                                editor_element::EditorLineElement {
                                    row: row_idx,
                                    text: line.clone(),
                                    font_family: mono_family,
                                    font_size: px(self.font_size),
                                    line_height: line_height_px,
                                    text_color: color,
                                    runs,
                                    selection_color: 0x2a4a82,
                                    match_color,
                                    active_match_color,
                                    match_ranges: Vec::new(),
                                    active_match_range: None,
                                    cursor_color: pal.accent,
                                    cursor_visible: false,
                                    selection: None,
                                    cursor_col: None,
                                    rtl,
                                    cache: self.editor_layout_cache.clone(),
                                }
                                .into_any_element()
                            }
                        } else {
                            let runs = code_runs_map
                                .get(&row_idx)
                                .cloned()
                                .unwrap_or_else(|| build_markdown_runs(line, &pal, self.dark_mode));
                            editor_element::EditorLineElement {
                                row: row_idx,
                                text: line.clone(),
                                font_family: mono_family,
                                font_size: px(self.font_size),
                                line_height: line_height_px,
                                text_color: color,
                                runs,
                                selection_color: 0x2a4a82,
                                match_color,
                                active_match_color,
                                match_ranges: row_matches,
                                active_match_range: row_active_match,
                                cursor_color: pal.accent,
                                cursor_visible: self.cursor_visible,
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
                                    this.cursor_visible = true;
                                    this.last_cursor_move = std::time::Instant::now();
                                    let col = this
                                        .editor_layout_cache
                                        .col_for_position(row_idx, ev.position)
                                        .unwrap_or_else(|| {
                                            this.editor_col_from_x(f32::from(ev.position.x))
                                        });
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
                            .on_mouse_move(cx.listener(
                                move |this, ev: &gpui::MouseMoveEvent, _, cx| {
                                    if this.is_selecting_text
                                        && ev.pressed_button == Some(gpui::MouseButton::Left)
                                    {
                                        let col = this
                                            .editor_layout_cache
                                            .col_for_position(row_idx, ev.position)
                                            .unwrap_or_else(|| {
                                                this.editor_col_from_x(f32::from(ev.position.x))
                                            });
                                        this.buffer.set_cursor(row_idx, col, true);
                                        cx.notify();
                                    }
                                },
                            ))
                            .child(
                                div()
                                    .w(px(28.))
                                    .flex_shrink_0()
                                    .text_xs()
                                    .text_color(if is_active {
                                        rgb(ACCENT)
                                    } else {
                                        rgb(0x4b5263)
                                    })
                                    .child(SharedString::from(line_num)),
                            )
                            .child(div().flex_1().min_w_0().child(content_el))
                    })),
                    )
                    .when_some(
                        scrollbar_overlay(
                            "sb-editor",
                            &self.editor_scroll,
                            pal,
                            cx.listener(|this, ev: &gpui::MouseDownEvent, _, cx| {
                                this.scroll_drag = Some(crate::app::ScrollDragTarget::Editor);
                                crate::widgets::scroll_handle_to_y(
                                    &this.editor_scroll,
                                    f32::from(ev.position.y),
                                );
                                cx.stop_propagation();
                                cx.notify();
                            }),
                        ),
                        |el, bar| el.child(bar),
                    ),
            )
    }
}
