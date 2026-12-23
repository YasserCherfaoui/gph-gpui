use std::sync::Arc;

use gpui::{
    div, img, prelude::*, px, rgb, ClipboardItem, Context, FontWeight, Image, ImageFormat,
    SharedString,
};

use crate::app::GrapheneApp;
use crate::theme::{Palette, CODE_BG};

impl GrapheneApp {
    pub(crate) fn render_mermaid_modal(&self, pal: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let modal = self.mermaid_modal.as_ref().expect("checked is_some");
        let border_radius = self.theme_config.typography.border_radius;
        let zoom_pct = (modal.zoom * 100.0).round() as u32;
        let scaled_w = (modal.base_width * modal.zoom).max(40.0);
        let scaled_h = (modal.base_height * modal.zoom).max(40.0);
        let pan_x = modal.pan_x;
        let pan_y = modal.pan_y;
        let show_source = modal.show_source;
        let source_text = modal.source.clone();
        let source_for_copy = modal.source.clone();
        let image = Arc::new(Image::from_bytes(
            ImageFormat::Svg,
            modal.svg_bytes.clone(),
        ));
        let title = modal.title.clone();
        let svg_for_copy = String::from_utf8_lossy(&modal.svg_bytes).to_string();

        let btn_base = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .px_2p5()
                .py_1()
                .rounded_md()
                .bg(rgb(pal.bg))
                .border_1()
                .border_color(rgb(pal.border))
                .text_xs()
                .text_color(rgb(pal.text))
                .cursor_pointer()
                .hover(|s| s.bg(rgb(pal.bg_hover)))
                .child(label)
        };

        // Sibling backdrop behind card so clicking inside the viewer never closes it.
        div()
            .id("mermaid-modal-overlay")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .p_6()
            .child(
                div()
                    .id("mermaid-modal-backdrop")
                    .absolute()
                    .inset_0()
                    .bg(gpui::rgba(0x000000cc))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.mermaid_modal = None;
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .id("mermaid-modal-card")
                    .relative()
                    .w_full()
                    .h_full()
                    .rounded(px(border_radius))
                    .bg(rgb(pal.bg_elev))
                    .border_1()
                    .border_color(rgb(pal.border))
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .on_click(|_, _, cx| cx.stop_propagation())
                    // Toolbar header
                    .child(
                        div()
                            .px_4()
                            .py_2p5()
                            .border_b_1()
                            .border_color(rgb(pal.border))
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_sm()
                                    .text_color(rgb(pal.text))
                                    .child(SharedString::from(title)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap_1p5()
                                    .child(btn_base(
                                        "mermaid-toggle-source",
                                        if show_source { "Diagram" } else { "Source" },
                                    )
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if let Some(m) = this.mermaid_modal.as_mut() {
                                            m.show_source = !m.show_source;
                                            cx.notify();
                                        }
                                    })))
                                    .child(btn_base("mermaid-zoom-out", "−").on_click(cx.listener(
                                        |this, _, _, cx| {
                                            if let Some(m) = this.mermaid_modal.as_mut() {
                                                m.zoom = (m.zoom - 0.25).max(0.25);
                                                cx.notify();
                                            }
                                        },
                                    )))
                                    .child(
                                        div()
                                            .id("mermaid-zoom-reset")
                                            .px_2p5()
                                            .py_1()
                                            .rounded_md()
                                            .bg(rgb(pal.bg))
                                            .border_1()
                                            .border_color(rgb(pal.border))
                                            .text_xs()
                                            .text_color(rgb(pal.accent_bright))
                                            .cursor_pointer()
                                            .hover(|s| s.bg(rgb(pal.bg_hover)))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                if let Some(m) = this.mermaid_modal.as_mut() {
                                                    m.zoom = 1.0;
                                                    m.pan_x = 0.0;
                                                    m.pan_y = 0.0;
                                                    cx.notify();
                                                }
                                            }))
                                            .child(SharedString::from(format!("{zoom_pct}%"))),
                                    )
                                    .child(btn_base("mermaid-zoom-in", "+").on_click(cx.listener(
                                        |this, _, _, cx| {
                                            if let Some(m) = this.mermaid_modal.as_mut() {
                                                m.zoom = (m.zoom + 0.25).min(4.0);
                                                cx.notify();
                                            }
                                        },
                                    )))
                                    .child(btn_base("mermaid-copy-src", "Copy Code").on_click(
                                        cx.listener(move |this, _, _, cx| {
                                            cx.write_to_clipboard(ClipboardItem::new_string(
                                                source_for_copy.clone(),
                                            ));
                                            this.status = "Copied Mermaid source to clipboard"
                                                .to_string();
                                            cx.notify();
                                        }),
                                    ))
                                    .child(btn_base("mermaid-copy-svg", "Copy SVG").on_click(
                                        cx.listener(move |this, _, _, cx| {
                                            cx.write_to_clipboard(ClipboardItem::new_string(
                                                svg_for_copy.clone(),
                                            ));
                                            this.status = "Copied Mermaid SVG to clipboard"
                                                .to_string();
                                            cx.notify();
                                        }),
                                    ))
                                    .child(
                                        div()
                                            .id("mermaid-modal-close")
                                            .ml_2()
                                            .px_2()
                                            .py_1()
                                            .rounded_md()
                                            .text_color(rgb(pal.muted))
                                            .cursor_pointer()
                                            .hover(|s| {
                                                s.bg(rgb(pal.bg_hover)).text_color(rgb(pal.text))
                                            })
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.mermaid_modal = None;
                                                cx.notify();
                                            }))
                                            .child("✕"),
                                    ),
                            ),
                    )
                    // Interactive pan/zoom viewport (or selectable Source view)
                    .child(if show_source {
                        div()
                            .id("mermaid-source-scroll")
                            .flex_1()
                            .min_h_0()
                            .min_w_0()
                            .w_full()
                            .overflow_y_scroll()
                            .bg(rgb(if self.dark_mode { CODE_BG } else { 0xf4f6fa }))
                            .p_6()
                            .font_family("Menlo")
                            .text_sm()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .children(source_text.lines().enumerate().map(|(i, line)| {
                                div()
                                    .flex()
                                    .flex_row()
                                    .gap_4()
                                    .child(
                                        div()
                                            .w(px(28.))
                                            .text_xs()
                                            .text_color(rgb(pal.muted))
                                            .child(SharedString::from(format!("{:>3}", i + 1))),
                                    )
                                    .child(
                                        div()
                                            .text_color(rgb(pal.text))
                                            .child(SharedString::from(if line.is_empty() {
                                                " ".to_string()
                                            } else {
                                                line.to_string()
                                            })),
                                    )
                            }))
                            .into_any_element()
                    } else {
                        div()
                            .id("mermaid-modal-scroll")
                            .flex_1()
                            .min_h_0()
                            .min_w_0()
                            .w_full()
                            .overflow_hidden()
                            .bg(rgb(if self.dark_mode { CODE_BG } else { 0xf4f6fa }))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_grab()
                            .on_scroll(cx.listener(
                                |this, ev: &gpui::ScrollEvent, _, cx| {
                                    if let Some(m) = this.mermaid_modal.as_mut() {
                                        let delta = ev.delta.pixel_delta(px(24.0));
                                        let dy = f32::from(delta.y);
                                        let dx = f32::from(delta.x);
                                        if ev.modifiers.platform || ev.modifiers.control {
                                            let step = if dy > 0.0 { 0.15 } else { -0.15 };
                                            m.zoom = (m.zoom + step).clamp(0.25, 4.0);
                                        } else {
                                            m.pan_x += dx;
                                            m.pan_y += dy;
                                        }
                                        cx.notify();
                                    }
                                },
                            ))
                            .on_mouse_down(
                                gpui::MouseButton::Left,
                                cx.listener(|this, ev: &gpui::MouseDownEvent, _, _| {
                                    if let Some(m) = this.mermaid_modal.as_mut() {
                                        m.is_panning = true;
                                        m.last_pan_pos =
                                            Some((f32::from(ev.position.x), f32::from(ev.position.y)));
                                    }
                                }),
                            )
                            .on_mouse_move(cx.listener(
                                |this, ev: &gpui::MouseMoveEvent, _, cx| {
                                    if let Some(m) = this.mermaid_modal.as_mut() {
                                        if m.is_panning
                                            && ev.pressed_button == Some(gpui::MouseButton::Left)
                                        {
                                            let x = f32::from(ev.position.x);
                                            let y = f32::from(ev.position.y);
                                            if let Some((lx, ly)) = m.last_pan_pos {
                                                m.pan_x += x - lx;
                                                m.pan_y += y - ly;
                                            }
                                            m.last_pan_pos = Some((x, y));
                                            cx.notify();
                                        }
                                    }
                                },
                            ))
                            .on_mouse_up(
                                gpui::MouseButton::Left,
                                cx.listener(|this, _, _, _| {
                                    if let Some(m) = this.mermaid_modal.as_mut() {
                                        m.is_panning = false;
                                        m.last_pan_pos = None;
                                    }
                                }),
                            )
                            .on_mouse_up_out(
                                gpui::MouseButton::Left,
                                cx.listener(|this, _, _, _| {
                                    if let Some(m) = this.mermaid_modal.as_mut() {
                                        m.is_panning = false;
                                        m.last_pan_pos = None;
                                    }
                                }),
                            )
                            .child(
                                img(image)
                                    .relative()
                                    .left(px(pan_x))
                                    .top(px(pan_y))
                                    .w(px(scaled_w))
                                    .h(px(scaled_h))
                                    .flex_shrink_0(),
                            )
                            .into_any_element()
                    })
                    // Footer hint
                    .child(
                        div()
                            .px_4()
                            .py_1p5()
                            .border_t_1()
                            .border_color(rgb(pal.border))
                            .text_xs()
                            .text_color(rgb(pal.muted))
                            .child("Drag or scroll to pan  |  Cmd/Ctrl+Scroll or + / - : zoom  |  0: reset  |  Source: view/copy code  |  Esc: close"),
                    ),
            )
    }

}
