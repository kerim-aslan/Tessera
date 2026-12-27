//! Visual style primitives shared across rendering and theming.

use crate::{Color, Point};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Border {
    pub width: f32,
    pub color: Color,
}

impl Border {
    pub const NONE: Self = Self {
        width: 0.0,
        color: Color::TRANSPARENT,
    };

    #[inline]
    pub const fn new(width: f32, color: Color) -> Self {
        Self { width, color }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gradient {
    pub start: Color,
    pub end: Color,
    /// Gradient direction in radians (`0.0` = left-to-right, `FRAC_PI_2` = top-to-bottom).
    pub angle_rad: f32,
}

impl Gradient {
    #[inline]
    pub const fn linear(start: Color, end: Color, angle_rad: f32) -> Self {
        Self {
            start,
            end,
            angle_rad,
        }
    }

    #[inline]
    pub const fn horizontal(start: Color, end: Color) -> Self {
        Self::linear(start, end, 0.0)
    }

    #[inline]
    pub const fn vertical(start: Color, end: Color) -> Self {
        Self::linear(start, end, core::f32::consts::FRAC_PI_2)
    }

    #[inline]
    pub const fn diagonal(start: Color, end: Color) -> Self {
        Self::linear(start, end, core::f32::consts::FRAC_PI_4)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shadow {
    pub offset: Point,
    pub blur: f32,
    pub spread: f32,
    pub color: Color,
}

impl Shadow {
    #[inline]
    pub const fn new(offset: Point, blur: f32, spread: f32, color: Color) -> Self {
        Self {
            offset,
            blur,
            spread,
            color,
        }
    }

    #[inline]
    pub const fn elevation(blur: f32, offset_y: f32, color: Color) -> Self {
        Self {
            offset: Point::new(0.0, offset_y),
            blur,
            spread: 0.0,
            color,
        }
    }
}
