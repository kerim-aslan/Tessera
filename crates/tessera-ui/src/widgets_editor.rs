//! File explorer & code editor widget helpers:
//! `split_pane`, `tree_view`, `breadcrumb`, `table`, `tabs`, `command_palette`, `code_view`.

use tessera_core::{Border, Color, Point, Rect, Shadow, Size, TextMeasurer};
use tessera_render::{FontKind, Painter};
use tessera_theme::Theme;

use crate::icons::draw_named_icon;
use crate::tree::{CommandItem, CrumbItem, TabItem, TableColumn, TableRow, TreeItem};
use crate::widgets_ext::{cursor_to_line_col, draw_kbd_pill, line_col_to_cursor};

pub const SPLIT_HANDLE_THICKNESS: f32 = 6.0;
pub const TREE_ROW_H: f32 = 28.0;
pub const TABLE_HEADER_H: f32 = 32.0;
pub const TABLE_ROW_H: f32 = 30.0;
pub const CODE_LINE_H: f32 = 20.0;

/// Splits `bounds` into `(first_rect, handle_rect, second_rect)` respecting minimum sizes.
pub fn split_pane_rects(
    bounds: Rect,
    vertical: bool,
    ratio: f32,
    min_first: f32,
    min_second: f32,
) -> (Rect, Rect, Rect) {
    let total = if vertical { bounds.height } else { bounds.width };
    let usable = (total - SPLIT_HANDLE_THICKNESS).max(0.0);
    let max_first = (usable - min_second).max(min_first.min(usable));
    let first_sz = (usable * ratio.clamp(0.05, 0.95)).clamp(min_first.min(usable), max_first);
    let second_sz = (usable - first_sz).max(0.0);

    if vertical {
        let r1 = Rect::new(bounds.x, bounds.y, bounds.width, first_sz);
        let handle = Rect::new(
            bounds.x,
            bounds.y + first_sz,
            bounds.width,
            SPLIT_HANDLE_THICKNESS,
        );
        let r2 = Rect::new(
            bounds.x,
            handle.bottom(),
            bounds.width,
            second_sz,
        );
        (r1, handle, r2)
    } else {
        let r1 = Rect::new(bounds.x, bounds.y, first_sz, bounds.height);
        let handle = Rect::new(
            bounds.x + first_sz,
            bounds.y,
            SPLIT_HANDLE_THICKNESS,
            bounds.height,
        );
        let r2 = Rect::new(
            handle.right(),
            bounds.y,
            second_sz,
            bounds.height,
        );
        (r1, handle, r2)
    }
}

/// Renders a crisp hairline splitter handle with subtle pastel pill grip on hover/drag.
pub fn draw_split_handle(
    painter: &mut Painter<'_>,
    handle: Rect,
    vertical: bool,
    hovered_or_dragging: bool,
    theme: &Theme,
) {
    let p = &theme.palette;
    if vertical {
        let cy = handle.center().y;
        painter.fill_rounded(
            Rect::new(handle.x, cy - 0.5, handle.width, 1.0),
            0.0,
            if hovered_or_dragging {
                p.accent.with_alpha(0.65)
            } else {
                p.border_subtle
            },
        );
        if hovered_or_dragging {
            let pill = Rect::new(handle.center().x - 18.0, cy - 2.0, 36.0, 4.0);
            painter.fill_rounded(pill, 2.0, p.accent);
        }
    } else {
        let cx = handle.center().x;
        painter.fill_rounded(
            Rect::new(cx - 0.5, handle.y, 1.0, handle.height),
            0.0,
            if hovered_or_dragging {
                p.accent.with_alpha(0.65)
            } else {
                p.border_subtle
            },
        );
        if hovered_or_dragging {
            let pill = Rect::new(cx - 2.0, handle.center().y - 18.0, 4.0, 36.0);
            painter.fill_rounded(pill, 2.0, p.accent);
        }
    }
}

/// Hit-tests a click inside a `TreeView`, returning `(item_id, clicked_chevron_or_dir_toggle)`.
pub fn tree_view_hit_test(
    rect: Rect,
    items: &[TreeItem],
    scroll_y: f32,
    pos: Point,
) -> Option<(String, bool)> {
    if !rect.contains(pos) {
        return None;
    }
    let vw = crate::virtual_scroll::VirtualWindow::new(items.len(), TREE_ROW_H, rect.height, scroll_y)
        .with_padding(4.0, 4.0);
    let idx = vw.hit_index(pos.y - rect.y)?;
    let item = &items[idx];
    // Clicking anywhere on a directory row toggles expand/collapse instead of opening it as a file.
    let is_toggle = item.is_dir;
    Some((item.id.clone(), is_toggle))
}

/// Renders an expandable/collapsible `TreeView` with indentation guides, icons, and badges.
/// Uses `VirtualWindow` so 10,000+ rows render in `O(visible)` without extra `UiNode` slots.
#[allow(clippy::too_many_arguments)]
pub fn draw_tree_view(
    painter: &mut Painter<'_>,
    rect: Rect,
    selected: &str,
    items: &[TreeItem],
    scroll_y: f32,
    cursor: Point,
    theme: &Theme,
    alpha: f32,
) {
    let p = &theme.palette;
    painter.push_clip(rect);

    let vr = crate::virtual_scroll::VirtualWindow::new(items.len(), TREE_ROW_H, rect.height, scroll_y)
        .with_padding(4.0, 4.0)
        .compute();
    for (idx, y) in vr.visible_rows(rect.y + 4.0) {
        let item = &items[idx];
        {
            let row = Rect::new(rect.x + 4.0, y, (rect.width - 8.0).max(20.0), TREE_ROW_H - 2.0);
            let is_sel = item.id == selected;
            let is_hov = row.contains(cursor);
            if is_sel {
                painter
                    .quad(row)
                    .fill(p.accent.with_alpha((if theme.is_dark { 0.17 } else { 0.13 }) * alpha))
                    .border(1.0, p.accent.with_alpha(0.32 * alpha))
                    .radius(7.0)
                    .draw();
            } else if is_hov {
                painter.fill_rounded(row, 7.0, p.bg_hover.mul_alpha(alpha));
            }

            // Subtle vertical indentation guides
            for d in 0..item.depth {
                let gx = rect.x + 16.0 + d as f32 * 16.0;
                painter.fill_rounded(
                    Rect::new(gx, y, 1.0, TREE_ROW_H),
                    0.0,
                    p.border_subtle.mul_alpha(0.75 * alpha),
                );
            }

            let indent = rect.x + 10.0 + item.depth as f32 * 16.0;
            let cy = row.center().y;
            if item.is_dir {
                draw_named_icon(
                    painter,
                    if item.expanded {
                        "chevron_down"
                    } else {
                        "chevron_right"
                    },
                    Point::new(indent + 6.0, cy),
                    p.text_muted.mul_alpha(alpha),
                );
            }

            let icon_x = indent + 21.0;
            let icon_name = item.icon.as_deref().unwrap_or(if item.is_dir {
                if item.expanded {
                    "folder_open"
                } else {
                    "folder"
                }
            } else {
                "file_code"
            });
            let icon_col = if is_sel {
                p.accent
            } else if item.is_dir {
                p.accent_peach
            } else {
                p.accent_sky
            };
            draw_named_icon(painter, icon_name, Point::new(icon_x, cy), icon_col.mul_alpha(alpha));

            let badge_w = item
                .badge
                .as_deref()
                .map(|b| painter.measure_text(b, 10.0, FontKind::Mono) + 14.0)
                .unwrap_or(0.0);
            let tx = icon_x + 13.0;
            let tw = (row.right() - tx - badge_w - 6.0).max(16.0);
            painter.text_left_center(
                &item.label,
                Rect::new(tx, row.y, tw, row.height),
                12.2,
                (if is_sel { p.accent } else { p.text_primary }).mul_alpha(alpha),
                if is_sel || item.is_dir {
                    FontKind::Bold
                } else {
                    FontKind::Regular
                },
            );

            if let Some(b) = &item.badge {
                let br = Rect::new(row.right() - badge_w - 4.0, cy - 8.5, badge_w, 17.0);
                painter.fill_rounded(br, 8.5, p.accent.with_alpha(0.14 * alpha));
                painter.text_centered(b, br, 9.8, p.accent.mul_alpha(alpha), FontKind::Mono);
            }
        }
    }

    painter.pop_clip();
}

/// Hit-tests a click on a `Breadcrumb`, returning the clicked segment's value.
pub fn breadcrumb_hit_test(
    rect: Rect,
    items: &[CrumbItem],
    pos: Point,
    measurer: &dyn TextMeasurer,
) -> Option<String> {
    if !rect.contains(pos) || items.is_empty() {
        return None;
    }
    let mut x = rect.x + 4.0;
    for (i, item) in items.iter().enumerate() {
        let icon_w = if item.icon.is_some() { 18.0 } else { 0.0 };
        let tw = measurer.measure_width(FontKind::Regular, &item.label, 12.0);
        let seg_w = tw + icon_w + 14.0;
        let seg_r = Rect::new(x, rect.y + 2.0, seg_w, rect.height - 4.0);
        if seg_r.contains(pos) {
            return Some(item.value.clone());
        }
        x += seg_w;
        if i + 1 < items.len() {
            x += 16.0;
        }
    }
    None
}

/// Renders a crisp pastel `Breadcrumb` path bar.
pub fn draw_breadcrumb(
    painter: &mut Painter<'_>,
    rect: Rect,
    items: &[CrumbItem],
    cursor: Point,
    theme: &Theme,
    alpha: f32,
) {
    let p = &theme.palette;
    painter.push_clip(rect);
    let mut x = rect.x + 4.0;
    let cy = rect.center().y;
    for (i, item) in items.iter().enumerate() {
        let is_last = i + 1 == items.len();
        let icon_w = if item.icon.is_some() { 18.0 } else { 0.0 };
        let fk = if is_last {
            FontKind::Bold
        } else {
            FontKind::Regular
        };
        let tw = painter.measure_text(&item.label, 12.0, fk);
        let seg_w = tw + icon_w + 14.0;
        let seg_r = Rect::new(x, rect.y + 3.0, seg_w, (rect.height - 6.0).max(18.0));

        if !is_last && seg_r.contains(cursor) {
            painter.fill_rounded(seg_r, 6.0, p.bg_hover.mul_alpha(alpha));
        }

        let mut tx = seg_r.x + 7.0;
        if let Some(ic) = &item.icon {
            draw_named_icon(
                painter,
                ic,
                Point::new(tx + 5.0, cy),
                (if is_last { p.accent } else { p.text_muted }).mul_alpha(alpha),
            );
            tx += 17.0;
        }
        painter.text_left_center(
            &item.label,
            Rect::new(tx, seg_r.y, tw + 4.0, seg_r.height),
            12.0,
            (if is_last {
                p.text_primary
            } else {
                p.text_secondary
            })
            .mul_alpha(alpha),
            fk,
        );
        x += seg_w;
        if !is_last {
            draw_named_icon(
                painter,
                "chevron_right",
                Point::new(x + 8.0, cy),
                p.text_muted.with_alpha(0.65 * alpha),
            );
            x += 16.0;
        }
    }
    painter.pop_clip();
}

/// Computes column X widths for a `Table` inside `total_w`.
pub fn compute_table_col_widths(columns: &[TableColumn], total_w: f32) -> Vec<f32> {
    if columns.is_empty() {
        return Vec::new();
    }
    let mut fixed = 0.0f32;
    let mut flex_count = 0usize;
    for c in columns {
        if let Some(w) = c.width {
            fixed += w;
        } else {
            flex_count += 1;
        }
    }
    let flex_w = if flex_count > 0 {
        ((total_w - fixed) / flex_count as f32).max(60.0)
    } else {
        0.0
    };
    columns
        .iter()
        .map(|c| c.width.unwrap_or(flex_w))
        .collect()
}

pub enum TableHit {
    Header(String),
    Row(String),
}

/// Hit-tests a click inside a `Table` (header column sort or row selection).
pub fn table_hit_test(
    rect: Rect,
    columns: &[TableColumn],
    rows: &[TableRow],
    multi_select: bool,
    scroll_y: f32,
    pos: Point,
) -> Option<TableHit> {
    if !rect.contains(pos) {
        return None;
    }
    let check_w = if multi_select { 30.0 } else { 0.0 };
    if pos.y < rect.y + TABLE_HEADER_H {
        let widths = compute_table_col_widths(columns, (rect.width - check_w).max(80.0));
        let mut x = rect.x + check_w;
        for (col, w) in columns.iter().zip(widths.iter()) {
            if pos.x >= x && pos.x < x + *w {
                return Some(TableHit::Header(col.key.clone()));
            }
            x += *w;
        }
        return None;
    }
    let body_h = (rect.height - TABLE_HEADER_H).max(0.0);
    let vw = crate::virtual_scroll::VirtualWindow::new(rows.len(), TABLE_ROW_H, body_h, scroll_y);
    let idx = vw.hit_index(pos.y - (rect.y + TABLE_HEADER_H))?;
    Some(TableHit::Row(rows[idx].id.clone()))
}

/// Renders a clean bright-pastel sortable `Table` with optional multi-select checkboxes.
#[allow(clippy::too_many_arguments)]
pub fn draw_table(
    painter: &mut Painter<'_>,
    rect: Rect,
    columns: &[TableColumn],
    rows: &[TableRow],
    sort_by: Option<&str>,
    sort_asc: bool,
    multi_select: bool,
    scroll_y: f32,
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

    let inner = rect.inset(1.0);
    painter.push_clip(inner);

    let check_w = if multi_select { 30.0 } else { 0.0 };
    let widths = compute_table_col_widths(columns, (inner.width - check_w).max(80.0));

    // Sticky pastel header with rounded top corners matching table radius
    let hdr = Rect::new(inner.x, inner.y, inner.width, TABLE_HEADER_H);
    painter.fill_rounded(
        hdr,
        tessera_core::CornerRadius::new(9.0, 9.0, 0.0, 0.0),
        (if theme.is_dark {
            p.bg_surface
        } else {
            p.bg_base.lerp(p.bg_surface, 0.35)
        })
        .mul_alpha(alpha),
    );
    painter.fill_rounded(
        Rect::new(inner.x, hdr.bottom() - 1.0, inner.width, 1.0),
        0.0,
        p.border_subtle.mul_alpha(alpha),
    );

    let mut x = inner.x + check_w;
    for (col, &w) in columns.iter().zip(widths.iter()) {
        let cell = Rect::new(x, hdr.y, w, hdr.height);
        let is_sorted = sort_by == Some(col.key.as_str());
        if cell.contains(cursor) {
            painter.fill_rounded(cell.inset(2.0), 5.0, p.bg_hover.with_alpha(0.65 * alpha));
        }
        let fg = if is_sorted {
            p.accent
        } else {
            p.text_secondary
        };
        let label_r = Rect::new(cell.x + 10.0, cell.y, (cell.width - 26.0).max(16.0), cell.height);
        if col.align_right {
            painter.text_right_center(&col.label, label_r, 11.2, fg.mul_alpha(alpha), FontKind::Bold);
        } else {
            painter.text_left_center(&col.label, label_r, 11.2, fg.mul_alpha(alpha), FontKind::Bold);
        }
        if is_sorted {
            draw_named_icon(
                painter,
                if sort_asc { "sort_asc" } else { "sort_desc" },
                Point::new(cell.right() - 12.0, cell.center().y),
                p.accent.mul_alpha(alpha),
            );
        }
        x += w;
    }

    // Scrollable rows
    let body = Rect::new(
        inner.x,
        hdr.bottom(),
        inner.width,
        (inner.height - TABLE_HEADER_H).max(0.0),
    );
    painter.push_clip(body);
    let vr = crate::virtual_scroll::VirtualWindow::new(rows.len(), TABLE_ROW_H, body.height, scroll_y)
        .compute();
    for (ri, y) in vr.visible_rows(body.y) {
        let row = &rows[ri];
        {
            let rr = Rect::new(body.x, y, body.width, TABLE_ROW_H);
            let is_hov = rr.contains(cursor);
            if row.selected {
                painter.fill_rounded(
                    rr,
                    0.0,
                    p.accent.with_alpha((if theme.is_dark { 0.16 } else { 0.11 }) * alpha),
                );
            } else if is_hov {
                painter.fill_rounded(rr, 0.0, p.bg_hover.with_alpha(0.75 * alpha));
            } else if ri % 2 == 1 {
                painter.fill_rounded(
                    rr,
                    0.0,
                    p.bg_base.with_alpha((if theme.is_dark { 0.35 } else { 0.42 }) * alpha),
                );
            }

            if multi_select {
                let cb = Rect::new(rr.x + 9.0, rr.center().y - 6.5, 13.0, 13.0);
                painter
                    .quad(cb)
                    .fill(if row.selected {
                        p.accent.mul_alpha(alpha)
                    } else {
                        Color::TRANSPARENT
                    })
                    .border(
                        1.2,
                        if row.selected {
                            p.accent.mul_alpha(alpha)
                        } else {
                            p.border_strong.mul_alpha(alpha)
                        },
                    )
                    .radius(3.5)
                    .draw();
                if row.selected {
                    let c = cb.center();
                    painter.line(Point::new(c.x - 2.8, c.y + 0.2), Point::new(c.x - 0.6, c.y + 2.4), 1.5, p.on_accent);
                    painter.line(Point::new(c.x - 0.6, c.y + 2.4), Point::new(c.x + 3.0, c.y - 2.2), 1.5, p.on_accent);
                }
            }

            let mut cx = body.x + check_w;
            for (ci, (col, &w)) in columns.iter().zip(widths.iter()).enumerate() {
                let text = row.cells.get(&col.key).map(String::as_str).unwrap_or("");
                let mut tx = cx + 10.0;
                if ci == 0 {
                    if let Some(ic) = &row.icon {
                        draw_named_icon(
                            painter,
                            ic,
                            Point::new(tx + 5.0, rr.center().y),
                            (if row.selected { p.accent } else { p.text_secondary }).mul_alpha(alpha),
                        );
                        tx += 19.0;
                    }
                }
                let cell_r = Rect::new(tx, rr.y, (cx + w - tx - 10.0).max(14.0), rr.height);
                let fk = if col.align_right {
                    FontKind::Mono
                } else {
                    FontKind::Regular
                };
                let fg = if row.selected {
                    p.text_primary
                } else if col.align_right {
                    p.text_secondary
                } else {
                    p.text_primary
                };
                if col.align_right {
                    painter.text_right_center(text, cell_r, 11.8, fg.mul_alpha(alpha), fk);
                } else {
                    painter.text_left_center(text, cell_r, 12.0, fg.mul_alpha(alpha), fk);
                }
                cx += w;
            }
            painter.fill_rounded(
                Rect::new(body.x, rr.bottom() - 1.0, body.width, 1.0),
                0.0,
                p.border_subtle.mul_alpha(0.55 * alpha),
            );
        }
    }
    painter.pop_clip();
    painter.pop_clip();
    painter.stroke_rounded(rect, 10.0, Border::new(1.0, p.border_subtle.mul_alpha(alpha)));
}

pub enum TabsHit {
    Select(String),
    Close(String),
    Add,
}

fn tab_width(tab: &TabItem, measurer: &dyn TextMeasurer) -> f32 {
    let close_w = if tab.closable { 20.0 } else { 0.0 };
    let tw = measurer.measure_width(FontKind::Bold, &tab.label, 12.0);
    (tw + close_w + 38.0).clamp(92.0, 206.0)
}

fn tab_accent_color(tab: &TabItem, theme: &Theme) -> Color {
    let p = &theme.palette;
    let id = tab.label.to_ascii_lowercase();
    if id.ends_with(".rs") {
        p.accent_peach
    } else if id.ends_with(".tess") {
        p.accent
    } else if id.ends_with(".toml") || id.ends_with(".json") {
        p.accent_mint
    } else if id.ends_with(".wgsl") {
        p.accent_secondary
    } else {
        p.accent_sky
    }
}

/// Computes the container-local `(left, right)` X span for the active tab (for spring sliding pill).
pub fn tabs_active_span(
    items: &[TabItem],
    active_id: &str,
    measurer: &dyn TextMeasurer,
) -> Option<(f32, f32)> {
    let mut x = 8.0f32;
    for tab in items {
        let w = tab_width(tab, measurer);
        if tab.id == active_id {
            return Some((x, x + w));
        }
        x += w + 5.0;
    }
    None
}

/// Hit-tests a click on a closable `Tabs` strip.
pub fn tabs_hit_test(
    rect: Rect,
    items: &[TabItem],
    addable: bool,
    pos: Point,
    measurer: &dyn TextMeasurer,
) -> Option<TabsHit> {
    if !rect.contains(pos) {
        return None;
    }
    let mut x = rect.x + 8.0;
    let tab_h = (rect.height - 10.0).max(24.0);
    let tab_y = rect.y + (rect.height - tab_h) * 0.5;
    for tab in items {
        let tab_w = tab_width(tab, measurer);
        let tr = Rect::new(x, tab_y, tab_w, tab_h);
        if tr.contains(pos) {
            if tab.closable && pos.x >= tr.right() - 22.0 {
                return Some(TabsHit::Close(tab.id.clone()));
            }
            return Some(TabsHit::Select(tab.id.clone()));
        }
        x += tab_w + 5.0;
    }
    if addable {
        let add_r = Rect::new(x + 2.0, rect.center().y - 12.0, 24.0, 24.0);
        if add_r.contains(pos) {
            return Some(TabsHit::Add);
        }
    }
    None
}

/// Renders a clean, spring-animated pastel `Tabs` strip in either `"pill"` (default: soft floating
/// capsule only) or `"underline"` (crisp sliding bottom accent line only — never both at once).
#[allow(clippy::too_many_arguments)]
pub fn draw_tabs(
    painter: &mut Painter<'_>,
    rect: Rect,
    active_id: &str,
    items: &[TabItem],
    addable: bool,
    motion: &str,
    indicator: Option<(f32, f32)>,
    cursor: Point,
    theme: &Theme,
    alpha: f32,
) {
    let p = &theme.palette;
    let is_underline = motion == "underline";
    let rail_bg = if theme.is_dark {
        p.bg_base.lerp(p.bg_surface, 0.35)
    } else {
        p.bg_base.lerp(p.bg_surface, 0.55)
    };
    painter.fill_rounded(rect, 0.0, rail_bg.mul_alpha(alpha));
    painter.fill_rounded(
        Rect::new(rect.x, rect.bottom() - 1.0, rect.width, 1.0),
        0.0,
        p.border_subtle.mul_alpha(alpha),
    );

    painter.push_clip(rect);

    let tab_h = (rect.height - 10.0).max(24.0);
    let tab_y = rect.y + (rect.height - tab_h) * 0.5;

    let mut tab_rects: Vec<(Rect, Color)> = Vec::with_capacity(items.len());
    let mut x = rect.x + 8.0;
    let mut active_color = p.accent;
    let mut fallback_span: Option<(f32, f32)> = None;
    for tab in items {
        let close_w = if tab.closable { 20.0 } else { 0.0 };
        let tw = painter.measure_text(&tab.label, 12.0, FontKind::Bold);
        let tab_w = (tw + close_w + 38.0).clamp(92.0, 206.0);
        let tr = Rect::new(x, tab_y, tab_w, tab_h);
        let accent = tab_accent_color(tab, theme);
        if tab.id == active_id {
            active_color = accent;
            fallback_span = Some((x - rect.x, x - rect.x + tab_w));
        }
        tab_rects.push((tr, accent));
        x += tab_w + 5.0;
    }

    // 1. Single clean spring-animated active indicator: EITHER soft capsule ("pill") OR bottom line ("underline")
    if let Some((sl, sr)) = indicator.or(fallback_span) {
        let w = (sr - sl).max(36.0);
        if is_underline {
            let line_x = rect.x + sl + 10.0;
            let line_w = (w - 20.0).max(16.0);
            painter.fill_rounded(
                Rect::new(line_x, rect.bottom() - 2.6, line_w, 2.2),
                1.1,
                active_color.mul_alpha(alpha),
            );
        } else {
            let pill = Rect::new(rect.x + sl, tab_y, w, tab_h);
            let pill_bg = if theme.is_dark {
                p.bg_elevated
            } else {
                p.bg_elevated
            };
            painter
                .quad(pill)
                .fill(pill_bg.mul_alpha(alpha))
                .border(1.0, p.border_strong.mul_alpha(alpha))
                .radius(8.5)
                .draw();
        }
    }

    // 2. Tab labels, crisp file-type dot, subtle hover, and circular close buttons
    for (tab, (tr, accent)) in items.iter().zip(tab_rects.iter()) {
        let is_active = tab.id == active_id;
        let is_hov = tr.contains(cursor);
        let close_w = if tab.closable { 20.0 } else { 0.0 };

        if !is_active && is_hov {
            painter.fill_rounded(*tr, 8.5, p.bg_hover.with_alpha(0.55 * alpha));
        }

        let cy = tr.center().y;
        let dot_c = Point::new(tr.x + 13.0, cy);
        painter.fill_rounded(
            Rect::new(dot_c.x - 2.8, dot_c.y - 2.8, 5.6, 5.6),
            2.8,
            (if is_active { *accent } else { accent.with_alpha(0.65) }).mul_alpha(alpha),
        );

        let tx = tr.x + 23.0;
        let max_lbl_w = (tr.right() - tx - close_w - 4.0).max(20.0);
        painter.text_left_center(
            &tab.label,
            Rect::new(tx, tr.y, max_lbl_w, tr.height),
            12.0,
            (if is_active {
                p.text_primary
            } else if is_hov {
                p.text_primary.lerp(p.text_secondary, 0.3)
            } else {
                p.text_secondary
            })
            .mul_alpha(alpha),
            if is_active { FontKind::Bold } else { FontKind::Regular },
        );

        if tab.closable {
            let cc = Point::new(tr.right() - 13.0, cy);
            let close_box = Rect::new(cc.x - 8.0, cc.y - 8.0, 16.0, 16.0);
            let close_hov = close_box.contains(cursor);
            if tab.dirty && !close_hov {
                painter.fill_rounded(
                    Rect::new(cc.x - 3.0, cc.y - 3.0, 6.0, 6.0),
                    3.0,
                    p.accent_peach.mul_alpha(alpha),
                );
            } else if is_active || is_hov {
                if close_hov {
                    painter.fill_rounded(close_box, 8.0, p.danger.with_alpha(0.16 * alpha));
                }
                draw_named_icon(
                    painter,
                    "clear",
                    cc,
                    (if close_hov { p.danger } else { p.text_muted }).mul_alpha(alpha),
                );
            }
        }
    }

    if addable {
        let add_r = Rect::new(x + 2.0, rect.center().y - 12.0, 24.0, 24.0);
        let add_hov = add_r.contains(cursor);
        painter
            .quad(add_r)
            .fill(if add_hov {
                p.bg_hover.mul_alpha(alpha)
            } else {
                Color::TRANSPARENT
            })
            .border(
                1.0,
                if add_hov {
                    p.border_strong.mul_alpha(alpha)
                } else {
                    p.border_subtle.mul_alpha(alpha)
                },
            )
            .radius(12.0)
            .draw();
        draw_named_icon(
            painter,
            "plus",
            add_r.center(),
            (if add_hov { p.text_primary } else { p.text_secondary }).mul_alpha(alpha),
        );
    }
    painter.pop_clip();
}

/// Filters `CommandPalette` items using case-insensitive substring/fuzzy matching.
pub fn filter_commands(items: &[CommandItem], query: &str) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return (0..items.len()).collect();
    }
    let mut scored: Vec<(usize, i32)> = items
        .iter()
        .enumerate()
        .filter_map(|(i, it)| {
            let lbl = it.label.to_lowercase();
            let cat = it.category.as_deref().unwrap_or("").to_lowercase();
            if lbl.starts_with(&q) {
                Some((i, 3))
            } else if lbl.contains(&q) || cat.contains(&q) {
                Some((i, 2))
            } else if fuzzy_subseq(&lbl, &q) {
                Some((i, 1))
            } else {
                None
            }
        })
        .collect();
    scored.sort_by(|a, b| b.1.cmp(&a.1));
    scored.into_iter().map(|(i, _)| i).collect()
}

fn fuzzy_subseq(haystack: &str, needle: &str) -> bool {
    let mut chars = needle.chars();
    let Some(mut target) = chars.next() else {
        return true;
    };
    for c in haystack.chars() {
        if c == target {
            if let Some(next) = chars.next() {
                target = next;
            } else {
                return true;
            }
        }
    }
    false
}

/// Computes the centered floating panel rect for `CommandPalette`.
pub fn command_palette_rect(win_size: Size, visible_count: usize) -> Rect {
    let w = 540.0f32.min((win_size.width - 32.0).max(280.0));
    let rows = visible_count.clamp(1, 7) as f32;
    let h = 54.0 + rows * 38.0 + 36.0;
    let x = (win_size.width - w) * 0.5;
    let y = (win_size.height * 0.14).clamp(48.0, 120.0);
    Rect::new(x, y, w, h.min(win_size.height - y - 24.0))
}

/// Renders the Ctrl+K `CommandPalette` overlay with live search, categories, icons, and `kbd` shortcuts.
#[allow(clippy::too_many_arguments)]
pub fn draw_command_palette(
    painter: &mut Painter<'_>,
    win_size: Size,
    placeholder: &str,
    items: &[CommandItem],
    filtered: &[usize],
    query: &str,
    highlighted: usize,
    progress: f32,
    clock: f32,
    theme: &Theme,
) {
    let alpha = progress.clamp(0.0, 1.0);
    if alpha <= 0.02 {
        return;
    }
    let p = &theme.palette;
    let scrim_a = (if theme.is_dark { 0.54 } else { 0.26 }) * alpha;
    painter.fill_rounded(
        Rect::new(0.0, 0.0, win_size.width, win_size.height),
        0.0,
        Color::hex(0x0F1220).with_alpha(scrim_a),
    );

    let base = command_palette_rect(win_size, filtered.len());
    let r = base.translate(0.0, (1.0 - alpha) * 12.0);
    painter.shadow(
        r,
        14.0,
        Shadow::elevation(
            42.0,
            12.0,
            Color::BLACK.with_alpha((if theme.is_dark { 0.45 } else { 0.18 }) * alpha),
        ),
    );
    painter
        .quad(r)
        .fill(p.bg_elevated.with_alpha(0.99 * alpha))
        .border(1.0, p.border_strong.mul_alpha(alpha))
        .radius(14.0)
        .draw();

    // Top search bar
    let search_h = 50.0;
    draw_named_icon(
        painter,
        "command",
        Point::new(r.x + 22.0, r.y + search_h * 0.5),
        p.accent.mul_alpha(alpha),
    );
    let q_rect = Rect::new(r.x + 42.0, r.y + 8.0, (r.width - 110.0).max(40.0), search_h - 16.0);
    if query.is_empty() {
        painter.text_left_center(
            placeholder,
            q_rect,
            14.0,
            p.text_muted.mul_alpha(alpha),
            FontKind::Regular,
        );
    } else {
        painter.text_left_center(
            query,
            q_rect,
            14.0,
            p.text_primary.mul_alpha(alpha),
            FontKind::Regular,
        );
    }
    if (clock * 2.2).fract() < 0.58 {
        let tw = painter.measure_text(query, 14.0, FontKind::Regular);
        let cx = q_rect.x + tw + 1.0;
        painter.line(
            Point::new(cx, q_rect.y + 6.0),
            Point::new(cx, q_rect.bottom() - 6.0),
            1.6,
            p.accent.mul_alpha(alpha),
        );
    }
    draw_kbd_pill(
        painter,
        Rect::new(r.right() - 48.0, r.y + 15.0, 34.0, 20.0),
        "Esc",
        10.0,
        p.bg_base,
        p.border_strong,
        p.text_muted,
        alpha,
    );
    painter.fill_rounded(
        Rect::new(r.x, r.y + search_h, r.width, 1.0),
        0.0,
        p.border_subtle.mul_alpha(alpha),
    );

    // Filtered commands list
    let mut y = r.y + search_h + 6.0;
    if filtered.is_empty() {
        painter.text_centered(
            "Eşleşen komut bulunamadı",
            Rect::new(r.x + 12.0, y, r.width - 24.0, 36.0),
            12.5,
            p.text_muted.mul_alpha(alpha),
            FontKind::Regular,
        );
    } else {
        for (vis_idx, &idx) in filtered.iter().take(7).enumerate() {
            let item = &items[idx];
            let row = Rect::new(r.x + 8.0, y, r.width - 16.0, 34.0);
            let is_hi = vis_idx == highlighted;
            if is_hi {
                painter
                    .quad(row)
                    .fill(p.accent.with_alpha((if theme.is_dark { 0.16 } else { 0.11 }) * alpha))
                    .border(1.0, p.accent.with_alpha(0.32 * alpha))
                    .radius(8.0)
                    .draw();
            }
            let mut tx = row.x + 12.0;
            let cy = row.center().y;
            if let Some(ic) = &item.icon {
                draw_named_icon(
                    painter,
                    ic,
                    Point::new(tx + 5.0, cy),
                    (if is_hi { p.accent } else { p.text_secondary }).mul_alpha(alpha),
                );
                tx += 22.0;
            }
            let sc_w = item
                .shortcut
                .as_deref()
                .map(|s| painter.measure_text(s, 10.0, FontKind::Mono) + 18.0)
                .unwrap_or(0.0);
            let cat_w = item
                .category
                .as_deref()
                .map(|c| painter.measure_text(c, 10.5, FontKind::Regular) + 20.0)
                .unwrap_or(0.0);
            painter.text_left_center(
                &item.label,
                Rect::new(tx, row.y, (row.right() - tx - sc_w - cat_w - 8.0).max(40.0), row.height),
                12.8,
                (if is_hi { p.accent } else { p.text_primary }).mul_alpha(alpha),
                if is_hi { FontKind::Bold } else { FontKind::Regular },
            );
            if let Some(cat) = &item.category {
                let cr = Rect::new(row.right() - sc_w - cat_w - 4.0, cy - 9.5, cat_w - 6.0, 19.0);
                painter.fill_rounded(cr, 9.5, p.bg_base.mul_alpha(alpha));
                painter.text_centered(cat, cr, 10.2, p.text_muted.mul_alpha(alpha), FontKind::Regular);
            }
            if let Some(sc) = &item.shortcut {
                let sw = sc_w - 6.0;
                draw_kbd_pill(
                    painter,
                    Rect::new(row.right() - sw - 8.0, cy - 9.5, sw, 19.0),
                    sc,
                    10.0,
                    p.bg_base,
                    p.border_strong,
                    p.text_secondary,
                    alpha,
                );
            }
            y += 38.0;
        }
    }

    // Subtle footer hint strip
    let foot = Rect::new(r.x, r.bottom() - 28.0, r.width, 28.0);
    painter.fill_rounded(
        Rect::new(r.x, foot.y, r.width, 1.0),
        0.0,
        p.border_subtle.mul_alpha(alpha),
    );
    painter.text_left_center(
        "↑↓ Gezin   ·   Enter Çalıştır   ·   Esc Kapat",
        Rect::new(foot.x + 14.0, foot.y, foot.width - 28.0, foot.height),
        10.8,
        p.text_muted.mul_alpha(alpha),
        FontKind::Regular,
    );
}

/// Hit-tests a click inside a `CodeView`, returning `(line_idx, char_cursor)`.
pub fn code_view_hit_test(
    rect: Rect,
    value: &str,
    scroll_y: f32,
    font_size: f32,
    pos: Point,
    measurer: &dyn TextMeasurer,
) -> Option<(usize, usize)> {
    if !rect.contains(pos) {
        return None;
    }
    let gutter_w = 46.0;
    let lines: Vec<&str> = value.split('\n').collect();
    if lines.is_empty() {
        return Some((0, 0));
    }
    let line_idx = (((pos.y - (rect.y + 8.0) + scroll_y) / CODE_LINE_H).floor().max(0.0) as usize)
        .min(lines.len() - 1);
    let local_x = (pos.x - (rect.x + gutter_w + 12.0)).max(0.0);
    let col = measurer.hit_test_x(FontKind::Mono, lines[line_idx], font_size, local_x);
    Some((line_idx, line_col_to_cursor(value, line_idx, col)))
}

/// Renders a line-numbered `CodeView` with lightweight pastel syntax highlighting,
/// multi-character selection highlight, and inline IME composition pre-edit underline.
#[allow(clippy::too_many_arguments)]
pub fn draw_code_view(
    painter: &mut Painter<'_>,
    rect: Rect,
    value: &str,
    language: &str,
    active_line: usize,
    edit: &crate::text_edit::TextEditState,
    editable: bool,
    focused: bool,
    scroll_y: f32,
    font_size: f32,
    clock: f32,
    theme: &Theme,
    alpha: f32,
) {
    let p = &theme.palette;
    let code_bg = if theme.is_dark {
        p.bg_base.lerp(Color::BLACK, 0.22)
    } else {
        p.bg_elevated
    };
    let gutter_bg = if theme.is_dark {
        p.bg_base.lerp(p.bg_surface, 0.35)
    } else {
        p.bg_base.lerp(p.bg_surface, 0.45)
    };

    painter
        .quad(rect)
        .fill(code_bg.mul_alpha(alpha))
        .border(
            1.0,
            if focused {
                p.accent.with_alpha(0.65 * alpha)
            } else {
                p.border_subtle.mul_alpha(alpha)
            },
        )
        .radius(10.0)
        .draw();

    let inner = rect.inset(1.0);
    painter.push_clip(inner);

    let gutter_w = 46.0;
    painter.fill_rounded(
        Rect::new(inner.x, inner.y, gutter_w, inner.height),
        tessera_core::CornerRadius::new(9.0, 0.0, 0.0, 9.0),
        gutter_bg.mul_alpha(alpha),
    );
    painter.fill_rounded(
        Rect::new(inner.x + gutter_w, inner.y, 1.0, inner.height),
        0.0,
        p.border_subtle.mul_alpha(alpha),
    );

    let (disp_value, preedit_span, preedit_caret) = if focused && editable {
        edit.display_with_preedit(value)
    } else {
        (value.to_string(), None, None)
    };
    let disp_cursor = if let Some((_, c1)) = preedit_caret {
        c1
    } else if let Some((_, pe)) = preedit_span {
        pe
    } else {
        edit.cursor
    };
    let sel_range = if focused && editable {
        edit.selection_range(value.chars().count())
    } else {
        None
    };

    let code_x = inner.x + gutter_w + 12.0;
    let mut y = inner.y + 8.0 - scroll_y;
    let (caret_line, caret_col) = cursor_to_line_col(&disp_value, disp_cursor);
    let hl_line = if focused && editable {
        caret_line
    } else {
        active_line
    };

    let mut line_char_start = 0usize;
    for (li, line) in disp_value.split('\n').enumerate() {
        let line_char_len = line.chars().count();
        let line_char_end = line_char_start + line_char_len;
        if y + CODE_LINE_H >= inner.y - 2.0 && y <= inner.bottom() + 2.0 {
            if li == hl_line {
                painter.fill_rounded(
                    Rect::new(inner.x + gutter_w + 1.0, y, inner.width - gutter_w - 1.0, CODE_LINE_H),
                    0.0,
                    p.accent.with_alpha((if theme.is_dark { 0.11 } else { 0.08 }) * alpha),
                );
            }
            if let Some((s0, s1)) = sel_range {
                let ov0 = s0.max(line_char_start);
                let ov1 = s1.min(line_char_end);
                if ov1 > ov0 {
                    let prefix: String = line.chars().take(ov0 - line_char_start).collect();
                    let seg: String = line
                        .chars()
                        .skip(ov0 - line_char_start)
                        .take(ov1 - ov0)
                        .collect();
                    let sx = code_x + painter.measure_text(&prefix, font_size, FontKind::Mono);
                    let sw = painter.measure_text(&seg, font_size, FontKind::Mono).max(4.0);
                    painter.fill_rounded(
                        Rect::new(sx, y + 1.0, sw, CODE_LINE_H - 2.0),
                        2.5,
                        p.accent.with_alpha(0.28 * alpha),
                    );
                }
            }
            let num_str = format!("{}", li + 1);
            painter.text_right_center(
                &num_str,
                Rect::new(inner.x + 4.0, y, gutter_w - 12.0, CODE_LINE_H),
                (font_size - 1.0).max(10.0),
                (if li == hl_line {
                    p.accent
                } else {
                    p.text_muted
                })
                .mul_alpha(alpha),
                FontKind::Mono,
            );

            draw_highlighted_line(
                painter,
                line,
                language,
                Point::new(code_x, y),
                CODE_LINE_H,
                font_size,
                theme,
                alpha,
            );

            // IME pre-edit underline inside CodeView
            if let Some((p0, p1)) = preedit_span {
                let ov0 = p0.max(line_char_start);
                let ov1 = p1.min(line_char_end);
                if ov1 > ov0 {
                    let prefix: String = line.chars().take(ov0 - line_char_start).collect();
                    let seg: String = line
                        .chars()
                        .skip(ov0 - line_char_start)
                        .take(ov1 - ov0)
                        .collect();
                    let ux = code_x + painter.measure_text(&prefix, font_size, FontKind::Mono);
                    let uw = painter.measure_text(&seg, font_size, FontKind::Mono).max(4.0);
                    painter.line(
                        Point::new(ux, y + CODE_LINE_H - 3.0),
                        Point::new(ux + uw, y + CODE_LINE_H - 3.0),
                        1.4,
                        p.accent.mul_alpha(alpha),
                    );
                }
            }

            if focused && editable && li == caret_line && (clock * 2.2).fract() < 0.58 {
                let prefix: String = line.chars().take(caret_col).collect();
                let tw = painter.measure_text(&prefix, font_size, FontKind::Mono);
                let cx = code_x + tw + 0.5;
                painter.line(
                    Point::new(cx, y + 2.0),
                    Point::new(cx, y + CODE_LINE_H - 2.0),
                    1.6,
                    p.accent.mul_alpha(alpha),
                );
            }
        }
        line_char_start = line_char_end + 1;
        y += CODE_LINE_H;
    }

    painter.pop_clip();
    painter.stroke_rounded(
        rect,
        10.0,
        Border::new(
            1.0,
            if focused {
                p.accent.with_alpha(0.65 * alpha)
            } else {
                p.border_subtle.mul_alpha(alpha)
            },
        ),
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_highlighted_line(
    painter: &mut Painter<'_>,
    line: &str,
    language: &str,
    origin: Point,
    line_h: f32,
    font_size: f32,
    theme: &Theme,
    alpha: f32,
) {
    let p = &theme.palette;
    let c_plain = p.text_primary.mul_alpha(alpha);
    let c_kw = p.accent.mul_alpha(alpha);
    let c_str = p.accent_mint.mul_alpha(alpha);
    let c_num = p.accent_peach.mul_alpha(alpha);
    let c_type = p.accent_sky.mul_alpha(alpha);
    let c_prop = p.accent_secondary.mul_alpha(alpha);
    let c_comment = p.text_muted.mul_alpha(alpha);

    if language == "plain" {
        painter.text_left_center(
            line,
            Rect::new(origin.x, origin.y, 4000.0, line_h),
            font_size,
            c_plain,
            FontKind::Mono,
        );
        return;
    }

    let bytes = line.as_bytes();
    let mut i = 0usize;
    let mut pen_x = origin.x;

    while i < bytes.len() {
        // Line comment `//`
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            let seg = &line[i..];
            painter.text_left_center(
                seg,
                Rect::new(pen_x, origin.y, 4000.0, line_h),
                font_size,
                c_comment,
                FontKind::Mono,
            );
            break;
        }
        // Quoted string
        if bytes[i] == b'"' {
            let start = i;
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                    continue;
                }
                if bytes[i] == b'"' {
                    i += 1;
                    break;
                }
                i += 1;
            }
            let seg = &line[start..i];
            painter.text_left_center(
                seg,
                Rect::new(pen_x, origin.y, 4000.0, line_h),
                font_size,
                c_str,
                FontKind::Mono,
            );
            pen_x += painter.measure_text(seg, font_size, FontKind::Mono);
            continue;
        }
        // Hex color `#RRGGBB`
        if bytes[i] == b'#' {
            let start = i;
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_hexdigit() {
                i += 1;
            }
            let seg = &line[start..i];
            painter.text_left_center(
                seg,
                Rect::new(pen_x, origin.y, 4000.0, line_h),
                font_size,
                c_prop,
                FontKind::Mono,
            );
            pen_x += painter.measure_text(seg, font_size, FontKind::Mono);
            continue;
        }
        // Numeric literal
        if bytes[i].is_ascii_digit() {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.' || bytes[i] == b'_') {
                i += 1;
            }
            let seg = &line[start..i];
            painter.text_left_center(
                seg,
                Rect::new(pen_x, origin.y, 4000.0, line_h),
                font_size,
                c_num,
                FontKind::Mono,
            );
            pen_x += painter.measure_text(seg, font_size, FontKind::Mono);
            continue;
        }
        // Identifier / keyword
        if bytes[i].is_ascii_alphabetic() || bytes[i] == b'_' {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let seg = &line[start..i];
            let next_is_colon = bytes.get(i) == Some(&b':') && bytes.get(i + 1) != Some(&b':');
            let col = if is_keyword(language, seg) {
                c_kw
            } else if next_is_colon && (language == "tess" || language == "json") {
                c_prop
            } else if seg.chars().next().is_some_and(|c| c.is_uppercase()) {
                c_type
            } else {
                c_plain
            };
            painter.text_left_center(
                seg,
                Rect::new(pen_x, origin.y, 4000.0, line_h),
                font_size,
                col,
                FontKind::Mono,
            );
            pen_x += painter.measure_text(seg, font_size, FontKind::Mono);
            continue;
        }
        // Punctuation / UTF-8 character
        let ch = line[i..].chars().next().unwrap();
        let next = i + ch.len_utf8();
        let seg = &line[i..next];
        painter.text_left_center(
            seg,
            Rect::new(pen_x, origin.y, 4000.0, line_h),
            font_size,
            c_plain,
            FontKind::Mono,
        );
        pen_x += painter.measure_text(seg, font_size, FontKind::Mono);
        i = next;
    }
}

fn is_keyword(language: &str, word: &str) -> bool {
    match language {
        "tess" => matches!(
            word,
            "window"
                | "row"
                | "col"
                | "stack"
                | "grid"
                | "scroll"
                | "surface"
                | "spacer"
                | "divider"
                | "segmented"
                | "button"
                | "icon_button"
                | "split_button"
                | "text"
                | "badge"
                | "icon"
                | "chip"
                | "kbd"
                | "avatar"
                | "input"
                | "textarea"
                | "select"
                | "stepper"
                | "toggle"
                | "checkbox"
                | "radio"
                | "slider"
                | "progress"
                | "ring_progress"
                | "callout"
                | "spinner"
                | "skeleton"
                | "boxed_list"
                | "action_row"
                | "switch_row"
                | "empty_state"
                | "placeholder"
                | "toast"
                | "snackbar"
                | "nav_rail"
                | "sidebar"
                | "accordion"
                | "menu_bar"
                | "popover"
                | "context_menu"
                | "drawer"
                | "dialog"
                | "split_pane"
                | "dock_space"
                | "range_slider"
                | "date_picker"
                | "time_picker"
                | "multi_select"
                | "tag_input"
                | "combobox"
                | "color_wheel"
                | "unit_input"
                | "expr_input"
                | "hotkey_input"
                | "search_filter_bar"
                | "tooltip"
                | "hover_card"
                | "alert_dialog"
                | "notification_stack"
                | "split_dropdown_panel"
                | "drawer_panel"
                | "collapsible_panel"
                | "floating_panel"
                | "radial_menu"
                | "pie_menu"
                | "drop_zone"
                | "path_bar"
                | "pagination"
                | "wizard_steps"
                | "virtual_grid"
                | "curve_editor"
                | "sparkline"
                | "mini_chart"
                | "node_graph"
                | "history_list"
                | "tree_view"
                | "breadcrumb"
                | "table"
                | "tabs"
                | "code_view"
                | "status_bar"
                | "command_palette"
                | "color_picker"
                | "scrub"
                | "vec2"
                | "vec3"
                | "layer_list"
                | "property_grid"
                | "timeline"
                | "toolbar"
                | "console"
                | "state"
                | "if"
                | "else"
                | "each"
                | "in"
                | "component"
                | "hover"
                | "press"
                | "active_style"
                | "shader"
                | "true"
                | "false"
        ),
        "rust" => matches!(
            word,
            "fn" | "pub"
                | "let"
                | "mut"
                | "struct"
                | "enum"
                | "impl"
                | "trait"
                | "for"
                | "in"
                | "if"
                | "else"
                | "match"
                | "return"
                | "use"
                | "mod"
                | "const"
                | "true"
                | "false"
                | "self"
                | "Self"
        ),
        "json" => matches!(word, "true" | "false" | "null"),
        _ => false,
    }
}
