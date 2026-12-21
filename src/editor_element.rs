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
}

/// Custom GPUI `Element` rendering one Markdown buffer row using `shape_text` + `WrappedLine`.
/// Gives pixel-accurate soft-wrapping, selection quads, cursor placement, emoji width, and RTL.
pub struct EditorLineElement {
    pub row: usize,
    pub text: String,
    pub font_family: SharedString,
    pub font_size: Pixels,
    pub line_height: Pixels,
    pub text_color: u32,
    pub selection_color: u32,
    pub cursor_color: u32,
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
    type RequestLayoutState = Option<WrappedLine>;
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
        let run = TextRun {
            len: text.len(),
            font: font(self.font_family.clone()),
            color: rgb(self.text_color).into(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };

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
                        &[run.clone()],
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

        // Shape lazily again in prepaint with final bounds width for exact wrapping.
        let _ = cx;
        (layout_id, None)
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
        let run = TextRun {
            len: display_text.len(),
            font: font(self.font_family.clone()),
            color: rgb(self.text_color).into(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let wrap_w = bounds.size.width.max(px(40.));
        let wrapped = window
            .text_system()
            .shape_text(
                SharedString::from(display_text),
                self.font_size,
                &[run],
                Some(wrap_w),
                None,
            )
            .ok()
            .and_then(|mut lines| lines.drain(..).next())?;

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

        // 1. Paint exact selection rectangles across wrapped sub-rows.
        if let Some((start_col, end_col)) = self.selection {
            if end_col > start_col {
                let s_byte = char_to_byte(&self.text, start_col);
                let e_byte = char_to_byte(&self.text, end_col);
                if let (Some(sp), Some(ep)) = (
                    wrapped.position_for_index(s_byte, line_height),
                    wrapped.position_for_index(e_byte, line_height),
                ) {
                    if (sp.y - ep.y).abs() < px(1.) {
                        let sel_bounds = Bounds::new(
                            point(origin.x + sp.x, origin.y + sp.y),
                            size((ep.x - sp.x).max(px(2.)), line_height),
                        );
                        window.paint_quad(fill(sel_bounds, rgb(self.selection_color)));
                    } else {
                        // First visual sub-row
                        let first = Bounds::new(
                            point(origin.x + sp.x, origin.y + sp.y),
                            size((state.bounds.size.width - sp.x).max(px(2.)), line_height),
                        );
                        window.paint_quad(fill(first, rgb(self.selection_color)));
                        // Middle full visual sub-rows
                        let mut y = sp.y + line_height;
                        while y + px(1.) < ep.y {
                            let mid = Bounds::new(
                                point(origin.x, origin.y + y),
                                size(state.bounds.size.width, line_height),
                            );
                            window.paint_quad(fill(mid, rgb(self.selection_color)));
                            y += line_height;
                        }
                        // Last visual sub-row
                        let last = Bounds::new(
                            point(origin.x, origin.y + ep.y),
                            size(ep.x.max(px(2.)), line_height),
                        );
                        window.paint_quad(fill(last, rgb(self.selection_color)));
                    }
                }
            }
        }

        // 2. Paint shaped text with accurate wrapping and RTL alignment.
        let align = if self.rtl {
            TextAlign::Right
        } else {
            TextAlign::Left
        };
        let _ = wrapped.paint(origin, line_height, align, Some(state.bounds), window, cx);

        // 3. Paint exact 2px cursor bar on the active row (even on wrapped sub-rows!).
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
