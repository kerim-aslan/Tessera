//! Stateless layout, hit-testing, evaluation, and drawing helpers for Batch A
//! form, input, and selection controls:
//! `range_slider`, `date_picker`, `time_picker`, `multi_select` (`tag_input`/`combobox`),
//! `color_wheel`, `unit_input` (`expr_input`), `hotkey_input`, and `search_filter_bar`.
//!
//! Zero internal tree state lives here — all persistent state is stored in `UiNode::widget`.

use std::f32::consts::TAU;

use tessera_core::{Border, Color, Point, Rect, Shadow, Size, TextMeasurer};
use tessera_render::{FontKind, Painter};
use tessera_theme::Theme;

use crate::icons::draw_named_icon;
use crate::text_edit::TextEditState;
use crate::tree::{
    ColorWheelState, DatePickerState, HotkeyInputState, MultiSelectState, RangeSliderState,
    SearchFilterBarState, TimePickerState, UnitInputState,
};
use crate::widgets_ext::{draw_kbd_pill, filter_select_options};
use crate::widgets_studio::hsv_to_color;

// ============================================================================
// 1. range_slider
// ============================================================================

#[inline]
pub fn range_slider_track_rect(rect: Rect, has_label: bool, pad_x: f32) -> Rect {
    let top_off = if has_label { 26.0 } else { 14.0 };
    Rect::new(
        rect.x + pad_x,
        rect.y + top_off,
        (rect.width - pad_x * 2.0).max(24.0),
        4.0,
    )
}

pub fn range_slider_hit_thumb(
    rect: Rect,
    state: &RangeSliderState,
    pad_x: f32,
    pos: Point,
) -> usize {
    let track = range_slider_track_rect(rect, state.label.is_some(), pad_x);
    let range = (state.max - state.min).max(1e-5);
    let t0 = ((state.min_val - state.min) / range).clamp(0.0, 1.0);
    let t1 = ((state.max_val - state.min) / range).clamp(0.0, 1.0);
    let x0 = track.x + track.width * t0;
    let x1 = track.x + track.width * t1;
    if (pos.x - x0).abs() <= (pos.x - x1).abs() {
        0
    } else {
        1
    }
}

pub fn range_slider_value_at_x(rect: Rect, state: &RangeSliderState, pad_x: f32, x: f32) -> f32 {
    let track = range_slider_track_rect(rect, state.label.is_some(), pad_x);
    let t = ((x - track.x) / track.width).clamp(0.0, 1.0);
    let mut v = state.min + (state.max - state.min) * t;
    if state.step > 0.0 {
        v = (v / state.step).round() * state.step;
    }
    v.clamp(state.min, state.max)
}

#[allow(clippy::too_many_arguments)]
pub fn draw_range_slider(
    painter: &mut Painter<'_>,
    rect: Rect,
    state: &RangeSliderState,
    t_min: f32,
    t_max: f32,
    pad_x: f32,
    active_thumb: Option<usize>,
    focus_t: f32,
    theme: &Theme,
    alpha: f32,
) {
    let p = &theme.palette;
    let track = range_slider_track_rect(rect, state.label.is_some(), pad_x);
    let cy = track.center().y;

    if let Some(lbl) = &state.label {
        painter.text_left_center(
            lbl,
            Rect::new(track.x, rect.y, (track.width - 76.0).max(20.0), 20.0),
            12.0,
            p.text_secondary.mul_alpha(alpha),
            FontKind::Regular,
        );
        let readout = state
            .value_text
            .clone()
            .unwrap_or_else(|| format!("{:.0} – {:.0}", state.min_val, state.max_val));
        painter.text_right_center(
            &readout,
            Rect::new(track.right() - 96.0, rect.y, 96.0, 20.0),
            11.2,
            p.text_muted.mul_alpha(alpha),
            FontKind::Mono,
        );
    }

    // Track base
    painter.fill_rounded(
        Rect::new(track.x, cy - 2.5, track.width, 5.0),
        2.5,
        p.border_strong.with_alpha(0.38 * alpha),
    );

    let x0 = track.x + track.width * t_min.clamp(0.0, 1.0);
    let x1 = track.x + track.width * t_max.clamp(0.0, 1.0);
    let fill_x = x0.min(x1);
    let fill_w = (x1 - x0).abs().max(2.0);
    painter.fill_rounded(
        Rect::new(fill_x, cy - 2.5, fill_w, 5.0),
        2.5,
        p.accent.mul_alpha(alpha),
    );

    for (idx, (tx, val)) in [(x0, state.min_val), (x1, state.max_val)].into_iter().enumerate() {
        let is_act = active_thumb == Some(idx);
        let r = if is_act { 8.5 } else { 7.5 };
        if is_act || focus_t > 0.05 {
            painter.fill_rounded(
                Rect::new(tx - r - 4.0, cy - r - 4.0, (r + 4.0) * 2.0, (r + 4.0) * 2.0),
                r + 4.0,
                p.accent.with_alpha((if is_act { 0.22 } else { 0.14 * focus_t }) * alpha),
            );
        }
        painter
            .quad(Rect::new(tx - r, cy - r, r * 2.0, r * 2.0))
            .fill(Color::WHITE.mul_alpha(alpha))
            .border(2.0, p.accent.mul_alpha(alpha))
            .radius(r)
            .draw();
        if is_act {
            let txt = format!("{val:.0}");
            let bw = (txt.len() as f32 * 7.2 + 12.0).max(28.0);
            let br = Rect::new(tx - bw * 0.5, cy - 30.0, bw, 19.0);
            painter
                .quad(br)
                .fill(p.bg_elevated.mul_alpha(alpha))
                .border(1.0, p.border_strong.mul_alpha(alpha))
                .radius(6.0)
                .draw();
            painter.text_centered(&txt, br, 10.2, p.text_primary.mul_alpha(alpha), FontKind::Mono);
        }
    }
}

// ============================================================================
// 2. date_picker & time_picker
// ============================================================================

pub fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

pub fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => if is_leap_year(year) { 29 } else { 28 },
        _ => 30,
    }
}

/// Sakamoto's algorithm returning weekday with Monday = 0 .. Sunday = 6.
pub fn first_weekday_mon0(year: i32, month: u32) -> u32 {
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let m = month.clamp(1, 12) as usize;
    let y = if m < 3 { year - 1 } else { year };
    let sun0 = (y + y / 4 - y / 100 + y / 400 + T[m - 1] + 1).rem_euclid(7) as u32;
    (sun0 + 6) % 7
}

pub fn parse_ymd(s: &str) -> Option<(i32, u32, u32)> {
    let mut it = s.trim().split('-');
    let y = it.next()?.parse::<i32>().ok()?;
    let m = it.next()?.parse::<u32>().ok()?;
    let d = it.next()?.parse::<u32>().ok()?;
    if (1..=12).contains(&m) && (1..=days_in_month(y, m)).contains(&d) {
        Some((y, m, d))
    } else {
        None
    }
}

pub fn format_ymd(y: i32, m: u32, d: u32) -> String {
    format!("{y:04}-{m:02}-{d:02}")
}

pub fn month_name_tr(m: u32) -> &'static str {
    match m {
        1 => "Ocak",
        2 => "Şubat",
        3 => "Mart",
        4 => "Nisan",
        5 => "Mayıs",
        6 => "Haziran",
        7 => "Temmuz",
        8 => "Ağustos",
        9 => "Eylül",
        10 => "Ekim",
        11 => "Kasım",
        12 => "Aralık",
        _ => "",
    }
}

pub fn date_picker_popup_rect(trigger: Rect, viewport: Size) -> Rect {
    let w = 252.0;
    let h = 256.0;
    let x = trigger.x.clamp(8.0, (viewport.width - w - 8.0).max(8.0));
    let below_y = trigger.bottom() + 6.0;
    let y = if below_y + h <= viewport.height - 8.0 {
        below_y
    } else {
        (trigger.y - h - 6.0).max(8.0)
    };
    Rect::new(x, y, w, h)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DatePickerHit {
    PrevMonth,
    NextMonth,
    Day(u32),
}

pub fn date_picker_popup_hit(popup: Rect, state: &DatePickerState, pos: Point) -> Option<DatePickerHit> {
    if !popup.contains(pos) {
        return None;
    }
    let prev_r = Rect::new(popup.x + 10.0, popup.y + 8.0, 28.0, 28.0);
    let next_r = Rect::new(popup.right() - 38.0, popup.y + 8.0, 28.0, 28.0);
    if prev_r.contains(pos) {
        return Some(DatePickerHit::PrevMonth);
    }
    if next_r.contains(pos) {
        return Some(DatePickerHit::NextMonth);
    }
    let grid_x = popup.x + 10.0;
    let grid_y = popup.y + 66.0;
    let cell_w = (popup.width - 20.0) / 7.0;
    let cell_h = 29.0;
    if pos.x >= grid_x && pos.y >= grid_y {
        let col = ((pos.x - grid_x) / cell_w).floor() as i32;
        let row = ((pos.y - grid_y) / cell_h).floor() as i32;
        if (0..7).contains(&col) && (0..6).contains(&row) {
            let slot = (row * 7 + col) as u32;
            let lead = first_weekday_mon0(state.view_year, state.view_month);
            let total = days_in_month(state.view_year, state.view_month);
            if slot >= lead && slot < lead + total {
                let day = slot - lead + 1;
                let ymd = format_ymd(state.view_year, state.view_month, day);
                if let Some(min_d) = &state.min_date {
                    if !min_d.is_empty() && ymd < *min_d {
                        return None;
                    }
                }
                if let Some(max_d) = &state.max_date {
                    if !max_d.is_empty() && ymd > *max_d {
                        return None;
                    }
                }
                return Some(DatePickerHit::Day(day));
            }
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
pub fn draw_date_picker_trigger(
    painter: &mut Painter<'_>,
    rect: Rect,
    state: &DatePickerState,
    focus_t: f32,
    theme: &Theme,
    alpha: f32,
) {
    let p = &theme.palette;
    let border_c = if state.open {
        p.accent
    } else {
        p.border_strong.lerp(p.accent, focus_t)
    };
    painter
        .quad(rect)
        .fill(p.bg_elevated.mul_alpha(alpha))
        .border(1.1, border_c.mul_alpha(alpha))
        .radius(9.0)
        .draw();
    let txt = if state.value.is_empty() {
        if state.placeholder.is_empty() {
            "Tarih seç..."
        } else {
            state.placeholder.as_str()
        }
    } else {
        state.value.as_str()
    };
    let fg = if state.value.is_empty() {
        p.text_muted
    } else {
        p.text_primary
    };
    painter.text_left_center(
        txt,
        Rect::new(rect.x + 12.0, rect.y, (rect.width - 42.0).max(16.0), rect.height),
        12.4,
        fg.mul_alpha(alpha),
        FontKind::Mono,
    );
    draw_named_icon(
        painter,
        "calendar",
        Point::new(rect.right() - 18.0, rect.center().y),
        p.text_secondary.mul_alpha(alpha),
    );
}

#[allow(clippy::too_many_arguments)]
pub fn draw_date_picker_popup(
    painter: &mut Painter<'_>,
    trigger: Rect,
    viewport: Size,
    state: &DatePickerState,
    progress: f32,
    cursor: Point,
    theme: &Theme,
) {
    let a = progress.clamp(0.0, 1.0);
    if a <= 0.02 {
        return;
    }
    let p = &theme.palette;
    let popup = date_picker_popup_rect(trigger, viewport);
    painter.shadow(
        popup,
        12.0,
        Shadow::elevation(16.0, 5.0, Color::BLACK.with_alpha((if theme.is_dark { 0.4 } else { 0.14 }) * a)),
    );
    painter
        .quad(popup)
        .fill(p.bg_elevated.mul_alpha(a))
        .border(1.0, p.border_strong.mul_alpha(a))
        .radius(12.0)
        .draw();

    let prev_r = Rect::new(popup.x + 10.0, popup.y + 8.0, 28.0, 28.0);
    let next_r = Rect::new(popup.right() - 38.0, popup.y + 8.0, 28.0, 28.0);
    if prev_r.contains(cursor) {
        painter.fill_rounded(prev_r, 7.0, p.bg_hover.mul_alpha(a));
    }
    if next_r.contains(cursor) {
        painter.fill_rounded(next_r, 7.0, p.bg_hover.mul_alpha(a));
    }
    draw_named_icon(painter, "chevron_left", prev_r.center(), p.text_secondary.mul_alpha(a));
    draw_named_icon(painter, "chevron_right", next_r.center(), p.text_secondary.mul_alpha(a));

    let hdr = format!("{} {}", month_name_tr(state.view_month), state.view_year);
    painter.text_centered(
        &hdr,
        Rect::new(popup.x + 42.0, popup.y + 8.0, popup.width - 84.0, 28.0),
        12.5,
        p.text_primary.mul_alpha(a),
        FontKind::Bold,
    );

    let grid_x = popup.x + 10.0;
    let cell_w = (popup.width - 20.0) / 7.0;
    let wk = ["Pt", "Sa", "Ça", "Pe", "Cu", "Ct", "Pz"];
    for (i, label) in wk.iter().enumerate() {
        painter.text_centered(
            label,
            Rect::new(grid_x + i as f32 * cell_w, popup.y + 42.0, cell_w, 20.0),
            10.2,
            p.text_muted.mul_alpha(a),
            FontKind::Bold,
        );
    }

    let lead = first_weekday_mon0(state.view_year, state.view_month);
    let total = days_in_month(state.view_year, state.view_month);
    let selected_ymd = parse_ymd(&state.value);
    let grid_y = popup.y + 66.0;
    let cell_h = 29.0;
    for day in 1..=total {
        let slot = lead + day - 1;
        let col = slot % 7;
        let row = slot / 7;
        let cr = Rect::new(
            grid_x + col as f32 * cell_w + 2.0,
            grid_y + row as f32 * cell_h + 1.0,
            cell_w - 4.0,
            cell_h - 2.0,
        );
        let is_sel = selected_ymd == Some((state.view_year, state.view_month, day));
        let ymd = format_ymd(state.view_year, state.view_month, day);
        let disabled = state.min_date.as_deref().is_some_and(|m| !m.is_empty() && ymd < m.to_string())
            || state.max_date.as_deref().is_some_and(|m| !m.is_empty() && ymd > m.to_string());

        if is_sel {
            painter.fill_rounded(cr, 7.0, p.accent.mul_alpha(a));
        } else if !disabled && cr.contains(cursor) {
            painter.fill_rounded(cr, 7.0, p.bg_hover.mul_alpha(a));
        }
        let fg = if is_sel {
            theme.palette.on_accent
        } else if disabled {
            p.text_muted.with_alpha(0.42)
        } else {
            p.text_primary
        };
        painter.text_centered(&day.to_string(), cr, 11.4, fg.mul_alpha(a), FontKind::Mono);
    }
}

pub fn parse_hm(s: &str) -> Option<(u32, u32)> {
    let (h, m) = s.trim().split_once(':')?;
    let hh = h.trim().parse::<u32>().ok()?;
    let mm = m.trim().parse::<u32>().ok()?;
    if hh < 24 && mm < 60 {
        Some((hh, mm))
    } else {
        None
    }
}

pub fn format_hm(h: u32, m: u32) -> String {
    format!("{:02}:{:02}", h % 24, m % 60)
}

pub fn time_picker_popup_rect(trigger: Rect, viewport: Size) -> Rect {
    let w = 212.0;
    let h = 152.0;
    let x = trigger.x.clamp(8.0, (viewport.width - w - 8.0).max(8.0));
    let below_y = trigger.bottom() + 6.0;
    let y = if below_y + h <= viewport.height - 8.0 {
        below_y
    } else {
        (trigger.y - h - 6.0).max(8.0)
    };
    Rect::new(x, y, w, h)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimePickerHit {
    HourUp,
    HourDown,
    MinUp,
    MinDown,
    Preset(u32, u32),
}

pub fn time_picker_popup_hit(popup: Rect, pos: Point) -> Option<TimePickerHit> {
    if !popup.contains(pos) {
        return None;
    }
    let h_up = Rect::new(popup.x + 28.0, popup.y + 12.0, 56.0, 24.0);
    let h_dn = Rect::new(popup.x + 28.0, popup.y + 74.0, 56.0, 24.0);
    let m_up = Rect::new(popup.right() - 84.0, popup.y + 12.0, 56.0, 24.0);
    let m_dn = Rect::new(popup.right() - 84.0, popup.y + 74.0, 56.0, 24.0);
    if h_up.contains(pos) {
        return Some(TimePickerHit::HourUp);
    }
    if h_dn.contains(pos) {
        return Some(TimePickerHit::HourDown);
    }
    if m_up.contains(pos) {
        return Some(TimePickerHit::MinUp);
    }
    if m_dn.contains(pos) {
        return Some(TimePickerHit::MinDown);
    }
    let presets = [(9, 0), (12, 0), (15, 0), (18, 0)];
    let pw = (popup.width - 28.0) / 4.0;
    for (i, (hh, mm)) in presets.into_iter().enumerate() {
        let pr = Rect::new(popup.x + 8.0 + i as f32 * (pw + 4.0), popup.y + 114.0, pw, 26.0);
        if pr.contains(pos) {
            return Some(TimePickerHit::Preset(hh, mm));
        }
    }
    None
}

pub fn draw_time_picker_trigger(
    painter: &mut Painter<'_>,
    rect: Rect,
    state: &TimePickerState,
    focus_t: f32,
    theme: &Theme,
    alpha: f32,
) {
    let p = &theme.palette;
    let border_c = if state.open {
        p.accent
    } else {
        p.border_strong.lerp(p.accent, focus_t)
    };
    painter
        .quad(rect)
        .fill(p.bg_elevated.mul_alpha(alpha))
        .border(1.1, border_c.mul_alpha(alpha))
        .radius(9.0)
        .draw();
    let txt = if state.value.is_empty() {
        if state.placeholder.is_empty() {
            "Saat seç..."
        } else {
            state.placeholder.as_str()
        }
    } else {
        state.value.as_str()
    };
    let fg = if state.value.is_empty() {
        p.text_muted
    } else {
        p.text_primary
    };
    painter.text_left_center(
        txt,
        Rect::new(rect.x + 12.0, rect.y, (rect.width - 42.0).max(16.0), rect.height),
        12.4,
        fg.mul_alpha(alpha),
        FontKind::Mono,
    );
    draw_named_icon(
        painter,
        "clock",
        Point::new(rect.right() - 18.0, rect.center().y),
        p.text_secondary.mul_alpha(alpha),
    );
}

#[allow(clippy::too_many_arguments)]
pub fn draw_time_picker_popup(
    painter: &mut Painter<'_>,
    trigger: Rect,
    viewport: Size,
    state: &TimePickerState,
    progress: f32,
    cursor: Point,
    theme: &Theme,
) {
    let a = progress.clamp(0.0, 1.0);
    if a <= 0.02 {
        return;
    }
    let p = &theme.palette;
    let popup = time_picker_popup_rect(trigger, viewport);
    painter.shadow(
        popup,
        12.0,
        Shadow::elevation(16.0, 5.0, Color::BLACK.with_alpha((if theme.is_dark { 0.4 } else { 0.14 }) * a)),
    );
    painter
        .quad(popup)
        .fill(p.bg_elevated.mul_alpha(a))
        .border(1.0, p.border_strong.mul_alpha(a))
        .radius(12.0)
        .draw();

    let h_up = Rect::new(popup.x + 28.0, popup.y + 12.0, 56.0, 24.0);
    let h_box = Rect::new(popup.x + 28.0, popup.y + 39.0, 56.0, 32.0);
    let h_dn = Rect::new(popup.x + 28.0, popup.y + 74.0, 56.0, 24.0);
    let m_up = Rect::new(popup.right() - 84.0, popup.y + 12.0, 56.0, 24.0);
    let m_box = Rect::new(popup.right() - 84.0, popup.y + 39.0, 56.0, 32.0);
    let m_dn = Rect::new(popup.right() - 84.0, popup.y + 74.0, 56.0, 24.0);

    for (r, ic) in [
        (h_up, "chevron_up"),
        (h_dn, "chevron_down"),
        (m_up, "chevron_up"),
        (m_dn, "chevron_down"),
    ] {
        painter.fill_rounded(
            r,
            6.0,
            (if r.contains(cursor) { p.bg_hover } else { p.bg_surface }).mul_alpha(a),
        );
        draw_named_icon(painter, ic, r.center(), p.text_secondary.mul_alpha(a));
    }
    painter
        .quad(h_box)
        .fill(p.bg_surface.mul_alpha(a))
        .border(1.0, p.border_subtle.mul_alpha(a))
        .radius(7.0)
        .draw();
    painter
        .quad(m_box)
        .fill(p.bg_surface.mul_alpha(a))
        .border(1.0, p.border_subtle.mul_alpha(a))
        .radius(7.0)
        .draw();
    painter.text_centered(
        &format!("{:02}", state.hour % 24),
        h_box,
        15.0,
        p.text_primary.mul_alpha(a),
        FontKind::Mono,
    );
    painter.text_centered(
        &format!("{:02}", state.minute % 60),
        m_box,
        15.0,
        p.text_primary.mul_alpha(a),
        FontKind::Mono,
    );
    painter.text_centered(
        ":",
        Rect::new(h_box.right(), h_box.y, (m_box.x - h_box.right()).max(8.0), h_box.height),
        16.0,
        p.text_muted.mul_alpha(a),
        FontKind::Bold,
    );

    let presets = [(9, 0), (12, 0), (15, 0), (18, 0)];
    let pw = (popup.width - 28.0) / 4.0;
    for (i, (hh, mm)) in presets.into_iter().enumerate() {
        let pr = Rect::new(popup.x + 8.0 + i as f32 * (pw + 4.0), popup.y + 114.0, pw, 26.0);
        let active = state.hour == hh && state.minute == mm;
        painter.fill_rounded(
            pr,
            6.0,
            if active {
                p.accent.with_alpha(0.20 * a)
            } else if pr.contains(cursor) {
                p.bg_hover.mul_alpha(a)
            } else {
                p.bg_surface.mul_alpha(a)
            },
        );
        painter.text_centered(
            &format!("{hh:02}:{mm:02}"),
            pr,
            10.2,
            (if active { p.accent } else { p.text_secondary }).mul_alpha(a),
            FontKind::Mono,
        );
    }
}

// ============================================================================
// 3. multi_select / tag_input / combobox
// ============================================================================

pub fn multi_select_chip_close_rects(
    rect: Rect,
    selected: &[String],
    measurer: &dyn TextMeasurer,
) -> Vec<(usize, Rect, Rect)> {
    let mut out = Vec::new();
    let mut x = rect.x + 8.0;
    let cy = rect.center().y;
    let ch = 22.0;
    for (i, tag) in selected.iter().enumerate() {
        let tw = measurer.measure_width(FontKind::Regular, tag, 11.2);
        let w = tw + 26.0;
        if x + w > rect.right() - 48.0 {
            break;
        }
        let chip_r = Rect::new(x, cy - ch * 0.5, w, ch);
        let close_r = Rect::new(chip_r.right() - 18.0, cy - 8.0, 16.0, 16.0);
        out.push((i, chip_r, close_r));
        x += w + 5.0;
    }
    out
}

pub fn multi_select_popup_rect(trigger: Rect, viewport: Size, opt_count: usize) -> Rect {
    let rows = opt_count.clamp(1, 7) as f32;
    let h = rows * 32.0 + 12.0;
    let w = trigger.width.max(180.0);
    let x = trigger.x.clamp(8.0, (viewport.width - w - 8.0).max(8.0));
    let below_y = trigger.bottom() + 6.0;
    let y = if below_y + h <= viewport.height - 8.0 {
        below_y
    } else {
        (trigger.y - h - 6.0).max(8.0)
    };
    Rect::new(x, y, w, h)
}

#[allow(clippy::too_many_arguments)]
pub fn draw_multi_select(
    painter: &mut Painter<'_>,
    rect: Rect,
    state: &MultiSelectState,
    focus_t: f32,
    theme: &Theme,
    alpha: f32,
) {
    let p = &theme.palette;
    let border_c = if state.open {
        p.accent
    } else {
        p.border_strong.lerp(p.accent, focus_t)
    };
    painter
        .quad(rect)
        .fill(p.bg_elevated.mul_alpha(alpha))
        .border(1.1, border_c.mul_alpha(alpha))
        .radius(9.0)
        .draw();

    painter.push_clip(rect.inset(2.0));
    let mut x = rect.x + 8.0;
    let cy = rect.center().y;
    let ch = 22.0;
    for tag in &state.selected {
        let tw = painter.measure_text(tag, 11.2, FontKind::Regular);
        let w = tw + 26.0;
        if x + w > rect.right() - 48.0 {
            break;
        }
        let chip_r = Rect::new(x, cy - ch * 0.5, w, ch);
        painter
            .quad(chip_r)
            .fill(p.accent.with_alpha(0.15 * alpha))
            .border(1.0, p.accent.with_alpha(0.32 * alpha))
            .radius(ch * 0.5)
            .draw();
        painter.text_left_center(
            tag,
            Rect::new(chip_r.x + 8.0, chip_r.y, tw + 2.0, chip_r.height),
            11.2,
            p.accent.mul_alpha(alpha),
            FontKind::Regular,
        );
        draw_named_icon(
            painter,
            "x",
            Point::new(chip_r.right() - 10.0, cy),
            p.accent.mul_alpha(alpha),
        );
        x += w + 5.0;
    }

    let rem_w = (rect.right() - 28.0 - x).max(20.0);
    let text_r = Rect::new(x + 2.0, rect.y, rem_w, rect.height);
    if !state.query.is_empty() {
        painter.text_left_center(&state.query, text_r, 12.2, p.text_primary.mul_alpha(alpha), FontKind::Regular);
    } else if state.selected.is_empty() {
        let ph = if state.placeholder.is_empty() {
            "Seç veya yaz..."
        } else {
            state.placeholder.as_str()
        };
        painter.text_left_center(ph, text_r, 12.2, p.text_muted.mul_alpha(alpha), FontKind::Regular);
    }
    painter.pop_clip();

    draw_named_icon(
        painter,
        if state.open { "chevron_up" } else { "chevron_down" },
        Point::new(rect.right() - 16.0, rect.center().y),
        p.text_muted.mul_alpha(alpha),
    );
}

#[allow(clippy::too_many_arguments)]
pub fn draw_multi_select_popup(
    painter: &mut Painter<'_>,
    trigger: Rect,
    viewport: Size,
    state: &MultiSelectState,
    progress: f32,
    cursor: Point,
    theme: &Theme,
) {
    let a = progress.clamp(0.0, 1.0);
    if a <= 0.02 {
        return;
    }
    let p = &theme.palette;
    let filtered = filter_select_options(&state.options, &state.query);
    let popup = multi_select_popup_rect(trigger, viewport, filtered.len());
    painter.shadow(
        popup,
        12.0,
        Shadow::elevation(16.0, 5.0, Color::BLACK.with_alpha((if theme.is_dark { 0.4 } else { 0.14 }) * a)),
    );
    painter
        .quad(popup)
        .fill(p.bg_elevated.mul_alpha(a))
        .border(1.0, p.border_strong.mul_alpha(a))
        .radius(11.0)
        .draw();

    if filtered.is_empty() {
        painter.text_centered(
            if state.allow_custom && !state.query.is_empty() {
                "Enter ile yeni etiket ekle"
            } else {
                "Sonuç yok"
            },
            popup,
            11.8,
            p.text_muted.mul_alpha(a),
            FontKind::Regular,
        );
        return;
    }

    let mut y = popup.y + 6.0;
    for (vi, &opt_idx) in filtered.iter().take(7).enumerate() {
        let opt = &state.options[opt_idx];
        let rr = Rect::new(popup.x + 6.0, y, popup.width - 12.0, 30.0);
        let is_sel = state.selected.iter().any(|s| s == &opt.value || s == &opt.label);
        let is_hl = vi == state.highlighted || rr.contains(cursor);
        if is_hl {
            painter.fill_rounded(rr, 7.0, p.bg_hover.mul_alpha(a));
        }
        if is_sel {
            draw_named_icon(painter, "check", Point::new(rr.x + 12.0, rr.center().y), p.accent.mul_alpha(a));
        }
        painter.text_left_center(
            &opt.label,
            Rect::new(rr.x + 26.0, rr.y, (rr.width - 34.0).max(20.0), rr.height),
            12.2,
            (if is_sel { p.accent } else { p.text_primary }).mul_alpha(a),
            if is_sel { FontKind::Bold } else { FontKind::Regular },
        );
        y += 32.0;
    }
}

// ============================================================================
// 4. color_wheel
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorWheelPart {
    HueRing,
    SvSquare,
}

#[derive(Debug, Clone, Copy)]
pub struct ColorWheelLayout {
    pub center: Point,
    pub outer_r: f32,
    pub inner_r: f32,
    pub sv_rect: Rect,
}

pub fn color_wheel_layout(rect: Rect) -> ColorWheelLayout {
    let footer_h = 28.0;
    let avail_w = rect.width.max(80.0);
    let avail_h = (rect.height - footer_h).max(80.0);
    let d = avail_w.min(avail_h) - 12.0;
    let outer_r = (d * 0.5).max(36.0);
    let ring_w = (outer_r * 0.18).clamp(11.0, 22.0);
    let inner_r = outer_r - ring_w;
    let center = Point::new(rect.center().x, rect.y + avail_h * 0.5);
    let sq_half = inner_r * 0.68;
    let sv_rect = Rect::new(
        center.x - sq_half,
        center.y - sq_half,
        sq_half * 2.0,
        sq_half * 2.0,
    );
    ColorWheelLayout {
        center,
        outer_r,
        inner_r,
        sv_rect,
    }
}

pub fn color_wheel_hit_test(rect: Rect, pos: Point) -> Option<ColorWheelPart> {
    let lay = color_wheel_layout(rect);
    if lay.sv_rect.contains(pos) {
        return Some(ColorWheelPart::SvSquare);
    }
    let dx = pos.x - lay.center.x;
    let dy = pos.y - lay.center.y;
    let dist = (dx * dx + dy * dy).sqrt();
    if dist >= lay.inner_r - 4.0 && dist <= lay.outer_r + 4.0 {
        Some(ColorWheelPart::HueRing)
    } else {
        None
    }
}

pub fn draw_color_wheel(
    painter: &mut Painter<'_>,
    rect: Rect,
    state: &ColorWheelState,
    theme: &Theme,
    alpha: f32,
) {
    let p = &theme.palette;
    let lay = color_wheel_layout(rect);
    let mid_r = (lay.outer_r + lay.inner_r) * 0.5;
    let ring_thick = (lay.outer_r - lay.inner_r).max(6.0);

    // Draw smooth segmented hue ring (60 SDF strokes around circle)
    let segs = 60usize;
    for i in 0..segs {
        let a0 = (i as f32 / segs as f32) * TAU;
        let a1 = ((i + 1) as f32 / segs as f32) * TAU;
        let p0 = Point::new(lay.center.x + a0.cos() * mid_r, lay.center.y + a0.sin() * mid_r);
        let p1 = Point::new(lay.center.x + a1.cos() * mid_r, lay.center.y + a1.sin() * mid_r);
        let col = hsv_to_color(i as f32 * (360.0 / segs as f32), 0.78, 0.94, alpha);
        painter.line(p0, p1, ring_thick, col);
    }

    // Hue marker knob
    let h_rad = state.h.to_radians();
    let hx = lay.center.x + h_rad.cos() * mid_r;
    let hy = lay.center.y + h_rad.sin() * mid_r;
    painter
        .quad(Rect::new(hx - 6.5, hy - 6.5, 13.0, 13.0))
        .fill(hsv_to_color(state.h, 1.0, 1.0, alpha))
        .border(2.0, Color::WHITE.mul_alpha(alpha))
        .radius(6.5)
        .draw();

    // Inner SV square (clipped, crisp 24x24 cells)
    let sv_clip = lay.sv_rect.inset(0.5);
    painter
        .quad(lay.sv_rect)
        .fill(Color::WHITE.mul_alpha(alpha))
        .radius(6.0)
        .draw();
    painter.push_clip(sv_clip);
    let steps = 24usize;
    let step_w = lay.sv_rect.width / steps as f32;
    let step_h = lay.sv_rect.height / steps as f32;
    for ix in 0..steps {
        let s = (ix as f32 + 0.5) / steps as f32;
        let x0 = lay.sv_rect.x + ix as f32 * step_w;
        let x1 = if ix + 1 == steps {
            lay.sv_rect.right()
        } else {
            x0 + step_w + 0.25
        };
        for iy in 0..steps {
            let v = 1.0 - (iy as f32 + 0.5) / steps as f32;
            let y0 = lay.sv_rect.y + iy as f32 * step_h;
            let y1 = if iy + 1 == steps {
                lay.sv_rect.bottom()
            } else {
                y0 + step_h + 0.25
            };
            let c = hsv_to_color(state.h, s, v, alpha);
            painter.fill_rounded(Rect::new(x0, y0, (x1 - x0).max(0.0), (y1 - y0).max(0.0)), 0.0, c);
        }
    }
    painter.pop_clip();
    painter.stroke_rounded(lay.sv_rect, 6.0, Border::new(1.0, p.border_strong.mul_alpha(alpha)));

    // SV indicator dot (clamped cleanly inside SV square)
    let dot_bounds = lay.sv_rect.inset(3.0);
    let sx = (lay.sv_rect.x + state.s.clamp(0.0, 1.0) * lay.sv_rect.width)
        .clamp(dot_bounds.x, dot_bounds.right());
    let sy = (lay.sv_rect.y + (1.0 - state.v.clamp(0.0, 1.0)) * lay.sv_rect.height)
        .clamp(dot_bounds.y, dot_bounds.bottom());
    painter
        .quad(Rect::new(sx - 6.0, sy - 6.0, 12.0, 12.0))
        .fill(state.color.mul_alpha(alpha))
        .border(2.0, Color::WHITE.mul_alpha(alpha))
        .radius(6.0)
        .draw();

    // Hex readout footer
    let sw = Rect::new(rect.x + 8.0, rect.bottom() - 22.0, 22.0, 18.0);
    painter
        .quad(sw)
        .fill(state.color.mul_alpha(alpha))
        .border(1.0, p.border_strong.mul_alpha(alpha))
        .radius(5.0)
        .draw();
    let hex = format!(
        "#{:02X}{:02X}{:02X}",
        (state.color.r.clamp(0.0, 1.0) * 255.0).round() as u8,
        (state.color.g.clamp(0.0, 1.0) * 255.0).round() as u8,
        (state.color.b.clamp(0.0, 1.0) * 255.0).round() as u8,
    );
    painter.text_left_center(
        &hex,
        Rect::new(sw.right() + 8.0, rect.bottom() - 22.0, (rect.width - 42.0).max(20.0), 18.0),
        11.2,
        p.text_primary.mul_alpha(alpha),
        FontKind::Mono,
    );
}

// ============================================================================
// 5. unit_input / expr_input (with inline arithmetic evaluator)
// ============================================================================

/// Evaluates an arithmetic expression string after stripping optional unit suffixes
/// (e.g. `"100px + 50 * 2"` -> `Some(200.0)`).
pub fn eval_math_expr(input: &str) -> Option<f32> {
    let mut cleaned = String::with_capacity(input.len());
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_ascii_digit() || c == '.' || "+-*/() \t".contains(c) || c == '%' {
            if c == '%' {
                // ignore unit symbol '%'
            } else {
                cleaned.push(c);
            }
            i += 1;
        } else if c.is_alphabetic() {
            // Skip unit letters like px, deg, rem, em, ms, s, vh, vw
            while i < chars.len() && chars[i].is_alphabetic() {
                i += 1;
            }
        } else {
            cleaned.push(c);
            i += 1;
        }
    }
    let bytes = cleaned.as_bytes();
    let mut pos = 0usize;
    let val = parse_add_sub(bytes, &mut pos)?;
    skip_ws(bytes, &mut pos);
    if pos == bytes.len() && val.is_finite() {
        Some(val as f32)
    } else {
        None
    }
}

fn skip_ws(b: &[u8], pos: &mut usize) {
    while *pos < b.len() && b[*pos].is_ascii_whitespace() {
        *pos += 1;
    }
}

fn parse_add_sub(b: &[u8], pos: &mut usize) -> Option<f64> {
    let mut left = parse_mul_div(b, pos)?;
    loop {
        skip_ws(b, pos);
        if *pos < b.len() && (b[*pos] == b'+' || b[*pos] == b'-') {
            let op = b[*pos];
            *pos += 1;
            let right = parse_mul_div(b, pos)?;
            if op == b'+' {
                left += right;
            } else {
                left -= right;
            }
        } else {
            break;
        }
    }
    Some(left)
}

fn parse_mul_div(b: &[u8], pos: &mut usize) -> Option<f64> {
    let mut left = parse_unary(b, pos)?;
    loop {
        skip_ws(b, pos);
        if *pos < b.len() && (b[*pos] == b'*' || b[*pos] == b'/') {
            let op = b[*pos];
            *pos += 1;
            let right = parse_unary(b, pos)?;
            if op == b'*' {
                left *= right;
            } else {
                if right.abs() < 1e-12 {
                    return None;
                }
                left /= right;
            }
        } else {
            break;
        }
    }
    Some(left)
}

fn parse_unary(b: &[u8], pos: &mut usize) -> Option<f64> {
    skip_ws(b, pos);
    if *pos < b.len() && b[*pos] == b'-' {
        *pos += 1;
        return Some(-parse_unary(b, pos)?);
    }
    if *pos < b.len() && b[*pos] == b'+' {
        *pos += 1;
        return parse_unary(b, pos);
    }
    if *pos < b.len() && b[*pos] == b'(' {
        *pos += 1;
        let v = parse_add_sub(b, pos)?;
        skip_ws(b, pos);
        if *pos < b.len() && b[*pos] == b')' {
            *pos += 1;
            return Some(v);
        }
        return None;
    }
    let start = *pos;
    let mut has_dot = false;
    while *pos < b.len() && (b[*pos].is_ascii_digit() || (b[*pos] == b'.' && !has_dot)) {
        if b[*pos] == b'.' {
            has_dot = true;
        }
        *pos += 1;
    }
    if *pos == start {
        return None;
    }
    std::str::from_utf8(&b[start..*pos]).ok()?.parse::<f64>().ok()
}

pub fn draw_unit_input(
    painter: &mut Painter<'_>,
    rect: Rect,
    state: &UnitInputState,
    focused: bool,
    focus_t: f32,
    theme: &Theme,
    alpha: f32,
) {
    let p = &theme.palette;
    let label_w = if let Some(lbl) = &state.label {
        let max_lw = (rect.width * 0.45).max(56.0);
        (painter.measure_text(lbl, 11.8, FontKind::Regular) + 12.0).min(max_lw)
    } else {
        0.0
    };
    if let Some(lbl) = &state.label {
        let label_rect = Rect::new(rect.x, rect.y, (label_w - 6.0).max(0.0), rect.height);
        painter.push_clip(label_rect);
        painter.text_left_center(
            lbl,
            label_rect,
            11.8,
            p.text_secondary.mul_alpha(alpha),
            FontKind::Regular,
        );
        painter.pop_clip();
    }
    let box_r = Rect::new(rect.x + label_w, rect.y, (rect.width - label_w).max(48.0), rect.height);
    if focus_t > 0.02 || focused {
        painter.fill_rounded(
            box_r.inflate(2.5),
            10.5,
            p.accent.with_alpha(0.16 * focus_t.max(if focused { 0.6 } else { 0.0 }) * alpha),
        );
    }
    painter
        .quad(box_r)
        .fill(p.bg_elevated.mul_alpha(alpha))
        .border(1.1, p.border_strong.lerp(p.accent, focus_t).mul_alpha(alpha))
        .radius(8.0)
        .draw();

    let unit_w = if state.unit.is_empty() {
        0.0
    } else {
        (state.unit.len() as f32 * 7.2 + 12.0).max(26.0)
    };
    let disp = if let Some(ed) = &state.editing_text {
        ed.clone()
    } else if (state.value - state.value.round()).abs() < 0.001 {
        format!("{:.0}", state.value)
    } else {
        format!("{:.2}", state.value)
    };
    painter.text_left_center(
        &disp,
        Rect::new(box_r.x + 10.0, box_r.y, (box_r.width - unit_w - 14.0).max(16.0), box_r.height),
        12.2,
        p.text_primary.mul_alpha(alpha),
        FontKind::Mono,
    );
    if !state.unit.is_empty() {
        let ur = Rect::new(box_r.right() - unit_w - 2.0, box_r.y + 4.0, unit_w, box_r.height - 8.0);
        painter.fill_rounded(ur, 5.0, p.bg_surface.mul_alpha(alpha));
        painter.text_centered(&state.unit, ur, 10.4, p.text_muted.mul_alpha(alpha), FontKind::Mono);
    }
}

// ============================================================================
// 6. hotkey_input
// ============================================================================

pub fn hotkey_clear_rect(rect: Rect) -> Rect {
    Rect::new(rect.right() - 28.0, rect.center().y - 10.0, 20.0, 20.0)
}

#[allow(clippy::too_many_arguments)]
pub fn draw_hotkey_input(
    painter: &mut Painter<'_>,
    rect: Rect,
    state: &HotkeyInputState,
    focus_t: f32,
    cursor: Point,
    theme: &Theme,
    alpha: f32,
) {
    let p = &theme.palette;
    let border_c = if state.recording {
        p.accent
    } else {
        p.border_strong.lerp(p.accent, focus_t)
    };
    if state.recording || focus_t > 0.02 {
        painter.fill_rounded(
            rect.inflate(2.5),
            11.0,
            p.accent.with_alpha((if state.recording { 0.22 } else { 0.14 * focus_t }) * alpha),
        );
    }
    painter
        .quad(rect)
        .fill(p.bg_elevated.mul_alpha(alpha))
        .border(1.2, border_c.mul_alpha(alpha))
        .radius(9.0)
        .draw();

    if state.recording {
        painter.text_left_center(
            "Tuş kombinasyonuna basın...",
            Rect::new(rect.x + 12.0, rect.y, (rect.width - 42.0).max(20.0), rect.height),
            11.8,
            p.accent.mul_alpha(alpha),
            FontKind::Regular,
        );
    } else if state.value.is_empty() {
        let ph = if state.placeholder.is_empty() {
            "Kısayol kaydet..."
        } else {
            state.placeholder.as_str()
        };
        painter.text_left_center(
            ph,
            Rect::new(rect.x + 12.0, rect.y, (rect.width - 42.0).max(20.0), rect.height),
            12.0,
            p.text_muted.mul_alpha(alpha),
            FontKind::Regular,
        );
    } else {
        let mut x = rect.x + 10.0;
        for part in state.value.split('+').map(str::trim).filter(|s| !s.is_empty()) {
            let pw = (painter.measure_text(part, 10.4, FontKind::Mono) + 14.0).max(26.0);
            let pr = Rect::new(x, rect.center().y - 11.0, pw, 22.0);
            draw_kbd_pill(
                painter,
                pr,
                part,
                10.4,
                p.bg_surface,
                p.border_strong,
                p.text_primary,
                alpha,
            );
            x += pw + 4.0;
        }
    }

    if !state.value.is_empty() && !state.recording {
        let cr = hotkey_clear_rect(rect);
        if cr.contains(cursor) {
            painter.fill_rounded(cr, 10.0, p.danger.with_alpha(0.18 * alpha));
        }
        draw_named_icon(
            painter,
            "x",
            cr.center(),
            (if cr.contains(cursor) { p.danger } else { p.text_muted }).mul_alpha(alpha),
        );
    }
}

// ============================================================================
// 7. search_filter_bar
// ============================================================================

pub fn search_filter_bar_chip_rects(
    rect: Rect,
    state: &SearchFilterBarState,
    measurer: &dyn TextMeasurer,
) -> Vec<(String, Rect)> {
    let mut out = Vec::new();
    let count_w = state
        .count_text
        .as_deref()
        .map(|s| measurer.measure_width(FontKind::Mono, s, 10.4) + 16.0)
        .unwrap_or(0.0);
    let mut x = rect.right() - count_w - 8.0;
    for f in state.filters.iter().rev() {
        let w = measurer.measure_width(FontKind::Regular, f, 11.0) + 18.0;
        x -= w;
        if x < rect.x + 110.0 {
            break;
        }
        out.push((f.clone(), Rect::new(x, rect.center().y - 11.5, w, 23.0)));
        x -= 5.0;
    }
    out.reverse();
    out
}

pub fn search_filter_clear_rect(rect: Rect, input_right: f32) -> Rect {
    Rect::new(input_right - 22.0, rect.center().y - 9.5, 19.0, 19.0)
}

#[allow(clippy::too_many_arguments)]
pub fn draw_search_filter_bar(
    painter: &mut Painter<'_>,
    rect: Rect,
    state: &SearchFilterBarState,
    focused: bool,
    focus_t: f32,
    clock: f32,
    cursor: Point,
    theme: &Theme,
    alpha: f32,
) {
    let p = &theme.palette;
    if focus_t > 0.02 || focused {
        painter.fill_rounded(rect.inflate(2.5), 11.5, p.accent.with_alpha(0.15 * focus_t * alpha));
    }
    painter
        .quad(rect)
        .fill(p.bg_elevated.mul_alpha(alpha))
        .border(1.1, p.border_strong.lerp(p.accent, focus_t).mul_alpha(alpha))
        .radius(10.0)
        .draw();

    draw_named_icon(
        painter,
        "search",
        Point::new(rect.x + 16.0, rect.center().y),
        p.text_muted.mul_alpha(alpha),
    );

    let count_w = state
        .count_text
        .as_deref()
        .map(|s| painter.measure_text(s, 10.4, FontKind::Mono) + 16.0)
        .unwrap_or(0.0);
    let mut chip_rects = Vec::new();
    let mut cx = rect.right() - count_w - 8.0;
    for f in state.filters.iter().rev() {
        let w = painter.measure_text(f, 11.0, FontKind::Regular) + 18.0;
        cx -= w;
        if cx < rect.x + 110.0 {
            break;
        }
        chip_rects.push((f.clone(), Rect::new(cx, rect.center().y - 11.5, w, 23.0)));
        cx -= 5.0;
    }
    let input_right = if let Some((_, first)) = chip_rects.last() {
        first.x - 6.0
    } else {
        rect.right() - count_w - 8.0
    };

    let text_x = rect.x + 32.0;
    let clr_pad = if !state.query.is_empty() { 24.0 } else { 4.0 };
    let text_r = Rect::new(text_x, rect.y, (input_right - text_x - clr_pad).max(20.0), rect.height);
    let _ = TextEditState::char_len(&state.query);
    if state.query.is_empty() {
        let ph = if state.placeholder.is_empty() {
            "Ara..."
        } else {
            state.placeholder.as_str()
        };
        painter.text_left_center(ph, text_r, 12.2, p.text_muted.mul_alpha(alpha), FontKind::Regular);
    } else {
        painter.push_clip(text_r);
        painter.text_left_center(&state.query, text_r, 12.2, p.text_primary.mul_alpha(alpha), FontKind::Regular);
        painter.pop_clip();
    }
    if focused && (clock * 2.2).fract() < 0.58 {
        let prefix: String = state.query.chars().take(state.edit.cursor).collect();
        let px = text_x + painter.measure_text(&prefix, 12.2, FontKind::Regular) + 1.0;
        if px < text_r.right() {
            painter.line(
                Point::new(px, rect.y + 8.0),
                Point::new(px, rect.bottom() - 8.0),
                1.4,
                p.accent.mul_alpha(alpha),
            );
        }
    }

    if !state.query.is_empty() {
        let cr = search_filter_clear_rect(rect, input_right);
        if cr.contains(cursor) {
            painter.fill_rounded(cr, 9.5, p.danger.with_alpha(0.16 * alpha));
        }
        draw_named_icon(
            painter,
            "x",
            cr.center(),
            (if cr.contains(cursor) { p.danger } else { p.text_muted }).mul_alpha(alpha),
        );
    }

    for (f, r) in chip_rects {
        let active = state.active_filters.iter().any(|af| af == &f);
        painter
            .quad(r)
            .fill(if active {
                p.accent.with_alpha(0.18 * alpha)
            } else if r.contains(cursor) {
                p.bg_hover.mul_alpha(alpha)
            } else {
                p.bg_surface.mul_alpha(alpha)
            })
            .border(
                1.0,
                (if active { p.accent } else { p.border_subtle }).mul_alpha(alpha),
            )
            .radius(11.5)
            .draw();
        painter.text_centered(
            &f,
            r,
            11.0,
            (if active { p.accent } else { p.text_secondary }).mul_alpha(alpha),
            if active { FontKind::Bold } else { FontKind::Regular },
        );
    }

    if let Some(cnt) = &state.count_text {
        let cr = Rect::new(rect.right() - count_w, rect.y, count_w - 6.0, rect.height);
        painter.text_right_center(cnt, cr, 10.4, p.text_muted.mul_alpha(alpha), FontKind::Mono);
    }
}
