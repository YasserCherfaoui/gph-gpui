use std::process::Command;

use gpui::{div, prelude::*, px, rgb, ClipboardItem, Context, SharedString};

use crate::app::{ContextMenuState, ContextMenuTarget, FocusArea, GrapheneApp};
use crate::theme::Palette;

impl GrapheneApp {
    pub(crate) fn render_context_menu(
        &self,
        menu: &ContextMenuState,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let target = menu.target.clone();
        let x = menu.x.max(8.0);
        let y = menu.y.max(8.0);

        let item = |id: &'static str, label: &'static str, danger: bool| {
            div()
                .id(id)
                .px_3()
                .py_1()
                .rounded_sm()
                .text_xs()
                .text_color(rgb(if danger { 0xef4444 } else { pal.text }))
                .cursor_pointer()
                .hover(move |s| s.bg(rgb(pal.bg_hover)))
                .child(SharedString::from(label))
        };

        let mut panel = div()
            .id("ctx-menu-panel")
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(184.))
            .p_1()
            .rounded_md()
            .bg(rgb(pal.bg_elev))
            .border_1()
            .border_color(rgb(pal.border))
            .shadow_lg()
            .flex()
            .flex_col()
            .gap_0p5()
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                cx.stop_propagation();
            });

        match target {
            ContextMenuTarget::Note(rel_path) => {
                let p_open = rel_path.clone();
                let p_pin = rel_path.clone();
                let p_ren = rel_path.clone();
                let p_dup = rel_path.clone();
                let p_rev = rel_path.clone();
                let p_del = rel_path;
                panel = panel
                    .child(item("cm-open", "Open", false).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.context_menu = None;
                            this.open_note(&p_open);
                            cx.notify();
                        },
                    )))
                    .child(item("cm-pin", "Pin in Split", false).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.context_menu = None;
                            this.pinned_split_path = Some(p_pin.clone());
                            this.view_mode = crate::app::ViewMode::Split;
                            cx.notify();
                        },
                    )))
                    .child(item("cm-ren", "Rename…", false).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.context_menu = None;
                            this.open_note(&p_ren);
                            this.rename_input = p_ren
                                .rsplit('/')
                                .next()
                                .unwrap_or(&p_ren)
                                .trim_end_matches(".md")
                                .to_string();
                            this.focus_area = FocusArea::RenameNote;
                            cx.notify();
                        },
                    )))
                    .child(item("cm-dup", "Duplicate", false).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.context_menu = None;
                            if let Ok(body) = this.vault.read_note(&p_dup) {
                                let base = p_dup.trim_end_matches(".md");
                                let new_rel = format!("{base}-copy.md");
                                let target_abs = this.vault.root().join(&new_rel);
                                if let Some(parent) = target_abs.parent() {
                                    let _ = std::fs::create_dir_all(parent);
                                }
                                if std::fs::write(&target_abs, body).is_ok() {
                                    this.reload_metadata();
                                    this.open_note(&new_rel);
                                    this.status = format!("Duplicated → {new_rel}");
                                }
                            }
                            cx.notify();
                        },
                    )))
                    .child(item("cm-reveal", "Reveal in Finder", false).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.context_menu = None;
                            let abs = this.vault.root().join(&p_rev);
                            #[cfg(target_os = "macos")]
                            let _ = Command::new("open").arg("-R").arg(&abs).spawn();
                            #[cfg(target_os = "linux")]
                            if let Some(parent) = abs.parent() {
                                let _ = Command::new("xdg-open").arg(parent).spawn();
                            }
                            #[cfg(target_os = "windows")]
                            let _ = Command::new("explorer")
                                .arg(format!("/select,{}", abs.display()))
                                .spawn();
                            cx.notify();
                        },
                    )))
                    .child(div().h(px(1.)).my_0p5().bg(rgb(pal.border)))
                    .child(item("cm-del", "Delete Note", true).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.context_menu = None;
                            this.open_note(&p_del);
                            this.delete_active_note();
                            cx.notify();
                        },
                    )));
            }
            ContextMenuTarget::Tab(rel_path) => {
                let p_close = rel_path.clone();
                let p_others = rel_path.clone();
                let p_pin = rel_path.clone();
                let p_rev = rel_path;
                panel = panel
                    .child(item("cm-tab-close", "Close Tab", false).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.context_menu = None;
                            this.close_tab(&p_close);
                            cx.notify();
                        },
                    )))
                    .child(item("cm-tab-others", "Close Other Tabs", false).on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.context_menu = None;
                            this.open_tabs.retain(|t| t == &p_others);
                            this.open_note(&p_others);
                            this.save_workspace_state();
                            cx.notify();
                        }),
                    ))
                    .child(item("cm-tab-pin", "Pin in Split", false).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.context_menu = None;
                            this.pinned_split_path = Some(p_pin.clone());
                            this.view_mode = crate::app::ViewMode::Split;
                            cx.notify();
                        },
                    )))
                    .child(div().h(px(1.)).my_0p5().bg(rgb(pal.border)))
                    .child(item("cm-tab-reveal", "Reveal in Finder", false).on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.context_menu = None;
                            let abs = this.vault.root().join(&p_rev);
                            #[cfg(target_os = "macos")]
                            let _ = Command::new("open").arg("-R").arg(&abs).spawn();
                            #[cfg(target_os = "linux")]
                            if let Some(parent) = abs.parent() {
                                let _ = Command::new("xdg-open").arg(parent).spawn();
                            }
                            #[cfg(target_os = "windows")]
                            let _ = Command::new("explorer")
                                .arg(format!("/select,{}", abs.display()))
                                .spawn();
                            cx.notify();
                        }),
                    ));
            }
            ContextMenuTarget::Folder(folder) => {
                let f_new = folder.clone();
                let f_tog = folder;
                panel = panel
                    .child(item("cm-fld-new", "New Note in Folder", false).on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.context_menu = None;
                            this.new_note_title = if f_new == "/" {
                                String::new()
                            } else {
                                format!("{f_new}/")
                            };
                            this.focus_area = FocusArea::NewNote;
                            cx.notify();
                        }),
                    ))
                    .child(item("cm-fld-tog", "Expand / Collapse", false).on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.context_menu = None;
                            if !this.collapsed_folders.insert(f_tog.clone()) {
                                this.collapsed_folders.remove(&f_tog);
                            }
                            cx.notify();
                        }),
                    ));
            }
            ContextMenuTarget::Editor => {
                panel = panel
                    .child(item("cm-cut", "Cut", false).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.context_menu = None;
                            if let Some(txt) = this.buffer.cut_selection() {
                                cx.write_to_clipboard(ClipboardItem::new_string(txt));
                                this.mark_edited();
                            }
                            cx.notify();
                        },
                    )))
                    .child(item("cm-copy", "Copy", false).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.context_menu = None;
                            if let Some(txt) = this.buffer.selected_text() {
                                cx.write_to_clipboard(ClipboardItem::new_string(txt));
                            }
                            cx.notify();
                        },
                    )))
                    .child(item("cm-paste", "Paste", false).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.context_menu = None;
                            if let Some(item) = cx.read_from_clipboard() {
                                if let Some(txt) = item.text() {
                                    this.buffer.insert_str(&txt);
                                    this.mark_edited();
                                }
                            }
                            cx.notify();
                        },
                    )))
                    .child(div().h(px(1.)).my_0p5().bg(rgb(pal.border)))
                    .child(item("cm-selall", "Select All", false).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.context_menu = None;
                            this.buffer.select_all();
                            cx.notify();
                        },
                    )))
                    .child(item("cm-find", "Find in Note…", false).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.context_menu = None;
                            this.find_open = true;
                            this.focus_area = FocusArea::FindQuery;
                            cx.notify();
                        },
                    )));
            }
        }

        div()
            .id("ctx-menu-backdrop")
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .bottom_0()
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.context_menu = None;
                    cx.notify();
                }),
            )
            .on_mouse_down(
                gpui::MouseButton::Right,
                cx.listener(|this, _, _, cx| {
                    this.context_menu = None;
                    cx.notify();
                }),
            )
            .child(panel)
    }
}
