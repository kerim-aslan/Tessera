//! Retained `UiTree` runtime: fine-grained signal sync, real text-measured layout,
//! sparse per-node physics springs, clip-aware hit-testing, modal pointer blocking,
//! focus & keyboard navigation, IME/modifiers, draggable scrollbars, and live `.tess` hot-reload.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::{Instant, SystemTime};

use tessera_anim::{Spring, SpringConfig};
use tessera_core::{
    Border, BoxConstraints, Color, CursorIcon, FallbackTextMeasurer, Gradient, HitTestRegion,
    ImeEvent, Key, KeyState, Modifiers, MouseButton, Point, PointerEvent, Rect, Shadow, Size,
    TextMeasurer,
};
use tessera_lang::{Document, Expr};
use tessera_render::{FontKind, Painter, ShaderId, ShaderParams};
use tessera_theme::Theme;

use crate::anim_state::ControlAnim;
use crate::icons::{draw_named_icon, draw_spinner};
use crate::loader::{
    collect_components, eval_expr, expr_to_path, load_document, sync_dirty, ComponentTable,
};
use crate::tree::{AlignKind, AnchorKind, NodeId, ScopeId, UiNode, UiTree, WidgetKind};
use crate::value::{ActionEvent, Bindings, UiValue};
use crate::widget::{CustomWidget, WidgetRegistry};

/// Spatial region exported to `tessera-window` for automatic `WM_NCHITTEST` classification
/// (including Windows 11 Snap Layouts for native caption button roles).
#[derive(Debug, Clone)]
pub struct HitRegionSnapshot {
    pub resize_grip: f32,
    pub window_buttons: Vec<(Rect, HitTestRegion)>,
    pub drag_rects: Vec<Rect>,
    pub interactive_rects: Vec<Rect>,
}

impl Default for HitRegionSnapshot {
    fn default() -> Self {
        Self {
            resize_grip: 6.0,
            window_buttons: Vec::new(),
            drag_rects: Vec::new(),
            interactive_rects: Vec::new(),
        }
    }
}

impl HitRegionSnapshot {
    pub fn classify(&self, pos: Point, size: Size, is_maximized: bool) -> HitTestRegion {
        if !is_maximized && self.resize_grip > 0.0 {
            let g = self.resize_grip;
            let left = pos.x < g;
            let right = pos.x >= size.width - g;
            let top = pos.y < g;
            let bottom = pos.y >= size.height - g;
            match (left, right, top, bottom) {
                (true, _, true, _) => return HitTestRegion::ResizeNorthWest,
                (_, true, true, _) => return HitTestRegion::ResizeNorthEast,
                (true, _, _, true) => return HitTestRegion::ResizeSouthWest,
                (_, true, _, true) => return HitTestRegion::ResizeSouthEast,
                (true, _, _, _) => return HitTestRegion::ResizeWest,
                (_, true, _, _) => return HitTestRegion::ResizeEast,
                (_, _, true, _) => return HitTestRegion::ResizeNorth,
                (_, _, _, true) => return HitTestRegion::ResizeSouth,
                _ => {}
            }
        }

        for &(r, role) in &self.window_buttons {
            if r.contains(pos) {
                return role;
            }
        }
        for r in &self.interactive_rects {
            if r.contains(pos) {
                return HitTestRegion::Client;
            }
        }
        for r in &self.drag_rects {
            if r.contains(pos) {
                return HitTestRegion::Caption;
            }
        }
        HitTestRegion::Client
    }
}

enum HitOutcome<T> {
    Miss,
    Hit(T),
    Blocked,
}

/// High-level `.tess` v0.1 runtime backed by a generational `UiTree` arena.
pub struct TessRuntime {
    source_path: Option<PathBuf>,
    last_mtime: Option<SystemTime>,
    last_watch_check: Instant,
    doc: Document,
    components: ComponentTable,
    registry: WidgetRegistry,
    pub parse_error: Option<String>,

    /// Retained generational widget arena + lexical scopes + signal subscribers.
    pub tree: UiTree,
    dirty_local_keys: Vec<String>,
    needs_full_sync: bool,
    last_synced_bindings_ver: u64,
    last_synced_theme_ver: u64,
    last_synced_nodes_count: usize,

    layout_dirty: bool,
    last_viewport: Size,

    /// Named `viewport("...")` rects resolved during layout.
    viewports: HashMap<String, Rect>,
    /// Shared hit-test snapshot read by `tessera-window`'s `WM_NCHITTEST` callback.
    hit_snapshot: Arc<RwLock<HitRegionSnapshot>>,

    // Interaction state (keyed by generational `NodeId`)
    cursor: Point,
    modifiers: Modifiers,
    hovered: Option<NodeId>,
    pressed: Option<NodeId>,
    focused: Option<NodeId>,
    focus_visible: bool,
    dragging_slider: Option<NodeId>,
    dragging_scrollbar: Option<NodeId>,
    hover_start: Instant,
    clock: f32,
    active_theme: Theme,
    tooltip_text: Option<(String, Rect)>,
    tooltip_alpha: Spring,
    tooltip_slide: Spring,
    tooltip_bg: Color,
    tooltip_border: Color,
    tooltip_fg: Color,
}

impl TessRuntime {
    pub fn from_source(source: &str) -> Result<Self, String> {
        Self::from_source_with_registry(source, WidgetRegistry::new())
    }

    pub fn from_source_with_registry(
        source: &str,
        registry: WidgetRegistry,
    ) -> Result<Self, String> {
        let doc = tessera_lang::parse(source).map_err(|e| e.to_string())?;
        Ok(Self::new_with_doc(doc, None, None, registry))
    }

    /// Loads a `.tess` file from disk and enables automatic live hot-reload on save.
    pub fn from_file(path: impl AsRef<Path>) -> Result<Self, String> {
        Self::from_file_with_registry(path, WidgetRegistry::new())
    }

    pub fn from_file_with_registry(
        path: impl AsRef<Path>,
        registry: WidgetRegistry,
    ) -> Result<Self, String> {
        let path = path.as_ref().to_path_buf();
        let src = std::fs::read_to_string(&path)
            .map_err(|e| format!("Failed to read `{}`: {e}", path.display()))?;
        let mtime = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        let doc = tessera_lang::parse(&src).map_err(|e| e.to_string())?;
        Ok(Self::new_with_doc(doc, Some(path), mtime, registry))
    }

    /// Registers a custom Rust widget type and rebuilds the tree so `.tess` references bind to it.
    pub fn register_widget<W, F>(&mut self, name: impl Into<String>, factory: F)
    where
        W: CustomWidget,
        F: Fn() -> W + Send + Sync + 'static,
    {
        self.registry.register(name, factory);
        let init_bindings = Bindings::new();
        let prev = self.root_locals_snapshot();
        load_document(
            &self.doc,
            &mut self.tree,
            &init_bindings,
            &self.components,
            &self.registry,
            Some(&prev),
        );
        self.needs_full_sync = true;
        self.layout_dirty = true;
    }

    fn new_with_doc(
        doc: Document,
        source_path: Option<PathBuf>,
        last_mtime: Option<SystemTime>,
        registry: WidgetRegistry,
    ) -> Self {
        let components = collect_components(&doc);
        let mut tree = UiTree::new();
        let init_bindings = Bindings::new();
        load_document(&doc, &mut tree, &init_bindings, &components, &registry, None);

        Self {
            source_path,
            last_mtime,
            last_watch_check: Instant::now(),
            doc,
            components,
            registry,
            parse_error: None,
            tree,
            dirty_local_keys: Vec::new(),
            needs_full_sync: true,
            last_synced_bindings_ver: u64::MAX,
            last_synced_theme_ver: u64::MAX,
            last_synced_nodes_count: 0,
            layout_dirty: true,
            last_viewport: Size::ZERO,
            viewports: HashMap::new(),
            hit_snapshot: Arc::new(RwLock::new(HitRegionSnapshot::default())),
            cursor: Point::new(-10000.0, -10000.0),
            modifiers: Modifiers::default(),
            hovered: None,
            pressed: None,
            focused: None,
            focus_visible: false,
            dragging_slider: None,
            dragging_scrollbar: None,
            hover_start: Instant::now(),
            clock: 0.0,
            active_theme: *init_bindings.theme(),
            tooltip_text: None,
            tooltip_alpha: Spring::new(0.0, SpringConfig::new(360.0, 28.0, 1.0)),
            tooltip_slide: Spring::new(5.0, SpringConfig::new(360.0, 28.0, 1.0)),
            tooltip_bg: init_bindings.theme().palette.bg_elevated,
            tooltip_border: init_bindings.theme().palette.border_strong,
            tooltip_fg: init_bindings.theme().palette.text_primary,
        }
    }

    fn root_locals_snapshot(&self) -> HashMap<String, UiValue> {
        self.tree
            .scope(self.tree.root_scope())
            .map(|f| f.locals.clone())
            .unwrap_or_default()
    }

    pub fn hit_snapshot(&self) -> Arc<RwLock<HitRegionSnapshot>> {
        self.hit_snapshot.clone()
    }

    pub fn viewport_rect(&self, name: &str) -> Option<Rect> {
        self.viewports.get(name).copied()
    }

    pub fn local_state(&self, name: &str) -> Option<&UiValue> {
        self.tree.resolve_local(self.tree.root_scope(), name)
    }

    pub fn set_local_state(&mut self, name: impl Into<String>, value: UiValue) {
        let name = name.into();
        let root_scope = self.tree.root_scope();
        self.tree.assign_local(root_scope, &name, value);
        self.dirty_local_keys.push(format!("state.{name}"));
        self.dirty_local_keys.push(name);
    }

    /// Number of nodes evaluated during the most recent `update` (for fine-grained diagnostics).
    pub fn last_synced_nodes(&self) -> usize {
        self.last_synced_nodes_count
    }

    /// Returns the desired OS mouse cursor icon for the current hover/drag state.
    pub fn cursor_icon(&self) -> CursorIcon {
        if self.dragging_slider.is_some() || self.dragging_scrollbar.is_some() {
            return CursorIcon::Grabbing;
        }
        let Some(hid) = self.hovered else {
            return CursorIcon::Default;
        };
        let Some(n) = self.tree.get(hid) else {
            return CursorIcon::Default;
        };
        if n.style.disabled {
            return CursorIcon::NotAllowed;
        }
        match &n.widget {
            WidgetKind::TextInput { .. } => CursorIcon::Text,
            WidgetKind::Slider { .. } => CursorIcon::Grab,
            WidgetKind::Custom { widget, .. } => widget.cursor_icon(),
            _ if n.is_interactive() => CursorIcon::Pointer,
            _ => CursorIcon::Default,
        }
    }

    pub fn on_modifiers(&mut self, modifiers: Modifiers) {
        self.modifiers = modifiers;
    }

    pub fn check_hot_reload(&mut self, bindings: &Bindings) -> bool {
        let Some(path) = self.source_path.as_ref() else {
            return false;
        };
        if self.last_watch_check.elapsed().as_millis() < 220 {
            return false;
        }
        self.last_watch_check = Instant::now();
        let Ok(mtime) = std::fs::metadata(path).and_then(|m| m.modified()) else {
            return false;
        };
        if self.last_mtime == Some(mtime) {
            return false;
        }
        self.last_mtime = Some(mtime);
        let Ok(src) = std::fs::read_to_string(path) else {
            return false;
        };
        match tessera_lang::parse(&src) {
            Ok(doc) => {
                self.doc = doc;
                self.components = collect_components(&self.doc);
                self.parse_error = None;
                self.hovered = None;
                self.pressed = None;
                self.focused = None;
                self.dragging_slider = None;
                self.dragging_scrollbar = None;
                let prev_locals = self.root_locals_snapshot();
                load_document(
                    &self.doc,
                    &mut self.tree,
                    bindings,
                    &self.components,
                    &self.registry,
                    Some(&prev_locals),
                );
                self.needs_full_sync = true;
                self.layout_dirty = true;
                true
            }
            Err(e) => {
                self.parse_error = Some(e.to_string());
                true
            }
        }
    }

    /// Headless / fallback update entry point (uses `FallbackTextMeasurer`).
    pub fn update(&mut self, dt: f32, viewport_size: Size, bindings: &Bindings) -> bool {
        let fallback = FallbackTextMeasurer;
        self.update_with_measurer(dt, viewport_size, bindings, &fallback)
    }

    /// Synchronizes ONLY dirty subscribed bindings (`O(changed_nodes)`), runs text-measured layout
    /// only when dirty, advances sparse per-node springs, and updates the `WM_NCHITTEST` snapshot.
    pub fn update_with_measurer(
        &mut self,
        dt: f32,
        viewport_size: Size,
        bindings: &Bindings,
        measurer: &dyn TextMeasurer,
    ) -> bool {
        self.clock += dt;
        self.last_synced_nodes_count = 0;

        let theme_changed = bindings.theme_version() != self.last_synced_theme_ver;
        if theme_changed {
            self.last_synced_theme_ver = bindings.theme_version();
            self.active_theme = *bindings.theme();
            if let Some(c) = bindings.get("theme.card").and_then(UiValue::as_color) {
                self.tooltip_bg = c;
            }
            if let Some(c) = bindings.get("theme.border_strong").and_then(UiValue::as_color) {
                self.tooltip_border = c;
            }
            if let Some(c) = bindings.get("theme.text").and_then(UiValue::as_color) {
                self.tooltip_fg = c;
            }
        }

        let mut animating = self.check_hot_reload(bindings);

        // Fine-grained reactive sync: touch ONLY nodes subscribed to keys that changed!
        let bindings_changed = bindings.version() != self.last_synced_bindings_ver;
        let locals_changed = !self.dirty_local_keys.is_empty();
        if self.needs_full_sync || bindings_changed || locals_changed || theme_changed {
            let dirty_keys: Option<Vec<String>> = if self.needs_full_sync {
                None
            } else if bindings_changed {
                bindings.changed_keys_since(self.last_synced_bindings_ver).map(|bkeys| {
                    let mut all: Vec<String> = bkeys.into_iter().map(str::to_string).collect();
                    all.extend(self.dirty_local_keys.drain(..));
                    all
                })
            } else {
                Some(std::mem::take(&mut self.dirty_local_keys))
            };

            let report = sync_dirty(
                &mut self.tree,
                bindings,
                dirty_keys.as_deref(),
                theme_changed,
                &self.components,
                &self.registry,
            );
            self.dirty_local_keys.clear();
            self.needs_full_sync = false;
            self.last_synced_bindings_ver = bindings.version();
            self.last_synced_nodes_count = report.synced_nodes;
            if report.layout_dirty {
                self.layout_dirty = true;
            }
        }

        let Some(root_id) = self.tree.root else {
            return animating;
        };

        // Step scroll & smooth_h springs BEFORE layout so heights/scroll glide cleanly
        let layout_springs_moved = self.step_layout_springs(root_id, dt);
        animating |= layout_springs_moved;

        let viewport_changed = (viewport_size.width - self.last_viewport.width).abs() > 0.01
            || (viewport_size.height - self.last_viewport.height).abs() > 0.01;

        if self.layout_dirty || viewport_changed || layout_springs_moved {
            self.last_viewport = viewport_size;
            self.layout_dirty = false;

            self.layout_node(
                root_id,
                Rect::new(0.0, 0.0, viewport_size.width, viewport_size.height),
                measurer,
            );

            self.viewports.clear();
            let mut window_buttons = Vec::new();
            let mut drag_rects = Vec::new();
            let mut interactive_rects = Vec::new();
            self.collect_metadata(
                root_id,
                false,
                &mut window_buttons,
                &mut drag_rects,
                &mut interactive_rects,
            );
            if let Ok(mut snap) = self.hit_snapshot.write() {
                snap.window_buttons = window_buttons;
                snap.drag_rects = drag_rects;
                snap.interactive_rects = interactive_rects;
            }
        }

        // Clip-aware & modal-blocking hover + smart tooltip detection
        let prev_hover = self.hovered;
        let found_hover = match self.find_hovered(root_id, self.cursor, None) {
            HitOutcome::Hit(h) => Some(h),
            _ => None,
        };
        let new_hover = found_hover.as_ref().map(|(id, _, _)| *id);
        if new_hover != prev_hover {
            self.hovered = new_hover;
            self.hover_start = Instant::now();
        }
        if let Some((_, Some(tip), rect)) = found_hover {
            if self.hover_start.elapsed().as_millis() >= 280 {
                self.tooltip_text = Some((tip, rect));
                self.tooltip_alpha.set_target(1.0);
                self.tooltip_slide.set_target(0.0);
            } else {
                self.tooltip_alpha.set_target(0.0);
                self.tooltip_slide.set_target(5.0);
                animating = true;
            }
        } else {
            self.tooltip_alpha.set_target(0.0);
            self.tooltip_slide.set_target(5.0);
        }
        animating |= self.tooltip_alpha.step(dt);
        animating |= self.tooltip_slide.step(dt);
        if self.tooltip_alpha.value < 0.01 && self.tooltip_alpha.target == 0.0 {
            self.tooltip_text = None;
        }

        // Step sparse per-node visual & control springs
        animating |= self.step_visual_springs(root_id, dt);
        if self.focused.is_some() {
            if let Some(fid) = self.focused {
                if matches!(
                    self.tree.get(fid).map(|n| &n.widget),
                    Some(WidgetKind::TextInput { .. })
                ) {
                    animating = true; // smooth blinking text caret
                }
            }
        }

        animating
    }

    pub fn on_pointer(&mut self, event: PointerEvent, bindings: &Bindings) -> (bool, Vec<ActionEvent>) {
        let fallback = FallbackTextMeasurer;
        self.on_pointer_measured(event, bindings, &fallback)
    }

    pub fn on_pointer_measured(
        &mut self,
        event: PointerEvent,
        bindings: &Bindings,
        measurer: &dyn TextMeasurer,
    ) -> (bool, Vec<ActionEvent>) {
        let mut actions = Vec::new();
        let Some(root_id) = self.tree.root else {
            return (false, actions);
        };

        match event {
            PointerEvent::Moved(pos) => {
                self.cursor = pos;
                if let Some(sid) = self.dragging_scrollbar {
                    self.drag_scrollbar_to(sid, pos.y);
                    return (true, actions);
                }
                if let Some(sid) = self.dragging_slider {
                    if let Some(act) = self.emit_slider_value(sid, pos.x, bindings) {
                        actions.push(act);
                    }
                    return (true, actions);
                }
                if let Some(hid) = self.hovered {
                    if let Some(n) = self.tree.get_mut(hid) {
                        let r = n.rect;
                        if let WidgetKind::Custom { widget, .. } = &mut n.widget {
                            if widget.on_pointer(event, r) {
                                return (true, actions);
                            }
                        }
                    }
                }
                (false, actions)
            }
            PointerEvent::Left => {
                self.cursor = Point::new(-10000.0, -10000.0);
                self.hovered = None;
                self.pressed = None;
                self.dragging_slider = None;
                self.dragging_scrollbar = None;
                (false, actions)
            }
            PointerEvent::Pressed {
                button: MouseButton::Left,
                position,
            } => {
                self.cursor = position;

                // Check draggable scrollbar thumb/track hit first.
                if let HitOutcome::Hit((sid, _)) = self.find_scrollable(root_id, position, None) {
                    if let Some(n) = self.tree.get(sid) {
                        if n.content_height > n.rect.height + 1.0 && position.x >= n.rect.right() - 10.0 {
                            self.dragging_scrollbar = Some(sid);
                            self.drag_scrollbar_to(sid, position.y);
                            return (true, actions);
                        }
                    }
                }

                match self.find_deepest_interactive(root_id, position, None) {
                    HitOutcome::Hit(hit_id) => {
                        self.pressed = Some(hit_id);
                        enum PressAction {
                            TextInput {
                                rect: Rect,
                                font_size: f32,
                                font_kind: FontKind,
                                has_icon: bool,
                                clearable: bool,
                                non_empty: bool,
                            },
                            Slider,
                            ToggleBool(bool),
                            Custom(Rect),
                            Other,
                        }
                        let action = match self.tree.get(hit_id) {
                            Some(n) => match &n.widget {
                                WidgetKind::TextInput {
                                    value,
                                    icon,
                                    clearable,
                                    ..
                                } => PressAction::TextInput {
                                    rect: n.rect,
                                    font_size: n.style.font_size,
                                    font_kind: n.style.font_kind,
                                    has_icon: icon.is_some(),
                                    clearable: *clearable,
                                    non_empty: !value.is_empty(),
                                },
                                WidgetKind::Slider { .. } => PressAction::Slider,
                                WidgetKind::Toggle { checked, .. }
                                | WidgetKind::Checkbox { checked, .. } => {
                                    PressAction::ToggleBool(!checked)
                                }
                                WidgetKind::Radio { selected, .. } => {
                                    PressAction::ToggleBool(!selected)
                                }
                                WidgetKind::Custom { .. } => PressAction::Custom(n.rect),
                                _ => PressAction::Other,
                            },
                            None => PressAction::Other,
                        };

                        match action {
                            PressAction::TextInput {
                                rect,
                                font_size,
                                font_kind,
                                has_icon,
                                clearable,
                                non_empty,
                            } => {
                                self.focused = Some(hit_id);
                                self.focus_visible = false;
                                // Clicking the right-hand clear button clears the input immediately.
                                if clearable && non_empty && position.x >= rect.right() - 28.0 {
                                    let (expr, scope) = if let Some(n) = self.tree.get_mut(hit_id) {
                                        if let WidgetKind::TextInput {
                                            value,
                                            cursor,
                                            select_all,
                                            ..
                                        } = &mut n.widget
                                        {
                                            value.clear();
                                            *cursor = 0;
                                            *select_all = false;
                                        }
                                        (n.on_change.clone(), n.scope)
                                    } else {
                                        (None, ScopeId(0))
                                    };
                                    if let Some(expr) = expr {
                                        self.execute_event_expr(
                                            &expr,
                                            scope,
                                            bindings,
                                            Some(UiValue::String(String::new())),
                                            &mut actions,
                                        );
                                    }
                                    return (true, actions);
                                }
                                let left_pad = if has_icon { 32.0 } else { 12.0 };
                                if let Some(n) = self.tree.get_mut(hit_id) {
                                    if let WidgetKind::TextInput {
                                        value,
                                        cursor,
                                        select_all,
                                        ..
                                    } = &mut n.widget
                                    {
                                        let local_x = (position.x - (rect.x + left_pad)).max(0.0);
                                        *cursor = measurer.hit_test_x(
                                            font_kind,
                                            value,
                                            font_size,
                                            local_x,
                                        );
                                        *select_all = false;
                                    }
                                }
                                return (true, actions);
                            }
                            PressAction::Slider => {
                                self.focused = Some(hit_id);
                                self.focus_visible = false;
                                self.dragging_slider = Some(hit_id);
                                if let Some(act) = self.emit_slider_value(hit_id, position.x, bindings)
                                {
                                    actions.push(act);
                                }
                                return (true, actions);
                            }
                            PressAction::ToggleBool(next_val) => {
                                self.focused = Some(hit_id);
                                self.focus_visible = false;
                                self.fire_node_change(
                                    hit_id,
                                    UiValue::Bool(next_val),
                                    bindings,
                                    &mut actions,
                                );
                                return (true, actions);
                            }
                            PressAction::Custom(r) => {
                                self.focused = Some(hit_id);
                                self.focus_visible = false;
                                if let Some(n) = self.tree.get_mut(hit_id) {
                                    if let WidgetKind::Custom { widget, .. } = &mut n.widget {
                                        widget.on_pointer(event, r);
                                    }
                                }
                                return (true, actions);
                            }
                            PressAction::Other => {
                                self.focused = None;
                                self.focus_visible = false;
                                return (true, actions);
                            }
                        }
                    }
                    HitOutcome::Blocked => {
                        self.focused = None;
                        return (true, actions);
                    }
                    HitOutcome::Miss => {
                        self.focused = None;
                        return (false, actions);
                    }
                }
            }
            PointerEvent::Released {
                button: MouseButton::Left,
                position,
            } => {
                self.cursor = position;
                self.dragging_slider = None;
                self.dragging_scrollbar = None;
                let Some(pid) = self.pressed.take() else {
                    return (false, actions);
                };
                if let Some(node) = self.tree.get(pid) {
                    if let WidgetKind::Custom { .. } = &node.widget {
                        let r = node.rect;
                        if let Some(n) = self.tree.get_mut(pid) {
                            if let WidgetKind::Custom { widget, .. } = &mut n.widget {
                                widget.on_pointer(event, r);
                            }
                        }
                    }
                }
                if let Some(node) = self.tree.get(pid) {
                    let is_click_widget = !matches!(
                        node.widget,
                        WidgetKind::Slider { .. }
                            | WidgetKind::Toggle { .. }
                            | WidgetKind::Checkbox { .. }
                            | WidgetKind::Radio { .. }
                            | WidgetKind::TextInput { .. }
                    );
                    if !node.style.disabled && is_click_widget && node.rect.contains(position) {
                        if let Some(expr) = node.on_click.clone() {
                            let scope = node.scope;
                            self.execute_event_expr(&expr, scope, bindings, None, &mut actions);
                        }
                    }
                    return (true, actions);
                }
                (false, actions)
            }
            PointerEvent::Wheel { delta_y, .. } => {
                if let HitOutcome::Hit((sid, max_scroll)) =
                    self.find_scrollable(root_id, self.cursor, None)
                {
                    if let Some(n) = self.tree.get_mut(sid) {
                        if let ControlAnim::Scroll { scroll_y } = &mut n.control_anim {
                            let next =
                                (scroll_y.target - delta_y * 1.45).clamp(0.0, max_scroll.max(0.0));
                            scroll_y.set_target(next);
                        }
                    }
                    return (true, actions);
                }
                (false, actions)
            }
            _ => (false, actions),
        }
    }

    fn drag_scrollbar_to(&mut self, sid: NodeId, cursor_y: f32) {
        if let Some(n) = self.tree.get_mut(sid) {
            let max_scroll = (n.content_height - n.rect.height).max(0.0);
            if max_scroll <= 0.0 || n.rect.height <= 1.0 {
                return;
            }
            let t = ((cursor_y - n.rect.y) / n.rect.height).clamp(0.0, 1.0);
            if let ControlAnim::Scroll { scroll_y } = &mut n.control_anim {
                scroll_y.set_target(t * max_scroll);
            }
        }
    }

    /// Processes IME composition/commit events for focused `TextInput` controls.
    pub fn on_ime(&mut self, event: ImeEvent, bindings: &Bindings) -> (bool, Vec<ActionEvent>) {
        let mut actions = Vec::new();
        let ImeEvent::Commit(text) = event else {
            return (false, actions);
        };
        if text.is_empty() {
            return (false, actions);
        }
        let Some(fid) = self.focused else {
            return (false, actions);
        };
        let (new_val, expr, scope) = {
            let Some(node) = self.tree.get_mut(fid) else {
                self.focused = None;
                return (false, actions);
            };
            let WidgetKind::TextInput {
                value,
                cursor,
                select_all,
                ..
            } = &mut node.widget
            else {
                return (false, actions);
            };
            let mut chars: Vec<char> = value.chars().collect();
            *cursor = (*cursor).min(chars.len());
            if *select_all {
                chars.clear();
                *cursor = 0;
                *select_all = false;
            }
            for ch in text.chars().filter(|c| !c.is_control()) {
                chars.insert(*cursor, ch);
                *cursor += 1;
            }
            let next: String = chars.into_iter().collect();
            *value = next.clone();
            (next, node.on_change.clone(), node.scope)
        };
        if let Some(expr) = expr {
            self.execute_event_expr(
                &expr,
                scope,
                bindings,
                Some(UiValue::String(new_val)),
                &mut actions,
            );
        }
        (true, actions)
    }

    /// Processes keyboard input: Tab/Shift+Tab focus navigation (with modal focus trap),
    /// Space/Enter activation on focused controls, and full `TextInput` editing.
    pub fn on_key(
        &mut self,
        key: Key,
        state: KeyState,
        bindings: &Bindings,
    ) -> (bool, Vec<ActionEvent>) {
        let mut actions = Vec::new();
        if state != KeyState::Pressed {
            return (false, actions);
        }

        // Tab / Shift+Tab focus traversal (trapped inside topmost modal if open)
        if key == Key::Tab {
            self.cycle_focus(!self.modifiers.shift);
            self.focus_visible = self.focused.is_some();
            return (true, actions);
        }

        let Some(fid) = self.focused else {
            return (false, actions);
        };
        if self.tree.get(fid).is_none() {
            self.focused = None;
            return (false, actions);
        }

        // CustomWidget keyboard forwarding
        if let Some(n) = self.tree.get_mut(fid) {
            if let WidgetKind::Custom { widget, .. } = &mut n.widget {
                if widget.on_key(key.clone(), state) {
                    return (true, actions);
                }
            }
        }

        // Non-TextInput focused widget keyboard activation (Space / Enter / Arrows / Escape)
        let is_text_input = matches!(
            self.tree.get(fid).map(|n| &n.widget),
            Some(WidgetKind::TextInput { .. })
        );
        if !is_text_input {
            match key {
                Key::Escape => {
                    let in_modal = self
                        .tree
                        .root
                        .and_then(|r| self.find_topmost_modal(r))
                        .is_some();
                    self.focused = None;
                    self.focus_visible = false;
                    // Allow Escape to bubble up to close an open modal/drawer cleanly.
                    return (!in_modal, actions);
                }
                Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown | Key::Home | Key::End => {
                    if let Some(n) = self.tree.get(fid) {
                        if let WidgetKind::Slider {
                            value,
                            min,
                            max,
                            step,
                            ..
                        } = n.widget
                        {
                            let range = (max - min).max(1e-5);
                            let inc = if step > 0.0 {
                                step
                            } else {
                                range * 0.02
                            };
                            let mult = if self.modifiers.shift { 5.0 } else { 1.0 };
                            let next = match key {
                                Key::ArrowLeft | Key::ArrowDown => (value - inc * mult).clamp(min, max),
                                Key::ArrowRight | Key::ArrowUp => (value + inc * mult).clamp(min, max),
                                Key::Home => min,
                                Key::End => max,
                                _ => value,
                            };
                            self.fire_node_change(
                                fid,
                                UiValue::Number(next as f64),
                                bindings,
                                &mut actions,
                            );
                            return (true, actions);
                        }
                    }
                    return (false, actions);
                }
                Key::Space | Key::Enter => {
                    if let Some(n) = self.tree.get(fid) {
                        match &n.widget {
                            WidgetKind::Toggle { checked, .. }
                            | WidgetKind::Checkbox { checked, .. } => {
                                let next = !*checked;
                                self.fire_node_change(
                                    fid,
                                    UiValue::Bool(next),
                                    bindings,
                                    &mut actions,
                                );
                                return (true, actions);
                            }
                            WidgetKind::Radio { selected, .. } => {
                                let next = !*selected;
                                self.fire_node_change(
                                    fid,
                                    UiValue::Bool(next),
                                    bindings,
                                    &mut actions,
                                );
                                return (true, actions);
                            }
                            _ => {
                                if let Some(expr) = n.on_click.clone() {
                                    let scope = n.scope;
                                    self.execute_event_expr(
                                        &expr,
                                        scope,
                                        bindings,
                                        None,
                                        &mut actions,
                                    );
                                    return (true, actions);
                                }
                            }
                        }
                    }
                    return (false, actions);
                }
                _ => return (false, actions),
            }
        }

        // Full TextInput keyboard editing
        let (changed, new_val, expr, scope) = {
            let Some(node) = self.tree.get_mut(fid) else {
                self.focused = None;
                return (false, actions);
            };
            let WidgetKind::TextInput {
                value,
                cursor,
                select_all,
                ..
            } = &mut node.widget
            else {
                return (false, actions);
            };

            let mut chars: Vec<char> = value.chars().collect();
            *cursor = (*cursor).min(chars.len());
            let mut changed = false;

            match key {
                Key::Escape => {
                    self.focused = None;
                    self.focus_visible = false;
                    return (true, actions);
                }
                Key::Home => {
                    *select_all = false;
                    *cursor = 0;
                    return (true, actions);
                }
                Key::End => {
                    *select_all = false;
                    *cursor = chars.len();
                    return (true, actions);
                }
                Key::ArrowLeft => {
                    *select_all = false;
                    if *cursor > 0 {
                        *cursor -= 1;
                    }
                    return (true, actions);
                }
                Key::ArrowRight => {
                    *select_all = false;
                    if *cursor < chars.len() {
                        *cursor += 1;
                    }
                    return (true, actions);
                }
                Key::Character(ref s) if self.modifiers.ctrl && s.eq_ignore_ascii_case("a") => {
                    *select_all = true;
                    *cursor = chars.len();
                    return (true, actions);
                }
                Key::Backspace => {
                    if *select_all {
                        chars.clear();
                        *cursor = 0;
                        *select_all = false;
                        changed = true;
                    } else if self.modifiers.ctrl && *cursor > 0 {
                        let mut i = *cursor;
                        while i > 0 && chars[i - 1].is_whitespace() {
                            i -= 1;
                        }
                        while i > 0 && !chars[i - 1].is_whitespace() {
                            i -= 1;
                        }
                        chars.drain(i..*cursor);
                        *cursor = i;
                        changed = true;
                    } else if *cursor > 0 {
                        chars.remove(*cursor - 1);
                        *cursor -= 1;
                        changed = true;
                    }
                }
                Key::Delete => {
                    if *select_all {
                        chars.clear();
                        *cursor = 0;
                        *select_all = false;
                        changed = true;
                    } else if *cursor < chars.len() {
                        chars.remove(*cursor);
                        changed = true;
                    }
                }
                Key::Space => {
                    if *select_all {
                        chars.clear();
                        *cursor = 0;
                        *select_all = false;
                    }
                    chars.insert(*cursor, ' ');
                    *cursor += 1;
                    changed = true;
                }
                Key::Character(s) if !self.modifiers.ctrl && !self.modifiers.alt => {
                    let printable: Vec<char> = s.chars().filter(|c| !c.is_control()).collect();
                    if !printable.is_empty() {
                        if *select_all {
                            chars.clear();
                            *cursor = 0;
                            *select_all = false;
                        }
                        for ch in printable {
                            chars.insert(*cursor, ch);
                            *cursor += 1;
                        }
                        changed = true;
                    }
                }
                _ => return (false, actions),
            }

            if changed {
                let next: String = chars.into_iter().collect();
                *value = next.clone();
                (true, next, node.on_change.clone(), node.scope)
            } else {
                (false, String::new(), None, node.scope)
            }
        };

        if changed {
            if let Some(expr) = expr {
                self.execute_event_expr(
                    &expr,
                    scope,
                    bindings,
                    Some(UiValue::String(new_val)),
                    &mut actions,
                );
            }
            return (true, actions);
        }
        (false, actions)
    }

    fn cycle_focus(&mut self, forward: bool) {
        let Some(root_id) = self.tree.root else {
            return;
        };
        let trap_root = self.find_topmost_modal(root_id).unwrap_or(root_id);
        let mut focusables = Vec::new();
        self.collect_focusables(trap_root, &mut focusables);
        if focusables.is_empty() {
            self.focused = None;
            return;
        }
        let next = match self.focused.and_then(|f| focusables.iter().position(|&id| id == f)) {
            Some(idx) => {
                if forward {
                    focusables[(idx + 1) % focusables.len()]
                } else {
                    focusables[(idx + focusables.len() - 1) % focusables.len()]
                }
            }
            None => {
                if forward {
                    focusables[0]
                } else {
                    *focusables.last().unwrap()
                }
            }
        };
        self.focused = Some(next);
    }

    fn find_topmost_modal(&self, id: NodeId) -> Option<NodeId> {
        let n = self.tree.get(id)?;
        for &c in n.children.iter().rev() {
            if let Some(m) = self.find_topmost_modal(c) {
                return Some(m);
            }
        }
        if !n.is_transparent_container() && node_blocks_pointer(n) {
            Some(id)
        } else {
            None
        }
    }

    fn collect_focusables(&self, id: NodeId, out: &mut Vec<NodeId>) {
        let Some(n) = self.tree.get(id) else {
            return;
        };
        if !n.is_transparent_container() && n.is_focusable() {
            out.push(id);
        }
        for &c in &n.children {
            self.collect_focusables(c, out);
        }
    }

    fn fire_node_change(
        &mut self,
        id: NodeId,
        val: UiValue,
        bindings: &Bindings,
        actions: &mut Vec<ActionEvent>,
    ) {
        let Some(n) = self.tree.get(id) else {
            return;
        };
        let on_change = n.on_change.clone();
        let on_click = n.on_click.clone();
        let scope = n.scope;
        if let Some(expr) = on_change {
            self.execute_event_expr(&expr, scope, bindings, Some(val), actions);
        } else if let Some(expr) = on_click {
            self.execute_event_expr(&expr, scope, bindings, None, actions);
        }
    }

    fn emit_slider_value(
        &mut self,
        id: NodeId,
        cursor_x: f32,
        bindings: &Bindings,
    ) -> Option<ActionEvent> {
        let n = self.tree.get(id)?;
        let WidgetKind::Slider { min, max, step, .. } = n.widget else {
            return None;
        };
        let track_x = n.rect.x + n.layout.pad_x;
        let track_w = (n.rect.width - n.layout.pad_x * 2.0).max(1.0);
        let t = ((cursor_x - track_x) / track_w).clamp(0.0, 1.0);
        let mut val = min + (max - min) * t;
        if step > 0.0 {
            val = (val / step).round() * step;
        }
        val = val.clamp(min, max);
        let expr = n.on_change.clone()?;
        let scope = n.scope;
        let mut actions = Vec::new();
        self.execute_event_expr(
            &expr,
            scope,
            bindings,
            Some(UiValue::Number(val as f64)),
            &mut actions,
        );
        actions.into_iter().next()
    }

    fn execute_event_expr(
        &mut self,
        expr: &Expr,
        scope: ScopeId,
        bindings: &Bindings,
        injected_value: Option<UiValue>,
        actions: &mut Vec<ActionEvent>,
    ) {
        match expr {
            Expr::Assign { target, value } => {
                let val = if matches!(value.as_ref(), Expr::Ident(s) if s == "value") {
                    injected_value.unwrap_or_else(|| eval_expr(value, &self.tree, scope, bindings))
                } else {
                    eval_expr(value, &self.tree, scope, bindings)
                };
                let name = match target.as_ref() {
                    Expr::Ident(s) => Some(s.clone()),
                    Expr::Path(parts) if parts.len() == 2 && parts[0] == "state" => {
                        Some(parts[1].clone())
                    }
                    _ => None,
                };
                if let Some(name) = name {
                    self.tree.assign_local(scope, &name, val);
                    self.dirty_local_keys.push(format!("state.{name}"));
                    self.dirty_local_keys.push(name);
                }
            }
            Expr::Call { callee, args } => {
                let name = expr_to_path(callee);
                let mut eval_args: Vec<UiValue> = args
                    .iter()
                    .map(|a| {
                        if matches!(&a.value, Expr::Ident(s) if s == "value") {
                            if let Some(v) = &injected_value {
                                return v.clone();
                            }
                        }
                        eval_expr(&a.value, &self.tree, scope, bindings)
                    })
                    .collect();
                if eval_args.is_empty() {
                    if let Some(v) = injected_value {
                        eval_args.push(v);
                    }
                }
                actions.push(ActionEvent {
                    name,
                    args: eval_args,
                });
            }
            _ => {}
        }
    }

    fn step_layout_springs(&mut self, id: NodeId, dt: f32) -> bool {
        let mut moving = false;
        let children = if let Some(n) = self.tree.get_mut(id) {
            match &mut n.control_anim {
                ControlAnim::Scroll { scroll_y } => {
                    moving |= scroll_y.step(dt);
                }
                ControlAnim::SmoothHeight { height, init } => {
                    if let Some(target_h) = n.layout.h {
                        if !*init {
                            height.snap(target_h);
                            *init = true;
                        } else {
                            height.set_target(target_h);
                            moving |= height.step(dt);
                        }
                    }
                }
                _ => {}
            }
            n.children.clone()
        } else {
            return false;
        };
        for c in children {
            moving |= self.step_layout_springs(c, dt);
        }
        moving
    }

    fn effective_height(&self, id: NodeId) -> Option<f32> {
        let n = self.tree.get(id)?;
        if let ControlAnim::SmoothHeight { height, init: true } = &n.control_anim {
            Some(height.value.max(0.0))
        } else {
            n.layout.h
        }
    }

    fn layout_node(&mut self, id: NodeId, bounds: Rect, measurer: &dyn TextMeasurer) {
        let (widget_disc, pad_x, pad_y, gap, align, cols, row_h, scrollable, scroll_y) = {
            let Some(n) = self.tree.get_mut(id) else {
                return;
            };
            n.rect = bounds;
            let scroll_y = match &n.control_anim {
                ControlAnim::Scroll { scroll_y } => scroll_y.value,
                _ => 0.0,
            };
            (
                layout_mode_of(&n.widget),
                n.layout.pad_x,
                n.layout.pad_y,
                n.layout.gap,
                n.layout.align,
                n.layout.cols,
                n.layout.row_h,
                n.layout.scrollable,
                scroll_y,
            )
        };

        let right_scroll_pad = if scrollable { 10.0 } else { 0.0 };
        let inner = Rect::new(
            bounds.x + pad_x,
            bounds.y + pad_y,
            (bounds.width - pad_x * 2.0 - right_scroll_pad).max(0.0),
            (bounds.height - pad_y * 2.0).max(0.0),
        );

        let vis_children = self.tree.visual_children(id);
        let count = vis_children.len();
        if count == 0 {
            if let Some(n) = self.tree.get_mut(id) {
                n.content_height = bounds.height;
            }
            return;
        }

        match widget_disc {
            ContainerLayout::Row => {
                let total_gap = gap * (count.saturating_sub(1) as f32);
                let mut fixed_w = 0.0f32;
                let mut total_grow = 0.0f32;
                let mut intrinsic: Vec<f32> = Vec::with_capacity(count);
                for &cid in &vis_children {
                    let Some(c) = self.tree.get(cid) else {
                        intrinsic.push(0.0);
                        continue;
                    };
                    if c.layout.grow > 0.0 {
                        total_grow += c.layout.grow;
                        intrinsic.push(0.0);
                    } else {
                        let cw = c
                            .layout
                            .w
                            .unwrap_or_else(|| self.estimate_width(cid, measurer))
                            .max(c.layout.min_w);
                        fixed_w += cw;
                        intrinsic.push(cw);
                    }
                }
                let avail = (inner.width - fixed_w - total_gap).max(0.0);
                let mut x = inner.x;
                for (i, &cid) in vis_children.iter().enumerate() {
                    let (grow, min_w, h_opt, min_h) = match self.tree.get(cid) {
                        Some(c) => (
                            c.layout.grow,
                            c.layout.min_w,
                            self.effective_height(cid),
                            c.layout.min_h,
                        ),
                        None => continue,
                    };
                    let cw = if grow > 0.0 && total_grow > 0.0 {
                        (avail * (grow / total_grow)).max(min_w)
                    } else {
                        intrinsic[i]
                    };
                    let ch = h_opt.unwrap_or(inner.height).min(inner.height).max(min_h);
                    let cy = match align {
                        AlignKind::Center => inner.y + (inner.height - ch) * 0.5,
                        AlignKind::End => inner.bottom() - ch,
                        _ => inner.y,
                    };
                    let final_h =
                        if h_opt.is_none() && matches!(align, AlignKind::Stretch | AlignKind::Start) {
                            inner.height
                        } else {
                            ch
                        };
                    self.layout_node(cid, Rect::new(x, cy, cw, final_h), measurer);
                    x += cw + gap;
                }
                if let Some(n) = self.tree.get_mut(id) {
                    n.content_height = bounds.height;
                }
            }
            ContainerLayout::Stack => {
                for &cid in &vis_children {
                    let (w_opt, h_opt, min_w, min_h, anchor, offset) = match self.tree.get(cid) {
                        Some(c) => (
                            c.layout.w,
                            self.effective_height(cid),
                            c.layout.min_w,
                            c.layout.min_h,
                            c.layout.anchor,
                            c.layout.offset,
                        ),
                        None => continue,
                    };
                    let cw = w_opt.unwrap_or(inner.width).max(min_w);
                    let ch = h_opt.unwrap_or(inner.height).max(min_h);
                    let (mut cx, mut cy, fw, fh) = match anchor {
                        AnchorKind::Fill => (inner.x, inner.y, inner.width, inner.height),
                        AnchorKind::TopLeft => (inner.x, inner.y, cw, ch),
                        AnchorKind::TopCenter => {
                            (inner.x + (inner.width - cw) * 0.5, inner.y, cw, ch)
                        }
                        AnchorKind::TopRight => (inner.right() - cw, inner.y, cw, ch),
                        AnchorKind::CenterLeft => {
                            (inner.x, inner.y + (inner.height - ch) * 0.5, cw, ch)
                        }
                        AnchorKind::Center => (
                            inner.x + (inner.width - cw) * 0.5,
                            inner.y + (inner.height - ch) * 0.5,
                            cw,
                            ch,
                        ),
                        AnchorKind::CenterRight => {
                            (inner.right() - cw, inner.y + (inner.height - ch) * 0.5, cw, ch)
                        }
                        AnchorKind::BottomLeft => (inner.x, inner.bottom() - ch, cw, ch),
                        AnchorKind::BottomCenter => {
                            (inner.x + (inner.width - cw) * 0.5, inner.bottom() - ch, cw, ch)
                        }
                        AnchorKind::BottomRight => (inner.right() - cw, inner.bottom() - ch, cw, ch),
                    };
                    cx += offset.0;
                    cy += offset.1;
                    self.layout_node(cid, Rect::new(cx, cy, fw, fh), measurer);
                }
                if let Some(n) = self.tree.get_mut(id) {
                    n.content_height = bounds.height;
                }
            }
            ContainerLayout::Grid => {
                let cols = cols.max(1);
                let cell_w = ((inner.width - gap * (cols as f32 - 1.0)) / cols as f32).max(1.0);
                let row_h = row_h.max(16.0);
                for (i, &cid) in vis_children.iter().enumerate() {
                    let cx = i % cols;
                    let cy = i / cols;
                    let ch = self.effective_height(cid).unwrap_or(row_h);
                    let r = Rect::new(
                        inner.x + cx as f32 * (cell_w + gap),
                        inner.y - scroll_y + cy as f32 * (row_h + gap),
                        cell_w,
                        ch,
                    );
                    self.layout_node(cid, r, measurer);
                }
                let rows = count.div_ceil(cols) as f32;
                if let Some(n) = self.tree.get_mut(id) {
                    n.content_height = rows * (row_h + gap) + pad_y * 2.0;
                }
            }
            ContainerLayout::Col => {
                let total_gap = gap * (count.saturating_sub(1) as f32);
                let mut fixed_h = 0.0f32;
                let mut total_grow = 0.0f32;
                let mut intrinsic: Vec<f32> = Vec::with_capacity(count);
                for &cid in &vis_children {
                    let Some(c) = self.tree.get(cid) else {
                        intrinsic.push(0.0);
                        continue;
                    };
                    if c.layout.grow > 0.0 && !scrollable {
                        total_grow += c.layout.grow;
                        intrinsic.push(0.0);
                    } else {
                        let child_w = c.layout.w.unwrap_or(inner.width).min(inner.width).max(c.layout.min_w);
                        let ch = self
                            .effective_height(cid)
                            .unwrap_or_else(|| self.estimate_height(cid, child_w, measurer))
                            .max(c.layout.min_h);
                        fixed_h += ch;
                        intrinsic.push(ch);
                    }
                }
                let avail = (inner.height - fixed_h - total_gap).max(0.0);
                let mut y = inner.y - scroll_y;
                for (i, &cid) in vis_children.iter().enumerate() {
                    let (grow, min_h, w_opt, min_w) = match self.tree.get(cid) {
                        Some(c) => (c.layout.grow, c.layout.min_h, c.layout.w, c.layout.min_w),
                        None => continue,
                    };
                    let ch = if grow > 0.0 && total_grow > 0.0 && !scrollable {
                        (avail * (grow / total_grow)).max(min_h)
                    } else {
                        intrinsic[i]
                    };
                    let cw = w_opt.unwrap_or(inner.width).min(inner.width).max(min_w);
                    let cx = match align {
                        AlignKind::Center => inner.x + (inner.width - cw) * 0.5,
                        AlignKind::End => inner.right() - cw,
                        _ => inner.x,
                    };
                    self.layout_node(cid, Rect::new(cx, y, cw, ch), measurer);
                    y += ch + gap;
                }
                if let Some(n) = self.tree.get_mut(id) {
                    n.content_height = fixed_h + total_gap + pad_y * 2.0;
                }
            }
        }
    }

    fn estimate_width(&self, id: NodeId, measurer: &dyn TextMeasurer) -> f32 {
        let Some(n) = self.tree.get(id) else {
            return 0.0;
        };
        if let Some(w) = n.layout.w {
            return w;
        }
        match &n.widget {
            WidgetKind::Text { content } => {
                let text_w = measurer.measure_width(n.style.font_kind, content, n.style.font_size);
                text_w.ceil() + n.layout.pad_x * 2.0 + 4.0
            }
            WidgetKind::Badge { content, dot } => {
                let text_w = measurer.measure_width(n.style.font_kind, content, n.style.font_size);
                let dot_w = if *dot { 11.0 } else { 0.0 };
                text_w.ceil() + n.layout.pad_x * 2.0 + dot_w + 4.0
            }
            WidgetKind::Button {
                label,
                icon,
                loading,
            } => {
                let text_w = measurer.measure_width(n.style.font_kind, label, n.style.font_size);
                let lead_w = if icon.is_some() || *loading { 20.0 } else { 0.0 };
                text_w.ceil() + n.layout.pad_x * 2.0 + lead_w + 4.0
            }
            WidgetKind::Custom { widget, .. } => {
                widget.measure(BoxConstraints::UNBOUNDED, measurer).width
            }
            WidgetKind::IconButton { .. } => 32.0,
            WidgetKind::Icon { .. } => 20.0,
            WidgetKind::Divider => 1.0,
            WidgetKind::Row | WidgetKind::Segmented => {
                let kids = self.tree.visual_children(id);
                if kids.is_empty() {
                    n.layout.pad_x * 2.0
                } else {
                    let sum: f32 = kids
                        .iter()
                        .map(|&c| self.estimate_width(c, measurer))
                        .sum();
                    let gaps = n.layout.gap * kids.len().saturating_sub(1) as f32;
                    sum + gaps + n.layout.pad_x * 2.0
                }
            }
            WidgetKind::Col | WidgetKind::Surface | WidgetKind::Stack => {
                let kids = self.tree.visual_children(id);
                let max_c = kids
                    .iter()
                    .map(|&c| self.estimate_width(c, measurer))
                    .fold(0.0f32, f32::max);
                (max_c + n.layout.pad_x * 2.0).max(24.0)
            }
            _ => 120.0,
        }
    }

    fn estimate_height(&self, id: NodeId, avail_w: f32, measurer: &dyn TextMeasurer) -> f32 {
        let Some(n) = self.tree.get(id) else {
            return 0.0;
        };
        if let Some(h) = self.effective_height(id) {
            return h;
        }
        let inner_w = (avail_w - n.layout.pad_x * 2.0).max(0.0);
        match &n.widget {
            WidgetKind::Text { content } => {
                if n.style.wrap && inner_w > 4.0 {
                    let metrics = measurer.measure_text(
                        n.style.font_kind,
                        content,
                        n.style.font_size,
                        Some(inner_w),
                    );
                    metrics.size.height.max(n.style.font_size + 6.0)
                } else {
                    n.style.font_size + 6.0
                }
            }
            WidgetKind::Custom { widget, .. } => {
                let c = BoxConstraints::loose(Size::new(avail_w.max(0.0), f32::INFINITY));
                widget.measure(c, measurer).height
            }
            WidgetKind::Button { .. } => n.style.font_size + n.layout.pad_y * 2.0 + 4.0,
            WidgetKind::Badge { .. } => n.style.font_size + n.layout.pad_y * 2.0 + 2.0,
            WidgetKind::Slider { .. } => 36.0,
            WidgetKind::Toggle { .. } | WidgetKind::Checkbox { .. } | WidgetKind::Radio { .. } => {
                26.0
            }
            WidgetKind::Progress { .. } => 30.0,
            WidgetKind::TextInput { .. } => 34.0,
            WidgetKind::Divider => 1.0,
            WidgetKind::Grid => {
                let kids = self.tree.visual_children(id);
                let cols = n.layout.cols.max(1);
                let rows = kids.len().div_ceil(cols).max(1) as f32;
                rows * (n.layout.row_h.max(20.0) + n.layout.gap) + n.layout.pad_y * 2.0
            }
            WidgetKind::Row | WidgetKind::Segmented => {
                let kids = self.tree.visual_children(id);
                kids.iter()
                    .map(|&c| self.estimate_height(c, inner_w, measurer))
                    .fold(24.0f32, f32::max)
                    + n.layout.pad_y * 2.0
            }
            _ => {
                let kids = self.tree.visual_children(id);
                if kids.is_empty() {
                    28.0
                } else {
                    let sum: f32 = kids
                        .iter()
                        .map(|&c| self.estimate_height(c, inner_w, measurer))
                        .sum();
                    sum + n.layout.gap * kids.len().saturating_sub(1) as f32 + n.layout.pad_y * 2.0
                }
            }
        }
    }

    fn step_visual_springs(&mut self, id: NodeId, dt: f32) -> bool {
        let mut moving = false;
        let is_hover = self.hovered == Some(id);
        let is_press = self.pressed == Some(id);
        let is_focus = self.focused == Some(id);

        let seg_target: Option<(f32, f32)> = self.tree.get(id).and_then(|n| {
            if matches!(n.widget, WidgetKind::Segmented) {
                let parent_x = n.rect.x;
                let kids = self.tree.visual_children(id);
                kids.into_iter().find_map(|cid| {
                    let c = self.tree.get(cid)?;
                    if c.style.active {
                        Some((c.rect.x - parent_x, c.rect.right() - parent_x))
                    } else {
                        None
                    }
                })
            } else {
                None
            }
        });

        let children = if let Some(n) = self.tree.get_mut(id) {
            // Only drive VisualAnim on nodes that actually have one (sparse!).
            if let Some(anim) = n.visual_anim.as_deref_mut() {
                let mut target_bg = n.style.bg;
                let mut target_border = n.style.border_color;
                let mut target_fg = n.style.fg;
                let mut target_scale = 1.0f32;
                let mut target_oy = 0.0f32;

                if n.style.active {
                    if let Some(c) = n.style.active_style.bg {
                        target_bg = c;
                    }
                    if let Some(c) = n.style.active_style.border_color {
                        target_border = c;
                    }
                    if let Some(c) = n.style.active_style.color {
                        target_fg = c;
                    }
                }
                if is_hover && !n.style.disabled {
                    if !n.style.active {
                        if let Some(c) = n.style.hover.bg {
                            target_bg = c;
                        }
                        if let Some(c) = n.style.hover.border_color {
                            target_border = c;
                        }
                        if let Some(c) = n.style.hover.color {
                            target_fg = c;
                        }
                    } else if target_bg.a > 0.05 {
                        target_bg = target_bg.lerp(Color::WHITE, 0.06);
                    }
                    if let Some(s) = n.style.hover.scale {
                        target_scale = s;
                    }
                    if let Some(oy) = n.style.hover.offset_y {
                        target_oy = oy;
                    }
                }
                if is_press && !n.style.disabled {
                    if let Some(c) = n.style.press.bg {
                        target_bg = c;
                    }
                    if let Some(s) = n.style.press.scale {
                        target_scale = s;
                    }
                    if let Some(oy) = n.style.press.offset_y {
                        target_oy = oy;
                    }
                }

                let (_, m_bg) = anim.bg.drive(target_bg, dt);
                let (_, m_bd) = anim.border.drive(target_border, dt);
                let (_, m_fg) = anim.fg.drive(target_fg, dt);
                moving |= m_bg | m_bd | m_fg;

                anim.scale.set_target(target_scale);
                moving |= anim.scale.step(dt);

                anim.offset_y.set_target(target_oy);
                moving |= anim.offset_y.step(dt);

                anim.hover_t
                    .set_target(if is_hover && !n.style.disabled { 1.0 } else { 0.0 });
                moving |= anim.hover_t.step(dt);

                let show_focus = is_focus
                    && (self.focus_visible
                        || matches!(n.widget, WidgetKind::TextInput { .. }));
                anim.focus_t.set_target(if show_focus { 1.0 } else { 0.0 });
                moving |= anim.focus_t.step(dt);

                if n.style.enter {
                    anim.enter_x.set_target(0.0);
                    anim.enter_y.set_target(0.0);
                    anim.enter_scale.set_target(1.0);
                    anim.enter_alpha.set_target(1.0);
                    moving |= anim.enter_x.step(dt);
                    moving |= anim.enter_y.step(dt);
                    moving |= anim.enter_scale.step(dt);
                    moving |= anim.enter_alpha.step(dt);
                }
            }

            if let Some((tl, tr)) = seg_target {
                moving |= n.control_anim.drive_tab_indicator(tl, tr, dt);
            }

            match &mut n.widget {
                WidgetKind::Button { loading: true, .. } => {
                    moving = true;
                }
                WidgetKind::Slider { value, min, max, .. }
                | WidgetKind::Progress { value, min, max, .. } => {
                    let t = ((*value - *min) / (*max - *min).max(1e-5)).clamp(0.0, 1.0);
                    if let ControlAnim::Scalar { value: sp, init } = &mut n.control_anim {
                        if !*init {
                            sp.snap(t);
                            *init = true;
                        } else {
                            sp.set_target(t);
                            moving |= sp.step(dt);
                        }
                    }
                }
                WidgetKind::Toggle { checked, .. } | WidgetKind::Checkbox { checked, .. } => {
                    let on = *checked;
                    moving |= drive_bool_spring(&mut n.control_anim, &n.style.motion, on, dt);
                }
                WidgetKind::Radio { selected, .. } => {
                    let on = *selected;
                    moving |= drive_bool_spring(&mut n.control_anim, &n.style.motion, on, dt);
                }
                WidgetKind::Custom { widget, .. } => {
                    moving |= widget.tick(dt);
                }
                _ => {}
            }

            n.children.clone()
        } else {
            return false;
        };

        for c in children {
            moving |= self.step_visual_springs(c, dt);
        }
        moving
    }

    fn collect_metadata(
        &mut self,
        id: NodeId,
        parent_draggable: bool,
        window_buttons: &mut Vec<(Rect, HitTestRegion)>,
        drag_rects: &mut Vec<Rect>,
        interactive_rects: &mut Vec<Rect>,
    ) {
        let Some(n) = self.tree.get(id) else {
            return;
        };
        if let WidgetKind::Viewport { name } = &n.widget {
            self.viewports.insert(name.clone(), n.rect);
        }
        if let Some(role) = n.layout.window_role {
            window_buttons.push((n.rect, role));
        }
        let this_drag = n.layout.draggable.unwrap_or(parent_draggable);
        if n.layout.draggable == Some(true) {
            drag_rects.push(n.rect);
        }
        if n.is_interactive() {
            interactive_rects.push(n.rect);
        }
        let children = n.children.clone();
        for c in children {
            self.collect_metadata(c, this_drag, window_buttons, drag_rects, interactive_rects);
        }
    }

    fn find_hovered(
        &self,
        id: NodeId,
        cursor: Point,
        clip: Option<Rect>,
    ) -> HitOutcome<(NodeId, Option<String>, Rect)> {
        let Some(n) = self.tree.get(id) else {
            return HitOutcome::Miss;
        };
        if !n.is_transparent_container() {
            if let Some(c) = clip {
                if !c.contains(cursor) {
                    return HitOutcome::Miss;
                }
            }
            if !n.rect.contains(cursor) {
                return HitOutcome::Miss;
            }
        }
        let next_clip = if !n.is_transparent_container() && (n.layout.clip || n.layout.scrollable) {
            Some(intersect_opt_rect(clip, n.rect))
        } else {
            clip
        };

        for &c in n.children.iter().rev() {
            match self.find_hovered(c, cursor, next_clip) {
                HitOutcome::Hit(h) => return HitOutcome::Hit(h),
                HitOutcome::Blocked => return HitOutcome::Blocked,
                HitOutcome::Miss => {}
            }
        }

        if !n.is_transparent_container() {
            if n.is_interactive() || n.style.tooltip.is_some() || n.style.disabled {
                return HitOutcome::Hit((id, n.style.tooltip.clone(), n.rect));
            }
            if node_blocks_pointer(n) {
                return HitOutcome::Blocked;
            }
        }
        HitOutcome::Miss
    }

    fn find_deepest_interactive(
        &self,
        id: NodeId,
        pos: Point,
        clip: Option<Rect>,
    ) -> HitOutcome<NodeId> {
        let Some(n) = self.tree.get(id) else {
            return HitOutcome::Miss;
        };
        if !n.is_transparent_container() {
            if let Some(c) = clip {
                if !c.contains(pos) {
                    return HitOutcome::Miss;
                }
            }
            if !n.rect.contains(pos) {
                return HitOutcome::Miss;
            }
        }
        let next_clip = if !n.is_transparent_container() && (n.layout.clip || n.layout.scrollable) {
            Some(intersect_opt_rect(clip, n.rect))
        } else {
            clip
        };

        for &c in n.children.iter().rev() {
            match self.find_deepest_interactive(c, pos, next_clip) {
                HitOutcome::Hit(hit) => return HitOutcome::Hit(hit),
                HitOutcome::Blocked => return HitOutcome::Blocked,
                HitOutcome::Miss => {}
            }
        }

        if !n.is_transparent_container() {
            if n.is_interactive() {
                return HitOutcome::Hit(id);
            }
            if node_blocks_pointer(n) {
                return HitOutcome::Blocked;
            }
        }
        HitOutcome::Miss
    }

    fn find_scrollable(
        &self,
        id: NodeId,
        pos: Point,
        clip: Option<Rect>,
    ) -> HitOutcome<(NodeId, f32)> {
        let Some(n) = self.tree.get(id) else {
            return HitOutcome::Miss;
        };
        if !n.is_transparent_container() {
            if let Some(c) = clip {
                if !c.contains(pos) {
                    return HitOutcome::Miss;
                }
            }
            if !n.rect.contains(pos) {
                return HitOutcome::Miss;
            }
        }
        let next_clip = if !n.is_transparent_container() && (n.layout.clip || n.layout.scrollable) {
            Some(intersect_opt_rect(clip, n.rect))
        } else {
            clip
        };

        for &c in n.children.iter().rev() {
            match self.find_scrollable(c, pos, next_clip) {
                HitOutcome::Hit(found) => return HitOutcome::Hit(found),
                HitOutcome::Blocked => return HitOutcome::Blocked,
                HitOutcome::Miss => {}
            }
        }

        if !n.is_transparent_container() {
            if n.layout.scrollable && n.content_height > n.rect.height {
                return HitOutcome::Hit((id, n.content_height - n.rect.height));
            }
            if node_blocks_pointer(n) {
                return HitOutcome::Blocked;
            }
        }
        HitOutcome::Miss
    }

    /// Renders the retained `UiTree` with smooth springs, elastic indicators, and smart tooltips.
    pub fn render<F>(
        &self,
        painter: &mut Painter<'_>,
        shaders: &HashMap<String, ShaderId>,
        mut viewport_painter: F,
    ) where
        F: FnMut(&str, Rect, &mut Painter<'_>),
    {
        if let Some(root_id) = self.tree.root {
            self.render_node(root_id, Point::ZERO, 1.0, painter, shaders, &mut viewport_painter);
        }

        if let Some(err) = &self.parse_error {
            let banner = Rect::new(12.0, 48.0, 580.0, 28.0);
            painter
                .quad(banner)
                .fill(Color::hex(0x3B1816))
                .border(1.0, Color::hex(0xDF6A5D))
                .radius(6.0)
                .draw();
            painter.text_left_center(
                &format!(".tess hata: {err}"),
                banner.inset(8.0),
                11.5,
                Color::hex(0xFFD6D1),
                FontKind::Mono,
            );
        }

        // Smart floating tooltip
        if let Some((tip, anchor_rect)) = &self.tooltip_text {
            let alpha = self.tooltip_alpha.value.clamp(0.0, 1.0);
            if alpha > 0.02 {
                let win_w = self
                    .tree
                    .root
                    .and_then(|r| self.tree.get(r))
                    .map(|r| r.rect.width)
                    .unwrap_or(1000.0);
                let tw = painter.measure_text(tip, 11.5, FontKind::Regular) + 20.0;
                let th = 26.0;
                let (tx, ty) = if anchor_rect.y < 58.0 {
                    (
                        (anchor_rect.center().x - tw * 0.5).clamp(8.0, (win_w - tw - 8.0).max(8.0)),
                        anchor_rect.bottom() + 6.0 + self.tooltip_slide.value,
                    )
                } else if anchor_rect.right() + tw + 14.0 > win_w {
                    (
                        (anchor_rect.x - tw - 8.0).max(8.0),
                        anchor_rect.center().y - th * 0.5 + self.tooltip_slide.value,
                    )
                } else {
                    (
                        anchor_rect.right() + 8.0,
                        anchor_rect.center().y - th * 0.5 + self.tooltip_slide.value,
                    )
                };
                let tr = Rect::new(tx, ty, tw, th);
                painter.shadow(
                    tr,
                    7.0,
                    Shadow::elevation(14.0, 4.0, Color::BLACK.with_alpha(0.28 * alpha)),
                );
                painter
                    .quad(tr)
                    .fill(self.tooltip_bg.with_alpha(0.97 * alpha))
                    .border(1.0, self.tooltip_border.mul_alpha(alpha))
                    .radius(7.0)
                    .draw();
                painter.text_centered(
                    tip,
                    tr,
                    11.5,
                    self.tooltip_fg.with_alpha(alpha),
                    FontKind::Regular,
                );
            }
        }
    }

    fn render_node<F>(
        &self,
        id: NodeId,
        parent_offset: Point,
        parent_alpha: f32,
        painter: &mut Painter<'_>,
        shaders: &HashMap<String, ShaderId>,
        viewport_painter: &mut F,
    ) where
        F: FnMut(&str, Rect, &mut Painter<'_>),
    {
        let Some(node) = self.tree.get(id) else {
            return;
        };
        if node.is_transparent_container() {
            for &c in &node.children {
                self.render_node(c, parent_offset, parent_alpha, painter, shaders, viewport_painter);
            }
            return;
        }
        if matches!(node.widget, WidgetKind::Spacer) {
            return;
        }

        let mut scale = node
            .visual_anim
            .as_ref()
            .map(|a| a.scale.value)
            .unwrap_or(1.0);
        let mut ox = 0.0f32;
        let mut oy = node
            .visual_anim
            .as_ref()
            .map(|a| a.offset_y.value)
            .unwrap_or(0.0);
        let mut local_alpha = if node.style.disabled { 0.54 } else { 1.0 };

        if node.style.enter {
            if let Some(a) = &node.visual_anim {
                local_alpha *= a.enter_alpha.value.clamp(0.0, 1.0);
                match node.style.enter_mode.as_str() {
                    "slide_right" => {
                        ox += a.enter_x.value;
                        scale *= a.enter_scale.value;
                    }
                    "pop" => {
                        oy += a.enter_y.value * 0.55;
                        scale *= a.enter_scale.value;
                    }
                    _ => oy += a.enter_y.value,
                }
            }
        }
        let child_offset = Point::new(parent_offset.x + ox, parent_offset.y + oy);
        let node_alpha = (parent_alpha * local_alpha).clamp(0.0, 1.0);
        if node_alpha <= 0.004 {
            return;
        }
        let rect = scale_rect_centered(node.rect.translate(child_offset.x, child_offset.y), scale);

        if node.layout.smooth_h && rect.height <= 1.5 {
            return;
        }

        let bg = node
            .visual_anim
            .as_ref()
            .map(|a| a.bg.current(node.style.bg))
            .unwrap_or(node.style.bg)
            .mul_alpha(node_alpha);
        let border_col = node
            .visual_anim
            .as_ref()
            .map(|a| a.border.current(node.style.border_color))
            .unwrap_or(node.style.border_color)
            .mul_alpha(node_alpha);
        let fg = node
            .visual_anim
            .as_ref()
            .map(|a| a.fg.current(node.style.fg))
            .unwrap_or(node.style.fg)
            .mul_alpha(node_alpha);

        if matches!(node.widget, WidgetKind::Window) {
            painter.clear(bg);
        }

        let is_dark = self.active_theme.is_dark;
        let p = &self.active_theme.palette;

        if node.style.shadow_blur > 0.0 {
            let shadow_alpha = if is_dark { 0.36 } else { 0.13 };
            painter.shadow(
                rect,
                node.style.radius,
                Shadow::elevation(
                    node.style.shadow_blur,
                    node.style.shadow_blur * 0.28,
                    Color::BLACK.with_alpha(shadow_alpha * node_alpha),
                ),
            );
        }

        let skip_bg = matches!(
            node.widget,
            WidgetKind::Window
                | WidgetKind::Text { .. }
                | WidgetKind::Slider { .. }
                | WidgetKind::Toggle { .. }
                | WidgetKind::Checkbox { .. }
                | WidgetKind::Radio { .. }
                | WidgetKind::Progress { .. }
                | WidgetKind::RingProgress { .. }
                | WidgetKind::TextInput { .. }
        );
        if !skip_bg && (bg.a > 0.002 || (node.style.border_width > 0.0 && border_col.a > 0.002)) {
            let mut q = painter.quad(rect);
            if let Some(bg_end) = node.style.bg_end {
                q = q.gradient(Gradient::linear(
                    bg,
                    bg_end.mul_alpha(node_alpha),
                    node.style.gradient_angle.to_radians(),
                ));
            } else {
                q = q.fill(bg);
            }
            let hl = if is_dark {
                node.style.highlight
            } else {
                // On bright pastel surfaces, suppress dark-mode specular glare except on primary accents
                if bg.r < 0.78 || bg.g < 0.78 || bg.b < 0.78 {
                    node.style.highlight * 0.65
                } else {
                    0.0
                }
            };
            q.border(node.style.border_width, border_col)
                .radius(node.style.radius)
                .grain(node.style.grain)
                .highlight(hl)
                .draw();
        }

        // Elastic container-local sliding indicator for `Segmented`
        if let ControlAnim::Segmented {
            tab_left,
            tab_right,
            init: true,
        } = &node.control_anim
        {
            let left = rect.x + tab_left.value;
            let right = rect.x + tab_right.value;
            let w = (right - left).max(4.0);
            if node.style.motion == "underline" {
                let bar = Rect::new(left + 10.0, rect.bottom() - 3.0, (w - 20.0).max(8.0), 2.5);
                let accent = node
                    .style
                    .active_style
                    .border_color
                    .unwrap_or(p.accent);
                painter.fill_rounded(bar, 1.25, accent);
            } else {
                let r = (node.style.radius.top_left - 2.5).max(5.0);
                let pill = Rect::new(
                    left,
                    rect.y + node.layout.pad_y,
                    w,
                    (rect.height - node.layout.pad_y * 2.0).max(4.0),
                );
                painter.shadow(
                    pill,
                    r,
                    Shadow::elevation(
                        if is_dark { 10.0 } else { 7.0 },
                        2.0,
                        Color::BLACK.with_alpha(if is_dark { 0.24 } else { 0.09 }),
                    ),
                );
                painter
                    .quad(pill)
                    .fill(node.style.active_style.bg.unwrap_or(p.bg_elevated))
                    .border(
                        1.0,
                        node.style
                            .active_style
                            .border_color
                            .unwrap_or(p.border_strong),
                    )
                    .radius(r)
                    .highlight(if is_dark { 0.11 } else { 0.0 })
                    .draw();
            }
        }

        // Optional WGSL shader
        if let Some(sh) = &node.style.shader {
            if let Some(&shader_id) = shaders.get(&sh.name) {
                let mut sp = ShaderParams::new();
                for i in 0..4 {
                    sp = sp.with(i, sh.params[i]);
                }
                painter.custom_shader(shader_id, rect, node.style.radius, sp);
            }
        }

        let hover_t = node
            .visual_anim
            .as_ref()
            .map(|a| a.hover_t.value.clamp(0.0, 1.0))
            .unwrap_or(0.0);
        let focus_t = node
            .visual_anim
            .as_ref()
            .map(|a| a.focus_t.value.clamp(0.0, 1.0))
            .unwrap_or(0.0);

        // Keyboard focus ring (`:focus-visible`) for non-TextInput focusable widgets
        if focus_t > 0.04 && !matches!(node.widget, WidgetKind::TextInput { .. }) {
            painter.fill_rounded(
                rect.inflate(3.5),
                node.style.radius.top_left + 3.5,
                p.accent.with_alpha(0.14 * focus_t),
            );
            painter.stroke_rounded(
                rect.inflate(2.0),
                node.style.radius.top_left + 2.0,
                Border::new(1.75, p.accent.with_alpha(0.78 * focus_t)),
            );
        }

        // Widget-specific rendering
        match &node.widget {
            WidgetKind::Divider => {
                painter.fill_rounded(rect, 0.0, bg);
            }
            WidgetKind::Text { content } => {
                if node.style.wrap {
                    painter.text_wrapped(
                        content,
                        rect,
                        node.style.font_size,
                        fg,
                        node.style.font_kind,
                    );
                } else {
                    match node.style.text_align {
                        AlignKind::Center => {
                            painter.text_centered(
                                content,
                                rect,
                                node.style.font_size,
                                fg,
                                node.style.font_kind,
                            );
                        }
                        AlignKind::End => {
                            painter.text_right_center(
                                content,
                                rect,
                                node.style.font_size,
                                fg,
                                node.style.font_kind,
                            );
                        }
                        _ => {
                            painter.text_left_center(
                                content,
                                rect,
                                node.style.font_size,
                                fg,
                                node.style.font_kind,
                            );
                        }
                    }
                }
            }
            WidgetKind::Badge { content, dot } => {
                // Subtle tinted pill rim for visual crispness without heavy borders
                if node.style.border_width == 0.0 && bg.a > 0.05 {
                    painter.stroke_rounded(
                        rect,
                        node.style.radius,
                        Border::new(1.0, fg.with_alpha(0.20 * node_alpha)),
                    );
                }
                if *dot {
                    let tw = painter.measure_text(content, node.style.font_size, node.style.font_kind);
                    let total_w = tw + 11.0;
                    let start_x = rect.center().x - total_w * 0.5;
                    let dot_r = 2.6;
                    painter.fill_rounded(
                        Rect::new(start_x, rect.center().y - dot_r, dot_r * 2.0, dot_r * 2.0),
                        dot_r,
                        fg,
                    );
                    painter.text_left_center(
                        content,
                        Rect::new(start_x + 10.5, rect.y, tw + 4.0, rect.height),
                        node.style.font_size,
                        fg,
                        node.style.font_kind,
                    );
                } else {
                    painter.text_centered(
                        content,
                        rect,
                        node.style.font_size,
                        fg,
                        node.style.font_kind,
                    );
                }
            }
            WidgetKind::Button {
                label,
                icon,
                loading,
            } => {
                if node.children.is_empty() {
                    let has_lead = *loading || icon.is_some();
                    if has_lead && !label.is_empty() {
                        let tw = painter.measure_text(label, node.style.font_size, node.style.font_kind);
                        let gap = 7.0;
                        let icon_w = 13.0;
                        let total_w = icon_w + gap + tw;
                        let sx = rect.center().x - total_w * 0.5;
                        let ic = Point::new(sx + icon_w * 0.5, rect.center().y);
                        if *loading {
                            draw_spinner(painter, ic, 5.5, self.clock, fg);
                        } else if let Some(icon_name) = icon {
                            draw_named_icon(painter, icon_name, ic, fg);
                        }
                        painter.text_left_center(
                            label,
                            Rect::new(sx + icon_w + gap, rect.y, tw + 4.0, rect.height),
                            node.style.font_size,
                            fg,
                            node.style.font_kind,
                        );
                    } else if *loading {
                        draw_spinner(painter, rect.center(), 6.0, self.clock, fg);
                    } else if let Some(icon_name) = icon {
                        draw_named_icon(painter, icon_name, rect.center(), fg);
                    } else if !label.is_empty() {
                        painter.text_centered(
                            label,
                            rect,
                            node.style.font_size,
                            fg,
                            node.style.font_kind,
                        );
                    }
                }
            }
            WidgetKind::Icon { name } => {
                draw_named_icon(painter, name, rect.center(), fg);
            }
            WidgetKind::IconButton { icon } => {
                draw_named_icon(painter, icon, rect.center(), fg);
                if let Some(sc) = &node.style.shortcut {
                    painter.text_mono(
                        sc,
                        Point::new(rect.right() - 10.0, rect.y + 3.0),
                        8.5,
                        fg.with_alpha(0.55),
                    );
                }
            }
            WidgetKind::Swatch { color } => {
                let inner = rect.inset(2.0);
                let r = (node.style.radius.top_left - 1.0).max(1.0);
                painter.fill_rounded(inner, r, *color);
            }
            WidgetKind::Image { texture } => {
                if let Some(tex) = *texture {
                    painter.texture(
                        tex,
                        rect.inset(node.layout.pad_x),
                        node.style.radius.top_left,
                        Color::WHITE,
                    );
                }
            }
            WidgetKind::Slider {
                label,
                value,
                step,
                value_text,
                ..
            } => {
                let x = rect.x + node.layout.pad_x;
                let w = (rect.width - node.layout.pad_x * 2.0).max(1.0);
                let t = match &node.control_anim {
                    ControlAnim::Scalar { value: sp, .. } => sp.value.clamp(0.0, 1.0),
                    _ => 0.0,
                };
                let accent = if node.style.border_color.a > 0.05 {
                    node.style.border_color
                } else {
                    p.accent
                };
                let track_bg = if node.style.bg.a > 0.05 {
                    node.style.bg
                } else {
                    p.bg_active
                };
                if let Some(lbl) = label {
                    painter.text(lbl, Point::new(x, rect.y + 1.0), 11.5, fg.with_alpha(0.75));
                }
                let val_str = value_text.clone().unwrap_or_else(|| {
                    if *step >= 1.0 {
                        format!("{}", value.round() as i64)
                    } else {
                        format!("{value:.2}")
                    }
                });
                let vw = painter.measure_text(&val_str, 11.0, FontKind::Mono);
                painter.text_mono(&val_str, Point::new(x + w - vw, rect.y + 1.0), 11.0, fg);

                let track_y = rect.y + 24.0;
                let track = Rect::new(x, track_y, w, 5.5);
                painter.fill_rounded(track, 2.75, track_bg);
                if t > 0.005 {
                    painter
                        .quad(Rect::new(track.x, track.y, (track.width * t).max(5.5), track.height))
                        .gradient(Gradient::horizontal(accent.lerp(Color::BLACK, 0.06), accent.lerp(Color::WHITE, 0.14)))
                        .radius(2.75)
                        .highlight(0.18)
                        .draw();
                }
                let r = 6.5 + hover_t * 1.2;
                let kx = track.x + track.width * t;
                let ky = track.y + 2.75;
                if hover_t > 0.02 || self.dragging_slider == Some(id) {
                    let ha = if self.dragging_slider == Some(id) { 1.0 } else { hover_t };
                    painter.fill_rounded(
                        Rect::new(
                            kx - (r + 5.0),
                            ky - (r + 5.0),
                            (r + 5.0) * 2.0,
                            (r + 5.0) * 2.0,
                        ),
                        r + 5.0,
                        accent.with_alpha(0.20 * ha),
                    );
                }
                let knob_rect = Rect::new(kx - r, ky - r, r * 2.0, r * 2.0);
                painter.shadow(
                    knob_rect,
                    r,
                    Shadow::elevation(
                        5.5,
                        1.5,
                        Color::BLACK.with_alpha((if is_dark { 0.34 } else { 0.16 }) * node_alpha),
                    ),
                );
                painter
                    .quad(knob_rect)
                    .fill(Color::WHITE)
                    .border(1.8, accent)
                    .radius(r)
                    .draw();

                if hover_t > 0.08 || self.dragging_slider == Some(id) {
                    let ba = if self.dragging_slider == Some(id) {
                        1.0
                    } else {
                        hover_t
                    };
                    let bw =
                        (painter.measure_text(&val_str, 10.5, FontKind::Mono) + 14.0).max(36.0);
                    let br = Rect::new(kx - bw * 0.5, track_y - 28.0 - ba * 3.0, bw, 20.0);
                    painter.shadow(
                        br,
                        6.0,
                        Shadow::elevation(
                            8.0,
                            2.0,
                            Color::BLACK.with_alpha((if is_dark { 0.26 } else { 0.12 }) * ba),
                        ),
                    );
                    painter
                        .quad(br)
                        .fill(accent.with_alpha(0.96 * ba))
                        .radius(6.0)
                        .highlight(if is_dark { 0.14 } else { 0.0 })
                        .draw();
                    painter.text_centered(
                        &val_str,
                        br,
                        10.5,
                        p.on_accent.with_alpha(ba),
                        FontKind::Mono,
                    );
                }
            }
            WidgetKind::Progress {
                label,
                value_text,
                ..
            } => {
                let t = match &node.control_anim {
                    ControlAnim::Scalar { value: sp, .. } => sp.value.clamp(0.0, 1.0),
                    _ => 0.0,
                };
                let accent = if node.style.border_color.a > 0.05 {
                    node.style.border_color
                } else {
                    Color::hex(0xB4BEFE)
                };
                if let Some(lbl) = label {
                    painter.text(lbl, Point::new(rect.x, rect.y), 12.0, fg.with_alpha(0.78));
                }
                let pct = value_text
                    .clone()
                    .unwrap_or_else(|| format!("{}%", (t * 100.0).round() as i32));
                let pw = painter.measure_text(&pct, 11.0, FontKind::Mono);
                painter.text_mono(&pct, Point::new(rect.right() - pw, rect.y), 11.0, fg);
                let track = Rect::new(rect.x, rect.y + 21.0, rect.width, 7.5);
                painter.fill_rounded(track, 3.75, bg);
                if t > 0.005 {
                    painter
                        .quad(Rect::new(track.x, track.y, (track.width * t).max(7.5), track.height))
                        .gradient(Gradient::horizontal(accent.lerp(Color::BLACK, 0.05), accent.lerp(Color::WHITE, 0.16)))
                        .radius(3.75)
                        .highlight(0.20)
                        .draw();
                }
            }
            WidgetKind::RingProgress {
                value,
                min,
                max,
                thickness,
            } => {
                let t = ((*value - *min) / (*max - *min).max(1e-5)).clamp(0.0, 1.0);
                let side = rect.width.min(rect.height).max(6.0);
                let center = rect.center();
                let radius = (side - *thickness) * 0.5;
                let ring_box = Rect::new(center.x - side * 0.5, center.y - side * 0.5, side, side);
                painter.stroke_rounded(ring_box, side * 0.5, Border::new(*thickness, bg));

                if t > 0.004 {
                    let segs = 28usize;
                    let total_angle = std::f32::consts::TAU * t;
                    let active_segs = ((segs as f32 * t).ceil() as usize).max(1);
                    let start = -std::f32::consts::FRAC_PI_2;
                    for i in 0..active_segs {
                        let a0 = start + (i as f32 / active_segs as f32) * total_angle;
                        let a1 = start + ((i + 1) as f32 / active_segs as f32) * total_angle;
                        let p0 =
                            Point::new(center.x + a0.cos() * radius, center.y + a0.sin() * radius);
                        let p1 =
                            Point::new(center.x + a1.cos() * radius, center.y + a1.sin() * radius);
                        painter.line(p0, p1, *thickness, fg);
                    }
                }
            }
            WidgetKind::Toggle { label, .. } => {
                let (raw_t, vel) = match &node.control_anim {
                    ControlAnim::Bool { toggle, .. } => (toggle.value, toggle.velocity.abs()),
                    _ => (0.0, 0.0),
                };
                let t = raw_t.clamp(0.0, 1.0);
                let accent = if node.style.border_color.a > 0.05 {
                    node.style.border_color
                } else {
                    Color::hex(0xB4BEFE)
                };
                let off_bg = if node.style.bg.a > 0.05 {
                    node.style.bg
                } else {
                    Color::hexa(0xCAD3F522)
                };
                if let Some(lbl) = label {
                    painter.text_left_center(
                        lbl,
                        Rect::new(rect.x, rect.y, rect.width - 48.0, rect.height),
                        12.5,
                        fg,
                        FontKind::Regular,
                    );
                }
                let sw = Rect::new(rect.right() - 40.0, rect.center().y - 11.0, 40.0, 22.0);
                let thumb_shadow = Shadow::elevation(
                    5.0,
                    1.5,
                    Color::BLACK.with_alpha((if is_dark { 0.30 } else { 0.14 }) * node_alpha),
                );
                let off_border = p.border_strong;
                match node.style.motion.as_str() {
                    "minimal" => {
                        let track_col = Color::TRANSPARENT.lerp(accent, t);
                        let bcol = off_border.lerp(accent, t);
                        painter
                            .quad(sw)
                            .fill(track_col)
                            .border(1.5, bcol)
                            .radius(11.0)
                            .draw();
                        let ks = 13.0 + t * 2.0;
                        let kx = sw.x + 4.0 + t * (sw.width - ks - 7.5);
                        let kr = Rect::new(kx, sw.center().y - ks * 0.5, ks, ks);
                        let kcol = fg.with_alpha(0.62).lerp(Color::WHITE, t);
                        if t > 0.1 {
                            painter.shadow(kr, ks * 0.5, thumb_shadow);
                        }
                        painter.fill_rounded(kr, ks * 0.5, kcol);
                    }
                    "indicator" => {
                        let track_col = off_bg.lerp(accent, t);
                        painter
                            .quad(sw)
                            .fill(track_col)
                            .border(1.0, off_border.lerp(accent, t))
                            .radius(11.0)
                            .highlight(if is_dark { 0.10 * t } else { 0.0 })
                            .draw();
                        if t > 0.15 {
                            painter.line(
                                Point::new(sw.x + 9.5, sw.center().y - 3.8),
                                Point::new(sw.x + 9.5, sw.center().y + 3.8),
                                1.65,
                                p.on_accent.with_alpha(0.82 * t),
                            );
                        }
                        if t < 0.85 {
                            let oc = Point::new(sw.right() - 9.5, sw.center().y);
                            painter.stroke_rounded(
                                Rect::new(oc.x - 3.2, oc.y - 3.2, 6.4, 6.4),
                                3.2,
                                Border::new(1.3, fg.with_alpha(0.55 * (1.0 - t))),
                            );
                        }
                        let kr = Rect::new(sw.x + 3.0 + t * 18.0, sw.y + 3.0, 16.0, 16.0);
                        painter.shadow(kr, 8.0, thumb_shadow);
                        painter.fill_rounded(kr, 8.0, Color::WHITE);
                    }
                    "bounce" => {
                        let track_col = off_bg.lerp(accent, t);
                        painter
                            .quad(sw)
                            .fill(track_col)
                            .border(1.0, off_border.lerp(accent, t))
                            .radius(11.0)
                            .highlight(if is_dark { 0.10 * t } else { 0.0 })
                            .draw();
                        let kw = 16.0 + (vel * 0.12).clamp(0.0, 2.0);
                        let kx = sw.x + 3.0 + raw_t.clamp(-0.06, 1.06) * 18.0;
                        let kr = Rect::new(kx, sw.center().y - kw * 0.5, kw, kw);
                        painter.shadow(kr, kw * 0.5, thumb_shadow);
                        painter.fill_rounded(kr, kw * 0.5, Color::WHITE);
                    }
                    _ => {
                        let track_col = off_bg.lerp(accent, t);
                        painter
                            .quad(sw)
                            .fill(track_col)
                            .border(1.0, off_border.lerp(accent, t))
                            .radius(11.0)
                            .highlight(if is_dark { 0.10 * t } else { 0.0 })
                            .draw();
                        let stretch = (vel * 0.35).clamp(0.0, 5.0);
                        let kw = 16.0 + stretch;
                        let kx = sw.x + 3.0 + t * (18.0 - stretch * 0.5);
                        let kr = Rect::new(kx, sw.y + 3.0, kw, 16.0);
                        painter.shadow(kr, 8.0, thumb_shadow);
                        painter.fill_rounded(kr, 8.0, Color::WHITE);
                    }
                }
            }
            WidgetKind::Checkbox { label, .. } => {
                let (t, pulse) = match &node.control_anim {
                    ControlAnim::Bool { toggle, pulse, .. } => {
                        (toggle.value.clamp(0.0, 1.0), pulse.value)
                    }
                    _ => (0.0, 0.0),
                };
                let accent = if node.style.border_color.a > 0.05 {
                    node.style.border_color
                } else {
                    Color::hex(0xB4BEFE)
                };
                let mut box_r = Rect::new(rect.x, rect.center().y - 9.0, 18.0, 18.0);
                if node.style.motion == "pop" && pulse > 0.01 {
                    box_r = scale_rect_centered(box_r, 1.0 + pulse * 0.16);
                }
                let idle_ring = if is_dark {
                    p.border_strong
                } else {
                    p.border_strong.mul_alpha(1.45)
                };
                if node.style.motion == "fill" {
                    painter
                        .quad(box_r)
                        .fill(bg)
                        .border(1.35, idle_ring.lerp(accent, t))
                        .radius(5.0)
                        .draw();
                    if t > 0.02 {
                        let s = 18.0 * t;
                        let c = box_r.center();
                        painter.fill_rounded(
                            Rect::new(c.x - s * 0.5, c.y - s * 0.5, s, s),
                            (9.0 - t * 4.0).max(5.0),
                            accent,
                        );
                    }
                } else {
                    painter
                        .quad(box_r)
                        .fill(bg.lerp(accent, t))
                        .border(1.35, idle_ring.lerp(accent, t))
                        .radius(5.0)
                        .draw();
                }
                if t > 0.08 {
                    let c = box_r.center();
                    let p0 = Point::new(c.x - 4.0, c.y + 0.2);
                    let p1 = Point::new(c.x - 1.2, c.y + 3.2);
                    let p2 = Point::new(c.x + 4.4, c.y - 3.0);
                    let ck = p
                        .on_accent
                        .with_alpha(if node.style.motion == "pop" { t } else { 1.0 });
                    if node.style.motion == "pop" {
                        painter.line(p0, p1, 1.9, ck);
                        painter.line(p1, p2, 1.9, ck);
                    } else {
                        let seg1 = (t * 2.0).clamp(0.0, 1.0);
                        let seg2 = ((t - 0.45) * 1.9).clamp(0.0, 1.0);
                        painter.line(
                            p0,
                            Point::new(p0.x + (p1.x - p0.x) * seg1, p0.y + (p1.y - p0.y) * seg1),
                            1.85,
                            ck,
                        );
                        if seg2 > 0.01 {
                            painter.line(
                                p1,
                                Point::new(p1.x + (p2.x - p1.x) * seg2, p1.y + (p2.y - p1.y) * seg2),
                                1.85,
                                ck,
                            );
                        }
                    }
                }
                if let Some(lbl) = label {
                    painter.text_left_center(
                        lbl,
                        Rect::new(rect.x + 26.0, rect.y, rect.width - 26.0, rect.height),
                        12.0,
                        fg,
                        FontKind::Regular,
                    );
                }
            }
            WidgetKind::Radio { label, .. } => {
                let (raw_t, pulse) = match &node.control_anim {
                    ControlAnim::Bool { toggle, pulse, .. } => (toggle.value, pulse.value),
                    _ => (0.0, 0.0),
                };
                let t = raw_t.clamp(0.0, 1.0);
                let accent = if node.style.border_color.a > 0.05 {
                    node.style.border_color
                } else {
                    Color::hex(0xB4BEFE)
                };
                let ring = Rect::new(rect.x, rect.center().y - 9.0, 18.0, 18.0);
                let c = ring.center();
                if node.style.motion == "ripple" && pulse > 0.02 {
                    let rp = (1.0 - pulse).clamp(0.0, 1.0);
                    let rr = 9.0 + rp * 9.0;
                    painter.stroke_rounded(
                        Rect::new(c.x - rr, c.y - rr, rr * 2.0, rr * 2.0),
                        rr,
                        Border::new(1.6, accent.with_alpha(pulse * 0.65)),
                    );
                }
                let idle_ring = if is_dark {
                    p.border_strong
                } else {
                    p.border_strong.mul_alpha(1.45)
                };
                if node.style.motion == "ring" {
                    let bw = 1.5 + t * 4.2;
                    painter
                        .quad(ring)
                        .fill(if t > 0.2 {
                            Color::WHITE.with_alpha(t)
                        } else {
                            bg
                        })
                        .border(bw, idle_ring.lerp(accent, t))
                        .radius(9.0)
                        .draw();
                } else {
                    painter
                        .quad(ring)
                        .fill(bg)
                        .border(1.5, idle_ring.lerp(accent, t))
                        .radius(9.0)
                        .draw();
                    if raw_t > 0.05 {
                        let dr = (4.8 * raw_t).clamp(0.5, 6.2);
                        painter.fill_rounded(
                            Rect::new(c.x - dr, c.y - dr, dr * 2.0, dr * 2.0),
                            dr,
                            accent,
                        );
                    }
                }
                if let Some(lbl) = label {
                    painter.text_left_center(
                        lbl,
                        Rect::new(rect.x + 26.0, rect.y, rect.width - 26.0, rect.height),
                        12.0,
                        fg,
                        FontKind::Regular,
                    );
                }
            }
            WidgetKind::TextInput {
                value,
                placeholder,
                cursor,
                select_all,
                icon,
                clearable,
                error,
            } => {
                let accent = if *error {
                    Color::hex(0xF38BA8)
                } else if node.style.border_color.a > 0.05 {
                    node.style.border_color
                } else {
                    Color::hex(0xB4BEFE)
                };
                // Single crisp border + soft translucent outer focus halo (no double-border clutter!)
                if focus_t > 0.02 || *error {
                    let halo_a = if *error { 0.22 } else { 0.18 * focus_t };
                    painter.fill_rounded(
                        rect.inflate(3.0),
                        node.style.radius.top_left + 3.0,
                        accent.with_alpha(halo_a),
                    );
                }
                let idle_border = self.tooltip_border.lerp(accent, if *error { 0.85 } else { focus_t });
                painter
                    .quad(rect)
                    .fill(bg)
                    .border(1.2, idle_border)
                    .radius(node.style.radius)
                    .draw();

                let left_pad = if let Some(icon_name) = icon {
                    let ic = Point::new(rect.x + 17.0, rect.center().y);
                    let icol = fg.with_alpha(0.45 + 0.35 * focus_t);
                    draw_named_icon(painter, icon_name, ic, icol);
                    32.0
                } else {
                    12.0
                };

                let right_pad = if *clearable && !value.is_empty() {
                    let cc = Point::new(rect.right() - 16.0, rect.center().y);
                    let cr = Rect::new(cc.x - 9.0, cc.y - 9.0, 18.0, 18.0);
                    painter.fill_rounded(cr, 9.0, fg.with_alpha(0.10));
                    draw_named_icon(painter, "clear", cc, fg.with_alpha(0.72));
                    30.0
                } else {
                    12.0
                };

                let inner = Rect::new(
                    rect.x + left_pad,
                    rect.y,
                    (rect.width - left_pad - right_pad).max(1.0),
                    rect.height,
                );
                painter.push_clip(inner);
                if *select_all && !value.is_empty() && self.focused == Some(id) {
                    let sel_w = painter
                        .measure_text(value, node.style.font_size, node.style.font_kind)
                        .min(inner.width);
                    painter.fill_rounded(
                        Rect::new(inner.x, rect.y + 7.0, sel_w + 2.0, rect.height - 14.0),
                        3.5,
                        accent.with_alpha(0.28),
                    );
                }
                if value.is_empty() {
                    if !placeholder.is_empty() {
                        painter.text_left_center(
                            placeholder,
                            inner,
                            node.style.font_size,
                            fg.with_alpha(0.40),
                            node.style.font_kind,
                        );
                    }
                } else {
                    painter.text_left_center(
                        value,
                        inner,
                        node.style.font_size,
                        fg,
                        node.style.font_kind,
                    );
                }
                if self.focused == Some(id) && (self.clock * 2.2).fract() < 0.58 {
                    let prefix: String = value.chars().take(*cursor).collect();
                    let tw =
                        painter.measure_text(&prefix, node.style.font_size, node.style.font_kind);
                    let cx = inner.x + tw + 1.0;
                    painter.line(
                        Point::new(cx, rect.y + 8.0),
                        Point::new(cx, rect.bottom() - 8.0),
                        1.5,
                        accent,
                    );
                }
                painter.pop_clip();
            }
            WidgetKind::Viewport { name } => {
                painter.push_clip(rect);
                viewport_painter(name, rect, painter);
                painter.pop_clip();
            }
            WidgetKind::Custom { widget, .. } => {
                painter.push_clip(rect);
                widget.paint(rect, painter);
                painter.pop_clip();
            }
            _ => {}
        }

        // Render children with clip + CPU scroll culling + inherited offset/opacity
        let should_clip = node.layout.clip || node.layout.scrollable;
        if should_clip {
            painter.push_clip(rect);
        }
        for &cid in &node.children {
            if should_clip {
                if let Some(c) = self.tree.get(cid) {
                    let cr = c.rect.translate(child_offset.x, child_offset.y);
                    if !c.is_transparent_container()
                        && (cr.bottom() < rect.y - 4.0
                            || cr.y > rect.bottom() + 4.0
                            || cr.right() < rect.x - 4.0
                            || cr.x > rect.right() + 4.0)
                    {
                        continue;
                    }
                }
            }
            self.render_node(cid, child_offset, node_alpha, painter, shaders, viewport_painter);
        }
        if should_clip {
            painter.pop_clip();
        }

        // Scrollbar (interactive, cleanly inset) + subtle top/bottom overflow fade masks
        if node.layout.scrollable && node.content_height > rect.height + 1.0 {
            let scroll_val = match &node.control_anim {
                ControlAnim::Scroll { scroll_y } => scroll_y.value,
                _ => 0.0,
            };
            let max_scroll = (node.content_height - rect.height).max(1.0);
            if bg.a > 0.5 {
                let fade_h = 18.0f32.min(rect.height * 0.2);
                if scroll_val > 2.0 {
                    painter
                        .quad(Rect::new(rect.x + 1.0, rect.y + 1.0, rect.width - 10.0, fade_h))
                        .gradient(Gradient::vertical(bg, bg.with_alpha(0.0)))
                        .draw();
                }
                if scroll_val < max_scroll - 2.0 {
                    painter
                        .quad(Rect::new(
                            rect.x + 1.0,
                            rect.bottom() - fade_h - 1.0,
                            rect.width - 10.0,
                            fade_h,
                        ))
                        .gradient(Gradient::vertical(bg.with_alpha(0.0), bg))
                        .draw();
                }
            }
            let ratio = (rect.height / node.content_height).clamp(0.14, 1.0);
            let bar_h = rect.height * ratio;
            let bar_y =
                rect.y + (scroll_val / max_scroll).clamp(0.0, 1.0) * (rect.height - bar_h);
            let bar_col = if self.dragging_scrollbar == Some(id) {
                p.accent.with_alpha(0.75)
            } else {
                p.border_strong.mul_alpha(if is_dark { 1.25 } else { 1.15 })
            };
            painter.fill_rounded(
                Rect::new(rect.right() - 7.0, bar_y + 4.0, 4.0, (bar_h - 8.0).max(16.0)),
                2.0,
                bar_col,
            );
        }

        // Window crisp outer border drawn last
        if matches!(node.widget, WidgetKind::Window)
            && node.style.border_width > 0.0
            && border_col.a > 0.002
        {
            painter.stroke_rounded(
                rect,
                node.style.radius,
                Border::new(node.style.border_width, border_col),
            );
        }
    }
}

#[derive(Clone, Copy)]
enum ContainerLayout {
    Row,
    Col,
    Stack,
    Grid,
}

fn layout_mode_of(w: &WidgetKind) -> ContainerLayout {
    match w {
        WidgetKind::Row | WidgetKind::Segmented => ContainerLayout::Row,
        WidgetKind::Stack => ContainerLayout::Stack,
        WidgetKind::Grid => ContainerLayout::Grid,
        _ => ContainerLayout::Col,
    }
}

fn node_blocks_pointer(n: &UiNode) -> bool {
    if n.layout.blocks_pointer {
        return true;
    }
    // A full-fill Stack with a visible backdrop tint (e.g. modal scrim) automatically blocks clicks underneath.
    matches!(n.widget, WidgetKind::Stack)
        && n.layout.anchor == AnchorKind::Fill
        && n.style.bg.a > 0.05
}

fn intersect_opt_rect(a: Option<Rect>, b: Rect) -> Rect {
    let Some(a) = a else {
        return b;
    };
    let x0 = a.x.max(b.x);
    let y0 = a.y.max(b.y);
    let x1 = a.right().min(b.right());
    let y1 = a.bottom().min(b.bottom());
    Rect::new(x0, y0, (x1 - x0).max(0.0), (y1 - y0).max(0.0))
}

fn drive_bool_spring(anim: &mut ControlAnim, motion: &str, on: bool, dt: f32) -> bool {
    let ControlAnim::Bool {
        toggle,
        pulse,
        prev_on,
        init,
    } = anim
    else {
        return false;
    };
    let t = if on { 1.0 } else { 0.0 };
    if motion == "bounce" {
        toggle.config = SpringConfig::new(340.0, 14.0, 1.0);
    } else {
        toggle.config = SpringConfig::new(380.0, 24.0, 1.0);
    }
    if !*init {
        toggle.snap(t);
        *prev_on = on;
        *init = true;
        false
    } else {
        if on && !*prev_on {
            pulse.snap(1.0);
            pulse.set_target(0.0);
        }
        *prev_on = on;
        toggle.set_target(t);
        let m1 = toggle.step(dt);
        let m2 = pulse.step(dt);
        m1 | m2
    }
}

fn scale_rect_centered(r: Rect, s: f32) -> Rect {
    if (s - 1.0).abs() < 0.0005 {
        return r;
    }
    let nw = r.width * s;
    let nh = r.height * s;
    Rect::new(
        r.x + (r.width - nw) * 0.5,
        r.y + (r.height - nh) * 0.5,
        nw,
        nh,
    )
}
