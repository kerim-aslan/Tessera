//! **Tessera** — A modern, unrestricted, GPU-accelerated Rust UI engine built for Windows.

pub mod app;

pub use tessera_anim as anim;
pub use tessera_core as core;
pub use tessera_lang as lang;
pub use tessera_render as render;
pub use tessera_theme as theme;
pub use tessera_ui as ui;
pub use tessera_window as window;

pub use app::{run, AppWindowId, FrameContext, TesseraApp};

pub mod prelude {
    pub use crate::app::{run, AppWindowId, FrameContext, TesseraApp};
    pub use tessera_anim::{Easing, Spring, SpringConfig, Tween};
    pub use tessera_core::{
        Border, BoxConstraints, Color, CornerRadius, CursorGrabMode, CursorIcon, DeviceEvent,
        Edges, FallbackTextMeasurer, FontKind, GpuAdapterMatch, GpuBackend, Gradient,
        HitTestRegion, ImeEvent, Key, KeyState, Modifiers, MouseButton, Point, PointerEvent,
        PresentMode, Rect, Shadow, Size, TextMeasurer, TextMetrics,
    };
    pub use tessera_render::{
        DrawList, Painter, Renderer, RendererConfig, ShaderId, ShaderParams, TextureId,
    };
    pub use tessera_theme::{Density, ElevationLevel, MaterialKind, Theme, ThemeColorSource};
    pub use tessera_ui::{
        ActionEvent, Bindings, CustomWidget, HitRegionSnapshot, NavItem, NodeId, TessRuntime,
        UiNode, UiTree, UiValue, WidgetKind,
    };
    pub use tessera_window::{
        query_system_appearance, ChromeMode, NativeBorder, SystemAppearance, SystemBackdrop,
        WindowConfig, WindowController, WindowCorners,
    };
}
