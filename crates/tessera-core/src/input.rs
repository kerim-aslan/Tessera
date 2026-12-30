//! Input events and window non-client hit-testing regions.

use std::path::PathBuf;

use crate::Point;

/// Defines how Windows treats a point inside a custom-chrome window (`WM_NCHITTEST`).
///
/// Giving applications full control over this enum allows complete customization
/// of borders, resize grips, draggable titlebars, and native Windows 11 Snap Layouts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HitTestRegion {
    /// Standard interactive UI surface; mouse events are delivered to the app.
    #[default]
    Client,
    /// Draggable titlebar region (drag to move, double-click to maximize, right-click for system menu).
    Caption,
    /// Native minimize caption button region.
    MinimizeButton,
    /// Native maximize/restore button region (enables Windows 11 Snap Layouts flyout on hover).
    MaximizeButton,
    /// Native close caption button region.
    CloseButton,
    ResizeNorth,
    ResizeSouth,
    ResizeEast,
    ResizeWest,
    ResizeNorthWest,
    ResizeNorthEast,
    ResizeSouthWest,
    ResizeSouthEast,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
    Other(u16),
}

/// Graphics tablet / pen sample with normalized pressure and optional tilt angles.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PenEvent {
    pub position: Point,
    /// Normalized contact pressure in `0.0..=1.0` (`1.0` for standard mouse input).
    pub pressure: f32,
    /// Optional pen tilt `(tilt_x_deg, tilt_y_deg)`.
    pub tilt: Option<(f32, f32)>,
    pub button_down: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PointerEvent {
    Moved(Point),
    Pressed {
        button: MouseButton,
        position: Point,
        click_count: u8,
    },
    Released {
        button: MouseButton,
        position: Point,
    },
    Wheel {
        delta_x: f32,
        delta_y: f32,
    },
    Pen(PenEvent),
    Left,
}

impl PointerEvent {
    /// Constructs a single-click [`PointerEvent::Pressed`] event (`click_count: 1`).
    #[inline]
    pub fn pressed(button: MouseButton, position: Point) -> Self {
        Self::Pressed {
            button,
            position,
            click_count: 1,
        }
    }

    /// Returns the consecutive click count for `Pressed` events (`0` otherwise).
    #[inline]
    pub fn click_count(&self) -> u8 {
        match self {
            Self::Pressed { click_count, .. } => *click_count,
            _ => 0,
        }
    }

    /// Returns the normalized pressure for this pointer event (`1.0` for non-pen events).
    pub fn pressure(&self) -> f32 {
        match self {
            Self::Pen(p) => p.pressure.clamp(0.0, 1.0),
            _ => 1.0,
        }
    }

    /// Returns the pen tilt `(tilt_x, tilt_y)` if available.
    pub fn tilt(&self) -> Option<(f32, f32)> {
        match self {
            Self::Pen(p) => p.tilt,
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyState {
    Pressed,
    Released,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Modifiers {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub super_key: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CursorIcon {
    #[default]
    Default,
    Pointer,
    Text,
    Grab,
    Grabbing,
    EwResize,
    NsResize,
    Crosshair,
    NotAllowed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImeEvent {
    Preedit(String, Option<(usize, usize)>),
    Commit(String),
}

/// Operating system external file drag-and-drop event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileDropEvent {
    Hovered(PathBuf),
    Dropped(PathBuf),
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CursorGrabMode {
    #[default]
    None,
    Confined,
    Locked,
}

/// Raw OS device events (independent of window bounds / cursor clipping).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DeviceEvent {
    /// Unaccelerated/raw relative mouse motion deltas `(delta_x, delta_y)`.
    MouseMotion { delta_x: f64, delta_y: f64 },
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Key {
    Escape,
    Enter,
    Space,
    Tab,
    Backspace,
    Delete,
    Home,
    End,
    ArrowUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    /// Function keys `F1`–`F12` (value is `1..=12`).
    F(u8),
    Numpad0,
    Numpad1,
    Numpad2,
    Numpad3,
    Numpad4,
    Numpad5,
    Numpad6,
    Numpad7,
    Numpad8,
    Numpad9,
    Character(String),
    Unknown,
}

impl Key {
    /// Returns the ASCII digit string `"0"`–`"9"` for `Numpad0`–`Numpad9`, or `None` otherwise.
    pub fn numpad_digit(&self) -> Option<&'static str> {
        match self {
            Self::Numpad0 => Some("0"),
            Self::Numpad1 => Some("1"),
            Self::Numpad2 => Some("2"),
            Self::Numpad3 => Some("3"),
            Self::Numpad4 => Some("4"),
            Self::Numpad5 => Some("5"),
            Self::Numpad6 => Some("6"),
            Self::Numpad7 => Some("7"),
            Self::Numpad8 => Some("8"),
            Self::Numpad9 => Some("9"),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Key, MouseButton, Point, PointerEvent};

    #[test]
    fn pointer_event_click_count_and_helper() {
        let single = PointerEvent::pressed(MouseButton::Left, Point::new(10.0, 20.0));
        assert_eq!(single.click_count(), 1);
        let dbl = PointerEvent::Pressed {
            button: MouseButton::Left,
            position: Point::new(10.0, 20.0),
            click_count: 2,
        };
        assert_eq!(dbl.click_count(), 2);
        assert_eq!(PointerEvent::Moved(Point::ZERO).click_count(), 0);
        assert_eq!(PointerEvent::Left.click_count(), 0);
    }

    #[test]
    fn function_and_numpad_keys() {
        for n in 1..=12 {
            assert_eq!(Key::F(n), Key::F(n));
        }
        let numpads = [
            (Key::Numpad0, "0"),
            (Key::Numpad1, "1"),
            (Key::Numpad2, "2"),
            (Key::Numpad3, "3"),
            (Key::Numpad4, "4"),
            (Key::Numpad5, "5"),
            (Key::Numpad6, "6"),
            (Key::Numpad7, "7"),
            (Key::Numpad8, "8"),
            (Key::Numpad9, "9"),
        ];
        for (key, expected) in numpads {
            assert_eq!(key.numpad_digit(), Some(expected));
        }
        assert_eq!(Key::F(1).numpad_digit(), None);
        assert_eq!(Key::Character("5".into()).numpad_digit(), None);
    }
}
