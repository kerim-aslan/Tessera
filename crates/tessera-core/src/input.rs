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

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PointerEvent {
    Moved(Point),
    Pressed { button: MouseButton, position: Point },
    Released { button: MouseButton, position: Point },
    Wheel { delta_x: f32, delta_y: f32 },
    Left,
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
    Character(String),
    Unknown,
}
