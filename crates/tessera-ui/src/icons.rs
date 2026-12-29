//! Built-in crisp Lucide-inspired SDF vector icon set addressable by name from `.tess` (`icon("search")`).

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use tessera_core::{Border, Color, Point, Rect};
use tessera_render::Painter;

/// Draws a smooth multi-segment anti-aliased arc.
fn draw_arc(
    painter: &mut Painter<'_>,
    center: Point,
    radius: f32,
    start_rad: f32,
    end_rad: f32,
    width: f32,
    color: Color,
    segments: usize,
) {
    let segs = segments.max(4);
    for i in 0..segs {
        let a0 = start_rad + (end_rad - start_rad) * (i as f32 / segs as f32);
        let a1 = start_rad + (end_rad - start_rad) * ((i + 1) as f32 / segs as f32);
        let p0 = Point::new(center.x + a0.cos() * radius, center.y + a0.sin() * radius);
        let p1 = Point::new(center.x + a1.cos() * radius, center.y + a1.sin() * radius);
        painter.line(p0, p1, width, color);
    }
}

/// Draws a smooth animated loading spinner arc.
pub fn draw_spinner(painter: &mut Painter<'_>, c: Point, radius: f32, time: f32, color: Color) {
    let r = radius.max(3.0);
    let box_r = Rect::new(c.x - r, c.y - r, r * 2.0, r * 2.0);
    painter.stroke_rounded(box_r, r, Border::new(1.5, color.with_alpha(0.22)));
    let start = time * 5.2;
    draw_arc(painter, c, r - 0.75, start, start + PI * 1.15, 1.6, color, 16);
}

pub fn draw_named_icon(painter: &mut Painter<'_>, name: &str, c: Point, color: Color) {
    match name {
        "minimize" => {
            painter.line(
                Point::new(c.x - 5.0, c.y + 0.5),
                Point::new(c.x + 5.0, c.y + 0.5),
                1.3,
                color,
            );
        }
        "maximize" => {
            painter.stroke_rounded(
                Rect::new(c.x - 4.75, c.y - 4.75, 9.5, 9.5),
                1.75,
                Border::new(1.25, color),
            );
        }
        "restore" => {
            painter.stroke_rounded(
                Rect::new(c.x - 3.5, c.y - 5.0, 8.0, 8.0),
                1.5,
                Border::new(1.15, color),
            );
            painter.stroke_rounded(
                Rect::new(c.x - 5.5, c.y - 3.0, 8.0, 8.0),
                1.5,
                Border::new(1.15, color),
            );
        }
        "close" | "x" | "clear" => {
            let s = if name == "clear" { 3.5 } else { 4.5 };
            painter.line(
                Point::new(c.x - s, c.y - s),
                Point::new(c.x + s, c.y + s),
                1.35,
                color,
            );
            painter.line(
                Point::new(c.x + s, c.y - s),
                Point::new(c.x - s, c.y + s),
                1.35,
                color,
            );
        }
        "pencil" => {
            painter.line(Point::new(c.x - 4.5, c.y + 4.5), Point::new(c.x + 4.0, c.y - 4.0), 2.0, color);
            painter.line(Point::new(c.x + 4.0, c.y - 4.0), Point::new(c.x + 6.0, c.y - 6.0), 1.4, color);
            painter.line(Point::new(c.x - 6.0, c.y + 6.0), Point::new(c.x - 3.0, c.y + 5.0), 1.2, color);
            painter.line(Point::new(c.x - 6.0, c.y + 6.0), Point::new(c.x - 5.0, c.y + 3.0), 1.2, color);
        }
        "eraser" => {
            painter.stroke_rounded(Rect::new(c.x - 5.5, c.y - 3.5, 11.0, 7.0), 1.5, Border::new(1.3, color));
            painter.line(Point::new(c.x - 0.5, c.y - 3.2), Point::new(c.x - 0.5, c.y + 3.2), 1.2, color);
            painter.line(Point::new(c.x - 6.0, c.y + 5.5), Point::new(c.x + 6.0, c.y + 5.5), 1.2, color);
        }
        "bucket" | "fill" => {
            painter.line(Point::new(c.x - 5.0, c.y + 1.0), Point::new(c.x + 0.5, c.y - 4.5), 1.4, color);
            painter.line(Point::new(c.x + 0.5, c.y - 4.5), Point::new(c.x + 5.0, c.y), 1.4, color);
            painter.line(Point::new(c.x + 5.0, c.y), Point::new(c.x - 0.5, c.y + 5.5), 1.4, color);
            painter.line(Point::new(c.x - 0.5, c.y + 5.5), Point::new(c.x - 5.0, c.y + 1.0), 1.4, color);
            painter.fill_rounded(Rect::new(c.x + 4.5, c.y + 2.5, 3.0, 4.0), 1.5, color);
        }
        "picker" => {
            painter.line(Point::new(c.x - 4.5, c.y + 4.5), Point::new(c.x + 3.0, c.y - 3.0), 1.6, color);
            painter.line(Point::new(c.x + 1.0, c.y - 5.0), Point::new(c.x + 5.0, c.y - 1.0), 1.4, color);
            painter.fill_rounded(Rect::new(c.x + 2.0, c.y - 6.0, 4.0, 4.0), 2.0, color);
            painter.line(Point::new(c.x - 6.0, c.y + 6.0), Point::new(c.x - 4.0, c.y + 4.0), 1.2, color);
        }
        "line" => {
            painter.line(Point::new(c.x - 5.5, c.y + 5.5), Point::new(c.x + 5.5, c.y - 5.5), 1.6, color);
            painter.fill_rounded(Rect::new(c.x - 7.0, c.y + 4.0, 3.0, 3.0), 1.5, color);
            painter.fill_rounded(Rect::new(c.x + 4.0, c.y - 7.0, 3.0, 3.0), 1.5, color);
        }
        "rect" => {
            painter.stroke_rounded(Rect::new(c.x - 5.5, c.y - 4.5, 11.0, 9.0), 1.5, Border::new(1.4, color));
        }
        "mirror" => {
            painter.line(Point::new(c.x, c.y - 6.0), Point::new(c.x, c.y + 6.0), 1.2, color);
            painter.line(Point::new(c.x - 5.5, c.y), Point::new(c.x - 2.0, c.y - 3.5), 1.3, color);
            painter.line(Point::new(c.x - 5.5, c.y), Point::new(c.x - 2.0, c.y + 3.5), 1.3, color);
            painter.line(Point::new(c.x + 5.5, c.y), Point::new(c.x + 2.0, c.y - 3.5), 1.3, color);
            painter.line(Point::new(c.x + 5.5, c.y), Point::new(c.x + 2.0, c.y + 3.5), 1.3, color);
        }
        "grid" => {
            let s = 5.5;
            painter.stroke_rounded(Rect::new(c.x - s, c.y - s, s * 2.0, s * 2.0), 1.5, Border::new(1.2, color));
            painter.line(Point::new(c.x - 1.8, c.y - s), Point::new(c.x - 1.8, c.y + s), 1.0, color);
            painter.line(Point::new(c.x + 1.8, c.y - s), Point::new(c.x + 1.8, c.y + s), 1.0, color);
            painter.line(Point::new(c.x - s, c.y - 1.8), Point::new(c.x + s, c.y - 1.8), 1.0, color);
            painter.line(Point::new(c.x - s, c.y + 1.8), Point::new(c.x + s, c.y + 1.8), 1.0, color);
        }
        "outline" => {
            painter.stroke_rounded(Rect::new(c.x - 5.5, c.y - 5.5, 11.0, 11.0), 2.0, Border::new(1.3, color));
            painter.fill_rounded(Rect::new(c.x - 2.5, c.y - 2.5, 5.0, 5.0), 1.0, color.with_alpha(0.35));
        }
        "eye" => {
            painter.stroke_rounded(Rect::new(c.x - 5.5, c.y - 3.0, 11.0, 6.0), 3.0, Border::new(1.2, color));
            painter.fill_rounded(Rect::new(c.x - 1.5, c.y - 1.5, 3.0, 3.0), 1.5, color);
        }
        "eye_off" => {
            painter.stroke_rounded(Rect::new(c.x - 5.5, c.y - 3.0, 11.0, 6.0), 3.0, Border::new(1.2, color.with_alpha(0.4)));
            painter.line(Point::new(c.x - 5.0, c.y + 4.0), Point::new(c.x + 5.0, c.y - 4.0), 1.25, color.with_alpha(0.75));
        }
        "play" => {
            painter.line(Point::new(c.x - 3.5, c.y - 5.0), Point::new(c.x + 4.5, c.y), 1.5, color);
            painter.line(Point::new(c.x + 4.5, c.y), Point::new(c.x - 3.5, c.y + 5.0), 1.5, color);
            painter.line(Point::new(c.x - 3.5, c.y + 5.0), Point::new(c.x - 3.5, c.y - 5.0), 1.5, color);
        }
        "pause" => {
            painter.fill_rounded(Rect::new(c.x - 4.0, c.y - 5.0, 2.8, 10.0), 1.2, color);
            painter.fill_rounded(Rect::new(c.x + 1.2, c.y - 5.0, 2.8, 10.0), 1.2, color);
        }
        "plus" => {
            painter.line(Point::new(c.x - 4.5, c.y), Point::new(c.x + 4.5, c.y), 1.45, color);
            painter.line(Point::new(c.x, c.y - 4.5), Point::new(c.x, c.y + 4.5), 1.45, color);
        }
        "trash" => {
            painter.line(Point::new(c.x - 5.0, c.y - 3.5), Point::new(c.x + 5.0, c.y - 3.5), 1.3, color);
            painter.line(Point::new(c.x - 2.0, c.y - 5.5), Point::new(c.x + 2.0, c.y - 5.5), 1.3, color);
            painter.stroke_rounded(Rect::new(c.x - 3.8, c.y - 3.2, 7.6, 8.5), 1.4, Border::new(1.25, color));
        }
        "chevron_down" => {
            painter.line(Point::new(c.x - 4.2, c.y - 1.8), Point::new(c.x, c.y + 2.4), 1.45, color);
            painter.line(Point::new(c.x, c.y + 2.4), Point::new(c.x + 4.2, c.y - 1.8), 1.45, color);
        }
        "chevron_up" => {
            painter.line(Point::new(c.x - 4.2, c.y + 1.8), Point::new(c.x, c.y - 2.4), 1.45, color);
            painter.line(Point::new(c.x, c.y - 2.4), Point::new(c.x + 4.2, c.y + 1.8), 1.45, color);
        }
        "check" => {
            painter.line(Point::new(c.x - 4.2, c.y + 0.3), Point::new(c.x - 1.3, c.y + 3.3), 1.75, color);
            painter.line(Point::new(c.x - 1.3, c.y + 3.3), Point::new(c.x + 4.5, c.y - 3.1), 1.75, color);
        }
        // Lucide-style 4-point diamond sparkle + tiny companion star
        "sparkles" => {
            let sx = c.x - 1.2;
            let sy = c.y + 0.5;
            let r_out = 5.2;
            let r_in = 1.6;
            let pts = [
                Point::new(sx, sy - r_out),
                Point::new(sx + r_in, sy - r_in),
                Point::new(sx + r_out, sy),
                Point::new(sx + r_in, sy + r_in),
                Point::new(sx, sy + r_out),
                Point::new(sx - r_in, sy + r_in),
                Point::new(sx - r_out, sy),
                Point::new(sx - r_in, sy - r_in),
            ];
            for i in 0..8 {
                painter.line(pts[i], pts[(i + 1) % 8], 1.25, color);
            }
            // Small upper-right companion sparkle
            let tx = c.x + 4.6;
            let ty = c.y - 4.4;
            painter.line(Point::new(tx, ty - 2.2), Point::new(tx, ty + 2.2), 1.15, color.with_alpha(0.85));
            painter.line(Point::new(tx - 2.2, ty), Point::new(tx + 2.2, ty), 1.15, color.with_alpha(0.85));
        }
        // Clean Lucide-style bell: curved dome + flared sides + base + clapper arc
        "bell" => {
            let dome_c = Point::new(c.x, c.y - 1.2);
            draw_arc(painter, dome_c, 4.0, PI, TAU, 1.35, color, 10);
            painter.line(Point::new(c.x - 4.0, c.y - 1.2), Point::new(c.x - 5.2, c.y + 3.4), 1.35, color);
            painter.line(Point::new(c.x + 4.0, c.y - 1.2), Point::new(c.x + 5.2, c.y + 3.4), 1.35, color);
            painter.line(Point::new(c.x - 5.8, c.y + 3.4), Point::new(c.x + 5.8, c.y + 3.4), 1.35, color);
            draw_arc(painter, Point::new(c.x, c.y + 3.8), 1.6, 0.2, PI - 0.2, 1.3, color, 6);
            // Subtle top crown dot
            painter.fill_rounded(Rect::new(c.x - 0.9, c.y - 6.3, 1.8, 1.8), 0.9, color);
        }
        "sliders" => {
            painter.line(Point::new(c.x - 5.5, c.y - 3.2), Point::new(c.x + 5.5, c.y - 3.2), 1.25, color);
            painter.fill_rounded(Rect::new(c.x - 3.5, c.y - 5.2, 4.0, 4.0), 2.0, color);
            painter.line(Point::new(c.x - 5.5, c.y + 3.2), Point::new(c.x + 5.5, c.y + 3.2), 1.25, color);
            painter.fill_rounded(Rect::new(c.x + 0.5, c.y + 1.2, 4.0, 4.0), 2.0, color);
        }
        "layers" => {
            painter.stroke_rounded(Rect::new(c.x - 5.5, c.y - 5.5, 11.0, 5.5), 1.5, Border::new(1.25, color));
            painter.line(Point::new(c.x - 5.5, c.y + 2.5), Point::new(c.x + 5.5, c.y + 2.5), 1.25, color);
            painter.line(Point::new(c.x - 4.0, c.y + 5.5), Point::new(c.x + 4.0, c.y + 5.5), 1.25, color);
        }
        "search" => {
            let lens_c = Point::new(c.x - 1.2, c.y - 1.2);
            let r = 4.3;
            painter.stroke_rounded(
                Rect::new(lens_c.x - r, lens_c.y - r, r * 2.0, r * 2.0),
                r,
                Border::new(1.4, color),
            );
            painter.line(
                Point::new(lens_c.x + 3.0, lens_c.y + 3.0),
                Point::new(c.x + 5.6, c.y + 5.6),
                1.55,
                color,
            );
        }
        "zap" => {
            painter.line(Point::new(c.x + 1.2, c.y - 5.8), Point::new(c.x - 4.0, c.y + 0.4), 1.45, color);
            painter.line(Point::new(c.x - 4.0, c.y + 0.4), Point::new(c.x + 3.5, c.y + 0.4), 1.45, color);
            painter.line(Point::new(c.x + 3.5, c.y + 0.4), Point::new(c.x - 1.2, c.y + 5.8), 1.45, color);
        }
        "send" => {
            painter.line(Point::new(c.x - 5.2, c.y - 1.0), Point::new(c.x + 5.4, c.y - 4.6), 1.35, color);
            painter.line(Point::new(c.x + 5.4, c.y - 4.6), Point::new(c.x + 1.2, c.y + 5.4), 1.35, color);
            painter.line(Point::new(c.x + 1.2, c.y + 5.4), Point::new(c.x - 0.8, c.y + 0.8), 1.35, color);
            painter.line(Point::new(c.x - 0.8, c.y + 0.8), Point::new(c.x - 5.2, c.y - 1.0), 1.35, color);
            painter.line(Point::new(c.x - 0.8, c.y + 0.8), Point::new(c.x + 5.0, c.y - 4.2), 1.2, color);
        }
        "logo" => {
            painter.fill_rounded(Rect::new(c.x - 7.5, c.y - 7.5, 6.5, 6.5), 1.8, color);
            painter.fill_rounded(Rect::new(c.x + 0.5, c.y - 7.5, 6.5, 6.5), 1.8, color.with_alpha(0.45));
            painter.fill_rounded(Rect::new(c.x - 7.5, c.y + 0.5, 6.5, 6.5), 1.8, color.with_alpha(0.30));
            painter.fill_rounded(Rect::new(c.x + 0.5, c.y + 0.5, 6.5, 6.5), 1.8, color.with_alpha(0.78));
        }
        "minus" => {
            painter.line(Point::new(c.x - 4.5, c.y), Point::new(c.x + 4.5, c.y), 1.45, color);
        }
        "chevron_left" => {
            painter.line(Point::new(c.x + 1.8, c.y - 4.2), Point::new(c.x - 2.4, c.y), 1.45, color);
            painter.line(Point::new(c.x - 2.4, c.y), Point::new(c.x + 1.8, c.y + 4.2), 1.45, color);
        }
        "chevron_right" => {
            painter.line(Point::new(c.x - 1.8, c.y - 4.2), Point::new(c.x + 2.4, c.y), 1.45, color);
            painter.line(Point::new(c.x + 2.4, c.y), Point::new(c.x - 1.8, c.y + 4.2), 1.45, color);
        }
        "info" => {
            painter.stroke_rounded(Rect::new(c.x - 6.0, c.y - 6.0, 12.0, 12.0), 6.0, Border::new(1.3, color));
            painter.fill_rounded(Rect::new(c.x - 0.9, c.y - 3.6, 1.8, 1.8), 0.9, color);
            painter.line(Point::new(c.x, c.y - 0.6), Point::new(c.x, c.y + 3.4), 1.45, color);
        }
        "alert" | "warn" | "warning" => {
            painter.line(Point::new(c.x, c.y - 5.6), Point::new(c.x + 5.8, c.y + 4.8), 1.35, color);
            painter.line(Point::new(c.x + 5.8, c.y + 4.8), Point::new(c.x - 5.8, c.y + 4.8), 1.35, color);
            painter.line(Point::new(c.x - 5.8, c.y + 4.8), Point::new(c.x, c.y - 5.6), 1.35, color);
            painter.line(Point::new(c.x, c.y - 2.0), Point::new(c.x, c.y + 1.2), 1.4, color);
            painter.fill_rounded(Rect::new(c.x - 0.85, c.y + 2.5, 1.7, 1.7), 0.85, color);
        }
        "check_circle" | "ok" | "success" => {
            painter.stroke_rounded(Rect::new(c.x - 6.0, c.y - 6.0, 12.0, 12.0), 6.0, Border::new(1.3, color));
            painter.line(Point::new(c.x - 2.8, c.y + 0.2), Point::new(c.x - 0.7, c.y + 2.3), 1.45, color);
            painter.line(Point::new(c.x - 0.7, c.y + 2.3), Point::new(c.x + 3.1, c.y - 2.2), 1.45, color);
        }
        "x_circle" | "error" | "danger" => {
            painter.stroke_rounded(Rect::new(c.x - 6.0, c.y - 6.0, 12.0, 12.0), 6.0, Border::new(1.3, color));
            painter.line(Point::new(c.x - 2.4, c.y - 2.4), Point::new(c.x + 2.4, c.y + 2.4), 1.4, color);
            painter.line(Point::new(c.x + 2.4, c.y - 2.4), Point::new(c.x - 2.4, c.y + 2.4), 1.4, color);
        }
        "folder" | "folder_open" => {
            painter.stroke_rounded(Rect::new(c.x - 5.8, c.y - 3.6, 11.6, 8.2), 1.6, Border::new(1.25, color));
            painter.line(Point::new(c.x - 5.4, c.y - 3.6), Point::new(c.x - 1.5, c.y - 5.2), 1.25, color);
            painter.line(Point::new(c.x - 1.5, c.y - 5.2), Point::new(c.x + 0.6, c.y - 3.6), 1.25, color);
            if name == "folder_open" {
                painter.line(Point::new(c.x - 5.2, c.y - 0.4), Point::new(c.x + 5.2, c.y - 0.4), 1.1, color.with_alpha(0.65));
            }
        }
        "file" | "file_code" => {
            painter.stroke_rounded(Rect::new(c.x - 4.4, c.y - 5.8, 8.8, 11.6), 1.4, Border::new(1.25, color));
            if name == "file_code" {
                painter.line(Point::new(c.x - 2.2, c.y - 0.8), Point::new(c.x - 0.8, c.y + 0.6), 1.15, color);
                painter.line(Point::new(c.x - 2.2, c.y + 2.0), Point::new(c.x - 0.8, c.y + 0.6), 1.15, color);
                painter.line(Point::new(c.x + 2.2, c.y - 0.8), Point::new(c.x + 0.8, c.y + 0.6), 1.15, color);
                painter.line(Point::new(c.x + 2.2, c.y + 2.0), Point::new(c.x + 0.8, c.y + 0.6), 1.15, color);
            } else {
                painter.line(Point::new(c.x - 2.2, c.y - 1.4), Point::new(c.x + 2.2, c.y - 1.4), 1.1, color.with_alpha(0.7));
                painter.line(Point::new(c.x - 2.2, c.y + 1.4), Point::new(c.x + 1.4, c.y + 1.4), 1.1, color.with_alpha(0.7));
            }
        }
        "terminal" => {
            painter.stroke_rounded(Rect::new(c.x - 6.0, c.y - 4.8, 12.0, 9.6), 1.8, Border::new(1.25, color));
            painter.line(Point::new(c.x - 3.6, c.y - 1.6), Point::new(c.x - 1.2, c.y + 0.4), 1.3, color);
            painter.line(Point::new(c.x - 1.2, c.y + 0.4), Point::new(c.x - 3.6, c.y + 2.4), 1.3, color);
            painter.line(Point::new(c.x + 0.4, c.y + 2.2), Point::new(c.x + 3.6, c.y + 2.2), 1.3, color);
        }
        "command" => {
            painter.stroke_rounded(Rect::new(c.x - 2.5, c.y - 2.5, 5.0, 5.0), 0.6, Border::new(1.2, color));
            painter.stroke_rounded(Rect::new(c.x - 5.5, c.y - 5.5, 3.2, 3.2), 1.6, Border::new(1.2, color));
            painter.stroke_rounded(Rect::new(c.x + 2.3, c.y - 5.5, 3.2, 3.2), 1.6, Border::new(1.2, color));
            painter.stroke_rounded(Rect::new(c.x - 5.5, c.y + 2.3, 3.2, 3.2), 1.6, Border::new(1.2, color));
            painter.stroke_rounded(Rect::new(c.x + 2.3, c.y + 2.3, 3.2, 3.2), 1.6, Border::new(1.2, color));
        }
        "settings" => {
            painter.stroke_rounded(Rect::new(c.x - 5.2, c.y - 5.2, 10.4, 10.4), 5.2, Border::new(1.3, color));
            painter.stroke_rounded(Rect::new(c.x - 2.2, c.y - 2.2, 4.4, 4.4), 2.2, Border::new(1.2, color));
        }
        "lock" => {
            painter.stroke_rounded(Rect::new(c.x - 4.4, c.y - 0.8, 8.8, 6.4), 1.5, Border::new(1.25, color));
            draw_arc(painter, Point::new(c.x, c.y - 0.8), 2.8, PI, TAU, 1.25, color, 8);
        }
        "unlock" => {
            painter.stroke_rounded(Rect::new(c.x - 4.4, c.y - 0.8, 8.8, 6.4), 1.5, Border::new(1.25, color));
            draw_arc(painter, Point::new(c.x + 1.2, c.y - 1.4), 2.6, PI * 1.1, TAU, 1.2, color.with_alpha(0.7), 6);
        }
        "copy" => {
            painter.stroke_rounded(Rect::new(c.x - 2.4, c.y - 4.8, 7.2, 7.6), 1.4, Border::new(1.2, color));
            painter.stroke_rounded(Rect::new(c.x - 4.8, c.y - 2.2, 7.2, 7.6), 1.4, Border::new(1.2, color.with_alpha(0.65)));
        }
        "palette" => {
            painter.stroke_rounded(Rect::new(c.x - 5.8, c.y - 5.4, 11.6, 10.8), 5.4, Border::new(1.25, color));
            painter.fill_rounded(Rect::new(c.x - 3.2, c.y - 2.6, 2.0, 2.0), 1.0, color);
            painter.fill_rounded(Rect::new(c.x - 0.4, c.y - 3.6, 2.0, 2.0), 1.0, color);
            painter.fill_rounded(Rect::new(c.x + 2.0, c.y - 1.8, 2.0, 2.0), 1.0, color);
        }
        "move" => {
            painter.line(Point::new(c.x - 5.5, c.y), Point::new(c.x + 5.5, c.y), 1.3, color);
            painter.line(Point::new(c.x, c.y - 5.5), Point::new(c.x, c.y + 5.5), 1.3, color);
            painter.line(Point::new(c.x - 5.5, c.y), Point::new(c.x - 3.4, c.y - 2.0), 1.2, color);
            painter.line(Point::new(c.x - 5.5, c.y), Point::new(c.x - 3.4, c.y + 2.0), 1.2, color);
            painter.line(Point::new(c.x + 5.5, c.y), Point::new(c.x + 3.4, c.y - 2.0), 1.2, color);
            painter.line(Point::new(c.x + 5.5, c.y), Point::new(c.x + 3.4, c.y + 2.0), 1.2, color);
        }
        "filter" => {
            painter.line(Point::new(c.x - 5.5, c.y - 4.2), Point::new(c.x + 5.5, c.y - 4.2), 1.35, color);
            painter.line(Point::new(c.x - 5.5, c.y - 4.2), Point::new(c.x - 1.2, c.y + 0.8), 1.3, color);
            painter.line(Point::new(c.x + 5.5, c.y - 4.2), Point::new(c.x + 1.2, c.y + 0.8), 1.3, color);
            painter.line(Point::new(c.x - 1.2, c.y + 0.8), Point::new(c.x - 1.2, c.y + 5.0), 1.3, color);
            painter.line(Point::new(c.x + 1.2, c.y + 0.8), Point::new(c.x + 1.2, c.y + 4.0), 1.3, color);
        }
        "more" | "more_horizontal" => {
            painter.fill_rounded(Rect::new(c.x - 5.2, c.y - 1.2, 2.4, 2.4), 1.2, color);
            painter.fill_rounded(Rect::new(c.x - 1.2, c.y - 1.2, 2.4, 2.4), 1.2, color);
            painter.fill_rounded(Rect::new(c.x + 2.8, c.y - 1.2, 2.4, 2.4), 1.2, color);
        }
        "undo" => {
            draw_arc(painter, Point::new(c.x + 0.5, c.y + 1.5), 4.0, -PI * 0.85, PI * 0.25, 1.35, color, 8);
            painter.line(Point::new(c.x - 4.2, c.y - 1.6), Point::new(c.x - 1.2, c.y - 2.2), 1.3, color);
            painter.line(Point::new(c.x - 4.2, c.y - 1.6), Point::new(c.x - 3.6, c.y + 1.4), 1.3, color);
        }
        "redo" => {
            draw_arc(painter, Point::new(c.x - 0.5, c.y + 1.5), 4.0, PI * 0.75, TAU - PI * 0.15, 1.35, color, 8);
            painter.line(Point::new(c.x + 4.2, c.y - 1.6), Point::new(c.x + 1.2, c.y - 2.2), 1.3, color);
            painter.line(Point::new(c.x + 4.2, c.y - 1.6), Point::new(c.x + 3.6, c.y + 1.4), 1.3, color);
        }
        "sort_asc" => {
            painter.line(Point::new(c.x - 3.2, c.y + 1.8), Point::new(c.x, c.y - 2.2), 1.4, color);
            painter.line(Point::new(c.x, c.y - 2.2), Point::new(c.x + 3.2, c.y + 1.8), 1.4, color);
        }
        "sort_desc" => {
            painter.line(Point::new(c.x - 3.2, c.y - 1.8), Point::new(c.x, c.y + 2.2), 1.4, color);
            painter.line(Point::new(c.x, c.y + 2.2), Point::new(c.x + 3.2, c.y - 1.8), 1.4, color);
        }
        "cursor" | "select" => {
            let tip = Point::new(c.x - 4.2, c.y - 5.6);
            let bl = Point::new(c.x - 4.2, c.y + 5.2);
            let notch = Point::new(c.x - 0.8, c.y + 2.0);
            let right = Point::new(c.x + 4.0, c.y + 1.8);
            painter.line(tip, bl, 1.4, color);
            painter.line(tip, right, 1.4, color);
            painter.line(bl, notch, 1.35, color);
            painter.line(notch, right, 1.35, color);
            painter.line(notch, Point::new(c.x + 1.6, c.y + 5.6), 1.35, color);
        }
        "rotate" => {
            draw_arc(painter, c, 4.6, -FRAC_PI_2 + 0.5, TAU - FRAC_PI_2 - 0.25, 1.35, color, 12);
            painter.line(Point::new(c.x + 2.2, c.y - 4.2), Point::new(c.x + 4.8, c.y - 4.8), 1.3, color);
            painter.line(Point::new(c.x + 2.2, c.y - 4.2), Point::new(c.x + 2.4, c.y - 1.6), 1.3, color);
        }
        "scale" => {
            painter.stroke_rounded(Rect::new(c.x - 5.2, c.y - 0.4, 5.6, 5.6), 1.0, Border::new(1.25, color));
            painter.line(Point::new(c.x - 1.0, c.y + 1.0), Point::new(c.x + 5.0, c.y - 5.0), 1.3, color);
            painter.line(Point::new(c.x + 5.0, c.y - 5.0), Point::new(c.x + 1.8, c.y - 5.0), 1.3, color);
            painter.line(Point::new(c.x + 5.0, c.y - 5.0), Point::new(c.x + 5.0, c.y - 1.8), 1.3, color);
        }
        "cube" | "box" => {
            let top = Point::new(c.x, c.y - 5.6);
            let lt = Point::new(c.x - 5.2, c.y - 2.6);
            let rt = Point::new(c.x + 5.2, c.y - 2.6);
            let mid = Point::new(c.x, c.y + 0.2);
            let lb = Point::new(c.x - 5.2, c.y + 3.0);
            let rb = Point::new(c.x + 5.2, c.y + 3.0);
            let bot = Point::new(c.x, c.y + 5.8);
            painter.line(top, lt, 1.3, color);
            painter.line(top, rt, 1.3, color);
            painter.line(lt, mid, 1.25, color);
            painter.line(rt, mid, 1.25, color);
            painter.line(lt, lb, 1.3, color);
            painter.line(rt, rb, 1.3, color);
            painter.line(lb, bot, 1.3, color);
            painter.line(rb, bot, 1.3, color);
            painter.line(mid, bot, 1.25, color);
        }
        "sphere" => {
            painter.stroke_rounded(Rect::new(c.x - 5.4, c.y - 5.4, 10.8, 10.8), 5.4, Border::new(1.3, color));
            painter.stroke_rounded(Rect::new(c.x - 5.4, c.y - 2.2, 10.8, 4.4), 2.2, Border::new(1.1, color.with_alpha(0.75)));
            painter.stroke_rounded(Rect::new(c.x - 2.4, c.y - 5.4, 4.8, 10.8), 2.4, Border::new(1.1, color.with_alpha(0.65)));
        }
        "cylinder" => {
            painter.stroke_rounded(Rect::new(c.x - 4.6, c.y - 5.4, 9.2, 3.8), 1.9, Border::new(1.25, color));
            painter.line(Point::new(c.x - 4.6, c.y - 3.5), Point::new(c.x - 4.6, c.y + 3.5), 1.25, color);
            painter.line(Point::new(c.x + 4.6, c.y - 3.5), Point::new(c.x + 4.6, c.y + 3.5), 1.25, color);
            draw_arc(painter, Point::new(c.x, c.y + 3.5), 4.6, 0.0, PI, 1.25, color, 8);
        }
        "sun" => {
            painter.stroke_rounded(Rect::new(c.x - 2.6, c.y - 2.6, 5.2, 5.2), 2.6, Border::new(1.3, color));
            for i in 0..8 {
                let a = i as f32 * (TAU / 8.0);
                let p0 = Point::new(c.x + a.cos() * 4.2, c.y + a.sin() * 4.2);
                let p1 = Point::new(c.x + a.cos() * 5.8, c.y + a.sin() * 5.8);
                painter.line(p0, p1, 1.2, color);
            }
        }
        "camera" => {
            painter.stroke_rounded(Rect::new(c.x - 5.8, c.y - 3.4, 11.6, 8.2), 1.6, Border::new(1.25, color));
            painter.line(Point::new(c.x - 2.2, c.y - 3.4), Point::new(c.x - 1.2, c.y - 5.2), 1.2, color);
            painter.line(Point::new(c.x - 1.2, c.y - 5.2), Point::new(c.x + 1.2, c.y - 5.2), 1.2, color);
            painter.line(Point::new(c.x + 1.2, c.y - 5.2), Point::new(c.x + 2.2, c.y - 3.4), 1.2, color);
            painter.stroke_rounded(Rect::new(c.x - 2.1, c.y - 1.4, 4.2, 4.2), 2.1, Border::new(1.2, color));
        }
        "magnet" => {
            draw_arc(painter, Point::new(c.x, c.y + 0.5), 4.4, 0.0, PI, 1.5, color, 10);
            painter.line(Point::new(c.x - 4.4, c.y + 0.5), Point::new(c.x - 4.4, c.y - 5.0), 1.5, color);
            painter.line(Point::new(c.x + 4.4, c.y + 0.5), Point::new(c.x + 4.4, c.y - 5.0), 1.5, color);
            painter.line(Point::new(c.x - 5.4, c.y - 2.6), Point::new(c.x - 3.4, c.y - 2.6), 1.3, color);
            painter.line(Point::new(c.x + 3.4, c.y - 2.6), Point::new(c.x + 5.4, c.y - 2.6), 1.3, color);
        }
        "bone" => {
            painter.line(Point::new(c.x - 3.2, c.y + 3.2), Point::new(c.x + 3.2, c.y - 3.2), 1.5, color);
            painter.stroke_rounded(Rect::new(c.x - 5.8, c.y + 1.8, 3.6, 3.6), 1.8, Border::new(1.2, color));
            painter.stroke_rounded(Rect::new(c.x + 2.2, c.y - 5.4, 3.6, 3.6), 1.8, Border::new(1.2, color));
        }
        "brush" => {
            painter.line(Point::new(c.x - 1.2, c.y + 1.2), Point::new(c.x + 5.0, c.y - 5.0), 1.6, color);
            painter.stroke_rounded(Rect::new(c.x - 5.6, c.y + 1.2, 4.8, 4.4), 2.0, Border::new(1.3, color));
        }
        "image" => {
            painter.stroke_rounded(Rect::new(c.x - 5.6, c.y - 4.4, 11.2, 8.8), 1.6, Border::new(1.25, color));
            painter.fill_rounded(Rect::new(c.x - 3.2, c.y - 2.4, 2.2, 2.2), 1.1, color);
            painter.line(Point::new(c.x - 4.6, c.y + 3.4), Point::new(c.x - 1.2, c.y - 0.2), 1.2, color);
            painter.line(Point::new(c.x - 1.2, c.y - 0.2), Point::new(c.x + 1.2, c.y + 2.0), 1.2, color);
            painter.line(Point::new(c.x + 1.2, c.y + 2.0), Point::new(c.x + 3.2, c.y + 0.0), 1.2, color);
            painter.line(Point::new(c.x + 3.2, c.y + 0.0), Point::new(c.x + 4.8, c.y + 3.4), 1.2, color);
        }
        "nodes" => {
            painter.stroke_rounded(Rect::new(c.x - 5.6, c.y - 4.8, 3.6, 3.6), 1.8, Border::new(1.25, color));
            painter.stroke_rounded(Rect::new(c.x + 2.0, c.y - 1.8, 3.6, 3.6), 1.8, Border::new(1.25, color));
            painter.stroke_rounded(Rect::new(c.x - 5.6, c.y + 1.2, 3.6, 3.6), 1.8, Border::new(1.25, color));
            painter.line(Point::new(c.x - 2.0, c.y - 3.0), Point::new(c.x + 2.0, c.y - 0.4), 1.2, color);
            painter.line(Point::new(c.x - 2.0, c.y + 3.0), Point::new(c.x + 2.0, c.y + 0.4), 1.2, color);
        }
        "atom" | "physics" => {
            painter.fill_rounded(Rect::new(c.x - 1.3, c.y - 1.3, 2.6, 2.6), 1.3, color);
            painter.stroke_rounded(Rect::new(c.x - 5.6, c.y - 2.2, 11.2, 4.4), 2.2, Border::new(1.15, color));
            painter.stroke_rounded(Rect::new(c.x - 2.2, c.y - 5.6, 4.4, 11.2), 2.2, Border::new(1.15, color.with_alpha(0.8)));
        }
        "save" => {
            painter.stroke_rounded(Rect::new(c.x - 5.0, c.y - 5.0, 10.0, 10.0), 1.6, Border::new(1.25, color));
            painter.stroke_rounded(Rect::new(c.x - 2.8, c.y - 5.0, 5.6, 3.4), 0.8, Border::new(1.15, color));
            painter.stroke_rounded(Rect::new(c.x - 2.8, c.y + 0.8, 5.6, 4.2), 0.8, Border::new(1.15, color));
        }
        "download" => {
            painter.line(Point::new(c.x, c.y - 5.2), Point::new(c.x, c.y + 2.2), 1.35, color);
            painter.line(Point::new(c.x - 3.0, c.y - 0.6), Point::new(c.x, c.y + 2.4), 1.35, color);
            painter.line(Point::new(c.x + 3.0, c.y - 0.6), Point::new(c.x, c.y + 2.4), 1.35, color);
            painter.line(Point::new(c.x - 5.0, c.y + 4.8), Point::new(c.x + 5.0, c.y + 4.8), 1.35, color);
        }
        "upload" => {
            painter.line(Point::new(c.x, c.y + 2.4), Point::new(c.x, c.y - 5.0), 1.35, color);
            painter.line(Point::new(c.x - 3.0, c.y - 2.0), Point::new(c.x, c.y - 5.0), 1.35, color);
            painter.line(Point::new(c.x + 3.0, c.y - 2.0), Point::new(c.x, c.y - 5.0), 1.35, color);
            painter.line(Point::new(c.x - 5.0, c.y + 4.8), Point::new(c.x + 5.0, c.y + 4.8), 1.35, color);
        }
        "refresh" => {
            draw_arc(painter, c, 4.4, 0.35, TAU - 0.65, 1.3, color, 12);
            painter.line(Point::new(c.x + 2.4, c.y - 3.2), Point::new(c.x + 4.8, c.y - 2.4), 1.25, color);
            painter.line(Point::new(c.x + 2.4, c.y - 3.2), Point::new(c.x + 2.8, c.y - 5.4), 1.25, color);
        }
        "target" => {
            painter.stroke_rounded(Rect::new(c.x - 5.4, c.y - 5.4, 10.8, 10.8), 5.4, Border::new(1.25, color));
            painter.stroke_rounded(Rect::new(c.x - 2.6, c.y - 2.6, 5.2, 5.2), 2.6, Border::new(1.2, color));
            painter.fill_rounded(Rect::new(c.x - 0.9, c.y - 0.9, 1.8, 1.8), 0.9, color);
        }
        "wireframe" => {
            painter.stroke_rounded(Rect::new(c.x - 5.2, c.y - 5.2, 10.4, 10.4), 1.2, Border::new(1.2, color));
            painter.line(Point::new(c.x - 5.2, c.y - 5.2), Point::new(c.x + 5.2, c.y + 5.2), 1.1, color);
            painter.line(Point::new(c.x + 5.2, c.y - 5.2), Point::new(c.x - 5.2, c.y + 5.2), 1.1, color);
            painter.line(Point::new(c.x, c.y - 5.2), Point::new(c.x, c.y + 5.2), 1.0, color.with_alpha(0.7));
            painter.line(Point::new(c.x - 5.2, c.y), Point::new(c.x + 5.2, c.y), 1.0, color.with_alpha(0.7));
        }
        _ => {
            draw_arc(painter, c, 4.0, -FRAC_PI_2, TAU - FRAC_PI_2, 1.25, color, 12);
        }
    }
}
