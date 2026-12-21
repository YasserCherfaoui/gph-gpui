mod editor;

use std::env;
use std::path::PathBuf;

use editor::EditorBuffer;
use gpui::{
    div, prelude::*, px, rgb, size, App, Bounds, Context, FocusHandle, KeyDownEvent,
    SharedString, Window, WindowBounds, WindowOptions,
};
use gph_core::index::IndexedNote;
use gph_core::{Index, NoteLinks, SearchHit, TagCount, Vault};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FocusArea {
    Editor,
    Search,
    NewNote,
}

struct GrapheneApp {
    vault: Vault,
    index: Index,
    notes: Vec<IndexedNote>,
    tags: Vec<TagCount>,
    active_path: Option<String>,
    buffer: EditorBuffer,
    links: Option<NoteLinks>,
    search_query: String,
    search_hits: Vec<SearchHit>,
    new_note_title: String,
    preview_mode: bool,
    focus_area: FocusArea,
    focus_handle: FocusHandle,
    status: String,
}

impl GrapheneApp {
    fn new(vault: Vault, index: Index, cx: &mut Context<Self>) -> Self {
        let notes = index.list_notes().unwrap_or_default();
        let tags = index.list_tags().unwrap_or_default();
        let mut app = Self {
            vault,
            index,
            notes,
            tags,
            active_path: None,
            buffer: EditorBuffer::default(),
            links: None,
            search_query: String::new(),
            search_hits: Vec::new(),
            new_note_title: String::new(),
            preview_mode: false,
            focus_area: FocusArea::Editor,
            focus_handle: cx.focus_handle(),
            status: "Ready — Cmd/Ctrl+S: save | Cmd/Ctrl+K: search | Cmd/Ctrl+D: daily | Cmd/Ctrl+N: new"
                .to_string(),
        };

        if let Some(first) = app.notes.first().map(|n| n.path.clone()) {
            app.open_note(&first);
        }
        app
    }

    fn reload_metadata(&mut self) {
        if let Err(err) = self.index.sync(&self.vault) {
            self.status = format!("Index sync error: {err}");
            return;
        }
        self.notes = self.index.list_notes().unwrap_or_default();
        self.tags = self.index.list_tags().unwrap_or_default();
        if let Some(path) = self.active_path.clone() {
            self.links = self.index.get_links(&path).ok().flatten();
        }
    }

    fn open_note(&mut self, rel_path: &str) {
        match self.vault.read_note(rel_path) {
            Ok(raw) => {
                self.active_path = Some(rel_path.to_string());
                self.buffer = EditorBuffer::from_markdown(&raw);
                self.links = self.index.get_links(rel_path).ok().flatten();
                self.focus_area = FocusArea::Editor;
                self.status = format!("Opened {rel_path}");
            }
            Err(err) => {
                self.status = format!("Error opening {rel_path}: {err}");
            }
        }
    }

    fn save_active_note(&mut self) {
        let Some(path) = self.active_path.clone() else {
            return;
        };
        let markdown = self.buffer.to_markdown();
        if let Err(err) = self.vault.write_note(&path, &markdown) {
            self.status = format!("Save error: {err}");
            return;
        }
        if let Err(err) = self.index.refresh_note(&self.vault, &path) {
            self.status = format!("Re-index error: {err}");
            return;
        }
        self.buffer.mark_clean();
        self.reload_metadata();
        self.status = format!("Saved {path}");
    }

    fn open_daily_note(&mut self) {
        match self.vault.ensure_daily_note(None) {
            Ok((path, created)) => {
                self.reload_metadata();
                self.open_note(&path);
                self.status = if created {
                    format!("Created daily note {path}")
                } else {
                    format!("Opened daily note {path}")
                };
            }
            Err(err) => {
                self.status = format!("Daily note error: {err}");
            }
        }
    }

    fn create_note_from_input(&mut self) {
        let title = self.new_note_title.trim().to_string();
        if title.is_empty() {
            self.focus_area = FocusArea::Editor;
            return;
        }
        match self.vault.create_note(&title) {
            Ok(path) => {
                self.new_note_title.clear();
                self.reload_metadata();
                self.open_note(&path);
                self.preview_mode = false;
                self.status = format!("Created {path}");
            }
            Err(err) => {
                self.status = format!("Create error: {err}");
                self.focus_area = FocusArea::Editor;
            }
        }
    }

    fn open_wiki_link(&mut self, target: &str) {
        if let Ok(Some(resolved)) = self.index.resolve_note_path(target) {
            self.open_note(&resolved);
            return;
        }
        match self.vault.create_note(target) {
            Ok(path) => {
                self.reload_metadata();
                self.open_note(&path);
            }
            Err(err) => {
                self.status = format!("Cannot open [[{target}]]: {err}");
            }
        }
    }

    fn update_search(&mut self) {
        if self.search_query.trim().is_empty() {
            self.search_hits.clear();
            return;
        }
        match self.index.search(&self.search_query, 25) {
            Ok(hits) => self.search_hits = hits,
            Err(err) => {
                self.search_hits.clear();
                self.status = format!("Search error: {err}");
            }
        }
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let ks = &event.keystroke;
        let cmd_or_ctrl = ks.modifiers.platform || ks.modifiers.control;

        if cmd_or_ctrl {
            match ks.key.as_str() {
                "s" => {
                    self.save_active_note();
                    cx.notify();
                    return;
                }
                "k" => {
                    self.focus_area = FocusArea::Search;
                    cx.notify();
                    return;
                }
                "d" => {
                    self.open_daily_note();
                    cx.notify();
                    return;
                }
                "n" => {
                    self.focus_area = FocusArea::NewNote;
                    self.new_note_title.clear();
                    cx.notify();
                    return;
                }
                _ => {}
            }
        }

        match self.focus_area {
            FocusArea::Search => match ks.key.as_str() {
                "escape" => self.focus_area = FocusArea::Editor,
                "backspace" => {
                    self.search_query.pop();
                    self.update_search();
                }
                "enter" => {
                    if let Some(first) = self.search_hits.first().map(|h| h.path.clone()) {
                        self.open_note(&first);
                    } else {
                        self.focus_area = FocusArea::Editor;
                    }
                }
                _ => {
                    if let Some(ch) = ks.key_char.as_deref() {
                        self.search_query.push_str(ch);
                        self.update_search();
                    }
                }
            },
            FocusArea::NewNote => match ks.key.as_str() {
                "escape" => {
                    self.new_note_title.clear();
                    self.focus_area = FocusArea::Editor;
                }
                "backspace" => {
                    self.new_note_title.pop();
                }
                "enter" => self.create_note_from_input(),
                _ => {
                    if let Some(ch) = ks.key_char.as_deref() {
                        self.new_note_title.push_str(ch);
                    }
                }
            },
            FocusArea::Editor => {
                if self.preview_mode {
                    return;
                }
                match ks.key.as_str() {
                    "left" => self.buffer.move_left(),
                    "right" => self.buffer.move_right(),
                    "up" => self.buffer.move_up(),
                    "down" => self.buffer.move_down(),
                    "home" => self.buffer.move_home(),
                    "end" => self.buffer.move_end(),
                    "enter" => self.buffer.insert_newline(),
                    "backspace" => self.buffer.backspace(),
                    "delete" => self.buffer.delete(),
                    "tab" => self.buffer.insert_str("  "),
                    _ => {
                        if let Some(ch) = ks.key_char.as_deref() {
                            self.buffer.insert_str(ch);
                        }
                    }
                }
            }
        }
        cx.notify();
    }
}

impl Render for GrapheneApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let bg = rgb(0x0f1117);
        let bg_elev = rgb(0x161922);
        let bg_hover = rgb(0x1f2431);
        let border = rgb(0x262c3a);
        let text = rgb(0xe6e9f2);
        let muted = rgb(0x8b93a7);
        let accent = rgb(0x6ea8fe);
        let tag_color = rgb(0xa78bfa);

        let active_path = self.active_path.clone();
        let search_focused = self.focus_area == FocusArea::Search;
        let new_note_focused = self.focus_area == FocusArea::NewNote;

        // Sidebar note list (or search results when query is non-empty)
        let sidebar_items: Vec<(String, String)> = if !self.search_query.trim().is_empty() {
            self.search_hits
                .iter()
                .map(|h| (h.path.clone(), h.title.clone()))
                .collect()
        } else {
            self.notes
                .iter()
                .map(|n| {
                    let label = n.path.split('/').last().unwrap_or(&n.path).to_string();
                    (n.path.clone(), label)
                })
                .collect()
        };

        let backlinks = self
            .links
            .as_ref()
            .map(|l| l.backlinks.clone())
            .unwrap_or_default();
        let outgoing = self
            .links
            .as_ref()
            .map(|l| l.outgoing.clone())
            .unwrap_or_default();

        let note_header = match &self.active_path {
            Some(p) if self.buffer.dirty => format!("{p} ●"),
            Some(p) => p.clone(),
            None => "No note selected".to_string(),
        };

        div()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .flex()
            .flex_row()
            .size_full()
            .bg(bg)
            .text_color(text)
            .text_sm()
            // Left sidebar
            .child(
                div()
                    .w(px(260.))
                    .h_full()
                    .bg(bg_elev)
                    .border_r_1()
                    .border_color(border)
                    .flex()
                    .flex_col()
                    .p_3()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(div().font_weight(gpui::FontWeight::BOLD).child("Graphene"))
                            .child(div().text_xs().text_color(muted).child("gpui")),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                div()
                                    .id("btn-daily")
                                    .px_2()
                                    .py_1()
                                    .rounded_md()
                                    .bg(bg_hover)
                                    .border_1()
                                    .border_color(border)
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.open_daily_note();
                                        cx.notify();
                                    }))
                                    .child("Daily"),
                            )
                            .child(
                                div()
                                    .id("btn-new")
                                    .px_2()
                                    .py_1()
                                    .rounded_md()
                                    .bg(bg_hover)
                                    .border_1()
                                    .border_color(border)
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.focus_area = FocusArea::NewNote;
                                        this.new_note_title.clear();
                                        cx.notify();
                                    }))
                                    .child("+ New"),
                            ),
                    )
                    .child(
                        div()
                            .id("search-input")
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .bg(bg)
                            .border_1()
                            .border_color(if search_focused { accent } else { border })
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.focus_area = FocusArea::Search;
                                cx.notify();
                            }))
                            .child(SharedString::from(if self.search_query.is_empty() {
                                "Search (Cmd/Ctrl+K)...".to_string()
                            } else {
                                self.search_query.clone()
                            })),
                    )
                    .when(new_note_focused, |el| {
                        el.child(
                            div()
                                .px_2()
                                .py_1()
                                .rounded_md()
                                .bg(bg)
                                .border_1()
                                .border_color(accent)
                                .child(SharedString::from(if self.new_note_title.is_empty() {
                                    "New note title (Enter)...".to_string()
                                } else {
                                    self.new_note_title.clone()
                                })),
                        )
                    })
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .mt_2()
                            .child(SharedString::from(if self.search_query.trim().is_empty() {
                                format!("NOTES ({})", sidebar_items.len())
                            } else {
                                format!("RESULTS ({})", sidebar_items.len())
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .overflow_hidden()
                            .flex_1()
                            .children(sidebar_items.into_iter().enumerate().map(|(idx, (path, label))| {
                                let is_active = active_path.as_deref() == Some(path.as_str());
                                let open_path = path.clone();
                                div()
                                    .id(("note-item", idx))
                                    .px_2()
                                    .py_1()
                                    .rounded_md()
                                    .bg(if is_active { rgb(0x1f2d47) } else { bg_elev })
                                    .text_color(if is_active { accent } else { text })
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.open_note(&open_path);
                                        cx.notify();
                                    }))
                                    .child(SharedString::from(label))
                            })),
                    )
                    .when(!self.tags.is_empty(), |el| {
                        el.child(
                            div()
                                .text_xs()
                                .text_color(muted)
                                .child(SharedString::from(format!("TAGS ({})", self.tags.len()))),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap_1()
                                .children(self.tags.iter().take(12).map(|t| {
                                    div()
                                        .text_xs()
                                        .text_color(tag_color)
                                        .child(SharedString::from(format!("#{}({})", t.tag, t.count)))
                                })),
                        )
                    }),
            )
            // Main editor / preview pane
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .px_4()
                            .py_2()
                            .bg(bg_elev)
                            .border_b_1()
                            .border_color(border)
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(SharedString::from(note_header)))
                            .child(
                                div()
                                    .flex()
                                    .gap_2()
                                    .child(
                                        div()
                                            .id("btn-mode")
                                            .px_2()
                                            .py_1()
                                            .rounded_md()
                                            .bg(bg_hover)
                                            .border_1()
                                            .border_color(border)
                                            .cursor_pointer()
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.preview_mode = !this.preview_mode;
                                                cx.notify();
                                            }))
                                            .child(if self.preview_mode { "Edit" } else { "Preview" }),
                                    )
                                    .child(
                                        div()
                                            .id("btn-save")
                                            .px_2()
                                            .py_1()
                                            .rounded_md()
                                            .bg(bg_hover)
                                            .border_1()
                                            .border_color(border)
                                            .cursor_pointer()
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.save_active_note();
                                                cx.notify();
                                            }))
                                            .child("Save"),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .id("editor-body")
                            .flex_1()
                            .p_5()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .overflow_hidden()
                            .cursor_text()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.focus_area = FocusArea::Editor;
                                cx.notify();
                            }))
                            .children(self.buffer.lines.iter().enumerate().map(|(row_idx, line)| {
                                if !self.preview_mode
                                    && self.focus_area == FocusArea::Editor
                                    && row_idx == self.buffer.row
                                {
                                    let (before, after) = self.buffer.split_active_line();
                                    div()
                                        .bg(rgb(0x181d28))
                                        .px_1()
                                        .rounded_sm()
                                        .child(SharedString::from(format!("{before}|{after}")))
                                } else {
                                    let is_heading = line.starts_with('#');
                                    div()
                                        .px_1()
                                        .text_color(if is_heading { accent } else { text })
                                        .child(SharedString::from(if line.is_empty() {
                                            " ".to_string()
                                        } else {
                                            line.clone()
                                        }))
                                }
                            })),
                    )
                    .child(
                        div()
                            .px_3()
                            .py_1()
                            .bg(bg_elev)
                            .border_t_1()
                            .border_color(border)
                            .text_xs()
                            .text_color(muted)
                            .child(SharedString::from(self.status.clone())),
                    ),
            )
            // Right backlinks & outgoing links panel
            .child(
                div()
                    .w(px(220.))
                    .h_full()
                    .bg(bg_elev)
                    .border_l_1()
                    .border_color(border)
                    .flex()
                    .flex_col()
                    .p_3()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .child(SharedString::from(format!("BACKLINKS ({})", backlinks.len()))),
                    )
                    .children(backlinks.into_iter().enumerate().map(|(idx, b)| {
                        let target = b.note_path.clone();
                        div()
                            .id(("backlink", idx))
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.open_note(&target);
                                cx.notify();
                            }))
                            .child(SharedString::from(format!("← {}", b.note_path)))
                    }))
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .mt_2()
                            .child(SharedString::from(format!("OUTGOING ({})", outgoing.len()))),
                    )
                    .children(outgoing.into_iter().enumerate().map(|(idx, o)| {
                        let target = o.target_raw.clone();
                        let color = if o.target_path.is_some() { text } else { muted };
                        div()
                            .id(("outlink", idx))
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .text_color(color)
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.open_wiki_link(&target);
                                cx.notify();
                            }))
                            .child(SharedString::from(format!("→ [[{}]]", o.target_raw)))
                    })),
            )
    }
}

fn resolve_startup_vault() -> anyhow::Result<Vault> {
    if let Some(arg) = env::args().nth(1) {
        let p = PathBuf::from(arg);
        if p.join(".gph").is_dir() {
            return Vault::open(p);
        }
        return Vault::init(p);
    }
    Vault::discover(".").or_else(|_| {
        let fallback = PathBuf::from("graphene-vault");
        Vault::init(fallback)
    })
}

fn main() -> anyhow::Result<()> {
    let vault = resolve_startup_vault()?;

    gpui_platform::application().run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1220.), px(800.)), cx);
        let vault_clone = vault.clone();
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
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
