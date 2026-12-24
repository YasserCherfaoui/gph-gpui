use gpui::{div, prelude::*, px, rgb, App, Div, MouseButton, MouseDownEvent, ScrollHandle, Stateful, Window};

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

/// Thin right-edge draggable scrollbar indicator driven by a `ScrollHandle`.
/// Returns `None` when the content fits inside the viewport.
pub fn scrollbar_overlay(
    id: &'static str,
    handle: &ScrollHandle,
    pal: Palette,
    on_mouse_down: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> Option<Stateful<Div>> {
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
            .id(id)
            .absolute()
            .top_0()
            .right(px(2.))
            .bottom_0()
            .w(px(8.))
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, on_mouse_down)
            .child(
                div()
                    .mt(px(top))
                    .ml(px(2.))
                    .w(px(4.))
                    .h(px(thumb_h))
                    .rounded_full()
                    .bg(rgb(pal.border))
                    .hover(|s| s.bg(rgb(pal.muted))),
            ),
    )
}

/// Map a window-space pointer Y coordinate to a `ScrollHandle` vertical offset.
pub fn scroll_handle_to_y(handle: &ScrollHandle, mouse_y: f32) {
    let max_y = f32::from(handle.max_offset().y);
    if max_y <= 1.0 {
        return;
    }
    let b = handle.bounds();
    let origin_y = f32::from(b.origin.y);
    let view_h = f32::from(b.size.height).max(1.0);
    let ratio = ((mouse_y - origin_y) / view_h).clamp(0.0, 1.0);
    handle.set_offset(gpui::point(handle.offset().x, px(-ratio * max_y)));
}
