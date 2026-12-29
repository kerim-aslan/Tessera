//! Reusable windowing / virtualization helper for large lists, trees, tables, and logs.
//!
//! Computes only the visible index range from `scroll_y` + viewport height + row height
//! (+ overscan), so 10,000+ items render smoothly in `O(visible)` without spawning
//! 10,000 `UiNode` slots inside `UiTree`.

use std::ops::Range;

/// Computed slice of items intersecting the visible viewport (including overscan).
#[derive(Debug, Clone, PartialEq)]
pub struct VirtualRange {
    pub range: Range<usize>,
    pub total_height: f32,
    pub max_scroll_y: f32,
    pub clamped_scroll_y: f32,
    pub row_height: f32,
}

impl VirtualRange {
    /// Returns the top Y offset (relative to the scrollable content origin) of item `index`.
    #[inline]
    pub fn item_offset_y(&self, index: usize) -> f32 {
        index as f32 * self.row_height
    }

    /// Returns the viewport-relative Y coordinate of item `index` after scrolling.
    #[inline]
    pub fn item_screen_y(&self, origin_y: f32, index: usize) -> f32 {
        origin_y + self.item_offset_y(index) - self.clamped_scroll_y
    }

    /// Iterates `(index, screen_y)` for all visible items (including overscan).
    pub fn visible_rows(&self, origin_y: f32) -> impl Iterator<Item = (usize, f32)> + '_ {
        self.range
            .clone()
            .map(move |idx| (idx, self.item_screen_y(origin_y, idx)))
    }
}

/// Stateless fixed-row-height windowing helper usable by `Table`, `TreeView`,
/// `LayerList`, `Console`, and future grid/list views.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VirtualWindow {
    pub total_items: usize,
    pub row_height: f32,
    pub viewport_height: f32,
    pub scroll_y: f32,
    pub overscan: usize,
    pub padding_top: f32,
    pub padding_bottom: f32,
}

impl VirtualWindow {
    pub fn new(total_items: usize, row_height: f32, viewport_height: f32, scroll_y: f32) -> Self {
        Self {
            total_items,
            row_height: row_height.max(1.0),
            viewport_height: viewport_height.max(0.0),
            scroll_y,
            overscan: 2,
            padding_top: 0.0,
            padding_bottom: 0.0,
        }
    }

    pub fn with_overscan(mut self, overscan: usize) -> Self {
        self.overscan = overscan;
        self
    }

    pub fn with_padding(mut self, top: f32, bottom: f32) -> Self {
        self.padding_top = top.max(0.0);
        self.padding_bottom = bottom.max(0.0);
        self
    }

    /// Computes the visible index range `[start..end)` and clamped scroll bounds in `O(1)`.
    pub fn compute(&self) -> VirtualRange {
        let total_height =
            self.padding_top + self.total_items as f32 * self.row_height + self.padding_bottom;
        let max_scroll_y = (total_height - self.viewport_height).max(0.0);
        let clamped_scroll_y = self.scroll_y.clamp(0.0, max_scroll_y);

        if self.total_items == 0 || self.viewport_height <= 0.0 {
            return VirtualRange {
                range: 0..0,
                total_height,
                max_scroll_y,
                clamped_scroll_y,
                row_height: self.row_height,
            };
        }

        let vis_top = (clamped_scroll_y - self.padding_top).max(0.0);
        let vis_bottom = (clamped_scroll_y + self.viewport_height - self.padding_top).max(0.0);
        let first = (vis_top / self.row_height).floor().max(0.0) as usize;
        let last = (vis_bottom / self.row_height).ceil().max(0.0) as usize;

        let start = first.saturating_sub(self.overscan).min(self.total_items);
        let end = last.saturating_add(self.overscan).min(self.total_items);

        VirtualRange {
            range: start..end,
            total_height,
            max_scroll_y,
            clamped_scroll_y,
            row_height: self.row_height,
        }
    }

    /// Resolves the item index under viewport-relative `local_y` in `O(1)`.
    #[inline]
    pub fn hit_index(&self, local_y: f32) -> Option<usize> {
        if self.total_items == 0 || local_y < 0.0 || local_y > self.viewport_height {
            return None;
        }
        let vr = self.compute();
        let content_y = local_y + vr.clamped_scroll_y - self.padding_top;
        if content_y < 0.0 {
            return None;
        }
        let idx = (content_y / self.row_height).floor() as usize;
        (idx < self.total_items).then_some(idx)
    }

    /// Computes the minimal `scroll_y` adjustment so `index` is completely inside the viewport.
    pub fn ensure_visible_scroll(&self, index: usize) -> f32 {
        let vr = self.compute();
        if self.total_items == 0 {
            return 0.0;
        }
        let idx = index.min(self.total_items - 1);
        let top = self.padding_top + idx as f32 * self.row_height;
        let bottom = top + self.row_height;
        let next = if top < vr.clamped_scroll_y {
            top
        } else if bottom > vr.clamped_scroll_y + self.viewport_height {
            bottom - self.viewport_height
        } else {
            vr.clamped_scroll_y
        };
        next.clamp(0.0, vr.max_scroll_y)
    }

    /// Computes the clamped vertical scroll position for a mouse wheel delta.
    pub fn scroll_by(&self, delta_y: f32) -> f32 {
        let vr = self.compute();
        (vr.clamped_scroll_y - delta_y).clamp(0.0, vr.max_scroll_y)
    }
}
