//! Stateless layout, hit-testing, Bezier sampling, and drawing helpers for Batch C
//! virtualized data, canvas, and history primitives:
//! `virtual_grid`, `curve_editor`, `sparkline` (`mini_chart`), `node_graph`, and `history_list`.

use tessera_core::{Border, Color, Point, Rect};
use tessera_render::{FontKind, Painter};
use tessera_theme::Theme;

use crate::icons::draw_named_icon;
use crate::tree::{
    CurveEditorState, HistoryListState, NodeGraphState, SparklineState, VirtualGridState,
};
use crate::virtual_scroll::VirtualWindow;

// ============================================================================
// 20. virtual_grid (backed by Phase 1 VirtualWindow + MarqueeSelection)
// ============================================================================

#[inline]
pub fn virtual_grid_cols(width: f32, item_w: f32, gap: f32) -> usize {
    let step = (item_w + gap).max(16.0);
    (((width + gap) / step).floor() as usize).max(1)
}

#[inline]
pub fn virtual_grid_rows(total_items: usize, cols: usize) -> usize {
    if total_items == 0 || cols == 0 {
        0
    } else {
        total_items.div_ceil(cols)
    }
}

pub fn virtual_grid_item_rect(
    rect: Rect,
    state: &VirtualGridState,
    cols: usize,
    index: usize,
) -> Rect {
    let row = index / cols;
    let col = index % cols;
    let x = rect.x + 8.0 + col as f32 * (state.item_w + state.gap);
    let y = rect.y + 8.0 + row as f32 * (state.item_h + state.gap) - state.scroll_y;
    Rect::new(x, y, state.item_w, state.item_h)
}

pub fn virtual_grid_hit_test(rect: Rect, state: &VirtualGridState, pos: Point) -> Option<usize> {
    if !rect.contains(pos) || state.items.is_empty() {
        return None;
    }
    let cols = virtual_grid_cols((rect.width - 16.0).max(16.0), state.item_w, state.gap);
    let row_h = (state.item_h + state.gap).max(16.0);
    let total_rows = virtual_grid_rows(state.items.len(), cols);
    let vw = VirtualWindow::new(total_rows, row_h, rect.height, state.scroll_y).with_padding(8.0, 8.0);
    let row = vw.hit_index(pos.y - rect.y)?;
    let lx = pos.x - (rect.x + 8.0);
    if lx < 0.0 {
        return None;
    }
    let col = (lx / (state.item_w + state.gap).max(16.0)).floor() as usize;
    if col >= cols {
        return None;
    }
    let idx = row * cols + col;
    if idx >= state.items.len() {
        return None;
    }
    let ir = virtual_grid_item_rect(rect, state, cols, idx);
    ir.contains(pos).then_some(idx)
}

pub fn draw_virtual_grid(
    painter: &mut Painter<'_>,
    rect: Rect,
    state: &VirtualGridState,
    cursor: Point,
    theme: &Theme,
    alpha: f32,
) {
    let p = &theme.palette;
    painter
        .quad(rect)
        .fill(p.bg_base.mul_alpha(alpha))
        .border(1.0, p.border_subtle.mul_alpha(alpha))
        .radius(10.0)
        .draw();

    painter.push_clip(rect.inset(2.0));
    let cols = virtual_grid_cols((rect.width - 16.0).max(16.0), state.item_w, state.gap);
    let row_h = (state.item_h + state.gap).max(16.0);
    let total_rows = virtual_grid_rows(state.items.len(), cols);
    let vr = VirtualWindow::new(total_rows, row_h, rect.height, state.scroll_y)
        .with_padding(8.0, 8.0)
        .compute();

    for (row_idx, y) in vr.visible_rows(rect.y + 8.0) {
        for col in 0..cols {
            let idx = row_idx * cols + col;
            if idx >= state.items.len() {
                break;
            }
            let item = &state.items[idx];
            let x = rect.x + 8.0 + col as f32 * (state.item_w + state.gap);
            let card = Rect::new(x, y, state.item_w, state.item_h);
            let is_sel = state.selected.iter().any(|s| s == &item.id);
            let is_hov = card.contains(cursor);
            painter
                .quad(card)
                .fill(if is_sel {
                    p.accent.with_alpha(0.18 * alpha)
                } else if is_hov {
                    p.bg_hover.mul_alpha(alpha)
                } else {
                    p.bg_elevated.mul_alpha(alpha)
                })
                .border(
                    if is_sel { 1.5 } else { 1.0 },
                    (if is_sel { p.accent } else { p.border_subtle }).mul_alpha(alpha),
                )
                .radius(9.0)
                .draw();
            let thumb = Rect::new(card.x + 6.0, card.y + 6.0, (card.width - 12.0).max(16.0), (card.height - 34.0).max(16.0));
            let tint = item.color.unwrap_or(p.bg_surface);
            painter.fill_rounded(thumb, 6.0, tint.mul_alpha(alpha));
            if let Some(ic) = &item.icon {
                draw_named_icon(painter, ic, thumb.center(), p.text_secondary.mul_alpha(alpha));
            }
            painter.text_centered(
                &item.label,
                Rect::new(card.x + 4.0, card.bottom() - 24.0, (card.width - 8.0).max(12.0), 20.0),
                11.0,
                (if is_sel { p.accent } else { p.text_primary }).mul_alpha(alpha),
                if is_sel { FontKind::Bold } else { FontKind::Regular },
            );
        }
    }
    painter.pop_clip();
}

// ============================================================================
// 21. curve_editor (domain-agnostic 2D cubic Bezier / easing editor)
// ============================================================================

#[inline]
pub fn curve_to_screen(rect: Rect, state: &CurveEditorState, x: f32, y: f32) -> Point {
    let inner = rect.inset(14.0);
    let rx = (state.max_x - state.min_x).max(1e-5);
    let ry = (state.max_y - state.min_y).max(1e-5);
    let nx = ((x - state.min_x) / rx).clamp(0.0, 1.0);
    let ny = ((y - state.min_y) / ry).clamp(0.0, 1.0);
    Point::new(inner.x + nx * inner.width, inner.bottom() - ny * inner.height)
}

#[inline]
pub fn screen_to_curve(rect: Rect, state: &CurveEditorState, pos: Point) -> (f32, f32) {
    let inner = rect.inset(14.0);
    let nx = ((pos.x - inner.x) / inner.width.max(1.0)).clamp(0.0, 1.0);
    let ny = ((inner.bottom() - pos.y) / inner.height.max(1.0)).clamp(0.0, 1.0);
    let mut x = state.min_x + nx * (state.max_x - state.min_x);
    let mut y = state.min_y + ny * (state.max_y - state.min_y);
    if state.snap > 0.0 {
        x = (x / state.snap).round() * state.snap;
        y = (y / state.snap).round() * state.snap;
    }
    (x.clamp(state.min_x, state.max_x), y.clamp(state.min_y, state.max_y))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CurveHit {
    Point(usize),
    OutHandle(usize),
    InHandle(usize),
}

pub fn curve_editor_hit_test(rect: Rect, state: &CurveEditorState, pos: Point) -> Option<CurveHit> {
    for (i, pt) in state.points.iter().enumerate() {
        let sp = curve_to_screen(rect, state, pt.x, pt.y);
        if (pos.x - sp.x).hypot(pos.y - sp.y) <= 10.0 {
            return Some(CurveHit::Point(i));
        }
        let op = curve_to_screen(rect, state, pt.x + pt.out_dx, pt.y + pt.out_dy);
        if (pos.x - op.x).hypot(pos.y - op.y) <= 8.0 {
            return Some(CurveHit::OutHandle(i));
        }
        let ip = curve_to_screen(rect, state, pt.x + pt.in_dx, pt.y + pt.in_dy);
        if (pos.x - ip.x).hypot(pos.y - ip.y) <= 8.0 {
            return Some(CurveHit::InHandle(i));
        }
    }
    None
}

#[inline]
pub fn cubic_bezier(p0: Point, p1: Point, p2: Point, p3: Point, t: f32) -> Point {
    let u = 1.0 - t;
    let tt = t * t;
    let uu = u * u;
    let uuu = uu * u;
    let ttt = tt * t;
    Point::new(
        uuu * p0.x + 3.0 * uu * t * p1.x + 3.0 * u * tt * p2.x + ttt * p3.x,
        uuu * p0.y + 3.0 * uu * t * p1.y + 3.0 * u * tt * p2.y + ttt * p3.y,
    )
}

pub fn draw_curve_editor(
    painter: &mut Painter<'_>,
    rect: Rect,
    state: &CurveEditorState,
    theme: &Theme,
    alpha: f32,
) {
    let p = &theme.palette;
    painter
        .quad(rect)
        .fill(p.bg_elevated.mul_alpha(alpha))
        .border(1.0, p.border_subtle.mul_alpha(alpha))
        .radius(10.0)
        .draw();

    let inner = rect.inset(14.0);
    if state.grid {
        for i in 0..=4 {
            let t = i as f32 / 4.0;
            let gx = inner.x + t * inner.width;
            let gy = inner.y + t * inner.height;
            painter.line(Point::new(gx, inner.y), Point::new(gx, inner.bottom()), 1.0, p.border_subtle.with_alpha(0.55 * alpha));
            painter.line(Point::new(inner.x, gy), Point::new(inner.right(), gy), 1.0, p.border_subtle.with_alpha(0.55 * alpha));
        }
    }

    // Draw Bezier segments between sorted points
    for w in state.points.windows(2) {
        let a = &w[0];
        let b = &w[1];
        let p0 = curve_to_screen(rect, state, a.x, a.y);
        let p1 = curve_to_screen(rect, state, a.x + a.out_dx, a.y + a.out_dy);
        let p2 = curve_to_screen(rect, state, b.x + b.in_dx, b.y + b.in_dy);
        let p3 = curve_to_screen(rect, state, b.x, b.y);
        let mut prev = p0;
        for step in 1..=20 {
            let cur = cubic_bezier(p0, p1, p2, p3, step as f32 / 20.0);
            painter.line(prev, cur, 2.2, p.accent.mul_alpha(alpha));
            prev = cur;
        }
    }

    // Draw tangent handles & control nodes
    for (i, pt) in state.points.iter().enumerate() {
        let sp = curve_to_screen(rect, state, pt.x, pt.y);
        let is_sel = state.selected_point == Some(i);
        if is_sel {
            let op = curve_to_screen(rect, state, pt.x + pt.out_dx, pt.y + pt.out_dy);
            let ip = curve_to_screen(rect, state, pt.x + pt.in_dx, pt.y + pt.in_dy);
            painter.line(sp, op, 1.1, p.text_muted.with_alpha(0.75 * alpha));
            painter.line(sp, ip, 1.1, p.text_muted.with_alpha(0.75 * alpha));
            painter.fill_rounded(Rect::new(op.x - 4.0, op.y - 4.0, 8.0, 8.0), 4.0, p.accent_secondary.mul_alpha(alpha));
            painter.fill_rounded(Rect::new(ip.x - 4.0, ip.y - 4.0, 8.0, 8.0), 4.0, p.accent_secondary.mul_alpha(alpha));
        }
        painter
            .quad(Rect::new(sp.x - 5.5, sp.y - 5.5, 11.0, 11.0))
            .fill((if is_sel { p.accent } else { Color::WHITE }).mul_alpha(alpha))
            .border(1.8, p.accent.mul_alpha(alpha))
            .radius(5.5)
            .draw();
    }
}

// ============================================================================
// 22. sparkline / mini_chart
// ============================================================================

pub fn draw_sparkline(
    painter: &mut Painter<'_>,
    rect: Rect,
    state: &SparklineState,
    theme: &Theme,
    alpha: f32,
) {
    let p = &theme.palette;
    let col = state.color.unwrap_or(p.accent).mul_alpha(alpha);
    painter
        .quad(rect)
        .fill(p.bg_elevated.mul_alpha(alpha))
        .border(1.0, p.border_subtle.mul_alpha(alpha))
        .radius(9.0)
        .draw();

    let inner = rect.inset(8.0);
    if state.grid {
        for i in 1..=3 {
            let gy = inner.y + (i as f32 / 4.0) * inner.height;
            painter.line(Point::new(inner.x, gy), Point::new(inner.right(), gy), 1.0, p.border_subtle.with_alpha(0.45 * alpha));
        }
    }
    if state.data.is_empty() {
        return;
    }

    let d_min = state.min.unwrap_or_else(|| state.data.iter().copied().fold(f32::INFINITY, f32::min));
    let d_max = state.max.unwrap_or_else(|| state.data.iter().copied().fold(f32::NEG_INFINITY, f32::max));
    let range = (d_max - d_min).max(1e-5);
    let n = state.data.len();

    if state.mode == "bar" {
        let step_w = inner.width / n as f32;
        let bar_w = (step_w * 0.72).max(2.0);
        for (i, &val) in state.data.iter().enumerate() {
            let t = ((val - d_min) / range).clamp(0.0, 1.0);
            let h = (t * inner.height).max(2.0);
            let br = Rect::new(inner.x + i as f32 * step_w + (step_w - bar_w) * 0.5, inner.bottom() - h, bar_w, h);
            painter.fill_rounded(br, 2.5, col);
        }
        return;
    }

    let pts: Vec<Point> = state
        .data
        .iter()
        .enumerate()
        .map(|(i, &val)| {
            let tx = if n <= 1 { 0.5 } else { i as f32 / (n - 1) as f32 };
            let ty = ((val - d_min) / range).clamp(0.0, 1.0);
            Point::new(inner.x + tx * inner.width, inner.bottom() - ty * inner.height)
        })
        .collect();

    if state.mode == "area" || state.fill {
        for w in pts.windows(2) {
            let mid_x = (w[0].x + w[1].x) * 0.5;
            let avg_y = (w[0].y + w[1].y) * 0.5;
            let sw = (w[1].x - w[0].x).max(1.0);
            painter.fill_rounded(
                Rect::new(mid_x - sw * 0.5, avg_y, sw + 0.5, (inner.bottom() - avg_y).max(0.0)),
                0.0,
                col.with_alpha(0.16 * alpha),
            );
        }
    }
    for w in pts.windows(2) {
        painter.line(w[0], w[1], 2.0, col);
    }
}

// ============================================================================
// 23. node_graph (reusable pan/zoom node & wire canvas)
// ============================================================================

#[inline]
pub fn graph_node_rect(canvas: Rect, state: &NodeGraphState, idx: usize) -> Rect {
    let n = &state.nodes[idx];
    let z = state.zoom.clamp(0.35, 2.5);
    Rect::new(
        canvas.x + (n.x + state.pan_x) * z,
        canvas.y + (n.y + state.pan_y) * z,
        n.w * z,
        n.h * z,
    )
}

#[inline]
pub fn graph_pin_pos(node_r: Rect, is_output: bool, pin_idx: usize, pin_count: usize) -> Point {
    let count = pin_count.max(1) as f32;
    let body_y = node_r.y + 28.0;
    let body_h = (node_r.height - 32.0).max(16.0);
    let y = body_y + ((pin_idx as f32 + 0.5) / count) * body_h;
    Point::new(if is_output { node_r.right() } else { node_r.x }, y)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeGraphHit {
    OutputPin(String, usize),
    InputPin(String, usize),
    Node(String),
}

pub fn node_graph_hit_test(canvas: Rect, state: &NodeGraphState, pos: Point) -> Option<NodeGraphHit> {
    if !canvas.contains(pos) {
        return None;
    }
    for (idx, node) in state.nodes.iter().enumerate().rev() {
        let nr = graph_node_rect(canvas, state, idx);
        for (pi, _) in node.outputs.iter().enumerate() {
            let pp = graph_pin_pos(nr, true, pi, node.outputs.len());
            if (pos.x - pp.x).hypot(pos.y - pp.y) <= 9.0 {
                return Some(NodeGraphHit::OutputPin(node.id.clone(), pi));
            }
        }
        for (pi, _) in node.inputs.iter().enumerate() {
            let pp = graph_pin_pos(nr, false, pi, node.inputs.len());
            if (pos.x - pp.x).hypot(pos.y - pp.y) <= 9.0 {
                return Some(NodeGraphHit::InputPin(node.id.clone(), pi));
            }
        }
        if nr.contains(pos) {
            return Some(NodeGraphHit::Node(node.id.clone()));
        }
    }
    None
}

pub fn draw_node_graph(
    painter: &mut Painter<'_>,
    rect: Rect,
    state: &NodeGraphState,
    cursor: Point,
    theme: &Theme,
    alpha: f32,
) {
    let p = &theme.palette;
    painter
        .quad(rect)
        .fill(p.bg_base.mul_alpha(alpha))
        .border(1.0, p.border_subtle.mul_alpha(alpha))
        .radius(10.0)
        .draw();
    painter.push_clip(rect.inset(2.0));

    // Subtle pan grid
    let step = (28.0 * state.zoom.clamp(0.35, 2.5)).max(12.0);
    let ox = (state.pan_x * state.zoom).rem_euclid(step);
    let oy = (state.pan_y * state.zoom).rem_euclid(step);
    let mut gx = rect.x + ox;
    while gx < rect.right() {
        painter.line(Point::new(gx, rect.y), Point::new(gx, rect.bottom()), 1.0, p.border_subtle.with_alpha(0.32 * alpha));
        gx += step;
    }
    let mut gy = rect.y + oy;
    while gy < rect.bottom() {
        painter.line(Point::new(rect.x, gy), Point::new(rect.right(), gy), 1.0, p.border_subtle.with_alpha(0.32 * alpha));
        gy += step;
    }

    // Wires (cubic Bezier)
    for edge in &state.edges {
        let Some(fi) = state.nodes.iter().position(|n| n.id == edge.from_node) else { continue; };
        let Some(ti) = state.nodes.iter().position(|n| n.id == edge.to_node) else { continue; };
        let fr = graph_node_rect(rect, state, fi);
        let tr = graph_node_rect(rect, state, ti);
        let p0 = graph_pin_pos(fr, true, edge.from_pin, state.nodes[fi].outputs.len());
        let p3 = graph_pin_pos(tr, false, edge.to_pin, state.nodes[ti].inputs.len());
        let dx = ((p3.x - p0.x).abs() * 0.5).max(36.0);
        let p1 = Point::new(p0.x + dx, p0.y);
        let p2 = Point::new(p3.x - dx, p3.y);
        let mut prev = p0;
        for s in 1..=16 {
            let cur = cubic_bezier(p0, p1, p2, p3, s as f32 / 16.0);
            painter.line(prev, cur, 2.0, p.accent.with_alpha(0.85 * alpha));
            prev = cur;
        }
    }

    // Live connecting wire
    if let Some((ref fnid, fpin)) = state.connecting_from {
        if let Some(fi) = state.nodes.iter().position(|n| &n.id == fnid) {
            let fr = graph_node_rect(rect, state, fi);
            let p0 = graph_pin_pos(fr, true, fpin, state.nodes[fi].outputs.len());
            painter.line(p0, cursor, 2.0, p.accent_secondary.mul_alpha(alpha));
        }
    }

    // Nodes
    for (idx, node) in state.nodes.iter().enumerate() {
        let nr = graph_node_rect(rect, state, idx);
        painter
            .quad(nr)
            .fill(p.bg_elevated.mul_alpha(alpha))
            .border(if node.selected { 1.8 } else { 1.0 }, (if node.selected { p.accent } else { p.border_strong }).mul_alpha(alpha))
            .radius(9.0)
            .draw();
        let hdr = Rect::new(nr.x, nr.y, nr.width, 24.0_f32.min(nr.height));
        painter.fill_rounded(hdr, tessera_core::CornerRadius::new(9.0, 9.0, 0.0, 0.0), p.bg_surface.mul_alpha(alpha));
        painter.text_left_center(
            &node.title,
            Rect::new(hdr.x + 9.0, hdr.y, (hdr.width - 18.0).max(16.0), hdr.height),
            11.4,
            p.text_primary.mul_alpha(alpha),
            FontKind::Bold,
        );
        for (pi, _) in node.inputs.iter().enumerate() {
            let pp = graph_pin_pos(nr, false, pi, node.inputs.len());
            painter.fill_rounded(Rect::new(pp.x - 4.5, pp.y - 4.5, 9.0, 9.0), 4.5, p.accent_sky.mul_alpha(alpha));
        }
        for (pi, _) in node.outputs.iter().enumerate() {
            let pp = graph_pin_pos(nr, true, pi, node.outputs.len());
            painter.fill_rounded(Rect::new(pp.x - 4.5, pp.y - 4.5, 9.0, 9.0), 4.5, p.accent.mul_alpha(alpha));
        }
    }
    painter.pop_clip();
}

// ============================================================================
// 24. history_list (virtualized undo/redo step list)
// ============================================================================

pub const HISTORY_ROW_H: f32 = 28.0;

pub fn history_list_hit_test(rect: Rect, state: &HistoryListState, pos: Point) -> Option<usize> {
    if !rect.contains(pos) || state.items.is_empty() {
        return None;
    }
    let vw = VirtualWindow::new(state.items.len(), HISTORY_ROW_H, rect.height, state.scroll_y)
        .with_padding(4.0, 4.0);
    vw.hit_index(pos.y - rect.y)
}

pub fn draw_history_list(
    painter: &mut Painter<'_>,
    rect: Rect,
    state: &HistoryListState,
    cursor: Point,
    theme: &Theme,
    alpha: f32,
) {
    let p = &theme.palette;
    painter
        .quad(rect)
        .fill(p.bg_elevated.mul_alpha(alpha))
        .border(1.0, p.border_subtle.mul_alpha(alpha))
        .radius(10.0)
        .draw();
    painter.push_clip(rect.inset(2.0));
    let vr = VirtualWindow::new(state.items.len(), HISTORY_ROW_H, rect.height, state.scroll_y)
        .with_padding(4.0, 4.0)
        .compute();
    for (idx, y) in vr.visible_rows(rect.y + 4.0) {
        let item = &state.items[idx];
        let row = Rect::new(rect.x + 5.0, y, (rect.width - 10.0).max(20.0), HISTORY_ROW_H - 2.0);
        let is_active = idx == state.active_index;
        let is_future = idx > state.active_index;
        if is_active {
            painter.fill_rounded(row, 6.0, p.accent.with_alpha(0.18 * alpha));
        } else if row.contains(cursor) {
            painter.fill_rounded(row, 6.0, p.bg_hover.mul_alpha(alpha));
        }
        let fg = if is_active {
            p.accent
        } else if is_future {
            p.text_muted.with_alpha(0.6)
        } else {
            p.text_primary
        };
        let ic = item.icon.as_deref().unwrap_or("history");
        draw_named_icon(painter, ic, Point::new(row.x + 12.0, row.center().y), fg.mul_alpha(alpha));
        painter.text_left_center(
            &item.label,
            Rect::new(row.x + 26.0, row.y, (row.width - 78.0).max(20.0), row.height),
            11.8,
            fg.mul_alpha(alpha),
            if is_active { FontKind::Bold } else { FontKind::Regular },
        );
        if let Some(t) = &item.time {
            painter.text_right_center(t, Rect::new(row.right() - 52.0, row.y, 46.0, row.height), 10.0, p.text_muted.mul_alpha(alpha), FontKind::Mono);
        }
    }
    painter.pop_clip();
    let _ = Border::new(0.0, Color::TRANSPARENT);
}
