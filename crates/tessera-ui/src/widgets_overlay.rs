//! Stateless layout, hit-testing, and drawing helpers for Batch B panels,
//! overlays, menus, and navigation widgets:
//! `tooltip`/`hover_card`, `alert_dialog`, `notification_stack`, `split_dropdown_panel`,
//! `drawer_panel`/`collapsible_panel`, `floating_panel`, `radial_menu`/`pie_menu`,
//! `drop_zone`, `path_bar`, `pagination`, and `wizard_steps`.

use std::f32::consts::TAU;

use tessera_core::{Border, Color, Point, Rect, Shadow, Size};
use tessera_render::{FontKind, Painter};
use tessera_theme::Theme;

use crate::icons::draw_named_icon;
use crate::tree::{
    AlertDialogState, DrawerPanelState, DropZoneState, FloatingPanelState, NotificationStackState,
    PaginationState, PathBarState, RadialMenuState, SplitDropdownPanelState, TooltipCardState,
    WizardStepsState,
};
use crate::widgets_ext::draw_kbd_pill;

// ============================================================================
// 8. tooltip / hover_card
// ============================================================================

pub fn draw_tooltip_card(
    painter: &mut Painter<'_>,
    anchor_rect: Rect,
    viewport: Size,
    state: &TooltipCardState,
    progress: f32,
    theme: &Theme,
) {
    let a = progress.clamp(0.0, 1.0);
    if a <= 0.02 || !state.open {
        return;
    }
    let p = &theme.palette;
    let w = 240.0f32;
    let h = if state.description.is_some() { 64.0 } else { 36.0 };
    let (x, y) = match state.side.as_str() {
        "top" => (anchor_rect.center().x - w * 0.5, anchor_rect.y - h - 8.0),
        "left" => (anchor_rect.x - w - 8.0, anchor_rect.center().y - h * 0.5),
        "right" => (anchor_rect.right() + 8.0, anchor_rect.center().y - h * 0.5),
        _ => (anchor_rect.center().x - w * 0.5, anchor_rect.bottom() + 8.0),
    };
    let card = Rect::new(
        x.clamp(8.0, (viewport.width - w - 8.0).max(8.0)),
        y.clamp(8.0, (viewport.height - h - 8.0).max(8.0)),
        w,
        h,
    );
    painter.shadow(
        card,
        10.0,
        Shadow::elevation(12.0, 4.0, Color::BLACK.with_alpha((if theme.is_dark { 0.36 } else { 0.12 }) * a)),
    );
    painter
        .quad(card)
        .fill(p.bg_elevated.mul_alpha(a))
        .border(1.0, p.border_strong.mul_alpha(a))
        .radius(10.0)
        .draw();
    let sc_w = state
        .shortcut
        .as_deref()
        .map(|s| painter.measure_text(s, 9.6, FontKind::Mono) + 14.0)
        .unwrap_or(0.0);
    painter.text_left_center(
        &state.title,
        Rect::new(card.x + 12.0, card.y + 8.0, (card.width - 24.0 - sc_w).max(20.0), 20.0),
        12.0,
        p.text_primary.mul_alpha(a),
        FontKind::Bold,
    );
    if let Some(sc) = &state.shortcut {
        let sr = Rect::new(card.right() - sc_w - 8.0, card.y + 8.0, sc_w, 20.0);
        draw_kbd_pill(painter, sr, sc, 9.6, p.bg_surface, p.border_strong, p.text_secondary, a);
    }
    if let Some(desc) = &state.description {
        painter.text_left_center(
            desc,
            Rect::new(card.x + 12.0, card.y + 30.0, card.width - 24.0, 26.0),
            11.0,
            p.text_secondary.mul_alpha(a),
            FontKind::Regular,
        );
    }
}

// ============================================================================
// 9. alert_dialog
// ============================================================================

pub fn alert_dialog_rects(viewport: Size, progress: f32) -> (Rect, Rect, Rect) {
    let w = 400.0f32.min((viewport.width - 32.0).max(240.0));
    let h = 176.0;
    let s = 0.94 + 0.06 * progress.clamp(0.0, 1.0);
    let pw = w * s;
    let ph = h * s;
    let panel = Rect::new(
        (viewport.width - pw) * 0.5,
        (viewport.height - ph) * 0.5,
        pw,
        ph,
    );
    let confirm_r = Rect::new(panel.right() - 118.0, panel.bottom() - 46.0, 98.0, 32.0);
    let cancel_r = Rect::new(confirm_r.x - 94.0, panel.bottom() - 46.0, 86.0, 32.0);
    (panel, confirm_r, cancel_r)
}

pub fn draw_alert_dialog(
    painter: &mut Painter<'_>,
    viewport: Size,
    state: &AlertDialogState,
    progress: f32,
    cursor: Point,
    theme: &Theme,
) {
    let a = progress.clamp(0.0, 1.0);
    if a <= 0.02 {
        return;
    }
    let p = &theme.palette;
    painter.fill_rounded(
        Rect::new(0.0, 0.0, viewport.width, viewport.height),
        0.0,
        Color::BLACK.with_alpha(0.32 * a),
    );
    let (panel, confirm_r, cancel_r) = alert_dialog_rects(viewport, a);
    painter.shadow(
        panel,
        16.0,
        Shadow::elevation(28.0, 10.0, Color::BLACK.with_alpha((if theme.is_dark { 0.48 } else { 0.16 }) * a)),
    );
    painter
        .quad(panel)
        .fill(p.bg_elevated.mul_alpha(a))
        .border(1.0, p.border_strong.mul_alpha(a))
        .radius(16.0)
        .draw();

    let tone_col = match state.tone.as_str() {
        "danger" | "error" => p.danger,
        "warn" | "warning" => p.warning,
        "ok" | "success" => p.success,
        _ => p.accent,
    };
    painter.text_left_center(
        &state.title,
        Rect::new(panel.x + 22.0, panel.y + 20.0, panel.width - 44.0, 26.0),
        15.0,
        p.text_primary.mul_alpha(a),
        FontKind::Bold,
    );
    if let Some(desc) = &state.description {
        painter.text_wrapped(
            desc,
            Rect::new(panel.x + 22.0, panel.y + 52.0, panel.width - 44.0, 62.0),
            12.4,
            p.text_secondary.mul_alpha(a),
            FontKind::Regular,
        );
    }

    // Cancel button
    painter
        .quad(cancel_r)
        .fill((if cancel_r.contains(cursor) { p.bg_hover } else { p.bg_surface }).mul_alpha(a))
        .border(1.0, p.border_strong.mul_alpha(a))
        .radius(8.0)
        .draw();
    painter.text_centered(&state.cancel_label, cancel_r, 12.2, p.text_primary.mul_alpha(a), FontKind::Regular);

    // Confirm button
    painter
        .quad(confirm_r)
        .fill((if confirm_r.contains(cursor) { tone_col.lerp(Color::WHITE, 0.08) } else { tone_col }).mul_alpha(a))
        .radius(8.0)
        .draw();
    painter.text_centered(&state.confirm_label, confirm_r, 12.2, p.on_accent.mul_alpha(a), FontKind::Bold);
}

// ============================================================================
// 10. notification_stack
// ============================================================================

#[derive(Debug, Clone)]
pub enum NotificationHit {
    Action(String),
    Dismiss(String),
    ClearAll,
}

pub fn notification_stack_layouts(
    viewport: Size,
    state: &NotificationStackState,
) -> (Vec<(String, Rect, Option<Rect>, Rect)>, Option<Rect>) {
    let mut out = Vec::new();
    let max_v = state.max_visible.max(1);
    let w = 320.0f32.min((viewport.width - 32.0).max(200.0));
    let h = 50.0;
    let gap = 8.0;
    let top_anchored = state.position.starts_with("top");
    let left_anchored = state.position.ends_with("left");
    let x = if left_anchored { 18.0 } else { (viewport.width - w - 18.0).max(8.0) };

    let visible: Vec<_> = state.items.iter().take(max_v).collect();
    for (i, it) in visible.iter().enumerate() {
        let y = if top_anchored {
            18.0 + i as f32 * (h + gap)
        } else {
            (viewport.height - 18.0 - (i + 1) as f32 * h - i as f32 * gap).max(8.0)
        };
        let r = Rect::new(x, y, w, h);
        let close_r = Rect::new(r.right() - 28.0, r.center().y - 10.0, 20.0, 20.0);
        let act_r = it
            .action_label
            .as_deref()
            .filter(|s| !s.is_empty())
            .map(|_| Rect::new(close_r.x - 62.0, r.center().y - 12.0, 56.0, 24.0));
        out.push((it.id.clone(), r, act_r, close_r));
    }

    let clear_r = if visible.len() > 1 {
        let last_r = out.last().unwrap().1;
        let cy = if top_anchored { last_r.bottom() + 6.0 } else { (last_r.y - 26.0).max(4.0) };
        Some(Rect::new(x + w - 92.0, cy, 92.0, 22.0))
    } else {
        None
    };
    (out, clear_r)
}

pub fn draw_notification_stack(
    painter: &mut Painter<'_>,
    viewport: Size,
    state: &NotificationStackState,
    cursor: Point,
    theme: &Theme,
) {
    if state.items.is_empty() {
        return;
    }
    let p = &theme.palette;
    let (layouts, clear_r) = notification_stack_layouts(viewport, state);
    for ((id, r, act_r, close_r), item) in layouts.iter().zip(state.items.iter()) {
        let _ = id;
        let tone_col = match item.tone.as_str() {
            "danger" | "error" => p.danger,
            "warn" | "warning" => p.warning,
            "ok" | "success" => p.success,
            _ => p.accent,
        };
        painter.shadow(
            *r,
            11.0,
            Shadow::elevation(12.0, 4.0, Color::BLACK.with_alpha(if theme.is_dark { 0.36 } else { 0.12 })),
        );
        painter
            .quad(*r)
            .fill(p.bg_elevated)
            .border(1.0, p.border_strong)
            .radius(11.0)
            .draw();
        // Left accent bar
        painter.fill_rounded(
            Rect::new(r.x + 6.0, r.y + 10.0, 3.5, r.height - 20.0),
            2.0,
            tone_col,
        );
        let msg_right = act_r.map(|a| a.x - 6.0).unwrap_or(close_r.x - 6.0);
        painter.text_left_center(
            &item.message,
            Rect::new(r.x + 16.0, r.y, (msg_right - (r.x + 16.0)).max(20.0), r.height),
            12.0,
            p.text_primary,
            FontKind::Regular,
        );
        if let (Some(ar), Some(lbl)) = (act_r, item.action_label.as_deref()) {
            painter.fill_rounded(
                *ar,
                6.0,
                tone_col.with_alpha(if ar.contains(cursor) { 0.24 } else { 0.14 }),
            );
            painter.text_centered(lbl, *ar, 11.0, tone_col, FontKind::Bold);
        }
        draw_named_icon(
            painter,
            "x",
            close_r.center(),
            if close_r.contains(cursor) { p.danger } else { p.text_muted },
        );
    }
    if let Some(cr) = clear_r {
        painter.fill_rounded(cr, 11.0, if cr.contains(cursor) { p.bg_hover } else { p.bg_elevated });
        painter.stroke_rounded(cr, 11.0, Border::new(1.0, p.border_subtle));
        painter.text_centered("Tümünü temizle", cr, 10.2, p.text_secondary, FontKind::Regular);
    }
}

// ============================================================================
// 11. split_dropdown_panel
// ============================================================================

pub fn split_dropdown_rects(rect: Rect) -> (Rect, Rect) {
    let trig_w = 32.0f32.min(rect.width * 0.35);
    let primary = Rect::new(rect.x, rect.y, (rect.width - trig_w).max(20.0), rect.height);
    let trigger = Rect::new(primary.right(), rect.y, trig_w, rect.height);
    (primary, trigger)
}

pub fn split_dropdown_panel_rect(rect: Rect, state: &SplitDropdownPanelState) -> Rect {
    let h = ((state.items.len().max(1) as f32 * 30.0) + 12.0).min(state.max_h.max(60.0));
    let w = state.panel_w.max(rect.width).max(160.0);
    Rect::new(rect.x, rect.bottom() + 4.0, w, h)
}

pub fn draw_split_dropdown_panel(
    painter: &mut Painter<'_>,
    rect: Rect,
    state: &SplitDropdownPanelState,
    cursor: Point,
    theme: &Theme,
    alpha: f32,
) {
    let p = &theme.palette;
    let (primary, trigger) = split_dropdown_rects(rect);
    let prim_bg = if primary.contains(cursor) { p.accent_hover } else { p.accent };
    let trig_bg = if trigger.contains(cursor) || state.open { p.accent_hover } else { p.accent };
    painter.fill_rounded(
        primary,
        tessera_core::CornerRadius::new(9.0, 0.0, 0.0, 9.0),
        prim_bg.mul_alpha(alpha),
    );
    painter.fill_rounded(
        trigger,
        tessera_core::CornerRadius::new(0.0, 9.0, 9.0, 0.0),
        trig_bg.mul_alpha(alpha),
    );
    painter.fill_rounded(
        Rect::new(primary.right() - 0.5, rect.y + 6.0, 1.0, (rect.height - 12.0).max(4.0)),
        0.0,
        p.on_accent.with_alpha(0.28 * alpha),
    );
    painter.text_centered(&state.label, primary, 12.4, p.on_accent.mul_alpha(alpha), FontKind::Bold);
    draw_named_icon(
        painter,
        if state.open { "chevron_up" } else { "chevron_down" },
        trigger.center(),
        p.on_accent.mul_alpha(alpha),
    );
}

pub fn draw_split_dropdown_popup(
    painter: &mut Painter<'_>,
    rect: Rect,
    state: &SplitDropdownPanelState,
    progress: f32,
    cursor: Point,
    theme: &Theme,
) {
    let a = progress.clamp(0.0, 1.0);
    if a <= 0.02 {
        return;
    }
    let p = &theme.palette;
    let pr = split_dropdown_panel_rect(rect, state);
    painter.shadow(
        pr,
        10.0,
        Shadow::elevation(16.0, 5.0, Color::BLACK.with_alpha((if theme.is_dark { 0.4 } else { 0.14 }) * a)),
    );
    painter
        .quad(pr)
        .fill(p.bg_elevated.mul_alpha(a))
        .border(1.0, p.border_strong.mul_alpha(a))
        .radius(10.0)
        .draw();
    let mut y = pr.y + 6.0;
    for item in &state.items {
        if item.separator {
            painter.fill_rounded(Rect::new(pr.x + 8.0, y + 4.0, pr.width - 16.0, 1.0), 0.0, p.border_subtle.mul_alpha(a));
            y += 9.0;
            continue;
        }
        let rr = Rect::new(pr.x + 6.0, y, pr.width - 12.0, 28.0);
        if rr.contains(cursor) {
            painter.fill_rounded(rr, 6.0, p.bg_hover.mul_alpha(a));
        }
        let fg = if item.danger { p.danger } else { p.text_primary };
        painter.text_left_center(
            &item.label,
            Rect::new(rr.x + 10.0, rr.y, rr.width - 20.0, rr.height),
            12.0,
            fg.mul_alpha(a),
            FontKind::Regular,
        );
        y += 30.0;
    }
}

// ============================================================================
// 12. drawer_panel / collapsible_panel
// ============================================================================

pub fn drawer_panel_toggle_rect(rect: Rect, state: &DrawerPanelState) -> Rect {
    if state.side == "bottom" {
        Rect::new(rect.right() - 34.0, rect.y + 6.0, 26.0, 26.0)
    } else {
        Rect::new(rect.x + 7.0, rect.y + 7.0, 26.0, 26.0)
    }
}

pub fn draw_drawer_panel(
    painter: &mut Painter<'_>,
    rect: Rect,
    state: &DrawerPanelState,
    cursor: Point,
    theme: &Theme,
    alpha: f32,
) {
    let p = &theme.palette;
    painter
        .quad(rect)
        .fill(p.bg_surface.mul_alpha(alpha))
        .border(1.0, p.border_subtle.mul_alpha(alpha))
        .radius(10.0)
        .draw();

    let tr = drawer_panel_toggle_rect(rect, state);
    if tr.contains(cursor) {
        painter.fill_rounded(tr, 6.0, p.bg_hover.mul_alpha(alpha));
    }
    let ic = match (state.side.as_str(), state.collapsed) {
        ("right", false) | ("left", true) => "chevron_right",
        ("bottom", false) => "chevron_down",
        ("bottom", true) => "chevron_up",
        _ => "chevron_left",
    };
    draw_named_icon(painter, ic, tr.center(), p.text_secondary.mul_alpha(alpha));

    if !state.collapsed {
        if let Some(title) = &state.title {
            painter.text_left_center(
                title,
                Rect::new(rect.x + 38.0, rect.y + 6.0, (rect.width - 52.0).max(20.0), 28.0),
                12.4,
                p.text_primary.mul_alpha(alpha),
                FontKind::Bold,
            );
        }
    }
}

// ============================================================================
// 13. floating_panel
// ============================================================================

pub fn floating_panel_rects(state: &FloatingPanelState) -> (Rect, Rect, Rect, Rect, Rect) {
    let h = if state.minimized { 32.0 } else { state.h.max(80.0) };
    let r = Rect::new(state.x, state.y, state.w.max(140.0), h);
    let header = Rect::new(r.x, r.y, r.width, 32.0);
    let close_r = Rect::new(r.right() - 28.0, r.y + 5.0, 22.0, 22.0);
    let min_r = Rect::new(close_r.x - 24.0, r.y + 5.0, 22.0, 22.0);
    let resize_r = Rect::new(r.right() - 14.0, r.bottom() - 14.0, 14.0, 14.0);
    (r, header, min_r, close_r, resize_r)
}

pub fn draw_floating_panel(
    painter: &mut Painter<'_>,
    state: &FloatingPanelState,
    cursor: Point,
    theme: &Theme,
) {
    if !state.open {
        return;
    }
    let p = &theme.palette;
    let (r, header, min_r, close_r, resize_r) = floating_panel_rects(state);
    painter.shadow(
        r,
        12.0,
        Shadow::elevation(18.0, 6.0, Color::BLACK.with_alpha(if theme.is_dark { 0.42 } else { 0.14 })),
    );
    painter
        .quad(r)
        .fill(p.bg_elevated)
        .border(1.0, p.border_strong)
        .radius(11.0)
        .draw();
    painter.fill_rounded(
        header,
        tessera_core::CornerRadius::new(11.0, 11.0, if state.minimized { 11.0 } else { 0.0 }, if state.minimized { 11.0 } else { 0.0 }),
        p.bg_surface,
    );
    painter.text_left_center(
        &state.title,
        Rect::new(header.x + 12.0, header.y, (header.width - 72.0).max(20.0), header.height),
        12.0,
        p.text_primary,
        FontKind::Bold,
    );
    draw_named_icon(painter, if state.minimized { "chevron_down" } else { "minus" }, min_r.center(), if min_r.contains(cursor) { p.text_primary } else { p.text_muted });
    draw_named_icon(painter, "x", close_r.center(), if close_r.contains(cursor) { p.danger } else { p.text_muted });
    if !state.minimized {
        painter.line(Point::new(resize_r.x + 3.0, resize_r.bottom() - 3.0), Point::new(resize_r.right() - 3.0, resize_r.y + 3.0), 1.4, p.text_muted.with_alpha(0.65));
    }
}

// ============================================================================
// 14. radial_menu / pie_menu
// ============================================================================

pub fn radial_menu_hit_index(state: &RadialMenuState, pos: Point) -> Option<usize> {
    if !state.open || state.items.is_empty() {
        return None;
    }
    let center = state.anchor_pos.unwrap_or(Point::new(400.0, 300.0));
    let dx = pos.x - center.x;
    let dy = pos.y - center.y;
    let dist = (dx * dx + dy * dy).sqrt();
    if dist < 24.0 || dist > state.radius + 42.0 {
        return None;
    }
    let ang = dy.atan2(dx).rem_euclid(TAU);
    let step = TAU / state.items.len() as f32;
    Some((((ang + step * 0.5).rem_euclid(TAU)) / step).floor() as usize % state.items.len())
}

pub fn draw_radial_menu(
    painter: &mut Painter<'_>,
    state: &RadialMenuState,
    progress: f32,
    theme: &Theme,
) {
    let a = progress.clamp(0.0, 1.0);
    if !state.open || a <= 0.02 || state.items.is_empty() {
        return;
    }
    let p = &theme.palette;
    let center = state.anchor_pos.unwrap_or(Point::new(400.0, 300.0));
    let r = state.radius * (0.8 + 0.2 * a);

    // Soft center hub
    painter
        .quad(Rect::new(center.x - 22.0, center.y - 22.0, 44.0, 44.0))
        .fill(p.bg_elevated.mul_alpha(0.9 * a))
        .border(1.0, p.border_strong.mul_alpha(a))
        .radius(22.0)
        .draw();

    let n = state.items.len();
    for (i, item) in state.items.iter().enumerate() {
        let ang = (i as f32 / n as f32) * TAU;
        let ix = center.x + ang.cos() * r;
        let iy = center.y + ang.sin() * r;
        let is_hl = state.highlighted == Some(i);
        let bw = 88.0;
        let bh = 30.0;
        let br = Rect::new(ix - bw * 0.5, iy - bh * 0.5, bw, bh);
        painter.shadow(
            br,
            15.0,
            Shadow::elevation(10.0, 3.0, Color::BLACK.with_alpha(0.14 * a)),
        );
        painter
            .quad(br)
            .fill((if is_hl { p.accent } else { p.bg_elevated }).mul_alpha(a))
            .border(1.2, (if is_hl { p.accent } else { p.border_strong }).mul_alpha(a))
            .radius(15.0)
            .draw();
        painter.text_centered(
            &item.label,
            br,
            11.4,
            (if is_hl { p.on_accent } else { p.text_primary }).mul_alpha(a),
            if is_hl { FontKind::Bold } else { FontKind::Regular },
        );
    }
}

// ============================================================================
// 15. drop_zone
// ============================================================================

pub fn draw_drop_zone(
    painter: &mut Painter<'_>,
    rect: Rect,
    state: &DropZoneState,
    drag_state: Option<(bool, bool)>, // (is_hovered, is_accepted)
    theme: &Theme,
    alpha: f32,
) {
    let p = &theme.palette;
    let (bg, border_c) = match drag_state {
        Some((true, true)) => (p.accent.with_alpha(0.12 * alpha), p.accent.mul_alpha(alpha)),
        Some((true, false)) => (p.danger.with_alpha(0.10 * alpha), p.danger.mul_alpha(alpha)),
        _ => (p.bg_surface.mul_alpha(alpha), p.border_strong.mul_alpha(alpha)),
    };
    painter.fill_rounded(rect, 12.0, bg);
    // Dashed border using SDF segments around perimeter
    let dash = 8.0f32;
    let gap = 5.0f32;
    let mut x = rect.x + 8.0;
    while x < rect.right() - 8.0 {
        let ex = (x + dash).min(rect.right() - 8.0);
        painter.line(Point::new(x, rect.y), Point::new(ex, rect.y), 1.4, border_c);
        painter.line(Point::new(x, rect.bottom()), Point::new(ex, rect.bottom()), 1.4, border_c);
        x += dash + gap;
    }
    let mut y = rect.y + 8.0;
    while y < rect.bottom() - 8.0 {
        let ey = (y + dash).min(rect.bottom() - 8.0);
        painter.line(Point::new(rect.x, y), Point::new(rect.x, ey), 1.4, border_c);
        painter.line(Point::new(rect.right(), y), Point::new(rect.right(), ey), 1.4, border_c);
        y += dash + gap;
    }
    let ic = state.icon.as_deref().unwrap_or("upload");
    draw_named_icon(painter, ic, Point::new(rect.center().x, rect.center().y - 18.0), border_c);
    painter.text_centered(
        &state.title,
        Rect::new(rect.x + 12.0, rect.center().y - 2.0, (rect.width - 24.0).max(20.0), 22.0),
        12.8,
        p.text_primary.mul_alpha(alpha),
        FontKind::Bold,
    );
    if let Some(sub) = &state.subtitle {
        painter.text_centered(
            sub,
            Rect::new(rect.x + 12.0, rect.center().y + 18.0, (rect.width - 24.0).max(20.0), 20.0),
            11.2,
            p.text_muted.mul_alpha(alpha),
            FontKind::Regular,
        );
    }
}

// ============================================================================
// 16. path_bar
// ============================================================================

pub fn draw_path_bar(
    painter: &mut Painter<'_>,
    rect: Rect,
    state: &PathBarState,
    focused: bool,
    clock: f32,
    cursor: Point,
    theme: &Theme,
    alpha: f32,
) {
    let p = &theme.palette;
    painter
        .quad(rect)
        .fill(p.bg_elevated.mul_alpha(alpha))
        .border(1.1, (if state.editing || focused { p.accent } else { p.border_strong }).mul_alpha(alpha))
        .radius(9.0)
        .draw();

    if state.editing {
        let tx = rect.x + 12.0;
        painter.text_left_center(
            &state.path,
            Rect::new(tx, rect.y, (rect.width - 24.0).max(20.0), rect.height),
            12.2,
            p.text_primary.mul_alpha(alpha),
            FontKind::Mono,
        );
        if focused && (clock * 2.2).fract() < 0.58 {
            let prefix: String = state.path.chars().take(state.edit.cursor).collect();
            let cx = tx + painter.measure_text(&prefix, 12.2, FontKind::Mono) + 1.0;
            painter.line(Point::new(cx, rect.y + 8.0), Point::new(cx, rect.bottom() - 8.0), 1.4, p.accent.mul_alpha(alpha));
        }
    } else {
        let mut x = rect.x + 10.0;
        let parts: Vec<&str> = state.path.split('/').filter(|s| !s.is_empty()).collect();
        if parts.is_empty() {
            let ph = if state.placeholder.is_empty() { "/" } else { state.placeholder.as_str() };
            painter.text_left_center(ph, Rect::new(x, rect.y, rect.width - 20.0, rect.height), 12.0, p.text_muted.mul_alpha(alpha), FontKind::Mono);
            return;
        }
        for (i, seg) in parts.iter().enumerate() {
            let tw = painter.measure_text(seg, 12.0, FontKind::Regular) + 12.0;
            let sr = Rect::new(x, rect.y + 5.0, tw, rect.height - 10.0);
            if sr.contains(cursor) {
                painter.fill_rounded(sr, 6.0, p.bg_hover.mul_alpha(alpha));
            }
            let is_last = i + 1 == parts.len();
            painter.text_centered(
                seg,
                sr,
                12.0,
                (if is_last { p.text_primary } else { p.text_secondary }).mul_alpha(alpha),
                if is_last { FontKind::Bold } else { FontKind::Regular },
            );
            x += tw + 2.0;
            if !is_last {
                draw_named_icon(painter, "chevron_right", Point::new(x + 5.0, rect.center().y), p.text_muted.mul_alpha(alpha));
                x += 12.0;
            }
        }
    }
}

// ============================================================================
// 17. pagination & wizard_steps
// ============================================================================

pub fn pagination_hit_test(rect: Rect, state: &PaginationState, pos: Point) -> Option<usize> {
    if !rect.contains(pos) || state.total_pages == 0 {
        return None;
    }
    let btn_w = 30.0;
    let gap = 4.0;
    let pages: Vec<usize> = (1..=state.total_pages.min(7)).collect();
    let total_w = (pages.len() + 2) as f32 * (btn_w + gap) - gap;
    let mut x = rect.center().x - total_w * 0.5;
    let prev_r = Rect::new(x, rect.center().y - 14.0, btn_w, 28.0);
    if prev_r.contains(pos) {
        return Some(state.page.saturating_sub(1).max(1));
    }
    x += btn_w + gap;
    for pno in pages {
        let pr = Rect::new(x, rect.center().y - 14.0, btn_w, 28.0);
        if pr.contains(pos) {
            return Some(pno);
        }
        x += btn_w + gap;
    }
    let next_r = Rect::new(x, rect.center().y - 14.0, btn_w, 28.0);
    if next_r.contains(pos) {
        return Some((state.page + 1).min(state.total_pages));
    }
    None
}

pub fn draw_pagination(
    painter: &mut Painter<'_>,
    rect: Rect,
    state: &PaginationState,
    cursor: Point,
    theme: &Theme,
    alpha: f32,
) {
    let p = &theme.palette;
    let btn_w = 30.0;
    let gap = 4.0;
    let pages: Vec<usize> = (1..=state.total_pages.max(1).min(7)).collect();
    let total_w = (pages.len() + 2) as f32 * (btn_w + gap) - gap;
    let mut x = rect.center().x - total_w * 0.5;

    let prev_r = Rect::new(x, rect.center().y - 14.0, btn_w, 28.0);
    painter.fill_rounded(prev_r, 7.0, (if prev_r.contains(cursor) { p.bg_hover } else { p.bg_surface }).mul_alpha(alpha));
    draw_named_icon(painter, "chevron_left", prev_r.center(), p.text_secondary.mul_alpha(alpha));
    x += btn_w + gap;

    for pno in pages {
        let pr = Rect::new(x, rect.center().y - 14.0, btn_w, 28.0);
        let active = pno == state.page;
        painter.fill_rounded(
            pr,
            7.0,
            if active {
                p.accent.mul_alpha(alpha)
            } else if pr.contains(cursor) {
                p.bg_hover.mul_alpha(alpha)
            } else {
                p.bg_surface.mul_alpha(alpha)
            },
        );
        painter.text_centered(
            &pno.to_string(),
            pr,
            11.4,
            (if active { p.on_accent } else { p.text_primary }).mul_alpha(alpha),
            if active { FontKind::Bold } else { FontKind::Mono },
        );
        x += btn_w + gap;
    }

    let next_r = Rect::new(x, rect.center().y - 14.0, btn_w, 28.0);
    painter.fill_rounded(next_r, 7.0, (if next_r.contains(cursor) { p.bg_hover } else { p.bg_surface }).mul_alpha(alpha));
    draw_named_icon(painter, "chevron_right", next_r.center(), p.text_secondary.mul_alpha(alpha));
}

pub fn wizard_steps_hit_test(rect: Rect, state: &WizardStepsState, pos: Point) -> Option<usize> {
    if !rect.contains(pos) || state.steps.is_empty() {
        return None;
    }
    let seg_w = rect.width / state.steps.len() as f32;
    let idx = ((pos.x - rect.x) / seg_w).floor() as usize;
    (idx < state.steps.len()).then_some(idx)
}

pub fn draw_wizard_steps(
    painter: &mut Painter<'_>,
    rect: Rect,
    state: &WizardStepsState,
    cursor: Point,
    theme: &Theme,
    alpha: f32,
) {
    if state.steps.is_empty() {
        return;
    }
    let p = &theme.palette;
    let n = state.steps.len();
    let seg_w = rect.width / n as f32;
    let cy = rect.y + 18.0;

    for i in 0..n {
        let cx = rect.x + (i as f32 + 0.5) * seg_w;
        if i + 1 < n {
            let nx = rect.x + (i as f32 + 1.5) * seg_w;
            let done = i < state.active_step;
            painter.line(
                Point::new(cx + 14.0, cy),
                Point::new(nx - 14.0, cy),
                2.0,
                (if done { p.accent } else { p.border_strong }).mul_alpha(alpha),
            );
        }
        let done = i < state.active_step;
        let active = i == state.active_step;
        let cr = Rect::new(cx - 12.0, cy - 12.0, 24.0, 24.0);
        painter
            .quad(cr)
            .fill(if done || active { p.accent.mul_alpha(alpha) } else if cr.contains(cursor) { p.bg_hover.mul_alpha(alpha) } else { p.bg_surface.mul_alpha(alpha) })
            .border(1.4, (if done || active { p.accent } else { p.border_strong }).mul_alpha(alpha))
            .radius(12.0)
            .draw();
        if done {
            draw_named_icon(painter, "check", cr.center(), p.on_accent.mul_alpha(alpha));
        } else {
            painter.text_centered(
                &(i + 1).to_string(),
                cr,
                10.8,
                (if active { p.on_accent } else { p.text_secondary }).mul_alpha(alpha),
                FontKind::Bold,
            );
        }
        painter.text_centered(
            &state.steps[i],
            Rect::new(rect.x + i as f32 * seg_w + 4.0, cy + 16.0, seg_w - 8.0, 20.0),
            11.0,
            (if active { p.text_primary } else { p.text_muted }).mul_alpha(alpha),
            if active { FontKind::Bold } else { FontKind::Regular },
        );
    }
}

// ============================================================================
// Automatic Tooltip & Shortcut Badge Manager (350–400ms hover delay)
// ============================================================================

#[derive(Debug, Clone, PartialEq)]
pub struct TooltipItem {
    pub id: String,
    pub title: String,
    pub shortcut: Option<String>,
    pub anchor: Rect,
}

impl TooltipItem {
    pub fn new(
        id: impl Into<String>,
        title: impl Into<String>,
        shortcut: Option<impl Into<String>>,
        anchor: Rect,
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            shortcut: shortcut.map(Into::into),
            anchor,
        }
    }
}

/// Lightweight hover-delay tooltip manager displaying `"Title  [Shortcut]"` badges.
#[derive(Debug, Clone)]
pub struct TooltipManager {
    pub delay_secs: f32,
    hovered_id: Option<String>,
    hover_elapsed: f32,
    active_item: Option<TooltipItem>,
}

impl Default for TooltipManager {
    fn default() -> Self {
        Self::new(0.38)
    }
}

impl TooltipManager {
    pub fn new(delay_secs: f32) -> Self {
        Self {
            delay_secs: delay_secs.max(0.0),
            hovered_id: None,
            hover_elapsed: 0.0,
            active_item: None,
        }
    }

    /// Advances hover timer for the currently hovered tooltip candidate.
    pub fn update(&mut self, dt: f32, hovered: Option<TooltipItem>) {
        let Some(item) = hovered else {
            self.hovered_id = None;
            self.hover_elapsed = 0.0;
            self.active_item = None;
            return;
        };
        if self.hovered_id.as_deref() == Some(item.id.as_str()) {
            self.hover_elapsed += dt.max(0.0);
        } else {
            self.hovered_id = Some(item.id.clone());
            self.hover_elapsed = 0.0;
        }
        self.active_item = Some(item);
    }

    /// Returns the visible tooltip and its fade-in progress `0.0..=1.0`, if past the hover delay.
    pub fn visible(&self) -> Option<(&TooltipItem, f32)> {
        if self.hover_elapsed < self.delay_secs {
            return None;
        }
        let item = self.active_item.as_ref()?;
        let fade = ((self.hover_elapsed - self.delay_secs) / 0.12).clamp(0.0, 1.0);
        Some((item, fade))
    }
}

/// Renders an active tooltip badge (`Title  [Shortcut]`) positioned cleanly near its anchor.
pub fn draw_tooltip_badge(
    painter: &mut Painter<'_>,
    manager: &TooltipManager,
    viewport: Size,
    theme: &Theme,
) {
    let Some((item, alpha)) = manager.visible() else {
        return;
    };
    if alpha <= 0.02 {
        return;
    }
    let p = &theme.palette;
    let title_w = painter.measure_text(&item.title, 11.4, FontKind::Regular);
    let sc_w = item
        .shortcut
        .as_deref()
        .map(|s| painter.measure_text(s, 9.6, FontKind::Mono) + 12.0 + 8.0)
        .unwrap_or(0.0);
    let w = (title_w + sc_w + 18.0).clamp(44.0, 320.0);
    let h = 26.0;

    let mut x = item.anchor.center().x - w * 0.5;
    let mut y = item.anchor.bottom() + 6.0;
    if y + h > viewport.height - 6.0 {
        y = item.anchor.y - h - 6.0;
    }
    x = x.clamp(6.0, (viewport.width - w - 6.0).max(6.0));
    y = y.clamp(6.0, (viewport.height - h - 6.0).max(6.0));
    let card = Rect::new(x, y, w, h);

    painter.shadow(
        card,
        6.0,
        Shadow::elevation(
            10.0,
            3.0,
            Color::BLACK.with_alpha((if theme.is_dark { 0.40 } else { 0.14 }) * alpha),
        ),
    );
    painter
        .quad(card)
        .fill(p.bg_elevated.mul_alpha(alpha))
        .border(1.0, p.border_strong.mul_alpha(alpha))
        .radius(6.0)
        .draw();

    painter.text_left_center(
        &item.title,
        Rect::new(card.x + 9.0, card.y, title_w + 4.0, card.height),
        11.4,
        p.text_primary.mul_alpha(alpha),
        FontKind::Regular,
    );
    if let Some(sc) = &item.shortcut {
        let badge_w = painter.measure_text(sc, 9.6, FontKind::Mono) + 10.0;
        let sr = Rect::new(card.right() - badge_w - 6.0, card.y + 4.0, badge_w, 18.0);
        draw_kbd_pill(
            painter,
            sr,
            sc,
            9.6,
            p.bg_surface,
            p.border_strong,
            p.text_secondary,
            alpha,
        );
    }
}
