mod app;
mod editor;
mod editor_element;
mod ime;
mod media;
mod menu;
mod modals;
mod preview;
mod syntax;
mod text_input;
mod theme;
mod views;
mod widgets;
mod workspace;

use gpui::{point, prelude::*, px, size, App, Bounds, TitlebarOptions, WindowBounds, WindowOptions};
use gph_core::Index;

use crate::app::GrapheneApp;
use crate::workspace::resolve_startup_vault;

fn main() -> anyhow::Result<()> {
    let vault = resolve_startup_vault()?;

    gpui_platform::application().run(move |cx: &mut App| {
        menu::install_app_menus(cx);
        let bounds = Bounds::centered(None, size(px(1280.), px(820.)), cx);
        let vault_clone = vault.clone();
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(820.), px(540.))),
                titlebar: Some(TitlebarOptions {
                    title: None,
                    appears_transparent: true,
                    traffic_light_position: Some(point(px(12.), px(10.))),
                }),
                ..Default::default()
            },
            move |_, cx| {
                let idx = Index::open_and_sync(&vault_clone)
                    .expect("failed to open Graphene SQLite index");
                cx.new(|cx| GrapheneApp::new(vault_clone, idx, cx))
            },
        )
        .detach();
    });

    Ok(())
}
