use gpui::{div, prelude::*, px, rgb, Context, SharedString};

use crate::app::{FocusArea, GrapheneApp};
use crate::theme::Palette;

impl GrapheneApp {
    pub(crate) fn render_command_palette(&self, pal: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let items = self.command_palette_items();
        let selected = self.palette_selected.min(items.len().saturating_sub(1));
        let query_display = if self.palette_query.is_empty() {
            "Type a command...".to_string()
        } else {
            self.palette_query.clone()
        };

        div()
            .id("palette-overlay")
            .absolute()
            .inset_0()
            .flex()
            .items_start()
            .justify_center()
            .pt(px(90.))
            .child(
                div()
                    .id("palette-backdrop")
                    .absolute()
                    .inset_0()
                    .bg(gpui::rgba(0x00000088))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.focus_area = FocusArea::Editor;
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .id("palette-card")
                    .relative()
                    .w(px(520.))
                    .max_h(px(420.))
                    .rounded(px(self.theme_config.typography.border_radius))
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
                            .py_3()
                            .border_b_1()
                            .border_color(rgb(pal.border))
                            .text_sm()
                            .text_color(rgb(if self.palette_query.is_empty() {
                                pal.muted
                            } else {
                                pal.text
                            }))
                            .child(SharedString::from(format!("⌘ {query_display}"))),
                    )
                    .child(
                        div()
                            .id("palette-list")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .p_2()
                            .flex()
                            .flex_col()
                            .gap_0p5()
                            .children(items.into_iter().enumerate().map(|(i, (id, label, sc))| {
                                let is_sel = i == selected;
                                div()
                                    .id(("pal-item", i))
                                    .px_3()
                                    .py_1p5()
                                    .rounded_md()
                                    .bg(rgb(if is_sel { pal.bg_active } else { pal.bg_elev }))
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .text_sm()
                                    .text_color(rgb(if is_sel {
                                        pal.accent_bright
                                    } else {
                                        pal.text
                                    }))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgb(pal.bg_hover)))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.execute_palette_action(id);
                                        cx.notify();
                                    }))
                                    .child(label)
                                    .when(!sc.is_empty(), |d| {
                                        d.child(
                                            div()
                                                .text_xs()
                                                .text_color(rgb(pal.muted))
                                                .child(sc),
                                        )
                                    })
                            })),
                    ),
            )
    }

}
