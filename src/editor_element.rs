use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    fill, font, point, px, rgb, size, App, Bounds, Element, ElementId, GlobalElementId,
    InspectorElementId, LayoutId, Pixels, Point, SharedString, Style, TextAlign, TextRun, Window,
    WrappedLine, WrappedLineLayout,
};

/// Cached shaped layout for a single buffer row, used for exact click/drag hit-testing.
pub struct RowLayout {
    pub bounds: Bounds<Pixels>,
    pub line_height: Pixels,
    pub text: String,
    pub layout: Arc<WrappedLineLayout>,
}

/// Shared per-frame layout cache mapping buffer row index -> shaped `RowLayout`.
#[derive(Clone, Default)]
pub struct EditorLayoutCache(pub Rc<RefCell<HashMap<usize, RowLayout>>>);

impl EditorLayoutCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// Convert a window-space pointer position into an exact UTF-8 character column on `row`.
    pub fn col_for_position(&self, row: usize, position: Point<Pixels>) -> Option<usize> {
        let map = self.0.borrow();
        let entry = map.get(&row)?;
        let local = point(
            position.x - entry.bounds.origin.x,
            (position.y - entry.bounds.origin.y).max(px(0.)),
        );
        let byte_idx = match entry
            .layout
            .closest_index_for_position(local, entry.line_height)
        {
            Ok(idx) | Err(idx) => idx,
        };
        let clamped = byte_idx.min(entry.text.len());
        let safe = floor_char_boundary(&entry.text, clamped);
        Some(entry.text[..safe].chars().count())
    }

    /// Find the cached row and exact UTF-8 character column at a window-space point.
    pub fn pos_for_point(&self, position: Point<Pixels>) -> Option<(usize, usize)> {
        let map = self.0.borrow();
        let (&row, entry) = map
            .iter()
            .find(|(_, e)| e.bounds.contains(&position))?;
        let local = point(
            position.x - entry.bounds.origin.x,
            (position.y - entry.bounds.origin.y).max(px(0.)),
        );
        let byte_idx = match entry
            .layout
            .closest_index_for_position(local, entry.line_height)
        {
            Ok(idx) | Err(idx) => idx,
        };
        let clamped = byte_idx.min(entry.text.len());
        let safe = floor_char_boundary(&entry.text, clamped);
        Some((row, entry.text[..safe].chars().count()))
    }

    /// Move vertically inside a wrapped logical row if another visual sub-row exists.
    /// Returns `Some(new_char_col)` when staying on the same logical row, or `None`
    /// when the caller should jump to the adjacent logical buffer row.
    pub fn visual_move_vertical(&self, row: usize, col: usize, dir: isize) -> Option<usize> {
        let map = self.0.borrow();
        let entry = map.get(&row)?;
        let byte_idx = char_to_byte(&entry.text, col);
        let cur = entry
            .layout
            .position_for_index(byte_idx, entry.line_height)?;
        let total_h = entry.bounds.size.height;
        let target_y = if dir < 0 {
            if cur.y < entry.line_height * 0.5 {
                return None;
            }
            cur.y - entry.line_height * 0.5
        } else {
            if cur.y + entry.line_height * 1.5 > total_h {
                return None;
            }
            cur.y + entry.line_height * 1.5
        };
        let next_byte = match entry
            .layout
            .closest_index_for_position(point(cur.x, target_y), entry.line_height)
        {
            Ok(idx) | Err(idx) => idx,
        };
        let clamped = next_byte.min(entry.text.len());
        let safe = floor_char_boundary(&entry.text, clamped);
        let next_col = entry.text[..safe].chars().count();
        (next_col != col).then_some(next_col)
    }
}

use std::ops::Range;

/// Custom GPUI `Element` rendering one Markdown buffer row using `shape_text` + `WrappedLine`.
/// Gives pixel-accurate soft-wrapping, multi-run syntax highlighting, find match highlights,
/// selection quads, blinking cursor placement, emoji width, and RTL.
pub struct EditorLineElement {
    pub row: usize,
    pub text: String,
    pub font_family: SharedString,
    pub font_size: Pixels,
    pub line_height: Pixels,
    pub text_color: u32,
    pub runs: Vec<(Range<usize>, u32)>,
    pub selection_color: u32,
    pub match_color: u32,
    pub active_match_color: u32,
    pub match_ranges: Vec<(usize, usize)>,
    pub active_match_range: Option<(usize, usize)>,
    pub cursor_color: u32,
    pub cursor_visible: bool,
    /// Optional `(start_char_col, end_char_col)` selection range within this row.
    pub selection: Option<(usize, usize)>,
    /// Optional cursor character column if this row is active.
    pub cursor_col: Option<usize>,
    pub rtl: bool,
    pub cache: EditorLayoutCache,
}

pub struct EditorLinePrepaint {
    wrapped: WrappedLine,
    bounds: Bounds<Pixels>,
}

impl Element for EditorLineElement {
    type RequestLayoutState = Rc<RefCell<Option<(Pixels, WrappedLine)>>>;
    type PrepaintState = Option<EditorLinePrepaint>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = gpui::relative(1.0).into();
        let line_height = self.line_height;
        let font_size = self.font_size;
        let text = if self.text.is_empty() {
            " ".to_string()
        } else {
            self.text.clone()
        };
        let text_runs = build_gpui_runs(
            &text,
            &self.runs,
            self.font_family.clone(),
            self.text_color,
        );
        let memo: Rc<RefCell<Option<(Pixels, WrappedLine)>>> = Rc::new(RefCell::new(None));
        let memo_layout = memo.clone();

        let layout_id = window.request_measured_layout(style, {
            let text_system = window.text_system().clone();
            move |known_dimensions, available_space, _window, _cx| {
                let wrap_width = known_dimensions.width.or(match available_space.width {
                    gpui::AvailableSpace::Definite(w) => Some(w),
                    _ => None,
                });
                let max_w = wrap_width.map(|w| w.max(px(40.)));
                let shaped = text_system
                    .shape_text(
                        SharedString::from(text.clone()),
                        font_size,
                        &text_runs,
                        max_w,
                        None,
                    )
                    .ok()
                    .and_then(|mut lines| lines.drain(..).next());
                if let Some(wl) = shaped {
                    let sz = wl.size(line_height);
                    if let Some(mw) = max_w {
                        *memo_layout.borrow_mut() = Some((mw, wl));
                    }
                    size(max_w.unwrap_or(sz.width), sz.height.max(line_height))
                } else {
                    size(max_w.unwrap_or(px(100.)), line_height)
                }
            }
        });

        let _ = cx;
        (layout_id, memo)
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        _cx: &mut App,
    ) -> Self::PrepaintState {
        let wrap_w = bounds.size.width.max(px(40.));
        let cached = request_layout.borrow_mut().take().and_then(|(w, wl)| {
            ((w - wrap_w).abs() < px(0.5)).then_some(wl)
        });
        let wrapped = if let Some(wl) = cached {
            wl
        } else {
            let display_text = if self.text.is_empty() {
                " ".to_string()
            } else {
                self.text.clone()
            };
            let text_runs = build_gpui_runs(
                &display_text,
                &self.runs,
                self.font_family.clone(),
                self.text_color,
            );
            window
                .text_system()
                .shape_text(
                    SharedString::from(display_text),
                    self.font_size,
                    &text_runs,
                    Some(wrap_w),
                    None,
                )
                .ok()
                .and_then(|mut lines| lines.drain(..).next())?
        };

        self.cache.0.borrow_mut().insert(
            self.row,
            RowLayout {
                bounds,
                line_height: self.line_height,
                text: self.text.clone(),
                layout: (*wrapped).clone(),
            },
        );

        Some(EditorLinePrepaint { wrapped, bounds })
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(state) = prepaint.as_ref() else {
            return;
        };
        let origin = state.bounds.origin;
        let line_height = self.line_height;
        let wrapped = &state.wrapped;

        // 0. Paint find-in-note match highlights.
        for &(ms, me) in &self.match_ranges {
            let is_active_match = self.active_match_range == Some((ms, me));
            let color = if is_active_match {
                self.active_match_color
            } else {
                self.match_color
            };
            paint_char_range_quads(
                &self.text,
                ms,
                me,
                wrapped,
                origin,
                state.bounds.size.width,
                line_height,
                color,
                window,
            );
        }

        // 1. Paint exact selection rectangles across wrapped sub-rows.
        if let Some((start_col, end_col)) = self.selection {
            paint_char_range_quads(
                &self.text,
                start_col,
                end_col,
                wrapped,
                origin,
                state.bounds.size.width,
                line_height,
                self.selection_color,
                window,
            );
        }

        // 2. Paint shaped text with accurate wrapping and RTL alignment.
        let align = if self.rtl {
            TextAlign::Right
        } else {
            TextAlign::Left
        };
        let _ = wrapped.paint(origin, line_height, align, Some(state.bounds), window, cx);

        // 3. Paint exact 2px cursor bar on the active row (respecting blink state).
        if self.cursor_visible {
            if let Some(col) = self.cursor_col {
                let byte_idx = if self.text.is_empty() {
                    0
                } else {
                    char_to_byte(&self.text, col)
                };
                let pos = wrapped
                    .position_for_index(byte_idx, line_height)
                    .unwrap_or_else(|| point(px(0.), px(0.)));
                let cursor_bounds = Bounds::new(
                    point(origin.x + pos.x, origin.y + pos.y + px(1.)),
                    size(px(2.), (line_height - px(2.)).max(px(12.))),
                );
                window.paint_quad(fill(cursor_bounds, rgb(self.cursor_color)));
            }
        }
    }
}

fn build_gpui_runs(
    text: &str,
    runs: &[(Range<usize>, u32)],
    font_family: SharedString,
    default_color: u32,
) -> Vec<TextRun> {
    if runs.is_empty() {
        return vec![TextRun {
            len: text.len(),
            font: font(font_family),
            color: rgb(default_color).into(),
            background_color: None,
            underline: None,
            strikethrough: None,
        }];
    }
    let mut out = Vec::with_capacity(runs.len());
    let mut cursor = 0usize;
    let total = text.len();
    for (range, color) in runs {
        let s = range.start.min(total);
        let e = range.end.min(total);
        if s > cursor {
            out.push(TextRun {
                len: s - cursor,
                font: font(font_family.clone()),
                color: rgb(default_color).into(),
                background_color: None,
                underline: None,
                strikethrough: None,
            });
            cursor = s;
        }
        if e > cursor {
            out.push(TextRun {
                len: e - cursor,
                font: font(font_family.clone()),
                color: rgb(*color).into(),
                background_color: None,
                underline: None,
                strikethrough: None,
            });
            cursor = e;
        }
    }
    if cursor < total {
        out.push(TextRun {
            len: total - cursor,
            font: font(font_family),
            color: rgb(default_color).into(),
            background_color: None,
            underline: None,
            strikethrough: None,
        });
    }
    out
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn paint_char_range_quads(
    text: &str,
    start_col: usize,
    end_col: usize,
    wrapped: &WrappedLine,
    origin: Point<Pixels>,
    max_width: Pixels,
    line_height: Pixels,
    color: u32,
    window: &mut Window,
) {
    if end_col <= start_col {
        return;
    }
    let s_byte = char_to_byte(text, start_col);
    let e_byte = char_to_byte(text, end_col);
    if let (Some(sp), Some(ep)) = (
        wrapped.position_for_index(s_byte, line_height),
        wrapped.position_for_index(e_byte, line_height),
    ) {
        if (sp.y - ep.y).abs() < px(1.) {
            let sel_bounds = Bounds::new(
                point(origin.x + sp.x, origin.y + sp.y),
                size((ep.x - sp.x).max(px(2.)), line_height),
            );
            window.paint_quad(fill(sel_bounds, rgb(color)));
        } else {
            let first = Bounds::new(
                point(origin.x + sp.x, origin.y + sp.y),
                size((max_width - sp.x).max(px(2.)), line_height),
            );
            window.paint_quad(fill(first, rgb(color)));
            let mut y = sp.y + line_height;
            while y + px(1.) < ep.y {
                let mid = Bounds::new(point(origin.x, origin.y + y), size(max_width, line_height));
                window.paint_quad(fill(mid, rgb(color)));
                y += line_height;
            }
            let last = Bounds::new(
                point(origin.x, origin.y + ep.y),
                size(ep.x.max(px(2.)), line_height),
            );
            window.paint_quad(fill(last, rgb(color)));
        }
    }
}

fn char_to_byte(s: &str, char_col: usize) -> usize {
    s.char_indices()
        .nth(char_col)
        .map(|(idx, _)| idx)
        .unwrap_or(s.len())
}

fn floor_char_boundary(s: &str, mut idx: usize) -> usize {
    idx = idx.min(s.len());
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

/// Read-only selectable shaped-text element for Preview mode, reusing the editor's
/// `shape_text` + `WrappedLine` hit-testing and quad selection painter.
pub struct SelectableTextElement {
    pub key: usize,
    pub text: String,
    pub font_family: SharedString,
    pub font_size: Pixels,
    pub line_height: Pixels,
    pub text_color: u32,
    pub selection_color: u32,
    pub selection: Option<(usize, usize)>,
    pub rtl: bool,
    pub cache: EditorLayoutCache,
}

impl Element for SelectableTextElement {
    type RequestLayoutState = ();
    type PrepaintState = Option<EditorLinePrepaint>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        _cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = gpui::relative(1.0).into();
        let line_height = self.line_height;
        let font_size = self.font_size;
        let text = if self.text.is_empty() {
            " ".to_string()
        } else {
            self.text.clone()
        };
        let runs = build_gpui_runs(&text, &[], self.font_family.clone(), self.text_color);
        let layout_id = window.request_measured_layout(style, {
            let text_system = window.text_system().clone();
            move |known_dimensions, available_space, _window, _cx| {
                let wrap_width = known_dimensions.width.or(match available_space.width {
                    gpui::AvailableSpace::Definite(w) => Some(w),
                    _ => None,
                });
                let max_w = wrap_width.map(|w| w.max(px(40.)));
                let shaped = text_system
                    .shape_text(
                        SharedString::from(text.clone()),
                        font_size,
                        &runs,
                        max_w,
                        None,
                    )
                    .ok()
                    .and_then(|mut lines| lines.drain(..).next());
                if let Some(wl) = shaped {
                    let sz = wl.size(line_height);
                    size(max_w.unwrap_or(sz.width), sz.height.max(line_height))
                } else {
                    size(max_w.unwrap_or(px(100.)), line_height)
                }
            }
        });
        (layout_id, ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        _cx: &mut App,
    ) -> Self::PrepaintState {
        let display_text = if self.text.is_empty() {
            " ".to_string()
        } else {
            self.text.clone()
        };
        let runs = build_gpui_runs(&display_text, &[], self.font_family.clone(), self.text_color);
        let wrap_w = bounds.size.width.max(px(40.));
        let wrapped = window
            .text_system()
            .shape_text(
                SharedString::from(display_text),
                self.font_size,
                &runs,
                Some(wrap_w),
                None,
            )
            .ok()
            .and_then(|mut lines| lines.drain(..).next())?;

        self.cache.0.borrow_mut().insert(
            self.key,
            RowLayout {
                bounds,
                line_height: self.line_height,
                text: self.text.clone(),
                layout: (*wrapped).clone(),
            },
        );
        Some(EditorLinePrepaint { wrapped, bounds })
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(state) = prepaint.as_ref() else {
            return;
        };
        if let Some((sc, ec)) = self.selection {
            paint_char_range_quads(
                &self.text,
                sc,
                ec,
                &state.wrapped,
                state.bounds.origin,
                state.bounds.size.width,
                self.line_height,
                self.selection_color,
                window,
            );
        }
        let align = if self.rtl {
            TextAlign::Right
        } else {
            TextAlign::Left
        };
        let _ = state.wrapped.paint(
            state.bounds.origin,
            self.line_height,
            align,
            Some(state.bounds),
            window,
            cx,
        );
    }
}
