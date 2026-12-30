//! Drawing program & game engine studio widget helpers:
//! `color_picker` (HSV + swatches), `scrub`/`vec2`/`vec3`, `layer_list`,
//! `property_grid`, `timeline` (keyframes + curve preview), `toolbar`, and `console`.

use std::collections::HashMap;

use tessera_anim::{Spring, SpringConfig};
use tessera_core::{Border, Color, Gradient, Point, Rect, Shadow};
use tessera_render::{FontKind, Painter};
use tessera_theme::Theme;

use crate::icons::draw_named_icon;
use crate::tree::{KeyframeKind, LayerItem, LogEntry, TimelineTrack, ToolItem};

pub const LAYER_ROW_H: f32 = 34.0;
pub const LOG_ROW_H: f32 = 21.5;
pub const PROP_GRID_HEADER_H: f32 = 32.0;

pub const DEFAULT_PASTEL_SWATCHES: [u32; 8] = [
    0x6D7AF2, // Pastel Periwinkle
    0xDF6EA9, // Pastel Blossom
    0x2FA378, // Pastel Mint
    0xE88246, // Pastel Peach
    0x2C9AD4, // Pastel Sky
    0x9B7BF2, // Pastel Lilac
    0xE5B24C, // Pastel Honey
    0xDC5574, // Pastel Berry
];

pub fn rgb_to_hsv(c: Color) -> (f32, f32, f32) {
    let max = c.r.max(c.g).max(c.b);
    let min = c.r.min(c.g).min(c.b);
    let d = max - min;
    let h = if d < 1e-5 {
        0.0
    } else if (max - c.r).abs() < 1e-5 {
        60.0 * (((c.g - c.b) / d).rem_euclid(6.0))
    } else if (max - c.g).abs() < 1e-5 {
        60.0 * ((c.b - c.r) / d + 2.0)
    } else {
        60.0 * ((c.r - c.g) / d + 4.0)
    };
    let s = if max < 1e-5 { 0.0 } else { d / max };
    (h.clamp(0.0, 360.0), s.clamp(0.0, 1.0), max.clamp(0.0, 1.0))
}

pub fn hsv_to_color(h: f32, s: f32, v: f32, a: f32) -> Color {
    let h = h.rem_euclid(360.0);
    let s = s.clamp(0.0, 1.0);
    let v = v.clamp(0.0, 1.0);
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = v - c;
    let (r, g, b) = match h {
        h if h < 60.0 => (c, x, 0.0),
        h if h < 120.0 => (x, c, 0.0),
        h if h < 180.0 => (0.0, c, x),
        h if h < 240.0 => (0.0, x, c),
        h if h < 300.0 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    Color::rgba(r + m, g + m, b + m, a.clamp(0.0, 1.0))
}

pub struct ColorPickerLayout {
    pub sv_rect: Rect,
    pub hue_rect: Rect,
    pub alpha_rect: Rect,
    pub readout_rect: Rect,
    pub swatch_rects: Vec<(Rect, Color)>,
}

pub fn color_picker_layout(rect: Rect, swatches: &[Color]) -> ColorPickerLayout {
    let inner = rect.inset(11.0);
    // Reserve exact vertical budget for hue (12) + alpha (12) + readout (22) + swatches (18) + gaps (30) = 94px
    let controls_h = 94.0;
    let sv_h = (inner.height - controls_h).clamp(54.0, 150.0);
    let sv_rect = Rect::new(inner.x, inner.y, inner.width, sv_h);
    let hue_rect = Rect::new(inner.x, sv_rect.bottom() + 9.0, inner.width, 12.0);
    let alpha_rect = Rect::new(inner.x, hue_rect.bottom() + 7.0, inner.width, 12.0);
    let readout_rect = Rect::new(inner.x, alpha_rect.bottom() + 8.0, inner.width, 22.0);

    let sw_y = readout_rect.bottom() + 7.0;
    let sw_h = (inner.bottom() - sw_y).clamp(14.0, 19.0);
    let cols: Vec<Color> = if swatches.is_empty() {
        DEFAULT_PASTEL_SWATCHES.iter().map(|&c| Color::hex(c)).collect()
    } else {
        swatches.to_vec()
    };
    let n = cols.len().clamp(1, 10);
    let gap = 6.0;
    // Span full inner width evenly so swatches align cleanly with both left and right edges
    let sw_w = ((inner.width - gap * (n as f32 - 1.0)) / n as f32).max(14.0);
    let mut swatch_rects = Vec::with_capacity(n);
    for (i, &c) in cols.iter().take(n).enumerate() {
        let sx = inner.x + i as f32 * (sw_w + gap);
        swatch_rects.push((Rect::new(sx, sw_y, sw_w, sw_h), c));
    }

    ColorPickerLayout {
        sv_rect,
        hue_rect,
        alpha_rect,
        readout_rect,
        swatch_rects,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorPickerPart {
    Sv,
    Hue,
    Alpha,
}

/// Renders a crisp, SDF-corner-accurate HSV `ColorPicker` with 2D SV square, Hue bar, Alpha bar, hex readout & swatches.
#[allow(clippy::too_many_arguments)]
pub fn draw_color_picker(
    painter: &mut Painter<'_>,
    rect: Rect,
    h: f32,
    s: f32,
    v: f32,
    a: f32,
    swatches: &[Color],
    theme: &Theme,
    alpha: f32,
) {
    let p = &theme.palette;
    painter
        .quad(rect)
        .fill(p.bg_elevated.mul_alpha(alpha))
        .border(1.0, p.border_subtle.mul_alpha(alpha))
        .radius(12.0)
        .draw();

    let lay = color_picker_layout(rect, swatches);

    // 1. 2D Saturation-Value square using 2 exact SDF-rounded quads (zero banding, zero corner bleed!)
    let hue_pure = hsv_to_color(h, 1.0, 1.0, 1.0);
    let sv_r = 8.0;
    painter
        .quad(lay.sv_rect)
        .gradient(Gradient::horizontal(
            Color::WHITE.mul_alpha(alpha),
            hue_pure.mul_alpha(alpha),
        ))
        .radius(sv_r)
        .draw();
    painter
        .quad(lay.sv_rect)
        .gradient(Gradient::vertical(
            Color::BLACK.with_alpha(0.0),
            Color::BLACK.mul_alpha(alpha),
        ))
        .radius(sv_r)
        .draw();
    painter.stroke_rounded(lay.sv_rect, sv_r, Border::new(1.0, p.border_strong.mul_alpha(alpha)));

    // Reticle on SV square (clamped inside rounded bounds)
    let rx = (lay.sv_rect.x + s.clamp(0.0, 1.0) * lay.sv_rect.width)
        .clamp(lay.sv_rect.x + 5.0, lay.sv_rect.right() - 5.0);
    let ry = (lay.sv_rect.y + (1.0 - v.clamp(0.0, 1.0)) * lay.sv_rect.height)
        .clamp(lay.sv_rect.y + 5.0, lay.sv_rect.bottom() - 5.0);
    let reticle = Rect::new(rx - 6.0, ry - 6.0, 12.0, 12.0);
    painter.shadow(reticle, 6.0, Shadow::elevation(4.0, 1.0, Color::BLACK.with_alpha(0.32 * alpha)));
    painter
        .quad(reticle)
        .fill(hsv_to_color(h, s, v, 1.0).mul_alpha(alpha))
        .border(2.0, Color::WHITE.mul_alpha(alpha))
        .radius(6.0)
        .draw();

    // 2. Smooth 6-stop Hue rainbow bar with exact rounded pill end-caps (zero corner bleed!)
    let stops = [
        Color::hex(0xFF4D6D),
        Color::hex(0xFFB74D),
        Color::hex(0x52D681),
        Color::hex(0x4DD0E1),
        Color::hex(0x6D7AF2),
        Color::hex(0xE066C8),
        Color::hex(0xFF4D6D),
    ];
    let hue_r = lay.hue_rect.height * 0.5;
    let seg_w = lay.hue_rect.width / 6.0;
    for i in 0..6 {
        let seg_rad = if i == 0 {
            tessera_core::CornerRadius::new(hue_r, 0.0, 0.0, hue_r)
        } else if i == 5 {
            tessera_core::CornerRadius::new(0.0, hue_r, hue_r, 0.0)
        } else {
            tessera_core::CornerRadius::ZERO
        };
        let extra_w = if i == 5 { 0.0 } else { 0.8 };
        painter
            .quad(Rect::new(
                lay.hue_rect.x + i as f32 * seg_w,
                lay.hue_rect.y,
                seg_w + extra_w,
                lay.hue_rect.height,
            ))
            .gradient(Gradient::horizontal(
                stops[i].mul_alpha(alpha),
                stops[i + 1].mul_alpha(alpha),
            ))
            .radius(seg_rad)
            .draw();
    }
    painter.stroke_rounded(lay.hue_rect, hue_r, Border::new(1.0, p.border_subtle.mul_alpha(alpha)));
    let hx = (lay.hue_rect.x + (h / 360.0).clamp(0.0, 1.0) * lay.hue_rect.width)
        .clamp(lay.hue_rect.x + 6.0, lay.hue_rect.right() - 6.0);
    let h_knob = Rect::new(hx - 6.0, lay.hue_rect.center().y - 6.0, 12.0, 12.0);
    painter.shadow(h_knob, 6.0, Shadow::elevation(4.0, 1.0, Color::BLACK.with_alpha(0.28 * alpha)));
    painter
        .quad(h_knob)
        .fill(hue_pure.mul_alpha(alpha))
        .border(2.0, Color::WHITE.mul_alpha(alpha))
        .radius(6.0)
        .draw();

    // 3. Alpha bar
    let current = hsv_to_color(h, s, v, a);
    let alpha_r = lay.alpha_rect.height * 0.5;
    painter.fill_rounded(lay.alpha_rect, alpha_r, p.bg_base.mul_alpha(alpha));
    painter
        .quad(lay.alpha_rect)
        .gradient(Gradient::horizontal(
            current.with_alpha(0.0),
            current.with_alpha(1.0).mul_alpha(alpha),
        ))
        .radius(alpha_r)
        .border(1.0, p.border_subtle.mul_alpha(alpha))
        .draw();
    let ax = (lay.alpha_rect.x + a.clamp(0.0, 1.0) * lay.alpha_rect.width)
        .clamp(lay.alpha_rect.x + 6.0, lay.alpha_rect.right() - 6.0);
    let a_knob = Rect::new(ax - 6.0, lay.alpha_rect.center().y - 6.0, 12.0, 12.0);
    painter
        .quad(a_knob)
        .fill(Color::WHITE.mul_alpha(alpha))
        .border(1.8, p.accent.mul_alpha(alpha))
        .radius(6.0)
        .draw();

    // 4. Preview circle + HEX + HSV readout
    let prev = Rect::new(lay.readout_rect.x, lay.readout_rect.y + 1.0, 20.0, 20.0);
    painter
        .quad(prev)
        .fill(current.mul_alpha(alpha))
        .border(1.2, p.border_strong.mul_alpha(alpha))
        .radius(10.0)
        .draw();
    let hex_str = format!(
        "#{:02X}{:02X}{:02X}",
        (current.r * 255.0).round() as u8,
        (current.g * 255.0).round() as u8,
        (current.b * 255.0).round() as u8,
    );
    let hex_box = Rect::new(prev.right() + 8.0, lay.readout_rect.y, 76.0, 22.0);
    painter
        .quad(hex_box)
        .fill(p.bg_base.mul_alpha(alpha))
        .border(1.0, p.border_subtle.mul_alpha(alpha))
        .radius(6.0)
        .draw();
    painter.text_centered(&hex_str, hex_box, 11.0, p.text_primary.mul_alpha(alpha), FontKind::Mono);

    let hsv_str = format!("H:{:.0}° S:{:.0}% V:{:.0}%", h, s * 100.0, v * 100.0);
    painter.text_right_center(
        &hsv_str,
        Rect::new(hex_box.right() + 6.0, lay.readout_rect.y, (lay.readout_rect.right() - hex_box.right() - 6.0).max(40.0), 22.0),
        10.2,
        p.text_muted.mul_alpha(alpha),
        FontKind::Mono,
    );

    // 5. Full-width evenly aligned Pastel Swatch Kartela Row
    for (sr, sc) in lay.swatch_rects {
        painter
            .quad(sr)
            .fill(sc.mul_alpha(alpha))
            .border(1.0, Color::BLACK.with_alpha(0.14 * alpha))
            .radius(5.0)
            .draw();
    }
}

/// Renders a single drag-to-scrub numeric inspector row (`scrub`).
#[allow(clippy::too_many_arguments)]
pub fn draw_scrub(
    painter: &mut Painter<'_>,
    rect: Rect,
    label: Option<&str>,
    value: f32,
    min: f32,
    max: f32,
    suffix: Option<&str>,
    dragging: bool,
    hovered: bool,
    theme: &Theme,
    alpha: f32,
) {
    let p = &theme.palette;
    let label_w = if label.is_some() {
        (rect.width * 0.36).clamp(64.0, 118.0)
    } else {
        0.0
    };
    if let Some(lbl) = label {
        painter.text_left_center(
            lbl,
            Rect::new(rect.x, rect.y, label_w - 6.0, rect.height),
            11.8,
            p.text_secondary.mul_alpha(alpha),
            FontKind::Regular,
        );
    }
    let pill = Rect::new(
        rect.x + label_w,
        rect.y + 2.0,
        (rect.width - label_w).max(52.0),
        (rect.height - 4.0).max(22.0),
    );
    let bcol = if dragging {
        p.accent
    } else if hovered {
        p.border_strong
    } else {
        p.border_subtle
    };
    painter
        .quad(pill)
        .fill(p.bg_base.mul_alpha(alpha))
        .border(1.1, bcol.mul_alpha(alpha))
        .radius(7.0)
        .draw();

    // Subtle proportional pastel fill bar when finite bounds are given
    if max > min && (max - min) < 10_000.0 {
        let t = ((value - min) / (max - min)).clamp(0.0, 1.0);
        if t > 0.01 {
            let fill = Rect::new(
                pill.x + 1.0,
                pill.y + 1.0,
                ((pill.width - 2.0) * t).max(4.0),
                pill.height - 2.0,
            );
            painter.fill_rounded(
                fill,
                6.0,
                p.accent.with_alpha((if dragging { 0.20 } else { 0.12 }) * alpha),
            );
        }
    }

    let text = if let Some(suf) = suffix {
        format!("{value:.1}{suf}")
    } else {
        format!("{value:.2}")
    };
    painter.text_centered(&text, pill, 11.5, p.text_primary.mul_alpha(alpha), FontKind::Mono);
}

/// Computes the per-axis field rectangles for a `vec2` or `vec3` inspector row.
pub fn vec_field_rects(rect: Rect, has_label: bool, dims: usize) -> Vec<Rect> {
    let label_w = if has_label {
        (rect.width * 0.30).clamp(58.0, 102.0)
    } else {
        0.0
    };
    let avail = (rect.width - label_w).max(60.0);
    let gap = 5.0;
    let w = ((avail - gap * (dims as f32 - 1.0)) / dims as f32).max(30.0);
    (0..dims)
        .map(|i| {
            Rect::new(
                rect.x + label_w + i as f32 * (w + gap),
                rect.y + 2.0,
                w,
                (rect.height - 4.0).max(22.0),
            )
        })
        .collect()
}

/// Renders a `vec2` or `vec3` drag-to-scrub inspector row with distinctive pastel X/Y/Z axis chips.
#[allow(clippy::too_many_arguments)]
pub fn draw_vec_input(
    painter: &mut Painter<'_>,
    rect: Rect,
    label: Option<&str>,
    values: &[f32],
    active_axis: Option<usize>,
    cursor: Point,
    theme: &Theme,
    alpha: f32,
) {
    let p = &theme.palette;
    let fields = vec_field_rects(rect, label.is_some(), values.len());
    if let Some(lbl) = label {
        let lw = fields.first().map(|r| r.x - rect.x - 6.0).unwrap_or(60.0);
        painter.text_left_center(
            lbl,
            Rect::new(rect.x, rect.y, lw, rect.height),
            11.8,
            p.text_secondary.mul_alpha(alpha),
            FontKind::Regular,
        );
    }

    let axis_meta = [
        ("X", p.danger),
        ("Y", p.accent_mint),
        ("Z", p.accent_sky),
    ];

    for (i, (&val, &fr)) in values.iter().zip(fields.iter()).enumerate() {
        let (axis_lbl, axis_col) = axis_meta[i.min(2)];
        let is_drag = active_axis == Some(i);
        let is_hov = fr.contains(cursor);
        painter
            .quad(fr)
            .fill(p.bg_base.mul_alpha(alpha))
            .border(
                1.1,
                if is_drag {
                    axis_col.mul_alpha(alpha)
                } else if is_hov {
                    p.border_strong.mul_alpha(alpha)
                } else {
                    p.border_subtle.mul_alpha(alpha)
                },
            )
            .radius(7.0)
            .draw();

        let chip = Rect::new(fr.x + 2.0, fr.y + 2.0, 17.0, fr.height - 4.0);
        painter.fill_rounded(
            chip,
            5.0,
            axis_col.with_alpha((if theme.is_dark { 0.22 } else { 0.16 }) * alpha),
        );
        painter.text_centered(axis_lbl, chip, 10.0, axis_col.mul_alpha(alpha), FontKind::Bold);

        let val_r = Rect::new(chip.right() + 2.0, fr.y, (fr.right() - chip.right() - 6.0).max(16.0), fr.height);
        painter.text_right_center(
            &format!("{val:.1}"),
            val_r,
            11.0,
            p.text_primary.mul_alpha(alpha),
            FontKind::Mono,
        );
    }
}

pub enum LayerHit {
    Select(String),
    ToggleVisible(String),
    ToggleLock(String),
    MoveUp(String),
    MoveDown(String),
}

pub fn layer_list_hit_test(
    rect: Rect,
    items: &[LayerItem],
    scroll_y: f32,
    pos: Point,
) -> Option<LayerHit> {
    if !rect.contains(pos) {
        return None;
    }
    let vw = crate::virtual_scroll::VirtualWindow::new(items.len(), LAYER_ROW_H, rect.height, scroll_y)
        .with_padding(4.0, 4.0);
    let idx = vw.hit_index(pos.y - rect.y)?;
    let item = &items[idx];
    let right = rect.right() - 6.0;
    if pos.x >= right - 22.0 {
        return Some(LayerHit::MoveDown(item.id.clone()));
    }
    if pos.x >= right - 44.0 {
        return Some(LayerHit::MoveUp(item.id.clone()));
    }
    if pos.x >= right - 68.0 {
        return Some(LayerHit::ToggleLock(item.id.clone()));
    }
    if pos.x >= right - 92.0 {
        return Some(LayerHit::ToggleVisible(item.id.clone()));
    }
    Some(LayerHit::Select(item.id.clone()))
}

/// Renders a drawing/scene `LayerList` with color swatch, visibility eye, lock, opacity, reorder buttons,
/// and smooth spring-physics swap animation when layers change order.
#[allow(clippy::too_many_arguments)]
pub fn draw_layer_list(
    painter: &mut Painter<'_>,
    rect: Rect,
    selected: &str,
    items: &[LayerItem],
    row_springs: Option<&HashMap<String, Spring>>,
    scroll_y: f32,
    cursor: Point,
    theme: &Theme,
    alpha: f32,
) {
    let p = &theme.palette;
    painter.push_clip(rect);

    let vr = crate::virtual_scroll::VirtualWindow::new(items.len(), LAYER_ROW_H, rect.height, scroll_y)
        .with_padding(4.0, 4.0)
        .compute();
    // Build draw order over ONLY the visible slice: settled rows first, moving/selected on top!
    let mut order: Vec<(usize, f32, bool)> = vr
        .range
        .clone()
        .map(|idx| {
            let item = &items[idx];
            let target_y = idx as f32 * LAYER_ROW_H;
            let (vis_y, is_moving) = row_springs
                .and_then(|m| m.get(&item.id))
                .map(|sp| (sp.value, (sp.value - target_y).abs() > 0.6))
                .unwrap_or((target_y, false));
            (idx, vis_y, is_moving)
        })
        .collect();
    order.sort_by_key(|&(idx, _, is_moving)| {
        let is_sel = items[idx].id == selected;
        (is_moving as u8) * 2 + (is_sel as u8)
    });

    for (idx, vis_y, is_moving) in order {
        let item = &items[idx];
        let y = rect.y + 4.0 - scroll_y + vis_y;
        if y + LAYER_ROW_H >= rect.y - 4.0 && y <= rect.bottom() + 4.0 {
            let row = Rect::new(rect.x + 4.0, y, (rect.width - 8.0).max(40.0), LAYER_ROW_H - 4.0);
            let is_sel = item.id == selected;
            let is_hov = row.contains(cursor);
            if is_moving {
                painter.shadow(
                    row,
                    8.0,
                    Shadow::elevation(
                        12.0,
                        3.0,
                        Color::BLACK.with_alpha((if theme.is_dark { 0.34 } else { 0.12 }) * alpha),
                    ),
                );
            }
            if is_sel {
                let sel_bg = if is_moving {
                    p.bg_elevated.lerp(p.accent, if theme.is_dark { 0.22 } else { 0.16 })
                } else {
                    p.accent.with_alpha(if theme.is_dark { 0.16 } else { 0.12 })
                };
                painter
                    .quad(row)
                    .fill(sel_bg.mul_alpha(alpha))
                    .border(1.0, p.accent.with_alpha((if is_moving { 0.55 } else { 0.35 }) * alpha))
                    .radius(8.0)
                    .draw();
            } else if is_hov {
                painter.fill_rounded(row, 8.0, p.bg_hover.mul_alpha(alpha));
            } else {
                painter
                    .quad(row)
                    .fill(p.bg_elevated.mul_alpha(alpha))
                    .border(1.0, p.border_subtle.mul_alpha(alpha))
                    .radius(8.0)
                    .draw();
            }

            let row_a = if item.visible { alpha } else { 0.48 * alpha };
            let cy = row.center().y;
            let mut tx = row.x + 9.0;
            if let Some(col) = item.color {
                painter
                    .quad(Rect::new(tx, cy - 6.0, 12.0, 12.0))
                    .fill(col.mul_alpha(row_a))
                    .border(1.0, Color::BLACK.with_alpha(0.14 * row_a))
                    .radius(4.0)
                    .draw();
                tx += 18.0;
            } else {
                let ic = item.icon.as_deref().unwrap_or("layers");
                draw_named_icon(painter, ic, Point::new(tx + 5.0, cy), p.accent.mul_alpha(row_a));
                tx += 19.0;
            }

            let controls_w = 132.0;
            painter.text_left_center(
                &item.name,
                Rect::new(tx, row.y, (row.right() - tx - controls_w).max(20.0), row.height),
                12.0,
                (if is_sel { p.accent } else { p.text_primary }).mul_alpha(row_a),
                if is_sel { FontKind::Bold } else { FontKind::Regular },
            );

            // Opacity mono badge
            let op_str = format!("{}%", (item.opacity * 100.0).round() as i32);
            painter.text_right_center(
                &op_str,
                Rect::new(row.right() - 128.0, row.y, 34.0, row.height),
                10.2,
                p.text_muted.mul_alpha(row_a),
                FontKind::Mono,
            );

            let right = row.right() - 2.0;
            draw_named_icon(
                painter,
                if item.visible { "eye" } else { "eye_off" },
                Point::new(right - 78.0, cy),
                (if item.visible { p.text_secondary } else { p.text_muted }).mul_alpha(alpha),
            );
            draw_named_icon(
                painter,
                if item.locked { "lock" } else { "unlock" },
                Point::new(right - 54.0, cy),
                (if item.locked { p.accent_peach } else { p.text_muted }).mul_alpha(alpha),
            );
            draw_named_icon(
                painter,
                "chevron_up",
                Point::new(right - 31.0, cy),
                p.text_muted.mul_alpha(0.8 * alpha),
            );
            draw_named_icon(
                painter,
                "chevron_down",
                Point::new(right - 12.0, cy),
                p.text_muted.mul_alpha(0.8 * alpha),
            );
        }
    }
    painter.pop_clip();
}

/// Renders the collapsible header & card frame of a `PropertyGrid` inspector panel.
pub fn draw_property_grid_frame(
    painter: &mut Painter<'_>,
    rect: Rect,
    title: &str,
    icon: Option<&str>,
    expanded: bool,
    cursor: Point,
    theme: &Theme,
    alpha: f32,
) {
    let p = &theme.palette;
    painter
        .quad(rect)
        .fill(p.bg_elevated.mul_alpha(alpha))
        .border(1.0, p.border_subtle.mul_alpha(alpha))
        .radius(11.0)
        .draw();

    let hdr = Rect::new(rect.x, rect.y, rect.width, PROP_GRID_HEADER_H);
    let hdr_bg = if hdr.contains(cursor) {
        p.bg_hover.with_alpha(0.65 * alpha)
    } else {
        p.bg_base.with_alpha((if theme.is_dark { 0.42 } else { 0.50 }) * alpha)
    };
    painter.fill_rounded(
        hdr.inset(1.0),
        tessera_core::CornerRadius::new(
            10.0,
            10.0,
            if expanded { 0.0 } else { 10.0 },
            if expanded { 0.0 } else { 10.0 },
        ),
        hdr_bg,
    );

    let cy = hdr.center().y;
    draw_named_icon(
        painter,
        if expanded { "chevron_down" } else { "chevron_right" },
        Point::new(hdr.x + 14.0, cy),
        p.text_muted.mul_alpha(alpha),
    );
    let mut tx = hdr.x + 26.0;
    if let Some(ic) = icon {
        draw_named_icon(painter, ic, Point::new(tx + 5.0, cy), p.accent.mul_alpha(alpha));
        tx += 19.0;
    }
    painter.text_left_center(
        title,
        Rect::new(tx, hdr.y, (hdr.right() - tx - 12.0).max(20.0), hdr.height),
        12.0,
        p.text_primary.mul_alpha(alpha),
        FontKind::Bold,
    );
    if expanded {
        painter.fill_rounded(
            Rect::new(rect.x + 1.0, hdr.bottom() - 1.0, rect.width - 2.0, 1.0),
            0.0,
            p.border_subtle.mul_alpha(alpha),
        );
    }
}

/// Canonical single-source-of-truth geometry shared by `timeline_hit_test` and `draw_timeline`.
/// Guarantees `frame_to_x` and `x_to_frame` match with 0.0px error.
#[derive(Debug, Clone, Copy)]
pub struct TimelineLayout {
    pub inner: Rect,
    pub header_h: f32,
    pub label_w: f32,
    pub curve_w: f32,
    pub track_x: f32,
    pub track_w: f32,
    pub body_y: f32,
    pub body_h: f32,
    pub lane_h: f32,
    pub view_start: f32,
    pub view_end: f32,
    pub first_btn: Rect,
    pub prev_key_btn: Rect,
    pub play_btn: Rect,
    pub next_key_btn: Rect,
    pub last_btn: Rect,
    pub auto_key_btn: Rect,
}

impl TimelineLayout {
    #[inline]
    pub fn frame_span(&self) -> f32 {
        (self.view_end - self.view_start).max(1.0)
    }

    #[inline]
    pub fn frame_to_x(&self, frame: f32) -> f32 {
        let t = ((frame - self.view_start) / self.frame_span()).clamp(0.0, 1.0);
        self.track_x + t * self.track_w
    }

    #[inline]
    pub fn frame_to_x_unclamped(&self, frame: f32) -> f32 {
        let t = (frame - self.view_start) / self.frame_span();
        self.track_x + t * self.track_w
    }

    #[inline]
    pub fn x_to_frame(&self, x: f32) -> f32 {
        let t = ((x - self.track_x) / self.track_w.max(1.0)).clamp(0.0, 1.0);
        self.view_start + t * self.frame_span()
    }
}

/// Computes the canonical geometry for both hit-testing and rendering the `Timeline` widget.
pub fn timeline_layout(
    rect: Rect,
    duration: f32,
    view_start: f32,
    view_end: f32,
    track_count: usize,
) -> TimelineLayout {
    let dur = duration.max(1.0);
    let vs = view_start.clamp(0.0, dur);
    let ve = if view_end <= vs { dur } else { view_end.clamp(vs + 1.0, dur.max(vs + 1.0)) };
    let inner = rect.inset(1.0);
    let header_h = 34.0;
    let curve_w = if inner.width > 580.0 { 164.0 } else { 0.0 };
    let label_w = if inner.width > 420.0 { 168.0 } else { 116.0 };
    let track_x = inner.x + label_w;
    let track_w = (inner.width - label_w - curve_w - 28.0).max(80.0);
    let body_y = inner.y + header_h + 1.0;
    let body_h = (inner.bottom() - body_y).max(40.0);
    let lane_h = (body_h / track_count.max(1) as f32).clamp(24.0, 32.0);

    let bx = inner.x + 8.0;
    let by = inner.y + 6.0;
    let bsz = 22.0;
    let first_btn = Rect::new(bx, by, bsz, bsz);
    let prev_key_btn = Rect::new(bx + 24.0, by, bsz, bsz);
    let play_btn = Rect::new(bx + 48.0, by, 24.0, bsz);
    let next_key_btn = Rect::new(bx + 74.0, by, bsz, bsz);
    let last_btn = Rect::new(bx + 98.0, by, bsz, bsz);
    let auto_key_btn = Rect::new(bx + 122.0, by, bsz, bsz);

    TimelineLayout {
        inner,
        header_h,
        label_w,
        curve_w,
        track_x,
        track_w,
        body_y,
        body_h,
        lane_h,
        view_start: vs,
        view_end: ve,
        first_btn,
        prev_key_btn,
        play_btn,
        next_key_btn,
        last_btn,
        auto_key_btn,
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TimelineHit {
    TogglePlay,
    ScrubFrame(f32),
    JumpFirst,
    JumpPrevKey,
    JumpNextKey,
    JumpLast,
    ToggleAutoKey,
    SelectKeyframe { track_idx: usize, key_idx: usize },
    LoopInHandle,
    LoopOutHandle,
    ToggleTrackMute(usize),
    ToggleTrackLock(usize),
    ToggleTrackCollapse(usize),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TimelineDrag {
    Scrub,
    Keyframe {
        track_idx: usize,
        key_idx: usize,
        start_frame: f32,
        grab_frame: f32,
    },
    LoopIn,
    LoopOut,
}

/// Interactive view state for zoom/pan, loop range, auto-key, row scrolling,
/// keyframe selection, and drag gestures.
#[derive(Debug, Clone)]
pub struct TimelineViewState {
    pub view_start: f32,
    pub view_end: f32,
    pub loop_in: Option<f32>,
    pub loop_out: Option<f32>,
    pub auto_key: bool,
    pub scroll_y: f32,
    pub selected_keyframes: Vec<(usize, usize)>,
    pub dragging: Option<TimelineDrag>,
}

impl TimelineViewState {
    pub fn new(duration: f32) -> Self {
        Self {
            view_start: 0.0,
            view_end: duration.max(1.0),
            loop_in: None,
            loop_out: None,
            auto_key: false,
            scroll_y: 0.0,
            selected_keyframes: Vec::new(),
            dragging: None,
        }
    }

    pub fn zoom_around(&mut self, center_frame: f32, factor: f32, duration: f32) {
        let dur = duration.max(1.0);
        let cur_span = (self.view_end - self.view_start).max(1.0);
        let new_span = (cur_span * factor).clamp(4.0_f32.min(dur), dur);
        let ratio = ((center_frame - self.view_start) / cur_span).clamp(0.0, 1.0);
        let mut start = center_frame - ratio * new_span;
        let mut end = start + new_span;
        if start < 0.0 {
            start = 0.0;
            end = new_span.min(dur);
        }
        if end > dur {
            end = dur;
            start = (dur - new_span).max(0.0);
        }
        self.view_start = start;
        self.view_end = end;
    }

    pub fn pan_frames(&mut self, delta_frames: f32, duration: f32) {
        let dur = duration.max(1.0);
        let span = (self.view_end - self.view_start).max(1.0);
        let start = (self.view_start + delta_frames).clamp(0.0, (dur - span).max(0.0));
        self.view_start = start;
        self.view_end = (start + span).min(dur);
    }

    pub fn scroll_rows(&mut self, delta_y: f32, track_count: usize, lane_h: f32, body_h: f32) {
        let max_scroll = (track_count as f32 * lane_h - body_h).max(0.0);
        self.scroll_y = (self.scroll_y + delta_y).clamp(0.0, max_scroll);
    }

    pub fn prev_keyframe(&self, tracks: &[TimelineTrack], current_frame: f32) -> Option<f32> {
        tracks
            .iter()
            .filter(|t| !t.muted)
            .flat_map(|t| t.keyframes.iter().map(|k| k.frame))
            .filter(|&f| f < current_frame - 0.01)
            .fold(None, |acc: Option<f32>, f| {
                Some(acc.map_or(f, |best| best.max(f)))
            })
    }

    pub fn next_keyframe(&self, tracks: &[TimelineTrack], current_frame: f32) -> Option<f32> {
        tracks
            .iter()
            .filter(|t| !t.muted)
            .flat_map(|t| t.keyframes.iter().map(|k| k.frame))
            .filter(|&f| f > current_frame + 0.01)
            .fold(None, |acc: Option<f32>, f| {
                Some(acc.map_or(f, |best| best.min(f)))
            })
    }

    pub fn delete_selected_keyframes(&mut self, tracks: &mut [TimelineTrack]) -> usize {
        let mut removed = 0usize;
        let mut by_track: Vec<(usize, usize)> = self.selected_keyframes.drain(..).collect();
        by_track.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
        by_track.dedup();
        for (ti, ki) in by_track {
            if let Some(tr) = tracks.get_mut(ti) {
                if !tr.locked && ki < tr.keyframes.len() {
                    tr.keyframes.remove(ki);
                    removed += 1;
                }
            }
        }
        removed
    }

    pub fn move_selected_keyframes(
        &mut self,
        tracks: &mut [TimelineTrack],
        delta_frames: f32,
        duration: f32,
    ) {
        let dur = duration.max(1.0);
        for &(ti, ki) in &self.selected_keyframes {
            if let Some(tr) = tracks.get_mut(ti) {
                if tr.locked {
                    continue;
                }
                if let Some(kf) = tr.keyframes.get_mut(ki) {
                    kf.frame = (kf.frame + delta_frames).clamp(0.0, dur).round();
                }
            }
        }
    }
}

pub fn timeline_hit_test(rect: Rect, duration: f32, pos: Point) -> Option<TimelineHit> {
    if !rect.contains(pos) {
        return None;
    }
    let lo = timeline_layout(rect, duration, 0.0, duration, 1);
    let legacy_play_r = Rect::new(lo.inner.x + 9.0, lo.inner.y + 5.0, 24.0, 24.0);
    if legacy_play_r.contains(pos) {
        return Some(TimelineHit::TogglePlay);
    }
    if pos.x >= lo.track_x && pos.x <= lo.track_x + lo.track_w {
        return Some(TimelineHit::ScrubFrame(lo.x_to_frame(pos.x).round()));
    }
    None
}

/// Full interactive hit-test supporting transport controls, loop handles,
/// track mute/lock/collapse toggles, keyframe selection, and exact frame scrubbing.
pub fn timeline_hit_test_interactive(
    rect: Rect,
    duration: f32,
    tracks: &[TimelineTrack],
    view: &TimelineViewState,
    pos: Point,
) -> Option<TimelineHit> {
    if !rect.contains(pos) {
        return None;
    }
    let lo = timeline_layout(rect, duration, view.view_start, view.view_end, tracks.len());

    // Transport buttons
    if lo.first_btn.contains(pos) {
        return Some(TimelineHit::JumpFirst);
    }
    if lo.prev_key_btn.contains(pos) {
        return Some(TimelineHit::JumpPrevKey);
    }
    if lo.play_btn.contains(pos) {
        return Some(TimelineHit::TogglePlay);
    }
    if lo.next_key_btn.contains(pos) {
        return Some(TimelineHit::JumpNextKey);
    }
    if lo.last_btn.contains(pos) {
        return Some(TimelineHit::JumpLast);
    }
    if lo.auto_key_btn.contains(pos) {
        return Some(TimelineHit::ToggleAutoKey);
    }

    // Loop in/out handles in the ruler header
    if pos.y >= lo.inner.y && pos.y <= lo.inner.y + lo.header_h {
        if let Some(lin) = view.loop_in {
            let lx = lo.frame_to_x_unclamped(lin);
            if (pos.x - lx).abs() <= 7.0 {
                return Some(TimelineHit::LoopInHandle);
            }
        }
        if let Some(lout) = view.loop_out {
            let rx = lo.frame_to_x_unclamped(lout);
            if (pos.x - rx).abs() <= 7.0 {
                return Some(TimelineHit::LoopOutHandle);
            }
        }
    }

    // Per-track header toggles & keyframes
    if pos.y >= lo.body_y && pos.y <= lo.inner.bottom() {
        for (ti, tr) in tracks.iter().enumerate() {
            let ly = lo.body_y + ti as f32 * lo.lane_h - view.scroll_y;
            if ly + lo.lane_h < lo.body_y || ly > lo.inner.bottom() {
                continue;
            }
            if pos.y < ly || pos.y > ly + lo.lane_h {
                continue;
            }
            // Mute / Lock / Collapse compact icons inside label column
            let icon_y = ly + (lo.lane_h - 16.0) * 0.5;
            let lock_r = Rect::new(lo.track_x - 20.0, icon_y, 16.0, 16.0);
            let mute_r = Rect::new(lo.track_x - 38.0, icon_y, 16.0, 16.0);
            let col_r = Rect::new(lo.inner.x + 4.0, icon_y, 16.0, 16.0);
            if lock_r.contains(pos) {
                return Some(TimelineHit::ToggleTrackLock(ti));
            }
            if mute_r.contains(pos) {
                return Some(TimelineHit::ToggleTrackMute(ti));
            }
            if col_r.contains(pos) {
                return Some(TimelineHit::ToggleTrackCollapse(ti));
            }
            // Keyframe diamonds (checked before scrub fallback)
            if !tr.collapsed && !tr.locked && pos.x >= lo.track_x && pos.x <= lo.track_x + lo.track_w {
                let ky = ly + lo.lane_h * 0.5;
                for (ki, kf) in tr.keyframes.iter().enumerate() {
                    if kf.frame < lo.view_start - 0.5 || kf.frame > lo.view_end + 0.5 {
                        continue;
                    }
                    let kx = lo.frame_to_x(kf.frame);
                    if (pos.x - kx).hypot(pos.y - ky) <= 8.0 {
                        return Some(TimelineHit::SelectKeyframe {
                            track_idx: ti,
                            key_idx: ki,
                        });
                    }
                }
            }
        }
    }

    if pos.x >= lo.track_x && pos.x <= lo.track_x + lo.track_w {
        return Some(TimelineHit::ScrubFrame(lo.x_to_frame(pos.x).round()));
    }
    None
}

/// Renders a keyframe `Timeline` with transport bar, ruler, colored diamond keyframes, playhead & curve preview.
/// Uses the shared `timeline_layout` helper so playhead rendering matches `timeline_hit_test` with 0.0px offset.
#[allow(clippy::too_many_arguments)]
pub fn draw_timeline(
    painter: &mut Painter<'_>,
    rect: Rect,
    frame: f32,
    duration: f32,
    playing: bool,
    tracks: &[TimelineTrack],
    theme: &Theme,
    alpha: f32,
) {
    let p = &theme.palette;
    let dur = duration.max(1.0);
    let lo = timeline_layout(rect, dur, 0.0, dur, tracks.len());
    painter
        .quad(rect)
        .fill(p.bg_elevated.mul_alpha(alpha))
        .border(1.0, p.border_subtle.mul_alpha(alpha))
        .radius(12.0)
        .draw();

    let inner = lo.inner;
    painter.push_clip(inner);

    let header_h = lo.header_h;
    let label_w = lo.label_w;
    let curve_w = lo.curve_w;
    let track_x = lo.track_x;
    let track_w = lo.track_w;

    // Header transport + tick ruler (rounded top corners so it never bleeds over card radius)
    painter.fill_rounded(
        Rect::new(inner.x, inner.y, inner.width, header_h),
        tessera_core::CornerRadius::new(11.0, 11.0, 0.0, 0.0),
        p.bg_base.with_alpha((if theme.is_dark { 0.55 } else { 0.58 }) * alpha),
    );
    painter.fill_rounded(
        Rect::new(inner.x, inner.y + header_h, inner.width, 1.0),
        0.0,
        p.border_subtle.mul_alpha(alpha),
    );

    let play_r = Rect::new(inner.x + 9.0, inner.y + 5.0, 24.0, 24.0);
    painter.fill_rounded(
        play_r,
        7.0,
        if playing {
            p.accent.mul_alpha(alpha)
        } else {
            p.accent.with_alpha(0.14 * alpha)
        },
    );
    draw_named_icon(
        painter,
        if playing { "pause" } else { "play" },
        play_r.center(),
        if playing { p.on_accent } else { p.accent }.mul_alpha(alpha),
    );
    let f_lbl = format!("F {:03}/{:.0}", frame.round() as i32, dur);
    painter.text_left_center(
        &f_lbl,
        Rect::new(play_r.right() + 7.0, inner.y, (label_w - 46.0).max(40.0), header_h),
        10.5,
        p.text_primary.mul_alpha(alpha),
        FontKind::Mono,
    );

    // Frame ruler ticks
    let steps = 6usize;
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let tx = track_x + t * track_w;
        painter.fill_rounded(
            Rect::new(tx, inner.y + header_h - 7.0, 1.0, 7.0),
            0.0,
            p.border_strong.mul_alpha(alpha),
        );
        let tick_lbl = format!("{}", (t * dur).round() as i32);
        let tick_x = if i == steps { tx - 18.0 } else { tx + 3.0 };
        painter.text_mono(
            &tick_lbl,
            Point::new(tick_x, inner.y + 7.0),
            9.5,
            p.text_muted.mul_alpha(alpha),
        );
    }

    // Track lanes & diamond keyframes
    let body_y = lo.body_y;
    let body_h = lo.body_h;
    let lane_h = lo.lane_h;
    for (ti, tr) in tracks.iter().enumerate() {
        let ly = body_y + ti as f32 * lane_h;
        if ti % 2 == 1 {
            painter.fill_rounded(
                Rect::new(inner.x, ly, track_x + track_w - inner.x + 6.0, lane_h),
                0.0,
                p.bg_base.with_alpha(0.32 * alpha),
            );
        }
        // Track label
        painter.fill_rounded(
            Rect::new(inner.x + 10.0, ly + lane_h * 0.5 - 3.5, 7.0, 7.0),
            3.5,
            tr.color.mul_alpha(if tr.muted { 0.35 * alpha } else { alpha }),
        );
        painter.text_left_center(
            &tr.name,
            Rect::new(inner.x + 22.0, ly, label_w - 26.0, lane_h),
            11.2,
            p.text_secondary.mul_alpha(if tr.muted { 0.45 * alpha } else { alpha }),
            FontKind::Regular,
        );
        // Subtle span bar between first and last keyframe
        if !tr.collapsed && tr.keyframes.len() >= 2 {
            let k_min = tr
                .keyframes
                .iter()
                .map(|k| k.frame)
                .fold(f32::INFINITY, f32::min);
            let k_max = tr
                .keyframes
                .iter()
                .map(|k| k.frame)
                .fold(f32::NEG_INFINITY, f32::max);
            let x0 = lo.frame_to_x(k_min);
            let x1 = lo.frame_to_x(k_max);
            painter.fill_rounded(
                Rect::new(x0, ly + lane_h * 0.5 - 2.0, (x1 - x0).max(4.0), 4.0),
                2.0,
                tr.color.with_alpha(0.24 * alpha),
            );
        }
        // Typed keyframe markers: Diamond (linear), Circle (smooth/ease), Square (hold), Triangle (spring)
        if !tr.collapsed {
            for kf in &tr.keyframes {
                let kx = lo.frame_to_x(kf.frame);
                let ky = ly + lane_h * 0.5;
                let active_kf = (kf.frame - frame).abs() < 2.0;
                let sz = if active_kf { 5.4 } else { 4.4 };
                let col = tr.color.mul_alpha(if tr.muted { 0.4 * alpha } else { alpha });
                let core_col = if active_kf { Color::WHITE } else { tr.color }.mul_alpha(alpha);
                if active_kf {
                    painter.fill_rounded(
                        Rect::new(kx - sz - 2.5, ky - sz - 2.5, (sz + 2.5) * 2.0, (sz + 2.5) * 2.0),
                        sz + 2.5,
                        tr.color.with_alpha(0.24 * alpha),
                    );
                }
                match kf.kind {
                    KeyframeKind::Diamond => {
                        painter.line(Point::new(kx, ky - sz), Point::new(kx + sz, ky), 1.8, col);
                        painter.line(Point::new(kx + sz, ky), Point::new(kx, ky + sz), 1.8, col);
                        painter.line(Point::new(kx, ky + sz), Point::new(kx - sz, ky), 1.8, col);
                        painter.line(Point::new(kx - sz, ky), Point::new(kx, ky - sz), 1.8, col);
                        painter.fill_rounded(
                            Rect::new(kx - sz * 0.55, ky - sz * 0.55, sz * 1.1, sz * 1.1),
                            1.2,
                            core_col,
                        );
                    }
                    KeyframeKind::Circle => {
                        let r = sz * 0.95;
                        painter
                            .quad(Rect::new(kx - r, ky - r, r * 2.0, r * 2.0))
                            .fill(if active_kf { Color::WHITE.mul_alpha(alpha) } else { p.bg_elevated.mul_alpha(alpha) })
                            .border(1.85, col)
                            .radius(r)
                            .draw();
                        let inner_r = (r * 0.42).max(1.5);
                        painter.fill_rounded(
                            Rect::new(kx - inner_r, ky - inner_r, inner_r * 2.0, inner_r * 2.0),
                            inner_r,
                            col,
                        );
                    }
                    KeyframeKind::Square => {
                        let s = sz * 0.88;
                        painter
                            .quad(Rect::new(kx - s, ky - s, s * 2.0, s * 2.0))
                            .fill(core_col)
                            .border(1.6, col)
                            .radius(2.0)
                            .draw();
                    }
                    KeyframeKind::Triangle => {
                        let top = Point::new(kx, ky - sz * 1.05);
                        let bl = Point::new(kx - sz * 0.98, ky + sz * 0.82);
                        let br = Point::new(kx + sz * 0.98, ky + sz * 0.82);
                        painter.line(top, br, 1.85, col);
                        painter.line(br, bl, 1.85, col);
                        painter.line(bl, top, 1.85, col);
                        painter.fill_rounded(
                            Rect::new(kx - 2.0, ky - 0.8, 4.0, 4.0),
                            2.0,
                            core_col,
                        );
                    }
                }
            }
        }
    }

    // Vertical playhead scrubber line
    let ph_x = lo.frame_to_x(frame);
    painter.fill_rounded(
        Rect::new(ph_x - 5.0, inner.y + 4.0, 10.0, 11.0),
        3.0,
        p.accent.mul_alpha(alpha),
    );
    painter.line(
        Point::new(ph_x, inner.y + 15.0),
        Point::new(ph_x, inner.bottom() - 4.0),
        1.6,
        p.accent.mul_alpha(alpha),
    );

    // Right embedded Spring / Easing Curve Preview pane
    if curve_w > 0.0 {
        let cx0 = inner.right() - curve_w;
        painter.fill_rounded(
            Rect::new(cx0, inner.y, 1.0, inner.height),
            0.0,
            p.border_subtle.mul_alpha(alpha),
        );
        painter.text_left_center(
            "Yay Eğrisi",
            Rect::new(cx0 + 10.0, inner.y, curve_w - 20.0, header_h),
            11.0,
            p.text_secondary.mul_alpha(alpha),
            FontKind::Bold,
        );
        let plot = Rect::new(cx0 + 12.0, body_y + 10.0, curve_w - 24.0, (body_h - 20.0).max(36.0));
        painter
            .quad(plot)
            .fill(p.bg_base.mul_alpha(alpha))
            .border(1.0, p.border_subtle.mul_alpha(alpha))
            .radius(7.0)
            .draw();
        // Reference target line
        let target_y = plot.y + plot.height * 0.24;
        painter.line(
            Point::new(plot.x + 6.0, target_y),
            Point::new(plot.right() - 6.0, target_y),
            1.0,
            p.border_strong.mul_alpha(0.6 * alpha),
        );
        // Sample damped spring overshoot curve
        let samples = 30usize;
        let mut prev_pt: Option<Point> = None;
        for i in 0..=samples {
            let t = i as f32 / samples as f32;
            let damped = 1.0 - (-5.2 * t).exp() * (t * 11.5).cos();
            let px = plot.x + 8.0 + t * (plot.width - 16.0);
            let py = plot.bottom() - 8.0 - damped * (plot.height * 0.66);
            let pt = Point::new(px, py.clamp(plot.y + 4.0, plot.bottom() - 4.0));
            if let Some(p0) = prev_pt {
                painter.line(p0, pt, 1.9, p.accent.mul_alpha(alpha));
            }
            prev_pt = Some(pt);
        }
        // Live dot synced to playhead
        let cur_t = (frame / dur).clamp(0.0, 1.0);
        let cur_v = 1.0 - (-5.2 * cur_t).exp() * (cur_t * 11.5).cos();
        let dot_x = plot.x + 8.0 + cur_t * (plot.width - 16.0);
        let dot_y = (plot.bottom() - 8.0 - cur_v * (plot.height * 0.66)).clamp(plot.y + 4.0, plot.bottom() - 4.0);
        painter.fill_rounded(
            Rect::new(dot_x - 4.0, dot_y - 4.0, 8.0, 8.0),
            4.0,
            p.accent_secondary.mul_alpha(alpha),
        );
    }

    painter.pop_clip();
    painter.stroke_rounded(rect, 12.0, Border::new(1.0, p.border_subtle.mul_alpha(alpha)));
}

/// Renders the full interactive `Timeline` with transport buttons (`|<`, `<◆`, `▶/⏸`, `◆>`, `>|`, `●`),
/// zoom/pan frame ruler, loop in/out shaded range, mute/lock/collapse toggles,
/// clipped scrollable dope sheet, and selected keyframe highlights.
#[allow(clippy::too_many_arguments)]
pub fn draw_timeline_interactive(
    painter: &mut Painter<'_>,
    rect: Rect,
    frame: f32,
    duration: f32,
    playing: bool,
    tracks: &[TimelineTrack],
    view: &TimelineViewState,
    cursor: Point,
    theme: &Theme,
    alpha: f32,
) {
    let p = &theme.palette;
    let dur = duration.max(1.0);
    let lo = timeline_layout(rect, dur, view.view_start, view.view_end, tracks.len());
    painter
        .quad(rect)
        .fill(p.bg_elevated.mul_alpha(alpha))
        .border(1.0, p.border_subtle.mul_alpha(alpha))
        .radius(12.0)
        .draw();

    painter.push_clip(lo.inner);

    // Header bar
    painter.fill_rounded(
        Rect::new(lo.inner.x, lo.inner.y, lo.inner.width, lo.header_h),
        tessera_core::CornerRadius::new(11.0, 11.0, 0.0, 0.0),
        p.bg_base.with_alpha((if theme.is_dark { 0.55 } else { 0.58 }) * alpha),
    );
    painter.fill_rounded(
        Rect::new(lo.inner.x, lo.inner.y + lo.header_h, lo.inner.width, 1.0),
        0.0,
        p.border_subtle.mul_alpha(alpha),
    );

    // Transport buttons
    let transport = [
        (lo.first_btn, "|<", false),
        (lo.prev_key_btn, "<◆", false),
        (lo.play_btn, if playing { "||" } else { ">" }, playing),
        (lo.next_key_btn, "◆>", false),
        (lo.last_btn, ">|", false),
    ];
    for (br, lbl, active) in transport {
        let hov = br.contains(cursor);
        let bg = if active {
            p.accent.mul_alpha(alpha)
        } else if hov {
            p.bg_hover.mul_alpha(alpha)
        } else {
            p.bg_surface.with_alpha(0.7 * alpha)
        };
        painter.fill_rounded(br, 6.0, bg);
        if br == lo.play_btn {
            draw_named_icon(
                painter,
                if playing { "pause" } else { "play" },
                br.center(),
                if playing { p.on_accent } else { p.accent }.mul_alpha(alpha),
            );
        } else {
            painter.text_centered(
                lbl,
                br,
                9.5,
                p.text_primary.mul_alpha(alpha),
                FontKind::Mono,
            );
        }
    }
    // Auto-Key toggle dot
    painter.fill_rounded(
        lo.auto_key_btn,
        6.0,
        if view.auto_key {
            p.danger.with_alpha(0.24 * alpha)
        } else if lo.auto_key_btn.contains(cursor) {
            p.bg_hover.mul_alpha(alpha)
        } else {
            p.bg_surface.with_alpha(0.7 * alpha)
        },
    );
    painter.fill_rounded(
        Rect::new(lo.auto_key_btn.center().x - 4.0, lo.auto_key_btn.center().y - 4.0, 8.0, 8.0),
        4.0,
        (if view.auto_key { p.danger } else { p.text_muted }).mul_alpha(alpha),
    );

    // Zoomed frame ruler ticks
    let steps = 6usize;
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let tx = lo.track_x + t * lo.track_w;
        painter.fill_rounded(
            Rect::new(tx, lo.inner.y + lo.header_h - 7.0, 1.0, 7.0),
            0.0,
            p.border_strong.mul_alpha(alpha),
        );
        let tick_f = lo.view_start + t * lo.frame_span();
        let tick_lbl = format!("{}", tick_f.round() as i32);
        let tick_x = if i == steps { tx - 20.0 } else { tx + 3.0 };
        painter.text_mono(
            &tick_lbl,
            Point::new(tick_x, lo.inner.y + 7.0),
            9.5,
            p.text_muted.mul_alpha(alpha),
        );
    }

    // Loop In / Out shaded range
    if let (Some(lin), Some(lout)) = (view.loop_in, view.loop_out) {
        let lx = lo.frame_to_x(lin.min(lout));
        let rx = lo.frame_to_x(lin.max(lout));
        painter.fill_rounded(
            Rect::new(lx, lo.inner.y + 2.0, (rx - lx).max(2.0), lo.inner.height - 4.0),
            0.0,
            p.accent.with_alpha(0.08 * alpha),
        );
        painter.fill_rounded(Rect::new(lx - 1.5, lo.inner.y + 2.0, 3.0, lo.header_h - 4.0), 1.5, p.accent.mul_alpha(alpha));
        painter.fill_rounded(Rect::new(rx - 1.5, lo.inner.y + 2.0, 3.0, lo.header_h - 4.0), 1.5, p.accent.mul_alpha(alpha));
    }

    // Scrollable dope sheet body
    let body_clip = Rect::new(lo.inner.x, lo.body_y, lo.inner.width - lo.curve_w, lo.body_h);
    painter.push_clip(body_clip);
    for (ti, tr) in tracks.iter().enumerate() {
        let ly = lo.body_y + ti as f32 * lo.lane_h - view.scroll_y;
        if ly + lo.lane_h < lo.body_y || ly > lo.inner.bottom() {
            continue;
        }
        if ti % 2 == 1 {
            painter.fill_rounded(
                Rect::new(lo.inner.x, ly, lo.track_x + lo.track_w - lo.inner.x + 6.0, lo.lane_h),
                0.0,
                p.bg_base.with_alpha(0.32 * alpha),
            );
        }
        let icon_y = ly + (lo.lane_h - 16.0) * 0.5;
        let col_r = Rect::new(lo.inner.x + 4.0, icon_y, 16.0, 16.0);
        let mute_r = Rect::new(lo.track_x - 38.0, icon_y, 16.0, 16.0);
        let lock_r = Rect::new(lo.track_x - 20.0, icon_y, 16.0, 16.0);
        draw_named_icon(
            painter,
            if tr.collapsed { "chevron_right" } else { "chevron_down" },
            col_r.center(),
            p.text_muted.mul_alpha(alpha),
        );
        painter.fill_rounded(
            Rect::new(lo.inner.x + 24.0, ly + lo.lane_h * 0.5 - 3.5, 7.0, 7.0),
            3.5,
            tr.color.mul_alpha(if tr.muted { 0.35 * alpha } else { alpha }),
        );
        painter.text_left_center(
            &tr.name,
            Rect::new(lo.inner.x + 36.0, ly, (lo.track_x - lo.inner.x - 78.0).max(20.0), lo.lane_h),
            11.0,
            p.text_secondary.mul_alpha(if tr.muted { 0.45 * alpha } else { alpha }),
            FontKind::Regular,
        );
        painter.text_centered(
            "M",
            mute_r,
            9.5,
            (if tr.muted { p.warning } else { p.text_muted }).mul_alpha(alpha),
            FontKind::Bold,
        );
        painter.text_centered(
            "L",
            lock_r,
            9.5,
            (if tr.locked { p.accent } else { p.text_muted }).mul_alpha(alpha),
            FontKind::Bold,
        );

        if !tr.collapsed {
            for (ki, kf) in tr.keyframes.iter().enumerate() {
                if kf.frame < lo.view_start - 0.5 || kf.frame > lo.view_end + 0.5 {
                    continue;
                }
                let kx = lo.frame_to_x(kf.frame);
                let ky = ly + lo.lane_h * 0.5;
                let selected = view.selected_keyframes.contains(&(ti, ki));
                let sz = if selected { 5.8 } else { 4.4 };
                let col = (if selected { p.accent } else { tr.color })
                    .mul_alpha(if tr.muted { 0.4 * alpha } else { alpha });
                let core = if selected { Color::WHITE } else { tr.color }.mul_alpha(alpha);
                if selected {
                    painter.fill_rounded(
                        Rect::new(kx - sz - 3.0, ky - sz - 3.0, (sz + 3.0) * 2.0, (sz + 3.0) * 2.0),
                        sz + 3.0,
                        p.accent.with_alpha(0.28 * alpha),
                    );
                }
                painter.line(Point::new(kx, ky - sz), Point::new(kx + sz, ky), 1.8, col);
                painter.line(Point::new(kx + sz, ky), Point::new(kx, ky + sz), 1.8, col);
                painter.line(Point::new(kx, ky + sz), Point::new(kx - sz, ky), 1.8, col);
                painter.line(Point::new(kx - sz, ky), Point::new(kx, ky - sz), 1.8, col);
                painter.fill_rounded(Rect::new(kx - 2.5, ky - 2.5, 5.0, 5.0), 1.2, core);
            }
        }
    }
    painter.pop_clip();

    // Playhead synced to view range
    if frame >= lo.view_start && frame <= lo.view_end {
        let ph_x = lo.frame_to_x(frame);
        painter.fill_rounded(
            Rect::new(ph_x - 5.0, lo.inner.y + 4.0, 10.0, 11.0),
            3.0,
            p.accent.mul_alpha(alpha),
        );
        painter.line(
            Point::new(ph_x, lo.inner.y + 15.0),
            Point::new(ph_x, lo.inner.bottom() - 4.0),
            1.6,
            p.accent.mul_alpha(alpha),
        );
    }

    painter.pop_clip();
    painter.stroke_rounded(rect, 12.0, Border::new(1.0, p.border_subtle.mul_alpha(alpha)));
}

/// Computes the container-local `(start, end)` span along the primary axis for the active tool item.
pub fn toolbar_active_span(vertical: bool, items: &[ToolItem], active_id: &str) -> Option<(f32, f32)> {
    let btn_sz = 34.0;
    let gap = 4.0;
    let mut cpos = 6.0f32;
    let _ = vertical;
    for item in items {
        if item.separator {
            cpos += 9.0;
            continue;
        }
        if item.id == active_id {
            return Some((cpos, cpos + btn_sz));
        }
        cpos += btn_sz + gap;
    }
    None
}

/// Returns `(tooltip_label, shortcut, button_rect)` for whichever toolbar item is under `pos`.
pub fn toolbar_hovered_item(
    rect: Rect,
    vertical: bool,
    items: &[ToolItem],
    pos: Point,
) -> Option<(String, Option<String>, Rect)> {
    if !rect.contains(pos) {
        return None;
    }
    let btn_sz = 34.0;
    let gap = 4.0;
    let mut cpos = if vertical { rect.y + 6.0 } else { rect.x + 6.0 };
    for item in items {
        if item.separator {
            cpos += 9.0;
            continue;
        }
        let r = if vertical {
            Rect::new(rect.center().x - btn_sz * 0.5, cpos, btn_sz, btn_sz)
        } else {
            Rect::new(cpos, rect.center().y - btn_sz * 0.5, btn_sz, btn_sz)
        };
        if r.contains(pos) {
            let label = item
                .tooltip
                .clone()
                .unwrap_or_else(|| item.id.clone());
            return Some((label, item.shortcut.clone(), r));
        }
        cpos += btn_sz + gap;
    }
    None
}

/// Hit-tests a click on a `Toolbar`, returning the clicked tool's ID.
pub fn toolbar_hit_test(rect: Rect, vertical: bool, items: &[ToolItem], pos: Point) -> Option<String> {
    if !rect.contains(pos) {
        return None;
    }
    let btn_sz = 34.0;
    let gap = 4.0;
    let mut cursor_pos = if vertical { rect.y + 6.0 } else { rect.x + 6.0 };
    for item in items {
        if item.separator {
            cursor_pos += 9.0;
            continue;
        }
        let r = if vertical {
            Rect::new(rect.center().x - btn_sz * 0.5, cursor_pos, btn_sz, btn_sz)
        } else {
            Rect::new(cursor_pos, rect.center().y - btn_sz * 0.5, btn_sz, btn_sz)
        };
        if r.contains(pos) {
            return Some(item.id.clone());
        }
        cursor_pos += btn_sz + gap;
    }
    None
}

/// Computes the smooth `0.0..=1.0` separator-crossing factor for an indicator span `(s0, s1)`.
/// Guaranteed to be `0.0` when parked on any adjacent tool button, peaking at `1.0` mid-crossing.
#[inline]
pub fn toolbar_separator_cross_t(s0: f32, s1: f32, sep_center: f32) -> f32 {
    let mid = (s0 + s1) * 0.5;
    let half_span = ((s1 - s0) * 0.5).max(17.0);
    let dist = (mid - sep_center).abs();
    let trigger_r = (half_span + 3.0).max(20.0);
    if dist < trigger_r {
        let u = 1.0 - (dist / trigger_r);
        u * u * (3.0 - 2.0 * u)
    } else {
        0.0
    }
}

/// Renders a calm, matte-pastel spring-animated `Toolbar` (zero neon glow!).
/// Supports `"pill"` (soft matte capsule only) or `"line"` / `"underline"` (elastic sliding edge bar only).
/// When the sliding indicator crosses a separator line in either mode, the separator smoothly parts
/// and the indicator gives a subtle zero-latency tactile squeeze.
#[allow(clippy::too_many_arguments)]
pub fn draw_toolbar(
    painter: &mut Painter<'_>,
    rect: Rect,
    active_id: &str,
    vertical: bool,
    items: &[ToolItem],
    motion: &str,
    indicator: Option<(f32, f32)>,
    cursor: Point,
    theme: &Theme,
    alpha: f32,
) {
    let p = &theme.palette;
    let is_line = motion == "line" || motion == "underline";
    painter
        .quad(rect)
        .fill(p.bg_elevated.mul_alpha(alpha))
        .border(1.0, p.border_subtle.mul_alpha(alpha))
        .radius(12.0)
        .draw();

    let btn_sz = 34.0;
    let gap = 4.0;

    let active_span = indicator.or_else(|| toolbar_active_span(vertical, items, active_id));

    // Pre-scan separator centers to compute live crossing factor (0.0 when parked, 1.0 mid-crossing)
    let mut max_cross_t = 0.0f32;
    if let Some((s0, s1)) = active_span {
        let mut scan = 6.0f32;
        for item in items {
            if item.separator {
                let sep_c = scan + 4.5;
                max_cross_t = max_cross_t.max(toolbar_separator_cross_t(s0, s1, sep_c));
                scan += 9.0;
            } else {
                scan += btn_sz + gap;
            }
        }
    }

    // 1. Elastic spring-animated active indicator: EITHER matte pill OR elastic side bar (never both)
    if let Some((s0, s1)) = active_span {
        let len = (s1 - s0).max(24.0);
        if is_line {
            let bar_thick = 2.6 + max_cross_t * 0.9;
            let bar_start = s0 + 8.5;
            let bar_end = s1 - 8.5;
            let bar_len = (bar_end - bar_start).max(16.0);
            let bar_col = p.accent.lerp(p.text_primary, max_cross_t * 0.18).mul_alpha(alpha);
            if vertical {
                painter.fill_rounded(
                    Rect::new(rect.x + 2.5, rect.y + bar_start, bar_thick, bar_len),
                    bar_thick * 0.5,
                    bar_col,
                );
            } else {
                painter.fill_rounded(
                    Rect::new(rect.x + bar_start, rect.bottom() - 2.5 - bar_thick, bar_len, bar_thick),
                    bar_thick * 0.5,
                    bar_col,
                );
            }
        } else {
            // Subtle organic waist-pinch (2.5px) as the capsule slips through a separator gate
            let pinch = max_cross_t * 2.5;
            let cross_sz = (btn_sz - pinch * 2.0).max(24.0);
            let pill = if vertical {
                Rect::new(rect.center().x - cross_sz * 0.5, rect.y + s0, cross_sz, len)
            } else {
                Rect::new(rect.x + s0, rect.center().y - cross_sz * 0.5, len, cross_sz)
            };
            let matte_fill = if theme.is_dark {
                p.bg_active.lerp(p.accent, 0.14 + max_cross_t * 0.05)
            } else {
                p.accent.with_alpha(0.12 + max_cross_t * 0.04)
            };
            let matte_border = if theme.is_dark {
                p.border_strong.lerp(p.accent, 0.28 + max_cross_t * 0.18)
            } else {
                p.accent.with_alpha(0.32 + max_cross_t * 0.16)
            };
            painter
                .quad(pill)
                .fill(matte_fill.mul_alpha(alpha))
                .border(1.0, matte_border.mul_alpha(alpha))
                .radius(8.5)
                .draw();
        }
    }

    // 2. Separators (with smooth parting/dodge micro-animation on crossing), hover highlight & icons
    let mut local_pos = 6.0f32;
    for item in items {
        let cpos = if vertical { rect.y + local_pos } else { rect.x + local_pos };
        if item.separator {
            let sep_c = local_pos + 4.5;
            let cross_t = active_span
                .map(|(s0, s1)| toolbar_separator_cross_t(s0, s1, sep_c))
                .unwrap_or(0.0);
            let sep_col = p
                .border_subtle
                .lerp(p.accent.with_alpha(0.62), cross_t * 0.72)
                .mul_alpha((1.0 - cross_t * 0.28) * alpha);

            if vertical {
                let full_x = rect.x + 9.0;
                let full_w = (rect.width - 18.0).max(8.0);
                let sy = cpos + 4.0;
                if cross_t <= 0.005 {
                    painter.fill_rounded(Rect::new(full_x, sy, full_w, 1.0), 0.5, sep_col);
                } else if is_line {
                    // Dodge gracefully away from the gliding left-edge bar
                    let dodge = cross_t * 9.5;
                    let w = (full_w - dodge).max(6.0);
                    painter.fill_rounded(Rect::new(full_x + dodge, sy, w, 1.15), 0.55, sep_col);
                } else {
                    // Part smoothly from center outward like a tiny tactile gate as the pill slips through
                    let gap_w = full_w * (0.68 * cross_t);
                    let seg_w = ((full_w - gap_w) * 0.5).max(3.0);
                    painter.fill_rounded(Rect::new(full_x, sy, seg_w, 1.15), 0.55, sep_col);
                    painter.fill_rounded(
                        Rect::new(full_x + full_w - seg_w, sy, seg_w, 1.15),
                        0.55,
                        sep_col,
                    );
                }
            } else {
                let full_y = rect.y + 9.0;
                let full_h = (rect.height - 18.0).max(8.0);
                let sx = cpos + 4.0;
                if cross_t <= 0.005 {
                    painter.fill_rounded(Rect::new(sx, full_y, 1.0, full_h), 0.5, sep_col);
                } else if is_line {
                    let dodge = cross_t * 9.5;
                    let h = (full_h - dodge).max(6.0);
                    painter.fill_rounded(Rect::new(sx, full_y, 1.15, h), 0.55, sep_col);
                } else {
                    let gap_h = full_h * (0.68 * cross_t);
                    let seg_h = ((full_h - gap_h) * 0.5).max(3.0);
                    painter.fill_rounded(Rect::new(sx, full_y, 1.15, seg_h), 0.55, sep_col);
                    painter.fill_rounded(
                        Rect::new(sx, full_y + full_h - seg_h, 1.15, seg_h),
                        0.55,
                        sep_col,
                    );
                }
            }
            local_pos += 9.0;
            continue;
        }
        let r = if vertical {
            Rect::new(rect.center().x - btn_sz * 0.5, cpos, btn_sz, btn_sz)
        } else {
            Rect::new(cpos, rect.center().y - btn_sz * 0.5, btn_sz, btn_sz)
        };
        let is_active = item.id == active_id;
        let is_hov = r.contains(cursor);
        if (!is_active || is_line) && is_hov {
            painter.fill_rounded(r, 8.5, p.bg_hover.with_alpha(0.75 * alpha));
        }
        let icon_center = if is_hov && !is_active {
            Point::new(r.center().x, r.center().y - 1.0)
        } else {
            r.center()
        };
        draw_named_icon(
            painter,
            &item.icon,
            icon_center,
            (if is_active {
                p.accent
            } else if is_hov {
                p.text_primary
            } else {
                p.text_secondary
            })
            .mul_alpha(alpha),
        );
        local_pos += btn_sz + gap;
    }
}

pub enum ConsoleHit {
    Filter(String),
    Clear,
}

pub fn console_hit_test(rect: Rect, pos: Point) -> Option<ConsoleHit> {
    if !rect.contains(pos) || pos.y > rect.y + 32.0 {
        return None;
    }
    let filters = [("all", 54.0), ("info", 52.0), ("warn", 56.0), ("error", 52.0)];
    let mut x = rect.x + 10.0;
    for (key, w) in filters {
        if pos.x >= x && pos.x <= x + w {
            return Some(ConsoleHit::Filter(key.to_string()));
        }
        x += w + 5.0;
    }
    if pos.x >= rect.right() - 72.0 {
        return Some(ConsoleHit::Clear);
    }
    None
}

/// Renders a filterable engine/studio `Console` log panel with pastel level badges.
#[allow(clippy::too_many_arguments)]
pub fn draw_console(
    painter: &mut Painter<'_>,
    rect: Rect,
    items: &[LogEntry],
    filter: &str,
    scroll_y: f32,
    theme: &Theme,
    alpha: f32,
) {
    let p = &theme.palette;
    painter
        .quad(rect)
        .fill(p.bg_elevated.mul_alpha(alpha))
        .border(1.0, p.border_subtle.mul_alpha(alpha))
        .radius(11.0)
        .draw();

    let inner = rect.inset(1.0);
    painter.push_clip(inner);

    let bar_h = 31.0;
    painter.fill_rounded(
        Rect::new(inner.x, inner.y, inner.width, bar_h),
        tessera_core::CornerRadius::new(10.0, 10.0, 0.0, 0.0),
        p.bg_base.with_alpha((if theme.is_dark { 0.55 } else { 0.55 }) * alpha),
    );
    painter.fill_rounded(
        Rect::new(inner.x, inner.y + bar_h, inner.width, 1.0),
        0.0,
        p.border_subtle.mul_alpha(alpha),
    );

    let filters = [
        ("all", "Tümü", 54.0, p.accent),
        ("info", "Bilgi", 52.0, p.accent_sky),
        ("warn", "Uyarı", 56.0, p.warning),
        ("error", "Hata", 52.0, p.danger),
    ];
    let mut fx = inner.x + 9.0;
    for (key, lbl, w, col) in filters {
        let active = filter == key || (filter.is_empty() && key == "all");
        let fr = Rect::new(fx, inner.y + 5.0, w, 21.0);
        if active {
            painter
                .quad(fr)
                .fill(col.with_alpha((if theme.is_dark { 0.20 } else { 0.14 }) * alpha))
                .border(1.0, col.with_alpha(0.42 * alpha))
                .radius(10.5)
                .draw();
        }
        painter.text_centered(
            lbl,
            fr,
            10.8,
            (if active { col } else { p.text_muted }).mul_alpha(alpha),
            if active { FontKind::Bold } else { FontKind::Regular },
        );
        fx += w + 5.0;
    }

    let clr_r = Rect::new(inner.right() - 68.0, inner.y + 5.0, 60.0, 21.0);
    painter.text_centered("Temizle", clr_r, 10.8, p.text_muted.mul_alpha(alpha), FontKind::Regular);

    let body = Rect::new(inner.x, inner.y + bar_h + 1.0, inner.width, (inner.height - bar_h - 6.0).max(0.0));
    painter.push_clip(body);
    let filtered: Vec<&LogEntry> = items
        .iter()
        .filter(|entry| {
            let lvl = entry.level.as_str();
            filter.is_empty() || filter == "all" || lvl == filter
        })
        .collect();
    let vr = crate::virtual_scroll::VirtualWindow::new(filtered.len(), LOG_ROW_H, body.height, scroll_y)
        .with_padding(4.0, 8.0)
        .compute();
    for (idx, y) in vr.visible_rows(body.y + 4.0) {
        let entry = filtered[idx];
        let lvl = entry.level.as_str();
        {
            let (badge_lbl, col) = match lvl {
                "warn" | "warning" => ("WARN", p.warning),
                "error" | "err" => ("ERR", p.danger),
                "debug" | "dbg" => ("DBG", p.accent),
                _ => ("INFO", p.accent_sky),
            };
            let br = Rect::new(body.x + 10.0, y + 3.0, 38.0, 17.0);
            painter.fill_rounded(
                br,
                5.0,
                col.with_alpha((if theme.is_dark { 0.20 } else { 0.14 }) * alpha),
            );
            painter.text_centered(badge_lbl, br, 9.2, col.mul_alpha(alpha), FontKind::Mono);

            painter.text_left_center(
                &entry.time,
                Rect::new(br.right() + 8.0, y, 56.0, LOG_ROW_H),
                10.5,
                p.text_muted.mul_alpha(alpha),
                FontKind::Mono,
            );
            let mut mx = br.right() + 68.0;
            if let Some(src) = &entry.source {
                let sw = painter.measure_text(src, 10.5, FontKind::Mono) + 10.0;
                painter.text_left_center(
                    src,
                    Rect::new(mx, y, sw, LOG_ROW_H),
                    10.5,
                    p.accent.mul_alpha(0.85 * alpha),
                    FontKind::Mono,
                );
                mx += sw + 4.0;
            }
            painter.text_left_center(
                &entry.message,
                Rect::new(mx, y, (body.right() - mx - 10.0).max(40.0), LOG_ROW_H),
                11.4,
                p.text_primary.mul_alpha(alpha),
                FontKind::Mono,
            );
        }
    }
    painter.pop_clip();
    painter.pop_clip();
    painter.stroke_rounded(rect, 11.0, Border::new(1.0, p.border_subtle.mul_alpha(alpha)));
}

// ============================================================================
// Vertical Icon Tabs (Blender Properties-style left icon strip)
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerticalIconTab {
    pub id: String,
    pub icon: String,
    pub tooltip: String,
}

impl VerticalIconTab {
    pub fn new(
        id: impl Into<String>,
        icon: impl Into<String>,
        tooltip: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            icon: icon.into(),
            tooltip: tooltip.into(),
        }
    }
}

/// Hit-tests a vertical icon tab strip and returns the clicked tab's `id`.
pub fn vertical_icon_tabs_hit_test(
    rect: Rect,
    tabs: &[VerticalIconTab],
    pos: Point,
) -> Option<String> {
    if !rect.contains(pos) {
        return None;
    }
    let item_s = (rect.width - 6.0).clamp(24.0, 36.0);
    let step = item_s + 4.0;
    let rel_y = pos.y - (rect.y + 6.0);
    if rel_y < 0.0 {
        return None;
    }
    let idx = (rel_y / step).floor() as usize;
    let within = rel_y - idx as f32 * step;
    if within <= item_s {
        tabs.get(idx).map(|t| t.id.clone())
    } else {
        None
    }
}

/// Spring animation state for the sliding active rail indicator inside `draw_vertical_icon_tabs_animated`.
#[derive(Debug, Clone)]
pub struct VerticalTabsAnimState {
    pub top: Spring,
    pub bottom: Spring,
    pub init: bool,
}

impl Default for VerticalTabsAnimState {
    fn default() -> Self {
        Self::new()
    }
}

impl VerticalTabsAnimState {
    pub fn new() -> Self {
        Self {
            top: Spring::new(0.0, SpringConfig::new(420.0, 28.0, 1.0)),
            bottom: Spring::new(0.0, SpringConfig::new(340.0, 26.0, 1.0)),
            init: false,
        }
    }

    pub fn step(
        &mut self,
        rect: Rect,
        tabs: &[VerticalIconTab],
        active_id: &str,
        dt: f32,
    ) -> bool {
        let item_s = (rect.width - 6.0).clamp(24.0, 36.0);
        let step_y = item_s + 4.0;
        let Some(idx) = tabs.iter().position(|t| t.id == active_id) else {
            return false;
        };
        let target_t = rect.y + 6.0 + idx as f32 * step_y;
        let target_b = target_t + item_s;
        if !self.init {
            self.top.snap(target_t);
            self.bottom.snap(target_b);
            self.init = true;
            return false;
        }
        if target_t > self.top.value {
            self.bottom.config = SpringConfig::new(460.0, 30.0, 1.0);
            self.top.config = SpringConfig::new(300.0, 25.0, 1.0);
        } else {
            self.top.config = SpringConfig::new(460.0, 30.0, 1.0);
            self.bottom.config = SpringConfig::new(300.0, 25.0, 1.0);
        }
        self.top.set_target(target_t);
        self.bottom.set_target(target_b);
        let m1 = self.top.step(dt);
        let m2 = self.bottom.step(dt);
        m1 || m2
    }

    #[inline]
    pub fn span(&self) -> Option<(f32, f32)> {
        self.init.then_some((self.top.value, self.bottom.value))
    }
}

/// Renders a compact vertical icon tab rail with a spring-animated sliding pill & left accent rail.
#[allow(clippy::too_many_arguments)]
pub fn draw_vertical_icon_tabs_animated(
    painter: &mut Painter<'_>,
    rect: Rect,
    tabs: &[VerticalIconTab],
    active_id: &str,
    indicator: Option<(f32, f32)>,
    cursor: Point,
    theme: &Theme,
    alpha: f32,
) {
    let p = &theme.palette;
    painter.fill_rounded(rect, 0.0, p.bg_surface.mul_alpha(alpha));
    painter.fill_rounded(
        Rect::new(rect.right() - 1.0, rect.y, 1.0, rect.height),
        0.0,
        p.border_subtle.mul_alpha(alpha),
    );

    let item_s = (rect.width - 6.0).clamp(24.0, 36.0);
    let active_span = indicator.or_else(|| {
        let idx = tabs.iter().position(|t| t.id == active_id)?;
        let y0 = rect.y + 6.0 + idx as f32 * (item_s + 4.0);
        Some((y0, y0 + item_s))
    });

    if let Some((y0, y1)) = active_span {
        let h = (y1 - y0).max(20.0);
        let ir = Rect::new(rect.center().x - item_s * 0.5, y0, item_s, h);
        painter
            .quad(ir)
            .fill(p.accent.with_alpha(0.20 * alpha))
            .border(1.0, p.accent.with_alpha(0.55 * alpha))
            .radius(theme.radius.sm)
            .draw();
        painter.fill_rounded(
            Rect::new(rect.x + 1.0, ir.y + 6.0, 2.5, (ir.height - 12.0).max(6.0)),
            1.25,
            p.accent.mul_alpha(alpha),
        );
    }

    let mut y = rect.y + 6.0;
    for tab in tabs {
        if y + item_s > rect.bottom() {
            break;
        }
        let ir = Rect::new(rect.center().x - item_s * 0.5, y, item_s, item_s);
        let is_active = tab.id == active_id;
        let is_hov = ir.contains(cursor);
        if !is_active && is_hov {
            painter.fill_rounded(ir, theme.radius.sm, p.bg_hover.with_alpha(0.75 * alpha));
        }
        draw_named_icon(
            painter,
            &tab.icon,
            ir.center(),
            (if is_active {
                p.accent
            } else if is_hov {
                p.text_primary
            } else {
                p.text_secondary
            })
            .mul_alpha(alpha),
        );
        y += item_s + 4.0;
    }
}

/// Renders a compact vertical icon tab rail (e.g. `Object | Shading | Modifiers | Sculpt | Physics`).
pub fn draw_vertical_icon_tabs(
    painter: &mut Painter<'_>,
    rect: Rect,
    tabs: &[VerticalIconTab],
    active_id: &str,
    cursor: Point,
    theme: &Theme,
    alpha: f32,
) {
    let p = &theme.palette;
    painter.fill_rounded(rect, 0.0, p.bg_surface.mul_alpha(alpha));
    painter.fill_rounded(
        Rect::new(rect.right() - 1.0, rect.y, 1.0, rect.height),
        0.0,
        p.border_subtle.mul_alpha(alpha),
    );

    let item_s = (rect.width - 6.0).clamp(24.0, 36.0);
    let mut y = rect.y + 6.0;
    for tab in tabs {
        if y + item_s > rect.bottom() {
            break;
        }
        let ir = Rect::new(rect.center().x - item_s * 0.5, y, item_s, item_s);
        let is_active = tab.id == active_id;
        let is_hov = ir.contains(cursor);
        if is_active {
            painter
                .quad(ir)
                .fill(p.accent.with_alpha(0.20 * alpha))
                .border(1.0, p.accent.with_alpha(0.55 * alpha))
                .radius(theme.radius.sm)
                .draw();
            painter.fill_rounded(
                Rect::new(rect.x + 1.0, ir.y + 6.0, 2.5, (ir.height - 12.0).max(6.0)),
                1.25,
                p.accent.mul_alpha(alpha),
            );
        } else if is_hov {
            painter.fill_rounded(ir, theme.radius.sm, p.bg_hover.with_alpha(0.75 * alpha));
        }
        draw_named_icon(
            painter,
            &tab.icon,
            ir.center(),
            (if is_active {
                p.accent
            } else if is_hov {
                p.text_primary
            } else {
                p.text_secondary
            })
            .mul_alpha(alpha),
        );
        y += item_s + 4.0;
    }
}

// ============================================================================
// Inline Text Input (`F2` Outliner rename) & Numeric Double-Click Edit
// ============================================================================

/// Retained state for lightweight inline text editing (e.g. Outliner F2 rename).
#[derive(Debug, Clone, Default)]
pub struct TextInputState {
    pub text: String,
    pub edit: crate::text_edit::TextEditState,
    pub focused: bool,
    pub active_id: Option<String>,
}

impl TextInputState {
    pub fn begin(&mut self, id: impl Into<String>, initial: impl Into<String>) {
        self.active_id = Some(id.into());
        self.text = initial.into();
        self.edit = crate::text_edit::TextEditState::new();
        self.edit.select_all(&self.text);
        self.focused = true;
    }

    pub fn commit(&mut self) -> Option<(String, String)> {
        let id = self.active_id.take()?;
        self.focused = false;
        self.edit.clear_selection();
        Some((id, std::mem::take(&mut self.text)))
    }

    pub fn cancel(&mut self) {
        self.active_id = None;
        self.focused = false;
        self.edit.clear_selection();
        self.text.clear();
    }

    pub fn is_editing(&self, id: &str) -> bool {
        self.focused && self.active_id.as_deref() == Some(id)
    }

    /// Handles a key event; returns `Some(true)` on Enter (commit), `Some(false)` on Escape (cancel),
    /// or `None` if editing continues.
    pub fn handle_key(
        &mut self,
        key: &tessera_core::Key,
        mods: tessera_core::Modifiers,
    ) -> Option<bool> {
        if !self.focused {
            return None;
        }
        use tessera_core::Key;
        match key {
            Key::Enter => Some(true),
            Key::Escape => Some(false),
            Key::Backspace => {
                self.edit.backspace(&mut self.text, mods.ctrl);
                None
            }
            Key::Delete => {
                self.edit.delete(&mut self.text, mods.ctrl);
                None
            }
            Key::ArrowLeft => {
                let target = if mods.ctrl {
                    crate::text_edit::TextEditState::word_boundary_left(&self.text, self.edit.cursor)
                } else {
                    self.edit.cursor.saturating_sub(1)
                };
                self.edit.move_cursor(&self.text, target, mods.shift);
                None
            }
            Key::ArrowRight => {
                let len = crate::text_edit::TextEditState::char_len(&self.text);
                let target = if mods.ctrl {
                    crate::text_edit::TextEditState::word_boundary_right(&self.text, self.edit.cursor)
                } else {
                    (self.edit.cursor + 1).min(len)
                };
                self.edit.move_cursor(&self.text, target, mods.shift);
                None
            }
            Key::Home => {
                self.edit.move_cursor(&self.text, 0, mods.shift);
                None
            }
            Key::End => {
                let len = crate::text_edit::TextEditState::char_len(&self.text);
                self.edit.move_cursor(&self.text, len, mods.shift);
                None
            }
            Key::Space => {
                self.edit.insert_text(&mut self.text, " ");
                None
            }
            Key::Character(s) => {
                if mods.ctrl && s.eq_ignore_ascii_case("a") {
                    self.edit.select_all(&self.text);
                } else if !mods.ctrl && !mods.alt {
                    self.edit.insert_text(&mut self.text, s);
                }
                None
            }
            _ => {
                if let Some(d) = key.numpad_digit() {
                    self.edit.insert_text(&mut self.text, d);
                }
                None
            }
        }
    }
}

/// Renders an inline single-line text input box with selection highlight and caret.
pub fn draw_text_input(
    painter: &mut Painter<'_>,
    rect: Rect,
    state: &TextInputState,
    time: f32,
    theme: &Theme,
    alpha: f32,
) {
    let p = &theme.palette;
    painter
        .quad(rect)
        .fill(p.bg_base.mul_alpha(alpha))
        .border(
            1.2,
            (if state.focused {
                p.accent
            } else {
                p.border_subtle
            })
            .mul_alpha(alpha),
        )
        .radius(theme.radius.sm)
        .draw();

    let font_size = 11.6;
    let pad_x = 6.0;
    let text_rect = Rect::new(
        rect.x + pad_x,
        rect.y,
        (rect.width - pad_x * 2.0).max(8.0),
        rect.height,
    );
    painter.push_clip(text_rect);

    if let Some((sel_s, sel_e)) = state.edit.selection_range(crate::text_edit::TextEditState::char_len(&state.text)) {
        let prefix: String = state.text.chars().take(sel_s).collect();
        let selected: String = state.text.chars().skip(sel_s).take(sel_e - sel_s).collect();
        let x0 = text_rect.x + painter.measure_text(&prefix, font_size, FontKind::Regular);
        let sw = painter.measure_text(&selected, font_size, FontKind::Regular).max(2.0);
        painter.fill_rounded(
            Rect::new(x0, rect.y + 3.0, sw, (rect.height - 6.0).max(10.0)),
            2.0,
            p.accent.with_alpha(0.35 * alpha),
        );
    }

    painter.text_left_center(
        &state.text,
        text_rect,
        font_size,
        p.text_primary.mul_alpha(alpha),
        FontKind::Regular,
    );

    if state.focused && ((time * 2.0).sin() >= 0.0) {
        let before: String = state.text.chars().take(state.edit.cursor).collect();
        let cx = text_rect.x + painter.measure_text(&before, font_size, FontKind::Regular);
        painter.fill_rounded(
            Rect::new(cx, rect.y + 4.0, 1.5, (rect.height - 8.0).max(10.0)),
            0.75,
            p.accent.mul_alpha(alpha),
        );
    }
    painter.pop_clip();
}

/// State for double-click inline numeric editing on `draw_scrub` and `draw_vec_input` fields.
#[derive(Debug, Clone, Default)]
pub struct NumericEditState {
    pub input: TextInputState,
    pub last_click_id: Option<String>,
    pub last_click_time: f32,
}

impl NumericEditState {
    /// Handles a pointer press event using OS-supplied `click_count`.
    /// Returns `true` when `click_count >= 2` and inline editing begins.
    pub fn handle_press(&mut self, id: &str, current_value: f32, click_count: u8) -> bool {
        if click_count >= 2 {
            self.begin(id, current_value);
            self.last_click_id = Some(id.to_string());
            true
        } else {
            self.last_click_id = Some(id.to_string());
            false
        }
    }

    /// Registers a click on field `id` at timestamp `now_s`.
    /// Returns `true` when a double-click is detected and inline editing begins.
    pub fn register_click(&mut self, id: &str, current_value: f32, now_s: f32) -> bool {
        let is_double = self.last_click_id.as_deref() == Some(id)
            && (now_s - self.last_click_time) <= 0.35;
        self.last_click_id = Some(id.to_string());
        self.last_click_time = now_s;
        if is_double {
            self.begin(id, current_value);
            true
        } else {
            false
        }
    }

    pub fn begin(&mut self, id: &str, current_value: f32) {
        self.input.begin(id, format!("{current_value:.3}"));
    }

    pub fn is_editing(&self, id: &str) -> bool {
        self.input.is_editing(id)
    }

    /// Commits the typed number, returning `Some((field_id, parsed_value))` on valid parse.
    pub fn commit(&mut self) -> Option<(String, f32)> {
        let (id, raw) = self.input.commit()?;
        let parsed = raw.trim().replace(',', ".").parse::<f32>().ok()?;
        Some((id, parsed))
    }

    pub fn cancel(&mut self) {
        self.input.cancel();
    }
}

/// Renders a scrub row that seamlessly switches to inline text input when `editing` is active.
#[allow(clippy::too_many_arguments)]
pub fn draw_scrub_editable(
    painter: &mut Painter<'_>,
    rect: Rect,
    label: Option<&str>,
    value: f32,
    min: f32,
    max: f32,
    suffix: Option<&str>,
    dragging: bool,
    hovered: bool,
    edit_state: Option<&TextInputState>,
    time: f32,
    theme: &Theme,
    alpha: f32,
) {
    if let Some(es) = edit_state {
        if es.focused {
            let label_w = if label.is_some() {
                (rect.width * 0.36).clamp(64.0, 118.0)
            } else {
                0.0
            };
            if let Some(lbl) = label {
                painter.text_left_center(
                    lbl,
                    Rect::new(rect.x, rect.y, label_w - 6.0, rect.height),
                    11.8,
                    theme.palette.text_secondary.mul_alpha(alpha),
                    FontKind::Regular,
                );
            }
            let pill = Rect::new(
                rect.x + label_w,
                rect.y + 2.0,
                (rect.width - label_w).max(52.0),
                (rect.height - 4.0).max(22.0),
            );
            draw_text_input(painter, pill, es, time, theme, alpha);
            return;
        }
    }
    draw_scrub(painter, rect, label, value, min, max, suffix, dragging, hovered, theme, alpha);
}

/// Renders a `vec2`/`vec3` row where a double-clicked axis switches to inline numeric editing.
#[allow(clippy::too_many_arguments)]
pub fn draw_vec_input_editable(
    painter: &mut Painter<'_>,
    rect: Rect,
    label: Option<&str>,
    values: &[f32],
    active_axis: Option<usize>,
    editing_axis: Option<(usize, &TextInputState)>,
    cursor: Point,
    time: f32,
    theme: &Theme,
    alpha: f32,
) {
    draw_vec_input(painter, rect, label, values, active_axis, cursor, theme, alpha);
    if let Some((axis, es)) = editing_axis {
        if es.focused {
            let fields = vec_field_rects(rect, label.is_some(), values.len());
            if let Some(&fr) = fields.get(axis) {
                draw_text_input(painter, fr, es, time, theme, alpha);
            }
        }
    }
}
