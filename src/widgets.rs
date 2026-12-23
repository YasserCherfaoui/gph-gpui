use gpui::{div, prelude::*, px, rgb, Div};

use crate::theme::{Palette, ACCENT, BG_ACTIVE, BG_ELEV, BG_HOVER, BORDER, MUTED, TEXT};

pub fn ribbon_btn(id: &'static str, glyph: &'static str, color: u32) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .w(px(28.))
        .h(px(28.))
        .rounded_md()
        .flex()
        .items_center()
        .justify_center()
        .text_color(rgb(color))
        .cursor_pointer()
        .hover(|s| s.bg(rgb(BG_HOVER)))
        .child(glyph)
}

pub fn action_btn(id: &'static str, label: &'static str) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .px_2()
        .py_1()
        .rounded_md()
        .bg(rgb(BG_HOVER))
        .border_1()
        .border_color(rgb(BORDER))
        .text_xs()
        .cursor_pointer()
        .hover(|s| s.border_color(rgb(ACCENT)))
        .child(label)
}

pub fn mode_btn(id: &'static str, label: &'static str, active: bool) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .px_2()
        .py_1()
        .text_xs()
        .bg(rgb(if active { BG_ACTIVE } else { BG_ELEV }))
        .text_color(rgb(if active { ACCENT } else { MUTED }))
        .cursor_pointer()
        .hover(|s| s.text_color(rgb(TEXT)))
        .child(label)
}


/// Reusable modal card container using the active theme palette.
#[allow(dead_code)]
pub fn modal_card(pal: Palette, width_px: f32) -> Div {
    div()
        .w(px(width_px))
        .max_w_full()
        .rounded_lg()
        .bg(rgb(pal.bg_elev))
        .border_1()
        .border_color(rgb(pal.border))
        .shadow_lg()
        .overflow_hidden()
        .flex()
        .flex_col()
}

/// Reusable input field container with focus ring support.
#[allow(dead_code)]
pub fn field_box(pal: Palette, focused: bool) -> Div {
    div()
        .px_2()
        .py_1()
        .rounded_md()
        .bg(rgb(pal.bg))
        .border_1()
        .border_color(rgb(if focused { pal.accent } else { pal.border }))
        .text_xs()
        .text_color(rgb(pal.text))
}
