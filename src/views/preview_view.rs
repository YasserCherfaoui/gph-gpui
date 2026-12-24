use std::collections::HashSet;
use std::sync::Arc;

use gpui::{
    div, img, prelude::*, px, rgb, ClipboardItem, Context, FontWeight, Image, ImageFormat,
    ObjectFit, SharedString,
};
use gph_core::{classify_embed, resolve_embed_path, resolve_transclusion, EmbedKind};

use crate::app::{FocusArea, GrapheneApp, MermaidModalState, PreviewSelection, ScrollDragTarget};
use crate::editor::is_rtl_line;
use crate::editor_element::SelectableTextElement;
use crate::media::{fit_image_size, parse_svg_dims, probe_image_dimensions};
use crate::preview::{self, parse_preview_blocks, InlineSpan, PreviewBlock};
use crate::theme::{
    Palette, ACCENT, BG_ACTIVE, BG_HOVER, BORDER, CODE_BG, MUTED, QUOTE_COLOR, TAG_COLOR, TEXT,
};

impl GrapheneApp {
    pub(crate) fn render_preview_pane(&self, embed_max_w: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = Palette::from_config(&self.theme_config);
        let markdown = self.buffer.to_markdown();
        let blocks = parse_preview_blocks(&markdown);

        div()
            .relative()
            .flex_1()
            .h_full()
            .min_h_0()
            .min_w_0()
            .child(
                div()
                    .id("preview-scroll")
                    .track_scroll(&self.preview_scroll)
                    .size_full()
                    .min_h_0()
                    .min_w_0()
                    .overflow_y_scroll()
                    .bg(rgb(pal.bg))
                    .p_6()
                    .flex()
                    .flex_col()
                    .gap_3()
            .children(blocks.into_iter().enumerate().map(|(idx, block)| match block {
                PreviewBlock::Heading { level, text } => {
                    let rtl = is_rtl_line(&text);
                    let sel = self
                        .preview_selection
                        .as_ref()
                        .filter(|s| s.block_idx == idx)
                        .and_then(|s| s.range());
                    let h_size = match level {
                        1 => self.font_size * 1.6,
                        2 => self.font_size * 1.35,
                        _ => self.font_size * 1.15,
                    };
                    let txt_for_down = text.clone();
                    let txt_for_move = text.clone();
                    let fg = if level <= 2 { pal.text } else { pal.accent };
                    div()
                        .id(("pv-h", idx))
                        .w_full()
                        .min_w_0()
                        .mt_2()
                        .cursor_text()
                        .on_mouse_down(
                            gpui::MouseButton::Left,
                            cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                                this.focus_area = FocusArea::Preview;
                                this.preview_selecting = true;
                                let col = this
                                    .preview_layout_cache
                                    .col_for_position(idx, ev.position)
                                    .unwrap_or(0);
                                this.preview_selection = Some(PreviewSelection {
                                    block_idx: idx,
                                    anchor_col: col,
                                    cursor_col: col,
                                    text: txt_for_down.clone(),
                                });
                                cx.notify();
                            }),
                        )
                        .on_mouse_move(cx.listener(
                            move |this, ev: &gpui::MouseMoveEvent, _, cx| {
                                if this.preview_selecting
                                    && ev.pressed_button == Some(gpui::MouseButton::Left)
                                {
                                    let col = this
                                        .preview_layout_cache
                                        .col_for_position(idx, ev.position)
                                        .unwrap_or(txt_for_move.chars().count());
                                    if let Some(ref mut ps) = this.preview_selection {
                                        if ps.block_idx == idx {
                                            ps.cursor_col = col;
                                            cx.notify();
                                        }
                                    }
                                }
                            },
                        ))
                        .child(SelectableTextElement {
                            key: idx,
                            text,
                            font_family: SharedString::from(
                                if self.theme_config.typography.font_sans.trim().is_empty() {
                                    "Helvetica Neue".to_string()
                                } else {
                                    self.theme_config.typography.font_sans.clone()
                                },
                            ),
                            font_size: px(h_size),
                            line_height: px(h_size * 1.35),
                            text_color: fg,
                            selection_color: 0x2a4a82,
                            selection: sel,
                            rtl,
                            cache: self.preview_layout_cache.clone(),
                        })
                        .into_any_element()
                }
                PreviewBlock::Paragraph { spans } => {
                    let has_interactive = spans.iter().any(|s| {
                        matches!(
                            s,
                            InlineSpan::WikiLink { .. } | InlineSpan::FootnoteRef(_)
                        )
                    });
                    let plain = preview::spans_to_plain(&spans);
                    let rtl = is_rtl_line(&plain);
                    if !has_interactive {
                        let sel = self
                            .preview_selection
                            .as_ref()
                            .filter(|s| s.block_idx == idx)
                            .and_then(|s| s.range());
                        let txt_for_down = plain.clone();
                        let txt_for_move = plain.clone();
                        div()
                            .id(("pv-p", idx))
                            .w_full()
                            .min_w_0()
                            .cursor_text()
                            .on_mouse_down(
                                gpui::MouseButton::Left,
                                cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                                    this.focus_area = FocusArea::Preview;
                                    this.preview_selecting = true;
                                    let col = this
                                        .preview_layout_cache
                                        .col_for_position(idx, ev.position)
                                        .unwrap_or(0);
                                    this.preview_selection = Some(PreviewSelection {
                                        block_idx: idx,
                                        anchor_col: col,
                                        cursor_col: col,
                                        text: txt_for_down.clone(),
                                    });
                                    cx.notify();
                                }),
                            )
                            .on_mouse_move(cx.listener(
                                move |this, ev: &gpui::MouseMoveEvent, _, cx| {
                                    if this.preview_selecting
                                        && ev.pressed_button == Some(gpui::MouseButton::Left)
                                    {
                                        let col = this
                                            .preview_layout_cache
                                            .col_for_position(idx, ev.position)
                                            .unwrap_or(txt_for_move.chars().count());
                                        if let Some(ref mut ps) = this.preview_selection {
                                            if ps.block_idx == idx {
                                                ps.cursor_col = col;
                                                cx.notify();
                                            }
                                        }
                                    }
                                },
                            ))
                            .child(SelectableTextElement {
                                key: idx,
                                text: plain,
                                font_family: SharedString::from(
                                    if self.theme_config.typography.font_sans.trim().is_empty() {
                                        "Helvetica Neue".to_string()
                                    } else {
                                        self.theme_config.typography.font_sans.clone()
                                    },
                                ),
                                font_size: px(self.font_size),
                                line_height: px(
                                    (self.font_size * self.theme_config.typography.line_height)
                                        .max(18.0),
                                ),
                                text_color: pal.text,
                                selection_color: 0x2a4a82,
                                selection: sel,
                                rtl,
                                cache: self.preview_layout_cache.clone(),
                            })
                            .into_any_element()
                    } else {
                        div()
                            .w_full()
                            .min_w_0()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_1()
                            .when(rtl, |d| d.justify_end())
                            .children(render_inline_spans(spans, idx * 1000, cx))
                            .into_any_element()
                    }
                }
                PreviewBlock::CodeBlock { lang, text } => {
                    let highlighted = gph_core::highlight_code(&lang, &text, self.dark_mode);
                    let code_bg = if self.dark_mode { CODE_BG } else { 0xf4f6fa };
                    let border_col = if self.dark_mode { BORDER } else { 0xd5dce8 };
                    let copy_text = text.clone();
                    let header_lang = if lang.is_empty() {
                        "code".to_string()
                    } else {
                        lang
                    };
                    div()
                        .p_3()
                        .rounded_md()
                        .bg(rgb(code_bg))
                        .border_1()
                        .border_color(rgb(border_col))
                        .font_family("Menlo")
                        .text_xs()
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .mb_1()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(MUTED))
                                        .child(SharedString::from(header_lang)),
                                )
                                .child(
                                    div()
                                        .id(("pv-code-copy", idx))
                                        .px_2()
                                        .py_0p5()
                                        .rounded_sm()
                                        .bg(rgb(pal.bg_hover))
                                        .text_xs()
                                        .text_color(rgb(pal.text))
                                        .cursor_pointer()
                                        .hover(|s| s.text_color(rgb(pal.accent)))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            cx.write_to_clipboard(ClipboardItem::new_string(
                                                copy_text.clone(),
                                            ));
                                            this.status = "Copied code block".to_string();
                                            cx.notify();
                                        }))
                                        .child("Copy"),
                                ),
                        )
                        .children(highlighted.into_iter().map(|line_spans| {
                            div()
                                .flex()
                                .flex_row()
                                .flex_wrap()
                                .children(line_spans.into_iter().map(|s| {
                                    div()
                                        .text_color(rgb(s.rgb))
                                        .child(SharedString::from(s.text))
                                }))
                        }))
                        .into_any_element()
                }
                PreviewBlock::Mermaid { source } => {
                    let code_bg = if self.dark_mode { CODE_BG } else { 0xf4f6fa };
                    let border_col = pal.border;
                    match gph_mermaid::parse(&source) {
                        Some(diagram) => {
                            let kind = match &diagram {
                                gph_mermaid::Diagram::Flowchart(fc) => format!(
                                    "flowchart ({} nodes, {} edges)",
                                    fc.nodes.len(),
                                    fc.edges.len()
                                ),
                                gph_mermaid::Diagram::Sequence(s) => format!(
                                    "sequenceDiagram ({} participants, {} messages)",
                                    s.participants.len(),
                                    s.messages.len()
                                ),
                                gph_mermaid::Diagram::State(s) => {
                                    format!("stateDiagram ({} transitions)", s.transitions.len())
                                }
                                gph_mermaid::Diagram::Pie(p) => {
                                    format!("pie ({} slices)", p.slices.len())
                                }
                                gph_mermaid::Diagram::Class(c) => {
                                    format!("classDiagram ({} classes)", c.classes.len())
                                }
                                gph_mermaid::Diagram::Er(e) => {
                                    format!("erDiagram ({} entities)", e.entities.len())
                                }
                                gph_mermaid::Diagram::Gantt(g) => {
                                    format!("gantt ({} tasks)", g.tasks.len())
                                }
                                gph_mermaid::Diagram::GitGraph(gg) => {
                                    format!("gitGraph ({} commits)", gg.commits.len())
                                }
                                gph_mermaid::Diagram::Mindmap(m) => {
                                    format!("mindmap ({} nodes)", m.nodes.len())
                                }
                                gph_mermaid::Diagram::Timeline(tl) => {
                                    format!("timeline ({} periods)", tl.entries.len())
                                }
                                gph_mermaid::Diagram::Journey(j) => {
                                    format!("journey ({} steps)", j.tasks.len())
                                }
                            };
                            let svg_theme = gph_mermaid::SvgTheme {
                                bg: format!("#{code_bg:06x}"),
                                surface: format!("#{:06x}", pal.bg_elev),
                                node_fill: format!("#{:06x}", pal.bg_active),
                                border: format!("#{:06x}", pal.accent),
                                text: format!("#{:06x}", pal.text),
                                accent: format!("#{:06x}", pal.accent_bright),
                                muted: format!("#{:06x}", pal.muted),
                                note_fill: if self.dark_mode {
                                    "#3a3220".to_string()
                                } else {
                                    "#fef9c3".to_string()
                                },
                                note_border: if self.dark_mode {
                                    "#d9a441".to_string()
                                } else {
                                    "#ca8a04".to_string()
                                },
                            };
                            let svg = gph_mermaid::render_svg_themed(&diagram, &svg_theme);
                            let (base_width, base_height) = parse_svg_dims(&svg);
                            let svg_bytes = svg.into_bytes();
                            let image = Arc::new(Image::from_bytes(
                                ImageFormat::Svg,
                                svg_bytes.clone(),
                            ));
                            let modal_title = format!("mermaid · {kind}");
                            let title_for_btn = modal_title.clone();
                            let bytes_for_btn = svg_bytes.clone();
                            let src_for_btn = source.clone();
                            let title_for_img = modal_title.clone();
                            let bytes_for_img = svg_bytes;
                            let src_for_img = source;
                            div()
                                .p_3()
                                .rounded_md()
                                .bg(rgb(code_bg))
                                .border_1()
                                .border_color(rgb(border_col))
                                .flex()
                                .flex_col()
                                .gap_2()
                                .overflow_hidden()
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(rgb(pal.tag))
                                                .child(SharedString::from(modal_title)),
                                        )
                                        .child(
                                            div()
                                                .id(("mermaid-expand", idx))
                                                .px_2()
                                                .py_0p5()
                                                .rounded_sm()
                                                .text_xs()
                                                .bg(rgb(pal.bg_elev))
                                                .border_1()
                                                .border_color(rgb(pal.border))
                                                .text_color(rgb(pal.muted))
                                                .cursor_pointer()
                                                .hover(|s| {
                                                    s.bg(rgb(pal.bg_hover))
                                                        .text_color(rgb(pal.text))
                                                })
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.mermaid_modal = Some(MermaidModalState {
                                                        title: title_for_btn.clone(),
                                                        source: src_for_btn.clone(),
                                                        svg_bytes: bytes_for_btn.clone(),
                                                        base_width,
                                                        base_height,
                                                        zoom: 1.0,
                                                        pan_x: 0.0,
                                                        pan_y: 0.0,
                                                        is_panning: false,
                                                        last_pan_pos: None,
                                                        show_source: false,
                                                    });
                                                    cx.notify();
                                                }))
                                                .child("⤢ Expand"),
                                        ),
                                )
                                .child(
                                    div()
                                        .id(("mermaid-preview", idx))
                                        .w_full()
                                        .overflow_hidden()
                                        .cursor_pointer()
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.mermaid_modal = Some(MermaidModalState {
                                                title: title_for_img.clone(),
                                                source: src_for_img.clone(),
                                                svg_bytes: bytes_for_img.clone(),
                                                base_width,
                                                base_height,
                                                zoom: 1.0,
                                                pan_x: 0.0,
                                                pan_y: 0.0,
                                                is_panning: false,
                                                last_pan_pos: None,
                                                show_source: false,
                                            });
                                            cx.notify();
                                        }))
                                        .child({
                                            let (m_w, m_h) = fit_image_size(
                                                base_width,
                                                base_height,
                                                (embed_max_w - 8.0).max(160.0),
                                            );
                                            img(image)
                                                .w(px(m_w))
                                                .h(px(m_h))
                                                .object_fit(ObjectFit::Contain)
                                        }),
                                )
                                .into_any_element()
                        }
                        None => div()
                            .p_3()
                            .rounded_md()
                            .bg(rgb(code_bg))
                            .border_1()
                            .border_color(rgb(border_col))
                            .font_family("Menlo")
                            .text_xs()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(pal.tag))
                                    .child("mermaid (unsupported diagram syntax — showing source)"),
                            )
                            .child(
                                div()
                                    .text_color(rgb(pal.muted))
                                    .child(SharedString::from(source)),
                            )
                            .into_any_element(),
                    }
                }
                PreviewBlock::BlockQuote { text } => {
                    let rtl = is_rtl_line(&text);
                    div()
                        .pl_3()
                        .py_1()
                        .border_l_2()
                        .border_color(rgb(ACCENT))
                        .text_color(rgb(QUOTE_COLOR))
                        .when(rtl, |d| d.flex().justify_end())
                        .child(SharedString::from(text))
                        .into_any_element()
                }
                PreviewBlock::Callout { kind, title, body } => {
                    let (accent_col, icon) = match kind.as_str() {
                        "TIP" | "HINT" => (0x34d399_u32, "💡"),
                        "WARNING" | "CAUTION" => (0xfbbf24_u32, "⚠"),
                        "IMPORTANT" => (0xa78bfa_u32, "❗"),
                        "DANGER" | "ERROR" | "BUG" => (0xf87171_u32, "🔥"),
                        _ => (0x60a5fa_u32, "ℹ"),
                    };
                    div()
                        .p_3()
                        .rounded_md()
                        .bg(rgb(pal.bg_elev))
                        .border_l_4()
                        .border_color(rgb(accent_col))
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(accent_col))
                                .child(SharedString::from(format!("{icon} {title}"))),
                        )
                        .when(!body.is_empty(), |el| {
                            el.child(
                                div()
                                    .text_sm()
                                    .text_color(rgb(pal.text))
                                    .child(SharedString::from(body)),
                            )
                        })
                        .into_any_element()
                }
                PreviewBlock::MathBlock { expr } => div()
                    .p_3()
                    .rounded_md()
                    .bg(rgb(pal.bg_elev))
                    .border_1()
                    .border_color(rgb(pal.border))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().text_xs().text_color(rgb(pal.tag)).child("math"))
                    .child(
                        div()
                            .font_family("Menlo")
                            .text_sm()
                            .text_color(rgb(pal.text))
                            .child(SharedString::from(expr)),
                    )
                    .into_any_element(),
                PreviewBlock::Table { headers, rows } => div()
                    .w_full()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(pal.border))
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .when(!headers.is_empty(), |el| {
                        el.child(
                            div()
                                .flex()
                                .flex_row()
                                .bg(rgb(pal.bg_elev))
                                .border_b_1()
                                .border_color(rgb(pal.border))
                                .children(headers.into_iter().map(|h| {
                                    div()
                                        .flex_1()
                                        .px_3()
                                        .py_1p5()
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgb(pal.text))
                                        .child(SharedString::from(h))
                                })),
                        )
                    })
                    .children(rows.into_iter().enumerate().map(|(ri, row)| {
                        div()
                            .flex()
                            .flex_row()
                            .bg(rgb(if ri % 2 == 1 {
                                pal.bg_elev
                            } else {
                                pal.bg
                            }))
                            .when(ri > 0, |d| d.border_t_1().border_color(rgb(pal.border)))
                            .children(row.into_iter().map(|cell| {
                                div()
                                    .flex_1()
                                    .px_3()
                                    .py_1p5()
                                    .text_xs()
                                    .text_color(rgb(pal.text))
                                    .child(SharedString::from(cell))
                            }))
                    }))
                    .into_any_element(),
                PreviewBlock::TaskItem {
                    checked,
                    match_text,
                    spans,
                } => {
                    let toggle_text = match_text.clone();
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .pl_2()
                        .child(
                            div()
                                .id(("task-cb", idx))
                                .px_1()
                                .rounded_sm()
                                .text_color(rgb(if checked { 0x34d399 } else { pal.muted }))
                                .cursor_pointer()
                                .hover(|s| s.bg(rgb(pal.bg_hover)))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.toggle_task_checkbox(&toggle_text, checked);
                                    cx.notify();
                                }))
                                .child(if checked { "☑" } else { "☐" }),
                        )
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap_1()
                                .when(checked, |d| d.text_color(rgb(pal.muted)))
                                .children(render_inline_spans(spans, idx * 1000, cx)),
                        )
                        .into_any_element()
                }
                PreviewBlock::Embed {
                    target,
                    heading,
                    alias,
                } => {
                    let active_rel = self.active_path.as_deref().unwrap_or("");
                    let kind = classify_embed(&target);
                    let display = alias.unwrap_or_else(|| match &heading {
                        Some(h) => format!("{target}#{h}"),
                        None => target.clone(),
                    });
                    match kind {
                        EmbedKind::Image => {
                            if let Some(abs) = resolve_embed_path(&self.vault, active_rel, &target)
                            {
                                let (img_w, img_h) = probe_image_dimensions(&abs)
                                    .map(|(w, h)| fit_image_size(w as f32, h as f32, embed_max_w))
                                    .unwrap_or((embed_max_w, embed_max_w * 0.6));
                                div()
                                    .self_start()
                                    .max_w_full()
                                    .p_2()
                                    .rounded_md()
                                    .bg(rgb(pal.bg_elev))
                                    .border_1()
                                    .border_color(rgb(pal.border))
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(
                                        img(abs)
                                            .w(px(img_w))
                                            .h(px(img_h))
                                            .object_fit(ObjectFit::Contain),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(pal.muted))
                                            .child(SharedString::from(display)),
                                    )
                                    .into_any_element()
                            } else {
                                div()
                                    .px_3()
                                    .py_2()
                                    .rounded_md()
                                    .bg(rgb(pal.bg_elev))
                                    .border_1()
                                    .border_color(rgb(pal.border))
                                    .text_xs()
                                    .text_color(rgb(pal.muted))
                                    .child(SharedString::from(format!("Image not found: {target}")))
                                    .into_any_element()
                            }
                        }
                        EmbedKind::Pdf | EmbedKind::Audio => {
                            let badge = if kind == EmbedKind::Pdf { "PDF" } else { "AUDIO" };
                            div()
                                .px_3()
                                .py_2()
                                .rounded_md()
                                .bg(rgb(pal.bg_elev))
                                .border_1()
                                .border_color(rgb(pal.border))
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .text_xs()
                                .child(
                                    div()
                                        .px_1p5()
                                        .py_0p5()
                                        .rounded_sm()
                                        .bg(rgb(pal.bg_active))
                                        .text_color(rgb(pal.accent_bright))
                                        .child(badge),
                                )
                                .child(
                                    div()
                                        .text_color(rgb(pal.text))
                                        .child(SharedString::from(display)),
                                )
                                .into_any_element()
                        }
                        EmbedKind::Note => {
                            let mut visited = HashSet::new();
                            let excerpt = resolve_transclusion(
                                &self.vault,
                                active_rel,
                                &target,
                                heading.as_deref(),
                                &mut visited,
                                4,
                            )
                            .unwrap_or_else(|| format!("Embed not found: {target}"));
                            let open_target = target.clone();
                            div()
                                .id(("embed-note", idx))
                                .p_3()
                                .rounded_md()
                                .bg(rgb(pal.bg_elev))
                                .border_l_2()
                                .border_color(rgb(pal.accent))
                                .flex()
                                .flex_col()
                                .gap_1()
                                .cursor_pointer()
                                .hover(|s| s.bg(rgb(pal.bg_hover)))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.open_wiki_link(&open_target);
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(pal.accent_bright))
                                        .child(SharedString::from(format!("↗ {display}"))),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(pal.text))
                                        .whitespace_normal()
                                        .child(SharedString::from(excerpt)),
                                )
                                .into_any_element()
                        }
                    }
                }
                PreviewBlock::FootnoteDef { label, text } => div()
                    .flex()
                    .flex_row()
                    .gap_2()
                    .text_xs()
                    .text_color(rgb(pal.muted))
                    .border_t_1()
                    .border_color(rgb(pal.border))
                    .pt_1()
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(pal.tag))
                            .child(SharedString::from(format!("[{label}]"))),
                    )
                    .child(SharedString::from(text))
                    .into_any_element(),
                PreviewBlock::ListItem {
                    ordered,
                    index,
                    spans,
                } => {
                    let bullet = if ordered {
                        format!("{index}.")
                    } else {
                        "•".to_string()
                    };
                    div()
                        .flex()
                        .flex_row()
                        .gap_2()
                        .pl_2()
                        .child(div().text_color(rgb(ACCENT)).child(SharedString::from(bullet)))
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap_1()
                                .children(render_inline_spans(spans, idx * 1000, cx)),
                        )
                        .into_any_element()
                }
                PreviewBlock::Rule => div()
                    .h(px(1.))
                    .w_full()
                    .bg(rgb(BORDER))
                    .my_2()
                    .into_any_element(),
            }))
            )
            .when_some(
                crate::widgets::scrollbar_overlay(
                    "sb-preview",
                    &self.preview_scroll,
                    pal,
                    cx.listener(|this, ev: &gpui::MouseDownEvent, _, cx| {
                        this.scroll_drag = Some(ScrollDragTarget::Preview);
                        crate::widgets::scroll_handle_to_y(
                            &this.preview_scroll,
                            f32::from(ev.position.y),
                        );
                        cx.stop_propagation();
                        cx.notify();
                    }),
                ),
                |el, bar| el.child(bar),
            )
    }
}

fn render_inline_spans(
    spans: Vec<InlineSpan>,
    base_id: usize,
    cx: &mut Context<GrapheneApp>,
) -> Vec<gpui::AnyElement> {
    spans
        .into_iter()
        .enumerate()
        .map(|(si, span)| match span {
            InlineSpan::Plain(t) => div()
                .min_w_0()
                .max_w_full()
                .whitespace_normal()
                .text_color(rgb(TEXT))
                .child(SharedString::from(t))
                .into_any_element(),
            InlineSpan::Bold(t) => div()
                .min_w_0()
                .max_w_full()
                .whitespace_normal()
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(TEXT))
                .child(SharedString::from(t))
                .into_any_element(),
            InlineSpan::Italic(t) => div()
                .min_w_0()
                .max_w_full()
                .whitespace_normal()
                .italic()
                .text_color(rgb(TEXT))
                .child(SharedString::from(t))
                .into_any_element(),
            InlineSpan::Strike(t) => div()
                .min_w_0()
                .max_w_full()
                .whitespace_normal()
                .line_through()
                .text_color(rgb(MUTED))
                .child(SharedString::from(t))
                .into_any_element(),
            InlineSpan::Code(t) => div()
                .min_w_0()
                .max_w_full()
                .whitespace_normal()
                .px_1()
                .rounded_sm()
                .bg(rgb(CODE_BG))
                .font_family("Menlo")
                .text_xs()
                .text_color(rgb(TAG_COLOR))
                .child(SharedString::from(t))
                .into_any_element(),
            InlineSpan::FootnoteRef(label) => div()
                .px_1()
                .rounded_sm()
                .bg(rgb(BG_ACTIVE))
                .text_xs()
                .text_color(rgb(TAG_COLOR))
                .child(SharedString::from(format!("[{label}]")))
                .into_any_element(),
            InlineSpan::WikiLink { target, label } => {
                let open_target = target.clone();
                div()
                    .id(("pv-wl", base_id + si))
                    .px_1p5()
                    .rounded_sm()
                    .bg(rgb(BG_ACTIVE))
                    .text_color(rgb(ACCENT))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(BG_HOVER)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open_wiki_link(&open_target);
                        cx.notify();
                    }))
                    .child(SharedString::from(label))
                    .into_any_element()
            }
        })
        .collect()
}

