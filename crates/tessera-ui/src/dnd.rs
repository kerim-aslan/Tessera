//! Engine-level Drag-and-Drop state and reusable rubber-band / marquee selection helper.

use std::path::PathBuf;

use tessera_core::{Border, Point, Rect};
use tessera_render::Painter;
use tessera_theme::Theme;

use crate::tree::NodeId;
use crate::value::UiValue;

/// Typed payload carried by an active drag-and-drop operation.
#[derive(Debug, Clone, PartialEq)]
pub enum DragPayload {
    Text(String),
    Custom { kind: String, data: UiValue },
    ExternalFiles(Vec<PathBuf>),
}

impl DragPayload {
    /// Returns the logical MIME-like payload tag matched against `UiNode::drop_accept`.
    pub fn kind_tag(&self) -> &str {
        match self {
            DragPayload::Text(_) => "text",
            DragPayload::Custom { kind, .. } => kind.as_str(),
            DragPayload::ExternalFiles(_) => "files",
        }
    }

    /// Converts this payload to a `UiValue` passed as the `value` argument of `on_drop`.
    pub fn to_ui_value(&self) -> UiValue {
        match self {
            DragPayload::Text(s) => UiValue::String(s.clone()),
            DragPayload::Custom { data, .. } => data.clone(),
            DragPayload::ExternalFiles(paths) => UiValue::Tuple(
                paths
                    .iter()
                    .map(|p| UiValue::String(p.to_string_lossy().into_owned()))
                    .collect(),
            ),
        }
    }

    /// Checks whether a target's `drop_accept` spec matches this payload.
    /// Empty/`None` accepts everything; comma-separated tags (e.g. `"files,text"`) match any listed tag or `"*"`.
    pub fn matches_accept(&self, accept: Option<&str>) -> bool {
        let Some(spec) = accept else {
            return true;
        };
        let trimmed = spec.trim();
        if trimmed.is_empty() || trimmed == "*" {
            return true;
        }
        let my_kind = self.kind_tag();
        trimmed.split(',').any(|tok| {
            let t = tok.trim();
            t == "*" || t.eq_ignore_ascii_case(my_kind)
        })
    }
}

/// Active drag-and-drop operation owned by `TessRuntime`.
#[derive(Debug, Clone)]
pub struct DragDropState {
    pub source: Option<NodeId>,
    pub payload: DragPayload,
    pub start_pos: Point,
    pub current_pos: Point,
    pub ghost_rect: Rect,
    pub ghost_label: String,
    pub active_target: Option<NodeId>,
    pub accepted: bool,
}

impl DragDropState {
    pub fn new(
        source: Option<NodeId>,
        payload: DragPayload,
        start_pos: Point,
        ghost_size: (f32, f32),
        ghost_label: impl Into<String>,
    ) -> Self {
        let (gw, gh) = (ghost_size.0.max(24.0), ghost_size.1.max(20.0));
        Self {
            source,
            payload,
            start_pos,
            current_pos: start_pos,
            ghost_rect: Rect::new(start_pos.x - gw * 0.5, start_pos.y - gh * 0.5, gw, gh),
            ghost_label: ghost_label.into(),
            active_target: None,
            accepted: false,
        }
    }

    pub fn update_pos(&mut self, pos: Point) {
        self.current_pos = pos;
        let gw = self.ghost_rect.width;
        let gh = self.ghost_rect.height;
        self.ghost_rect = Rect::new(pos.x + 10.0, pos.y + 10.0, gw, gh);
    }

    pub fn draw_ghost(&self, painter: &mut Painter<'_>, theme: &Theme) {
        let p = &theme.palette;
        let r = self.ghost_rect;
        let border_col = if self.accepted { p.accent } else { p.border_strong };
        painter
            .quad(r)
            .fill(p.bg_elevated.with_alpha(0.88))
            .border(1.4, border_col.with_alpha(0.92))
            .radius(8.0)
            .draw();
        if !self.ghost_label.is_empty() {
            painter.text_left_center(
                &self.ghost_label,
                Rect::new(r.x + 10.0, r.y, (r.width - 20.0).max(8.0), r.height),
                11.8,
                p.text_primary,
                tessera_render::FontKind::Bold,
            );
        }
    }
}

/// Reusable rubber-band / marquee selection rectangle helper for multi-select lists & grids.
#[derive(Debug, Clone, Default)]
pub struct MarqueeSelection {
    pub active: bool,
    pub anchor: Point,
    pub current: Point,
}

impl MarqueeSelection {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn begin(&mut self, pos: Point) {
        self.active = true;
        self.anchor = pos;
        self.current = pos;
    }

    pub fn update(&mut self, pos: Point) {
        if self.active {
            self.current = pos;
        }
    }

    pub fn finish(&mut self) -> Option<Rect> {
        if !self.active {
            return None;
        }
        let r = self.rect();
        self.active = false;
        r
    }

    pub fn cancel(&mut self) {
        self.active = false;
    }

    /// Returns the normalized marquee rectangle while active (and at least 2x2 px).
    pub fn rect(&self) -> Option<Rect> {
        if !self.active {
            return None;
        }
        let x0 = self.anchor.x.min(self.current.x);
        let y0 = self.anchor.y.min(self.current.y);
        let w = (self.anchor.x - self.current.x).abs();
        let h = (self.anchor.y - self.current.y).abs();
        if w < 1.0 && h < 1.0 {
            return None;
        }
        Some(Rect::new(x0, y0, w, h))
    }

    /// Returns indices of item rects intersecting the active marquee rectangle.
    pub fn intersects_indices(&self, item_rects: &[Rect]) -> Vec<usize> {
        let Some(mr) = self.rect() else {
            return Vec::new();
        };
        item_rects
            .iter()
            .enumerate()
            .filter_map(|(idx, r)| rects_intersect(mr, *r).then_some(idx))
            .collect()
    }

    pub fn draw(&self, painter: &mut Painter<'_>, theme: &Theme) {
        let Some(r) = self.rect() else {
            return;
        };
        let accent = theme.palette.accent;
        painter.fill_rounded(r, 3.0, accent.with_alpha(0.16));
        painter.stroke_rounded(r, 3.0, Border::new(1.2, accent.with_alpha(0.85)));
    }
}

#[inline]
pub fn rects_intersect(a: Rect, b: Rect) -> bool {
    a.x < b.x + b.width && a.x + a.width > b.x && a.y < b.y + b.height && a.y + a.height > b.y
}
