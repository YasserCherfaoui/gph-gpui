use gpui::{div, prelude::*, px, rgb, Div, ScrollHandle};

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

/// Thin right-edge scrollbar indicator driven by a `ScrollHandle`.
/// Returns `None` when the content fits inside the viewport.
pub fn scrollbar_overlay(handle: &ScrollHandle, pal: Palette) -> Option<Div> {
    let max_y = f32::from(handle.max_offset().y);
    if max_y <= 1.0 {
        return None;
    }
    let view_h = f32::from(handle.bounds().size.height);
    if view_h <= 20.0 {
        return None;
    }
    let total_h = view_h + max_y;
    let thumb_h = (view_h * (view_h / total_h)).clamp(24.0, view_h);
    let scroll_y = (-f32::from(handle.offset().y)).clamp(0.0, max_y);
    let ratio = scroll_y / max_y;
    let top = ratio * (view_h - thumb_h);

    Some(
        div()
            .absolute()
            .top_0()
            .right(px(2.))
            .bottom_0()
            .w(px(6.))
            .child(
                div()
                    .mt(px(top))
                    .w(px(4.))
                    .h(px(thumb_h))
                    .rounded_full()
                    .bg(rgb(pal.border))
                    .hover(|s| s.bg(rgb(pal.muted))),
            ),
    )
}
