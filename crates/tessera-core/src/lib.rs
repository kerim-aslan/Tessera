//! Core geometry, color, input, text measurement, and window chrome primitives for Tessera.

pub mod color;
pub mod geometry;
pub mod input;
pub mod platform;
pub mod style;
pub mod text;

pub use color::Color;
pub use geometry::{BoxConstraints, CornerRadius, Edges, Point, Rect, Size};
pub use input::{
    CursorGrabMode, CursorIcon, DeviceEvent, FileDropEvent, HitTestRegion, ImeEvent, Key,
    KeyState, Modifiers, MouseButton, PenEvent, PointerEvent,
};
pub use platform::{
    ClipboardProvider, GpuAdapterMatch, GpuBackend, MemoryClipboard, PlatformWindow, PresentMode,
};
pub use style::{Border, Gradient, Shadow};
pub use text::{FallbackTextMeasurer, FontKind, TextMeasurer, TextMetrics};
