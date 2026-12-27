//! Open, extensible `CustomWidget` trait and `WidgetRegistry` for user-defined Rust components.
//!
//! Allows applications and third-party libraries to register custom stateful widgets addressable
//! directly by name in `.tess` files without modifying `WidgetKind`.

use std::collections::HashMap;
use std::fmt;

use tessera_core::{BoxConstraints, CursorIcon, Key, KeyState, PointerEvent, Rect, Size, TextMeasurer};
use tessera_render::Painter;

use crate::value::UiValue;

/// Trait implemented by custom stateful Rust widgets registered on `TessRuntime`.
pub trait CustomWidget: Send + 'static {
    /// Applies the primary argument (`my_widget(arg)`).
    fn set_primary_arg(&mut self, _value: &UiValue) {}

    /// Applies a named property (`my_widget { foo: 42 }`).
    fn set_prop(&mut self, _name: &str, _value: &UiValue) {}

    /// Measures desired size within layout constraints.
    fn measure(&self, constraints: BoxConstraints, _measurer: &dyn TextMeasurer) -> Size {
        constraints.constrain(Size::new(120.0, 32.0))
    }

    /// Handles pointer events within `rect`. Return `true` if the event was consumed.
    fn on_pointer(&mut self, _event: PointerEvent, _rect: Rect) -> bool {
        false
    }

    /// Handles keyboard events when focused. Return `true` if consumed.
    fn on_key(&mut self, _key: Key, _state: KeyState) -> bool {
        false
    }

    /// Advances internal widget animations. Return `true` while still animating.
    fn tick(&mut self, _dt: f32) -> bool {
        false
    }

    /// Renders the widget into `rect`.
    fn paint(&self, rect: Rect, painter: &mut Painter<'_>);

    fn is_interactive(&self) -> bool {
        false
    }

    fn is_focusable(&self) -> bool {
        false
    }

    fn cursor_icon(&self) -> CursorIcon {
        if self.is_interactive() {
            CursorIcon::Pointer
        } else {
            CursorIcon::Default
        }
    }
}

impl fmt::Debug for dyn CustomWidget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("CustomWidget(..)")
    }
}

pub type WidgetFactory = Box<dyn Fn() -> Box<dyn CustomWidget> + Send + Sync>;

/// Registry of open user-defined widgets instantiated automatically by the `.tess` loader.
#[derive(Default)]
pub struct WidgetRegistry {
    factories: HashMap<String, WidgetFactory>,
}

impl WidgetRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register<W, F>(&mut self, name: impl Into<String>, factory: F)
    where
        W: CustomWidget,
        F: Fn() -> W + Send + Sync + 'static,
    {
        self.factories
            .insert(name.into(), Box::new(move || Box::new(factory())));
    }

    pub fn create(&self, name: &str) -> Option<Box<dyn CustomWidget>> {
        self.factories.get(name).map(|f| f())
    }

    pub fn contains(&self, name: &str) -> bool {
        self.factories.contains_key(name)
    }
}
