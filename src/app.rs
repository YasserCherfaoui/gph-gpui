use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::Path;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use gpui::{
    div, prelude::*, px, rgb, ClipboardItem, Context, FocusHandle, FontWeight, ImageFormat,
    KeyDownEvent, PathPromptOptions, SharedString, Window,
};
use gph_core::index::IndexedNote;
use gph_core::{
    build_tag_tree, extract_headings, linkify_mention, list_templates, load_and_render_template,
    parse_frontmatter_properties, parse_hex_color, remove_frontmatter_property, render_canvas_svg,
    Bookmarks, CanvasFile, Index, MentionHit, NoteLinks, SearchHit, TagCount, ThemeConfig,
    ThemeMode, Vault,
};
use notify::RecommendedWatcher;

use crate::editor::{is_rtl_line, EditorBuffer};
use crate::editor_element;
use crate::media::parse_svg_dims;
use crate::preview::{self, parse_preview_blocks, PreviewBlock};
use crate::theme::{
    ColorToken, Palette, ACCENT, BG, BG_ACTIVE, BG_ELEV, BG_HOVER, BORDER, CODE_BG, MUTED,
    TAG_COLOR, TEXT, WARN,
};
use crate::widgets::{action_btn, mode_btn, ribbon_btn};
use crate::workspace::{save_last_vault_path, spawn_vault_watcher};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FocusArea {
    Editor,
    Preview,
    Search,
    FindQuery,
    FindReplace,
    NewNote,
    RenameNote,
    QuickSwitcher,
    CommandPalette,
    SettingsColor(ColorToken),
    SettingsPresetName,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SortMode {
    Alpha,
    Recent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ViewMode {
    Edit,
    LivePreview,
    Split,
    Preview,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ResizeDrag {
    Left,
    Right,
    Center,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ScrollDragTarget {
    Editor,
    Preview,
    Sidebar,
    Links,
}

#[derive(Debug, Clone)]
pub(crate) enum ContextMenuTarget {
    Note(String),
    Tab(String),
    Folder(String),
    Editor,
}

#[derive(Debug, Clone)]
pub(crate) struct DraggedNote(pub(crate) String);

#[derive(Debug, Clone, Copy)]
pub(crate) struct DraggedTab(pub(crate) usize);

#[derive(Debug, Clone)]
pub(crate) struct ContextMenuState {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) target: ContextMenuTarget,
}

pub(crate) struct MermaidModalState {
    pub(crate) title: String,
    pub(crate) source: String,
    pub(crate) svg_bytes: Vec<u8>,
    pub(crate) base_width: f32,
    pub(crate) base_height: f32,
    pub(crate) zoom: f32,
    pub(crate) pan_x: f32,
    pub(crate) pan_y: f32,
    pub(crate) is_panning: bool,
    pub(crate) last_pan_pos: Option<(f32, f32)>,
    pub(crate) show_source: bool,
}


#[derive(Debug, Clone)]
pub(crate) struct PreviewSelection {
    pub(crate) block_idx: usize,
    pub(crate) anchor_col: usize,
    pub(crate) cursor_col: usize,
    pub(crate) text: String,
}

impl PreviewSelection {
    pub(crate) fn range(&self) -> Option<(usize, usize)> {
        if self.anchor_col == self.cursor_col {
            None
        } else if self.anchor_col < self.cursor_col {
            Some((self.anchor_col, self.cursor_col))
        } else {
            Some((self.cursor_col, self.anchor_col))
        }
    }

    pub(crate) fn selected_text(&self) -> Option<String> {
        let (s, e) = self.range()?;
        let sb = self.text.char_indices().nth(s).map(|(i, _)| i).unwrap_or(self.text.len());
        let eb = self.text.char_indices().nth(e).map(|(i, _)| i).unwrap_or(self.text.len());
        Some(self.text[sb..eb].to_string())
    }
}

pub struct GrapheneApp {
    pub(crate) vault: Vault,
    pub(crate) index: Index,
    pub(crate) _watcher: Option<RecommendedWatcher>,
    pub(crate) watch_rx: Receiver<()>,
    pub(crate) notes: Vec<IndexedNote>,
    pub(crate) tags: Vec<TagCount>,
    pub(crate) bookmarks: Bookmarks,
    pub(crate) collapsed_folders: HashSet<String>,
    pub(crate) active_path: Option<String>,
    pub(crate) pinned_split_path: Option<String>,
    pub(crate) open_tabs: Vec<String>,
    pub(crate) history_back: Vec<String>,
    pub(crate) history_forward: Vec<String>,
    pub(crate) palette_query: String,
    pub(crate) palette_selected: usize,
    pub(crate) buffer: EditorBuffer,
    pub(crate) links: Option<NoteLinks>,
    pub(crate) mentions: Vec<MentionHit>,
    pub(crate) search_query: String,
    pub(crate) search_hits: Vec<SearchHit>,
    pub(crate) search_selected: usize,
    pub(crate) new_note_title: String,
    pub(crate) rename_input: String,
    pub(crate) switcher_query: String,
    pub(crate) switcher_selected: usize,
    pub(crate) sort_mode: SortMode,
    pub(crate) theme_config: ThemeConfig,
    pub(crate) ai_config: gph_core::ai::AiConfig,
    pub(crate) ai_proofread_edits: Vec<gph_core::ai::writing::ProofreadEdit>,
    pub(crate) ai_verify_result: Option<gph_core::ai::verify::VerifyResult>,
    pub(crate) ai_digest_output: Option<String>,
    pub(crate) ai_verify_on_save: bool,
    pub(crate) show_settings: bool,
    pub(crate) show_graph: bool,
    pub(crate) graph_local_only: bool,
    pub(crate) graph_include_orphans: bool,
    pub(crate) graph_zoom: f32,
    pub(crate) graph_pan_x: f32,
    pub(crate) graph_pan_y: f32,
    pub(crate) graph_panning: bool,
    pub(crate) graph_last_pos: Option<(f32, f32)>,
    pub(crate) mermaid_modal: Option<MermaidModalState>,
    pub(crate) settings_color_input: String,
    pub(crate) new_preset_name: String,
    pub(crate) dark_mode: bool,
    pub(crate) show_left: bool,
    pub(crate) show_right: bool,
    pub(crate) left_width: f32,
    pub(crate) right_width: f32,
    pub(crate) split_ratio: f32,
    pub(crate) resize_drag: Option<ResizeDrag>,
    pub(crate) scroll_drag: Option<ScrollDragTarget>,
    pub(crate) context_menu: Option<ContextMenuState>,
    pub(crate) font_size: f32,
    pub(crate) confirm_delete: bool,
    pub(crate) is_selecting_text: bool,
    pub(crate) ime_marked_range: Option<std::ops::Range<usize>>,
    pub(crate) editor_layout_cache: editor_element::EditorLayoutCache,
    pub(crate) preview_layout_cache: editor_element::EditorLayoutCache,
    pub(crate) syntax_cache: std::cell::RefCell<
        Option<(u64, bool, std::collections::HashMap<usize, Vec<(std::ops::Range<usize>, u32)>>)>,
    >,
    pub(crate) preview_selection: Option<PreviewSelection>,
    pub(crate) preview_selecting: bool,
    pub(crate) editor_scroll: gpui::ScrollHandle,
    pub(crate) preview_scroll: gpui::ScrollHandle,
    pub(crate) sidebar_scroll: gpui::ScrollHandle,
    pub(crate) links_scroll: gpui::ScrollHandle,
    pub(crate) cursor_visible: bool,
    pub(crate) cursor_blink_ticks: u8,
    pub(crate) last_cursor_move: Instant,
    pub(crate) find_open: bool,
    pub(crate) find_query: String,
    pub(crate) find_replace: String,
    pub(crate) find_match_idx: usize,
    pub(crate) input_focus: Option<FocusArea>,
    pub(crate) input_cursor: usize,
    pub(crate) input_anchor: Option<usize>,
    pub(crate) ac_selected: usize,
    pub(crate) last_edit_at: Option<Instant>,
    pub(crate) view_mode: ViewMode,
    pub(crate) focus_area: FocusArea,
    pub(crate) focus_handle: FocusHandle,
    pub(crate) status: String,
}


impl GrapheneApp {
    pub(crate) fn new(vault: Vault, index: Index, cx: &mut Context<Self>) -> Self {
        let notes = index.list_notes().unwrap_or_default();
        let tags = index.list_tags().unwrap_or_default();
        let theme_config = ThemeConfig::load_for_vault(vault.root());
        let bookmarks = Bookmarks::load_for_vault(vault.root());
        let dark_mode = theme_config.mode == ThemeMode::Dark;
        let font_size = theme_config.typography.font_size.clamp(11.0, 24.0);
        let (watcher, watch_rx) = spawn_vault_watcher(vault.root());
        let mut app = Self {
            vault,
            index,
            _watcher: watcher,
            watch_rx,
            notes,
            tags,
            bookmarks,
            collapsed_folders: HashSet::new(),
            active_path: None,
            pinned_split_path: None,
            open_tabs: Vec::new(),
            history_back: Vec::new(),
            history_forward: Vec::new(),
            palette_query: String::new(),
            palette_selected: 0,
            buffer: EditorBuffer::default(),
            links: None,
            mentions: Vec::new(),
            search_query: String::new(),
            search_hits: Vec::new(),
            search_selected: 0,
            new_note_title: String::new(),
            rename_input: String::new(),
            switcher_query: String::new(),
            switcher_selected: 0,
            sort_mode: SortMode::Alpha,
            theme_config,
            ai_config: gph_core::ai::AiConfig::load_global(),
            ai_proofread_edits: Vec::new(),
            ai_verify_result: None,
            ai_digest_output: None,
            ai_verify_on_save: false,
            show_settings: false,
            show_graph: false,
            graph_local_only: false,
            graph_include_orphans: true,
            graph_zoom: 1.0,
            graph_pan_x: 0.0,
            graph_pan_y: 0.0,
            graph_panning: false,
            graph_last_pos: None,
            mermaid_modal: None,
            settings_color_input: String::new(),
            new_preset_name: String::new(),
            dark_mode,
            show_left: true,
            show_right: true,
            left_width: 250.0,
            right_width: 230.0,
            split_ratio: 0.5,
            resize_drag: None,
            scroll_drag: None,
            context_menu: None,
            font_size,
            confirm_delete: false,
            is_selecting_text: false,
            ime_marked_range: None,
            editor_layout_cache: editor_element::EditorLayoutCache::new(),
            preview_layout_cache: editor_element::EditorLayoutCache::new(),
            syntax_cache: std::cell::RefCell::new(None),
            preview_selection: None,
            preview_selecting: false,
            editor_scroll: gpui::ScrollHandle::new(),
            preview_scroll: gpui::ScrollHandle::new(),
            sidebar_scroll: gpui::ScrollHandle::new(),
            links_scroll: gpui::ScrollHandle::new(),
            cursor_visible: true,
            cursor_blink_ticks: 0,
            last_cursor_move: Instant::now(),
            find_open: false,
            find_query: String::new(),
            find_replace: String::new(),
            find_match_idx: 0,
            input_focus: None,
            input_cursor: 0,
            input_anchor: None,
            ac_selected: 0,
            last_edit_at: None,
            view_mode: ViewMode::Split,
            focus_area: FocusArea::Editor,
            focus_handle: cx.focus_handle(),
            status: "Cmd+S: save  |  Cmd+K: search  |  Cmd+D: daily  |  Cmd+N: new  |  Cmd+Z: undo"
                .to_string(),
        };

        if let Some(first) = app.notes.first().map(|n| n.path.clone()) {
            app.open_note(&first);
        }

        // Poll file-watcher events & debounced auto-save without blocking the UI thread.
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(250))
                .await;
            let ok = this
                .update(cx, |app, cx| {
                    let mut dirty_ui = false;
                    let mut changed = false;
                    while app.watch_rx.try_recv().is_ok() {
                        changed = true;
                    }
                    if changed {
                        app.reload_metadata();
                        dirty_ui = true;
                    }
                    if app.buffer.dirty {
                        if let Some(at) = app.last_edit_at {
                            if at.elapsed() >= Duration::from_millis(700) {
                                app.save_active_note();
                                dirty_ui = true;
                            }
                        }
                    }
                    // Subtle blinking cursor (~500ms period), paused briefly while typing/moving.
                    if app.focus_area == FocusArea::Editor && app.view_mode != ViewMode::Preview {
                        if app.last_cursor_move.elapsed() < Duration::from_millis(450) {
                            if !app.cursor_visible {
                                app.cursor_visible = true;
                                app.cursor_blink_ticks = 0;
                                dirty_ui = true;
                            }
                        } else {
                            app.cursor_blink_ticks = app.cursor_blink_ticks.wrapping_add(1);
                            if app.cursor_blink_ticks % 2 == 0 {
                                app.cursor_visible = !app.cursor_visible;
                                dirty_ui = true;
                            }
                        }
                    } else if !app.cursor_visible {
                        app.cursor_visible = true;
                        dirty_ui = true;
                    }
                    if dirty_ui {
                        cx.notify();
                    }
                })
                .is_ok();
            if !ok {
                break;
            }
        })
        .detach();

        app
    }

    pub(crate) fn apply_theme_preset(&mut self, preset: &str) {
        match ThemeConfig::load_preset(self.vault.root(), preset) {
            Ok(cfg) => {
                self.dark_mode = cfg.mode == ThemeMode::Dark;
                self.font_size = cfg.typography.font_size.clamp(11.0, 24.0);
                let target = ThemeConfig::vault_theme_path(self.vault.root());
                match cfg.save_to(&target) {
                    Ok(()) => self.status = format!("Applied preset '{}' -> .gph/theme.toml", cfg.name),
                    Err(err) => self.status = format!("Theme save error: {err}"),
                }
                self.theme_config = cfg;
            }
            Err(err) => self.status = format!("Theme error: {err}"),
        }
    }

    pub(crate) fn save_new_preset(&mut self) {
        let name = self.new_preset_name.trim().to_string();
        if name.is_empty() {
            return;
        }
        self.theme_config.mode = if self.dark_mode {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        };
        self.theme_config.typography.font_size = self.font_size;
        match self.theme_config.save_as_preset(self.vault.root(), &name) {
            Ok(path) => {
                self.theme_config.name = name.clone();
                self.new_preset_name.clear();
                self.focus_area = FocusArea::Editor;
                self.status = format!("Saved preset '{name}' to {}", path.display());
            }
            Err(err) => self.status = format!("Preset save error: {err}"),
        }
    }

    pub(crate) fn save_current_theme(&mut self) {
        self.theme_config.mode = if self.dark_mode {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        };
        self.theme_config.typography.font_size = self.font_size;
        let target = ThemeConfig::vault_theme_path(self.vault.root());
        match self.theme_config.save_to(&target) {
            Ok(()) => self.status = format!("Saved theme to {}", target.display()),
            Err(err) => self.status = format!("Theme save error: {err}"),
        }
    }

    pub(crate) fn reload_metadata(&mut self) {
        if let Err(err) = self.index.sync(&self.vault) {
            self.status = format!("Index sync error: {err}");
            return;
        }
        self.notes = self.index.list_notes().unwrap_or_default();
        self.tags = self.index.list_tags().unwrap_or_default();
        if let Some(path) = self.active_path.clone() {
            self.links = self.index.get_links(&path).ok().flatten();
            self.mentions = self
                .index
                .unlinked_mentions(&self.vault, &path)
                .unwrap_or_default();
        }
    }

    fn flush_if_dirty(&mut self) {
        if self.buffer.dirty && self.active_path.is_some() {
            self.save_active_note();
        }
    }

    fn switch_vault_dialog(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(SharedString::from("Open Vault")),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(folder) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update(cx, |app, cx| {
                app.open_vault_path(&folder);
                cx.notify();
            });
        })
        .detach();
    }

    fn open_vault_path(&mut self, folder: &Path) {
        let vault_res = if folder.join(".gph").is_dir() {
            Vault::open(folder)
        } else {
            Vault::init(folder)
        };
        let vault = match vault_res {
            Ok(v) => v,
            Err(err) => {
                self.status = format!("Vault error: {err}");
                return;
            }
        };
        let index = match Index::open_and_sync(&vault) {
            Ok(i) => i,
            Err(err) => {
                self.status = format!("Index error: {err}");
                return;
            }
        };
        save_last_vault_path(vault.root());
        self.flush_if_dirty();
        let (watcher, watch_rx) = spawn_vault_watcher(vault.root());
        self._watcher = watcher;
        self.watch_rx = watch_rx;
        self.vault = vault;
        self.index = index;
        self.theme_config = ThemeConfig::load_for_vault(self.vault.root());
        self.bookmarks = Bookmarks::load_for_vault(self.vault.root());
        self.dark_mode = self.theme_config.mode == ThemeMode::Dark;
        self.font_size = self.theme_config.typography.font_size.clamp(11.0, 24.0);
        self.collapsed_folders.clear();
        self.search_query.clear();
        self.search_hits.clear();
        self.active_path = None;
        self.open_tabs.clear();
        self.history_back.clear();
        self.history_forward.clear();
        self.confirm_delete = false;
        self.links = None;
        self.mentions.clear();
        self.buffer = EditorBuffer::default();
        self.reload_metadata();
        self.restore_workspace_state();
        if self.active_path.is_none() {
            if let Some(first) = self.notes.first().map(|n| n.path.clone()) {
                self.open_note(&first);
            }
        }
        self.status = format!(
            "Opened vault {} ({} notes)",
            self.vault.root().display(),
            self.notes.len()
        );
    }

    pub(crate) fn open_note(&mut self, rel_path: &str) {
        self.open_note_with_history(rel_path, true);
    }

    pub(crate) fn open_note_with_history(&mut self, rel_path: &str, record_history: bool) {
        let prev = self.active_path.clone();
        if prev.as_deref() != Some(rel_path) {
            self.flush_if_dirty();
        }
        match self.vault.read_note(rel_path) {
            Ok(raw) => {
                if record_history {
                    if let Some(p) = prev {
                        if p != rel_path {
                            self.history_back.push(p);
                            if self.history_back.len() > 50 {
                                self.history_back.remove(0);
                            }
                            self.history_forward.clear();
                        }
                    }
                }
                if !self.open_tabs.iter().any(|t| t == rel_path) {
                    self.open_tabs.push(rel_path.to_string());
                }
                self.active_path = Some(rel_path.to_string());
                self.buffer = EditorBuffer::from_markdown(&raw);
                self.editor_layout_cache.0.borrow_mut().clear();
                self.links = self.index.get_links(rel_path).ok().flatten();
                self.mentions = self
                    .index
                    .unlinked_mentions(&self.vault, rel_path)
                    .unwrap_or_default();
                self.confirm_delete = false;
                self.focus_area = FocusArea::Editor;
                self.save_workspace_state();
                self.status = format!("Opened {rel_path}");
            }
            Err(err) => {
                self.status = format!("Error opening {rel_path}: {err}");
            }
        }
    }

    pub(crate) fn close_tab(&mut self, rel_path: &str) {
        if self.active_path.as_deref() == Some(rel_path) {
            self.flush_if_dirty();
        }
        if let Some(pos) = self.open_tabs.iter().position(|t| t == rel_path) {
            self.open_tabs.remove(pos);
            if self.active_path.as_deref() == Some(rel_path) {
                let next = if pos > 0 {
                    self.open_tabs.get(pos - 1).cloned()
                } else {
                    self.open_tabs.first().cloned()
                };
                if let Some(n) = next {
                    self.open_note_with_history(&n, false);
                } else {
                    self.active_path = None;
                    self.buffer = EditorBuffer::default();
                    self.links = None;
                    self.mentions.clear();
                    self.save_workspace_state();
                }
            } else {
                self.save_workspace_state();
            }
        }
    }

    fn navigate_back(&mut self) {
        let Some(prev) = self.history_back.pop() else {
            return;
        };
        if let Some(cur) = self.active_path.clone() {
            self.history_forward.push(cur);
        }
        self.open_note_with_history(&prev, false);
    }

    fn navigate_forward(&mut self) {
        let Some(next) = self.history_forward.pop() else {
            return;
        };
        if let Some(cur) = self.active_path.clone() {
            self.history_back.push(cur);
        }
        self.open_note_with_history(&next, false);
    }

    pub(crate) fn save_workspace_state(&self) {
        let path = self.vault.meta_dir().join("workspace.json");
        let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
        let tabs: Vec<String> = self
            .open_tabs
            .iter()
            .map(|t| format!("\"{}\"", esc(t)))
            .collect();
        let active = match &self.active_path {
            Some(a) => format!("\"{}\"", esc(a)),
            None => "null".to_string(),
        };
        let json = format!(
            "{{\n  \"open_tabs\": [{}],\n  \"active_path\": {active},\n  \"show_left\": {},\n  \"show_right\": {},\n  \"left_width\": {:.0},\n  \"right_width\": {:.0},\n  \"split_ratio\": {:.3}\n}}\n",
            tabs.join(", "),
            self.show_left,
            self.show_right,
            self.left_width,
            self.right_width,
            self.split_ratio
        );
        let _ = fs::write(path, json);
    }

    fn restore_workspace_state(&mut self) {
        let path = self.vault.meta_dir().join("workspace.json");
        let Ok(raw) = fs::read_to_string(path) else {
            return;
        };
        if raw.contains("\"show_left\": false") {
            self.show_left = false;
        }
        if raw.contains("\"show_right\": false") {
            self.show_right = false;
        }
        if let Some(lw) = parse_json_number(&raw, "\"left_width\": ") {
            self.left_width = lw.clamp(170.0, 440.0);
        }
        if let Some(rw) = parse_json_number(&raw, "\"right_width\": ") {
            self.right_width = rw.clamp(170.0, 420.0);
        }
        if let Some(sr) = parse_json_number(&raw, "\"split_ratio\": ") {
            self.split_ratio = sr.clamp(0.25, 0.75);
        }
        if let Some(start) = raw.find("\"open_tabs\": [") {
            let rest = &raw[start + 14..];
            if let Some(end) = rest.find(']') {
                for tok in rest[..end].split(',') {
                    let clean = tok.trim().trim_matches('"');
                    if !clean.is_empty() && self.notes.iter().any(|n| n.path == clean) {
                        if !self.open_tabs.iter().any(|t| t == clean) {
                            self.open_tabs.push(clean.to_string());
                        }
                    }
                }
            }
        }
        if let Some(start) = raw.find("\"active_path\": \"") {
            let rest = &raw[start + 16..];
            if let Some(end) = rest.find('"') {
                let target = rest[..end].to_string();
                if self.notes.iter().any(|n| n.path == target) {
                    self.open_note_with_history(&target, false);
                }
            }
        }
    }

    pub(crate) fn command_palette_items(&self) -> Vec<(&'static str, &'static str, &'static str)> {
        let all: &[(&str, &str, &str)] = &[
            ("new", "New Note", "Cmd+N"),
            ("daily", "Open Daily Note", "Cmd+D"),
            ("save", "Save Active Note", "Cmd+S"),
            ("export-html", "Export Note as HTML", ""),
            ("close-tab", "Close Active Tab", "Cmd+W"),
            ("back", "Navigate Back", "Cmd+["),
            ("forward", "Navigate Forward", "Cmd+]"),
            ("search", "Search Vault", "Cmd+K"),
            ("switcher", "Quick Switcher", "Cmd+O"),
            ("graph", "Toggle Graph View", ""),
            ("ai-proofread", "AI: Proofread Active Note", ""),
            ("settings", "Appearance & Theme Settings", ""),
            ("theme", "Toggle Dark / Light Mode", ""),
            ("left", "Toggle Left Sidebar", ""),
            ("right", "Toggle Right Panel", ""),
            ("edit", "Switch to Edit Mode", ""),
            ("live", "Switch to Live Preview Mode", ""),
            ("split", "Switch to Split Mode", ""),
            ("preview", "Switch to Preview Mode", ""),
            ("pin-split", "Pin Active Note to Right Split", ""),
            ("unpin-split", "Close Right Split Note", ""),
        ];
        let q = self.palette_query.trim().to_lowercase();
        all.iter()
            .copied()
            .filter(|(_, label, _)| q.is_empty() || label.to_lowercase().contains(&q))
            .collect()
    }

    pub(crate) fn execute_palette_action(&mut self, id: &str) {
        self.focus_area = FocusArea::Editor;
        match id {
            "new" => {
                self.new_note_title.clear();
                self.focus_area = FocusArea::NewNote;
            }
            "daily" => self.open_daily_note(),
            "save" => self.save_active_note(),
            "export-html" => {
                self.status = "Use File → Export Note as HTML… to choose destination".to_string();
            }
            "close-tab" => {
                if let Some(p) = self.active_path.clone() {
                    self.close_tab(&p);
                }
            }
            "back" => self.navigate_back(),
            "forward" => self.navigate_forward(),
            "search" => self.focus_area = FocusArea::Search,
            "switcher" => {
                self.switcher_query.clear();
                self.switcher_selected = 0;
                self.focus_area = FocusArea::QuickSwitcher;
            }
            "graph" => self.show_graph = !self.show_graph,
            "ai-proofread" => {
                self.status = "Use AI Proofread from Command Palette".to_string();
            }
            "settings" => self.show_settings = !self.show_settings,
            "theme" => {
                self.dark_mode = !self.dark_mode;
                self.theme_config.mode = if self.dark_mode {
                    ThemeMode::Dark
                } else {
                    ThemeMode::Light
                };
                let _ = self
                    .theme_config
                    .save_to(&ThemeConfig::vault_theme_path(self.vault.root()));
            }
            "left" => {
                self.show_left = !self.show_left;
                self.save_workspace_state();
            }
            "right" => {
                self.show_right = !self.show_right;
                self.save_workspace_state();
            }
            "edit" => self.view_mode = ViewMode::Edit,
            "live" => self.view_mode = ViewMode::LivePreview,
            "split" => self.view_mode = ViewMode::Split,
            "preview" => self.view_mode = ViewMode::Preview,
            "pin-split" => {
                if self.active_path.is_some() {
                    self.pinned_split_path = self.active_path.clone();
                    self.view_mode = ViewMode::Split;
                }
            }
            "unpin-split" => {
                self.pinned_split_path = None;
            }
            _ => {}
        }
    }

    pub(crate) fn run_ai_digest(&mut self, cx: &mut Context<Self>) {
        let ai_cfg = self.ai_config.clone();
        let vault = self.vault.clone();
        let ignored = vault.config().ignored_dirs.clone();
        self.status = "AI generating 7-day digest…".to_string();
        let task = cx.background_executor().spawn(async move {
            let (provider, model) =
                gph_core::ai::build_provider(&ai_cfg, gph_core::ai::AiTask::Summarize)?;
            let guard = gph_core::ai::ContextGuard::new(ignored, ai_cfg.ai_ignore.clone());
            gph_core::ai::synthesis::build_digest(provider.as_ref(), &model, &vault, &guard, 7)
        });
        cx.spawn(async move |this, cx| {
            let res = task.await;
            let _ = this.update(cx, |app, cx| {
                match res {
                    Ok(digest) => {
                        app.ai_digest_output = Some(digest);
                        app.status = "AI digest ready".to_string();
                    }
                    Err(err) => {
                        app.status = format!("AI digest error: {err}");
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn run_ai_note_to_mermaid(&mut self, cx: &mut Context<Self>) {
        let Some(rel) = self.active_path.clone() else {
            self.status = "No active note for diagram".to_string();
            return;
        };
        let markdown = self.buffer.to_markdown();
        let ai_cfg = self.ai_config.clone();
        let ignored = self.vault.config().ignored_dirs.clone();
        let guard = gph_core::ai::ContextGuard::new(ignored, ai_cfg.ai_ignore.clone());
        if !guard.is_allowed(&rel, &markdown) {
            self.status = "AI blocked by privacy rules (ai: false or ai_ignore)".to_string();
            return;
        }
        self.status = "AI generating Mermaid diagram…".to_string();
        let task = cx.background_executor().spawn(async move {
            let (provider, model) =
                gph_core::ai::build_provider(&ai_cfg, gph_core::ai::AiTask::Mermaid)?;
            let mut code = gph_core::ai::mermaid::note_to_diagram(
                provider.as_ref(),
                &model,
                &markdown,
                gph_core::ai::mermaid::MermaidDialect::FlowchartOnly,
            )?;
            // Self-healing validation loop: one repair retry if native parser rejects it.
            if gph_mermaid::parse(&code).is_none() {
                code = gph_core::ai::mermaid::repair_mermaid(
                    provider.as_ref(),
                    &model,
                    &code,
                    "Failed to parse with gph-mermaid FlowchartOnly parser.",
                    gph_core::ai::mermaid::MermaidDialect::FlowchartOnly,
                )?;
            }
            Ok::<String, anyhow::Error>(code)
        });
        cx.spawn(async move |this, cx| {
            let res = task.await;
            let _ = this.update(cx, |app, cx| {
                match res {
                    Ok(code) => {
                        let block = format!(
                            "\n\n{}\n",
                            gph_core::ai::mermaid::wrap_mermaid_fence(&code)
                        );
                        app.buffer.move_doc_end(false);
                        app.buffer.insert_str(&block);
                        app.mark_edited();
                        app.status = "Inserted AI-generated Mermaid diagram".to_string();
                    }
                    Err(err) => {
                        app.status = format!("AI Mermaid error: {err}");
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn run_ai_verify(&mut self, cx: &mut Context<Self>) {
        let Some(rel) = self.active_path.clone() else {
            self.status = "No active note to verify".to_string();
            return;
        };
        let markdown = self.buffer.to_markdown();
        let ai_cfg = self.ai_config.clone();
        let ignored = self.vault.config().ignored_dirs.clone();
        let guard = gph_core::ai::ContextGuard::new(ignored, ai_cfg.ai_ignore.clone());
        if !guard.is_allowed(&rel, &markdown) {
            self.status = "AI blocked by privacy rules (ai: false or ai_ignore)".to_string();
            return;
        }
        let use_web = ai_cfg.grounding_default;
        self.status = "AI verifying claims…".to_string();
        let task = cx.background_executor().spawn(async move {
            let (provider, model) =
                gph_core::ai::build_provider(&ai_cfg, gph_core::ai::AiTask::FactCheck)?;
            gph_core::ai::verify::verify_note(provider.as_ref(), &model, &markdown, None, use_web)
        });
        cx.spawn(async move |this, cx| {
            let res = task.await;
            let _ = this.update(cx, |app, cx| {
                match res {
                    Ok(vr) => {
                        let count = vr.reports.len();
                        app.ai_verify_result = Some(vr);
                        app.status = format!("AI verify: {count} claim(s) reviewed");
                    }
                    Err(err) => {
                        app.status = format!("AI verify error: {err}");
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn run_ai_proofread(&mut self, cx: &mut Context<Self>) {
        let Some(rel) = self.active_path.clone() else {
            self.status = "No active note to proofread".to_string();
            return;
        };
        let markdown = self.buffer.to_markdown();
        let ai_cfg = self.ai_config.clone();
        let ignored = self.vault.config().ignored_dirs.clone();
        let guard = gph_core::ai::ContextGuard::new(ignored, ai_cfg.ai_ignore.clone());
        if !guard.is_allowed(&rel, &markdown) {
            self.status = "AI blocked by privacy rules (ai: false or ai_ignore)".to_string();
            return;
        }
        let vault_root = self.vault.root().to_path_buf();
        self.status = "AI proofreading…".to_string();
        let task = cx.background_executor().spawn(async move {
            let (provider, model) =
                gph_core::ai::build_provider(&ai_cfg, gph_core::ai::AiTask::Proofread)?;
            let style = gph_core::ai::writing::load_style_guide(&vault_root);
            gph_core::ai::writing::proofread_text(
                provider.as_ref(),
                &model,
                &markdown,
                style.as_deref(),
            )
        });
        cx.spawn(async move |this, cx| {
            let res = task.await;
            let _ = this.update(cx, |app, cx| {
                match res {
                    Ok(pr) => {
                        let count = pr.edits.len();
                        app.ai_proofread_edits = pr.edits;
                        app.status = if count == 0 {
                            "AI proofread: no edits suggested".to_string()
                        } else {
                            format!("AI proofread: {count} suggestion(s)")
                        };
                    }
                    Err(err) => {
                        app.status = format!("AI proofread error: {err}");
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn save_active_note(&mut self) {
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
        self.last_edit_at = None;
        self.reload_metadata();
        self.status = format!("Saved {path}");
    }

    pub(crate) fn export_active_note_html(&mut self, cx: &mut Context<Self>) {
        let Some(rel) = self.active_path.clone() else {
            self.status = "No active note to export".to_string();
            return;
        };
        let title = rel
            .rsplit('/')
            .next()
            .unwrap_or(&rel)
            .trim_end_matches(".md")
            .to_string();
        let safe_name: String = title
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '-'
                }
            })
            .collect();
        let html = gph_core::export_note_html(&title, &self.buffer.to_markdown(), self.dark_mode);
        let default_dir = self.vault.root().join("exports");
        let _ = fs::create_dir_all(&default_dir);
        let file_name = format!("{safe_name}.html");
        let rx = cx.prompt_for_new_path(&default_dir, Some(&file_name));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(out_path))) = rx.await else {
                return;
            };
            let _ = this.update(cx, |app, cx| {
                match fs::write(&out_path, html) {
                    Ok(()) => {
                        app.status = format!("Exported HTML → {}", out_path.display());
                    }
                    Err(err) => {
                        app.status = format!("Export error: {err}");
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn open_daily_note(&mut self) {
        self.flush_if_dirty();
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

    fn active_folder(&self) -> String {
        self.active_path
            .as_deref()
            .and_then(|p| p.rfind('/').map(|i| p[..i].to_string()))
            .unwrap_or_default()
    }

    pub(crate) fn create_note_from_input(&mut self) {
        let title = self.new_note_title.trim().to_string();
        if title.is_empty() {
            self.focus_area = FocusArea::Editor;
            return;
        }
        self.flush_if_dirty();
        let folder = self.active_folder();
        match self.vault.create_note_in(&folder, &title) {
            Ok(path) => {
                self.new_note_title.clear();
                self.reload_metadata();
                self.open_note(&path);
                if self.view_mode == ViewMode::Preview {
                    self.view_mode = ViewMode::Split;
                }
                self.status = format!("Created {path}");
            }
            Err(err) => {
                self.status = format!("Create error: {err}");
                self.focus_area = FocusArea::Editor;
            }
        }
    }

    pub(crate) fn rename_active_note(&mut self) {
        let Some(old_path) = self.active_path.clone() else {
            return;
        };
        let target = self.rename_input.trim().to_string();
        if target.is_empty() || target == old_path {
            self.focus_area = FocusArea::Editor;
            return;
        }
        self.flush_if_dirty();
        match self.vault.rename_note_with_links(&old_path, &target, false) {
            Ok((moved, report)) => {
                self.reload_metadata();
                self.open_note(&moved);
                self.status = if report.total_replacements > 0 {
                    format!(
                        "Renamed to {moved} ({} link(s) updated in {} file(s))",
                        report.total_replacements,
                        report.files.len()
                    )
                } else {
                    format!("Renamed to {moved}")
                };
            }
            Err(err) => {
                self.status = format!("Rename error: {err}");
                self.focus_area = FocusArea::Editor;
            }
        }
    }

    pub(crate) fn linkify_mention_hit(&mut self, hit: &MentionHit) {
        let Some(active) = self.active_path.clone() else {
            return;
        };
        let target_stem = Path::new(&active)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(&active)
            .to_string();
        if let Ok(raw) = self.vault.read_note(&hit.note_path) {
            if let Some(updated) =
                linkify_mention(&raw, hit.line_number, &hit.matched_text, &target_stem)
            {
                if self.vault.write_note(&hit.note_path, &updated).is_ok() {
                    self.status = format!(
                        "Linked mention in {}:{}",
                        hit.note_path, hit.line_number
                    );
                    self.reload_metadata();
                }
            }
        }
    }

    pub(crate) fn toggle_task_checkbox(&mut self, match_text: &str, currently_checked: bool) {
        let old_marker = if currently_checked { "[x]" } else { "[ ]" };
        let old_marker_upper = if currently_checked { "[X]" } else { "[ ]" };
        let new_marker = if currently_checked { "[ ]" } else { "[x]" };
        for line in &mut self.buffer.lines {
            let trimmed = line.trim_start();
            let is_task = trimmed.starts_with("- ")
                || trimmed.starts_with("* ")
                || trimmed.starts_with("+ ");
            if !is_task {
                continue;
            }
            if !match_text.is_empty() && !line.contains(match_text) {
                continue;
            }
            if let Some(pos) = line.find(old_marker) {
                line.replace_range(pos..pos + 3, new_marker);
                self.mark_edited();
                self.save_active_note();
                return;
            }
            if let Some(pos) = line.find(old_marker_upper) {
                line.replace_range(pos..pos + 3, new_marker);
                self.mark_edited();
                self.save_active_note();
                return;
            }
        }
    }

    pub(crate) fn delete_active_note(&mut self) {
        let Some(target) = self.active_path.clone() else {
            return;
        };
        match self.vault.delete_note(&target) {
            Ok(()) => {
                self.confirm_delete = false;
                self.active_path = None;
                self.links = None;
                self.mentions.clear();
                self.buffer = EditorBuffer::default();
                self.reload_metadata();
                if let Some(first) = self.notes.first().map(|n| n.path.clone()) {
                    self.open_note(&first);
                }
                self.status = format!("Deleted {target}");
            }
            Err(err) => {
                self.confirm_delete = false;
                self.status = format!("Delete error: {err}");
            }
        }
    }

    pub(crate) fn open_wiki_link(&mut self, target: &str) {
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

    pub(crate) fn update_search(&mut self) {
        if self.search_query.trim().is_empty() {
            self.search_hits.clear();
            self.search_selected = 0;
            return;
        }
        match self.index.search(&self.search_query, 30) {
            Ok(hits) => {
                self.search_hits = hits;
                self.search_selected = 0;
            }
            Err(err) => {
                self.search_hits.clear();
                self.search_selected = 0;
                self.status = format!("Search error: {err}");
            }
        }
    }

    pub(crate) fn autocomplete_suggestions(&self) -> Vec<(String, String)> {
        let Some(query) = self.buffer.wiki_link_query() else {
            return Vec::new();
        };
        let q = query.trim().to_lowercase();
        self.notes
            .iter()
            .filter(|n| {
                if q.is_empty() {
                    return true;
                }
                n.title.to_lowercase().contains(&q) || n.path.to_lowercase().contains(&q)
            })
            .take(8)
            .map(|n| {
                let target = n
                    .path
                    .strip_suffix(".md")
                    .unwrap_or(&n.path)
                    .to_string();
                (target, n.title.clone())
            })
            .collect()
    }

    pub(crate) fn input_state_for(
        &self,
        area: FocusArea,
        value: &str,
    ) -> crate::text_input::TextInputState {
        let len = value.chars().count();
        if self.input_focus == Some(area) {
            crate::text_input::TextInputState {
                value: value.to_string(),
                cursor: self.input_cursor.min(len),
                anchor: self.input_anchor.map(|a| a.min(len)),
            }
        } else {
            crate::text_input::TextInputState::from_value(value)
        }
    }

    fn apply_input_key(
        &mut self,
        area: FocusArea,
        field_value: &str,
        ks: &gpui::Keystroke,
        cx: &mut Context<Self>,
    ) -> (String, crate::text_input::TextInputAction) {
        let mut st = self.input_state_for(area, field_value);
        let action = crate::text_input::handle_text_input_key(&mut st, ks, cx);
        self.input_focus = Some(area);
        self.input_cursor = st.cursor;
        self.input_anchor = st.anchor;
        (st.value, action)
    }

    pub(crate) fn mark_edited(&mut self) {
        if self.buffer.dirty {
            self.last_edit_at = Some(Instant::now());
        }
        self.cursor_visible = true;
        self.cursor_blink_ticks = 0;
        self.last_cursor_move = Instant::now();
    }

    pub(crate) fn scroll_cursor_into_view(&self) {
        self.editor_scroll.scroll_to_item(self.buffer.cursor.row);
    }

    pub(crate) fn jump_to_find_match(&mut self, delta: isize) {
        let matches = self.buffer.find_matches(&self.find_query);
        if matches.is_empty() {
            self.find_match_idx = 0;
            return;
        }
        let len = matches.len() as isize;
        let next = (self.find_match_idx as isize + delta).rem_euclid(len) as usize;
        self.find_match_idx = next;
        let (row, sc, ec) = matches[next];
        self.buffer.set_cursor(row, sc, false);
        self.buffer.set_cursor(row, ec, true);
        self.cursor_visible = true;
        self.last_cursor_move = Instant::now();
        self.scroll_cursor_into_view();
    }

    fn switcher_results(&self) -> Vec<IndexedNote> {
        let q = self.switcher_query.trim().to_lowercase();
        let mut list = self.notes.clone();
        list.sort_by(|a, b| b.modified_unix.cmp(&a.modified_unix));
        if q.is_empty() {
            list.truncate(12);
            return list;
        }
        list.into_iter()
            .filter(|n| {
                n.path.to_lowercase().contains(&q) || n.title.to_lowercase().contains(&q)
            })
            .take(12)
            .collect()
    }

    fn grouped_notes(&self) -> BTreeMap<String, Vec<IndexedNote>> {
        let mut groups: BTreeMap<String, Vec<IndexedNote>> = BTreeMap::new();
        for note in &self.notes {
            let folder = match note.path.rfind('/') {
                Some(idx) => note.path[..idx].to_string(),
                None => "/".to_string(),
            };
            groups.entry(folder).or_default().push(note.clone());
        }
        if self.sort_mode == SortMode::Recent {
            for items in groups.values_mut() {
                items.sort_by(|a, b| b.modified_unix.cmp(&a.modified_unix));
            }
        }
        groups
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let ks = &event.keystroke;
        let cmd_or_ctrl = ks.modifiers.platform || ks.modifiers.control;
        let shift = ks.modifiers.shift;
        let alt = ks.modifiers.alt;

        if cmd_or_ctrl {
            match ks.key.as_str() {
                "q" => {
                    self.flush_if_dirty();
                    cx.quit();
                    return;
                }
                "s" => {
                    self.save_active_note();
                    cx.notify();
                    return;
                }
                "left" if self.focus_area == FocusArea::Editor => {
                    self.buffer.move_home(shift);
                    cx.notify();
                    return;
                }
                "right" if self.focus_area == FocusArea::Editor => {
                    self.buffer.move_end(shift);
                    cx.notify();
                    return;
                }
                "up" if self.focus_area == FocusArea::Editor => {
                    self.buffer.move_doc_start(shift);
                    cx.notify();
                    return;
                }
                "down" if self.focus_area == FocusArea::Editor => {
                    self.buffer.move_doc_end(shift);
                    cx.notify();
                    return;
                }
                "backspace" if self.focus_area == FocusArea::Editor => {
                    self.buffer.delete_to_line_start();
                    self.mark_edited();
                    cx.notify();
                    return;
                }
                "b" if self.focus_area == FocusArea::Editor => {
                    self.buffer.wrap_selection("**");
                    self.mark_edited();
                    cx.notify();
                    return;
                }
                "i" if self.focus_area == FocusArea::Editor => {
                    self.buffer.wrap_selection("*");
                    self.mark_edited();
                    cx.notify();
                    return;
                }
                "e" if self.focus_area == FocusArea::Editor => {
                    self.buffer.wrap_selection("`");
                    self.mark_edited();
                    cx.notify();
                    return;
                }
                "/" if self.focus_area == FocusArea::Editor => {
                    self.buffer.toggle_checkbox_on_active_line();
                    self.mark_edited();
                    cx.notify();
                    return;
                }
                "k" => {
                    self.focus_area = FocusArea::Search;
                    cx.notify();
                    return;
                }
                "f" => {
                    self.find_open = true;
                    if let Some(sel) = self.buffer.selected_text() {
                        if !sel.is_empty() && !sel.contains('\n') {
                            self.find_query = sel;
                            self.find_match_idx = 0;
                        }
                    }
                    self.focus_area = FocusArea::FindQuery;
                    cx.notify();
                    return;
                }
                "o" => {
                    self.switcher_query.clear();
                    self.switcher_selected = 0;
                    self.focus_area = FocusArea::QuickSwitcher;
                    cx.notify();
                    return;
                }
                "p" => {
                    self.palette_query.clear();
                    self.palette_selected = 0;
                    self.focus_area = FocusArea::CommandPalette;
                    cx.notify();
                    return;
                }
                "w" => {
                    if let Some(p) = self.active_path.clone() {
                        self.close_tab(&p);
                    }
                    cx.notify();
                    return;
                }
                "[" => {
                    self.navigate_back();
                    cx.notify();
                    return;
                }
                "]" => {
                    self.navigate_forward();
                    cx.notify();
                    return;
                }
                "=" | "+" => {
                    self.font_size = (self.font_size + 1.0).min(24.0);
                    cx.notify();
                    return;
                }
                "-" => {
                    self.font_size = (self.font_size - 1.0).max(11.0);
                    cx.notify();
                    return;
                }
                "0" => {
                    self.font_size = 14.0;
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
                "z" if self.focus_area == FocusArea::Editor => {
                    if shift {
                        self.buffer.redo();
                    } else {
                        self.buffer.undo();
                    }
                    cx.notify();
                    return;
                }
                "a" if self.focus_area == FocusArea::Editor => {
                    self.buffer.select_all();
                    cx.notify();
                    return;
                }
                "c" if self.focus_area == FocusArea::Preview => {
                    if let Some(txt) = self
                        .preview_selection
                        .as_ref()
                        .and_then(|s| s.selected_text())
                    {
                        cx.write_to_clipboard(ClipboardItem::new_string(txt));
                        self.status = "Copied selection from Preview".to_string();
                        cx.notify();
                    }
                    return;
                }
                "c" if self.focus_area == FocusArea::Editor => {
                    if let Some(selected) = self.buffer.selected_text() {
                        cx.write_to_clipboard(ClipboardItem::new_string(selected));
                        self.status = "Copied selection".to_string();
                    }
                    cx.notify();
                    return;
                }
                "x" if self.focus_area == FocusArea::Editor => {
                    if let Some(cut) = self.buffer.cut_selection() {
                        cx.write_to_clipboard(ClipboardItem::new_string(cut));
                        self.status = "Cut selection".to_string();
                    }
                    cx.notify();
                    return;
                }
                "v" if self.focus_area == FocusArea::Editor => {
                    if let Some(item) = cx.read_from_clipboard() {
                        let mut handled = false;
                        for entry in item.entries() {
                            match entry {
                                gpui::ClipboardEntry::Image(img) => {
                                    let ext = match img.format {
                                        ImageFormat::Jpeg => "jpg",
                                        ImageFormat::Gif => "gif",
                                        ImageFormat::Webp => "webp",
                                        ImageFormat::Bmp => "bmp",
                                        ImageFormat::Svg => "svg",
                                        _ => "png",
                                    };
                                    let ts = std::time::SystemTime::now()
                                        .duration_since(std::time::UNIX_EPOCH)
                                        .map(|d| d.as_secs())
                                        .unwrap_or(0);
                                    let name = format!("paste-{ts}.{ext}");
                                    match self.vault.save_attachment(&img.bytes, &name) {
                                        Ok(rel) => {
                                            self.buffer.insert_str(&format!("![[{rel}]]\n"));
                                            self.mark_edited();
                                            self.save_active_note();
                                            self.status = format!("Pasted image → {rel}");
                                        }
                                        Err(err) => {
                                            self.status = format!("Image paste error: {err}");
                                        }
                                    }
                                    handled = true;
                                    break;
                                }
                                gpui::ClipboardEntry::ExternalPaths(paths) => {
                                    for p in paths.paths() {
                                        let is_img = p
                                            .extension()
                                            .and_then(|e| e.to_str())
                                            .is_some_and(|e| {
                                                matches!(
                                                    e.to_ascii_lowercase().as_str(),
                                                    "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "bmp"
                                                )
                                            });
                                        if is_img {
                                            if let Ok(bytes) = fs::read(p) {
                                                let name = p
                                                    .file_name()
                                                    .and_then(|n| n.to_str())
                                                    .unwrap_or("image.png");
                                                if let Ok(rel) =
                                                    self.vault.save_attachment(&bytes, name)
                                                {
                                                    self.buffer
                                                        .insert_str(&format!("![[{rel}]]\n"));
                                                    self.mark_edited();
                                                    self.save_active_note();
                                                    self.status = format!("Embedded image → {rel}");
                                                    handled = true;
                                                }
                                            }
                                        }
                                    }
                                    if handled {
                                        break;
                                    }
                                }
                                gpui::ClipboardEntry::String(_) => {}
                            }
                        }
                        if !handled {
                            if let Some(text) = item.text() {
                                self.buffer.insert_str(&text);
                                self.status = "Pasted from clipboard".to_string();
                            }
                        }
                    }
                    cx.notify();
                    return;
                }
                _ => {}
            }
        }

        if self.show_graph && ks.key.as_str() == "escape" {
            self.show_graph = false;
            cx.notify();
            return;
        }

        // Global Escape dismissal stack: context menu -> modals -> find bar.
        if ks.key.as_str() == "escape" && !cmd_or_ctrl {
            if self.context_menu.take().is_some() {
                cx.notify();
                return;
            }
            if self.show_settings {
                self.show_settings = false;
                self.focus_area = FocusArea::Editor;
                cx.notify();
                return;
            }
            if self.show_graph {
                self.show_graph = false;
                cx.notify();
                return;
            }
        }

        // Mermaid fullscreen viewer keyboard shortcuts take priority while open.
        if let Some(ref mut modal) = self.mermaid_modal {
            match ks.key.as_str() {
                "escape" => {
                    self.mermaid_modal = None;
                    cx.notify();
                    return;
                }
                "+" | "=" => {
                    modal.zoom = (modal.zoom + 0.25).min(4.0);
                    cx.notify();
                    return;
                }
                "-" | "_" => {
                    modal.zoom = (modal.zoom - 0.25).max(0.25);
                    cx.notify();
                    return;
                }
                "0" => {
                    modal.zoom = 1.0;
                    modal.pan_x = 0.0;
                    modal.pan_y = 0.0;
                    cx.notify();
                    return;
                }
                _ => {}
            }
        }

        match self.focus_area {
            FocusArea::Preview => {
                if ks.key.as_str() == "escape" {
                    self.preview_selection = None;
                }
            }
            FocusArea::FindQuery => {
                let cur = self.find_query.clone();
                let (next, act) = self.apply_input_key(FocusArea::FindQuery, &cur, ks, cx);
                match act {
                    crate::text_input::TextInputAction::Cancel => {
                        self.find_open = false;
                        self.focus_area = FocusArea::Editor;
                    }
                    crate::text_input::TextInputAction::Tab => {
                        self.focus_area = FocusArea::FindReplace;
                    }
                    crate::text_input::TextInputAction::Submit => {
                        self.jump_to_find_match(if shift { -1 } else { 1 });
                    }
                    crate::text_input::TextInputAction::Changed => {
                        self.find_query = next;
                        self.find_match_idx = 0;
                        self.jump_to_find_match(0);
                    }
                    _ => {}
                }
            }
            FocusArea::FindReplace => {
                let cur = self.find_replace.clone();
                let (next, act) = self.apply_input_key(FocusArea::FindReplace, &cur, ks, cx);
                match act {
                    crate::text_input::TextInputAction::Cancel => {
                        self.find_open = false;
                        self.focus_area = FocusArea::Editor;
                    }
                    crate::text_input::TextInputAction::Tab => {
                        self.focus_area = FocusArea::FindQuery;
                    }
                    crate::text_input::TextInputAction::Submit => {
                        let matches = self.buffer.find_matches(&self.find_query);
                        if let Some(&(row, sc, ec)) = matches.get(self.find_match_idx) {
                            let repl = self.find_replace.clone();
                            self.buffer.replace_match(row, sc, ec, &repl);
                            self.mark_edited();
                            self.jump_to_find_match(0);
                        }
                    }
                    crate::text_input::TextInputAction::Changed => {
                        self.find_replace = next;
                    }
                    _ => {}
                }
            }
            FocusArea::Search => match ks.key.as_str() {
                "down" => {
                    if !self.search_hits.is_empty() {
                        self.search_selected =
                            (self.search_selected + 1).min(self.search_hits.len() - 1);
                    }
                }
                "up" => {
                    self.search_selected = self.search_selected.saturating_sub(1);
                }
                _ => {
                    let cur = self.search_query.clone();
                    let (next, act) = self.apply_input_key(FocusArea::Search, &cur, ks, cx);
                    match act {
                        crate::text_input::TextInputAction::Cancel => {
                            self.focus_area = FocusArea::Editor;
                        }
                        crate::text_input::TextInputAction::Submit => {
                            if let Some(hit) = self
                                .search_hits
                                .get(self.search_selected)
                                .map(|h| h.path.clone())
                            {
                                self.open_note(&hit);
                            } else {
                                self.focus_area = FocusArea::Editor;
                            }
                        }
                        crate::text_input::TextInputAction::Changed => {
                            self.search_query = next;
                            self.update_search();
                        }
                        _ => {}
                    }
                }
            },
            FocusArea::NewNote => {
                let cur = self.new_note_title.clone();
                let (next, act) = self.apply_input_key(FocusArea::NewNote, &cur, ks, cx);
                match act {
                    crate::text_input::TextInputAction::Cancel => {
                        self.new_note_title.clear();
                        self.focus_area = FocusArea::Editor;
                    }
                    crate::text_input::TextInputAction::Submit => self.create_note_from_input(),
                    crate::text_input::TextInputAction::Changed => self.new_note_title = next,
                    _ => {}
                }
            }
            FocusArea::RenameNote => {
                let cur = self.rename_input.clone();
                let (next, act) = self.apply_input_key(FocusArea::RenameNote, &cur, ks, cx);
                match act {
                    crate::text_input::TextInputAction::Cancel => {
                        self.rename_input.clear();
                        self.focus_area = FocusArea::Editor;
                    }
                    crate::text_input::TextInputAction::Submit => self.rename_active_note(),
                    crate::text_input::TextInputAction::Changed => self.rename_input = next,
                    _ => {}
                }
            }
            FocusArea::SettingsPresetName => {
                let cur = self.new_preset_name.clone();
                let (next, act) =
                    self.apply_input_key(FocusArea::SettingsPresetName, &cur, ks, cx);
                match act {
                    crate::text_input::TextInputAction::Cancel => {
                        self.focus_area = FocusArea::Editor;
                    }
                    crate::text_input::TextInputAction::Submit => self.save_new_preset(),
                    crate::text_input::TextInputAction::Changed => self.new_preset_name = next,
                    _ => {}
                }
            }
            FocusArea::SettingsColor(token) => {
                let cur = self.settings_color_input.clone();
                let (next, act) =
                    self.apply_input_key(FocusArea::SettingsColor(token), &cur, ks, cx);
                match act {
                    crate::text_input::TextInputAction::Cancel
                    | crate::text_input::TextInputAction::Submit => {
                        self.focus_area = FocusArea::Editor;
                    }
                    crate::text_input::TextInputAction::Changed => {
                        let clipped: String = next.chars().take(7).collect();
                        self.settings_color_input = clipped.clone();
                        let pal_mut = match self.theme_config.mode {
                            ThemeMode::Dark => &mut self.theme_config.dark,
                            ThemeMode::Light => &mut self.theme_config.light,
                        };
                        *token.get_mut(pal_mut) = clipped;
                    }
                    _ => {}
                }
            }
            FocusArea::CommandPalette => {
                let items = self.command_palette_items();
                match ks.key.as_str() {
                    "down" => {
                        if !items.is_empty() {
                            self.palette_selected = (self.palette_selected + 1) % items.len();
                        }
                    }
                    "up" => {
                        if !items.is_empty() {
                            self.palette_selected = if self.palette_selected == 0 {
                                items.len() - 1
                            } else {
                                self.palette_selected - 1
                            };
                        }
                    }
                    _ => {
                        let cur = self.palette_query.clone();
                        let (next, act) =
                            self.apply_input_key(FocusArea::CommandPalette, &cur, ks, cx);
                        match act {
                            crate::text_input::TextInputAction::Cancel => {
                                self.focus_area = FocusArea::Editor;
                            }
                            crate::text_input::TextInputAction::Submit => {
                                if let Some((id, _, _)) = items.get(self.palette_selected) {
                                    let action = *id;
                                    self.execute_palette_action(action);
                                } else {
                                    self.focus_area = FocusArea::Editor;
                                }
                            }
                            crate::text_input::TextInputAction::Changed => {
                                self.palette_query = next;
                                self.palette_selected = 0;
                            }
                            _ => {}
                        }
                    }
                }
            }
            FocusArea::QuickSwitcher => {
                let hits = self.switcher_results();
                match ks.key.as_str() {
                    "down" => {
                        if !hits.is_empty() {
                            self.switcher_selected =
                                (self.switcher_selected + 1).min(hits.len() - 1);
                        }
                    }
                    "up" => {
                        self.switcher_selected = self.switcher_selected.saturating_sub(1);
                    }
                    _ => {
                        let cur = self.switcher_query.clone();
                        let (next, act) =
                            self.apply_input_key(FocusArea::QuickSwitcher, &cur, ks, cx);
                        match act {
                            crate::text_input::TextInputAction::Cancel => {
                                self.focus_area = FocusArea::Editor;
                            }
                            crate::text_input::TextInputAction::Submit => {
                                if let Some(target) =
                                    hits.get(self.switcher_selected).map(|n| n.path.clone())
                                {
                                    self.open_note(&target);
                                } else {
                                    self.focus_area = FocusArea::Editor;
                                }
                            }
                            crate::text_input::TextInputAction::Changed => {
                                self.switcher_query = next;
                                self.switcher_selected = 0;
                            }
                            _ => {}
                        }
                    }
                }
            }
            FocusArea::Editor => {
                if self.view_mode == ViewMode::Preview {
                    return;
                }
                let suggestions = self.autocomplete_suggestions();
                if !suggestions.is_empty() {
                    match ks.key.as_str() {
                        "down" => {
                            self.ac_selected = (self.ac_selected + 1).min(suggestions.len() - 1);
                            cx.notify();
                            return;
                        }
                        "up" => {
                            self.ac_selected = self.ac_selected.saturating_sub(1);
                            cx.notify();
                            return;
                        }
                        "enter" | "tab" => {
                            let idx = self.ac_selected.min(suggestions.len() - 1);
                            let (target, _) = &suggestions[idx];
                            self.buffer.insert_wiki_link_completion(target);
                            self.ac_selected = 0;
                            self.mark_edited();
                            cx.notify();
                            return;
                        }
                        _ => {}
                    }
                }
                match ks.key.as_str() {
                    "left" => {
                        let rtl = is_rtl_line(&self.buffer.lines[self.buffer.cursor.row]);
                        if alt {
                            if rtl {
                                self.buffer.move_word_right(shift);
                            } else {
                                self.buffer.move_word_left(shift);
                            }
                        } else if rtl {
                            self.buffer.move_right(shift);
                        } else {
                            self.buffer.move_left(shift);
                        }
                    }
                    "right" => {
                        let rtl = is_rtl_line(&self.buffer.lines[self.buffer.cursor.row]);
                        if alt {
                            if rtl {
                                self.buffer.move_word_left(shift);
                            } else {
                                self.buffer.move_word_right(shift);
                            }
                        } else if rtl {
                            self.buffer.move_left(shift);
                        } else {
                            self.buffer.move_right(shift);
                        }
                    }
                    "up" => {
                        if let Some(next_col) = self.editor_layout_cache.visual_move_vertical(
                            self.buffer.cursor.row,
                            self.buffer.cursor.col,
                            -1,
                        ) {
                            self.buffer
                                .set_cursor(self.buffer.cursor.row, next_col, shift);
                        } else {
                            self.buffer.move_up(shift);
                        }
                        self.cursor_visible = true;
                        self.last_cursor_move = Instant::now();
                        self.scroll_cursor_into_view();
                    }
                    "down" => {
                        if let Some(next_col) = self.editor_layout_cache.visual_move_vertical(
                            self.buffer.cursor.row,
                            self.buffer.cursor.col,
                            1,
                        ) {
                            self.buffer
                                .set_cursor(self.buffer.cursor.row, next_col, shift);
                        } else {
                            self.buffer.move_down(shift);
                        }
                        self.cursor_visible = true;
                        self.last_cursor_move = Instant::now();
                        self.scroll_cursor_into_view();
                    }
                    "home" => {
                        self.buffer.move_home(shift);
                        self.cursor_visible = true;
                        self.last_cursor_move = Instant::now();
                    }
                    "end" => {
                        self.buffer.move_end(shift);
                        self.cursor_visible = true;
                        self.last_cursor_move = Instant::now();
                    }
                    "enter" => {
                        self.buffer.insert_newline();
                        self.scroll_cursor_into_view();
                    }
                    "backspace" => {
                        if alt {
                            self.buffer.delete_word_backward();
                        } else if !self.buffer.backspace_pair() {
                            self.buffer.backspace();
                        }
                        self.scroll_cursor_into_view();
                    }
                    "delete" => self.buffer.delete(),
                    "escape" => {
                        if self.find_open {
                            self.find_open = false;
                        } else {
                            self.buffer.clear_selection();
                        }
                    }
                    "tab" => {
                        if shift {
                            self.buffer.outdent_lines();
                        } else {
                            self.buffer.indent_lines();
                        }
                    }
                    _ => {
                        if let Some(ch) = ks.key_char.as_deref() {
                            let mut chars = ch.chars();
                            if let (Some(single), None) = (chars.next(), chars.next()) {
                                if !self.buffer.insert_paired_char(single) {
                                    self.buffer.insert_str(ch);
                                }
                            } else {
                                self.buffer.insert_str(ch);
                            }
                            self.ac_selected = 0;
                            self.scroll_cursor_into_view();
                        }
                    }
                }
                self.mark_edited();
            }
        }
        cx.notify();
    }

}

impl Render for GrapheneApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = Palette::from_config(&self.theme_config);
        let ribbon_bg = parse_hex_color(&self.theme_config.active_palette().ribbon_bg)
            .unwrap_or(if self.dark_mode { 0x141417 } else { 0xececf1 });
        let active_path = self.active_path.clone();
        let search_focused = self.focus_area == FocusArea::Search;
        let new_note_focused = self.focus_area == FocusArea::NewNote;
        let rename_focused = self.focus_area == FocusArea::RenameNote;
        let switcher_focused = self.focus_area == FocusArea::QuickSwitcher;
        let switcher_hits = if switcher_focused {
            self.switcher_results()
        } else {
            Vec::new()
        };
        let parsed_props = active_path
            .as_deref()
            .map(|_| parse_frontmatter_properties(&self.buffer.to_markdown()).0)
            .unwrap_or_default();
        let vault_templates = list_templates(&self.vault).unwrap_or_default();
        let vault_canvases = self.vault.scan_canvases().unwrap_or_default();
        let grouped = self.grouped_notes();
        let has_query = !self.search_query.trim().is_empty();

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
            Some(p) => p.clone(),
            None => "No note selected".to_string(),
        };

        let md_text = self.buffer.to_markdown();
        let word_count = md_text.split_whitespace().count();
        let char_count = md_text.chars().count();
        let vault_name = self
            .vault
            .root()
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Vault")
            .to_string();
        let title_label = match &self.active_path {
            Some(p) => format!("{vault_name}  /  {p}"),
            None => vault_name,
        };

        div()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .on_action(cx.listener(|this, _: &crate::menu::NewNote, _, cx| {
                this.new_note_title.clear();
                this.focus_area = FocusArea::NewNote;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &crate::menu::DailyNote, _, cx| {
                this.open_daily_note();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &crate::menu::OpenVault, _, cx| {
                this.switch_vault_dialog(cx);
            }))
            .on_action(cx.listener(|this, _: &crate::menu::SaveNote, _, cx| {
                this.save_active_note();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &crate::menu::ExportHtml, _, cx| {
                this.export_active_note_html(cx);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &crate::menu::FindInNote, _, cx| {
                this.find_open = true;
                this.focus_area = FocusArea::FindQuery;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &crate::menu::ToggleLeft, _, cx| {
                this.show_left = !this.show_left;
                this.save_workspace_state();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &crate::menu::ToggleRight, _, cx| {
                this.show_right = !this.show_right;
                this.save_workspace_state();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &crate::menu::OpenCommandPalette, _, cx| {
                this.palette_query.clear();
                this.palette_selected = 0;
                this.focus_area = FocusArea::CommandPalette;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &crate::menu::OpenGraph, _, cx| {
                this.show_graph = !this.show_graph;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &crate::menu::OpenSettings, _, cx| {
                this.show_settings = !this.show_settings;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &crate::menu::Quit, _, cx| {
                this.flush_if_dirty();
                cx.quit();
            }))
            .on_mouse_move(cx.listener(|this, ev: &gpui::MouseMoveEvent, window, cx| {
                if let Some(drag) = this.resize_drag {
                    let vp_w = f32::from(window.viewport_size().width);
                    let mx = f32::from(ev.position.x);
                    match drag {
                        ResizeDrag::Left => {
                            this.left_width = (mx - 40.0).clamp(170.0, 440.0);
                        }
                        ResizeDrag::Right => {
                            this.right_width = (vp_w - mx).clamp(170.0, 420.0);
                        }
                        ResizeDrag::Center => {
                            let left_edge = 40.0 + if this.show_left { this.left_width + 4.0 } else { 0.0 };
                            let right_w = if this.show_right { this.right_width + 4.0 } else { 0.0 };
                            let center_w = (vp_w - left_edge - right_w).max(240.0);
                            this.split_ratio = ((mx - left_edge) / center_w).clamp(0.25, 0.75);
                        }
                    }
                    cx.notify();
                } else if let Some(sd) = this.scroll_drag {
                    let my = f32::from(ev.position.y);
                    let handle = match sd {
                        ScrollDragTarget::Editor => &this.editor_scroll,
                        ScrollDragTarget::Preview => &this.preview_scroll,
                        ScrollDragTarget::Sidebar => &this.sidebar_scroll,
                        ScrollDragTarget::Links => &this.links_scroll,
                    };
                    crate::widgets::scroll_handle_to_y(handle, my);
                    cx.notify();
                }
            }))
            .on_mouse_up(
                gpui::MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    let mut changed = false;
                    if this.resize_drag.take().is_some() {
                        this.save_workspace_state();
                        changed = true;
                    }
                    if this.scroll_drag.take().is_some() {
                        changed = true;
                    }
                    if changed {
                        cx.notify();
                    }
                    if this.preview_selecting {
                        this.preview_selecting = false;
                    }
                }),
            )
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .bg(rgb(pal.bg))
            .text_color(rgb(pal.text))
            .text_size(px(self.font_size))
            // Custom integrated titlebar (replaces default OS banner)
            .child(
                div()
                    .h(px(32.))
                    .w_full()
                    .bg(rgb(ribbon_bg))
                    .border_b_1()
                    .border_color(rgb(pal.border))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_center()
                    .pl(px(76.))
                    .pr_3()
                    .gap_2()
                    .text_xs()
                    .child(
                        div()
                            .w(px(16.))
                            .h(px(16.))
                            .rounded_sm()
                            .bg(rgb(pal.accent))
                            .text_color(rgb(0xffffff))
                            .font_weight(FontWeight::BOLD)
                            .text_xs()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child("G"),
                    )
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(pal.text))
                            .child("Graphene"),
                    )
                    .child(div().text_color(rgb(pal.muted)).child("·"))
                    .child(div().text_color(rgb(pal.muted)).child(SharedString::from(title_label))),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .flex_row()
            // Slim Obsidian-style activity ribbon
            .child(
                div()
                    .w(px(40.))
                    .h_full()
                    .bg(rgb(ribbon_bg))
                    .border_r_1()
                    .border_color(rgb(pal.border))
                    .flex()
                    .flex_col()
                    .items_center()
                    .py_2()
                    .gap_2()
                    .child(
                        div()
                            .w(px(24.))
                            .h(px(24.))
                            .rounded_md()
                            .bg(rgb(pal.accent))
                            .text_color(rgb(0xffffff))
                            .font_weight(FontWeight::BOLD)
                            .text_xs()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child("G"),
                    )
                    .child(
                        ribbon_btn("rb-open", "⊞", pal.muted)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.switch_vault_dialog(cx);
                            })),
                    )
                    .child(
                        ribbon_btn("rb-search", "⌕", pal.muted)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_left = true;
                                this.focus_area = FocusArea::Search;
                                cx.notify();
                            })),
                    )
                    .child(
                        ribbon_btn("rb-quick", "⌘", pal.muted)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.switcher_query.clear();
                                this.switcher_selected = 0;
                                this.focus_area = FocusArea::QuickSwitcher;
                                cx.notify();
                            })),
                    )
                    .child(
                        ribbon_btn("rb-daily", "◷", pal.muted)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.open_daily_note();
                                cx.notify();
                            })),
                    )
                    .child(
                        ribbon_btn(
                            "rb-graph",
                            "◎",
                            if self.show_graph {
                                pal.accent
                            } else {
                                pal.muted
                            },
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.show_graph = !this.show_graph;
                            cx.notify();
                        })),
                    )
                    .child(
                        ribbon_btn("rb-new", "+", pal.muted)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.focus_area = FocusArea::NewNote;
                                this.new_note_title.clear();
                                cx.notify();
                            })),
                    )
                    .child(div().flex_1())
                    .child(
                        ribbon_btn(
                            "rb-left",
                            "◧",
                            if self.show_left { pal.accent } else { pal.muted },
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.show_left = !this.show_left;
                            cx.notify();
                        })),
                    )
                    .child(
                        ribbon_btn(
                            "rb-right",
                            "◨",
                            if self.show_right { pal.accent } else { pal.muted },
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.show_right = !this.show_right;
                            cx.notify();
                        })),
                    )
                    .child(
                        ribbon_btn("rb-theme", if self.dark_mode { "☀" } else { "☾" }, pal.muted)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.dark_mode = !this.dark_mode;
                                this.theme_config.mode = if this.dark_mode {
                                    ThemeMode::Dark
                                } else {
                                    ThemeMode::Light
                                };
                                cx.notify();
                            })),
                    )
                    .child(
                        ribbon_btn(
                            "rb-settings",
                            "⚙",
                            if self.show_settings { pal.accent } else { pal.muted },
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.show_settings = !this.show_settings;
                            cx.notify();
                        })),
                    ),
            )
            // Left sidebar
            .when(self.show_left, |el| el.child(
                div()
                    .w(px(self.left_width))
                    .relative()
                    .h_full()
                    .bg(rgb(pal.bg_elev))
                    .border_r_1()
                    .border_color(rgb(pal.border))
                    .flex()
                    .flex_col()
                    .p_3()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(div().font_weight(FontWeight::BOLD).child("Graphene"))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(pal.muted))
                                    .border_1()
                                    .border_color(rgb(pal.border))
                                    .rounded_sm()
                                    .px_1p5()
                                    .py_0p5()
                                    .child("gpui"),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_1p5()
                            .child(
                                action_btn("btn-vault", "Open")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.switch_vault_dialog(cx);
                                    })),
                            )
                            .child(
                                action_btn("btn-daily", "Daily")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.open_daily_note();
                                        cx.notify();
                                    })),
                            )
                            .child(
                                action_btn("btn-new", "+ New")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.focus_area = FocusArea::NewNote;
                                        this.new_note_title.clear();
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .id("search-input")
                            .px_2p5()
                            .py_1p5()
                            .rounded_md()
                            .bg(rgb(BG))
                            .border_1()
                            .border_color(rgb(if search_focused { ACCENT } else { BORDER }))
                            .text_color(rgb(if self.search_query.is_empty() {
                                MUTED
                            } else {
                                TEXT
                            }))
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
                                .px_2p5()
                                .py_1p5()
                                .rounded_md()
                                .bg(rgb(BG))
                                .border_1()
                                .border_color(rgb(ACCENT))
                                .child(SharedString::from(if self.new_note_title.is_empty() {
                                    "Note title (Enter)...".to_string()
                                } else {
                                    self.new_note_title.clone()
                                })),
                        )
                    })
                    .when(rename_focused, |el| {
                        el.child(
                            div()
                                .px_2p5()
                                .py_1p5()
                                .rounded_md()
                                .bg(rgb(pal.bg))
                                .border_1()
                                .border_color(rgb(WARN))
                                .child(SharedString::from(format!("Rename: {}", self.rename_input))),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .gap_1()
                            .child(mode_btn("s-alpha", "A–Z", self.sort_mode == SortMode::Alpha).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.sort_mode = SortMode::Alpha;
                                    cx.notify();
                                }),
                            ))
                            .child(mode_btn("s-recent", "Recent", self.sort_mode == SortMode::Recent).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.sort_mode = SortMode::Recent;
                                    cx.notify();
                                }),
                            ))
                            .child(action_btn("btn-quick", "⌘O").on_click(cx.listener(
                                |this, _, _, cx| {
                                    this.switcher_query.clear();
                                    this.switcher_selected = 0;
                                    this.focus_area = FocusArea::QuickSwitcher;
                                    cx.notify();
                                },
                            ))),
                    )
                    .when(switcher_focused, |el| {
                        el.child(
                            div()
                                .p_2()
                                .rounded_md()
                                .bg(rgb(pal.bg))
                                .border_1()
                                .border_color(rgb(pal.accent))
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(SharedString::from(if self.switcher_query.is_empty() {
                                    "Quick Switcher (type, Enter)...".to_string()
                                } else {
                                    format!("Jump: {}", self.switcher_query)
                                }))
                                .children(switcher_hits.into_iter().enumerate().map(|(i, n)| {
                                    let is_sel = i == self.switcher_selected;
                                    let open_p = n.path.clone();
                                    div()
                                        .id(("sw", i))
                                        .px_2()
                                        .py_0p5()
                                        .rounded_sm()
                                        .text_xs()
                                        .bg(rgb(if is_sel { pal.bg_active } else { pal.bg }))
                                        .text_color(rgb(if is_sel { pal.accent } else { pal.text }))
                                        .cursor_pointer()
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.open_note(&open_p);
                                            cx.notify();
                                        }))
                                        .child(SharedString::from(n.path))
                                })),
                        )
                    })
                    .child(
                        div()
                            .id("sidebar-scroll")
                            .track_scroll(&self.sidebar_scroll)
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .when(has_query, |el| {
                                el.child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(MUTED))
                                        .mt_1()
                                        .child(SharedString::from(format!(
                                            "RESULTS ({})",
                                            self.search_hits.len()
                                        ))),
                                )
                                .children(self.search_hits.iter().enumerate().map(|(i, hit)| {
                                    let is_sel = search_focused && i == self.search_selected;
                                    let open_path = hit.path.clone();
                                    div()
                                        .id(("hit", i))
                                        .px_2()
                                        .py_1()
                                        .rounded_md()
                                        .bg(rgb(if is_sel { BG_ACTIVE } else { BG_ELEV }))
                                        .text_color(rgb(if is_sel { ACCENT } else { TEXT }))
                                        .cursor_pointer()
                                        .hover(|s| s.bg(rgb(BG_HOVER)))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.open_note(&open_path);
                                            cx.notify();
                                        }))
                                        .child(SharedString::from(hit.title.clone()))
                                }))
                            })
                            .when(!has_query, |el| {
                                let mut row_id = 0usize;
                                let mut items = Vec::new();
                                for (folder, notes) in grouped {
                                    let collapsed = self.collapsed_folders.contains(&folder);
                                    let folder_key = folder.clone();
                                    let folder_drop = folder.clone();
                                    let folder_cm = folder.clone();
                                    let label = if folder == "/" {
                                        format!("{} NOTES ({})", if collapsed { "▸" } else { "▾" }, notes.len())
                                    } else {
                                        format!("{} {} ({})", if collapsed { "▸" } else { "▾" }, folder, notes.len())
                                    };
                                    items.push(
                                        div()
                                            .id(("folder", row_id))
                                            .text_xs()
                                            .text_color(rgb(MUTED))
                                            .mt_2()
                                            .px_1()
                                            .rounded_sm()
                                            .cursor_pointer()
                                            .hover(|s| s.text_color(rgb(TEXT)))
                                            .drag_over::<DraggedNote>(move |s, _, _, _| {
                                                s.bg(rgb(pal.bg_active))
                                            })
                                            .on_drop(cx.listener(
                                                move |this, dragged: &DraggedNote, _, cx| {
                                                    let file_name = dragged
                                                        .0
                                                        .rsplit('/')
                                                        .next()
                                                        .unwrap_or(&dragged.0);
                                                    let dest = if folder_drop == "/" {
                                                        file_name.to_string()
                                                    } else {
                                                        format!("{folder_drop}/{file_name}")
                                                    };
                                                    if dest != dragged.0 {
                                                        match this.vault.rename_note_with_links(
                                                            &dragged.0,
                                                            &dest,
                                                            false,
                                                        ) {
                                                            Ok((moved, report)) => {
                                                                for t in &mut this.open_tabs {
                                                                    if t == &dragged.0 {
                                                                        *t = moved.clone();
                                                                    }
                                                                }
                                                                if this.active_path.as_deref()
                                                                    == Some(dragged.0.as_str())
                                                                {
                                                                    this.active_path =
                                                                        Some(moved.clone());
                                                                }
                                                                this.reload_metadata();
                                                                this.save_workspace_state();
                                                                this.status = format!(
                                                                    "Moved → {moved} ({} link updates)",
                                                                    report.total_replacements
                                                                );
                                                            }
                                                            Err(err) => {
                                                                this.status = format!(
                                                                    "Move error: {err}"
                                                                );
                                                            }
                                                        }
                                                        cx.notify();
                                                    }
                                                },
                                            ))
                                            .on_mouse_down(
                                                gpui::MouseButton::Right,
                                                cx.listener(
                                                    move |this, ev: &gpui::MouseDownEvent, _, cx| {
                                                        this.context_menu = Some(
                                                            ContextMenuState {
                                                                x: f32::from(ev.position.x),
                                                                y: f32::from(ev.position.y),
                                                                target: ContextMenuTarget::Folder(
                                                                    folder_cm.clone(),
                                                                ),
                                                            },
                                                        );
                                                        cx.notify();
                                                    },
                                                ),
                                            )
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if !this.collapsed_folders.insert(folder_key.clone()) {
                                                    this.collapsed_folders.remove(&folder_key);
                                                }
                                                cx.notify();
                                            }))
                                            .child(SharedString::from(label))
                                            .into_any_element(),
                                    );
                                    row_id += 1;
                                    if !collapsed {
                                        for note in notes {
                                            let is_active =
                                                active_path.as_deref() == Some(note.path.as_str());
                                            let open_path = note.path.clone();
                                            let name = note
                                                .path
                                                .split('/')
                                                .last()
                                                .unwrap_or(&note.path)
                                                .to_string();
                                            items.push(
                                                div()
                                                    .id(("note", row_id))
                                                    .px_2()
                                                    .py_1()
                                                    .rounded_md()
                                                    .bg(rgb(if is_active {
                                                        BG_ACTIVE
                                                    } else {
                                                        BG_ELEV
                                                    }))
                                                    .text_color(rgb(if is_active {
                                                        ACCENT
                                                    } else {
                                                        TEXT
                                                    }))
                                                    .cursor_pointer()
                                                    .hover(|s| s.bg(rgb(BG_HOVER)))
                                                    .on_drag(
                                                        DraggedNote(open_path.clone()),
                                                        |drag, _, _, cx| {
                                                            cx.new(|_| {
                                                                crate::app::DragBadge(
                                                                    drag.0.clone(),
                                                                )
                                                            })
                                                        },
                                                    )
                                                    .on_click(cx.listener({
                                                        let p = open_path.clone();
                                                        move |this, _, _, cx| {
                                                            this.open_note(&p);
                                                            cx.notify();
                                                        }
                                                    }))
                                                    .on_mouse_down(
                                                        gpui::MouseButton::Right,
                                                        cx.listener(
                                                            move |this, ev: &gpui::MouseDownEvent, _, cx| {
                                                                this.context_menu = Some(
                                                                    ContextMenuState {
                                                                        x: f32::from(ev.position.x),
                                                                        y: f32::from(ev.position.y),
                                                                        target: ContextMenuTarget::Note(
                                                                            open_path.clone(),
                                                                        ),
                                                                    },
                                                                );
                                                                cx.notify();
                                                            },
                                                        ),
                                                    )
                                                    .child(SharedString::from(name))
                                                    .into_any_element(),
                                            );
                                            row_id += 1;
                                        }
                                    }
                                }
                                el.children(items)
                            })
                            .when(!vault_canvases.is_empty(), |el| {
                                el.child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(MUTED))
                                        .mt_3()
                                        .child(SharedString::from(format!(
                                            "CANVASES ({})",
                                            vault_canvases.len()
                                        ))),
                                )
                                .children(vault_canvases.into_iter().enumerate().map(|(ci, c)| {
                                    let cpath = c.path.clone();
                                    let cname = Path::new(&c.path)
                                        .file_stem()
                                        .and_then(|s| s.to_str())
                                        .unwrap_or(&c.path)
                                        .to_string();
                                    let bg_hex = format!(
                                        "#{:06x}",
                                        if self.dark_mode { CODE_BG } else { 0xf4f6fa }
                                    );
                                    let card_hex = format!("#{:06x}", pal.bg_elev);
                                    let border_hex = format!("#{:06x}", pal.accent);
                                    let text_hex = format!("#{:06x}", pal.text);
                                    let accent_hex = format!("#{:06x}", pal.accent_bright);
                                    let muted_hex = format!("#{:06x}", pal.muted);
                                    div()
                                        .id(("canvas-item", ci))
                                        .px_2()
                                        .py_0p5()
                                        .rounded_sm()
                                        .text_xs()
                                        .text_color(rgb(pal.text))
                                        .cursor_pointer()
                                        .hover(|s| s.bg(rgb(pal.bg_hover)))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            match this.vault.read_note(&cpath) {
                                                Ok(raw) => match CanvasFile::from_json(&raw) {
                                                    Ok(canvas) => {
                                                        let svg = render_canvas_svg(
                                                            &canvas,
                                                            &bg_hex,
                                                            &card_hex,
                                                            &border_hex,
                                                            &text_hex,
                                                            &accent_hex,
                                                            &muted_hex,
                                                        );
                                                        let (base_width, base_height) =
                                                            parse_svg_dims(&svg);
                                                        this.mermaid_modal =
                                                            Some(MermaidModalState {
                                                                title: format!(
                                                                    "canvas · {cpath} ({} nodes, {} edges)",
                                                                    canvas.nodes.len(),
                                                                    canvas.edges.len()
                                                                ),
                                                                source: raw,
                                                                svg_bytes: svg.into_bytes(),
                                                                base_width,
                                                                base_height,
                                                                zoom: 1.0,
                                                                pan_x: 0.0,
                                                                pan_y: 0.0,
                                                                is_panning: false,
                                                                last_pan_pos: None,
                                                                show_source: false,
                                                            });
                                                    }
                                                    Err(err) => {
                                                        this.status =
                                                            format!("Canvas parse error: {err}");
                                                    }
                                                },
                                                Err(err) => {
                                                    this.status =
                                                        format!("Canvas read error: {err}");
                                                }
                                            }
                                            cx.notify();
                                        }))
                                        .child(SharedString::from(format!("⬡ {cname}")))
                                }))
                            })
                            .when(!vault_templates.is_empty(), |el| {
                                el.child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(MUTED))
                                        .mt_3()
                                        .child(SharedString::from(format!(
                                            "TEMPLATES ({})",
                                            vault_templates.len()
                                        ))),
                                )
                                .children(vault_templates.into_iter().enumerate().map(|(ti, tpl)| {
                                    let tpl_path = tpl.path.clone();
                                    let tpl_name = tpl.name.clone();
                                    let tpl_label = format!("◫ {}", tpl.name);
                                    div()
                                        .id(("tpl-item", ti))
                                        .px_2()
                                        .py_0p5()
                                        .rounded_sm()
                                        .text_xs()
                                        .text_color(rgb(pal.text))
                                        .cursor_pointer()
                                        .hover(|s| s.bg(rgb(pal.bg_hover)))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            let title = this
                                                .active_path
                                                .as_deref()
                                                .and_then(|p| Path::new(p).file_stem())
                                                .and_then(|s| s.to_str())
                                                .unwrap_or("Untitled")
                                                .to_string();
                                            match load_and_render_template(
                                                &this.vault,
                                                &tpl_path,
                                                &title,
                                            ) {
                                                Ok(rendered) => {
                                                    this.buffer.insert_str(&rendered);
                                                    this.mark_edited();
                                                    this.status = format!(
                                                        "Inserted template {tpl_name}"
                                                    );
                                                }
                                                Err(err) => {
                                                    this.status = format!("Template error: {err}");
                                                }
                                            }
                                            cx.notify();
                                        }))
                                        .child(SharedString::from(tpl_label))
                                }))
                            })
                            .when(!self.bookmarks.notes.is_empty(), |el| {
                                el.child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(MUTED))
                                        .mt_3()
                                        .child(SharedString::from(format!(
                                            "BOOKMARKS ({})",
                                            self.bookmarks.notes.len()
                                        ))),
                                )
                                .children(self.bookmarks.notes.clone().into_iter().enumerate().map(
                                    |(bi, bp)| {
                                        let open_p = bp.clone();
                                        let label = Path::new(&bp)
                                            .file_stem()
                                            .and_then(|s| s.to_str())
                                            .unwrap_or(&bp)
                                            .to_string();
                                        div()
                                            .id(("bm-note", bi))
                                            .px_2()
                                            .py_0p5()
                                            .rounded_sm()
                                            .text_xs()
                                            .text_color(rgb(pal.text))
                                            .cursor_pointer()
                                            .hover(|s| s.bg(rgb(pal.bg_hover)))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.open_note(&open_p);
                                                cx.notify();
                                            }))
                                            .child(SharedString::from(format!("★ {label}")))
                                    },
                                ))
                            })
                            .when(!self.tags.is_empty(), |el| {
                                let tag_tree = build_tag_tree(&self.tags);
                                let mut flat_tags: Vec<(usize, String, String, usize)> = Vec::new();
                                fn flatten_tags(
                                    nodes: &[gph_core::TagTreeNode],
                                    depth: usize,
                                    out: &mut Vec<(usize, String, String, usize)>,
                                ) {
                                    for n in nodes {
                                        out.push((depth, n.name.clone(), n.full_path.clone(), n.count));
                                        flatten_tags(&n.children, depth + 1, out);
                                    }
                                }
                                flatten_tags(&tag_tree, 0, &mut flat_tags);
                                el.child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(MUTED))
                                        .mt_3()
                                        .child(SharedString::from(format!(
                                            "TAGS ({})",
                                            self.tags.len()
                                        ))),
                                )
                                .child(div().flex().flex_col().gap_0p5().children(
                                    flat_tags.into_iter().take(40).enumerate().map(
                                        |(i, (depth, name, full_path, count))| {
                                            let tag_query = full_path;
                                            div()
                                                .id(("tag", i))
                                                .pl(px(6.0 + depth as f32 * 12.0))
                                                .pr_2()
                                                .py_0p5()
                                                .rounded_sm()
                                                .text_xs()
                                                .flex()
                                                .flex_row()
                                                .justify_between()
                                                .text_color(rgb(TAG_COLOR))
                                                .cursor_pointer()
                                                .hover(|s| s.bg(rgb(BG_HOVER)))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.search_query = tag_query.clone();
                                                    this.focus_area = FocusArea::Search;
                                                    this.update_search();
                                                    cx.notify();
                                                }))
                                                .child(SharedString::from(format!("#{name}")))
                                                .child(
                                                    div()
                                                        .text_color(rgb(MUTED))
                                                        .child(SharedString::from(format!("{count}"))),
                                                )
                                        },
                                    ),
                                ))
                            }),
                    )
                    .when_some(
                        crate::widgets::scrollbar_overlay(
                            "sb-sidebar",
                            &self.sidebar_scroll,
                            pal,
                            cx.listener(|this, ev: &gpui::MouseDownEvent, _, cx| {
                                this.scroll_drag = Some(ScrollDragTarget::Sidebar);
                                crate::widgets::scroll_handle_to_y(
                                    &this.sidebar_scroll,
                                    f32::from(ev.position.y),
                                );
                                cx.stop_propagation();
                                cx.notify();
                            }),
                        ),
                        |el, bar| el.child(bar),
                    ),
            ))
            // Draggable left sidebar resize handle
            .when(self.show_left, |el| {
                el.child(
                    div()
                        .id("resize-left")
                        .w(px(4.))
                        .h_full()
                        .cursor_col_resize()
                        .hover(|s| s.bg(rgb(pal.accent)))
                        .on_mouse_down(
                            gpui::MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                this.resize_drag = Some(ResizeDrag::Left);
                                cx.notify();
                            }),
                        ),
                )
            })
            // Center editor / preview pane
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .when(!self.open_tabs.is_empty(), |col| {
                        col.child(
                            div()
                                .h(px(30.))
                                .w_full()
                                .px_2()
                                .bg(rgb(ribbon_bg))
                                .border_b_1()
                                .border_color(rgb(pal.border))
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_1()
                                .overflow_hidden()
                                .child(
                                    div()
                                        .id("nav-back")
                                        .px_1p5()
                                        .py_0p5()
                                        .rounded_sm()
                                        .text_xs()
                                        .text_color(rgb(if self.history_back.is_empty() {
                                            0x4b5263
                                        } else {
                                            pal.text
                                        }))
                                        .cursor_pointer()
                                        .hover(|s| s.bg(rgb(pal.bg_hover)))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.navigate_back();
                                            cx.notify();
                                        }))
                                        .child("‹"),
                                )
                                .child(
                                    div()
                                        .id("nav-fwd")
                                        .px_1p5()
                                        .py_0p5()
                                        .rounded_sm()
                                        .text_xs()
                                        .text_color(rgb(if self.history_forward.is_empty() {
                                            0x4b5263
                                        } else {
                                            pal.text
                                        }))
                                        .cursor_pointer()
                                        .hover(|s| s.bg(rgb(pal.bg_hover)))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.navigate_forward();
                                            cx.notify();
                                        }))
                                        .child("›"),
                                )
                                .children(self.open_tabs.clone().into_iter().enumerate().map(
                                    |(ti, tab_path)| {
                                        let is_active =
                                            self.active_path.as_deref() == Some(tab_path.as_str());
                                        let label = Path::new(&tab_path)
                                            .file_stem()
                                            .and_then(|s| s.to_str())
                                            .unwrap_or(&tab_path)
                                            .to_string();
                                        let open_p = tab_path.clone();
                                        let cm_tab_p = tab_path.clone();
                                        let close_p = tab_path;
                                        div()
                                            .id(("tab-item", ti))
                                            .px_2p5()
                                            .py_0p5()
                                            .rounded_t_md()
                                            .bg(rgb(if is_active { pal.bg } else { ribbon_bg }))
                                            .border_1()
                                            .border_color(rgb(if is_active {
                                                pal.border
                                            } else {
                                                ribbon_bg
                                            }))
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap_1p5()
                                            .text_xs()
                                            .text_color(rgb(if is_active {
                                                pal.text
                                            } else {
                                                pal.muted
                                            }))
                                            .cursor_pointer()
                                            .hover(|s| s.bg(rgb(pal.bg_hover)))
                                            .on_drag(DraggedTab(ti), {
                                                let drag_label = label.clone();
                                                move |_, _, _, cx| {
                                                    cx.new(|_| {
                                                        crate::app::DragBadge(drag_label.clone())
                                                    })
                                                }
                                            })
                                            .drag_over::<DraggedTab>(move |s, _, _, _| {
                                                s.border_color(rgb(pal.accent))
                                            })
                                            .on_drop(cx.listener(
                                                move |this, dragged: &DraggedTab, _, cx| {
                                                    let from = dragged.0;
                                                    let to = ti;
                                                    if from != to
                                                        && from < this.open_tabs.len()
                                                        && to < this.open_tabs.len()
                                                    {
                                                        let moved = this.open_tabs.remove(from);
                                                        this.open_tabs.insert(to, moved);
                                                        this.save_workspace_state();
                                                        cx.notify();
                                                    }
                                                },
                                            ))
                                            .on_mouse_down(
                                                gpui::MouseButton::Right,
                                                cx.listener(
                                                    move |this, ev: &gpui::MouseDownEvent, _, cx| {
                                                        this.context_menu = Some(
                                                            ContextMenuState {
                                                                x: f32::from(ev.position.x),
                                                                y: f32::from(ev.position.y),
                                                                target: ContextMenuTarget::Tab(
                                                                    cm_tab_p.clone(),
                                                                ),
                                                            },
                                                        );
                                                        cx.notify();
                                                    },
                                                ),
                                            )
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.open_note(&open_p);
                                                cx.notify();
                                            }))
                                            .child(SharedString::from(label))
                                            .child(
                                                div()
                                                    .id(("tab-close", ti))
                                                    .text_color(rgb(pal.muted))
                                                    .hover(|s| s.text_color(rgb(0xf87171)))
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        cx.stop_propagation();
                                                        this.close_tab(&close_p);
                                                        cx.notify();
                                                    }))
                                                    .child("×"),
                                            )
                                    },
                                )),
                        )
                    })
                    .child(
                        div()
                            .px_4()
                            .py_2()
                            .bg(rgb(BG_ELEV))
                            .border_b_1()
                            .border_color(rgb(BORDER))
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(SharedString::from(note_header))
                                    .when(self.buffer.dirty, |el| {
                                        el.child(div().text_color(rgb(WARN)).text_xs().child("●"))
                                    })
                                    .when_some(self.active_path.clone(), |el, ap| {
                                        let pinned = self.bookmarks.is_note_pinned(&ap);
                                        el.child(
                                            div()
                                                .id("toggle-bookmark")
                                                .px_1()
                                                .rounded_sm()
                                                .text_xs()
                                                .text_color(rgb(if pinned {
                                                    0xfbbf24
                                                } else {
                                                    pal.muted
                                                }))
                                                .cursor_pointer()
                                                .hover(|s| s.bg(rgb(pal.bg_hover)))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    let now_pinned =
                                                        this.bookmarks.toggle_note(&ap);
                                                    let _ = this
                                                        .bookmarks
                                                        .save_for_vault(this.vault.root());
                                                    this.status = if now_pinned {
                                                        format!("Pinned {ap}")
                                                    } else {
                                                        format!("Unpinned {ap}")
                                                    };
                                                    cx.notify();
                                                }))
                                                .child(if pinned { "★" } else { "☆" }),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .flex()
                                            .border_1()
                                            .border_color(rgb(BORDER))
                                            .rounded_md()
                                            .overflow_hidden()
                                            .child(mode_btn("m-edit", "Edit", self.view_mode == ViewMode::Edit).on_click(cx.listener(|this, _, _, cx| {
                                                this.view_mode = ViewMode::Edit;
                                                cx.notify();
                                            })))
                                            .child(mode_btn("m-live", "Live", self.view_mode == ViewMode::LivePreview).on_click(cx.listener(|this, _, _, cx| {
                                                this.view_mode = ViewMode::LivePreview;
                                                cx.notify();
                                            })))
                                            .child(mode_btn("m-split", "Split", self.view_mode == ViewMode::Split).on_click(cx.listener(|this, _, _, cx| {
                                                this.view_mode = ViewMode::Split;
                                                cx.notify();
                                            })))
                                            .child(mode_btn("m-preview", "Preview", self.view_mode == ViewMode::Preview).on_click(cx.listener(|this, _, _, cx| {
                                                this.view_mode = ViewMode::Preview;
                                                cx.notify();
                                            }))),
                                    )
                                    .when(self.active_path.is_some(), |el| {
                                        el.child(
                                            action_btn("btn-rename", "Rename").on_click(cx.listener(
                                                |this, _, _, cx| {
                                                    if let Some(p) = this.active_path.clone() {
                                                        this.rename_input = p;
                                                        this.focus_area = FocusArea::RenameNote;
                                                        this.confirm_delete = false;
                                                        cx.notify();
                                                    }
                                                },
                                            )),
                                        )
                                        .child(
                                            action_btn(
                                                "btn-delete",
                                                if self.confirm_delete {
                                                    "Confirm?"
                                                } else {
                                                    "Delete"
                                                },
                                            )
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                if this.confirm_delete {
                                                    this.delete_active_note();
                                                } else {
                                                    this.confirm_delete = true;
                                                    this.status = "Click Confirm? to delete note permanently"
                                                        .to_string();
                                                }
                                                cx.notify();
                                            })),
                                        )
                                    })
                                    .child(
                                        action_btn("btn-save", "Save").on_click(cx.listener(
                                            |this, _, _, cx| {
                                                this.save_active_note();
                                                cx.notify();
                                            },
                                        )),
                                    ),
                            ),
                    )
                    .when(!parsed_props.is_empty(), |bar| {
                        bar.child(
                            div()
                                .px_4()
                                .py_1p5()
                                .bg(rgb(pal.bg_elev))
                                .border_b_1()
                                .border_color(rgb(pal.border))
                                .flex()
                                .flex_row()
                                .flex_wrap()
                                .items_center()
                                .gap_1p5()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(pal.muted))
                                        .mr_1()
                                        .child("PROPERTIES"),
                                )
                                .children(parsed_props.into_iter().enumerate().map(|(pi, prop)| {
                                    let rm_key = prop.key.clone();
                                    div()
                                        .px_2()
                                        .py_0p5()
                                        .rounded_sm()
                                        .bg(rgb(pal.bg))
                                        .border_1()
                                        .border_color(rgb(pal.border))
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap_1p5()
                                        .text_xs()
                                        .child(
                                            div()
                                                .text_color(rgb(pal.tag))
                                                .child(SharedString::from(format!("{}:", prop.key))),
                                        )
                                        .child(
                                            div()
                                                .text_color(rgb(pal.text))
                                                .child(SharedString::from(prop.value)),
                                        )
                                        .child(
                                            div()
                                                .id(("prop-rm", pi))
                                                .text_color(rgb(pal.muted))
                                                .cursor_pointer()
                                                .hover(|s| s.text_color(rgb(0xf87171)))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    let cur = this.buffer.to_markdown();
                                                    let updated =
                                                        remove_frontmatter_property(&cur, &rm_key);
                                                    this.buffer =
                                                        EditorBuffer::from_markdown(&updated);
                                                    this.mark_edited();
                                                    this.save_active_note();
                                                    this.status = format!("Removed property {rm_key}");
                                                    cx.notify();
                                                }))
                                                .child("×"),
                                        )
                                })),
                        )
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .flex()
                            .flex_row()
                            .when(self.view_mode != ViewMode::Preview, |el| {
                                let viewport_w = f32::from(window.viewport_size().width);
                                let left_w = 40.0 + if self.show_left { self.left_width + 4.0 } else { 0.0 };
                                let right_w = if self.show_right { self.right_width + 4.0 } else { 0.0 };
                                let center_w = (viewport_w - left_w - right_w).max(240.0);
                                let editor_pane = self.render_editor_pane(cx);
                                if self.view_mode == ViewMode::Split {
                                    let ed_w = ((center_w - 4.0) * self.split_ratio).max(160.0);
                                    el.child(div().w(px(ed_w)).h_full().min_h_0().flex().child(editor_pane))
                                } else {
                                    el.child(editor_pane)
                                }
                            })
                            .when(self.view_mode == ViewMode::Split, |el| {
                                el.child(
                                    div()
                                        .id("resize-center")
                                        .w(px(4.))
                                        .h_full()
                                        .bg(rgb(BORDER))
                                        .cursor_col_resize()
                                        .hover(|s| s.bg(rgb(pal.accent)))
                                        .on_mouse_down(
                                            gpui::MouseButton::Left,
                                            cx.listener(|this, _, _, cx| {
                                                this.resize_drag = Some(ResizeDrag::Center);
                                                cx.notify();
                                            }),
                                        ),
                                )
                            })
                            .when(
                                self.view_mode == ViewMode::Preview
                                    || self.view_mode == ViewMode::Split,
                                |el| {
                                    if self.view_mode == ViewMode::Split {
                                        if let Some(sec_path) = self.pinned_split_path.clone() {
                                            if let Ok(sec_raw) = self.vault.read_note(&sec_path) {
                                                let sec_label = sec_path.clone();
                                                let sec_blocks = parse_preview_blocks(&sec_raw);
                                                return el.child(
                                                    div()
                                                        .flex_1()
                                                        .min_h_0()
                                                        .min_w_0()
                                                        .h_full()
                                                        .flex()
                                                        .flex_col()
                                                        .bg(rgb(pal.bg))
                                                        .child(
                                                            div()
                                                                .px_4()
                                                                .py_1()
                                                                .bg(rgb(pal.bg_elev))
                                                                .border_b_1()
                                                                .border_color(rgb(pal.border))
                                                                .flex()
                                                                .flex_row()
                                                                .items_center()
                                                                .justify_between()
                                                                .text_xs()
                                                                .text_color(rgb(pal.muted))
                                                                .child(SharedString::from(format!(
                                                                    "Split: {sec_label}"
                                                                )))
                                                                .child(
                                                                    div()
                                                                        .id("unpin-split-btn")
                                                                        .cursor_pointer()
                                                                        .hover(|s| {
                                                                            s.text_color(rgb(pal.text))
                                                                        })
                                                                        .on_click(cx.listener(
                                                                            |this, _, _, cx| {
                                                                                this.pinned_split_path =
                                                                                    None;
                                                                                cx.notify();
                                                                            },
                                                                        ))
                                                                        .child("×"),
                                                                ),
                                                        )
                                                        .child(
                                                            div()
                                                                .id("split-sec-scroll")
                                                                .flex_1()
                                                                .min_h_0()
                                                                .overflow_y_scroll()
                                                                .p_6()
                                                                .flex()
                                                                .flex_col()
                                                                .gap_2()
                                                                .children(
                                                                    sec_blocks.into_iter().map(
                                                                        |b| match b {
                                                                            PreviewBlock::Heading {
                                                                                text,
                                                                                ..
                                                                            } => div()
                                                                                .font_weight(
                                                                                    FontWeight::BOLD,
                                                                                )
                                                                                .text_color(rgb(
                                                                                    pal.text,
                                                                                ))
                                                                                .child(
                                                                                    SharedString::from(
                                                                                        text,
                                                                                    ),
                                                                                ),
                                                                            PreviewBlock::Paragraph {
                                                                                spans,
                                                                            } => div()
                                                                                .whitespace_normal()
                                                                                .text_color(rgb(
                                                                                    pal.text,
                                                                                ))
                                                                                .child(
                                                                                    SharedString::from(
                                                                                        preview::spans_to_plain(&spans),
                                                                                    ),
                                                                                ),
                                                                            PreviewBlock::CodeBlock {
                                                                                text,
                                                                                ..
                                                                            } => div()
                                                                                .p_2()
                                                                                .rounded_md()
                                                                                .bg(rgb(CODE_BG))
                                                                                .font_family("Menlo")
                                                                                .text_xs()
                                                                                .text_color(rgb(
                                                                                    pal.text,
                                                                                ))
                                                                                .child(
                                                                                    SharedString::from(
                                                                                        text,
                                                                                    ),
                                                                                ),
                                                                            _ => div(),
                                                                        },
                                                                    ),
                                                                ),
                                                        ),
                                                );
                                            }
                                        }
                                    }
                                    let viewport_w = f32::from(window.viewport_size().width);
                                    let left_w = 40.0 + if self.show_left { self.left_width + 4.0 } else { 0.0 };
                                    let right_w = if self.show_right { self.right_width + 4.0 } else { 0.0 };
                                    let center_w = (viewport_w - left_w - right_w).max(240.0);
                                    let pane_w = if self.view_mode == ViewMode::Split {
                                        (center_w - 4.0) * (1.0 - self.split_ratio)
                                    } else {
                                        center_w
                                    };
                                    let embed_max_w = (pane_w - 48.0 - 18.0).max(160.0);
                                    el.child(self.render_preview_pane(embed_max_w, cx))
                                },
                            ),
                    )
                    .child(
                        div()
                            .px_3()
                            .py_1()
                            .bg(rgb(ribbon_bg))
                            .border_t_1()
                            .border_color(rgb(pal.border))
                            .flex()
                            .items_center()
                            .justify_between()
                            .text_xs()
                            .text_color(rgb(pal.muted))
                            .child(SharedString::from(self.status.clone()))
                            .child(SharedString::from(format!(
                                "{word_count} words · {char_count} chars"
                            ))),
                    ),
            )
            // Draggable right panel resize handle
            .when(self.show_right, |el| {
                el.child(
                    div()
                        .id("resize-right")
                        .w(px(4.))
                        .h_full()
                        .cursor_col_resize()
                        .hover(|s| s.bg(rgb(pal.accent)))
                        .on_mouse_down(
                            gpui::MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                this.resize_drag = Some(ResizeDrag::Right);
                                cx.notify();
                            }),
                        ),
                )
            })
            // Right backlinks & outgoing links panel
            .when(self.show_right, |el| el.child(
                div()
                    .w(px(self.right_width))
                    .relative()
                    .h_full()
                    .bg(rgb(BG_ELEV))
                    .border_l_1()
                    .border_color(rgb(BORDER))
                    .flex()
                    .flex_col()
                    .p_3()
                    .child(
                        div()
                            .id("links-scroll")
                            .track_scroll(&self.links_scroll)
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .gap_1()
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
                                            .child("AI TOOLS"),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .flex_wrap()
                                            .gap_1()
                                            .child(action_btn("ai-proofread-btn", "Proofread").on_click(
                                                cx.listener(|this, _, _, cx| {
                                                    this.run_ai_proofread(cx);
                                                    cx.notify();
                                                }),
                                            ))
                                            .child(action_btn("ai-verify-btn", "Verify").on_click(
                                                cx.listener(|this, _, _, cx| {
                                                    this.run_ai_verify(cx);
                                                    cx.notify();
                                                }),
                                            ))
                                            .child(action_btn("ai-mermaid-btn", "Diagram").on_click(
                                                cx.listener(|this, _, _, cx| {
                                                    this.run_ai_note_to_mermaid(cx);
                                                    cx.notify();
                                                }),
                                            ))
                                            .child(action_btn("ai-digest-btn", "Digest").on_click(
                                                cx.listener(|this, _, _, cx| {
                                                    this.run_ai_digest(cx);
                                                    cx.notify();
                                                }),
                                            )),
                                    ),
                            )
                            .when_some(self.ai_digest_output.clone(), |el, digest| {
                                let insert_body = format!("\n\n## Weekly Digest\n\n{digest}\n");
                                el.child(
                                    div()
                                        .p_2()
                                        .mb_2()
                                        .rounded_md()
                                        .bg(rgb(pal.bg))
                                        .border_1()
                                        .border_color(rgb(pal.border))
                                        .flex()
                                        .flex_col()
                                        .gap_1()
                                        .text_xs()
                                        .child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .justify_between()
                                                .child(
                                                    div()
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(rgb(pal.accent))
                                                        .child("Weekly Digest"),
                                                )
                                                .child(
                                                    action_btn("ai-digest-insert", "Insert")
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                this.buffer.move_doc_end(false);
                                                                this.buffer
                                                                    .insert_str(&insert_body);
                                                                this.mark_edited();
                                                                this.ai_digest_output = None;
                                                                cx.notify();
                                                            },
                                                        )),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .text_color(rgb(pal.text))
                                                .whitespace_normal()
                                                .child(SharedString::from(digest)),
                                        ),
                                )
                            })
                            .when_some(self.ai_verify_result.clone(), |el, vr| {
                                let mut all_sources = Vec::new();
                                for r in &vr.reports {
                                    for s in &r.sources {
                                        if !all_sources.iter().any(|x: &gph_core::ai::GroundingSource| x.url == s.url) {
                                            all_sources.push(s.clone());
                                        }
                                    }
                                }
                                let sources_for_btn = all_sources.clone();
                                el.child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap_1p5()
                                        .mb_2()
                                        .when(!all_sources.is_empty(), |box_el| {
                                            box_el.child(
                                                action_btn("ai-insert-src", "Insert Sources")
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        let sec = gph_core::ai::verify::format_sources_section(&sources_for_btn);
                                                        this.buffer.move_doc_end(false);
                                                        this.buffer.insert_str(&sec);
                                                        this.mark_edited();
                                                        this.status = format!("Inserted {} source(s)", sources_for_btn.len());
                                                        cx.notify();
                                                    })),
                                            )
                                        })
                                        .children(vr.reports.into_iter().map(|rep| {
                                            let badge_col = match rep.verdict {
                                                gph_core::ai::verify::ClaimVerdict::Supported => 0x4ade80,
                                                gph_core::ai::verify::ClaimVerdict::PartiallySupported => 0xfbbf24,
                                                gph_core::ai::verify::ClaimVerdict::Disputed => 0xf87171,
                                                gph_core::ai::verify::ClaimVerdict::InsufficientEvidence => 0x94a3b8,
                                            };
                                            div()
                                                .p_2()
                                                .rounded_md()
                                                .bg(rgb(pal.bg))
                                                .border_1()
                                                .border_color(rgb(pal.border))
                                                .flex()
                                                .flex_col()
                                                .gap_0p5()
                                                .text_xs()
                                                .child(
                                                    div()
                                                        .text_color(rgb(badge_col))
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .child(SharedString::from(rep.verdict.label())),
                                                )
                                                .child(
                                                    div()
                                                        .text_color(rgb(pal.text))
                                                        .child(SharedString::from(rep.claim)),
                                                )
                                                .child(
                                                    div()
                                                        .text_color(rgb(pal.muted))
                                                        .child(SharedString::from(rep.explanation)),
                                                )
                                        })),
                                )
                            })
                            .when(!self.ai_proofread_edits.is_empty(), |el| {
                                let edits = self.ai_proofread_edits.clone();
                                el.child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap_1p5()
                                        .mb_2()
                                        .children(edits.into_iter().enumerate().map(|(ei, ed)| {
                                            let accept_ed = ed.clone();
                                            div()
                                                .p_2()
                                                .rounded_md()
                                                .bg(rgb(pal.bg))
                                                .border_1()
                                                .border_color(rgb(pal.border))
                                                .flex()
                                                .flex_col()
                                                .gap_1()
                                                .text_xs()
                                                .child(
                                                    div()
                                                        .text_color(rgb(pal.muted))
                                                        .child(SharedString::from(ed.reason)),
                                                )
                                                .child(
                                                    div()
                                                        .text_color(rgb(0xf87171))
                                                        .child(SharedString::from(format!(
                                                            "- {}",
                                                            ed.original
                                                        ))),
                                                )
                                                .child(
                                                    div()
                                                        .text_color(rgb(0x4ade80))
                                                        .child(SharedString::from(format!(
                                                            "+ {}",
                                                            ed.replacement
                                                        ))),
                                                )
                                                .child(
                                                    div()
                                                        .flex()
                                                        .flex_row()
                                                        .gap_1()
                                                        .child(
                                                            div()
                                                                .id(("ai-acc", ei))
                                                                .px_2()
                                                                .py_1()
                                                                .rounded_md()
                                                                .bg(rgb(pal.bg_hover))
                                                                .border_1()
                                                                .border_color(rgb(pal.border))
                                                                .text_xs()
                                                                .text_color(rgb(0x4ade80))
                                                                .cursor_pointer()
                                                                .hover(|s| s.border_color(rgb(pal.accent)))
                                                                .child("Accept")
                                                                .on_click(cx.listener(
                                                                    move |this, _, _, cx| {
                                                                        let matches = this
                                                                            .buffer
                                                                            .find_matches(
                                                                                &accept_ed.original,
                                                                            );
                                                                        if let Some(&(r, s, e)) =
                                                                            matches.first()
                                                                        {
                                                                            this.buffer
                                                                                .replace_match(
                                                                                    r,
                                                                                    s,
                                                                                    e,
                                                                                    &accept_ed
                                                                                        .replacement,
                                                                                );
                                                                            this.mark_edited();
                                                                        }
                                                                        if ei
                                                                            < this
                                                                                .ai_proofread_edits
                                                                                .len()
                                                                        {
                                                                            this.ai_proofread_edits
                                                                                .remove(ei);
                                                                        }
                                                                        cx.notify();
                                                                    },
                                                                )),
                                                        )
                                                        .child(
                                                            div()
                                                                .id(("ai-rej", ei))
                                                                .px_2()
                                                                .py_1()
                                                                .rounded_md()
                                                                .bg(rgb(pal.bg_hover))
                                                                .border_1()
                                                                .border_color(rgb(pal.border))
                                                                .text_xs()
                                                                .text_color(rgb(0xf87171))
                                                                .cursor_pointer()
                                                                .hover(|s| s.border_color(rgb(pal.accent)))
                                                                .child("Reject")
                                                                .on_click(cx.listener(
                                                                    move |this, _, _, cx| {
                                                                        if ei
                                                                            < this
                                                                                .ai_proofread_edits
                                                                                .len()
                                                                        {
                                                                            this.ai_proofread_edits
                                                                                .remove(ei);
                                                                        }
                                                                        cx.notify();
                                                                    },
                                                                )),
                                                        ),
                                                )
                                        })),
                                )
                            })
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(MUTED))
                                    .child(SharedString::from(format!(
                                        "BACKLINKS ({})",
                                        backlinks.len()
                                    ))),
                            )
                            .when(backlinks.is_empty(), |el| {
                                el.child(div().text_xs().text_color(rgb(0x5b6274)).child("None yet"))
                            })
                            .children(backlinks.into_iter().enumerate().map(|(idx, b)| {
                                let target = b.note_path.clone();
                                let ctx_snippet = b.context.clone();
                                div()
                                    .id(("backlink", idx))
                                    .px_2()
                                    .py_1()
                                    .rounded_md()
                                    .flex()
                                    .flex_col()
                                    .gap_0p5()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgb(BG_HOVER)))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.open_note(&target);
                                        cx.notify();
                                    }))
                                    .child(SharedString::from(format!("← {}", b.note_path)))
                                    .when_some(ctx_snippet, |el, snip| {
                                        el.child(
                                            div()
                                                .text_xs()
                                                .text_color(rgb(MUTED))
                                                .child(SharedString::from(snip)),
                                        )
                                    })
                            }))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(MUTED))
                                    .mt_3()
                                    .child(SharedString::from(format!(
                                        "OUTGOING ({})",
                                        outgoing.len()
                                    ))),
                            )
                            .when(outgoing.is_empty(), |el| {
                                el.child(div().text_xs().text_color(rgb(0x5b6274)).child("None yet"))
                            })
                            .children(outgoing.into_iter().enumerate().map(|(idx, o)| {
                                let target = o.target_raw.clone();
                                let color = if o.target_path.is_some() { TEXT } else { MUTED };
                                div()
                                    .id(("outlink", idx))
                                    .px_2()
                                    .py_1()
                                    .rounded_md()
                                    .text_color(rgb(color))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgb(BG_HOVER)))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.open_wiki_link(&target);
                                        cx.notify();
                                    }))
                                    .child(SharedString::from(format!("→ [[{}]]", o.target_raw)))
                            }))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(MUTED))
                                    .mt_3()
                                    .child(SharedString::from(format!(
                                        "UNLINKED MENTIONS ({})",
                                        self.mentions.len()
                                    ))),
                            )
                            .when(self.mentions.is_empty(), |el| {
                                el.child(div().text_xs().text_color(rgb(0x5b6274)).child("None found"))
                            })
                            .children(self.mentions.clone().into_iter().enumerate().map(
                                |(idx, m)| {
                                    let open_p = m.note_path.clone();
                                    let hit_for_btn = m.clone();
                                    div()
                                        .p_2()
                                        .rounded_md()
                                        .bg(rgb(pal.bg))
                                        .border_1()
                                        .border_color(rgb(pal.border))
                                        .flex()
                                        .flex_col()
                                        .gap_1()
                                        .child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .justify_between()
                                                .gap_1()
                                                .child(
                                                    div()
                                                        .id(("mention-open", idx))
                                                        .text_xs()
                                                        .font_weight(FontWeight::MEDIUM)
                                                        .text_color(rgb(pal.text))
                                                        .cursor_pointer()
                                                        .hover(|s| s.text_color(rgb(pal.accent)))
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                this.open_note(&open_p);
                                                                cx.notify();
                                                            },
                                                        ))
                                                        .child(SharedString::from(format!(
                                                            "{}:{}",
                                                            m.title, m.line_number
                                                        ))),
                                                )
                                                .child(
                                                    div()
                                                        .id(("mention-link", idx))
                                                        .px_1p5()
                                                        .py_0p5()
                                                        .rounded_sm()
                                                        .bg(rgb(pal.bg_active))
                                                        .text_xs()
                                                        .text_color(rgb(pal.accent_bright))
                                                        .cursor_pointer()
                                                        .hover(|s| s.bg(rgb(pal.bg_hover)))
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                this.linkify_mention_hit(
                                                                    &hit_for_btn,
                                                                );
                                                                cx.notify();
                                                            },
                                                        ))
                                                        .child("Link"),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(rgb(pal.muted))
                                                .child(SharedString::from(m.snippet)),
                                        )
                                },
                            ))
                            .child({
                                let headings = extract_headings(&self.buffer.to_markdown());
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .mt_3()
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(MUTED))
                                            .child(SharedString::from(format!(
                                                "OUTLINE ({})",
                                                headings.len()
                                            ))),
                                    )
                                    .when(headings.is_empty(), |el| {
                                        el.child(
                                            div()
                                                .text_xs()
                                                .text_color(rgb(0x5b6274))
                                                .child("No headings"),
                                        )
                                    })
                                    .children(headings.into_iter().enumerate().map(|(hi, h)| {
                                        let target_row = h.line.saturating_sub(1);
                                        let indent = (h.level.saturating_sub(1)) as f32 * 10.0;
                                        div()
                                            .id(("outline-h", hi))
                                            .pl(px(4.0 + indent))
                                            .pr_2()
                                            .py_0p5()
                                            .rounded_sm()
                                            .text_xs()
                                            .text_color(rgb(if h.level <= 2 {
                                                pal.text
                                            } else {
                                                pal.muted
                                            }))
                                            .cursor_pointer()
                                            .hover(|s| s.bg(rgb(pal.bg_hover)))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.focus_area = FocusArea::Editor;
                                                this.buffer.set_cursor(target_row, 0, false);
                                                cx.notify();
                                            }))
                                            .child(SharedString::from(h.text))
                                    }))
                            }),
                    )
                    .when_some(
                        crate::widgets::scrollbar_overlay(
                            "sb-links",
                            &self.links_scroll,
                            pal,
                            cx.listener(|this, ev: &gpui::MouseDownEvent, _, cx| {
                                this.scroll_drag = Some(ScrollDragTarget::Links);
                                crate::widgets::scroll_handle_to_y(
                                    &this.links_scroll,
                                    f32::from(ev.position.y),
                                );
                                cx.stop_propagation();
                                cx.notify();
                            }),
                        ),
                        |el, bar| el.child(bar),
                    ),
            ))
            )
            .when(self.show_settings, |el| {
                el.child(self.render_settings_modal(pal, cx))
            })
            .when(self.mermaid_modal.is_some(), |el| {
                el.child(self.render_mermaid_modal(pal, cx))
            })
            .when(self.show_graph, |el| {
                el.child(self.render_graph_modal(pal, cx))
            })
            .when(self.focus_area == FocusArea::CommandPalette, |el| {
                el.child(self.render_command_palette(pal, cx))
            })
            .when_some(self.context_menu.clone(), |el, menu| {
                el.child(self.render_context_menu(&menu, pal, cx))
            })
    }
}

fn parse_json_number(raw: &str, key: &str) -> Option<f32> {
    let start = raw.find(key)? + key.len();
    let num: String = raw[start..]
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    num.parse::<f32>().ok()
}

pub(crate) struct DragBadge(pub(crate) String);

impl Render for DragBadge {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let name = self.0.rsplit('/').next().unwrap_or(&self.0).to_string();
        div()
            .px_2()
            .py_1()
            .rounded_md()
            .bg(rgb(BG_ACTIVE))
            .border_1()
            .border_color(rgb(ACCENT))
            .text_xs()
            .text_color(rgb(TEXT))
            .shadow_md()
            .child(SharedString::from(name))
    }
}

