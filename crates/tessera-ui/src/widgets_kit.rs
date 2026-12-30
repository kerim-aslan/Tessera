//! Matte Pastel Craft default component kit helpers:
//! `boxed_list`, `action_row`, `switch_row`, `empty_state`, `toast`,
//! `split_button`, `nav_rail`, `accordion`, `avatar`, and `menu_bar`.

use tessera_anim::{Spring, SpringConfig};
use tessera_core::{Color, CornerRadius, Key, Point, Rect, Shadow, Size};
use tessera_render::{FontKind, Painter};
use tessera_theme::Theme;

use crate::icons::draw_named_icon;
use crate::tree::{MenuItem, NavItem};

pub const BOXED_LIST_TITLE_H: f32 = 24.0;
pub const ACCORDION_HEADER_H: f32 = 42.0;
pub const NAV_RAIL_ITEM_H: f32 = 34.0;
pub const NAV_RAIL_HEADER_H: f32 = 38.0;
pub const MENU_BAR_H: f32 = 30.0;

/// Draws a GNOME Libadwaita-style `boxed_list` container frame and hairline row dividers.
pub fn draw_boxed_list_frame(
    painter: &mut Painter<'_>,
    rect: Rect,
    title: Option<&str>,
    child_rects: &[Rect],
    radius: f32,
    reveal_light: bool,
    theme: &Theme,
) {
    let p = &theme.palette;
    let body_y = if let Some(t) = title {
        painter.text_left_center(
            t,
            Rect::new(rect.x + 4.0, rect.y, rect.width - 8.0, BOXED_LIST_TITLE_H),
            12.0,
            p.text_secondary,
            FontKind::Bold,
        );
        rect.y + BOXED_LIST_TITLE_H + 4.0
    } else {
        rect.y
    };
    let body_rect = Rect::new(
        rect.x,
        body_y,
        rect.width,
        (rect.bottom() - body_y).max(24.0),
    );

    let mut q = painter
        .quad(body_rect)
        .fill(theme.surface_high())
        .border(1.0, p.border_subtle)
        .radius(radius);
    if reveal_light {
        q = q.reveal_light(if theme.is_dark { 0.08 } else { 0.06 }, 180.0);
    }
    q.draw();

    // Automatic 1px hairline dividers between rows inside the boxed list
    for r in child_rects.iter().skip(1) {
        let y = r.y.round();
        if y > body_rect.y + 2.0 && y < body_rect.bottom() - 2.0 {
            painter.fill_rounded(
                Rect::new(body_rect.x + 12.0, y, (body_rect.width - 24.0).max(0.0), 1.0),
                0.0,
                p.border_subtle,
            );
        }
    }
}

/// Draws a GNOME-inspired `action_row` inside a `boxed_list` or standalone container.
pub fn draw_action_row(
    painter: &mut Painter<'_>,
    rect: Rect,
    title: &str,
    subtitle: Option<&str>,
    icon: Option<&str>,
    trailing_text: Option<&str>,
    chevron: bool,
    hovered: bool,
    pressed: bool,
    reveal_light: bool,
    theme: &Theme,
) {
    let p = &theme.palette;
    if hovered || pressed {
        let bg = if pressed { p.bg_active } else { p.bg_hover };
        let mut q = painter.quad(rect).fill(bg).radius(4.0);
        if reveal_light {
            q = q.reveal_light(if theme.is_dark { 0.09 } else { 0.06 }, 160.0);
        }
        q.draw();
    }

    let mut left_x = rect.x + 14.0;
    if let Some(ic) = icon {
        draw_named_icon(painter, ic, Point::new(left_x + 8.0, rect.center().y), p.text_secondary);
        left_x += 24.0;
    }

    let mut right_x = rect.right() - 14.0;
    if chevron {
        draw_named_icon(painter, "chevron_right", Point::new(right_x - 7.0, rect.center().y), p.text_muted);
        right_x -= 20.0;
    }
    if let Some(tr) = trailing_text {
        let tr_rect = Rect::new(left_x, rect.y, (right_x - left_x).max(20.0), rect.height);
        painter.text_right_center(tr, tr_rect, 12.0, p.text_muted, FontKind::Mono);
        right_x -= (tr.len() as f32 * 7.2 + 12.0).min(120.0);
    }

    let text_w = (right_x - left_x).max(24.0);
    if let Some(sub) = subtitle {
        painter.text_left_center(
            title,
            Rect::new(left_x, rect.y + 6.0, text_w, 18.0),
            13.0,
            p.text_primary,
            FontKind::Regular,
        );
        painter.text_left_center(
            sub,
            Rect::new(left_x, rect.y + 24.0, text_w, 16.0),
            11.5,
            p.text_secondary,
            FontKind::Regular,
        );
    } else {
        painter.text_left_center(
            title,
            Rect::new(left_x, rect.y, text_w, rect.height),
            13.0,
            p.text_primary,
            FontKind::Regular,
        );
    }
}

/// Draws a GNOME-inspired `switch_row` with full-row hover + jelly squash & stretch spring switch.
pub fn draw_switch_row(
    painter: &mut Painter<'_>,
    rect: Rect,
    title: &str,
    subtitle: Option<&str>,
    icon: Option<&str>,
    checked_t: f32,
    velocity: f32,
    hovered: bool,
    pressed: bool,
    reveal_light: bool,
    theme: &Theme,
) {
    let p = &theme.palette;
    if hovered || pressed {
        let bg = if pressed { p.bg_active } else { p.bg_hover };
        let mut q = painter.quad(rect).fill(bg).radius(4.0);
        if reveal_light {
            q = q.reveal_light(if theme.is_dark { 0.09 } else { 0.06 }, 160.0);
        }
        q.draw();
    }

    let mut left_x = rect.x + 14.0;
    if let Some(ic) = icon {
        draw_named_icon(painter, ic, Point::new(left_x + 8.0, rect.center().y), p.text_secondary);
        left_x += 24.0;
    }

    // Track on right side
    let track_w = 40.0f32;
    let track_h = 22.0f32;
    let track_r = Rect::new(
        rect.right() - 14.0 - track_w,
        rect.y + (rect.height - track_h) * 0.5,
        track_w,
        track_h,
    );
    let t = checked_t.clamp(0.0, 1.0);
    let track_bg = p.bg_active.lerp(p.accent, t);
    let track_border = p.border_strong.lerp(p.accent, t);
    painter
        .quad(track_r)
        .fill(track_bg)
        .border(1.0, track_border)
        .radius(track_h * 0.5)
        .draw();

    // Velocity-reactive jelly squash & stretch thumb (zero overshoot when reduced_motion)
    let stretch = if theme.reduced_motion {
        0.0
    } else {
        (velocity.abs() * 0.18).min(0.32)
    };
    let base_knob = 16.0;
    let knob_w = base_knob * (1.0 + stretch);
    let knob_h = base_knob / (1.0 + stretch * 0.45);
    let travel = (track_w - 6.0 - knob_w).max(0.0);
    let knob_x = track_r.x + 3.0 + travel * t;
    let knob_y = track_r.y + (track_h - knob_h) * 0.5;
    let knob_color = if t > 0.5 { Color::WHITE } else { theme.surface_high() };
    painter
        .quad(Rect::new(knob_x, knob_y, knob_w, knob_h))
        .fill(knob_color)
        .radius(knob_h * 0.5)
        .draw();

    let text_w = (track_r.x - 14.0 - left_x).max(24.0);
    if let Some(sub) = subtitle {
        painter.text_left_center(
            title,
            Rect::new(left_x, rect.y + 6.0, text_w, 18.0),
            13.0,
            p.text_primary,
            FontKind::Regular,
        );
        painter.text_left_center(
            sub,
            Rect::new(left_x, rect.y + 24.0, text_w, 16.0),
            11.5,
            p.text_secondary,
            FontKind::Regular,
        );
    } else {
        painter.text_left_center(
            title,
            Rect::new(left_x, rect.y, text_w, rect.height),
            13.0,
            p.text_primary,
            FontKind::Regular,
        );
    }
}

/// Computes the action button rect inside an `empty_state` (`PlaceholderMessage`) block.
pub fn empty_state_action_rect(rect: Rect, has_action: bool) -> Option<Rect> {
    if !has_action {
        return None;
    }
    let btn_w = 164.0f32.min((rect.width - 32.0).max(96.0));
    let btn_h = 34.0;
    Some(Rect::new(
        rect.x + (rect.width - btn_w) * 0.5,
        rect.bottom() - btn_h - 20.0,
        btn_w,
        btn_h,
    ))
}

/// Draws a KDE HIG `PlaceholderMessage`-style `empty_state` widget.
pub fn draw_empty_state(
    painter: &mut Painter<'_>,
    rect: Rect,
    title: &str,
    description: Option<&str>,
    icon: Option<&str>,
    action_label: Option<&str>,
    action_hovered: bool,
    theme: &Theme,
) {
    let p = &theme.palette;
    painter
        .quad(rect)
        .fill(theme.surface_low())
        .border(1.0, p.border_subtle)
        .radius(theme.radius.md)
        .draw();

    let icon_size = 42.0;
    let mut y = rect.y + 22.0;
    let ic_box = Rect::new(
        rect.x + (rect.width - icon_size) * 0.5,
        y,
        icon_size,
        icon_size,
    );
    painter
        .quad(ic_box)
        .fill(theme.primary_container())
        .radius(theme.radius.md)
        .draw();
    let ic_name = icon.unwrap_or("layers");
    draw_named_icon(painter, ic_name, ic_box.center(), theme.on_primary_container());
    y += icon_size + 12.0;

    painter.text_centered(
        title,
        Rect::new(rect.x + 16.0, y, (rect.width - 32.0).max(20.0), 22.0),
        14.5,
        p.text_primary,
        FontKind::Bold,
    );
    y += 24.0;

    if let Some(desc) = description {
        let max_w = (rect.width - 40.0).max(60.0);
        let mut lines: Vec<String> = Vec::new();
        let mut cur = String::new();
        for word in desc.split_whitespace() {
            let candidate = if cur.is_empty() {
                word.to_string()
            } else {
                format!("{cur} {word}")
            };
            if !cur.is_empty() && painter.measure_text(&candidate, 12.0, FontKind::Regular) > max_w {
                lines.push(cur);
                cur = word.to_string();
            } else {
                cur = candidate;
            }
        }
        if !cur.is_empty() {
            lines.push(cur);
        }
        for line in lines.iter().take(3) {
            painter.text_centered(
                line,
                Rect::new(rect.x + 20.0, y, max_w, 18.0),
                12.0,
                p.text_secondary,
                FontKind::Regular,
            );
            y += 18.0;
        }
    }

    if let (Some(label), Some(btn_r)) = (action_label, empty_state_action_rect(rect, true)) {
        let bg = if action_hovered {
            p.accent_hover
        } else {
            p.accent
        };
        painter
            .quad(btn_r)
            .fill(bg)
            .radius(theme.radius.sm)
            .draw();
        painter.text_centered(label, btn_r, 12.5, p.on_accent, FontKind::Bold);
    }
}

/// Computes `(toast_rect, action_btn_rect, close_btn_rect)` for a floating `toast`.
pub fn toast_layout(
    win_size: Size,
    has_action: bool,
    progress_t: f32,
    swipe_x: f32,
) -> (Rect, Option<Rect>, Rect) {
    let w = 408.0f32.min((win_size.width - 32.0).max(240.0));
    let h = 46.0;
    let slide = (1.0 - progress_t.clamp(0.0, 1.0)) * 20.0;
    let r = Rect::new(
        win_size.width - w - 18.0 + swipe_x,
        win_size.height - h - 42.0 + slide,
        w,
        h,
    );
    let close_r = Rect::new(r.right() - 28.0, r.y + (h - 20.0) * 0.5, 20.0, 20.0);
    let action_r = if has_action {
        Some(Rect::new(close_r.x - 74.0, r.y + 9.0, 68.0, 26.0))
    } else {
        None
    };
    (r, action_r, close_r)
}

/// Draws a KDE/One UI matte frosted `toast` notification with optional Undo action, timer bar & swipe-to-dismiss.
pub fn draw_toast(
    painter: &mut Painter<'_>,
    win_size: Size,
    message: &str,
    tone: &str,
    action_label: Option<&str>,
    open_t: f32,
    timer_progress: f32,
    swipe_x: f32,
    cursor: Point,
    theme: &Theme,
) {
    if open_t <= 0.02 {
        return;
    }
    let clean_action = action_label.filter(|s| !s.trim().is_empty());
    let (r, action_r, close_r) = toast_layout(win_size, clean_action.is_some(), open_t, swipe_x);
    let swipe_fade = (1.0 - (swipe_x.max(0.0) / 180.0)).clamp(0.25, 1.0);
    let alpha = open_t.clamp(0.0, 1.0) * swipe_fade;
    let (accent, _, container, on_container) = theme.tone_colors(if tone.is_empty() {
        "primary"
    } else {
        tone
    });

    painter.shadow(
        r,
        theme.radius.md,
        Shadow::elevation(24.0, 8.0, Color::rgba(0.0, 0.0, 0.0, 0.16 * alpha)),
    );
    painter
        .quad(r)
        .fill(theme.glass_bg(true).with_alpha(0.92 * alpha))
        .border(1.0, theme.palette.border_strong.with_alpha(alpha))
        .radius(theme.radius.md)
        .highlight(if theme.is_dark { 0.08 * alpha } else { 0.0 })
        .draw();

    // Left accent indicator dot
    painter.fill_rounded(
        Rect::new(r.x + 12.0, r.y + (r.height - 8.0) * 0.5, 8.0, 8.0),
        4.0,
        accent.with_alpha(alpha),
    );

    let text_right = action_r.map(|a| a.x - 8.0).unwrap_or(close_r.x - 6.0);
    let msg_rect = Rect::new(
        r.x + 28.0,
        r.y,
        (text_right - (r.x + 28.0)).max(24.0),
        r.height - 2.0,
    );
    let display_msg = if painter.measure_text(message, 12.5, FontKind::Regular) > msg_rect.width {
        let mut s = message.to_string();
        while !s.is_empty()
            && painter.measure_text(&format!("{s}…"), 12.5, FontKind::Regular) > msg_rect.width
        {
            s.pop();
        }
        format!("{s}…")
    } else {
        message.to_string()
    };
    painter.push_clip(msg_rect);
    painter.text_left_center(
        &display_msg,
        msg_rect,
        12.5,
        theme.palette.text_primary.with_alpha(alpha),
        FontKind::Regular,
    );
    painter.pop_clip();

    if let (Some(label), Some(ar)) = (clean_action, action_r) {
        let hov = ar.contains(cursor);
        painter
            .quad(ar)
            .fill(if hov { accent } else { container }.with_alpha(alpha))
            .radius(theme.radius.sm)
            .draw();
        painter.text_centered(
            label,
            ar,
            11.5,
            if hov { theme.palette.on_accent } else { on_container }.with_alpha(alpha),
            FontKind::Bold,
        );
    }

    draw_named_icon(
        painter,
        "x",
        close_r.center(),
        if close_r.contains(cursor) {
            theme.palette.text_primary
        } else {
            theme.palette.text_muted
        }
        .with_alpha(alpha),
    );

    // Subtle draining progress bar along bottom edge
    let bar_w = (r.width - 12.0) * timer_progress.clamp(0.0, 1.0);
    if bar_w > 1.0 {
        painter.fill_rounded(
            Rect::new(r.x + 6.0, r.bottom() - 3.0, bar_w, 2.0),
            1.0,
            accent.with_alpha(0.75 * alpha),
        );
    }
}

/// Computes `(primary_rect, trigger_rect)` for a Fluent 0px-touching-edge `split_button`.
pub fn split_button_rects(rect: Rect) -> (Rect, Rect) {
    let trig_w = (rect.height * 0.9).clamp(26.0, 34.0);
    let primary_w = (rect.width - trig_w).max(24.0);
    (
        Rect::new(rect.x, rect.y, primary_w, rect.height),
        Rect::new(rect.x + primary_w, rect.y, trig_w, rect.height),
    )
}

/// Draws a Windows Fluent `split_button` (0px touching edges between primary & menu trigger).
pub fn draw_split_button(
    painter: &mut Painter<'_>,
    rect: Rect,
    label: &str,
    icon: Option<&str>,
    tone: &str,
    cursor: Point,
    pressed: bool,
    reveal_light: bool,
    theme: &Theme,
) {
    let (pr, tr) = split_button_rects(rect);
    let r = theme.radius.sm;
    let (base, on_base, _, _) = theme.tone_colors(if tone.is_empty() { "primary" } else { tone });
    let hover_bg = if theme.is_dark {
        base.lerp(Color::WHITE, 0.08)
    } else {
        base.lerp(Color::BLACK, 0.08)
    };

    let p_bg = if pr.contains(cursor) {
        if pressed { base.lerp(Color::BLACK, 0.12) } else { hover_bg }
    } else {
        base
    };
    let t_bg = if tr.contains(cursor) {
        if pressed { base.lerp(Color::BLACK, 0.12) } else { hover_bg }
    } else {
        base
    };

    let mut q1 = painter
        .quad(pr)
        .fill(p_bg)
        .radius(CornerRadius::new(r, 0.0, 0.0, r));
    if reveal_light {
        q1 = q1.reveal_light(0.10, 140.0);
    }
    q1.draw();

    let mut q2 = painter
        .quad(tr)
        .fill(t_bg)
        .radius(CornerRadius::new(0.0, r, r, 0.0));
    if reveal_light {
        q2 = q2.reveal_light(0.10, 140.0);
    }
    q2.draw();

    // Crisp 1px separator seam at the touching edge
    painter.fill_rounded(
        Rect::new(tr.x, rect.y + 4.0, 1.0, (rect.height - 8.0).max(4.0)),
        0.0,
        on_base.with_alpha(0.24),
    );

    if let Some(ic) = icon {
        draw_named_icon(painter, ic, Point::new(pr.x + 16.0, pr.center().y), on_base);
        painter.text_centered(
            label,
            Rect::new(pr.x + 22.0, pr.y, (pr.width - 26.0).max(16.0), pr.height),
            12.5,
            on_base,
            FontKind::Bold,
        );
    } else {
        painter.text_centered(label, pr, 12.5, on_base, FontKind::Bold);
    }

    draw_named_icon(painter, "chevron_down", tr.center(), on_base);
}

#[derive(Debug, Clone, PartialEq)]
pub enum NavRailHit {
    ToggleCollapse,
    Item(String),
}

/// Computes the vertical `(top, bottom)` span of the active item in `nav_rail` for spring gliding.
pub fn nav_rail_active_span(
    rect: Rect,
    items: &[NavItem],
    active_id: &str,
    item_h: f32,
) -> Option<(f32, f32)> {
    let mut y = rect.y + NAV_RAIL_HEADER_H + 4.0;
    for item in items {
        if item.id == active_id {
            return Some((y, y + item_h));
        }
        y += item_h + 3.0;
    }
    None
}

/// Hit-tests `nav_rail` header collapse toggle and navigation items.
pub fn nav_rail_hit_test(
    rect: Rect,
    items: &[NavItem],
    pos: Point,
    item_h: f32,
) -> Option<NavRailHit> {
    if !rect.contains(pos) {
        return None;
    }
    let header_r = Rect::new(rect.x + 8.0, rect.y + 6.0, rect.width - 16.0, 28.0);
    if header_r.contains(pos) {
        return Some(NavRailHit::ToggleCollapse);
    }
    let mut y = rect.y + NAV_RAIL_HEADER_H + 4.0;
    for item in items {
        let ir = Rect::new(rect.x + 8.0, y, rect.width - 16.0, item_h);
        if ir.contains(pos) {
            return Some(NavRailHit::Item(item.id.clone()));
        }
        y += item_h + 3.0;
    }
    None
}

/// Draws a Fluent NavigationView / Apple Sidebar `nav_rail` with a spring-gliding active pill.
pub fn draw_nav_rail(
    painter: &mut Painter<'_>,
    rect: Rect,
    items: &[NavItem],
    active_id: &str,
    collapsed: bool,
    pill_span: Option<(f32, f32)>,
    cursor: Point,
    reveal_light: bool,
    theme: &Theme,
) {
    let item_h = theme.density.control_h_md();
    let visually_compact = collapsed || rect.width < 110.0;
    let p = &theme.palette;
    let mut bg_q = painter
        .quad(rect)
        .fill(theme.surface_high())
        .border(1.0, p.border_subtle)
        .radius(theme.radius.md);
    if reveal_light {
        bg_q = bg_q.reveal_light(if theme.is_dark { 0.08 } else { 0.05 }, 200.0);
    }
    bg_q.draw();

    // Header row with collapse button
    let toggle_r = Rect::new(
        if visually_compact {
            rect.x + (rect.width - 28.0) * 0.5
        } else {
            rect.right() - 36.0
        },
        rect.y + 7.0,
        28.0,
        26.0,
    );
    if !visually_compact {
        painter.text_left_center(
            "GEZİNME",
            Rect::new(rect.x + 14.0, rect.y + 6.0, rect.width - 56.0, 28.0),
            10.5,
            p.text_muted,
            FontKind::Bold,
        );
    }
    if toggle_r.contains(cursor) {
        painter
            .quad(toggle_r)
            .fill(p.bg_hover)
            .radius(theme.radius.sm)
            .draw();
    }
    draw_named_icon(
        painter,
        if collapsed { "chevron_right" } else { "chevron_left" },
        toggle_r.center(),
        p.text_secondary,
    );

    // Spring-gliding active pill indicator
    if let Some((top, bottom)) = pill_span {
        let pill_r = Rect::new(
            rect.x + 8.0,
            top,
            (rect.width - 16.0).max(20.0),
            (bottom - top).max(12.0),
        );
        painter
            .quad(pill_r)
            .fill(theme.primary_container())
            .radius(theme.radius.sm)
            .draw();
        // Fluent 3px vertical accent indicator bar
        painter.fill_rounded(
            Rect::new(pill_r.x + 2.0, pill_r.y + 7.0, 3.0, (pill_r.height - 14.0).max(8.0)),
            1.5,
            p.accent,
        );
    }

    let mut y = rect.y + NAV_RAIL_HEADER_H + 4.0;
    for item in items {
        let ir = Rect::new(rect.x + 8.0, y, (rect.width - 16.0).max(20.0), item_h);
        let is_active = item.id == active_id;
        if !is_active && ir.contains(cursor) {
            painter
                .quad(ir)
                .fill(p.bg_hover)
                .radius(theme.radius.sm)
                .draw();
        }
        let fg = if is_active {
            theme.on_primary_container()
        } else {
            p.text_secondary
        };

        if visually_compact {
            draw_named_icon(painter, item.icon.as_deref().unwrap_or("grid"), ir.center(), fg);
        } else {
            let mut tx = ir.x + 12.0;
            if let Some(ic) = item.icon.as_deref() {
                draw_named_icon(painter, ic, Point::new(tx + 7.5, ir.center().y), fg);
                tx += 23.0;
            }
            painter.text_left_center(
                &item.label,
                Rect::new(tx, ir.y, (ir.right() - tx - 30.0).max(16.0), ir.height),
                12.5,
                fg,
                if is_active { FontKind::Bold } else { FontKind::Regular },
            );
            if let Some(badge) = item.badge.as_deref() {
                let bw = (badge.len() as f32 * 6.5 + 12.0).max(22.0);
                let br = Rect::new(ir.right() - bw - 6.0, ir.y + (item_h - 18.0) * 0.5, bw, 18.0);
                painter
                    .quad(br)
                    .fill(if is_active { p.accent } else { p.bg_active })
                    .radius(9.0)
                    .draw();
                painter.text_centered(
                    badge,
                    br,
                    10.0,
                    if is_active { p.on_accent } else { p.text_secondary },
                    FontKind::Bold,
                );
            }
        }
        y += item_h + 3.0;
    }
}

/// Draws a W3C ARIA APG `accordion` collapsible card header & frame.
pub fn draw_accordion_frame(
    painter: &mut Painter<'_>,
    rect: Rect,
    title: &str,
    subtitle: Option<&str>,
    icon: Option<&str>,
    expanded: bool,
    hovered_header: bool,
    theme: &Theme,
) {
    let p = &theme.palette;
    painter
        .quad(rect)
        .fill(theme.surface_high())
        .border(1.0, p.border_subtle)
        .radius(theme.radius.md)
        .draw();

    let hdr = Rect::new(rect.x, rect.y, rect.width, ACCORDION_HEADER_H.min(rect.height));
    if hovered_header {
        painter
            .quad(hdr)
            .fill(p.bg_hover)
            .radius(if expanded {
                CornerRadius::new(theme.radius.md, theme.radius.md, 0.0, 0.0)
            } else {
                CornerRadius::all(theme.radius.md)
            })
            .draw();
    }

    let mut x = hdr.x + 14.0;
    if let Some(ic) = icon {
        draw_named_icon(painter, ic, Point::new(x + 7.5, hdr.center().y), p.accent);
        x += 23.0;
    }
    if let Some(sub) = subtitle {
        painter.text_left_center(
            title,
            Rect::new(x, hdr.y + 4.0, (hdr.width - (x - hdr.x) - 34.0).max(20.0), 18.0),
            13.0,
            p.text_primary,
            FontKind::Bold,
        );
        painter.text_left_center(
            sub,
            Rect::new(x, hdr.y + 21.0, (hdr.width - (x - hdr.x) - 34.0).max(20.0), 16.0),
            11.0,
            p.text_secondary,
            FontKind::Regular,
        );
    } else {
        painter.text_left_center(
            title,
            Rect::new(x, hdr.y, (hdr.width - (x - hdr.x) - 34.0).max(20.0), hdr.height),
            13.0,
            p.text_primary,
            FontKind::Bold,
        );
    }

    draw_named_icon(
        painter,
        if expanded { "chevron_down" } else { "chevron_right" },
        Point::new(hdr.right() - 19.0, hdr.center().y),
        p.text_muted,
    );

    if expanded && rect.height > ACCORDION_HEADER_H + 2.0 {
        painter.fill_rounded(
            Rect::new(rect.x + 12.0, rect.y + ACCORDION_HEADER_H, (rect.width - 24.0).max(0.0), 1.0),
            0.0,
            p.border_subtle,
        );
    }
}

/// Draws a matte pastel circular `avatar` with initials and optional status dot.
pub fn draw_avatar(
    painter: &mut Painter<'_>,
    rect: Rect,
    initials: &str,
    custom_color: Option<Color>,
    status: Option<&str>,
    theme: &Theme,
) {
    let side = rect.width.min(rect.height).max(20.0);
    let r = Rect::new(
        rect.x + (rect.width - side) * 0.5,
        rect.y + (rect.height - side) * 0.5,
        side,
        side,
    );
    let bg = custom_color.unwrap_or_else(|| theme.primary_container());
    let fg = if custom_color.is_some() {
        tessera_theme::best_contrast_text(bg)
    } else {
        theme.on_primary_container()
    };

    painter
        .quad(r)
        .fill(bg)
        .border(1.0, theme.palette.border_subtle)
        .radius(side * 0.5)
        .draw();

    let font_sz = (side * 0.38).clamp(10.0, 22.0);
    painter.text_centered(initials, r, font_sz, fg, FontKind::Bold);

    if let Some(st) = status {
        let dot_c = match st {
            "online" | "ok" | "active" => theme.palette.success,
            "away" | "warn" => theme.palette.warning,
            "busy" | "dnd" | "danger" => theme.palette.danger,
            _ => theme.palette.text_muted,
        };
        let d = (side * 0.28).clamp(8.0, 12.0);
        let dr = Rect::new(r.right() - d, r.bottom() - d, d, d);
        painter
            .quad(dr)
            .fill(dot_c)
            .border(1.5, theme.surface_high())
            .radius(d * 0.5)
            .draw();
    }
}

/// Hit-tests horizontal `menu_bar` items and returns the clicked menu label.
pub fn menu_bar_hit_test(rect: Rect, items: &[String], pos: Point) -> Option<String> {
    if !rect.contains(pos) {
        return None;
    }
    let mut x = rect.x + 6.0;
    for label in items {
        let w = (label.len() as f32 * 7.5 + 18.0).max(40.0);
        let ir = Rect::new(x, rect.y + 3.0, w, (rect.height - 6.0).max(18.0));
        if ir.contains(pos) {
            return Some(label.clone());
        }
        x += w + 2.0;
    }
    None
}

/// Draws a native desktop horizontal `menu_bar`.
pub fn draw_menu_bar(
    painter: &mut Painter<'_>,
    rect: Rect,
    items: &[String],
    active: Option<&str>,
    cursor: Point,
    theme: &Theme,
) {
    let p = &theme.palette;
    painter.fill_rounded(rect, 0.0, theme.surface_low());
    painter.fill_rounded(
        Rect::new(rect.x, rect.bottom() - 1.0, rect.width, 1.0),
        0.0,
        p.border_subtle,
    );

    let mut x = rect.x + 6.0;
    for label in items {
        let w = (label.len() as f32 * 7.5 + 18.0).max(40.0);
        let ir = Rect::new(x, rect.y + 3.0, w, (rect.height - 6.0).max(18.0));
        let is_active = active == Some(label.as_str());
        if is_active || ir.contains(cursor) {
            painter
                .quad(ir)
                .fill(if is_active { theme.primary_container() } else { p.bg_hover })
                .radius(theme.radius.sm)
                .draw();
        }
        painter.text_centered(
            label,
            ir,
            12.0,
            if is_active { theme.on_primary_container() } else { p.text_primary },
            FontKind::Regular,
        );
        x += w + 2.0;
    }
}

// ============================================================================
// Standard Studio Button (`Primary` / `Tonal` / `Outline` / `Ghost` / `Danger`)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ButtonVariant {
    Primary,
    #[default]
    Tonal,
    Outline,
    Ghost,
    Danger,
}

/// Draws a uniform studio button with optional leading vector icon.
#[allow(clippy::too_many_arguments)]
pub fn draw_button(
    painter: &mut Painter<'_>,
    rect: Rect,
    label: &str,
    icon: Option<&str>,
    variant: ButtonVariant,
    hovered: bool,
    pressed: bool,
    disabled: bool,
    theme: &Theme,
) {
    let p = &theme.palette;
    let alpha = if disabled { 0.45 } else { 1.0 };
    let (bg, border, fg) = match variant {
        ButtonVariant::Primary => (
            if pressed {
                p.accent.lerp(Color::BLACK, 0.08)
            } else if hovered {
                p.accent_hover
            } else {
                p.accent
            },
            Color::TRANSPARENT,
            p.on_accent,
        ),
        ButtonVariant::Tonal => (
            if pressed {
                p.bg_active
            } else if hovered {
                p.bg_hover
            } else {
                theme.surface_high()
            },
            p.border_subtle,
            p.text_primary,
        ),
        ButtonVariant::Outline => (
            if pressed {
                p.bg_active
            } else if hovered {
                p.bg_hover.with_alpha(0.6)
            } else {
                Color::TRANSPARENT
            },
            if hovered || pressed {
                p.border_strong
            } else {
                p.border_subtle
            },
            p.text_primary,
        ),
        ButtonVariant::Ghost => (
            if pressed {
                p.bg_active
            } else if hovered {
                p.bg_hover
            } else {
                Color::TRANSPARENT
            },
            Color::TRANSPARENT,
            if hovered || pressed {
                p.text_primary
            } else {
                p.text_secondary
            },
        ),
        ButtonVariant::Danger => (
            if pressed {
                p.danger.lerp(Color::BLACK, 0.08)
            } else if hovered {
                p.danger_hover
            } else {
                p.danger
            },
            Color::TRANSPARENT,
            Color::WHITE,
        ),
    };

    let mut q = painter
        .quad(rect)
        .fill(bg.mul_alpha(alpha))
        .radius(theme.radius.sm);
    if border.a > 0.001 {
        q = q.border(1.0, border.mul_alpha(alpha));
    }
    q.draw();

    let font_size = 11.8;
    let font_kind = if matches!(variant, ButtonVariant::Primary | ButtonVariant::Danger) {
        FontKind::Bold
    } else {
        FontKind::Regular
    };
    if let Some(ic) = icon {
        if label.is_empty() {
            draw_named_icon(painter, ic, rect.center(), fg.mul_alpha(alpha));
        } else {
            let tw = painter.measure_text(label, font_size, font_kind);
            let total_w = 16.0 + 6.0 + tw;
            let start_x = rect.center().x - total_w * 0.5;
            draw_named_icon(
                painter,
                ic,
                Point::new(start_x + 8.0, rect.center().y),
                fg.mul_alpha(alpha),
            );
            painter.text_left_center(
                label,
                Rect::new(start_x + 22.0, rect.y, tw + 4.0, rect.height),
                font_size,
                fg.mul_alpha(alpha),
                font_kind,
            );
        }
    } else {
        painter.text_centered(label, rect, font_size, fg.mul_alpha(alpha), font_kind);
    }
}

// ============================================================================
// Segmented Pill Selector (`Vert | Edge | Face`, `STUDIO | SKY | SUNSET`)
// ============================================================================

/// Returns the clicked segment index inside a `draw_segmented` pill row.
pub fn segmented_hit_test(rect: Rect, count: usize, pos: Point) -> Option<usize> {
    if count == 0 || !rect.contains(pos) {
        return None;
    }
    let inner = rect.inset(2.0);
    if inner.width <= 0.0 {
        return None;
    }
    let seg_w = inner.width / count as f32;
    let idx = ((pos.x - inner.x) / seg_w).floor() as isize;
    if idx >= 0 && (idx as usize) < count {
        Some(idx as usize)
    } else {
        None
    }
}

/// Renders a single-row pill segmented control for multi-choice selection.
pub fn draw_segmented(
    painter: &mut Painter<'_>,
    rect: Rect,
    labels: &[&str],
    active_index: usize,
    cursor: Point,
    theme: &Theme,
    alpha: f32,
) {
    if labels.is_empty() {
        return;
    }
    let p = &theme.palette;
    painter
        .quad(rect)
        .fill(p.bg_base.mul_alpha(alpha))
        .border(1.0, p.border_subtle.mul_alpha(alpha))
        .radius(theme.radius.sm + 2.0)
        .draw();

    let inner = rect.inset(2.0);
    let seg_w = inner.width / labels.len() as f32;
    for (i, label) in labels.iter().enumerate() {
        let sr = Rect::new(inner.x + i as f32 * seg_w, inner.y, seg_w, inner.height);
        let is_active = i == active_index;
        let is_hov = sr.contains(cursor);
        if is_active {
            painter
                .quad(sr)
                .fill(p.accent.with_alpha(0.22 * alpha))
                .border(1.0, p.accent.with_alpha(0.65 * alpha))
                .radius(theme.radius.sm)
                .draw();
        } else if is_hov {
            painter.fill_rounded(sr, theme.radius.sm, p.bg_hover.with_alpha(0.75 * alpha));
        }
        painter.text_centered(
            label,
            sr,
            11.2,
            (if is_active {
                p.text_primary
            } else if is_hov {
                p.text_primary
            } else {
                p.text_secondary
            })
            .mul_alpha(alpha),
            if is_active {
                FontKind::Bold
            } else {
                FontKind::Regular
            },
        );
    }
}

// ============================================================================
// Scroll Area State & Draggable Scrollbar
// ============================================================================

#[derive(Debug, Clone, Default)]
pub struct ScrollAreaState {
    pub offset: f32,
    pub content_height: f32,
    pub viewport_height: f32,
    pub dragging_thumb: bool,
    pub drag_grab_y: f32,
}

impl ScrollAreaState {
    pub fn new(content_height: f32, viewport_height: f32) -> Self {
        let mut s = Self {
            offset: 0.0,
            content_height,
            viewport_height,
            dragging_thumb: false,
            drag_grab_y: 0.0,
        };
        s.clamp();
        s
    }

    pub fn max_offset(&self) -> f32 {
        (self.content_height - self.viewport_height).max(0.0)
    }

    pub fn needs_scrollbar(&self) -> bool {
        self.content_height > self.viewport_height + 0.5
    }

    pub fn clamp(&mut self) {
        self.offset = self.offset.clamp(0.0, self.max_offset());
    }

    pub fn set_metrics(&mut self, content_height: f32, viewport_height: f32) {
        self.content_height = content_height.max(0.0);
        self.viewport_height = viewport_height.max(0.0);
        self.clamp();
    }

    /// Applies a mouse wheel delta (positive `delta_y` scrolls up, negative scrolls down).
    pub fn on_wheel(&mut self, delta_y: f32, step_px: f32) -> bool {
        let prev = self.offset;
        self.offset = (self.offset - delta_y * step_px).clamp(0.0, self.max_offset());
        (self.offset - prev).abs() > 1e-4
    }

    /// Computes the vertical scrollbar thumb rectangle inside `track_rect`, if scrollable.
    pub fn thumb_rect(&self, track_rect: Rect) -> Option<Rect> {
        if !self.needs_scrollbar() || track_rect.height <= 4.0 {
            return None;
        }
        let ratio = (self.viewport_height / self.content_height.max(1.0)).clamp(0.08, 1.0);
        let thumb_h = (track_rect.height * ratio).clamp(24.0, track_rect.height);
        let travel = (track_rect.height - thumb_h).max(0.0);
        let t = if self.max_offset() > 0.0 {
            (self.offset / self.max_offset()).clamp(0.0, 1.0)
        } else {
            0.0
        };
        Some(Rect::new(
            track_rect.x + 1.0,
            track_rect.y + travel * t,
            (track_rect.width - 2.0).max(4.0),
            thumb_h,
        ))
    }

    /// Begins thumb drag or page-jumps along `track_rect` on pointer down.
    pub fn begin_drag(&mut self, track_rect: Rect, pos: Point) -> bool {
        let Some(thumb) = self.thumb_rect(track_rect) else {
            return false;
        };
        if thumb.contains(pos) {
            self.dragging_thumb = true;
            self.drag_grab_y = pos.y - thumb.y;
            return true;
        }
        if track_rect.contains(pos) {
            let travel = (track_rect.height - thumb.height).max(1.0);
            let target_y = (pos.y - track_rect.y - thumb.height * 0.5).clamp(0.0, travel);
            self.offset = (target_y / travel) * self.max_offset();
            self.dragging_thumb = true;
            self.drag_grab_y = thumb.height * 0.5;
            return true;
        }
        false
    }

    /// Updates scroll offset while dragging the scrollbar thumb.
    pub fn update_drag(&mut self, track_rect: Rect, pos: Point) -> bool {
        if !self.dragging_thumb {
            return false;
        }
        let Some(thumb) = self.thumb_rect(track_rect) else {
            return false;
        };
        let travel = (track_rect.height - thumb.height).max(1.0);
        let y = (pos.y - track_rect.y - self.drag_grab_y).clamp(0.0, travel);
        let prev = self.offset;
        self.offset = (y / travel) * self.max_offset();
        (self.offset - prev).abs() > 1e-4
    }

    pub fn end_drag(&mut self) {
        self.dragging_thumb = false;
    }
}

/// Renders a subtle pill scrollbar track + draggable thumb.
pub fn draw_scrollbar(
    painter: &mut Painter<'_>,
    track_rect: Rect,
    state: &ScrollAreaState,
    cursor: Point,
    theme: &Theme,
    alpha: f32,
) {
    let Some(thumb) = state.thumb_rect(track_rect) else {
        return;
    };
    let p = &theme.palette;
    let active = state.dragging_thumb || thumb.contains(cursor);
    let track_r = track_rect.width * 0.5;
    painter.fill_rounded(track_rect, track_r, p.bg_base.with_alpha(0.35 * alpha));
    let thumb_col = if state.dragging_thumb {
        p.accent.with_alpha(0.85 * alpha)
    } else if active {
        p.text_muted.with_alpha(0.85 * alpha)
    } else {
        p.text_muted.with_alpha(0.45 * alpha)
    };
    painter.fill_rounded(thumb, thumb.width * 0.5, thumb_col);
}

// ============================================================================
// Immediate-mode Spring Animation States (`Button`, `Segmented`, `Accordion`)
// ============================================================================

/// Spring animation state for immediate-mode `draw_button_animated`.
#[derive(Debug, Clone)]
pub struct ButtonAnimState {
    pub hover: Spring,
    pub press: Spring,
}

impl Default for ButtonAnimState {
    fn default() -> Self {
        Self::new()
    }
}

impl ButtonAnimState {
    pub fn new() -> Self {
        Self {
            hover: Spring::new(0.0, SpringConfig::new(380.0, 30.0, 1.0)),
            press: Spring::new(0.0, SpringConfig::new(520.0, 34.0, 1.0)),
        }
    }

    pub fn step(&mut self, hovered: bool, pressed: bool, dt: f32) -> bool {
        self.hover.set_target(if hovered { 1.0 } else { 0.0 });
        self.press.set_target(if pressed { 1.0 } else { 0.0 });
        let m1 = self.hover.step(dt);
        let m2 = self.press.step(dt);
        m1 || m2
    }

    #[inline]
    pub fn hover_t(&self) -> f32 {
        self.hover.value.clamp(0.0, 1.0)
    }

    #[inline]
    pub fn press_t(&self) -> f32 {
        self.press.value.clamp(0.0, 1.0)
    }
}

/// Draws a spring-animated studio button interpolating hover/press smoothly.
#[allow(clippy::too_many_arguments)]
pub fn draw_button_animated(
    painter: &mut Painter<'_>,
    rect: Rect,
    label: &str,
    icon: Option<&str>,
    variant: ButtonVariant,
    hover_t: f32,
    press_t: f32,
    disabled: bool,
    theme: &Theme,
) {
    let p = &theme.palette;
    let alpha = if disabled { 0.45 } else { 1.0 };
    let ht = hover_t.clamp(0.0, 1.0);
    let pt = press_t.clamp(0.0, 1.0);

    let (bg, border, fg) = match variant {
        ButtonVariant::Primary => (
            p.accent
                .lerp(p.accent_hover, ht)
                .lerp(p.accent.lerp(Color::BLACK, 0.10), pt),
            Color::TRANSPARENT,
            p.on_accent,
        ),
        ButtonVariant::Tonal => (
            theme
                .surface_high()
                .lerp(p.bg_hover, ht)
                .lerp(p.bg_active, pt),
            p.border_subtle.lerp(p.border_strong, (ht + pt).min(1.0) * 0.6),
            p.text_primary,
        ),
        ButtonVariant::Outline => (
            Color::TRANSPARENT
                .lerp(p.bg_hover.with_alpha(0.6), ht)
                .lerp(p.bg_active, pt),
            p.border_subtle.lerp(p.border_strong, (ht + pt).min(1.0)),
            p.text_primary,
        ),
        ButtonVariant::Ghost => (
            Color::TRANSPARENT
                .lerp(p.bg_hover, ht)
                .lerp(p.bg_active, pt),
            Color::TRANSPARENT,
            p.text_secondary.lerp(p.text_primary, (ht + pt).min(1.0)),
        ),
        ButtonVariant::Danger => (
            p.danger
                .lerp(p.danger_hover, ht)
                .lerp(p.danger.lerp(Color::BLACK, 0.10), pt),
            Color::TRANSPARENT,
            Color::WHITE,
        ),
    };

    let draw_rect = if !theme.reduced_motion && pt > 0.001 {
        rect.inset(pt * 1.2)
    } else {
        rect
    };

    let mut q = painter
        .quad(draw_rect)
        .fill(bg.mul_alpha(alpha))
        .radius(theme.radius.sm);
    if border.a > 0.001 {
        q = q.border(1.0, border.mul_alpha(alpha));
    }
    q.draw();

    let font_size = 11.8;
    let font_kind = if matches!(variant, ButtonVariant::Primary | ButtonVariant::Danger) {
        FontKind::Bold
    } else {
        FontKind::Regular
    };
    if let Some(ic) = icon {
        if label.is_empty() {
            draw_named_icon(painter, ic, draw_rect.center(), fg.mul_alpha(alpha));
        } else {
            let tw = painter.measure_text(label, font_size, font_kind);
            let total_w = 16.0 + 6.0 + tw;
            let start_x = draw_rect.center().x - total_w * 0.5;
            draw_named_icon(
                painter,
                ic,
                Point::new(start_x + 8.0, draw_rect.center().y),
                fg.mul_alpha(alpha),
            );
            painter.text_left_center(
                label,
                Rect::new(start_x + 22.0, draw_rect.y, tw + 4.0, draw_rect.height),
                font_size,
                fg.mul_alpha(alpha),
                font_kind,
            );
        }
    } else {
        painter.text_centered(label, draw_rect, font_size, fg.mul_alpha(alpha), font_kind);
    }
}

/// Spring animation state for sliding capsule inside `draw_segmented_animated`.
#[derive(Debug, Clone)]
pub struct SegmentedAnimState {
    pub left: Spring,
    pub right: Spring,
    pub init: bool,
}

impl Default for SegmentedAnimState {
    fn default() -> Self {
        Self::new()
    }
}

impl SegmentedAnimState {
    pub fn new() -> Self {
        Self {
            left: Spring::new(0.0, SpringConfig::new(420.0, 28.0, 1.0)),
            right: Spring::new(0.0, SpringConfig::new(340.0, 26.0, 1.0)),
            init: false,
        }
    }

    pub fn step(&mut self, rect: Rect, count: usize, active_index: usize, dt: f32) -> bool {
        if count == 0 {
            return false;
        }
        let inner = rect.inset(2.0);
        let seg_w = inner.width.max(0.0) / count as f32;
        let idx = active_index.min(count - 1);
        let target_l = inner.x + idx as f32 * seg_w;
        let target_r = target_l + seg_w;
        if !self.init {
            self.left.snap(target_l);
            self.right.snap(target_r);
            self.init = true;
            return false;
        }
        // Leading edge moves faster for organic elastic stretch.
        if target_l > self.left.value {
            self.right.config = SpringConfig::new(460.0, 30.0, 1.0);
            self.left.config = SpringConfig::new(300.0, 25.0, 1.0);
        } else {
            self.left.config = SpringConfig::new(460.0, 30.0, 1.0);
            self.right.config = SpringConfig::new(300.0, 25.0, 1.0);
        }
        self.left.set_target(target_l);
        self.right.set_target(target_r);
        let m1 = self.left.step(dt);
        let m2 = self.right.step(dt);
        m1 || m2
    }

    #[inline]
    pub fn span(&self) -> Option<(f32, f32)> {
        self.init.then_some((self.left.value, self.right.value))
    }
}

/// Renders a pill segmented control with a single spring-sliding active capsule.
#[allow(clippy::too_many_arguments)]
pub fn draw_segmented_animated(
    painter: &mut Painter<'_>,
    rect: Rect,
    labels: &[&str],
    active_index: usize,
    indicator: Option<(f32, f32)>,
    cursor: Point,
    theme: &Theme,
    alpha: f32,
) {
    if labels.is_empty() {
        return;
    }
    let p = &theme.palette;
    painter
        .quad(rect)
        .fill(p.bg_base.mul_alpha(alpha))
        .border(1.0, p.border_subtle.mul_alpha(alpha))
        .radius(theme.radius.sm + 2.0)
        .draw();

    let inner = rect.inset(2.0);
    let seg_w = inner.width / labels.len() as f32;
    let idx = active_index.min(labels.len() - 1);
    let (ind_l, ind_r) = indicator.unwrap_or((inner.x + idx as f32 * seg_w, inner.x + (idx + 1) as f32 * seg_w));
    let capsule = Rect::new(ind_l, inner.y, (ind_r - ind_l).max(8.0), inner.height);

    // Subtle hover background for non-active items behind the sliding capsule
    for i in 0..labels.len() {
        if i == active_index {
            continue;
        }
        let sr = Rect::new(inner.x + i as f32 * seg_w, inner.y, seg_w, inner.height);
        if sr.contains(cursor) {
            painter.fill_rounded(sr, theme.radius.sm, p.bg_hover.with_alpha(0.75 * alpha));
        }
    }

    painter
        .quad(capsule)
        .fill(p.accent.with_alpha(0.22 * alpha))
        .border(1.0, p.accent.with_alpha(0.65 * alpha))
        .radius(theme.radius.sm)
        .draw();

    for (i, label) in labels.iter().enumerate() {
        let sr = Rect::new(inner.x + i as f32 * seg_w, inner.y, seg_w, inner.height);
        let is_active = i == active_index;
        let is_hov = sr.contains(cursor);
        painter.text_centered(
            label,
            sr,
            11.2,
            (if is_active || is_hov {
                p.text_primary
            } else {
                p.text_secondary
            })
            .mul_alpha(alpha),
            if is_active {
                FontKind::Bold
            } else {
                FontKind::Regular
            },
        );
    }
}

/// Spring animation state for immediate-mode `draw_accordion_frame_animated`.
#[derive(Debug, Clone)]
pub struct AccordionAnimState {
    pub expand_t: Spring,
    pub hover_t: Spring,
    pub init: bool,
}

impl AccordionAnimState {
    pub fn new(expanded: bool) -> Self {
        let v = if expanded { 1.0 } else { 0.0 };
        Self {
            expand_t: Spring::new(v, SpringConfig::new(320.0, 28.0, 1.0)),
            hover_t: Spring::new(0.0, SpringConfig::new(380.0, 30.0, 1.0)),
            init: true,
        }
    }

    pub fn step(&mut self, expanded: bool, hovered: bool, dt: f32) -> bool {
        let te = if expanded { 1.0 } else { 0.0 };
        let th = if hovered { 1.0 } else { 0.0 };
        if !self.init {
            self.expand_t.snap(te);
            self.hover_t.snap(th);
            self.init = true;
            return false;
        }
        self.expand_t.set_target(te);
        self.hover_t.set_target(th);
        let m1 = self.expand_t.step(dt);
        let m2 = self.hover_t.step(dt);
        m1 || m2
    }

    #[inline]
    pub fn expand_t(&self) -> f32 {
        self.expand_t.value.clamp(0.0, 1.0)
    }

    #[inline]
    pub fn hover_t(&self) -> f32 {
        self.hover_t.value.clamp(0.0, 1.0)
    }

    #[inline]
    pub fn animated_height(&self, content_h: f32) -> f32 {
        ACCORDION_HEADER_H + content_h.max(0.0) * self.expand_t()
    }
}

/// Draws a spring-animated collapsible accordion card frame.
#[allow(clippy::too_many_arguments)]
pub fn draw_accordion_frame_animated(
    painter: &mut Painter<'_>,
    rect: Rect,
    title: &str,
    subtitle: Option<&str>,
    icon: Option<&str>,
    expand_t: f32,
    hover_t: f32,
    theme: &Theme,
) {
    let p = &theme.palette;
    let et = expand_t.clamp(0.0, 1.0);
    let ht = hover_t.clamp(0.0, 1.0);

    painter
        .quad(rect)
        .fill(theme.surface_high())
        .border(1.0, p.border_subtle.lerp(p.border_strong, ht * 0.45))
        .radius(theme.radius.md)
        .draw();

    let hdr = Rect::new(rect.x, rect.y, rect.width, ACCORDION_HEADER_H.min(rect.height));
    if ht > 0.005 {
        painter
            .quad(hdr)
            .fill(p.bg_hover.with_alpha(p.bg_hover.a * ht))
            .radius(if et > 0.05 {
                CornerRadius::new(theme.radius.md, theme.radius.md, 0.0, 0.0)
            } else {
                CornerRadius::all(theme.radius.md)
            })
            .draw();
    }

    let mut x = hdr.x + 14.0;
    if let Some(ic) = icon {
        draw_named_icon(painter, ic, Point::new(x + 7.5, hdr.center().y), p.accent);
        x += 23.0;
    }
    if let Some(sub) = subtitle {
        painter.text_left_center(
            title,
            Rect::new(x, hdr.y + 4.0, (hdr.width - (x - hdr.x) - 34.0).max(20.0), 18.0),
            13.0,
            p.text_primary,
            FontKind::Bold,
        );
        painter.text_left_center(
            sub,
            Rect::new(x, hdr.y + 21.0, (hdr.width - (x - hdr.x) - 34.0).max(20.0), 16.0),
            11.0,
            p.text_secondary,
            FontKind::Regular,
        );
    } else {
        painter.text_left_center(
            title,
            Rect::new(x, hdr.y, (hdr.width - (x - hdr.x) - 34.0).max(20.0), hdr.height),
            13.0,
            p.text_primary,
            FontKind::Bold,
        );
    }

    draw_named_icon(
        painter,
        if et >= 0.5 { "chevron_down" } else { "chevron_right" },
        Point::new(hdr.right() - 19.0, hdr.center().y),
        p.text_muted.lerp(p.accent, et * 0.4),
    );

    if et > 0.01 && rect.height > ACCORDION_HEADER_H + 2.0 {
        painter.fill_rounded(
            Rect::new(rect.x + 12.0, rect.y + ACCORDION_HEADER_H, (rect.width - 24.0).max(0.0), 1.0),
            0.0,
            p.border_subtle.mul_alpha(et),
        );
    }
}

// ============================================================================
// Native MenuBar with Recursive Submenus, Checkmarks & Keyboard Navigation
// ============================================================================

pub const MENU_POPUP_ROW_H: f32 = 26.0;
pub const MENU_POPUP_SEP_H: f32 = 9.0;
pub const MENU_POPUP_MIN_W: f32 = 196.0;

#[derive(Debug, Clone)]
pub struct MenuBarMenu {
    pub label: String,
    pub items: Vec<MenuItem>,
}

impl MenuBarMenu {
    pub fn new(label: impl Into<String>, items: Vec<MenuItem>) -> Self {
        Self {
            label: label.into(),
            items,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct NativeMenuBarState {
    pub menus: Vec<MenuBarMenu>,
    /// Currently open top-level menu index.
    pub open_menu: Option<usize>,
    /// Highlighted/open index chain inside cascading popups.
    pub open_path: Vec<usize>,
}

impl NativeMenuBarState {
    pub fn new(menus: Vec<MenuBarMenu>) -> Self {
        Self {
            menus,
            open_menu: None,
            open_path: Vec::new(),
        }
    }

    pub fn close(&mut self) {
        self.open_menu = None;
        self.open_path.clear();
    }
}

fn menu_bar_top_item_rect(bar_rect: Rect, menus: &[MenuBarMenu], idx: usize) -> Rect {
    let mut x = bar_rect.x + 6.0;
    for (i, menu) in menus.iter().enumerate() {
        let w = (menu.label.chars().count() as f32 * 7.5 + 18.0).max(40.0);
        let ir = Rect::new(x, bar_rect.y + 3.0, w, (bar_rect.height - 6.0).max(18.0));
        if i == idx {
            return ir;
        }
        x += w + 2.0;
    }
    Rect::new(x, bar_rect.y + 3.0, 40.0, (bar_rect.height - 6.0).max(18.0))
}

fn popup_panel_size(items: &[MenuItem]) -> (f32, f32) {
    let mut w = MENU_POPUP_MIN_W;
    let mut h = 8.0;
    for it in items {
        if it.separator {
            h += MENU_POPUP_SEP_H;
        } else {
            let lbl_w = it.label.chars().count() as f32 * 7.1;
            let sc_w = it
                .shortcut
                .as_ref()
                .map(|s| s.chars().count() as f32 * 6.5 + 24.0)
                .unwrap_or(0.0);
            let sub_w = if it.children.is_empty() { 0.0 } else { 18.0 };
            w = w.max(54.0 + lbl_w + sc_w + sub_w);
            h += MENU_POPUP_ROW_H;
        }
    }
    (w, h)
}

fn popup_item_rect(panel: Rect, items: &[MenuItem], idx: usize) -> Rect {
    let mut y = panel.y + 4.0;
    for (i, it) in items.iter().enumerate() {
        let rh = if it.separator {
            MENU_POPUP_SEP_H
        } else {
            MENU_POPUP_ROW_H
        };
        if i == idx {
            return Rect::new(panel.x + 4.0, y, (panel.width - 8.0).max(8.0), rh);
        }
        y += rh;
    }
    Rect::new(panel.x + 4.0, y, (panel.width - 8.0).max(8.0), MENU_POPUP_ROW_H)
}

fn build_open_panels<'a>(
    bar_rect: Rect,
    state: &'a NativeMenuBarState,
) -> Vec<(Rect, &'a [MenuItem], Option<usize>)> {
    let Some(menu_idx) = state.open_menu else {
        return Vec::new();
    };
    let Some(menu) = state.menus.get(menu_idx) else {
        return Vec::new();
    };
    let anchor = menu_bar_top_item_rect(bar_rect, &state.menus, menu_idx);
    let (pw, ph) = popup_panel_size(&menu.items);
    let mut panels = Vec::new();
    let mut cur_rect = Rect::new(anchor.x, bar_rect.bottom() + 2.0, pw, ph);
    let mut cur_items: &'a [MenuItem] = &menu.items;

    for depth in 0..=state.open_path.len() {
        let active_idx = state.open_path.get(depth).copied();
        panels.push((cur_rect, cur_items, active_idx));
        let Some(sel) = active_idx else {
            break;
        };
        let Some(item) = cur_items.get(sel) else {
            break;
        };
        if item.children.is_empty() {
            break;
        }
        let ir = popup_item_rect(cur_rect, cur_items, sel);
        let (cw, ch) = popup_panel_size(&item.children);
        cur_rect = Rect::new(cur_rect.right() - 2.0, ir.y - 4.0, cw, ch);
        cur_items = &item.children;
    }
    panels
}

fn items_at_depth<'a>(state: &'a NativeMenuBarState, depth: usize) -> Option<&'a [MenuItem]> {
    let mut items = &state.menus.get(state.open_menu?)?.items[..];
    for d in 0..depth {
        let idx = *state.open_path.get(d)?;
        let next = &items.get(idx)?.children;
        if next.is_empty() {
            return None;
        }
        items = next;
    }
    Some(items)
}

fn next_selectable_item(items: &[MenuItem], start: Option<usize>, dir: isize) -> Option<usize> {
    if items.is_empty() {
        return None;
    }
    let len = items.len() as isize;
    let mut idx = match start {
        Some(i) => i as isize + dir,
        None => {
            if dir >= 0 {
                0
            } else {
                len - 1
            }
        }
    };
    for _ in 0..items.len() {
        idx = idx.rem_euclid(len);
        let it = &items[idx as usize];
        if !it.separator && !it.disabled {
            return Some(idx as usize);
        }
        idx += dir;
    }
    None
}

/// Renders a desktop `NativeMenuBarState` along with any open cascading submenu popups,
/// checkmarks, shortcut labels, and disabled/separator styling.
pub fn draw_menu_bar_popup(
    painter: &mut Painter<'_>,
    bar_rect: Rect,
    state: &NativeMenuBarState,
    cursor: Point,
    theme: &Theme,
) {
    let p = &theme.palette;
    painter.fill_rounded(bar_rect, 0.0, theme.surface_low());
    painter.fill_rounded(
        Rect::new(bar_rect.x, bar_rect.bottom() - 1.0, bar_rect.width, 1.0),
        0.0,
        p.border_subtle,
    );

    for (i, menu) in state.menus.iter().enumerate() {
        let ir = menu_bar_top_item_rect(bar_rect, &state.menus, i);
        let is_active = state.open_menu == Some(i);
        if is_active || ir.contains(cursor) {
            painter
                .quad(ir)
                .fill(if is_active {
                    theme.primary_container()
                } else {
                    p.bg_hover
                })
                .radius(theme.radius.sm)
                .draw();
        }
        painter.text_centered(
            &menu.label,
            ir,
            12.0,
            if is_active {
                theme.on_primary_container()
            } else {
                p.text_primary
            },
            FontKind::Regular,
        );
    }

    for (panel_rect, items, active_idx) in build_open_panels(bar_rect, state) {
        painter.shadow(
            panel_rect,
            CornerRadius::all(theme.radius.md),
            Shadow::new(
                Point::new(0.0, 6.0),
                18.0,
                0.0,
                Color::rgba(0.0, 0.0, 0.0, if theme.is_dark { 0.42 } else { 0.16 }),
            ),
        );
        painter
            .quad(panel_rect)
            .fill(p.bg_elevated)
            .border(1.0, p.border_subtle)
            .radius(theme.radius.md)
            .draw();

        for (i, it) in items.iter().enumerate() {
            let rr = popup_item_rect(panel_rect, items, i);
            if it.separator {
                let sy = rr.center().y;
                painter.fill_rounded(
                    Rect::new(panel_rect.x + 10.0, sy, (panel_rect.width - 20.0).max(0.0), 1.0),
                    0.0,
                    p.border_subtle,
                );
                continue;
            }
            let is_hl = !it.disabled && (active_idx == Some(i) || rr.contains(cursor));
            if is_hl {
                painter.fill_rounded(
                    rr,
                    theme.radius.sm,
                    if it.danger {
                        p.danger.with_alpha(0.16)
                    } else {
                        p.accent.with_alpha(0.16)
                    },
                );
            }
            let alpha = if it.disabled { 0.45 } else { 1.0 };
            let fg = if it.danger {
                p.danger
            } else if is_hl {
                p.text_primary
            } else {
                p.text_primary
            }
            .mul_alpha(alpha);

            if it.checked == Some(true) {
                draw_named_icon(
                    painter,
                    "check",
                    Point::new(rr.x + 13.0, rr.center().y),
                    p.accent.mul_alpha(alpha),
                );
            } else if let Some(ic) = &it.icon {
                draw_named_icon(
                    painter,
                    ic,
                    Point::new(rr.x + 13.0, rr.center().y),
                    p.text_secondary.mul_alpha(alpha),
                );
            }

            painter.text_left_center(
                &it.label,
                Rect::new(rr.x + 28.0, rr.y, (rr.width - 54.0).max(16.0), rr.height),
                12.0,
                fg,
                FontKind::Regular,
            );

            if !it.children.is_empty() {
                draw_named_icon(
                    painter,
                    "chevron_right",
                    Point::new(rr.right() - 12.0, rr.center().y),
                    p.text_muted.mul_alpha(alpha),
                );
            } else if let Some(sc) = &it.shortcut {
                painter.text_right_center(
                    sc,
                    Rect::new(rr.x + 28.0, rr.y, (rr.width - 36.0).max(16.0), rr.height),
                    10.8,
                    p.text_muted.mul_alpha(alpha),
                    FontKind::Mono,
                );
            }
        }
    }
}

/// Updates hover-driven menu bar switching and submenu opening. Returns `true` if state changed.
pub fn menu_bar_on_pointer_move(
    bar_rect: Rect,
    state: &mut NativeMenuBarState,
    pos: Point,
) -> bool {
    let Some(_) = state.open_menu else {
        return false;
    };
    if bar_rect.contains(pos) {
        for i in 0..state.menus.len() {
            if menu_bar_top_item_rect(bar_rect, &state.menus, i).contains(pos) {
                if state.open_menu != Some(i) {
                    state.open_menu = Some(i);
                    state.open_path.clear();
                    return true;
                }
                return false;
            }
        }
    }
    let panels = build_open_panels(bar_rect, state);
    for (depth, (panel_rect, items, _)) in panels.iter().enumerate().rev() {
        if panel_rect.contains(pos) {
            for (i, it) in items.iter().enumerate() {
                if it.separator || it.disabled {
                    continue;
                }
                if popup_item_rect(*panel_rect, items, i).contains(pos) {
                    let mut next_path = state.open_path.iter().copied().take(depth).collect::<Vec<_>>();
                    next_path.push(i);
                    if state.open_path != next_path {
                        state.open_path = next_path;
                        return true;
                    }
                    return false;
                }
            }
            return false;
        }
    }
    false
}

/// Handles a click on the menu bar or any open submenu popup.
/// Returns `Some(action_value)` when a leaf action item is clicked.
pub fn menu_bar_on_click(
    bar_rect: Rect,
    state: &mut NativeMenuBarState,
    pos: Point,
) -> Option<String> {
    if bar_rect.contains(pos) {
        for i in 0..state.menus.len() {
            if menu_bar_top_item_rect(bar_rect, &state.menus, i).contains(pos) {
                if state.open_menu == Some(i) {
                    state.close();
                } else {
                    state.open_menu = Some(i);
                    state.open_path.clear();
                }
                return None;
            }
        }
    }

    if state.open_menu.is_some() {
        let mut clicked_action: Option<String> = None;
        let mut new_path: Option<Vec<usize>> = None;
        let mut hit_panel = false;
        {
            let panels = build_open_panels(bar_rect, state);
            for (depth, (panel_rect, items, _)) in panels.iter().enumerate().rev() {
                if panel_rect.contains(pos) {
                    hit_panel = true;
                    for (i, it) in items.iter().enumerate() {
                        if it.separator || it.disabled {
                            continue;
                        }
                        if popup_item_rect(*panel_rect, items, i).contains(pos) {
                            if it.children.is_empty() {
                                clicked_action = Some(it.value.clone());
                            } else {
                                let mut path =
                                    state.open_path.iter().copied().take(depth).collect::<Vec<_>>();
                                path.push(i);
                                new_path = Some(path);
                            }
                            break;
                        }
                    }
                    break;
                }
            }
        }
        if let Some(val) = clicked_action {
            state.close();
            return Some(val);
        }
        if let Some(path) = new_path {
            state.open_path = path;
            return None;
        }
        if !hit_panel {
            state.close();
        }
    }
    None
}

/// Handles keyboard navigation inside an open `NativeMenuBarState`.
/// Returns `Some(action_value)` when Enter/Space activates a leaf item.
pub fn menu_bar_on_key(state: &mut NativeMenuBarState, key: &Key) -> Option<String> {
    let menu_idx = state.open_menu?;
    if state.menus.is_empty() {
        return None;
    }
    let depth = if state.open_path.is_empty() {
        0
    } else {
        state.open_path.len() - 1
    };

    match key {
        Key::Escape => {
            if state.open_path.len() > 1 {
                state.open_path.pop();
            } else {
                state.close();
            }
            None
        }
        Key::ArrowDown => {
            let items = items_at_depth(state, depth)?;
            let cur = state.open_path.get(depth).copied();
            if let Some(next) = next_selectable_item(items, cur, 1) {
                if state.open_path.len() <= depth {
                    state.open_path.push(next);
                } else {
                    state.open_path[depth] = next;
                }
            }
            None
        }
        Key::ArrowUp => {
            let items = items_at_depth(state, depth)?;
            let cur = state.open_path.get(depth).copied();
            if let Some(next) = next_selectable_item(items, cur, -1) {
                if state.open_path.len() <= depth {
                    state.open_path.push(next);
                } else {
                    state.open_path[depth] = next;
                }
            }
            None
        }
        Key::ArrowRight => {
            let has_sub = items_at_depth(state, depth)
                .and_then(|items| state.open_path.get(depth).and_then(|&i| items.get(i)))
                .filter(|it| !it.disabled && !it.children.is_empty())
                .and_then(|it| next_selectable_item(&it.children, None, 1));
            if let Some(first_child) = has_sub {
                state.open_path.push(first_child);
            } else {
                let next_menu = (menu_idx + 1) % state.menus.len();
                state.open_menu = Some(next_menu);
                state.open_path.clear();
                if let Some(first) = next_selectable_item(&state.menus[next_menu].items, None, 1) {
                    state.open_path.push(first);
                }
            }
            None
        }
        Key::ArrowLeft => {
            if state.open_path.len() > 1 {
                state.open_path.pop();
            } else {
                let prev_menu = (menu_idx + state.menus.len() - 1) % state.menus.len();
                state.open_menu = Some(prev_menu);
                state.open_path.clear();
                if let Some(first) = next_selectable_item(&state.menus[prev_menu].items, None, 1) {
                    state.open_path.push(first);
                }
            }
            None
        }
        Key::Enter | Key::Space => {
            let items = items_at_depth(state, depth)?;
            let sel = *state.open_path.get(depth)?;
            let item = items.get(sel)?;
            if item.disabled || item.separator {
                return None;
            }
            if !item.children.is_empty() {
                if let Some(first_child) = next_selectable_item(&item.children, None, 1) {
                    state.open_path.push(first_child);
                }
                None
            } else {
                let val = item.value.clone();
                state.close();
                Some(val)
            }
        }
        _ => None,
    }
}
