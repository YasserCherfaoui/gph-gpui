use std::sync::Arc;

use gpui::{
    div, img, prelude::*, px, rgb, Context, FontWeight, Image, ImageFormat, SharedString,
};
use gph_core::render_graph_svg;

use crate::app::GrapheneApp;
use crate::theme::{Palette, CODE_BG};

impl GrapheneApp {
    pub(crate) fn render_graph_modal(&self, pal: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let border_radius = self.theme_config.typography.border_radius;
        let center = if self.graph_local_only {
            self.active_path.as_deref()
        } else {
            None
        };
        let snap = self
            .index
            .graph_snapshot(center, 2, self.graph_include_orphans)
            .unwrap_or(gph_core::GraphSnapshot {
                width: 820.0,
                height: 540.0,
                nodes: Vec::new(),
                edges: Vec::new(),
            });
        let bg_hex = format!("#{:06x}", if self.dark_mode { CODE_BG } else { 0xf4f6fa });
        let node_hex = format!("#{:06x}", pal.accent);
        let active_hex = "#34d399";
        let edge_hex = format!("#{:06x}", pal.muted);
        let text_hex = format!("#{:06x}", pal.text);
        let svg = render_graph_svg(
            &snap,
            &bg_hex,
            &node_hex,
            active_hex,
            &edge_hex,
            &text_hex,
            self.active_path.as_deref(),
        );
        let image = Arc::new(Image::from_bytes(ImageFormat::Svg, svg.into_bytes()));
        let zoom_pct = (self.graph_zoom * 100.0).round() as u32;
        let scaled_w = snap.width * self.graph_zoom;
        let scaled_h = snap.height * self.graph_zoom;
        let pan_x = self.graph_pan_x;
        let pan_y = self.graph_pan_y;

        let pill = |id: &'static str, label: &'static str, active: bool| {
            div()
                .id(id)
                .px_2p5()
                .py_1()
                .rounded_md()
                .bg(rgb(if active { pal.bg_active } else { pal.bg }))
                .border_1()
                .border_color(rgb(if active { pal.accent } else { pal.border }))
                .text_xs()
                .text_color(rgb(if active {
                    pal.accent_bright
                } else {
                    pal.text
                }))
                .cursor_pointer()
                .hover(|s| s.bg(rgb(pal.bg_hover)))
                .child(label)
        };

        div()
            .id("graph-modal-overlay")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .p_6()
            .child(
                div()
                    .id("graph-modal-backdrop")
                    .absolute()
                    .inset_0()
                    .bg(gpui::rgba(0x000000cc))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.show_graph = false;
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .id("graph-modal-card")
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
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_sm()
                                    .text_color(rgb(pal.text))
                                    .child(SharedString::from(format!(
                                        "Graph View · {} nodes, {} edges",
                                        snap.nodes.len(),
                                        snap.edges.len()
                                    ))),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap_1p5()
                                    .child(
                                        pill("graph-global", "Global", !self.graph_local_only)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.graph_local_only = false;
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        pill("graph-local", "Local", self.graph_local_only)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.graph_local_only = true;
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        pill("graph-orphans", "Orphans", self.graph_include_orphans)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.graph_include_orphans =
                                                    !this.graph_include_orphans;
                                                cx.notify();
                                            })),
                                    )
                                    .child(pill("graph-zoom-out", "−", false).on_click(cx.listener(
                                        |this, _, _, cx| {
                                            this.graph_zoom = (this.graph_zoom - 0.25).max(0.25);
                                            cx.notify();
                                        },
                                    )))
                                    .child(
                                        div()
                                            .id("graph-zoom-reset")
                                            .px_2p5()
                                            .py_1()
                                            .rounded_md()
                                            .bg(rgb(pal.bg))
                                            .border_1()
                                            .border_color(rgb(pal.border))
                                            .text_xs()
                                            .text_color(rgb(pal.accent_bright))
                                            .cursor_pointer()
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.graph_zoom = 1.0;
                                                this.graph_pan_x = 0.0;
                                                this.graph_pan_y = 0.0;
                                                cx.notify();
                                            }))
                                            .child(SharedString::from(format!("{zoom_pct}%"))),
                                    )
                                    .child(pill("graph-zoom-in", "+", false).on_click(cx.listener(
                                        |this, _, _, cx| {
                                            this.graph_zoom = (this.graph_zoom + 0.25).min(4.0);
                                            cx.notify();
                                        },
                                    )))
                                    .child(
                                        div()
                                            .id("graph-close")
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
                                                this.show_graph = false;
                                                cx.notify();
                                            }))
                                            .child("✕"),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .id("graph-canvas")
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
                            .on_scroll(cx.listener(|this, ev: &gpui::ScrollEvent, _, cx| {
                                let delta = ev.delta.pixel_delta(px(24.0));
                                if ev.modifiers.platform || ev.modifiers.control {
                                    let step = if f32::from(delta.y) > 0.0 {
                                        0.15
                                    } else {
                                        -0.15
                                    };
                                    this.graph_zoom = (this.graph_zoom + step).clamp(0.25, 4.0);
                                } else {
                                    this.graph_pan_x += f32::from(delta.x);
                                    this.graph_pan_y += f32::from(delta.y);
                                }
                                cx.notify();
                            }))
                            .on_mouse_down(
                                gpui::MouseButton::Left,
                                cx.listener(|this, ev: &gpui::MouseDownEvent, _, _| {
                                    this.graph_panning = true;
                                    this.graph_last_pos =
                                        Some((f32::from(ev.position.x), f32::from(ev.position.y)));
                                }),
                            )
                            .on_mouse_move(cx.listener(|this, ev: &gpui::MouseMoveEvent, _, cx| {
                                if this.graph_panning
                                    && ev.pressed_button == Some(gpui::MouseButton::Left)
                                {
                                    let x = f32::from(ev.position.x);
                                    let y = f32::from(ev.position.y);
                                    if let Some((lx, ly)) = this.graph_last_pos {
                                        this.graph_pan_x += x - lx;
                                        this.graph_pan_y += y - ly;
                                    }
                                    this.graph_last_pos = Some((x, y));
                                    cx.notify();
                                }
                            }))
                            .on_mouse_up(
                                gpui::MouseButton::Left,
                                cx.listener(|this, _, _, _| {
                                    this.graph_panning = false;
                                    this.graph_last_pos = None;
                                }),
                            )
                            .on_mouse_up_out(
                                gpui::MouseButton::Left,
                                cx.listener(|this, _, _, _| {
                                    this.graph_panning = false;
                                    this.graph_last_pos = None;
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
                            ),
                    )
                    .child(
                        div()
                            .px_4()
                            .py_1p5()
                            .border_t_1()
                            .border_color(rgb(pal.border))
                            .text_xs()
                            .text_color(rgb(pal.muted))
                            .child("Drag or scroll to pan  |  Cmd/Ctrl+Scroll to zoom  |  Esc: close"),
                    ),
            )
    }

}
