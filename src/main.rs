mod editor;
mod editor_element;
mod ime;
mod preview;

use std::collections::{BTreeMap, HashSet};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};

use editor::{is_rtl_line, EditorBuffer};
use gpui::{
    div, img, point, prelude::*, px, rgb, size, App, Bounds, ClipboardItem, Context, FocusHandle,
    FontWeight, Image, ImageFormat, KeyDownEvent, ObjectFit, PathPromptOptions, SharedString,
    TitlebarOptions, Window, WindowBounds, WindowOptions,
};
use gph_core::index::IndexedNote;
use gph_core::{
    build_tag_tree, classify_embed, extract_headings, linkify_mention, list_templates,
    load_and_render_template, parse_frontmatter_properties, parse_hex_color,
    remove_frontmatter_property, render_canvas_svg, render_graph_svg, resolve_embed_path,
    resolve_transclusion, Bookmarks, CanvasFile, EmbedKind, Index, MentionHit, NoteLinks,
    SearchHit, TagCount, ThemeConfig, ThemeMode, Vault,
};
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use preview::{parse_preview_blocks, InlineSpan, PreviewBlock};

const BG: u32 = 0x1e1e22;
const BG_ELEV: u32 = 0x18181b;
const BG_HOVER: u32 = 0x27272d;
const BG_ACTIVE: u32 = 0x2e2545;
const BORDER: u32 = 0x2c2c34;
const TEXT: u32 = 0xe8e8ee;
const MUTED: u32 = 0x8e8e9e;
const ACCENT: u32 = 0x8b5cf6;
const TAG_COLOR: u32 = 0xa78bfa;
const QUOTE_COLOR: u32 = 0x9ca3af;
const CODE_BG: u32 = 0x141417;
const WARN: u32 = 0xf59e0b;

#[derive(Debug, Clone, Copy)]
struct Palette {
    ribbon_bg: u32,
    bg: u32,
    bg_elev: u32,
    bg_hover: u32,
    bg_active: u32,
    border: u32,
    text: u32,
    muted: u32,
    accent: u32,
    accent_bright: u32,
    tag: u32,
}

impl Palette {
    fn from_config(cfg: &ThemeConfig) -> Self {
        let fallback = match cfg.mode {
            ThemeMode::Dark => Self::dark(),
            ThemeMode::Light => Self::light(),
        };
        let p = cfg.active_palette();
        Self {
            ribbon_bg: parse_hex_color(&p.ribbon_bg).unwrap_or(fallback.ribbon_bg),
            bg: parse_hex_color(&p.bg).unwrap_or(fallback.bg),
            bg_elev: parse_hex_color(&p.bg_elev).unwrap_or(fallback.bg_elev),
            bg_hover: parse_hex_color(&p.bg_hover).unwrap_or(fallback.bg_hover),
            bg_active: parse_hex_color(&p.bg_active).unwrap_or(fallback.bg_active),
            border: parse_hex_color(&p.border).unwrap_or(fallback.border),
            text: parse_hex_color(&p.text).unwrap_or(fallback.text),
            muted: parse_hex_color(&p.muted).unwrap_or(fallback.muted),
            accent: parse_hex_color(&p.accent).unwrap_or(fallback.accent),
            accent_bright: parse_hex_color(&p.accent_bright).unwrap_or(fallback.accent_bright),
            tag: parse_hex_color(&p.tag).unwrap_or(fallback.tag),
        }
    }

    fn dark() -> Self {
        Self {
            ribbon_bg: 0x141417,
            bg: BG,
            bg_elev: BG_ELEV,
            bg_hover: BG_HOVER,
            bg_active: BG_ACTIVE,
            border: BORDER,
            text: TEXT,
            muted: MUTED,
            accent: ACCENT,
            accent_bright: TAG_COLOR,
            tag: TAG_COLOR,
        }
    }

    fn light() -> Self {
        Self {
            ribbon_bg: 0xececf1,
            bg: 0xffffff,
            bg_elev: 0xf5f5f7,
            bg_hover: 0xe7e7ee,
            bg_active: 0xede9fe,
            border: 0xdcdce4,
            text: 0x1c1c24,
            muted: 0x626273,
            accent: 0x6d28d9,
            accent_bright: 0x7c3aed,
            tag: 0x6d28d9,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ColorToken {
    Accent,
    AccentBright,
    Bg,
    BgElev,
    RibbonBg,
    Border,
    Text,
    Muted,
    Tag,
}

impl ColorToken {
    const ALL: [ColorToken; 9] = [
        ColorToken::Accent,
        ColorToken::AccentBright,
        ColorToken::Bg,
        ColorToken::BgElev,
        ColorToken::RibbonBg,
        ColorToken::Border,
        ColorToken::Text,
        ColorToken::Muted,
        ColorToken::Tag,
    ];

    fn label(self) -> &'static str {
        match self {
            ColorToken::Accent => "Accent",
            ColorToken::AccentBright => "Accent Bright",
            ColorToken::Bg => "Canvas",
            ColorToken::BgElev => "Sidebar",
            ColorToken::RibbonBg => "Ribbon / Bar",
            ColorToken::Border => "Border",
            ColorToken::Text => "Text",
            ColorToken::Muted => "Muted",
            ColorToken::Tag => "Tags",
        }
    }

    fn get(self, p: &gph_core::ThemePalette) -> &str {
        match self {
            ColorToken::Accent => &p.accent,
            ColorToken::AccentBright => &p.accent_bright,
            ColorToken::Bg => &p.bg,
            ColorToken::BgElev => &p.bg_elev,
            ColorToken::RibbonBg => &p.ribbon_bg,
            ColorToken::Border => &p.border,
            ColorToken::Text => &p.text,
            ColorToken::Muted => &p.muted,
            ColorToken::Tag => &p.tag,
        }
    }

    fn get_mut(self, p: &mut gph_core::ThemePalette) -> &mut String {
        match self {
            ColorToken::Accent => &mut p.accent,
            ColorToken::AccentBright => &mut p.accent_bright,
            ColorToken::Bg => &mut p.bg,
            ColorToken::BgElev => &mut p.bg_elev,
            ColorToken::RibbonBg => &mut p.ribbon_bg,
            ColorToken::Border => &mut p.border,
            ColorToken::Text => &mut p.text,
            ColorToken::Muted => &mut p.muted,
            ColorToken::Tag => &mut p.tag,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FocusArea {
    Editor,
    Search,
    NewNote,
    RenameNote,
    QuickSwitcher,
    CommandPalette,
    SettingsColor(ColorToken),
    SettingsPresetName,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SortMode {
    Alpha,
    Recent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ViewMode {
    Edit,
    LivePreview,
    Split,
    Preview,
}

struct MermaidModalState {
    title: String,
    source: String,
    svg_bytes: Vec<u8>,
    base_width: f32,
    base_height: f32,
    zoom: f32,
    pan_x: f32,
    pan_y: f32,
    is_panning: bool,
    last_pan_pos: Option<(f32, f32)>,
    show_source: bool,
}

fn fit_image_size(natural_w: f32, natural_h: f32, max_w: f32) -> (f32, f32) {
    if natural_w <= 0.0 || natural_h <= 0.0 || max_w <= 0.0 {
        return (max_w.max(1.0), 240.0);
    }
    let scale = (max_w / natural_w).min(1.0);
    (natural_w * scale, natural_h * scale)
}

fn probe_image_dimensions(path: &std::path::Path) -> Option<(u32, u32)> {
    let bytes = std::fs::read(path).ok()?;
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if ext == "svg" {
        let s = std::str::from_utf8(&bytes).ok()?;
        let (w, h) = parse_svg_dims(s);
        return Some((w.round() as u32, h.round() as u32));
    }
    // PNG: 8-byte signature + IHDR chunk (width u32 BE at 16..20, height at 20..24)
    if bytes.len() >= 24 && &bytes[0..8] == b"\x89PNG\r\n\x1a\n" {
        let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
        let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
        return (w > 0 && h > 0).then_some((w, h));
    }
    // GIF: GIF87a / GIF89a (width u16 LE at 6..8, height at 8..10)
    if bytes.len() >= 10 && (&bytes[0..6] == b"GIF87a" || &bytes[0..6] == b"GIF89a") {
        let w = u16::from_le_bytes([bytes[6], bytes[7]]) as u32;
        let h = u16::from_le_bytes([bytes[8], bytes[9]]) as u32;
        return (w > 0 && h > 0).then_some((w, h));
    }
    // BMP: 'BM' header (width i32 LE at 18..22, height i32 LE at 22..26)
    if bytes.len() >= 26 && &bytes[0..2] == b"BM" {
        let w = i32::from_le_bytes([bytes[18], bytes[19], bytes[20], bytes[21]]).unsigned_abs();
        let h = i32::from_le_bytes([bytes[22], bytes[23], bytes[24], bytes[25]]).unsigned_abs();
        return (w > 0 && h > 0).then_some((w, h));
    }
    // WebP: RIFF....WEBP
    if bytes.len() >= 30 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        match &bytes[12..16] {
            b"VP8X" if bytes.len() >= 30 => {
                let w = 1 + u32::from_le_bytes([bytes[24], bytes[25], bytes[26], 0]);
                let h = 1 + u32::from_le_bytes([bytes[27], bytes[28], bytes[29], 0]);
                return Some((w, h));
            }
            b"VP8L" if bytes.len() >= 25 && bytes[20] == 0x2f => {
                let b = u32::from_le_bytes([bytes[21], bytes[22], bytes[23], bytes[24]]);
                let w = (b & 0x3fff) + 1;
                let h = ((b >> 14) & 0x3fff) + 1;
                return Some((w, h));
            }
            b"VP8 " if bytes.len() >= 30 => {
                let w = (u16::from_le_bytes([bytes[26], bytes[27]]) & 0x3fff) as u32;
                let h = (u16::from_le_bytes([bytes[28], bytes[29]]) & 0x3fff) as u32;
                return (w > 0 && h > 0).then_some((w, h));
            }
            _ => {}
        }
    }
    // JPEG: scan SOF0..SOF3, SOF5..SOF7, SOF9..SOF11, SOF13..SOF15 markers
    if bytes.len() >= 4 && bytes[0] == 0xff && bytes[1] == 0xd8 {
        let mut i = 2;
        while i + 3 < bytes.len() {
            if bytes[i] != 0xff {
                i += 1;
                continue;
            }
            let marker = bytes[i + 1];
            i += 2;
            if marker == 0xd9 || marker == 0xda {
                break;
            }
            if marker == 0x01 || (0xd0..=0xd7).contains(&marker) || marker == 0xff {
                continue;
            }
            if i + 1 >= bytes.len() {
                break;
            }
            let seg_len = u16::from_be_bytes([bytes[i], bytes[i + 1]]) as usize;
            if seg_len < 2 || i + seg_len > bytes.len() {
                break;
            }
            let is_sof = matches!(
                marker,
                0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf
            );
            if is_sof && seg_len >= 7 {
                let h = u16::from_be_bytes([bytes[i + 3], bytes[i + 4]]) as u32;
                let w = u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]) as u32;
                return (w > 0 && h > 0).then_some((w, h));
            }
            i += seg_len;
        }
    }
    None
}

fn parse_svg_dims(svg: &str) -> (f32, f32) {
    let header = svg.lines().next().unwrap_or(svg);
    let extract = |attr: &str| -> Option<f32> {
        let needle = format!("{attr}=\"");
        let start = header.find(&needle)? + needle.len();
        let end = header[start..].find('"')?;
        header[start..start + end].trim().parse::<f32>().ok()
    };
    let w = extract("width").unwrap_or(640.0).max(120.0);
    let h = extract("height").unwrap_or(400.0).max(80.0);
    (w, h)
}

struct GrapheneApp {
    vault: Vault,
    index: Index,
    _watcher: Option<RecommendedWatcher>,
    watch_rx: Receiver<()>,
    notes: Vec<IndexedNote>,
    tags: Vec<TagCount>,
    bookmarks: Bookmarks,
    collapsed_folders: HashSet<String>,
    active_path: Option<String>,
    pinned_split_path: Option<String>,
    open_tabs: Vec<String>,
    history_back: Vec<String>,
    history_forward: Vec<String>,
    palette_query: String,
    palette_selected: usize,
    buffer: EditorBuffer,
    links: Option<NoteLinks>,
    mentions: Vec<MentionHit>,
    search_query: String,
    search_hits: Vec<SearchHit>,
    search_selected: usize,
    new_note_title: String,
    rename_input: String,
    switcher_query: String,
    switcher_selected: usize,
    sort_mode: SortMode,
    theme_config: ThemeConfig,
    show_settings: bool,
    show_graph: bool,
    graph_local_only: bool,
    graph_include_orphans: bool,
    graph_zoom: f32,
    graph_pan_x: f32,
    graph_pan_y: f32,
    graph_panning: bool,
    graph_last_pos: Option<(f32, f32)>,
    mermaid_modal: Option<MermaidModalState>,
    settings_color_input: String,
    new_preset_name: String,
    dark_mode: bool,
    show_left: bool,
    show_right: bool,
    font_size: f32,
    confirm_delete: bool,
    is_selecting_text: bool,
    ime_marked_range: Option<std::ops::Range<usize>>,
    editor_layout_cache: editor_element::EditorLayoutCache,
    ac_selected: usize,
    last_edit_at: Option<Instant>,
    view_mode: ViewMode,
    focus_area: FocusArea,
    focus_handle: FocusHandle,
    status: String,
}

fn spawn_vault_watcher(root: &Path) -> (Option<RecommendedWatcher>, Receiver<()>) {
    let (tx, rx) = channel();
    let mut watcher = match notify::recommended_watcher(move |res: notify::Result<Event>| {
        if let Ok(event) = res {
            let touches_md = event.paths.iter().any(|p| {
                let s = p.to_string_lossy();
                !s.contains("/.gph/")
                    && !s.contains("\\.gph\\")
                    && p.extension()
                        .and_then(|e| e.to_str())
                        .map(|e| e.eq_ignore_ascii_case("md"))
                        .unwrap_or(false)
            });
            if touches_md {
                let _ = tx.send(());
            }
        }
    }) {
        Ok(w) => w,
        Err(_) => return (None, rx),
    };
    if watcher.watch(root, RecursiveMode::Recursive).is_err() {
        return (None, rx);
    }
    (Some(watcher), rx)
}

impl GrapheneApp {
    fn new(vault: Vault, index: Index, cx: &mut Context<Self>) -> Self {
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
            font_size,
            confirm_delete: false,
            is_selecting_text: false,
            ime_marked_range: None,
            editor_layout_cache: editor_element::EditorLayoutCache::new(),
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

    fn apply_theme_preset(&mut self, preset: &str) {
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

    fn save_new_preset(&mut self) {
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

    fn save_current_theme(&mut self) {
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

    fn reload_metadata(&mut self) {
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

    fn open_note(&mut self, rel_path: &str) {
        self.open_note_with_history(rel_path, true);
    }

    fn open_note_with_history(&mut self, rel_path: &str, record_history: bool) {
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

    fn close_tab(&mut self, rel_path: &str) {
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

    fn save_workspace_state(&self) {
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
            "{{\n  \"open_tabs\": [{}],\n  \"active_path\": {active},\n  \"show_left\": {},\n  \"show_right\": {}\n}}\n",
            tabs.join(", "),
            self.show_left,
            self.show_right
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

    fn command_palette_items(&self) -> Vec<(&'static str, &'static str, &'static str)> {
        let all: &[(&str, &str, &str)] = &[
            ("new", "New Note", "Cmd+N"),
            ("daily", "Open Daily Note", "Cmd+D"),
            ("save", "Save Active Note", "Cmd+S"),
            ("close-tab", "Close Active Tab", "Cmd+W"),
            ("back", "Navigate Back", "Cmd+["),
            ("forward", "Navigate Forward", "Cmd+]"),
            ("search", "Search Vault", "Cmd+K"),
            ("switcher", "Quick Switcher", "Cmd+O"),
            ("graph", "Toggle Graph View", ""),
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

    fn execute_palette_action(&mut self, id: &str) {
        self.focus_area = FocusArea::Editor;
        match id {
            "new" => {
                self.new_note_title.clear();
                self.focus_area = FocusArea::NewNote;
            }
            "daily" => self.open_daily_note(),
            "save" => self.save_active_note(),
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
        self.last_edit_at = None;
        self.reload_metadata();
        self.status = format!("Saved {path}");
    }

    fn open_daily_note(&mut self) {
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

    fn create_note_from_input(&mut self) {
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

    fn rename_active_note(&mut self) {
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

    fn linkify_mention_hit(&mut self, hit: &MentionHit) {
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

    fn toggle_task_checkbox(&mut self, match_text: &str, currently_checked: bool) {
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

    fn delete_active_note(&mut self) {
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

    fn autocomplete_suggestions(&self) -> Vec<(String, String)> {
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

    fn mark_edited(&mut self) {
        if self.buffer.dirty {
            self.last_edit_at = Some(Instant::now());
        }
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
            FocusArea::Search => match ks.key.as_str() {
                "escape" => self.focus_area = FocusArea::Editor,
                "backspace" => {
                    self.search_query.pop();
                    self.update_search();
                }
                "down" => {
                    if !self.search_hits.is_empty() {
                        self.search_selected =
                            (self.search_selected + 1).min(self.search_hits.len() - 1);
                    }
                }
                "up" => {
                    self.search_selected = self.search_selected.saturating_sub(1);
                }
                "enter" => {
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
            FocusArea::RenameNote => match ks.key.as_str() {
                "escape" => {
                    self.rename_input.clear();
                    self.focus_area = FocusArea::Editor;
                }
                "backspace" => {
                    self.rename_input.pop();
                }
                "enter" => self.rename_active_note(),
                _ => {
                    if let Some(ch) = ks.key_char.as_deref() {
                        self.rename_input.push_str(ch);
                    }
                }
            },
            FocusArea::SettingsPresetName => match ks.key.as_str() {
                "escape" => self.focus_area = FocusArea::Editor,
                "backspace" => {
                    self.new_preset_name.pop();
                }
                "enter" => self.save_new_preset(),
                _ => {
                    if let Some(ch) = ks.key_char.as_deref() {
                        self.new_preset_name.push_str(ch);
                    }
                }
            },
            FocusArea::SettingsColor(token) => match ks.key.as_str() {
                "escape" | "enter" => {
                    self.focus_area = FocusArea::Editor;
                }
                "backspace" => {
                    self.settings_color_input.pop();
                    let val = self.settings_color_input.clone();
                    let pal_mut = match self.theme_config.mode {
                        ThemeMode::Dark => &mut self.theme_config.dark,
                        ThemeMode::Light => &mut self.theme_config.light,
                    };
                    *token.get_mut(pal_mut) = val;
                }
                _ => {
                    if let Some(ch) = ks.key_char.as_deref() {
                        if self.settings_color_input.len() < 7 {
                            self.settings_color_input.push_str(ch);
                            let val = self.settings_color_input.clone();
                            let pal_mut = match self.theme_config.mode {
                                ThemeMode::Dark => &mut self.theme_config.dark,
                                ThemeMode::Light => &mut self.theme_config.light,
                            };
                            *token.get_mut(pal_mut) = val;
                        }
                    }
                }
            },
            FocusArea::CommandPalette => {
                let items = self.command_palette_items();
                match ks.key.as_str() {
                    "escape" => self.focus_area = FocusArea::Editor,
                    "backspace" => {
                        self.palette_query.pop();
                        self.palette_selected = 0;
                    }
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
                    "enter" => {
                        if let Some((id, _, _)) = items.get(self.palette_selected) {
                            let action = *id;
                            self.execute_palette_action(action);
                        } else {
                            self.focus_area = FocusArea::Editor;
                        }
                    }
                    _ => {
                        if let Some(ch) = ks.key_char.as_deref() {
                            self.palette_query.push_str(ch);
                            self.palette_selected = 0;
                        }
                    }
                }
            }
            FocusArea::QuickSwitcher => {
                let hits = self.switcher_results();
                match ks.key.as_str() {
                    "escape" => self.focus_area = FocusArea::Editor,
                    "backspace" => {
                        self.switcher_query.pop();
                        self.switcher_selected = 0;
                    }
                    "down" => {
                        if !hits.is_empty() {
                            self.switcher_selected =
                                (self.switcher_selected + 1).min(hits.len() - 1);
                        }
                    }
                    "up" => {
                        self.switcher_selected = self.switcher_selected.saturating_sub(1);
                    }
                    "enter" => {
                        if let Some(target) = hits.get(self.switcher_selected).map(|n| n.path.clone())
                        {
                            self.open_note(&target);
                        } else {
                            self.focus_area = FocusArea::Editor;
                        }
                    }
                    _ => {
                        if let Some(ch) = ks.key_char.as_deref() {
                            self.switcher_query.push_str(ch);
                            self.switcher_selected = 0;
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
                    "up" => self.buffer.move_up(shift),
                    "down" => self.buffer.move_down(shift),
                    "home" => self.buffer.move_home(shift),
                    "end" => self.buffer.move_end(shift),
                    "enter" => self.buffer.insert_newline(),
                    "backspace" => {
                        if alt {
                            self.buffer.delete_word_backward();
                        } else {
                            self.buffer.backspace();
                        }
                    }
                    "delete" => self.buffer.delete(),
                    "escape" => self.buffer.clear_selection(),
                    "tab" => self.buffer.insert_str("  "),
                    _ => {
                        if let Some(ch) = ks.key_char.as_deref() {
                            self.buffer.insert_str(ch);
                            self.ac_selected = 0;
                        }
                    }
                }
                self.mark_edited();
            }
        }
        cx.notify();
    }

    fn editor_col_from_x(&self, x: f32) -> usize {
        // Estimate column from Menlo monospace advance width (~0.60 * font_size)
        let sidebar_w = if self.show_left { 250.0 } else { 0.0 };
        let text_left = 40.0 + sidebar_w + 16.0 + 8.0 + 28.0 + 12.0;
        let rel_x = (x - text_left).max(0.0);
        let char_w = (self.font_size * 0.60).max(6.0);
        (rel_x / char_w).round() as usize
    }

    fn render_editor_pane(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = Palette::from_config(&self.theme_config);
        let is_editing = self.focus_area == FocusArea::Editor;
        let line_count = self.buffer.lines.len();
        let suggestions = if is_editing {
            self.autocomplete_suggestions()
        } else {
            Vec::new()
        };
        let ac_sel = self.ac_selected.min(suggestions.len().saturating_sub(1));

        div()
            .id("editor-scroll")
            .flex_1()
            .h_full()
            .min_h_0()
            .min_w_0()
            .overflow_y_scroll()
            .bg(rgb(pal.bg))
            .p_4()
            .font_family("Menlo")
            .flex()
            .flex_col()
            .gap_0p5()
            .cursor_text()
            .on_mouse_up(
                gpui::MouseButton::Left,
                cx.listener(|this, _, _, _| {
                    this.is_selecting_text = false;
                }),
            )
            .on_mouse_up_out(
                gpui::MouseButton::Left,
                cx.listener(|this, _, _, _| {
                    this.is_selecting_text = false;
                }),
            )
            .when(!suggestions.is_empty(), |el| {
                el.child(
                    div()
                        .mb_2()
                        .p_1()
                        .rounded_md()
                        .bg(rgb(pal.bg_elev))
                        .border_1()
                        .border_color(rgb(pal.accent))
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .child(
                            div()
                                .px_2()
                                .text_xs()
                                .text_color(rgb(pal.muted))
                                .child("Link note (↑/↓ + Enter)"),
                        )
                        .children(suggestions.into_iter().enumerate().map(|(i, (target, title))| {
                            let is_sel = i == ac_sel;
                            let ins = target.clone();
                            div()
                                .id(("ac-item", i))
                                .px_2()
                                .py_0p5()
                                .rounded_sm()
                                .bg(rgb(if is_sel { pal.bg_active } else { pal.bg_elev }))
                                .text_color(rgb(if is_sel { pal.accent } else { pal.text }))
                                .cursor_pointer()
                                .hover(|s| s.bg(rgb(pal.bg_hover)))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.buffer.insert_wiki_link_completion(&ins);
                                    this.ac_selected = 0;
                                    this.mark_edited();
                                    cx.notify();
                                }))
                                .child(SharedString::from(format!("[[{target}]] — {title}")))
                        })),
                )
            })
            .children((0..line_count).map(|row_idx| {
                let line = &self.buffer.lines[row_idx];
                let is_active = is_editing && row_idx == self.buffer.cursor.row;
                let rtl = is_rtl_line(line);
                let line_num = format!("{:>3}", row_idx + 1);
                let color = if line.trim_start().starts_with('#') {
                    pal.accent
                } else if line.trim_start().starts_with('>') {
                    pal.muted
                } else {
                    pal.text
                };

                let row_selection = self.buffer.selection().and_then(|(s, e)| {
                    if row_idx < s.row || row_idx > e.row {
                        return None;
                    }
                    let sc = if row_idx == s.row { s.col } else { 0 };
                    let ec = if row_idx == e.row {
                        e.col
                    } else {
                        self.buffer.line_len(row_idx)
                    };
                    (ec > sc).then_some((sc, ec))
                });
                let cursor_col = is_active.then_some(self.buffer.cursor.col);
                let line_height_px =
                    px((self.font_size * self.theme_config.typography.line_height).max(18.0));
                let mono_family = SharedString::from(
                    if self.theme_config.typography.font_mono.trim().is_empty() {
                        "Menlo".to_string()
                    } else {
                        self.theme_config.typography.font_mono.clone()
                    },
                );

                let is_live_rendered = self.view_mode == ViewMode::LivePreview
                    && !is_active
                    && row_selection.is_none();

                let content_el: gpui::AnyElement = if is_live_rendered {
                    let t = line.trim_start();
                    let hashes = t.bytes().take_while(|&b| b == b'#').count();
                    if (1..=6).contains(&hashes) && t[hashes..].starts_with(' ') {
                        let txt = t[hashes..].trim().to_string();
                        let sz = match hashes {
                            1 => self.font_size * 1.45,
                            2 => self.font_size * 1.25,
                            _ => self.font_size * 1.1,
                        };
                        div()
                            .w_full()
                            .min_w_0()
                            .whitespace_normal()
                            .text_size(px(sz))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(if hashes <= 2 { pal.text } else { pal.accent }))
                            .child(SharedString::from(txt))
                            .into_any_element()
                    } else if let Some(q) = t.strip_prefix("> ") {
                        div()
                            .w_full()
                            .min_w_0()
                            .whitespace_normal()
                            .pl_3()
                            .border_l_2()
                            .border_color(rgb(pal.accent))
                            .text_color(rgb(QUOTE_COLOR))
                            .child(SharedString::from(q.to_string()))
                            .into_any_element()
                    } else if t == "---" || t == "***" {
                        div()
                            .w_full()
                            .h(px(1.))
                            .my_2()
                            .bg(rgb(pal.border))
                            .into_any_element()
                    } else if let Some(rest) = t.strip_prefix("- [x] ").or_else(|| t.strip_prefix("- [X] ")) {
                        div()
                            .w_full()
                            .min_w_0()
                            .whitespace_normal()
                            .text_color(rgb(pal.muted))
                            .child(SharedString::from(format!("☑  {rest}")))
                            .into_any_element()
                    } else if let Some(rest) = t.strip_prefix("- [ ] ") {
                        div()
                            .w_full()
                            .min_w_0()
                            .whitespace_normal()
                            .text_color(rgb(pal.text))
                            .child(SharedString::from(format!("☐  {rest}")))
                            .into_any_element()
                    } else {
                        div()
                            .w_full()
                            .min_w_0()
                            .whitespace_normal()
                            .text_color(rgb(color))
                            .child(SharedString::from(if line.is_empty() {
                                " ".to_string()
                            } else {
                                line.clone()
                            }))
                            .into_any_element()
                    }
                } else {
                    editor_element::EditorLineElement {
                        row: row_idx,
                        text: line.clone(),
                        font_family: mono_family,
                        font_size: px(self.font_size),
                        line_height: line_height_px,
                        text_color: color,
                        selection_color: 0x2a4a82,
                        cursor_color: pal.accent,
                        selection: row_selection,
                        cursor_col,
                        rtl,
                        cache: self.editor_layout_cache.clone(),
                    }
                    .into_any_element()
                };

                div()
                    .id(("ed-line", row_idx))
                    .w_full()
                    .min_w_0()
                    .flex()
                    .flex_row()
                    .items_start()
                    .gap_3()
                    .px_2()
                    .py_0p5()
                    .rounded_sm()
                    .bg(if is_active {
                        rgb(pal.bg_elev)
                    } else {
                        rgb(pal.bg)
                    })
                    .on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                            this.focus_area = FocusArea::Editor;
                            this.is_selecting_text = true;
                            let col = this
                                .editor_layout_cache
                                .col_for_position(row_idx, ev.position)
                                .unwrap_or_else(|| this.editor_col_from_x(f32::from(ev.position.x)));
                            if ev.click_count >= 3 {
                                this.buffer.select_line(row_idx);
                            } else if ev.click_count == 2 {
                                this.buffer.select_word_at(row_idx, col);
                            } else {
                                this.buffer.set_cursor(row_idx, col, ev.modifiers.shift);
                            }
                            cx.notify();
                        }),
                    )
                    .on_mouse_move(cx.listener(move |this, ev: &gpui::MouseMoveEvent, _, cx| {
                        if this.is_selecting_text
                            && ev.pressed_button == Some(gpui::MouseButton::Left)
                        {
                            let col = this
                                .editor_layout_cache
                                .col_for_position(row_idx, ev.position)
                                .unwrap_or_else(|| this.editor_col_from_x(f32::from(ev.position.x)));
                            this.buffer.set_cursor(row_idx, col, true);
                            cx.notify();
                        }
                    }))
                    .child(
                        div()
                            .w(px(28.))
                            .flex_shrink_0()
                            .text_xs()
                            .text_color(if is_active { rgb(ACCENT) } else { rgb(0x4b5263) })
                            .child(SharedString::from(line_num)),
                    )
                    .child(div().flex_1().min_w_0().child(content_el))
            }))
    }

    fn render_preview_pane(&self, embed_max_w: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = Palette::from_config(&self.theme_config);
        let markdown = self.buffer.to_markdown();
        let blocks = parse_preview_blocks(&markdown);

        div()
            .id("preview-scroll")
            .flex_1()
            .h_full()
            .min_h_0()
            .min_w_0()
            .overflow_y_scroll()
            .bg(rgb(pal.bg))
            .p_6()
            .flex()
            .flex_col()
            .gap_3()
            .children(blocks.into_iter().enumerate().map(|(idx, block)| match block {
                PreviewBlock::Heading { level, text } => {
                    let rtl = is_rtl_line(&text);
                    let el = div()
                        .w_full()
                        .min_w_0()
                        .whitespace_normal()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(if level <= 2 { pal.text } else { pal.accent }))
                        .when(rtl, |d| d.flex().justify_end())
                        .child(SharedString::from(text));
                    match level {
                        1 => el.text_2xl().mt_2(),
                        2 => el.text_xl().mt_2(),
                        _ => el.text_lg().mt_1(),
                    }
                    .into_any_element()
                }
                PreviewBlock::Paragraph { spans } => {
                    let plain = preview::spans_to_plain(&spans);
                    let rtl = is_rtl_line(&plain);
                    div()
                        .w_full()
                        .min_w_0()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_1()
                        .when(rtl, |d| d.justify_end())
                        .children(render_inline_spans(spans, idx * 1000, cx))
                        .into_any_element()
                }
                PreviewBlock::CodeBlock { lang, text } => {
                    let highlighted = gph_core::highlight_code(&lang, &text, self.dark_mode);
                    let code_bg = if self.dark_mode { CODE_BG } else { 0xf4f6fa };
                    let border_col = if self.dark_mode { BORDER } else { 0xd5dce8 };
                    div()
                        .p_3()
                        .rounded_md()
                        .bg(rgb(code_bg))
                        .border_1()
                        .border_color(rgb(border_col))
                        .font_family("Menlo")
                        .text_xs()
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .when(!lang.is_empty(), |el| {
                            el.child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(MUTED))
                                    .mb_1()
                                    .child(SharedString::from(lang)),
                            )
                        })
                        .children(highlighted.into_iter().map(|line_spans| {
                            div()
                                .flex()
                                .flex_row()
                                .flex_wrap()
                                .children(line_spans.into_iter().map(|s| {
                                    div()
                                        .text_color(rgb(s.rgb))
                                        .child(SharedString::from(s.text))
                                }))
                        }))
                        .into_any_element()
                }
                PreviewBlock::Mermaid { source } => {
                    let code_bg = if self.dark_mode { CODE_BG } else { 0xf4f6fa };
                    let border_col = pal.border;
                    match gph_mermaid::parse(&source) {
                        Some(diagram) => {
                            let kind = match &diagram {
                                gph_mermaid::Diagram::Flowchart(fc) => format!(
                                    "flowchart ({} nodes, {} edges)",
                                    fc.nodes.len(),
                                    fc.edges.len()
                                ),
                                gph_mermaid::Diagram::Sequence(s) => format!(
                                    "sequenceDiagram ({} participants, {} messages)",
                                    s.participants.len(),
                                    s.messages.len()
                                ),
                                gph_mermaid::Diagram::State(s) => {
                                    format!("stateDiagram ({} transitions)", s.transitions.len())
                                }
                                gph_mermaid::Diagram::Pie(p) => {
                                    format!("pie ({} slices)", p.slices.len())
                                }
                                gph_mermaid::Diagram::Class(c) => {
                                    format!("classDiagram ({} classes)", c.classes.len())
                                }
                                gph_mermaid::Diagram::Er(e) => {
                                    format!("erDiagram ({} entities)", e.entities.len())
                                }
                                gph_mermaid::Diagram::Gantt(g) => {
                                    format!("gantt ({} tasks)", g.tasks.len())
                                }
                                gph_mermaid::Diagram::GitGraph(gg) => {
                                    format!("gitGraph ({} commits)", gg.commits.len())
                                }
                                gph_mermaid::Diagram::Mindmap(m) => {
                                    format!("mindmap ({} nodes)", m.nodes.len())
                                }
                                gph_mermaid::Diagram::Timeline(tl) => {
                                    format!("timeline ({} periods)", tl.entries.len())
                                }
                                gph_mermaid::Diagram::Journey(j) => {
                                    format!("journey ({} steps)", j.tasks.len())
                                }
                            };
                            let svg_theme = gph_mermaid::SvgTheme {
                                bg: format!("#{code_bg:06x}"),
                                surface: format!("#{:06x}", pal.bg_elev),
                                node_fill: format!("#{:06x}", pal.bg_active),
                                border: format!("#{:06x}", pal.accent),
                                text: format!("#{:06x}", pal.text),
                                accent: format!("#{:06x}", pal.accent_bright),
                                muted: format!("#{:06x}", pal.muted),
                                note_fill: if self.dark_mode {
                                    "#3a3220".to_string()
                                } else {
                                    "#fef9c3".to_string()
                                },
                                note_border: if self.dark_mode {
                                    "#d9a441".to_string()
                                } else {
                                    "#ca8a04".to_string()
                                },
                            };
                            let svg = gph_mermaid::render_svg_themed(&diagram, &svg_theme);
                            let (base_width, base_height) = parse_svg_dims(&svg);
                            let svg_bytes = svg.into_bytes();
                            let image = Arc::new(Image::from_bytes(
                                ImageFormat::Svg,
                                svg_bytes.clone(),
                            ));
                            let modal_title = format!("mermaid · {kind}");
                            let title_for_btn = modal_title.clone();
                            let bytes_for_btn = svg_bytes.clone();
                            let src_for_btn = source.clone();
                            let title_for_img = modal_title.clone();
                            let bytes_for_img = svg_bytes;
                            let src_for_img = source;
                            div()
                                .p_3()
                                .rounded_md()
                                .bg(rgb(code_bg))
                                .border_1()
                                .border_color(rgb(border_col))
                                .flex()
                                .flex_col()
                                .gap_2()
                                .overflow_hidden()
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(rgb(pal.tag))
                                                .child(SharedString::from(modal_title)),
                                        )
                                        .child(
                                            div()
                                                .id(("mermaid-expand", idx))
                                                .px_2()
                                                .py_0p5()
                                                .rounded_sm()
                                                .text_xs()
                                                .bg(rgb(pal.bg_elev))
                                                .border_1()
                                                .border_color(rgb(pal.border))
                                                .text_color(rgb(pal.muted))
                                                .cursor_pointer()
                                                .hover(|s| {
                                                    s.bg(rgb(pal.bg_hover))
                                                        .text_color(rgb(pal.text))
                                                })
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.mermaid_modal = Some(MermaidModalState {
                                                        title: title_for_btn.clone(),
                                                        source: src_for_btn.clone(),
                                                        svg_bytes: bytes_for_btn.clone(),
                                                        base_width,
                                                        base_height,
                                                        zoom: 1.0,
                                                        pan_x: 0.0,
                                                        pan_y: 0.0,
                                                        is_panning: false,
                                                        last_pan_pos: None,
                                                        show_source: false,
                                                    });
                                                    cx.notify();
                                                }))
                                                .child("⤢ Expand"),
                                        ),
                                )
                                .child(
                                    div()
                                        .id(("mermaid-preview", idx))
                                        .w_full()
                                        .overflow_hidden()
                                        .cursor_pointer()
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.mermaid_modal = Some(MermaidModalState {
                                                title: title_for_img.clone(),
                                                source: src_for_img.clone(),
                                                svg_bytes: bytes_for_img.clone(),
                                                base_width,
                                                base_height,
                                                zoom: 1.0,
                                                pan_x: 0.0,
                                                pan_y: 0.0,
                                                is_panning: false,
                                                last_pan_pos: None,
                                                show_source: false,
                                            });
                                            cx.notify();
                                        }))
                                        .child({
                                            let (m_w, m_h) = fit_image_size(
                                                base_width,
                                                base_height,
                                                (embed_max_w - 8.0).max(160.0),
                                            );
                                            img(image)
                                                .w(px(m_w))
                                                .h(px(m_h))
                                                .object_fit(ObjectFit::Contain)
                                        }),
                                )
                                .into_any_element()
                        }
                        None => div()
                            .p_3()
                            .rounded_md()
                            .bg(rgb(code_bg))
                            .border_1()
                            .border_color(rgb(border_col))
                            .font_family("Menlo")
                            .text_xs()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(pal.tag))
                                    .child("mermaid (unsupported diagram syntax — showing source)"),
                            )
                            .child(
                                div()
                                    .text_color(rgb(pal.muted))
                                    .child(SharedString::from(source)),
                            )
                            .into_any_element(),
                    }
                }
                PreviewBlock::BlockQuote { text } => {
                    let rtl = is_rtl_line(&text);
                    div()
                        .pl_3()
                        .py_1()
                        .border_l_2()
                        .border_color(rgb(ACCENT))
                        .text_color(rgb(QUOTE_COLOR))
                        .when(rtl, |d| d.flex().justify_end())
                        .child(SharedString::from(text))
                        .into_any_element()
                }
                PreviewBlock::Callout { kind, title, body } => {
                    let (accent_col, icon) = match kind.as_str() {
                        "TIP" | "HINT" => (0x34d399_u32, "💡"),
                        "WARNING" | "CAUTION" => (0xfbbf24_u32, "⚠"),
                        "IMPORTANT" => (0xa78bfa_u32, "❗"),
                        "DANGER" | "ERROR" | "BUG" => (0xf87171_u32, "🔥"),
                        _ => (0x60a5fa_u32, "ℹ"),
                    };
                    div()
                        .p_3()
                        .rounded_md()
                        .bg(rgb(pal.bg_elev))
                        .border_l_4()
                        .border_color(rgb(accent_col))
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(accent_col))
                                .child(SharedString::from(format!("{icon} {title}"))),
                        )
                        .when(!body.is_empty(), |el| {
                            el.child(
                                div()
                                    .text_sm()
                                    .text_color(rgb(pal.text))
                                    .child(SharedString::from(body)),
                            )
                        })
                        .into_any_element()
                }
                PreviewBlock::MathBlock { expr } => div()
                    .p_3()
                    .rounded_md()
                    .bg(rgb(pal.bg_elev))
                    .border_1()
                    .border_color(rgb(pal.border))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().text_xs().text_color(rgb(pal.tag)).child("math"))
                    .child(
                        div()
                            .font_family("Menlo")
                            .text_sm()
                            .text_color(rgb(pal.text))
                            .child(SharedString::from(expr)),
                    )
                    .into_any_element(),
                PreviewBlock::Table { headers, rows } => div()
                    .w_full()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(pal.border))
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .when(!headers.is_empty(), |el| {
                        el.child(
                            div()
                                .flex()
                                .flex_row()
                                .bg(rgb(pal.bg_elev))
                                .border_b_1()
                                .border_color(rgb(pal.border))
                                .children(headers.into_iter().map(|h| {
                                    div()
                                        .flex_1()
                                        .px_3()
                                        .py_1p5()
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgb(pal.text))
                                        .child(SharedString::from(h))
                                })),
                        )
                    })
                    .children(rows.into_iter().enumerate().map(|(ri, row)| {
                        div()
                            .flex()
                            .flex_row()
                            .bg(rgb(if ri % 2 == 1 {
                                pal.bg_elev
                            } else {
                                pal.bg
                            }))
                            .when(ri > 0, |d| d.border_t_1().border_color(rgb(pal.border)))
                            .children(row.into_iter().map(|cell| {
                                div()
                                    .flex_1()
                                    .px_3()
                                    .py_1p5()
                                    .text_xs()
                                    .text_color(rgb(pal.text))
                                    .child(SharedString::from(cell))
                            }))
                    }))
                    .into_any_element(),
                PreviewBlock::TaskItem {
                    checked,
                    match_text,
                    spans,
                } => {
                    let toggle_text = match_text.clone();
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .pl_2()
                        .child(
                            div()
                                .id(("task-cb", idx))
                                .px_1()
                                .rounded_sm()
                                .text_color(rgb(if checked { 0x34d399 } else { pal.muted }))
                                .cursor_pointer()
                                .hover(|s| s.bg(rgb(pal.bg_hover)))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.toggle_task_checkbox(&toggle_text, checked);
                                    cx.notify();
                                }))
                                .child(if checked { "☑" } else { "☐" }),
                        )
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap_1()
                                .when(checked, |d| d.text_color(rgb(pal.muted)))
                                .children(render_inline_spans(spans, idx * 1000, cx)),
                        )
                        .into_any_element()
                }
                PreviewBlock::Embed {
                    target,
                    heading,
                    alias,
                } => {
                    let active_rel = self.active_path.as_deref().unwrap_or("");
                    let kind = classify_embed(&target);
                    let display = alias.unwrap_or_else(|| match &heading {
                        Some(h) => format!("{target}#{h}"),
                        None => target.clone(),
                    });
                    match kind {
                        EmbedKind::Image => {
                            if let Some(abs) = resolve_embed_path(&self.vault, active_rel, &target)
                            {
                                let (img_w, img_h) = probe_image_dimensions(&abs)
                                    .map(|(w, h)| fit_image_size(w as f32, h as f32, embed_max_w))
                                    .unwrap_or((embed_max_w, embed_max_w * 0.6));
                                div()
                                    .self_start()
                                    .max_w_full()
                                    .p_2()
                                    .rounded_md()
                                    .bg(rgb(pal.bg_elev))
                                    .border_1()
                                    .border_color(rgb(pal.border))
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(
                                        img(abs)
                                            .w(px(img_w))
                                            .h(px(img_h))
                                            .object_fit(ObjectFit::Contain),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(pal.muted))
                                            .child(SharedString::from(display)),
                                    )
                                    .into_any_element()
                            } else {
                                div()
                                    .px_3()
                                    .py_2()
                                    .rounded_md()
                                    .bg(rgb(pal.bg_elev))
                                    .border_1()
                                    .border_color(rgb(pal.border))
                                    .text_xs()
                                    .text_color(rgb(pal.muted))
                                    .child(SharedString::from(format!("Image not found: {target}")))
                                    .into_any_element()
                            }
                        }
                        EmbedKind::Pdf | EmbedKind::Audio => {
                            let badge = if kind == EmbedKind::Pdf { "PDF" } else { "AUDIO" };
                            div()
                                .px_3()
                                .py_2()
                                .rounded_md()
                                .bg(rgb(pal.bg_elev))
                                .border_1()
                                .border_color(rgb(pal.border))
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .text_xs()
                                .child(
                                    div()
                                        .px_1p5()
                                        .py_0p5()
                                        .rounded_sm()
                                        .bg(rgb(pal.bg_active))
                                        .text_color(rgb(pal.accent_bright))
                                        .child(badge),
                                )
                                .child(
                                    div()
                                        .text_color(rgb(pal.text))
                                        .child(SharedString::from(display)),
                                )
                                .into_any_element()
                        }
                        EmbedKind::Note => {
                            let mut visited = HashSet::new();
                            let excerpt = resolve_transclusion(
                                &self.vault,
                                active_rel,
                                &target,
                                heading.as_deref(),
                                &mut visited,
                                4,
                            )
                            .unwrap_or_else(|| format!("Embed not found: {target}"));
                            let open_target = target.clone();
                            div()
                                .id(("embed-note", idx))
                                .p_3()
                                .rounded_md()
                                .bg(rgb(pal.bg_elev))
                                .border_l_2()
                                .border_color(rgb(pal.accent))
                                .flex()
                                .flex_col()
                                .gap_1()
                                .cursor_pointer()
                                .hover(|s| s.bg(rgb(pal.bg_hover)))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.open_wiki_link(&open_target);
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(pal.accent_bright))
                                        .child(SharedString::from(format!("↗ {display}"))),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(pal.text))
                                        .whitespace_normal()
                                        .child(SharedString::from(excerpt)),
                                )
                                .into_any_element()
                        }
                    }
                }
                PreviewBlock::FootnoteDef { label, text } => div()
                    .flex()
                    .flex_row()
                    .gap_2()
                    .text_xs()
                    .text_color(rgb(pal.muted))
                    .border_t_1()
                    .border_color(rgb(pal.border))
                    .pt_1()
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(pal.tag))
                            .child(SharedString::from(format!("[{label}]"))),
                    )
                    .child(SharedString::from(text))
                    .into_any_element(),
                PreviewBlock::ListItem {
                    ordered,
                    index,
                    spans,
                } => {
                    let bullet = if ordered {
                        format!("{index}.")
                    } else {
                        "•".to_string()
                    };
                    div()
                        .flex()
                        .flex_row()
                        .gap_2()
                        .pl_2()
                        .child(div().text_color(rgb(ACCENT)).child(SharedString::from(bullet)))
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap_1()
                                .children(render_inline_spans(spans, idx * 1000, cx)),
                        )
                        .into_any_element()
                }
                PreviewBlock::Rule => div()
                    .h(px(1.))
                    .w_full()
                    .bg(rgb(BORDER))
                    .my_2()
                    .into_any_element(),
            }))
    }
}

fn render_inline_spans(
    spans: Vec<InlineSpan>,
    base_id: usize,
    cx: &mut Context<GrapheneApp>,
) -> Vec<gpui::AnyElement> {
    spans
        .into_iter()
        .enumerate()
        .map(|(si, span)| match span {
            InlineSpan::Plain(t) => div()
                .min_w_0()
                .max_w_full()
                .whitespace_normal()
                .text_color(rgb(TEXT))
                .child(SharedString::from(t))
                .into_any_element(),
            InlineSpan::Bold(t) => div()
                .min_w_0()
                .max_w_full()
                .whitespace_normal()
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(TEXT))
                .child(SharedString::from(t))
                .into_any_element(),
            InlineSpan::Italic(t) => div()
                .min_w_0()
                .max_w_full()
                .whitespace_normal()
                .italic()
                .text_color(rgb(TEXT))
                .child(SharedString::from(t))
                .into_any_element(),
            InlineSpan::Strike(t) => div()
                .min_w_0()
                .max_w_full()
                .whitespace_normal()
                .line_through()
                .text_color(rgb(MUTED))
                .child(SharedString::from(t))
                .into_any_element(),
            InlineSpan::Code(t) => div()
                .min_w_0()
                .max_w_full()
                .whitespace_normal()
                .px_1()
                .rounded_sm()
                .bg(rgb(CODE_BG))
                .font_family("Menlo")
                .text_xs()
                .text_color(rgb(TAG_COLOR))
                .child(SharedString::from(t))
                .into_any_element(),
            InlineSpan::FootnoteRef(label) => div()
                .px_1()
                .rounded_sm()
                .bg(rgb(BG_ACTIVE))
                .text_xs()
                .text_color(rgb(TAG_COLOR))
                .child(SharedString::from(format!("[{label}]")))
                .into_any_element(),
            InlineSpan::WikiLink { target, label } => {
                let open_target = target.clone();
                div()
                    .id(("pv-wl", base_id + si))
                    .px_1p5()
                    .rounded_sm()
                    .bg(rgb(BG_ACTIVE))
                    .text_color(rgb(ACCENT))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(BG_HOVER)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open_wiki_link(&open_target);
                        cx.notify();
                    }))
                    .child(SharedString::from(label))
                    .into_any_element()
            }
        })
        .collect()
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
                    .w(px(250.))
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
                                            .cursor_pointer()
                                            .hover(|s| s.text_color(rgb(TEXT)))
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
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.open_note(&open_path);
                                                        cx.notify();
                                                    }))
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
                    ),
            ))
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
                                el.child(self.render_editor_pane(cx))
                            })
                            .when(self.view_mode == ViewMode::Split, |el| {
                                el.child(div().w(px(1.)).h_full().bg(rgb(BORDER)))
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
                                    let left_w = 40.0 + if self.show_left { 250.0 } else { 0.0 };
                                    let right_w = if self.show_right { 230.0 } else { 0.0 };
                                    let center_w = (viewport_w - left_w - right_w).max(240.0);
                                    let pane_w = if self.view_mode == ViewMode::Split {
                                        (center_w - 1.0) * 0.5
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
            // Right backlinks & outgoing links panel
            .when(self.show_right, |el| el.child(
                div()
                    .w(px(230.))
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
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .gap_1()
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
    }
}

impl GrapheneApp {
    fn render_command_palette(&self, pal: Palette, cx: &mut Context<Self>) -> impl IntoElement {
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

    fn render_graph_modal(&self, pal: Palette, cx: &mut Context<Self>) -> impl IntoElement {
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

    fn render_mermaid_modal(&self, pal: Palette, cx: &mut Context<Self>) -> impl IntoElement {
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

    fn render_settings_modal(&self, pal: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let active_pal = self.theme_config.active_palette();
        let presets = ThemeConfig::list_all_presets(self.vault.root());
        let mode_label = match self.theme_config.mode {
            ThemeMode::Dark => "dark",
            ThemeMode::Light => "light",
        };
        let line_height = self.theme_config.typography.line_height;
        let border_radius = self.theme_config.typography.border_radius;
        let preset_focused = self.focus_area == FocusArea::SettingsPresetName;

        // Outer overlay container: backdrop is a SIBLING behind the modal card
        // so clicking inside the card can never bubble to close the modal.
        div()
            .id("settings-overlay")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .id("settings-backdrop")
                    .absolute()
                    .inset_0()
                    .bg(gpui::rgba(0x000000aa))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.show_settings = false;
                        this.focus_area = FocusArea::Editor;
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .id("settings-modal-card")
                    .relative()
                    .w(px(640.))
                    .max_h(px(660.))
                    .rounded(px(border_radius))
                    .bg(rgb(pal.bg_elev))
                    .border_1()
                    .border_color(rgb(pal.border))
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .on_click(|_, _, cx| cx.stop_propagation())
                    // Header
                    .child(
                        div()
                            .px_5()
                            .py_3()
                            .border_b_1()
                            .border_color(rgb(pal.border))
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(rgb(pal.text))
                                            .child("Appearance & Theme Settings"),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(pal.muted))
                                            .child("Stored at .gph/theme.toml · Custom presets in .gph/themes/"),
                                    ),
                            )
                            .child(
                                div()
                                    .id("settings-close")
                                    .px_2()
                                    .py_1()
                                    .rounded_md()
                                    .text_color(rgb(pal.muted))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgb(pal.bg_hover)).text_color(rgb(pal.text)))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.show_settings = false;
                                        this.focus_area = FocusArea::Editor;
                                        cx.notify();
                                    }))
                                    .child("✕"),
                            ),
                    )
                    // Body
                    .child(
                        div()
                            .id("settings-scroll")
                            .flex_1()
                            .overflow_y_scroll()
                            .p_5()
                            .flex()
                            .flex_col()
                            .gap_4()
                            // Presets + Save as New Preset
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgb(pal.muted))
                                            .child("PRESETS"),
                                    )
                                    .child(
                                        div().flex().flex_wrap().gap_2().children(
                                            presets.into_iter().enumerate().map(|(i, p)| {
                                                let slug = self
                                                    .theme_config
                                                    .name
                                                    .to_lowercase()
                                                    .replace(' ', "-");
                                                let active = slug == p.to_lowercase()
                                                    || self
                                                        .theme_config
                                                        .name
                                                        .to_lowercase()
                                                        .contains(&p.to_lowercase());
                                                let load_name = p.clone();
                                                div()
                                                    .id(("st-preset", i))
                                                    .px_3()
                                                    .py_1()
                                                    .rounded_full()
                                                    .text_xs()
                                                    .bg(rgb(if active {
                                                        pal.bg_active
                                                    } else {
                                                        pal.bg
                                                    }))
                                                    .border_1()
                                                    .border_color(rgb(if active {
                                                        pal.accent
                                                    } else {
                                                        pal.border
                                                    }))
                                                    .text_color(rgb(if active {
                                                        pal.accent_bright
                                                    } else {
                                                        pal.text
                                                    }))
                                                    .cursor_pointer()
                                                    .hover(|s| s.border_color(rgb(pal.accent)))
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.apply_theme_preset(&load_name);
                                                        cx.notify();
                                                    }))
                                                    .child(SharedString::from(p))
                                            }),
                                        ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .gap_2()
                                            .mt_1()
                                            .child(
                                                div()
                                                    .id("st-new-preset-input")
                                                    .flex_1()
                                                    .px_2p5()
                                                    .py_1()
                                                    .rounded_md()
                                                    .bg(rgb(pal.bg))
                                                    .border_1()
                                                    .border_color(rgb(if preset_focused {
                                                        pal.accent
                                                    } else {
                                                        pal.border
                                                    }))
                                                    .text_xs()
                                                    .text_color(rgb(if self
                                                        .new_preset_name
                                                        .is_empty()
                                                    {
                                                        pal.muted
                                                    } else {
                                                        pal.text
                                                    }))
                                                    .cursor_text()
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.focus_area =
                                                            FocusArea::SettingsPresetName;
                                                        cx.notify();
                                                    }))
                                                    .child(SharedString::from(if self
                                                        .new_preset_name
                                                        .is_empty()
                                                    {
                                                        "New preset name (click to type)..."
                                                            .to_string()
                                                    } else {
                                                        self.new_preset_name.clone()
                                                    })),
                                            )
                                            .child(action_btn("st-save-preset", "Save as Preset").on_click(
                                                cx.listener(|this, _, _, cx| {
                                                    this.save_new_preset();
                                                    cx.notify();
                                                }),
                                            )),
                                    ),
                            )
                            // Mode
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgb(pal.muted))
                                            .child("MODE"),
                                    )
                                    .child(
                                        div().flex().gap_2().children(
                                            [("dark", ThemeMode::Dark), ("light", ThemeMode::Light)]
                                                .into_iter()
                                                .enumerate()
                                                .map(|(i, (lbl, m))| {
                                                    let active = self.theme_config.mode == m;
                                                    div()
                                                        .id(("st-mode", i))
                                                        .px_3()
                                                        .py_1()
                                                        .rounded_md()
                                                        .text_xs()
                                                        .bg(rgb(if active {
                                                            pal.bg_active
                                                        } else {
                                                            pal.bg
                                                        }))
                                                        .border_1()
                                                        .border_color(rgb(if active {
                                                            pal.accent
                                                        } else {
                                                            pal.border
                                                        }))
                                                        .text_color(rgb(if active {
                                                            pal.accent_bright
                                                        } else {
                                                            pal.text
                                                        }))
                                                        .cursor_pointer()
                                                        .on_click(cx.listener(move |this, _, _, cx| {
                                                            this.theme_config.mode = m;
                                                            this.dark_mode = m == ThemeMode::Dark;
                                                            cx.notify();
                                                        }))
                                                        .child(lbl)
                                                }),
                                        ),
                                    ),
                            )
                            // Color tokens (3x3 grid matching gph-gui)
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgb(pal.muted))
                                            .child(SharedString::from(format!(
                                                "COLORS ({mode_label}) — click any hex field to edit live"
                                            ))),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_wrap()
                                            .gap_2()
                                            .children(ColorToken::ALL.into_iter().enumerate().map(
                                                |(i, token)| {
                                                    let focused = self.focus_area
                                                        == FocusArea::SettingsColor(token);
                                                    let hex_str = token.get(active_pal).to_string();
                                                    let swatch = parse_hex_color(&hex_str)
                                                        .unwrap_or(pal.border);
                                                    let click_val = hex_str.clone();
                                                    div()
                                                        .id(("st-col", i))
                                                        .w(px(180.))
                                                        .flex()
                                                        .flex_col()
                                                        .gap_1()
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .text_color(rgb(pal.muted))
                                                                .child(token.label()),
                                                        )
                                                        .child(
                                                            div()
                                                                .id(("st-col-input", i))
                                                                .flex()
                                                                .flex_row()
                                                                .items_center()
                                                                .gap_2()
                                                                .px_2()
                                                                .py_1()
                                                                .rounded_md()
                                                                .bg(rgb(pal.bg))
                                                                .border_1()
                                                                .border_color(rgb(if focused {
                                                                    pal.accent
                                                                } else {
                                                                    pal.border
                                                                }))
                                                                .cursor_text()
                                                                .on_click(cx.listener(
                                                                    move |this, _, _, cx| {
                                                                        this.focus_area =
                                                                            FocusArea::SettingsColor(token);
                                                                        this.settings_color_input =
                                                                            click_val.clone();
                                                                        cx.notify();
                                                                    },
                                                                ))
                                                                .child(
                                                                    div()
                                                                        .w(px(18.))
                                                                        .h(px(18.))
                                                                        .rounded_sm()
                                                                        .bg(rgb(swatch))
                                                                        .border_1()
                                                                        .border_color(rgb(pal.border)),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .font_family("Menlo")
                                                                        .text_xs()
                                                                        .text_color(rgb(pal.text))
                                                                        .child(SharedString::from(
                                                                            hex_str,
                                                                        )),
                                                                ),
                                                        )
                                                },
                                            )),
                                    ),
                            )
                            // Typography & Geometry
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgb(pal.muted))
                                            .child("TYPOGRAPHY & GEOMETRY"),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_wrap()
                                            .gap_4()
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap_2()
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(rgb(pal.muted))
                                                            .child(SharedString::from(format!(
                                                                "Font: {:.0}px",
                                                                self.font_size
                                                            ))),
                                                    )
                                                    .child(action_btn("st-fdec", "-").on_click(
                                                        cx.listener(|this, _, _, cx| {
                                                            this.font_size =
                                                                (this.font_size - 1.0).max(11.0);
                                                            this.theme_config.typography.font_size =
                                                                this.font_size;
                                                            cx.notify();
                                                        }),
                                                    ))
                                                    .child(action_btn("st-finc", "+").on_click(
                                                        cx.listener(|this, _, _, cx| {
                                                            this.font_size =
                                                                (this.font_size + 1.0).min(24.0);
                                                            this.theme_config.typography.font_size =
                                                                this.font_size;
                                                            cx.notify();
                                                        }),
                                                    )),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap_2()
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(rgb(pal.muted))
                                                            .child(SharedString::from(format!(
                                                                "Line height: {line_height:.2}"
                                                            ))),
                                                    )
                                                    .child(action_btn("st-ldec", "-").on_click(
                                                        cx.listener(|this, _, _, cx| {
                                                            this.theme_config
                                                                .typography
                                                                .line_height =
                                                                (this.theme_config
                                                                    .typography
                                                                    .line_height
                                                                    - 0.05)
                                                                    .max(1.2);
                                                            cx.notify();
                                                        }),
                                                    ))
                                                    .child(action_btn("st-linc", "+").on_click(
                                                        cx.listener(|this, _, _, cx| {
                                                            this.theme_config
                                                                .typography
                                                                .line_height =
                                                                (this.theme_config
                                                                    .typography
                                                                    .line_height
                                                                    + 0.05)
                                                                    .min(2.2);
                                                            cx.notify();
                                                        }),
                                                    )),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap_2()
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(rgb(pal.muted))
                                                            .child(SharedString::from(format!(
                                                                "Radius: {border_radius:.0}px"
                                                            ))),
                                                    )
                                                    .child(action_btn("st-rdec", "-").on_click(
                                                        cx.listener(|this, _, _, cx| {
                                                            this.theme_config
                                                                .typography
                                                                .border_radius =
                                                                (this.theme_config
                                                                    .typography
                                                                    .border_radius
                                                                    - 1.0)
                                                                    .max(0.0);
                                                            cx.notify();
                                                        }),
                                                    ))
                                                    .child(action_btn("st-rinc", "+").on_click(
                                                        cx.listener(|this, _, _, cx| {
                                                            this.theme_config
                                                                .typography
                                                                .border_radius =
                                                                (this.theme_config
                                                                    .typography
                                                                    .border_radius
                                                                    + 1.0)
                                                                    .min(18.0);
                                                            cx.notify();
                                                        }),
                                                    )),
                                            ),
                                    )
                                    .child(
                                        div().flex().flex_wrap().gap_2().items_center().child(
                                            div()
                                                .text_xs()
                                                .text_color(rgb(pal.muted))
                                                .child("Mono font:"),
                                        )
                                        .children(
                                            ["Menlo", "SF Mono", "JetBrains Mono", "Courier"]
                                                .into_iter()
                                                .enumerate()
                                                .map(|(i, f)| {
                                                    let active = self
                                                        .theme_config
                                                        .typography
                                                        .font_mono
                                                        .contains(f);
                                                    let font_name = f;
                                                    div()
                                                        .id(("st-font", i))
                                                        .px_2()
                                                        .py_0p5()
                                                        .rounded_md()
                                                        .text_xs()
                                                        .bg(rgb(if active {
                                                            pal.bg_active
                                                        } else {
                                                            pal.bg
                                                        }))
                                                        .border_1()
                                                        .border_color(rgb(if active {
                                                            pal.accent
                                                        } else {
                                                            pal.border
                                                        }))
                                                        .text_color(rgb(if active {
                                                            pal.accent_bright
                                                        } else {
                                                            pal.text
                                                        }))
                                                        .cursor_pointer()
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                this.theme_config
                                                                    .typography
                                                                    .font_mono =
                                                                    font_name.to_string();
                                                                cx.notify();
                                                            },
                                                        ))
                                                        .child(font_name)
                                                }),
                                        ),
                                    ),
                            ),
                    )
                    // Footer
                    .child(
                        div()
                            .px_5()
                            .py_3()
                            .bg(rgb(pal.ribbon_bg))
                            .border_t_1()
                            .border_color(rgb(pal.border))
                            .flex()
                            .items_center()
                            .justify_end()
                            .gap_2()
                            .child(action_btn("st-reset", "Reset Default").on_click(cx.listener(
                                |this, _, _, cx| {
                                    this.apply_theme_preset("obsidian");
                                    cx.notify();
                                },
                            )))
                            .child(
                                div()
                                    .id("st-save")
                                    .px_3()
                                    .py_1()
                                    .rounded_md()
                                    .bg(rgb(pal.accent))
                                    .text_color(rgb(0xffffff))
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.save_current_theme();
                                        this.show_settings = false;
                                        this.focus_area = FocusArea::Editor;
                                        cx.notify();
                                    }))
                                    .child("Save to .gph/theme.toml"),
                            ),
                    ),
            )
    }
}

fn ribbon_btn(id: &'static str, glyph: &'static str, color: u32) -> gpui::Stateful<gpui::Div> {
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

fn action_btn(id: &'static str, label: &'static str) -> gpui::Stateful<gpui::Div> {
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

fn mode_btn(id: &'static str, label: &'static str, active: bool) -> gpui::Stateful<gpui::Div> {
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

fn last_vault_file() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("gph").join("gpui-last-vault.txt"))
}

fn load_last_vault_path() -> Option<PathBuf> {
    let path = last_vault_file()?;
    let raw = fs::read_to_string(path).ok()?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        None
    } else {
        let p = PathBuf::from(trimmed);
        p.is_dir().then_some(p)
    }
}

fn save_last_vault_path(root: &Path) {
    if let Some(file) = last_vault_file() {
        if let Some(parent) = file.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(file, root.to_string_lossy().as_bytes());
    }
}

fn resolve_startup_vault() -> anyhow::Result<Vault> {
    if let Some(arg) = env::args().nth(1) {
        let p = PathBuf::from(arg);
        let vault = if p.join(".gph").is_dir() {
            Vault::open(p)?
        } else {
            Vault::init(p)?
        };
        save_last_vault_path(vault.root());
        return Ok(vault);
    }
    if let Ok(vault) = Vault::discover(".") {
        save_last_vault_path(vault.root());
        return Ok(vault);
    }
    if let Some(last) = load_last_vault_path() {
        if let Ok(vault) = Vault::open(last) {
            return Ok(vault);
        }
    }
    let fallback = PathBuf::from("graphene-vault");
    Vault::init(fallback)
}

fn main() -> anyhow::Result<()> {
    let vault = resolve_startup_vault()?;

    gpui_platform::application().run(move |cx: &mut App| {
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
