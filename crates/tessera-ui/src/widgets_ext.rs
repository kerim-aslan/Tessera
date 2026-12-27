//! Rendering, layout, and interaction helpers for extended Tessera components
//! (`kbd`, `chip`, `callout`, `spinner`, `skeleton`, `stepper`, `textarea`,
//! `select`, `popover`, `context_menu`, `drawer`, `dialog`).

use tessera_core::{Color, Point, Rect, Shadow, Size, TextMeasurer};
use tessera_render::{FontKind, Painter};
use tessera_theme::Theme;

use crate::icons::{draw_named_icon, draw_spinner};
use crate::tree::{MenuItem, SelectOption};

/// Resolves semantic accent color and default icon name for `callout` / `alert` variants.
pub fn callout_variant_style(variant: &str, theme: &Theme) -> (Color, &'static str) {
    let p = &theme.palette;
    match variant {
        "ok" | "success" => (p.success, "check_circle"),
        "warn" | "warning" => (p.warning, "alert"),
        "danger" | "error" => (p.danger, "x_circle"),
        "primary" | "accent" => (p.accent, "sparkles"),
        _ => (p.accent_sky, "info"),
    }
}

/// Formats a numeric stepper value cleanly according to its step precision.
pub fn format_stepper_value(value: f32, step: f32, suffix: Option<&str>) -> String {
    let base = if step.fract().abs() < 1e-4 && value.fract().abs() < 1e-4 {
        format!("{}", value.round() as i64)
    } else if (step * 10.0).fract().abs() < 1e-3 {
        format!("{value:.1}")
    } else {
        format!("{value:.2}")
    };
    if let Some(suf) = suffix {
        format!("{base}{suf}")
    } else {
        base
    }
}

/// Computes the minus, value, and plus button rectangles of a `Stepper` control.
pub fn stepper_rects(rect: Rect, has_label: bool) -> (Rect, Rect, Rect, Rect) {
    let box_y = if has_label { rect.y + 19.0 } else { rect.y };
    let box_h = (rect.bottom() - box_y).max(26.0);
    let control = Rect::new(rect.x, box_y, rect.width, box_h);
    let btn_w = (control.height).clamp(26.0, 34.0);
    let minus_r = Rect::new(control.x, control.y, btn_w, control.height);
    let plus_r = Rect::new(control.right() - btn_w, control.y, btn_w, control.height);
    let val_r = Rect::new(
        minus_r.right(),
        control.y,
        (control.width - btn_w * 2.0).max(16.0),
        control.height,
    );
    (control, minus_r, val_r, plus_r)
}

/// Returns filtered indices into `options` matching `query` (case-insensitive).
pub fn filter_select_options(options: &[SelectOption], query: &str) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return (0..options.len()).collect();
    }
    options
        .iter()
        .enumerate()
        .filter(|(_, o)| {
            o.label.to_lowercase().contains(&q)
                || o.value.to_lowercase().contains(&q)
                || o.description
                    .as_deref()
                    .is_some_and(|d| d.to_lowercase().contains(&q))
        })
        .map(|(i, _)| i)
        .collect()
}

/// Computes the floating popup rectangle for an open `Select` dropdown, auto-flipping above if near bottom.
pub fn select_popup_rect(
    trigger: Rect,
    win_size: Size,
    searchable: bool,
    visible_count: usize,
) -> Rect {
    let search_h = if searchable { 38.0 } else { 0.0 };
    let row_h = 32.0;
    let rows = visible_count.clamp(1, 7) as f32;
    let h = search_h + rows * row_h + 12.0;
    let w = trigger.width.max(180.0).min((win_size.width - 16.0).max(180.0));
    let x = trigger.x.clamp(8.0, (win_size.width - w - 8.0).max(8.0));
    let space_below = win_size.height - trigger.bottom() - 10.0;
    let y = if space_below >= h || space_below >= trigger.y - 10.0 {
        (trigger.bottom() + 6.0).min((win_size.height - h - 8.0).max(8.0))
    } else {
        (trigger.y - h - 6.0).max(8.0)
    };
    Rect::new(x, y, w, h)
}

/// Computes the floating rectangle for a `ContextMenu`, clamped cleanly inside the viewport.
pub fn context_menu_rect(anchor: Point, items: &[MenuItem], win_size: Size) -> Rect {
    let w = 216.0f32;
    let mut h = 10.0f32;
    for item in items {
        h += if item.separator { 9.0 } else { 31.0 };
    }
    let h = h.max(36.0);
    let x = if anchor.x + w + 8.0 > win_size.width {
        (anchor.x - w).max(8.0)
    } else {
        anchor.x.max(8.0)
    };
    let y = if anchor.y + h + 8.0 > win_size.height {
        (anchor.y - h).max(8.0)
    } else {
        anchor.y.max(8.0)
    };
    Rect::new(x, y, w, h)
}

/// Computes the sliding panel rectangle for a `Drawer` overlay.
pub fn drawer_panel_rect(win_rect: Rect, side: &str, panel_size: f32, progress: f32) -> Rect {
    let t = progress.clamp(0.0, 1.0);
    let slide = 1.0 - t;
    match side {
        "left" => {
            let w = panel_size.clamp(220.0, (win_rect.width * 0.85).max(220.0));
            Rect::new(win_rect.x - w * slide, win_rect.y, w, win_rect.height)
        }
        "bottom" => {
            let h = panel_size.clamp(160.0, (win_rect.height * 0.78).max(160.0));
            Rect::new(
                win_rect.x,
                win_rect.bottom() - h + h * slide,
                win_rect.width,
                h,
            )
        }
        _ => {
            // Default: right drawer
            let w = panel_size.clamp(220.0, (win_rect.width * 0.85).max(220.0));
            Rect::new(
                win_rect.right() - w + w * slide,
                win_rect.y,
                w,
                win_rect.height,
            )
        }
    }
}

/// Computes the centered panel rectangle for a `Dialog` overlay.
pub fn dialog_panel_rect(
    win_rect: Rect,
    panel_w: f32,
    panel_h: f32,
    progress: f32,
) -> Rect {
    let t = progress.clamp(0.0, 1.0);
    let w = panel_w.clamp(260.0, (win_rect.width - 32.0).max(260.0));
    let h = panel_h.clamp(140.0, (win_rect.height - 48.0).max(140.0));
    let scale = 0.94 + 0.06 * t;
    let sw = w * scale;
    let sh = h * scale;
    let y_off = (1.0 - t) * 14.0;
    Rect::new(
        win_rect.x + (win_rect.width - sw) * 0.5,
        win_rect.y + (win_rect.height - sh) * 0.5 + y_off,
        sw,
        sh,
    )
}

/// Computes `(line_index, col_in_chars)` for a char-index cursor in a multiline string.
pub fn cursor_to_line_col(text: &str, cursor: usize) -> (usize, usize) {
    let mut line = 0usize;
    let mut col = 0usize;
    for (i, ch) in text.chars().enumerate() {
        if i == cursor {
            return (line, col);
        }
        if ch == '\n' {
            line += 1;
            col = 0;
        } else {
            col += 1;
        }
    }
    (line, col)
}

/// Maps `(target_line, target_col)` back to a char-index cursor in a multiline string.
pub fn line_col_to_cursor(text: &str, target_line: usize, target_col: usize) -> usize {
    let mut line = 0usize;
    let mut col = 0usize;
    for (i, ch) in text.chars().enumerate() {
        if line == target_line && col == target_col {
            return i;
        }
        if ch == '\n' {
            if line == target_line {
                return i;
            }
            line += 1;
            col = 0;
        } else {
            col += 1;
        }
    }
    text.chars().count()
}

/// Hit-tests a click point `(local_x, local_y)` inside a `TextArea` to a character index.
pub fn textarea_hit_test(
    text: &str,
    local_x: f32,
    local_y: f32,
    font_size: f32,
    font_kind: FontKind,
    measurer: &dyn TextMeasurer,
) -> usize {
    let line_h = (font_size * 1.44).round().max(16.0);
    let lines: Vec<&str> = text.split('\n').collect();
    if lines.is_empty() {
        return 0;
    }
    let line_idx = ((local_y / line_h).floor().max(0.0) as usize).min(lines.len() - 1);
    let col = measurer.hit_test_x(font_kind, lines[line_idx], font_size, local_x.max(0.0));
    line_col_to_cursor(text, line_idx, col)
}

/// Renders a crisp pastel `kbd` keycap pill (used both by the `kbd` widget and inside tooltips/menus).
pub fn draw_kbd_pill(
    painter: &mut Painter<'_>,
    rect: Rect,
    keys: &str,
    font_size: f32,
    bg: Color,
    border: Color,
    fg: Color,
    alpha: f32,
) {
    let r = 5.5;
    // Subtle 1.5px tactile keycap bottom lip
    let lip_rect = Rect::new(rect.x, rect.y + 1.5, rect.width, rect.height);
    painter.fill_rounded(lip_rect, r, border.mul_alpha(0.55 * alpha));
    painter
        .quad(rect)
        .fill(bg.mul_alpha(alpha))
        .border(1.0, border.mul_alpha(alpha))
        .radius(r)
        .draw();
    painter.text_centered(keys, rect, font_size, fg.mul_alpha(alpha), FontKind::Mono);
}

/// Renders a `Callout` / `Alert` pastel card.
#[allow(clippy::too_many_arguments)]
pub fn draw_callout(
    painter: &mut Painter<'_>,
    rect: Rect,
    title: &str,
    description: Option<&str>,
    variant: &str,
    icon_override: Option<&str>,
    dismissible: bool,
    theme: &Theme,
    alpha: f32,
    font_size: f32,
) {
    let (accent, default_icon) = callout_variant_style(variant, theme);
    let icon_name = icon_override.unwrap_or(default_icon);
    let p = &theme.palette;
    let tint_bg = if theme.is_dark {
        p.bg_surface.lerp(accent, 0.13)
    } else {
        p.bg_elevated.lerp(accent, 0.085)
    };
    let border_col = accent.with_alpha(if theme.is_dark { 0.34 } else { 0.30 });

    painter
        .quad(rect)
        .fill(tint_bg.mul_alpha(alpha))
        .border(1.0, border_col.mul_alpha(alpha))
        .radius(11.0)
        .draw();

    // Crisp rounded pastel left accent stripe
    let stripe = Rect::new(rect.x + 1.0, rect.y + 8.0, 3.5, (rect.height - 16.0).max(12.0));
    painter.fill_rounded(stripe, 1.75, accent.mul_alpha(0.92 * alpha));

    // Semantic icon inside soft tinted badge
    let ic_center = Point::new(rect.x + 27.0, rect.y + 23.0);
    painter.fill_rounded(
        Rect::new(ic_center.x - 11.0, ic_center.y - 11.0, 22.0, 22.0),
        11.0,
        accent.with_alpha((if theme.is_dark { 0.20 } else { 0.14 }) * alpha),
    );
    draw_named_icon(painter, icon_name, ic_center, accent.mul_alpha(alpha));

    let right_pad = if dismissible { 38.0 } else { 16.0 };
    let text_x = rect.x + 48.0;
    let text_w = (rect.right() - text_x - right_pad).max(40.0);

    painter.text_left_center(
        title,
        Rect::new(text_x, rect.y + 12.0, text_w, 22.0),
        font_size,
        p.text_primary.mul_alpha(alpha),
        FontKind::Bold,
    );

    if let Some(desc) = description {
        painter.text_wrapped(
            desc,
            Rect::new(text_x, rect.y + 35.0, text_w, (rect.height - 44.0).max(16.0)),
            (font_size - 1.0).max(11.0),
            p.text_secondary.mul_alpha(alpha),
            FontKind::Regular,
        );
    }

    if dismissible {
        let close_c = Point::new(rect.right() - 20.0, rect.y + 21.0);
        draw_named_icon(
            painter,
            "clear",
            close_c,
            p.text_muted.mul_alpha(alpha),
        );
    }
}

/// Renders a standalone `Spinner` (with optional inline label).
pub fn draw_spinner_widget(
    painter: &mut Painter<'_>,
    rect: Rect,
    label: Option<&str>,
    thickness: f32,
    clock: f32,
    fg: Color,
    text_col: Color,
    font_size: f32,
) {
    let r = (rect.height.min(22.0) * 0.42).clamp(6.0, 12.0);
    let cx = if label.is_some() {
        rect.x + r + 2.0
    } else {
        rect.center().x
    };
    let c = Point::new(cx, rect.center().y);
    // Use requested thickness softly via base ring + animated arc
    let _ = thickness;
    draw_spinner(painter, c, r, clock, fg);
    if let Some(lbl) = label {
        let tx = cx + r + 10.0;
        painter.text_left_center(
            lbl,
            Rect::new(tx, rect.y, (rect.right() - tx).max(10.0), rect.height),
            font_size,
            text_col,
            FontKind::Regular,
        );
    }
}

/// Renders a gentle pastel animated `Skeleton` shimmer placeholder.
pub fn draw_skeleton_widget(
    painter: &mut Painter<'_>,
    rect: Rect,
    radius: tessera_core::CornerRadius,
    bg: Color,
    theme: &Theme,
    clock: f32,
    alpha: f32,
) {
    painter
        .quad(rect)
        .fill(bg.mul_alpha(alpha))
        .radius(radius)
        .draw();

    painter.push_clip(rect);
    let phase = (clock * 0.72).fract();
    let band_w = (rect.width * 0.48).clamp(48.0, 180.0);
    let band_x = rect.x - band_w + phase * (rect.width + band_w * 2.0);
    let sheen = if theme.is_dark {
        Color::WHITE.with_alpha(0.08 * alpha)
    } else {
        Color::WHITE.with_alpha(0.58 * alpha)
    };
    let band = Rect::new(band_x, rect.y, band_w, rect.height);
    painter
        .quad(band)
        .gradient(tessera_core::Gradient::horizontal(
            sheen.with_alpha(0.0),
            sheen,
        ))
        .draw();
    let band2 = Rect::new(band_x + band_w - 1.0, rect.y, band_w * 0.65, rect.height);
    painter
        .quad(band2)
        .gradient(tessera_core::Gradient::horizontal(
            sheen,
            sheen.with_alpha(0.0),
        ))
        .draw();
    painter.pop_clip();
}

/// Renders the unclipped floating dropdown menu for an open `Select` control.
#[allow(clippy::too_many_arguments)]
pub fn draw_select_popup(
    painter: &mut Painter<'_>,
    popup: Rect,
    selected_value: &str,
    options: &[SelectOption],
    filtered: &[usize],
    searchable: bool,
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
    let slide = (1.0 - alpha) * 6.0;
    let r = popup.translate(0.0, slide);

    painter.shadow(
        r,
        11.0,
        Shadow::elevation(
            22.0,
            6.0,
            Color::BLACK.with_alpha((if theme.is_dark { 0.36 } else { 0.14 }) * alpha),
        ),
    );
    painter
        .quad(r)
        .fill(p.bg_elevated.with_alpha(0.99 * alpha))
        .border(1.0, p.border_strong.mul_alpha(alpha))
        .radius(11.0)
        .draw();

    painter.push_clip(r.inset(1.0));
    let mut y = r.y + 6.0;

    if searchable {
        let search_r = Rect::new(r.x + 7.0, y, r.width - 14.0, 30.0);
        painter
            .quad(search_r)
            .fill(p.bg_base.mul_alpha(alpha))
            .border(1.0, p.accent.with_alpha(0.45 * alpha))
            .radius(7.0)
            .draw();
        draw_named_icon(
            painter,
            "search",
            Point::new(search_r.x + 14.0, search_r.center().y),
            p.text_muted.mul_alpha(alpha),
        );
        let text_r = Rect::new(
            search_r.x + 26.0,
            search_r.y,
            (search_r.width - 32.0).max(16.0),
            search_r.height,
        );
        if query.is_empty() {
            painter.text_left_center(
                "Ara...",
                text_r,
                12.0,
                p.text_muted.mul_alpha(alpha),
                FontKind::Regular,
            );
        } else {
            painter.text_left_center(
                query,
                text_r,
                12.0,
                p.text_primary.mul_alpha(alpha),
                FontKind::Regular,
            );
        }
        if (clock * 2.2).fract() < 0.58 {
            let tw = painter.measure_text(query, 12.0, FontKind::Regular);
            let cx = text_r.x + tw + 1.0;
            painter.line(
                Point::new(cx, search_r.y + 6.0),
                Point::new(cx, search_r.bottom() - 6.0),
                1.4,
                p.accent.mul_alpha(alpha),
            );
        }
        y += 36.0;
    }

    if filtered.is_empty() {
        painter.text_centered(
            "Sonuç bulunamadı",
            Rect::new(r.x + 8.0, y, r.width - 16.0, 30.0),
            12.0,
            p.text_muted.mul_alpha(alpha),
            FontKind::Regular,
        );
    } else {
        for (vis_idx, &opt_idx) in filtered.iter().take(7).enumerate() {
            let opt = &options[opt_idx];
            let row = Rect::new(r.x + 6.0, y, r.width - 12.0, 30.0);
            let is_sel = opt.value == selected_value;
            let is_hi = vis_idx == highlighted;
            if is_hi {
                painter.fill_rounded(row, 7.0, p.bg_hover.mul_alpha(alpha));
            } else if is_sel {
                painter.fill_rounded(
                    row,
                    7.0,
                    p.accent.with_alpha((if theme.is_dark { 0.14 } else { 0.10 }) * alpha),
                );
            }
            let mut tx = row.x + 10.0;
            if let Some(icon_name) = &opt.icon {
                draw_named_icon(
                    painter,
                    icon_name,
                    Point::new(tx + 6.0, row.center().y),
                    (if is_sel { p.accent } else { p.text_secondary }).mul_alpha(alpha),
                );
                tx += 22.0;
            }
            let fg = if is_sel { p.accent } else { p.text_primary };
            painter.text_left_center(
                &opt.label,
                Rect::new(tx, row.y, (row.right() - tx - 24.0).max(20.0), row.height),
                12.5,
                fg.mul_alpha(alpha),
                if is_sel { FontKind::Bold } else { FontKind::Regular },
            );
            if is_sel {
                draw_named_icon(
                    painter,
                    "check",
                    Point::new(row.right() - 14.0, row.center().y),
                    p.accent.mul_alpha(alpha),
                );
            }
            y += 32.0;
        }
    }
    painter.pop_clip();
}

/// Renders an unclipped floating `ContextMenu` with icons, shortcuts, separators, and danger states.
pub fn draw_context_menu_popup(
    painter: &mut Painter<'_>,
    menu_rect: Rect,
    items: &[MenuItem],
    highlighted: usize,
    progress: f32,
    theme: &Theme,
) {
    let alpha = progress.clamp(0.0, 1.0);
    if alpha <= 0.02 {
        return;
    }
    let p = &theme.palette;
    let slide = (1.0 - alpha) * 5.0;
    let r = menu_rect.translate(0.0, slide);

    painter.shadow(
        r,
        10.0,
        Shadow::elevation(
            22.0,
            6.0,
            Color::BLACK.with_alpha((if theme.is_dark { 0.36 } else { 0.15 }) * alpha),
        ),
    );
    painter
        .quad(r)
        .fill(p.bg_elevated.with_alpha(0.99 * alpha))
        .border(1.0, p.border_strong.mul_alpha(alpha))
        .radius(10.0)
        .draw();

    let mut y = r.y + 5.0;
    for (idx, item) in items.iter().enumerate() {
        if item.separator {
            painter.fill_rounded(
                Rect::new(r.x + 8.0, y + 4.0, r.width - 16.0, 1.0),
                0.0,
                p.border_subtle.mul_alpha(alpha),
            );
            y += 9.0;
            continue;
        }
        let row = Rect::new(r.x + 5.0, y, r.width - 10.0, 29.0);
        let is_hi = !item.disabled && idx == highlighted;
        if is_hi {
            let hi_bg = if item.danger {
                p.danger.with_alpha(0.14 * alpha)
            } else {
                p.bg_hover.mul_alpha(alpha)
            };
            painter.fill_rounded(row, 6.5, hi_bg);
        }
        let item_alpha = if item.disabled { 0.45 * alpha } else { alpha };
        let fg = if item.danger {
            p.danger
        } else {
            p.text_primary
        };

        let mut tx = row.x + 10.0;
        if let Some(ic) = &item.icon {
            draw_named_icon(
                painter,
                ic,
                Point::new(tx + 5.0, row.center().y),
                (if item.danger { p.danger } else { p.text_secondary }).mul_alpha(item_alpha),
            );
            tx += 22.0;
        }
        painter.text_left_center(
            &item.label,
            Rect::new(tx, row.y, (row.right() - tx - 56.0).max(30.0), row.height),
            12.2,
            fg.mul_alpha(item_alpha),
            FontKind::Regular,
        );
        if let Some(sc) = &item.shortcut {
            let sw = painter.measure_text(sc, 10.0, FontKind::Mono) + 10.0;
            let sr = Rect::new(row.right() - sw - 6.0, row.center().y - 9.0, sw, 18.0);
            draw_kbd_pill(
                painter,
                sr,
                sc,
                10.0,
                p.bg_base,
                p.border_strong,
                p.text_muted,
                item_alpha,
            );
        }
        y += 31.0;
    }
}
