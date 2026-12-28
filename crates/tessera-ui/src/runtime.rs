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
use crate::widgets_editor::{
    breadcrumb_hit_test, code_view_hit_test, command_palette_rect, draw_breadcrumb, draw_code_view,
    draw_command_palette, draw_split_handle, draw_table, draw_tabs, draw_tree_view,
    filter_commands, split_pane_rects, table_hit_test, tabs_active_span, tabs_hit_test,
    tree_view_hit_test, TableHit, TabsHit, CODE_LINE_H, TABLE_HEADER_H, TABLE_ROW_H, TREE_ROW_H,
};
use crate::widgets_ext::{
    context_menu_rect, cursor_to_line_col, dialog_panel_rect, draw_callout,
    draw_context_menu_popup, draw_kbd_pill, draw_select_popup, draw_skeleton_widget,
    draw_spinner_widget, drawer_panel_rect, filter_select_options, format_stepper_value,
    line_col_to_cursor, select_popup_rect, stepper_rects, textarea_hit_test,
};
use crate::widgets_studio::{
    color_picker_layout, console_hit_test, draw_color_picker, draw_console, draw_layer_list,
    draw_property_grid_frame, draw_scrub, draw_timeline, draw_toolbar, draw_vec_input,
    hsv_to_color, layer_list_hit_test, rgb_to_hsv, timeline_hit_test, toolbar_active_span,
    toolbar_hit_test, toolbar_hovered_item, vec_field_rects, ColorPickerPart, ConsoleHit, LayerHit,
    TimelineHit, LAYER_ROW_H, LOG_ROW_H, PROP_GRID_HEADER_H,
};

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
    open_select: Option<NodeId>,
    dragging_slider: Option<NodeId>,
    dragging_scrollbar: Option<NodeId>,
    dragging_splitter: Option<NodeId>,
    dragging_color_picker: Option<(NodeId, ColorPickerPart)>,
    dragging_scrub: Option<(NodeId, Option<usize>, f32, f32)>,
    dragging_timeline: Option<NodeId>,
    hover_start: Instant,
    clock: f32,
    active_theme: Theme,
    tooltip_text: Option<(String, Option<String>, Rect)>,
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
            open_select: None,
            dragging_slider: None,
            dragging_scrollbar: None,
            dragging_splitter: None,
            dragging_color_picker: None,
            dragging_scrub: None,
            dragging_timeline: None,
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
        if let Some(sp_id) = self.dragging_splitter {
            if let Some(n) = self.tree.get(sp_id) {
                if let WidgetKind::SplitPane { vertical, .. } = n.widget {
                    return if vertical {
                        CursorIcon::NsResize
                    } else {
                        CursorIcon::EwResize
                    };
                }
            }
        }
        if self.dragging_scrub.is_some() {
            return CursorIcon::EwResize;
        }
        if self.dragging_slider.is_some()
            || self.dragging_scrollbar.is_some()
            || self.dragging_color_picker.is_some()
            || self.dragging_timeline.is_some()
        {
            return CursorIcon::Grabbing;
        }
        if let Some(root_id) = self.tree.root {
            if let Some((_, vertical)) = self.find_split_handle_at(root_id, self.cursor) {
                return if vertical {
                    CursorIcon::NsResize
                } else {
                    CursorIcon::EwResize
                };
            }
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
            WidgetKind::TextInput {
                value, clearable, ..
            } => {
                if *clearable && !value.is_empty() && self.cursor.x >= n.rect.right() - 28.0 {
                    CursorIcon::Pointer
                } else {
                    CursorIcon::Text
                }
            }
            WidgetKind::TextArea { .. } => CursorIcon::Text,
            WidgetKind::CodeView { editable: true, .. } => CursorIcon::Text,
            WidgetKind::Scrub { .. }
            | WidgetKind::Vec2Input { .. }
            | WidgetKind::Vec3Input { .. } => CursorIcon::EwResize,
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
                self.open_select = None;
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
        let layout_springs_moved = self.step_layout_springs(root_id, dt, measurer);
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
        let new_hover = found_hover.as_ref().map(|(id, _, _, _)| *id);
        if new_hover != prev_hover {
            self.hovered = new_hover;
            self.hover_start = Instant::now();
        }
        if let Some((_, Some(tip), shortcut, rect)) = found_hover {
            if self.hover_start.elapsed().as_millis() >= 280 {
                self.tooltip_text = Some((tip, shortcut, rect));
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
        animating |= self.step_visual_springs(root_id, dt, measurer);
        if self.open_select.is_some()
            || self
                .tree
                .root
                .and_then(|r| self.find_open_command_palette(r))
                .is_some()
        {
            animating = true;
        }
        if let Some(fid) = self.focused {
            if matches!(
                self.tree.get(fid).map(|n| &n.widget),
                Some(
                    WidgetKind::TextInput { .. }
                        | WidgetKind::TextArea { .. }
                        | WidgetKind::CodeView { editable: true, .. }
                        | WidgetKind::Stepper {
                            editing_text: Some(_),
                            ..
                        }
                )
            ) {
                animating = true; // smooth blinking text caret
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
                // Update hover highlight inside open Select popup
                if let Some(sel_id) = self.open_select {
                    if let Some(n) = self.tree.get_mut(sel_id) {
                        if let WidgetKind::Select {
                            options,
                            searchable,
                            open: true,
                            query,
                            highlighted,
                            ..
                        } = &mut n.widget
                        {
                            let filtered = filter_select_options(options, query);
                            let popup = select_popup_rect(
                                n.rect,
                                self.last_viewport,
                                *searchable,
                                filtered.len(),
                            );
                            if popup.contains(pos) {
                                let list_y = popup.y + 6.0 + if *searchable { 36.0 } else { 0.0 };
                                if pos.y >= list_y && !filtered.is_empty() {
                                    let idx = ((pos.y - list_y) / 32.0).floor() as usize;
                                    if idx < filtered.len().min(7) {
                                        *highlighted = idx;
                                    }
                                }
                                return (true, actions);
                            }
                        }
                    }
                }
                // Update hover highlight inside open ContextMenu
                if let Some(cm_id) = self.find_open_context_menu(root_id) {
                    if let Some(n) = self.tree.get_mut(cm_id) {
                        if let WidgetKind::ContextMenu {
                            open: true,
                            items,
                            anchor_pos,
                            highlighted,
                        } = &mut n.widget
                        {
                            let anchor = anchor_pos.unwrap_or(Point::new(n.rect.x, n.rect.y));
                            let mr = context_menu_rect(anchor, items, self.last_viewport);
                            if mr.contains(pos) {
                                let mut y = mr.y + 5.0;
                                for (idx, item) in items.iter().enumerate() {
                                    let row_h = if item.separator { 9.0 } else { 31.0 };
                                    if !item.separator && !item.disabled && pos.y >= y && pos.y < y + row_h {
                                        *highlighted = idx;
                                        break;
                                    }
                                    y += row_h;
                                }
                                return (true, actions);
                            }
                        }
                    }
                }
                if let Some((cp_id, part)) = self.dragging_color_picker {
                    self.drag_color_picker_to(cp_id, part, pos, bindings, &mut actions);
                    return (true, actions);
                }
                if let Some((sc_id, axis, start_x, start_val)) = self.dragging_scrub {
                    self.drag_scrub_to(sc_id, axis, start_x, start_val, pos.x, bindings, &mut actions);
                    return (true, actions);
                }
                if let Some(tl_id) = self.dragging_timeline {
                    let hit = self.tree.get(tl_id).and_then(|n| {
                        if let WidgetKind::Timeline { duration, .. } = n.widget {
                            timeline_hit_test(n.rect, duration, pos)
                        } else {
                            None
                        }
                    });
                    if let Some(TimelineHit::ScrubFrame(f)) = hit {
                        if let Some(n) = self.tree.get_mut(tl_id) {
                            if let WidgetKind::Timeline { frame, .. } = &mut n.widget {
                                *frame = f;
                            }
                        }
                        self.fire_node_change(tl_id, UiValue::Number(f as f64), bindings, &mut actions);
                    }
                    return (true, actions);
                }
                if let Some(sp_id) = self.dragging_splitter {
                    self.drag_splitter_to(sp_id, pos, bindings, &mut actions);
                    return (true, actions);
                }
                // Update hover highlight inside open CommandPalette
                if let Some(cp_id) = self.find_open_command_palette(root_id) {
                    if let Some(n) = self.tree.get_mut(cp_id) {
                        if let WidgetKind::CommandPalette {
                            open: true,
                            items,
                            query,
                            highlighted,
                            ..
                        } = &mut n.widget
                        {
                            let filtered = filter_commands(items, query);
                            let pr = command_palette_rect(self.last_viewport, filtered.len());
                            let list_y = pr.y + 56.0;
                            if pr.contains(pos) && pos.y >= list_y && !filtered.is_empty() {
                                let idx = ((pos.y - list_y) / 38.0).floor() as usize;
                                if idx < filtered.len().min(7) {
                                    *highlighted = idx;
                                }
                            }
                            return (true, actions);
                        }
                    }
                }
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
                self.dragging_splitter = None;
                self.dragging_color_picker = None;
                self.dragging_scrub = None;
                self.dragging_timeline = None;
                (false, actions)
            }
            PointerEvent::Pressed {
                button: MouseButton::Right,
                position,
            } => {
                self.cursor = position;
                self.close_open_select();
                if let HitOutcome::Hit(hit_id) =
                    self.find_deepest_context_menu_target(root_id, position, None)
                {
                    if let Some(n) = self.tree.get(hit_id) {
                        if let Some(expr) = n.on_context_menu.clone() {
                            let scope = n.scope;
                            self.execute_event_expr(
                                &expr,
                                scope,
                                bindings,
                                Some(UiValue::Tuple(vec![
                                    UiValue::Number(position.x as f64),
                                    UiValue::Number(position.y as f64),
                                ])),
                                &mut actions,
                            );
                            return (true, actions);
                        }
                    }
                }
                (false, actions)
            }
            PointerEvent::Pressed {
                button: MouseButton::Left,
                position,
            } => {
                self.cursor = position;

                // Priority 0: Open CommandPalette
                if let Some(cp_id) = self.find_open_command_palette(root_id) {
                    self.handle_open_command_palette_click(cp_id, position, bindings, &mut actions);
                    return (true, actions);
                }

                // Priority 1: Open Select dropdown popup
                if let Some(sel_id) = self.open_select {
                    let outcome = self.handle_open_select_click(sel_id, position, bindings, &mut actions);
                    if outcome {
                        return (true, actions);
                    }
                }

                // Priority 2: Open ContextMenu
                if let Some(cm_id) = self.find_open_context_menu(root_id) {
                    self.handle_open_context_menu_click(cm_id, position, bindings, &mut actions);
                    return (true, actions);
                }

                // Priority 3: Open Popover (outside click dismisses)
                if let Some(pop_id) = self.find_open_popover(root_id) {
                    let pop_rect = self.popover_card_rect(pop_id);
                    if !pop_rect.contains(position) {
                        self.fire_node_close(pop_id, bindings, &mut actions);
                        return (true, actions);
                    }
                }

                // Priority 4: Open Drawer or Dialog (scrim or close button dismisses)
                if let Some(ov_id) = self.find_open_modal_widget(root_id) {
                    if let Some((panel_rect, close_rect)) = self.modal_widget_rects(ov_id) {
                        if !panel_rect.contains(position) || close_rect.contains(position) {
                            self.fire_node_close(ov_id, bindings, &mut actions);
                            return (true, actions);
                        }
                    }
                }

                // Check SplitPane drag handle hit
                if let Some((sp_id, _)) = self.find_split_handle_at(root_id, position) {
                    self.dragging_splitter = Some(sp_id);
                    return (true, actions);
                }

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
                            TextArea {
                                rect: Rect,
                                pad_x: f32,
                                pad_y: f32,
                                scroll_y: f32,
                                font_size: f32,
                                font_kind: FontKind,
                            },
                            Stepper {
                                rect: Rect,
                                has_label: bool,
                                value: f32,
                                min: f32,
                                max: f32,
                                step: f32,
                            },
                            Select,
                            Chip {
                                rect: Rect,
                                removable: bool,
                            },
                            Callout {
                                rect: Rect,
                                dismissible: bool,
                            },
                            TreeView,
                            Breadcrumb,
                            Table,
                            Tabs,
                            CodeView,
                            ColorPicker,
                            Scrub,
                            Vec2,
                            Vec3,
                            LayerList,
                            PropertyGrid,
                            Timeline,
                            Toolbar,
                            Console,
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
                                WidgetKind::TextArea { scroll_y, .. } => PressAction::TextArea {
                                    rect: n.rect,
                                    pad_x: n.layout.pad_x,
                                    pad_y: n.layout.pad_y,
                                    scroll_y: *scroll_y,
                                    font_size: n.style.font_size,
                                    font_kind: n.style.font_kind,
                                },
                                WidgetKind::Stepper {
                                    label,
                                    value,
                                    min,
                                    max,
                                    step,
                                    ..
                                } => PressAction::Stepper {
                                    rect: n.rect,
                                    has_label: label.is_some(),
                                    value: *value,
                                    min: *min,
                                    max: *max,
                                    step: *step,
                                },
                                WidgetKind::Select { .. } => PressAction::Select,
                                WidgetKind::Chip { removable, .. } => PressAction::Chip {
                                    rect: n.rect,
                                    removable: *removable,
                                },
                                WidgetKind::Callout { dismissible, .. } => PressAction::Callout {
                                    rect: n.rect,
                                    dismissible: *dismissible,
                                },
                                WidgetKind::TreeView { .. } => PressAction::TreeView,
                                WidgetKind::Breadcrumb { .. } => PressAction::Breadcrumb,
                                WidgetKind::Table { .. } => PressAction::Table,
                                WidgetKind::Tabs { .. } => PressAction::Tabs,
                                WidgetKind::CodeView { .. } => PressAction::CodeView,
                                WidgetKind::ColorPicker { .. } => PressAction::ColorPicker,
                                WidgetKind::Scrub { .. } => PressAction::Scrub,
                                WidgetKind::Vec2Input { .. } => PressAction::Vec2,
                                WidgetKind::Vec3Input { .. } => PressAction::Vec3,
                                WidgetKind::LayerList { .. } => PressAction::LayerList,
                                WidgetKind::PropertyGrid { .. } => PressAction::PropertyGrid,
                                WidgetKind::Timeline { .. } => PressAction::Timeline,
                                WidgetKind::Toolbar { .. } => PressAction::Toolbar,
                                WidgetKind::Console { .. } => PressAction::Console,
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
                            PressAction::TextArea {
                                rect,
                                pad_x,
                                pad_y,
                                scroll_y,
                                font_size,
                                font_kind,
                            } => {
                                self.focused = Some(hit_id);
                                self.focus_visible = false;
                                if let Some(n) = self.tree.get_mut(hit_id) {
                                    if let WidgetKind::TextArea {
                                        value,
                                        cursor,
                                        select_all,
                                        ..
                                    } = &mut n.widget
                                    {
                                        let lx = (position.x - (rect.x + pad_x)).max(0.0);
                                        let ly = (position.y - (rect.y + pad_y) + scroll_y).max(0.0);
                                        *cursor = textarea_hit_test(
                                            value, lx, ly, font_size, font_kind, measurer,
                                        );
                                        *select_all = false;
                                    }
                                }
                                return (true, actions);
                            }
                            PressAction::Stepper {
                                rect,
                                has_label,
                                value,
                                min,
                                max,
                                step,
                            } => {
                                self.focused = Some(hit_id);
                                self.focus_visible = false;
                                let (_, minus_r, _, plus_r) = stepper_rects(rect, has_label);
                                if minus_r.contains(position) {
                                    let next = (value - step).clamp(min, max);
                                    if let Some(n) = self.tree.get_mut(hit_id) {
                                        if let WidgetKind::Stepper {
                                            value: v,
                                            editing_text,
                                            ..
                                        } = &mut n.widget
                                        {
                                            *v = next;
                                            *editing_text = None;
                                        }
                                    }
                                    self.fire_node_change(
                                        hit_id,
                                        UiValue::Number(next as f64),
                                        bindings,
                                        &mut actions,
                                    );
                                } else if plus_r.contains(position) {
                                    let next = (value + step).clamp(min, max);
                                    if let Some(n) = self.tree.get_mut(hit_id) {
                                        if let WidgetKind::Stepper {
                                            value: v,
                                            editing_text,
                                            ..
                                        } = &mut n.widget
                                        {
                                            *v = next;
                                            *editing_text = None;
                                        }
                                    }
                                    self.fire_node_change(
                                        hit_id,
                                        UiValue::Number(next as f64),
                                        bindings,
                                        &mut actions,
                                    );
                                }
                                return (true, actions);
                            }
                            PressAction::Select => {
                                self.focused = Some(hit_id);
                                self.focus_visible = false;
                                self.toggle_select(hit_id);
                                return (true, actions);
                            }
                            PressAction::Chip { rect, removable } => {
                                if removable && position.x >= rect.right() - 22.0 {
                                    self.pressed = None;
                                    self.fire_node_close(hit_id, bindings, &mut actions);
                                }
                                return (true, actions);
                            }
                            PressAction::Callout { rect, dismissible } => {
                                if dismissible
                                    && position.x >= rect.right() - 34.0
                                    && position.y <= rect.y + 38.0
                                {
                                    self.pressed = None;
                                    self.fire_node_close(hit_id, bindings, &mut actions);
                                }
                                return (true, actions);
                            }
                            PressAction::TreeView => {
                                self.focused = Some(hit_id);
                                self.focus_visible = false;
                                let hit = self.tree.get(hit_id).and_then(|n| {
                                    if let WidgetKind::TreeView {
                                        items, scroll_y, ..
                                    } = &n.widget
                                    {
                                        tree_view_hit_test(n.rect, items, *scroll_y, position)
                                    } else {
                                        None
                                    }
                                });
                                if let Some((item_id, is_toggle)) = hit {
                                    if is_toggle {
                                        self.fire_node_toggle(
                                            hit_id,
                                            UiValue::String(item_id),
                                            bindings,
                                            &mut actions,
                                        );
                                    } else {
                                        if let Some(n) = self.tree.get_mut(hit_id) {
                                            if let WidgetKind::TreeView { selected, .. } = &mut n.widget {
                                                *selected = item_id.clone();
                                            }
                                        }
                                        self.fire_node_change(
                                            hit_id,
                                            UiValue::String(item_id),
                                            bindings,
                                            &mut actions,
                                        );
                                    }
                                }
                                return (true, actions);
                            }
                            PressAction::Breadcrumb => {
                                let hit = self.tree.get(hit_id).and_then(|n| {
                                    if let WidgetKind::Breadcrumb { items } = &n.widget {
                                        breadcrumb_hit_test(n.rect, items, position, measurer)
                                    } else {
                                        None
                                    }
                                });
                                if let Some(val) = hit {
                                    self.fire_node_change(
                                        hit_id,
                                        UiValue::String(val),
                                        bindings,
                                        &mut actions,
                                    );
                                }
                                return (true, actions);
                            }
                            PressAction::Table => {
                                self.focused = Some(hit_id);
                                self.focus_visible = false;
                                let hit = self.tree.get(hit_id).and_then(|n| {
                                    if let WidgetKind::Table {
                                        columns,
                                        rows,
                                        multi_select,
                                        scroll_y,
                                        ..
                                    } = &n.widget
                                    {
                                        table_hit_test(
                                            n.rect,
                                            columns,
                                            rows,
                                            *multi_select,
                                            *scroll_y,
                                            position,
                                        )
                                    } else {
                                        None
                                    }
                                });
                                match hit {
                                    Some(TableHit::Header(col_key)) => {
                                        self.fire_node_sort(
                                            hit_id,
                                            UiValue::String(col_key),
                                            bindings,
                                            &mut actions,
                                        );
                                    }
                                    Some(TableHit::Row(row_id)) => {
                                        self.fire_node_change(
                                            hit_id,
                                            UiValue::String(row_id),
                                            bindings,
                                            &mut actions,
                                        );
                                    }
                                    None => {}
                                }
                                return (true, actions);
                            }
                            PressAction::Tabs => {
                                let hit = self.tree.get(hit_id).and_then(|n| {
                                    if let WidgetKind::Tabs { items, addable, .. } = &n.widget {
                                        tabs_hit_test(n.rect, items, *addable, position, measurer)
                                    } else {
                                        None
                                    }
                                });
                                match hit {
                                    Some(TabsHit::Select(tab_id)) => {
                                        self.fire_node_change(
                                            hit_id,
                                            UiValue::String(tab_id),
                                            bindings,
                                            &mut actions,
                                        );
                                    }
                                    Some(TabsHit::Close(tab_id)) => {
                                        self.fire_node_close_val(
                                            hit_id,
                                            UiValue::String(tab_id),
                                            bindings,
                                            &mut actions,
                                        );
                                    }
                                    Some(TabsHit::Add) => {
                                        self.fire_node_add(hit_id, bindings, &mut actions);
                                    }
                                    None => {}
                                }
                                return (true, actions);
                            }
                            PressAction::CodeView => {
                                self.focused = Some(hit_id);
                                self.focus_visible = false;
                                if let Some(n) = self.tree.get_mut(hit_id) {
                                    let r = n.rect;
                                    let fs = n.style.font_size;
                                    if let WidgetKind::CodeView {
                                        value,
                                        active_line,
                                        cursor,
                                        scroll_y,
                                        ..
                                    } = &mut n.widget
                                    {
                                        if let Some((li, cur)) =
                                            code_view_hit_test(r, value, *scroll_y, fs, position, measurer)
                                        {
                                            *active_line = li;
                                            *cursor = cur;
                                        }
                                    }
                                }
                                return (true, actions);
                            }
                            PressAction::ColorPicker => {
                                let info = self.tree.get(hit_id).and_then(|n| {
                                    if let WidgetKind::ColorPicker { swatches, .. } = &n.widget {
                                        Some((n.rect, swatches.clone()))
                                    } else {
                                        None
                                    }
                                });
                                if let Some((r, swatches)) = info {
                                    let lay = color_picker_layout(r, &swatches);
                                    if lay.sv_rect.contains(position) {
                                        self.dragging_color_picker = Some((hit_id, ColorPickerPart::Sv));
                                        self.drag_color_picker_to(hit_id, ColorPickerPart::Sv, position, bindings, &mut actions);
                                    } else if lay.hue_rect.inflate(3.0).contains(position) {
                                        self.dragging_color_picker = Some((hit_id, ColorPickerPart::Hue));
                                        self.drag_color_picker_to(hit_id, ColorPickerPart::Hue, position, bindings, &mut actions);
                                    } else if lay.alpha_rect.inflate(3.0).contains(position) {
                                        self.dragging_color_picker = Some((hit_id, ColorPickerPart::Alpha));
                                        self.drag_color_picker_to(hit_id, ColorPickerPart::Alpha, position, bindings, &mut actions);
                                    } else {
                                        for (sr, sc) in lay.swatch_rects {
                                            if sr.contains(position) {
                                                let (nh, ns, nv) = rgb_to_hsv(sc);
                                                if let Some(n) = self.tree.get_mut(hit_id) {
                                                    if let WidgetKind::ColorPicker { color, h, s, v, a, .. } = &mut n.widget {
                                                        *color = sc;
                                                        *h = nh;
                                                        *s = ns;
                                                        *v = nv;
                                                        *a = sc.a;
                                                    }
                                                }
                                                self.fire_node_change(hit_id, UiValue::Color(sc), bindings, &mut actions);
                                                break;
                                            }
                                        }
                                    }
                                }
                                return (true, actions);
                            }
                            PressAction::Scrub => {
                                if let Some(n) = self.tree.get(hit_id) {
                                    if let WidgetKind::Scrub { value, .. } = n.widget {
                                        self.dragging_scrub = Some((hit_id, None, position.x, value));
                                    }
                                }
                                return (true, actions);
                            }
                            PressAction::Vec2 => {
                                if let Some(n) = self.tree.get(hit_id) {
                                    if let WidgetKind::Vec2Input { label, values, .. } = &n.widget {
                                        let fields = vec_field_rects(n.rect, label.is_some(), 2);
                                        for (ax, fr) in fields.iter().enumerate() {
                                            if fr.contains(position) {
                                                self.dragging_scrub = Some((hit_id, Some(ax), position.x, values[ax]));
                                                break;
                                            }
                                        }
                                    }
                                }
                                return (true, actions);
                            }
                            PressAction::Vec3 => {
                                if let Some(n) = self.tree.get(hit_id) {
                                    if let WidgetKind::Vec3Input { label, values, .. } = &n.widget {
                                        let fields = vec_field_rects(n.rect, label.is_some(), 3);
                                        for (ax, fr) in fields.iter().enumerate() {
                                            if fr.contains(position) {
                                                self.dragging_scrub = Some((hit_id, Some(ax), position.x, values[ax]));
                                                break;
                                            }
                                        }
                                    }
                                }
                                return (true, actions);
                            }
                            PressAction::LayerList => {
                                let hit = self.tree.get(hit_id).and_then(|n| {
                                    if let WidgetKind::LayerList { items, scroll_y, .. } = &n.widget {
                                        layer_list_hit_test(n.rect, items, *scroll_y, position)
                                    } else {
                                        None
                                    }
                                });
                                match hit {
                                    Some(LayerHit::Select(id_s)) => {
                                        if let Some(n) = self.tree.get_mut(hit_id) {
                                            if let WidgetKind::LayerList { selected, .. } = &mut n.widget {
                                                *selected = id_s.clone();
                                            }
                                        }
                                        self.fire_node_change(hit_id, UiValue::String(id_s), bindings, &mut actions);
                                    }
                                    Some(LayerHit::ToggleVisible(id_s)) => {
                                        self.fire_node_toggle(
                                            hit_id,
                                            UiValue::Tuple(vec![UiValue::String(id_s), UiValue::String("visible".into())]),
                                            bindings,
                                            &mut actions,
                                        );
                                    }
                                    Some(LayerHit::ToggleLock(id_s)) => {
                                        self.fire_node_toggle(
                                            hit_id,
                                            UiValue::Tuple(vec![UiValue::String(id_s), UiValue::String("locked".into())]),
                                            bindings,
                                            &mut actions,
                                        );
                                    }
                                    Some(LayerHit::MoveUp(id_s)) => {
                                        self.fire_node_toggle(
                                            hit_id,
                                            UiValue::Tuple(vec![UiValue::String(id_s), UiValue::String("up".into())]),
                                            bindings,
                                            &mut actions,
                                        );
                                    }
                                    Some(LayerHit::MoveDown(id_s)) => {
                                        self.fire_node_toggle(
                                            hit_id,
                                            UiValue::Tuple(vec![UiValue::String(id_s), UiValue::String("down".into())]),
                                            bindings,
                                            &mut actions,
                                        );
                                    }
                                    None => {}
                                }
                                return (true, actions);
                            }
                            PressAction::PropertyGrid => {
                                if let Some(n) = self.tree.get_mut(hit_id) {
                                    if position.y <= n.rect.y + PROP_GRID_HEADER_H {
                                        if let WidgetKind::PropertyGrid { expanded, .. } = &mut n.widget {
                                            *expanded = !*expanded;
                                            self.layout_dirty = true;
                                        }
                                    }
                                }
                                return (true, actions);
                            }
                            PressAction::Timeline => {
                                let hit = self.tree.get(hit_id).and_then(|n| {
                                    if let WidgetKind::Timeline { duration, .. } = n.widget {
                                        timeline_hit_test(n.rect, duration, position)
                                    } else {
                                        None
                                    }
                                });
                                match hit {
                                    Some(TimelineHit::TogglePlay) => {
                                        self.fire_node_toggle(hit_id, UiValue::Bool(true), bindings, &mut actions);
                                    }
                                    Some(TimelineHit::ScrubFrame(f)) => {
                                        self.dragging_timeline = Some(hit_id);
                                        if let Some(n) = self.tree.get_mut(hit_id) {
                                            if let WidgetKind::Timeline { frame, .. } = &mut n.widget {
                                                *frame = f;
                                            }
                                        }
                                        self.fire_node_change(hit_id, UiValue::Number(f as f64), bindings, &mut actions);
                                    }
                                    None => {}
                                }
                                return (true, actions);
                            }
                            PressAction::Toolbar => {
                                let hit = self.tree.get(hit_id).and_then(|n| {
                                    if let WidgetKind::Toolbar { vertical, items, .. } = &n.widget {
                                        toolbar_hit_test(n.rect, *vertical, items, position)
                                    } else {
                                        None
                                    }
                                });
                                if let Some(tool_id) = hit {
                                    self.fire_node_change(hit_id, UiValue::String(tool_id), bindings, &mut actions);
                                }
                                return (true, actions);
                            }
                            PressAction::Console => {
                                let hit = self
                                    .tree
                                    .get(hit_id)
                                    .and_then(|n| console_hit_test(n.rect, position));
                                match hit {
                                    Some(ConsoleHit::Filter(lvl)) => {
                                        if let Some(n) = self.tree.get_mut(hit_id) {
                                            if let WidgetKind::Console { filter, .. } = &mut n.widget {
                                                *filter = lvl.clone();
                                            }
                                        }
                                        self.fire_node_change(hit_id, UiValue::String(lvl), bindings, &mut actions);
                                    }
                                    Some(ConsoleHit::Clear) => {
                                        self.fire_node_close(hit_id, bindings, &mut actions);
                                    }
                                    None => {}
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
                self.dragging_splitter = None;
                self.dragging_color_picker = None;
                self.dragging_scrub = None;
                self.dragging_timeline = None;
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
                            | WidgetKind::TextArea { .. }
                            | WidgetKind::Stepper { .. }
                            | WidgetKind::Select { .. }
                            | WidgetKind::SplitPane { .. }
                            | WidgetKind::TreeView { .. }
                            | WidgetKind::Breadcrumb { .. }
                            | WidgetKind::Table { .. }
                            | WidgetKind::Tabs { .. }
                            | WidgetKind::CodeView { .. }
                            | WidgetKind::ColorPicker { .. }
                            | WidgetKind::Scrub { .. }
                            | WidgetKind::Vec2Input { .. }
                            | WidgetKind::Vec3Input { .. }
                            | WidgetKind::LayerList { .. }
                            | WidgetKind::PropertyGrid { .. }
                            | WidgetKind::Timeline { .. }
                            | WidgetKind::Toolbar { .. }
                            | WidgetKind::Console { .. }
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
                // Allow vertical scrolling inside hovered TextArea, TreeView, Table, or CodeView
                if let Some(hid) = self.hovered {
                    if let Some(n) = self.tree.get_mut(hid) {
                        match &mut n.widget {
                            WidgetKind::TextArea { value, scroll_y, .. } => {
                                let line_h = (n.style.font_size * 1.44).round().max(16.0);
                                let lines = value.split('\n').count().max(1) as f32;
                                let content_h = lines * line_h + n.layout.pad_y * 2.0;
                                let max_s = (content_h - n.rect.height).max(0.0);
                                if max_s > 0.5 {
                                    *scroll_y = (*scroll_y - delta_y * 1.2).clamp(0.0, max_s);
                                    return (true, actions);
                                }
                            }
                            WidgetKind::TreeView { items, scroll_y, .. } => {
                                let content_h = items.len() as f32 * TREE_ROW_H + 8.0;
                                let max_s = (content_h - n.rect.height).max(0.0);
                                if max_s > 0.5 {
                                    *scroll_y = (*scroll_y - delta_y * 1.2).clamp(0.0, max_s);
                                    return (true, actions);
                                }
                            }
                            WidgetKind::Table { rows, scroll_y, .. } => {
                                let content_h = rows.len() as f32 * TABLE_ROW_H;
                                let body_h = (n.rect.height - TABLE_HEADER_H).max(1.0);
                                let max_s = (content_h - body_h).max(0.0);
                                if max_s > 0.5 {
                                    *scroll_y = (*scroll_y - delta_y * 1.2).clamp(0.0, max_s);
                                    return (true, actions);
                                }
                            }
                            WidgetKind::CodeView { value, scroll_y, .. } => {
                                let lines = value.split('\n').count().max(1) as f32;
                                let content_h = lines * CODE_LINE_H + 16.0;
                                let max_s = (content_h - n.rect.height).max(0.0);
                                if max_s > 0.5 {
                                    *scroll_y = (*scroll_y - delta_y * 1.2).clamp(0.0, max_s);
                                    return (true, actions);
                                }
                            }
                            WidgetKind::LayerList { items, scroll_y, .. } => {
                                let content_h = items.len() as f32 * LAYER_ROW_H + 8.0;
                                let max_s = (content_h - n.rect.height).max(0.0);
                                if max_s > 0.5 {
                                    *scroll_y = (*scroll_y - delta_y * 1.2).clamp(0.0, max_s);
                                    return (true, actions);
                                }
                            }
                            WidgetKind::Console { items, scroll_y, .. } => {
                                let content_h = items.len() as f32 * LOG_ROW_H + 8.0;
                                let body_h = (n.rect.height - 32.0).max(1.0);
                                let max_s = (content_h - body_h).max(0.0);
                                if max_s > 0.5 {
                                    *scroll_y = (*scroll_y - delta_y * 1.2).clamp(0.0, max_s);
                                    return (true, actions);
                                }
                            }
                            _ => {}
                        }
                    }
                }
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

    /// Processes IME composition/commit events for focused `TextInput`, `TextArea`, or searchable `Select`.
    pub fn on_ime(&mut self, event: ImeEvent, bindings: &Bindings) -> (bool, Vec<ActionEvent>) {
        let mut actions = Vec::new();
        let ImeEvent::Commit(text) = event else {
            return (false, actions);
        };
        if text.is_empty() {
            return (false, actions);
        }
        if let Some(root_id) = self.tree.root {
            if let Some(cp_id) = self.find_open_command_palette(root_id) {
                if let Some(n) = self.tree.get_mut(cp_id) {
                    if let WidgetKind::CommandPalette {
                        open: true,
                        query,
                        highlighted,
                        ..
                    } = &mut n.widget
                    {
                        for ch in text.chars().filter(|c| !c.is_control()) {
                            query.push(ch);
                        }
                        *highlighted = 0;
                        return (true, actions);
                    }
                }
            }
        }
        if let Some(sel_id) = self.open_select {
            if let Some(n) = self.tree.get_mut(sel_id) {
                if let WidgetKind::Select {
                    searchable: true,
                    open: true,
                    query,
                    highlighted,
                    ..
                } = &mut n.widget
                {
                    for ch in text.chars().filter(|c| !c.is_control()) {
                        query.push(ch);
                    }
                    *highlighted = 0;
                    return (true, actions);
                }
            }
        }
        let Some(fid) = self.focused else {
            return (false, actions);
        };
        let (new_val, expr, scope) = {
            let Some(node) = self.tree.get_mut(fid) else {
                self.focused = None;
                return (false, actions);
            };
            match &mut node.widget {
                WidgetKind::TextInput {
                    value,
                    cursor,
                    select_all,
                    ..
                }
                | WidgetKind::TextArea {
                    value,
                    cursor,
                    select_all,
                    ..
                } => {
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
                }
                _ => return (false, actions),
            }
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

    /// Processes keyboard input: open overlays (`Select`, `ContextMenu`, `Popover`, `Drawer`, `Dialog`),
    /// Tab/Shift+Tab focus navigation, Space/Enter/Arrow controls, `Stepper`, `TextArea`, and `TextInput`.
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

        // Priority 0: Open `CommandPalette` fuzzy search & navigation
        if let Some(root_id) = self.tree.root {
            if let Some(cp_id) = self.find_open_command_palette(root_id) {
                if self.handle_open_command_palette_key(cp_id, &key, bindings, &mut actions) {
                    return (true, actions);
                }
            }
        }

        // Priority 1: Keyboard navigation & live search inside open `Select` dropdown
        if let Some(sel_id) = self.open_select {
            if self.handle_open_select_key(sel_id, &key, bindings, &mut actions) {
                return (true, actions);
            }
        }

        // Priority 2: Keyboard navigation inside open `ContextMenu`
        if let Some(root_id) = self.tree.root {
            if let Some(cm_id) = self.find_open_context_menu(root_id) {
                if self.handle_open_context_menu_key(cm_id, &key, bindings, &mut actions) {
                    return (true, actions);
                }
            }
            // Priority 3: Escape closes open Popover, Drawer, or Dialog
            if key == Key::Escape {
                if let Some(pop_id) = self.find_open_popover(root_id) {
                    self.fire_node_close(pop_id, bindings, &mut actions);
                    return (true, actions);
                }
                if let Some(ov_id) = self.find_open_modal_widget(root_id) {
                    self.fire_node_close(ov_id, bindings, &mut actions);
                    return (true, actions);
                }
            }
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

        // Focused `CodeView` editable keyboard input
        if matches!(
            self.tree.get(fid).map(|n| &n.widget),
            Some(WidgetKind::CodeView { editable: true, .. })
        ) {
            return self.handle_codeview_key(fid, key, bindings, actions);
        }

        // Focused `TextArea` multiline editing
        if matches!(
            self.tree.get(fid).map(|n| &n.widget),
            Some(WidgetKind::TextArea { .. })
        ) {
            return self.handle_textarea_key(fid, key, bindings, actions);
        }

        // Focused `Stepper` keyboard increment/decrement and direct numeric input
        if matches!(
            self.tree.get(fid).map(|n| &n.widget),
            Some(WidgetKind::Stepper { .. })
        ) {
            return self.handle_stepper_key(fid, key, bindings, actions);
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
                    return (!in_modal, actions);
                }
                Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown | Key::Home | Key::End => {
                    if let Some(n) = self.tree.get(fid) {
                        match n.widget {
                            WidgetKind::Slider {
                                value,
                                min,
                                max,
                                step,
                                ..
                            } => {
                                let range = (max - min).max(1e-5);
                                let inc = if step > 0.0 { step } else { range * 0.02 };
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
                            WidgetKind::Select { .. } if key == Key::ArrowDown => {
                                self.toggle_select(fid);
                                return (true, actions);
                            }
                            _ => {}
                        }
                    }
                    return (false, actions);
                }
                Key::Space | Key::Enter => {
                    if let Some(n) = self.tree.get(fid) {
                        match &n.widget {
                            WidgetKind::Select { .. } => {
                                self.toggle_select(fid);
                                return (true, actions);
                            }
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

    fn fire_node_close(
        &mut self,
        id: NodeId,
        bindings: &Bindings,
        actions: &mut Vec<ActionEvent>,
    ) {
        let Some(n) = self.tree.get(id) else {
            return;
        };
        let on_close = n.on_close.clone();
        let scope = n.scope;
        if let Some(expr) = on_close {
            self.execute_event_expr(&expr, scope, bindings, None, actions);
        }
    }

    fn fire_node_close_val(
        &mut self,
        id: NodeId,
        val: UiValue,
        bindings: &Bindings,
        actions: &mut Vec<ActionEvent>,
    ) {
        let Some(n) = self.tree.get(id) else {
            return;
        };
        let on_close = n.on_close.clone();
        let scope = n.scope;
        if let Some(expr) = on_close {
            self.execute_event_expr(&expr, scope, bindings, Some(val), actions);
        }
    }

    fn fire_node_toggle(
        &mut self,
        id: NodeId,
        val: UiValue,
        bindings: &Bindings,
        actions: &mut Vec<ActionEvent>,
    ) {
        let Some(n) = self.tree.get(id) else {
            return;
        };
        let on_toggle = n.on_toggle.clone();
        let scope = n.scope;
        if let Some(expr) = on_toggle {
            self.execute_event_expr(&expr, scope, bindings, Some(val), actions);
        }
    }

    fn fire_node_sort(
        &mut self,
        id: NodeId,
        val: UiValue,
        bindings: &Bindings,
        actions: &mut Vec<ActionEvent>,
    ) {
        let Some(n) = self.tree.get(id) else {
            return;
        };
        let on_sort = n.on_sort.clone();
        let scope = n.scope;
        if let Some(expr) = on_sort {
            self.execute_event_expr(&expr, scope, bindings, Some(val), actions);
        }
    }

    fn fire_node_add(
        &mut self,
        id: NodeId,
        bindings: &Bindings,
        actions: &mut Vec<ActionEvent>,
    ) {
        let Some(n) = self.tree.get(id) else {
            return;
        };
        let on_add = n.on_add.clone();
        let scope = n.scope;
        if let Some(expr) = on_add {
            self.execute_event_expr(&expr, scope, bindings, None, actions);
        }
    }

    fn drag_color_picker_to(
        &mut self,
        id: NodeId,
        part: ColorPickerPart,
        pos: Point,
        bindings: &Bindings,
        actions: &mut Vec<ActionEvent>,
    ) {
        let next_col = {
            let Some(n) = self.tree.get_mut(id) else {
                return;
            };
            let r = n.rect;
            let WidgetKind::ColorPicker {
                color,
                h,
                s,
                v,
                a,
                swatches,
            } = &mut n.widget
            else {
                return;
            };
            let lay = color_picker_layout(r, swatches);
            match part {
                ColorPickerPart::Sv => {
                    *s = ((pos.x - lay.sv_rect.x) / lay.sv_rect.width.max(1.0)).clamp(0.0, 1.0);
                    *v = (1.0 - (pos.y - lay.sv_rect.y) / lay.sv_rect.height.max(1.0)).clamp(0.0, 1.0);
                }
                ColorPickerPart::Hue => {
                    *h = (((pos.x - lay.hue_rect.x) / lay.hue_rect.width.max(1.0)).clamp(0.0, 1.0)) * 359.5;
                }
                ColorPickerPart::Alpha => {
                    *a = ((pos.x - lay.alpha_rect.x) / lay.alpha_rect.width.max(1.0)).clamp(0.0, 1.0);
                }
            }
            *color = hsv_to_color(*h, *s, *v, *a);
            *color
        };
        self.fire_node_change(id, UiValue::Color(next_col), bindings, actions);
    }

    fn drag_scrub_to(
        &mut self,
        id: NodeId,
        axis: Option<usize>,
        start_x: f32,
        start_val: f32,
        cursor_x: f32,
        bindings: &Bindings,
        actions: &mut Vec<ActionEvent>,
    ) {
        let dx = cursor_x - start_x;
        let mult = if self.modifiers.shift { 0.2 } else { 1.0 };
        let emitted = {
            let Some(n) = self.tree.get_mut(id) else {
                return;
            };
            match &mut n.widget {
                WidgetKind::Scrub {
                    value,
                    min,
                    max,
                    step,
                    ..
                } => {
                    let delta = (dx * 0.25) * (*step).max(0.05) * mult;
                    *value = (start_val + delta).clamp(*min, *max);
                    Some(UiValue::Number(*value as f64))
                }
                WidgetKind::Vec2Input { values, step, .. } => {
                    let ax = axis.unwrap_or(0).min(1);
                    values[ax] = start_val + (dx * 0.25) * (*step).max(0.05) * mult;
                    Some(UiValue::Tuple(vec![
                        UiValue::Number(values[0] as f64),
                        UiValue::Number(values[1] as f64),
                    ]))
                }
                WidgetKind::Vec3Input { values, step, .. } => {
                    let ax = axis.unwrap_or(0).min(2);
                    values[ax] = start_val + (dx * 0.25) * (*step).max(0.05) * mult;
                    Some(UiValue::Tuple(vec![
                        UiValue::Number(values[0] as f64),
                        UiValue::Number(values[1] as f64),
                        UiValue::Number(values[2] as f64),
                    ]))
                }
                _ => None,
            }
        };
        if let Some(val) = emitted {
            self.fire_node_change(id, val, bindings, actions);
        }
    }

    fn find_split_handle_at(&self, id: NodeId, pos: Point) -> Option<(NodeId, bool)> {
        let n = self.tree.get(id)?;
        for &c in n.children.iter().rev() {
            if let Some(found) = self.find_split_handle_at(c, pos) {
                return Some(found);
            }
        }
        if let WidgetKind::SplitPane {
            vertical,
            ratio,
            min_first,
            min_second,
        } = n.widget
        {
            let (_, handle, _) = split_pane_rects(n.rect, vertical, ratio, min_first, min_second);
            if handle.inflate(3.0).contains(pos) {
                return Some((id, vertical));
            }
        }
        None
    }

    fn drag_splitter_to(
        &mut self,
        sp_id: NodeId,
        pos: Point,
        bindings: &Bindings,
        actions: &mut Vec<ActionEvent>,
    ) {
        let next_ratio = {
            let Some(n) = self.tree.get_mut(sp_id) else {
                return;
            };
            let WidgetKind::SplitPane {
                vertical,
                ratio,
                min_first,
                min_second,
            } = &mut n.widget
            else {
                return;
            };
            let total = if *vertical { n.rect.height } else { n.rect.width };
            let usable = (total - 6.0).max(1.0);
            let raw = if *vertical {
                (pos.y - n.rect.y) / usable
            } else {
                (pos.x - n.rect.x) / usable
            };
            let min_r = (*min_first / usable).clamp(0.05, 0.85);
            let max_r = (1.0 - *min_second / usable).clamp(min_r, 0.95);
            *ratio = raw.clamp(min_r, max_r);
            *ratio
        };
        self.layout_dirty = true;
        self.fire_node_change(sp_id, UiValue::Number(next_ratio as f64), bindings, actions);
    }

    fn find_open_command_palette(&self, id: NodeId) -> Option<NodeId> {
        let n = self.tree.get(id)?;
        for &c in n.children.iter().rev() {
            if let Some(found) = self.find_open_command_palette(c) {
                return Some(found);
            }
        }
        if matches!(n.widget, WidgetKind::CommandPalette { open: true, .. }) {
            Some(id)
        } else {
            None
        }
    }

    fn handle_open_command_palette_click(
        &mut self,
        cp_id: NodeId,
        pos: Point,
        bindings: &Bindings,
        actions: &mut Vec<ActionEvent>,
    ) {
        let Some(n) = self.tree.get(cp_id) else {
            return;
        };
        let WidgetKind::CommandPalette { items, query, .. } = &n.widget else {
            return;
        };
        let filtered = filter_commands(items, query);
        let pr = command_palette_rect(self.last_viewport, filtered.len());
        if !pr.contains(pos) {
            self.fire_node_close(cp_id, bindings, actions);
            return;
        }
        let list_y = pr.y + 56.0;
        if pos.y >= list_y && !filtered.is_empty() {
            let idx = ((pos.y - list_y) / 38.0).floor() as usize;
            if let Some(&item_idx) = filtered.get(idx) {
                let chosen = items[item_idx].id.clone();
                self.fire_node_change(cp_id, UiValue::String(chosen), bindings, actions);
                self.fire_node_close(cp_id, bindings, actions);
            }
        }
    }

    fn handle_open_command_palette_key(
        &mut self,
        cp_id: NodeId,
        key: &Key,
        bindings: &Bindings,
        actions: &mut Vec<ActionEvent>,
    ) -> bool {
        let Some(n) = self.tree.get_mut(cp_id) else {
            return false;
        };
        let WidgetKind::CommandPalette {
            items,
            query,
            highlighted,
            ..
        } = &mut n.widget
        else {
            return false;
        };
        let filtered = filter_commands(items, query);
        let vis_len = filtered.len().min(7);
        match key {
            Key::Escape => {
                query.clear();
                self.fire_node_close(cp_id, bindings, actions);
                true
            }
            Key::ArrowDown => {
                if vis_len > 0 {
                    *highlighted = (*highlighted + 1) % vis_len;
                }
                true
            }
            Key::ArrowUp => {
                if vis_len > 0 {
                    *highlighted = (*highlighted + vis_len - 1) % vis_len;
                }
                true
            }
            Key::Enter => {
                let chosen = filtered.get(*highlighted).map(|&idx| items[idx].id.clone());
                query.clear();
                if let Some(id) = chosen {
                    self.fire_node_change(cp_id, UiValue::String(id), bindings, actions);
                }
                self.fire_node_close(cp_id, bindings, actions);
                true
            }
            Key::Backspace => {
                query.pop();
                *highlighted = 0;
                true
            }
            Key::Space => {
                query.push(' ');
                *highlighted = 0;
                true
            }
            Key::Character(s) if !self.modifiers.ctrl && !self.modifiers.alt => {
                for ch in s.chars().filter(|c| !c.is_control()) {
                    query.push(ch);
                }
                *highlighted = 0;
                true
            }
            _ => false,
        }
    }

    fn handle_codeview_key(
        &mut self,
        fid: NodeId,
        key: Key,
        bindings: &Bindings,
        mut actions: Vec<ActionEvent>,
    ) -> (bool, Vec<ActionEvent>) {
        let (changed, new_val, expr, scope) = {
            let Some(node) = self.tree.get_mut(fid) else {
                self.focused = None;
                return (false, actions);
            };
            let WidgetKind::CodeView {
                value,
                active_line,
                cursor,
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
                Key::ArrowLeft => {
                    if *cursor > 0 {
                        *cursor -= 1;
                    }
                    *active_line = cursor_to_line_col(value, *cursor).0;
                    return (true, actions);
                }
                Key::ArrowRight => {
                    if *cursor < chars.len() {
                        *cursor += 1;
                    }
                    *active_line = cursor_to_line_col(value, *cursor).0;
                    return (true, actions);
                }
                Key::ArrowUp => {
                    let (line, col) = cursor_to_line_col(value, *cursor);
                    if line > 0 {
                        *cursor = line_col_to_cursor(value, line - 1, col);
                        *active_line = line - 1;
                    }
                    return (true, actions);
                }
                Key::ArrowDown => {
                    let (line, col) = cursor_to_line_col(value, *cursor);
                    *cursor = line_col_to_cursor(value, line + 1, col);
                    *active_line = cursor_to_line_col(value, *cursor).0;
                    return (true, actions);
                }
                Key::Enter => {
                    chars.insert(*cursor, '\n');
                    *cursor += 1;
                    changed = true;
                }
                Key::Backspace => {
                    if *cursor > 0 {
                        chars.remove(*cursor - 1);
                        *cursor -= 1;
                        changed = true;
                    }
                }
                Key::Space => {
                    chars.insert(*cursor, ' ');
                    *cursor += 1;
                    changed = true;
                }
                Key::Character(s) if !self.modifiers.ctrl && !self.modifiers.alt => {
                    for ch in s.chars().filter(|c| !c.is_control()) {
                        chars.insert(*cursor, ch);
                        *cursor += 1;
                        changed = true;
                    }
                }
                _ => return (false, actions),
            }
            if changed {
                let next: String = chars.into_iter().collect();
                *active_line = cursor_to_line_col(&next, *cursor).0;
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

    fn close_open_select(&mut self) {
        if let Some(prev) = self.open_select.take() {
            if let Some(n) = self.tree.get_mut(prev) {
                if let WidgetKind::Select { open, query, .. } = &mut n.widget {
                    *open = false;
                    query.clear();
                }
            }
        }
    }

    fn toggle_select(&mut self, id: NodeId) {
        if self.open_select == Some(id) {
            self.close_open_select();
            return;
        }
        self.close_open_select();
        if let Some(n) = self.tree.get_mut(id) {
            if let WidgetKind::Select {
                value,
                options,
                open,
                query,
                highlighted,
                ..
            } = &mut n.widget
            {
                *open = true;
                query.clear();
                *highlighted = options.iter().position(|o| o.value == *value).unwrap_or(0);
                self.open_select = Some(id);
            }
        }
    }

    fn handle_open_select_click(
        &mut self,
        sel_id: NodeId,
        pos: Point,
        bindings: &Bindings,
        actions: &mut Vec<ActionEvent>,
    ) -> bool {
        let Some(n) = self.tree.get(sel_id) else {
            self.open_select = None;
            return false;
        };
        let trigger_rect = n.rect;
        let WidgetKind::Select {
            options,
            searchable,
            open: true,
            query,
            ..
        } = &n.widget
        else {
            self.open_select = None;
            return false;
        };
        let filtered = filter_select_options(options, query);
        let popup = select_popup_rect(trigger_rect, self.last_viewport, *searchable, filtered.len());
        if popup.contains(pos) {
            let list_y = popup.y + 6.0 + if *searchable { 36.0 } else { 0.0 };
            if pos.y >= list_y && !filtered.is_empty() {
                let idx = ((pos.y - list_y) / 32.0).floor() as usize;
                if let Some(&opt_idx) = filtered.get(idx) {
                    let chosen = options[opt_idx].value.clone();
                    if let Some(nm) = self.tree.get_mut(sel_id) {
                        if let WidgetKind::Select {
                            value,
                            open,
                            query,
                            ..
                        } = &mut nm.widget
                        {
                            *value = chosen.clone();
                            *open = false;
                            query.clear();
                        }
                    }
                    self.open_select = None;
                    self.fire_node_change(sel_id, UiValue::String(chosen), bindings, actions);
                }
            }
            return true;
        }
        // Clicking the trigger itself toggles closed cleanly
        self.close_open_select();
        trigger_rect.contains(pos)
    }

    fn handle_open_select_key(
        &mut self,
        sel_id: NodeId,
        key: &Key,
        bindings: &Bindings,
        actions: &mut Vec<ActionEvent>,
    ) -> bool {
        let Some(n) = self.tree.get_mut(sel_id) else {
            self.open_select = None;
            return false;
        };
        let WidgetKind::Select {
            value,
            options,
            searchable,
            open: open @ true,
            query,
            highlighted,
            ..
        } = &mut n.widget
        else {
            self.open_select = None;
            return false;
        };
        let filtered = filter_select_options(options, query);
        let vis_len = filtered.len().min(7);
        match key {
            Key::Escape => {
                *open = false;
                query.clear();
                self.open_select = None;
                true
            }
            Key::ArrowDown => {
                if vis_len > 0 {
                    *highlighted = (*highlighted + 1) % vis_len;
                }
                true
            }
            Key::ArrowUp => {
                if vis_len > 0 {
                    *highlighted = (*highlighted + vis_len - 1) % vis_len;
                }
                true
            }
            Key::Enter => {
                if let Some(&opt_idx) = filtered.get(*highlighted) {
                    let chosen = options[opt_idx].value.clone();
                    *value = chosen.clone();
                    *open = false;
                    query.clear();
                    self.open_select = None;
                    self.fire_node_change(sel_id, UiValue::String(chosen), bindings, actions);
                }
                true
            }
            Key::Backspace if *searchable => {
                query.pop();
                *highlighted = 0;
                true
            }
            Key::Space if *searchable => {
                query.push(' ');
                *highlighted = 0;
                true
            }
            Key::Character(s) if *searchable && !self.modifiers.ctrl && !self.modifiers.alt => {
                for ch in s.chars().filter(|c| !c.is_control()) {
                    query.push(ch);
                }
                *highlighted = 0;
                true
            }
            _ => false,
        }
    }

    fn find_open_context_menu(&self, id: NodeId) -> Option<NodeId> {
        let n = self.tree.get(id)?;
        for &c in n.children.iter().rev() {
            if let Some(found) = self.find_open_context_menu(c) {
                return Some(found);
            }
        }
        if matches!(n.widget, WidgetKind::ContextMenu { open: true, .. }) {
            Some(id)
        } else {
            None
        }
    }

    fn handle_open_context_menu_click(
        &mut self,
        cm_id: NodeId,
        pos: Point,
        bindings: &Bindings,
        actions: &mut Vec<ActionEvent>,
    ) {
        let Some(n) = self.tree.get(cm_id) else {
            return;
        };
        let WidgetKind::ContextMenu {
            items, anchor_pos, ..
        } = &n.widget
        else {
            return;
        };
        let anchor = anchor_pos.unwrap_or(Point::new(n.rect.x, n.rect.y));
        let mr = context_menu_rect(anchor, items, self.last_viewport);
        let mut selected_val = None;
        if mr.contains(pos) {
            let mut y = mr.y + 5.0;
            for item in items {
                let row_h = if item.separator { 9.0 } else { 31.0 };
                if !item.separator && !item.disabled && pos.y >= y && pos.y < y + row_h {
                    selected_val = Some(item.value.clone());
                    break;
                }
                y += row_h;
            }
        }
        if let Some(val) = selected_val {
            self.fire_node_change(cm_id, UiValue::String(val), bindings, actions);
        }
        self.fire_node_close(cm_id, bindings, actions);
    }

    fn handle_open_context_menu_key(
        &mut self,
        cm_id: NodeId,
        key: &Key,
        bindings: &Bindings,
        actions: &mut Vec<ActionEvent>,
    ) -> bool {
        let Some(n) = self.tree.get_mut(cm_id) else {
            return false;
        };
        let WidgetKind::ContextMenu {
            items, highlighted, ..
        } = &mut n.widget
        else {
            return false;
        };
        let selectable: Vec<usize> = items
            .iter()
            .enumerate()
            .filter(|(_, it)| !it.separator && !it.disabled)
            .map(|(i, _)| i)
            .collect();
        match key {
            Key::Escape => {
                self.fire_node_close(cm_id, bindings, actions);
                true
            }
            Key::ArrowDown => {
                if !selectable.is_empty() {
                    let cur = selectable.iter().position(|&i| i == *highlighted).unwrap_or(0);
                    *highlighted = selectable[(cur + 1) % selectable.len()];
                }
                true
            }
            Key::ArrowUp => {
                if !selectable.is_empty() {
                    let cur = selectable.iter().position(|&i| i == *highlighted).unwrap_or(0);
                    *highlighted = selectable[(cur + selectable.len() - 1) % selectable.len()];
                }
                true
            }
            Key::Enter => {
                let chosen = items
                    .get(*highlighted)
                    .filter(|it| !it.separator && !it.disabled)
                    .map(|it| it.value.clone());
                if let Some(val) = chosen {
                    self.fire_node_change(cm_id, UiValue::String(val), bindings, actions);
                }
                self.fire_node_close(cm_id, bindings, actions);
                true
            }
            _ => false,
        }
    }

    fn find_open_popover(&self, id: NodeId) -> Option<NodeId> {
        let n = self.tree.get(id)?;
        for &c in n.children.iter().rev() {
            if let Some(found) = self.find_open_popover(c) {
                return Some(found);
            }
        }
        if matches!(n.widget, WidgetKind::Popover { open: true, .. }) {
            Some(id)
        } else {
            None
        }
    }

    fn popover_card_rect(&self, id: NodeId) -> Rect {
        let Some(n) = self.tree.get(id) else {
            return Rect::ZERO;
        };
        let w = n.layout.w.unwrap_or(match &n.widget {
            WidgetKind::Popover { width, .. } => *width,
            _ => 240.0,
        });
        let h = n.layout.h.unwrap_or(n.content_height.max(88.0));
        let x = (n.rect.x + n.layout.offset.0)
            .clamp(8.0, (self.last_viewport.width - w - 8.0).max(8.0));
        let y = (n.rect.y + n.layout.offset.1)
            .clamp(8.0, (self.last_viewport.height - h - 8.0).max(8.0));
        Rect::new(x, y, w, h)
    }

    fn find_open_modal_widget(&self, id: NodeId) -> Option<NodeId> {
        let n = self.tree.get(id)?;
        for &c in n.children.iter().rev() {
            if let Some(found) = self.find_open_modal_widget(c) {
                return Some(found);
            }
        }
        if matches!(
            n.widget,
            WidgetKind::Drawer { open: true, .. } | WidgetKind::Dialog { open: true, .. }
        ) {
            Some(id)
        } else {
            None
        }
    }

    fn modal_widget_rects(&self, id: NodeId) -> Option<(Rect, Rect)> {
        let n = self.tree.get(id)?;
        let win_rect = Rect::new(0.0, 0.0, self.last_viewport.width, self.last_viewport.height);
        let progress = match &n.control_anim {
            ControlAnim::Overlay { progress, .. } => progress.value.max(0.01),
            _ => 1.0,
        };
        let panel = match &n.widget {
            WidgetKind::Drawer {
                side, panel_size, ..
            } => drawer_panel_rect(win_rect, side, n.layout.w.unwrap_or(*panel_size), progress),
            WidgetKind::Dialog {
                panel_w, panel_h, ..
            } => dialog_panel_rect(
                win_rect,
                n.layout.w.unwrap_or(*panel_w),
                n.layout.h.or(*panel_h).unwrap_or(236.0),
                progress,
            ),
            _ => return None,
        };
        let close_r = Rect::new(panel.right() - 44.0, panel.y + 14.0, 30.0, 30.0);
        Some((panel, close_r))
    }

    fn find_deepest_context_menu_target(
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
            match self.find_deepest_context_menu_target(c, pos, next_clip) {
                HitOutcome::Hit(h) => return HitOutcome::Hit(h),
                HitOutcome::Blocked => return HitOutcome::Blocked,
                HitOutcome::Miss => {}
            }
        }
        if !n.is_transparent_container() && n.on_context_menu.is_some() {
            return HitOutcome::Hit(id);
        }
        HitOutcome::Miss
    }

    fn handle_textarea_key(
        &mut self,
        fid: NodeId,
        key: Key,
        bindings: &Bindings,
        mut actions: Vec<ActionEvent>,
    ) -> (bool, Vec<ActionEvent>) {
        let (changed, new_val, expr, scope) = {
            let Some(node) = self.tree.get_mut(fid) else {
                self.focused = None;
                return (false, actions);
            };
            let WidgetKind::TextArea {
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
                    let (line, _) = cursor_to_line_col(value, *cursor);
                    *cursor = line_col_to_cursor(value, line, 0);
                    return (true, actions);
                }
                Key::End => {
                    *select_all = false;
                    let (line, _) = cursor_to_line_col(value, *cursor);
                    *cursor = line_col_to_cursor(value, line, usize::MAX);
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
                Key::ArrowUp => {
                    *select_all = false;
                    let (line, col) = cursor_to_line_col(value, *cursor);
                    if line > 0 {
                        *cursor = line_col_to_cursor(value, line - 1, col);
                    }
                    return (true, actions);
                }
                Key::ArrowDown => {
                    *select_all = false;
                    let (line, col) = cursor_to_line_col(value, *cursor);
                    *cursor = line_col_to_cursor(value, line + 1, col);
                    return (true, actions);
                }
                Key::Character(ref s) if self.modifiers.ctrl && s.eq_ignore_ascii_case("a") => {
                    *select_all = true;
                    *cursor = chars.len();
                    return (true, actions);
                }
                Key::Enter => {
                    if *select_all {
                        chars.clear();
                        *cursor = 0;
                        *select_all = false;
                    }
                    chars.insert(*cursor, '\n');
                    *cursor += 1;
                    changed = true;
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

    fn handle_stepper_key(
        &mut self,
        fid: NodeId,
        key: Key,
        bindings: &Bindings,
        mut actions: Vec<ActionEvent>,
    ) -> (bool, Vec<ActionEvent>) {
        let Some(node) = self.tree.get_mut(fid) else {
            return (false, actions);
        };
        let WidgetKind::Stepper {
            value,
            min,
            max,
            step,
            editing_text,
            ..
        } = &mut node.widget
        else {
            return (false, actions);
        };
        let mult = if self.modifiers.shift { 10.0 } else { 1.0 };
        match key {
            Key::Escape => {
                *editing_text = None;
                self.focused = None;
                self.focus_visible = false;
                (true, actions)
            }
            Key::ArrowUp | Key::ArrowRight => {
                *editing_text = None;
                let next = (*value + *step * mult).clamp(*min, *max);
                *value = next;
                self.fire_node_change(fid, UiValue::Number(next as f64), bindings, &mut actions);
                (true, actions)
            }
            Key::ArrowDown | Key::ArrowLeft => {
                *editing_text = None;
                let next = (*value - *step * mult).clamp(*min, *max);
                *value = next;
                self.fire_node_change(fid, UiValue::Number(next as f64), bindings, &mut actions);
                (true, actions)
            }
            Key::Home => {
                *editing_text = None;
                let next = *min;
                *value = next;
                self.fire_node_change(fid, UiValue::Number(next as f64), bindings, &mut actions);
                (true, actions)
            }
            Key::End => {
                *editing_text = None;
                let next = *max;
                *value = next;
                self.fire_node_change(fid, UiValue::Number(next as f64), bindings, &mut actions);
                (true, actions)
            }
            Key::Enter => {
                if let Some(txt) = editing_text.take() {
                    if let Ok(parsed) = txt.trim().parse::<f32>() {
                        let next = parsed.clamp(*min, *max);
                        *value = next;
                        self.fire_node_change(
                            fid,
                            UiValue::Number(next as f64),
                            bindings,
                            &mut actions,
                        );
                    }
                }
                (true, actions)
            }
            Key::Backspace => {
                let buf = editing_text
                    .get_or_insert_with(|| format_stepper_value(*value, *step, None));
                buf.pop();
                (true, actions)
            }
            Key::Character(s) if !self.modifiers.ctrl && !self.modifiers.alt => {
                let valid: String = s
                    .chars()
                    .filter(|c| c.is_ascii_digit() || *c == '.' || *c == '-')
                    .collect();
                if valid.is_empty() {
                    return (false, actions);
                }
                let buf = editing_text.get_or_insert_with(String::new);
                buf.push_str(&valid);
                (true, actions)
            }
            _ => (false, actions),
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

    fn step_layout_springs(
        &mut self,
        id: NodeId,
        dt: f32,
        measurer: &dyn TextMeasurer,
    ) -> bool {
        let mut moving = false;
        let smooth_target: Option<f32> = self.tree.get(id).and_then(|n| {
            if !matches!(n.control_anim, ControlAnim::SmoothHeight { .. }) {
                return None;
            }
            if let Some(target_h) = n.layout.h {
                return Some(target_h);
            }
            let is_exp = n.layout.smooth_expanded?;
            if !is_exp {
                return Some(0.0);
            }
            // Wait for initial layout to provide a real container width before snapping.
            let avail_w = if n.rect.width > 12.0 {
                n.rect.width
            } else if let Some(pid) = n.parent {
                self.tree
                    .get(pid)
                    .map(|p| (p.rect.width - p.layout.pad_x * 2.0).max(0.0))
                    .unwrap_or(0.0)
            } else {
                0.0
            };
            if avail_w <= 12.0 {
                return None;
            }
            Some(self.measure_natural_col_height(id, avail_w, measurer))
        });

        let children = if let Some(n) = self.tree.get_mut(id) {
            match &mut n.control_anim {
                ControlAnim::Scroll { scroll_y } => {
                    moving |= scroll_y.step(dt);
                }
                ControlAnim::SmoothHeight { height, init } => {
                    if let Some(target_h) = smooth_target {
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
            moving |= self.step_layout_springs(c, dt, measurer);
        }
        moving
    }

    fn measure_natural_col_height(
        &self,
        id: NodeId,
        avail_w: f32,
        measurer: &dyn TextMeasurer,
    ) -> f32 {
        let Some(n) = self.tree.get(id) else {
            return 0.0;
        };
        let inner_w = (avail_w - n.layout.pad_x * 2.0).max(0.0);
        let kids = self.tree.visual_children(id);
        if kids.is_empty() {
            return n.layout.pad_y * 2.0;
        }
        let sum: f32 = kids
            .iter()
            .map(|&c| self.estimate_height(c, inner_w, measurer))
            .sum();
        sum + n.layout.gap * kids.len().saturating_sub(1) as f32 + n.layout.pad_y * 2.0
    }

    fn effective_height(&self, id: NodeId) -> Option<f32> {
        let n = self.tree.get(id)?;
        if let ControlAnim::SmoothHeight { height, init: true } = &n.control_anim {
            Some(height.value.max(0.0))
        } else if n.layout.smooth_h && n.layout.smooth_expanded == Some(false) {
            Some(0.0)
        } else {
            n.layout.h
        }
    }

    fn layout_node(&mut self, id: NodeId, bounds: Rect, measurer: &dyn TextMeasurer) {
        let (widget_disc, pad_x, pad_y, gap, align, cols, row_h, scrollable, scroll_y, effective_bounds) = {
            let Some(n) = self.tree.get_mut(id) else {
                return;
            };
            n.rect = bounds;
            let scroll_y = match &n.control_anim {
                ControlAnim::Scroll { scroll_y } => scroll_y.value,
                _ => 0.0,
            };
            let win_rect = Rect::new(0.0, 0.0, self.last_viewport.width, self.last_viewport.height);
            let effective_bounds = match &n.widget {
                WidgetKind::Drawer {
                    open,
                    side,
                    panel_size,
                    title,
                } => {
                    let progress = match &n.control_anim {
                        ControlAnim::Overlay { progress, init } => {
                            if !*init && *open {
                                1.0
                            } else {
                                progress.value
                            }
                        }
                        _ => 1.0,
                    };
                    let panel = drawer_panel_rect(
                        win_rect,
                        side,
                        n.layout.w.unwrap_or(*panel_size),
                        progress.max(0.01),
                    );
                    let header_h = if title.is_some() { 50.0 } else { 12.0 };
                    Rect::new(
                        panel.x,
                        panel.y + header_h,
                        panel.width,
                        (panel.height - header_h).max(0.0),
                    )
                }
                WidgetKind::Dialog {
                    open,
                    panel_w,
                    panel_h,
                    title,
                } => {
                    let progress = match &n.control_anim {
                        ControlAnim::Overlay { progress, init } => {
                            if !*init && *open {
                                1.0
                            } else {
                                progress.value
                            }
                        }
                        _ => 1.0,
                    };
                    let panel = dialog_panel_rect(
                        win_rect,
                        n.layout.w.unwrap_or(*panel_w),
                        n.layout.h.or(*panel_h).unwrap_or(236.0),
                        progress.max(0.01),
                    );
                    let header_h = if title.is_some() { 46.0 } else { 8.0 };
                    Rect::new(
                        panel.x,
                        panel.y + header_h,
                        panel.width,
                        (panel.height - header_h).max(0.0),
                    )
                }
                WidgetKind::Popover { width, .. } => {
                    let pw = n.layout.w.unwrap_or(*width);
                    let ph = n.layout.h.unwrap_or(220.0);
                    let x = (bounds.x + n.layout.offset.0)
                        .clamp(8.0, (self.last_viewport.width - pw - 8.0).max(8.0));
                    let y = (bounds.y + n.layout.offset.1)
                        .clamp(8.0, (self.last_viewport.height - ph - 8.0).max(8.0));
                    Rect::new(x, y, pw, ph)
                }
                WidgetKind::Callout { description, .. } => {
                    let top_off = if description.is_some() { 54.0 } else { 36.0 };
                    Rect::new(
                        bounds.x + 32.0,
                        bounds.y + top_off,
                        (bounds.width - 48.0).max(20.0),
                        (bounds.height - top_off).max(0.0),
                    )
                }
                WidgetKind::PropertyGrid { expanded, .. } => {
                    if *expanded {
                        Rect::new(
                            bounds.x,
                            bounds.y + PROP_GRID_HEADER_H,
                            bounds.width,
                            (bounds.height - PROP_GRID_HEADER_H).max(0.0),
                        )
                    } else {
                        Rect::new(bounds.x, bounds.y + PROP_GRID_HEADER_H, bounds.width, 0.0)
                    }
                }
                _ => bounds,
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
                effective_bounds,
            )
        };

        let right_scroll_pad = if scrollable { 10.0 } else { 0.0 };
        let inner = Rect::new(
            effective_bounds.x + pad_x,
            effective_bounds.y + pad_y,
            (effective_bounds.width - pad_x * 2.0 - right_scroll_pad).max(0.0),
            (effective_bounds.height - pad_y * 2.0).max(0.0),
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
            ContainerLayout::SplitPane => {
                let split_info = self.tree.get(id).and_then(|n| {
                    if let WidgetKind::SplitPane {
                        vertical,
                        ratio,
                        min_first,
                        min_second,
                    } = n.widget
                    {
                        Some((vertical, ratio, min_first, min_second))
                    } else {
                        None
                    }
                });
                if let Some((vertical, ratio, min_first, min_second)) = split_info {
                    let (r1, _, r2) = split_pane_rects(inner, vertical, ratio, min_first, min_second);
                    if let Some(&c0) = vis_children.first() {
                        self.layout_node(c0, r1, measurer);
                    }
                    if let Some(&c1) = vis_children.get(1) {
                        self.layout_node(c1, r2, measurer);
                    }
                }
                if let Some(n) = self.tree.get_mut(id) {
                    n.content_height = bounds.height;
                }
            }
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
            WidgetKind::Kbd { keys } => {
                let tw = measurer.measure_width(FontKind::Mono, keys, n.style.font_size);
                tw.ceil() + n.layout.pad_x * 2.0 + 4.0
            }
            WidgetKind::Chip {
                label,
                icon,
                dot,
                removable,
            } => {
                let tw = measurer.measure_width(n.style.font_kind, label, n.style.font_size);
                let lead = if icon.is_some() {
                    16.0
                } else if *dot {
                    10.0
                } else {
                    0.0
                };
                let trail = if *removable { 18.0 } else { 0.0 };
                tw.ceil() + n.layout.pad_x * 2.0 + lead + trail + 4.0
            }
            WidgetKind::Spinner { label, .. } => {
                if let Some(lbl) = label {
                    measurer
                        .measure_width(n.style.font_kind, lbl, n.style.font_size)
                        .ceil()
                        + 34.0
                } else {
                    24.0
                }
            }
            WidgetKind::Stepper { .. } => 136.0,
            WidgetKind::Select { .. } => 210.0,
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
            WidgetKind::Kbd { .. } => 22.0,
            WidgetKind::Chip { .. } => 26.0,
            WidgetKind::Spinner { .. } => 24.0,
            WidgetKind::Skeleton => 14.0,
            WidgetKind::Stepper { label, .. } => if label.is_some() { 54.0 } else { 34.0 },
            WidgetKind::TextArea { .. } => 104.0,
            WidgetKind::Select { .. } => 36.0,
            WidgetKind::Breadcrumb { .. } => 30.0,
            WidgetKind::Tabs { .. } => 40.0,
            WidgetKind::TreeView { .. }
            | WidgetKind::Table { .. }
            | WidgetKind::CodeView { .. }
            | WidgetKind::LayerList { .. }
            | WidgetKind::Console { .. } => 180.0,
            WidgetKind::ColorPicker { .. } => 228.0,
            WidgetKind::Scrub { .. } | WidgetKind::Vec2Input { .. } | WidgetKind::Vec3Input { .. } => 30.0,
            WidgetKind::Timeline { .. } => 156.0,
            WidgetKind::PropertyGrid { expanded, .. } => {
                if !*expanded {
                    PROP_GRID_HEADER_H
                } else {
                    let kids = self.tree.visual_children(id);
                    let sum: f32 = kids
                        .iter()
                        .map(|&c| self.estimate_height(c, inner_w, measurer))
                        .sum();
                    PROP_GRID_HEADER_H
                        + sum
                        + n.layout.gap * kids.len().saturating_sub(1) as f32
                        + n.layout.pad_y * 2.0
                }
            }
            WidgetKind::Callout { description, .. } => {
                let desc_w = (avail_w - 64.0).max(80.0);
                let desc_h = description
                    .as_deref()
                    .map(|d| {
                        measurer
                            .measure_text(FontKind::Regular, d, (n.style.font_size - 1.0).max(11.0), Some(desc_w))
                            .size
                            .height
                            + 6.0
                    })
                    .unwrap_or(0.0);
                let kids = self.tree.visual_children(id);
                let kids_h: f32 = if kids.is_empty() {
                    0.0
                } else {
                    kids.iter()
                        .map(|&c| self.estimate_height(c, desc_w, measurer))
                        .sum::<f32>()
                        + 8.0
                };
                (44.0 + desc_h + kids_h).max(52.0)
            }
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

    fn step_visual_springs(
        &mut self,
        id: NodeId,
        dt: f32,
        measurer: &dyn TextMeasurer,
    ) -> bool {
        let mut moving = false;
        let is_hover = self.hovered == Some(id);
        let is_press = self.pressed == Some(id);
        let is_focus = self.focused == Some(id);

        let seg_target: Option<(f32, f32)> = self.tree.get(id).and_then(|n| match &n.widget {
            WidgetKind::Segmented => {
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
            }
            WidgetKind::Toolbar {
                vertical,
                items,
                active_id,
            } => toolbar_active_span(*vertical, items, active_id),
            WidgetKind::Tabs {
                items, active_id, ..
            } => tabs_active_span(items, active_id, measurer),
            _ => None,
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
                        || matches!(
                            n.widget,
                            WidgetKind::TextInput { .. }
                                | WidgetKind::TextArea { .. }
                                | WidgetKind::Stepper { .. }
                        ));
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
                WidgetKind::Button { loading: true, .. }
                | WidgetKind::Spinner { .. }
                | WidgetKind::Skeleton => {
                    moving = true;
                }
                WidgetKind::Select { open, .. }
                | WidgetKind::Popover { open, .. }
                | WidgetKind::ContextMenu { open, .. }
                | WidgetKind::Drawer { open, .. }
                | WidgetKind::Dialog { open, .. }
                | WidgetKind::CommandPalette { open, .. } => {
                    let target = if *open { 1.0 } else { 0.0 };
                    if let ControlAnim::Overlay { progress, init } = &mut n.control_anim {
                        if !*init {
                            progress.snap(target);
                            *init = true;
                            if target > 0.5
                                && matches!(
                                    n.widget,
                                    WidgetKind::Drawer { .. } | WidgetKind::Dialog { .. }
                                )
                            {
                                self.layout_dirty = true;
                            }
                        } else {
                            progress.set_target(target);
                            let moved = progress.step(dt);
                            if moved {
                                moving = true;
                                if matches!(
                                    n.widget,
                                    WidgetKind::Drawer { .. } | WidgetKind::Dialog { .. }
                                ) {
                                    self.layout_dirty = true;
                                }
                            }
                        }
                    }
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
                WidgetKind::LayerList { items, .. } => {
                    if let ControlAnim::LayerOrder { y_springs } = &mut n.control_anim {
                        let cfg = SpringConfig::new(320.0, 24.0, 1.0);
                        for (idx, item) in items.iter().enumerate() {
                            let target_y = idx as f32 * LAYER_ROW_H;
                            let sp = y_springs
                                .entry(item.id.clone())
                                .or_insert_with(|| Spring::new(target_y, cfg));
                            sp.set_target(target_y);
                            moving |= sp.step(dt);
                        }
                        if y_springs.len() > items.len() {
                            y_springs.retain(|k, _| items.iter().any(|it| &it.id == k));
                        }
                    }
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
            moving |= self.step_visual_springs(c, dt, measurer);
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
    ) -> HitOutcome<(NodeId, Option<String>, Option<String>, Rect)> {
        let Some(n) = self.tree.get(id) else {
            return HitOutcome::Miss;
        };
        if matches!(
            n.widget,
            WidgetKind::Popover { open: false, .. }
                | WidgetKind::ContextMenu { open: false, .. }
                | WidgetKind::Drawer { open: false, .. }
                | WidgetKind::Dialog { open: false, .. }
                | WidgetKind::CommandPalette { open: false, .. }
        ) {
            return HitOutcome::Miss;
        }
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
            if let WidgetKind::Toolbar {
                vertical, items, ..
            } = &n.widget
            {
                if let Some((tip, sc, btn_r)) = toolbar_hovered_item(n.rect, *vertical, items, cursor)
                {
                    return HitOutcome::Hit((id, Some(tip), sc, btn_r));
                }
            }
            if n.is_interactive() || n.style.tooltip.is_some() || n.style.disabled {
                return HitOutcome::Hit((
                    id,
                    n.style.tooltip.clone(),
                    n.style.shortcut.clone(),
                    n.rect,
                ));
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
        if matches!(
            n.widget,
            WidgetKind::Popover { open: false, .. }
                | WidgetKind::ContextMenu { open: false, .. }
                | WidgetKind::Drawer { open: false, .. }
                | WidgetKind::Dialog { open: false, .. }
                | WidgetKind::CommandPalette { open: false, .. }
        ) {
            return HitOutcome::Miss;
        }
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
            // Unclipped top-level overlay pass: Popover, Drawer, Dialog, ContextMenu, open Select
            self.render_overlays(root_id, painter, shaders, &mut viewport_painter);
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

        // Smart floating tooltip with optional inline `kbd` shortcut badge
        if let Some((tip, shortcut, anchor_rect)) = &self.tooltip_text {
            let alpha = self.tooltip_alpha.value.clamp(0.0, 1.0);
            if alpha > 0.02 {
                let (win_w, win_h) = self
                    .tree
                    .root
                    .and_then(|r| self.tree.get(r))
                    .map(|r| (r.rect.width, r.rect.height))
                    .unwrap_or((1000.0, 700.0));
                let tip_w = painter.measure_text(tip, 11.5, FontKind::Regular);
                let sc_w = shortcut
                    .as_deref()
                    .map(|s| painter.measure_text(s, 9.8, FontKind::Mono) + 18.0)
                    .unwrap_or(0.0);
                let tw = tip_w + sc_w + 20.0;
                let th = 27.0;
                let (tx, ty) = if anchor_rect.y < 58.0 {
                    (
                        (anchor_rect.center().x - tw * 0.5).clamp(8.0, (win_w - tw - 8.0).max(8.0)),
                        (anchor_rect.bottom() + 6.0 + self.tooltip_slide.value)
                            .clamp(8.0, (win_h - th - 8.0).max(8.0)),
                    )
                } else if anchor_rect.right() + tw + 14.0 > win_w {
                    (
                        (anchor_rect.x - tw - 8.0).max(8.0),
                        (anchor_rect.center().y - th * 0.5 + self.tooltip_slide.value)
                            .clamp(8.0, (win_h - th - 8.0).max(8.0)),
                    )
                } else {
                    (
                        anchor_rect.right() + 8.0,
                        (anchor_rect.center().y - th * 0.5 + self.tooltip_slide.value)
                            .clamp(8.0, (win_h - th - 8.0).max(8.0)),
                    )
                };
                let tr = Rect::new(tx, ty, tw, th);
                let sh_alpha = if self.active_theme.is_dark { 0.30 } else { 0.14 };
                painter.shadow(
                    tr,
                    8.0,
                    Shadow::elevation(14.0, 4.0, Color::BLACK.with_alpha(sh_alpha * alpha)),
                );
                painter
                    .quad(tr)
                    .fill(self.tooltip_bg.with_alpha(0.98 * alpha))
                    .border(1.0, self.tooltip_border.mul_alpha(alpha))
                    .radius(8.0)
                    .draw();
                if let Some(sc) = shortcut {
                    painter.text_left_center(
                        tip,
                        Rect::new(tr.x + 10.0, tr.y, tip_w + 4.0, tr.height),
                        11.5,
                        self.tooltip_fg.with_alpha(alpha),
                        FontKind::Regular,
                    );
                    let kbd_w = sc_w - 6.0;
                    let kbd_r = Rect::new(tr.right() - kbd_w - 6.0, tr.center().y - 8.5, kbd_w, 17.0);
                    draw_kbd_pill(
                        painter,
                        kbd_r,
                        sc,
                        9.8,
                        self.active_theme.palette.bg_base,
                        self.active_theme.palette.border_strong,
                        self.active_theme.palette.text_secondary,
                        alpha,
                    );
                } else {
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
    }

    fn render_overlays<F>(
        &self,
        id: NodeId,
        painter: &mut Painter<'_>,
        shaders: &HashMap<String, ShaderId>,
        viewport_painter: &mut F,
    ) where
        F: FnMut(&str, Rect, &mut Painter<'_>),
    {
        let Some(node) = self.tree.get(id) else {
            return;
        };
        let p = &self.active_theme.palette;
        let is_dark = self.active_theme.is_dark;
        let win_rect = Rect::new(0.0, 0.0, self.last_viewport.width, self.last_viewport.height);

        match &node.widget {
            WidgetKind::Popover { open, .. } => {
                let prog = match &node.control_anim {
                    ControlAnim::Overlay { progress, .. } => progress.value,
                    _ => if *open { 1.0 } else { 0.0 },
                };
                if prog > 0.02 {
                    let card = self.popover_card_rect(id).translate(0.0, (1.0 - prog) * 6.0);
                    painter.shadow(
                        card,
                        node.style.radius,
                        Shadow::elevation(
                            22.0,
                            6.0,
                            Color::BLACK.with_alpha((if is_dark { 0.36 } else { 0.14 }) * prog),
                        ),
                    );
                    painter
                        .quad(card)
                        .fill(node.style.bg.mul_alpha(prog))
                        .border(1.0, node.style.border_color.mul_alpha(prog))
                        .radius(node.style.radius)
                        .draw();
                    painter.push_clip(card.inset(1.0));
                    for &cid in &node.children {
                        self.render_node(
                            cid,
                            Point::new(0.0, (1.0 - prog) * 6.0),
                            prog,
                            painter,
                            shaders,
                            viewport_painter,
                        );
                    }
                    painter.pop_clip();
                }
                return;
            }
            WidgetKind::Drawer {
                open,
                side,
                title,
                panel_size,
            } => {
                let prog = match &node.control_anim {
                    ControlAnim::Overlay { progress, .. } => progress.value,
                    _ => if *open { 1.0 } else { 0.0 },
                };
                if prog > 0.02 {
                    let scrim_a = (if is_dark { 0.56 } else { 0.28 }) * prog;
                    painter.fill_rounded(win_rect, 0.0, Color::hex(0x0F1220).with_alpha(scrim_a));
                    let panel = drawer_panel_rect(
                        win_rect,
                        side,
                        node.layout.w.unwrap_or(*panel_size),
                        prog,
                    );
                    painter.shadow(
                        panel,
                        0.0,
                        Shadow::elevation(
                            32.0,
                            0.0,
                            Color::BLACK.with_alpha((if is_dark { 0.42 } else { 0.16 }) * prog),
                        ),
                    );
                    painter
                        .quad(panel)
                        .fill(node.style.bg.mul_alpha(prog))
                        .border(1.0, node.style.border_color.mul_alpha(prog))
                        .draw();
                    if let Some(t) = title {
                        painter.text_left_center(
                            t,
                            Rect::new(panel.x + 22.0, panel.y + 12.0, (panel.width - 72.0).max(40.0), 30.0),
                            15.5,
                            p.text_primary.mul_alpha(prog),
                            FontKind::Bold,
                        );
                        painter.fill_rounded(
                            Rect::new(panel.x, panel.y + 50.0, panel.width, 1.0),
                            0.0,
                            p.border_subtle.mul_alpha(prog),
                        );
                    }
                    let close_r = Rect::new(panel.right() - 44.0, panel.y + 14.0, 28.0, 28.0);
                    painter.fill_rounded(close_r, 14.0, p.bg_hover.with_alpha(0.65 * prog));
                    draw_named_icon(painter, "close", close_r.center(), p.text_secondary.mul_alpha(prog));
                    painter.push_clip(panel);
                    for &cid in &node.children {
                        self.render_node(cid, Point::ZERO, prog, painter, shaders, viewport_painter);
                    }
                    painter.pop_clip();
                }
                return;
            }
            WidgetKind::Dialog {
                open,
                title,
                panel_w,
                panel_h,
            } => {
                let prog = match &node.control_anim {
                    ControlAnim::Overlay { progress, .. } => progress.value,
                    _ => if *open { 1.0 } else { 0.0 },
                };
                if prog > 0.02 {
                    let scrim_a = (if is_dark { 0.58 } else { 0.30 }) * prog;
                    painter.fill_rounded(win_rect, 0.0, Color::hex(0x0F1220).with_alpha(scrim_a));
                    let panel = dialog_panel_rect(
                        win_rect,
                        node.layout.w.unwrap_or(*panel_w),
                        node.layout.h.or(*panel_h).unwrap_or(236.0),
                        prog,
                    );
                    painter.shadow(
                        panel,
                        node.style.radius,
                        Shadow::elevation(
                            36.0,
                            10.0,
                            Color::BLACK.with_alpha((if is_dark { 0.44 } else { 0.18 }) * prog),
                        ),
                    );
                    painter
                        .quad(panel)
                        .fill(node.style.bg.mul_alpha(prog))
                        .border(1.0, node.style.border_color.mul_alpha(prog))
                        .radius(node.style.radius)
                        .draw();
                    if let Some(t) = title {
                        painter.text_left_center(
                            t,
                            Rect::new(panel.x + 24.0, panel.y + 14.0, (panel.width - 76.0).max(40.0), 28.0),
                            16.0,
                            p.text_primary.mul_alpha(prog),
                            FontKind::Bold,
                        );
                    }
                    let close_r = Rect::new(panel.right() - 42.0, panel.y + 14.0, 28.0, 28.0);
                    painter.fill_rounded(close_r, 14.0, p.bg_hover.with_alpha(0.65 * prog));
                    draw_named_icon(painter, "close", close_r.center(), p.text_secondary.mul_alpha(prog));
                    painter.push_clip(panel);
                    for &cid in &node.children {
                        self.render_node(cid, Point::ZERO, prog, painter, shaders, viewport_painter);
                    }
                    painter.pop_clip();
                }
                return;
            }
            WidgetKind::CommandPalette {
                open,
                placeholder,
                items,
                query,
                highlighted,
            } => {
                let prog = match &node.control_anim {
                    ControlAnim::Overlay { progress, .. } => progress.value,
                    _ => if *open { 1.0 } else { 0.0 },
                };
                if prog > 0.02 {
                    let filtered = filter_commands(items, query);
                    draw_command_palette(
                        painter,
                        self.last_viewport,
                        placeholder,
                        items,
                        &filtered,
                        query,
                        *highlighted,
                        prog,
                        self.clock,
                        &self.active_theme,
                    );
                }
                return;
            }
            WidgetKind::ContextMenu {
                open,
                items,
                anchor_pos,
                highlighted,
            } => {
                let prog = match &node.control_anim {
                    ControlAnim::Overlay { progress, .. } => progress.value,
                    _ => if *open { 1.0 } else { 0.0 },
                };
                if prog > 0.02 {
                    let anchor = anchor_pos.unwrap_or(Point::new(node.rect.x, node.rect.y));
                    let mr = context_menu_rect(anchor, items, self.last_viewport);
                    draw_context_menu_popup(
                        painter,
                        mr,
                        items,
                        *highlighted,
                        prog,
                        &self.active_theme,
                    );
                }
                return;
            }
            WidgetKind::Select {
                value,
                options,
                searchable,
                open,
                query,
                highlighted,
                ..
            } => {
                let prog = match &node.control_anim {
                    ControlAnim::Overlay { progress, .. } => progress.value,
                    _ => if *open { 1.0 } else { 0.0 },
                };
                if prog > 0.02 {
                    let filtered = filter_select_options(options, query);
                    let popup =
                        select_popup_rect(node.rect, self.last_viewport, *searchable, filtered.len());
                    draw_select_popup(
                        painter,
                        popup,
                        value,
                        options,
                        &filtered,
                        *searchable,
                        query,
                        *highlighted,
                        prog,
                        self.clock,
                        &self.active_theme,
                    );
                }
            }
            _ => {}
        }

        for &cid in &node.children {
            self.render_overlays(cid, painter, shaders, viewport_painter);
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
        if matches!(
            node.widget,
            WidgetKind::Spacer
                | WidgetKind::Popover { .. }
                | WidgetKind::ContextMenu { .. }
                | WidgetKind::Drawer { .. }
                | WidgetKind::Dialog { .. }
                | WidgetKind::CommandPalette { .. }
        ) {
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
                | WidgetKind::TextArea { .. }
                | WidgetKind::Stepper { .. }
                | WidgetKind::Select { .. }
                | WidgetKind::Kbd { .. }
                | WidgetKind::Callout { .. }
                | WidgetKind::Spinner { .. }
                | WidgetKind::Skeleton
                | WidgetKind::Table { .. }
                | WidgetKind::Tabs { .. }
                | WidgetKind::CodeView { .. }
                | WidgetKind::ColorPicker { .. }
                | WidgetKind::Scrub { .. }
                | WidgetKind::Vec2Input { .. }
                | WidgetKind::Vec3Input { .. }
                | WidgetKind::LayerList { .. }
                | WidgetKind::PropertyGrid { .. }
                | WidgetKind::Timeline { .. }
                | WidgetKind::Toolbar { .. }
                | WidgetKind::Console { .. }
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

        // Elastic container-local sliding indicator for `Segmented` (Toolbar & Tabs paint their own)
        if matches!(node.widget, WidgetKind::Segmented) {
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

        // Keyboard focus ring (`:focus-visible`) for non-TextInput/TextArea focusable widgets
        if focus_t > 0.04
            && !matches!(
                node.widget,
                WidgetKind::TextInput { .. }
                    | WidgetKind::TextArea { .. }
                    | WidgetKind::Stepper { .. }
            )
        {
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
                        let seg1 = ((t - 0.10) / 0.42).clamp(0.0, 1.0);
                        let seg2 = ((t - 0.46) / 0.50).clamp(0.0, 1.0);
                        if seg1 > 0.01 {
                            painter.line(
                                p0,
                                Point::new(p0.x + (p1.x - p0.x) * seg1, p0.y + (p1.y - p0.y) * seg1),
                                1.9,
                                ck,
                            );
                        }
                        if seg2 > 0.01 {
                            painter.line(
                                p1,
                                Point::new(p1.x + (p2.x - p1.x) * seg2, p1.y + (p2.y - p1.y) * seg2),
                                1.9,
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
                    let cr = Rect::new(cc.x - 9.5, cc.y - 9.5, 19.0, 19.0);
                    let clear_hov = cr.inflate(2.5).contains(self.cursor);
                    if clear_hov {
                        painter
                            .quad(cr)
                            .fill(p.danger.with_alpha(if is_dark { 0.24 } else { 0.16 }))
                            .border(1.0, p.danger.with_alpha(0.45))
                            .radius(9.5)
                            .draw();
                        draw_named_icon(painter, "clear", cc, p.danger);
                    } else {
                        painter.fill_rounded(cr, 9.5, fg.with_alpha(0.09));
                        draw_named_icon(painter, "clear", cc, fg.with_alpha(0.68));
                    }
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
            WidgetKind::Kbd { keys } => {
                draw_kbd_pill(
                    painter,
                    rect,
                    keys,
                    node.style.font_size,
                    bg,
                    border_col,
                    fg,
                    node_alpha,
                );
            }
            WidgetKind::Chip {
                label,
                icon,
                dot,
                removable,
            } => {
                let mut x = rect.x + node.layout.pad_x;
                if let Some(ic) = icon {
                    draw_named_icon(painter, ic, Point::new(x + 5.5, rect.center().y), fg);
                    x += 16.0;
                } else if *dot {
                    painter.fill_rounded(
                        Rect::new(x, rect.center().y - 2.6, 5.2, 5.2),
                        2.6,
                        fg,
                    );
                    x += 10.0;
                }
                let trail = if *removable { 20.0 } else { node.layout.pad_x };
                painter.text_left_center(
                    label,
                    Rect::new(x, rect.y, (rect.right() - x - trail).max(12.0), rect.height),
                    node.style.font_size,
                    fg,
                    node.style.font_kind,
                );
                if *removable {
                    let cc = Point::new(rect.right() - 12.0, rect.center().y);
                    painter.fill_rounded(
                        Rect::new(cc.x - 7.0, cc.y - 7.0, 14.0, 14.0),
                        7.0,
                        fg.with_alpha(0.12),
                    );
                    draw_named_icon(painter, "clear", cc, fg.with_alpha(0.75));
                }
            }
            WidgetKind::Callout {
                title,
                description,
                variant,
                icon,
                dismissible,
            } => {
                draw_callout(
                    painter,
                    rect,
                    title,
                    description.as_deref(),
                    variant,
                    icon.as_deref(),
                    *dismissible,
                    &self.active_theme,
                    node_alpha,
                    node.style.font_size,
                );
            }
            WidgetKind::Spinner { label, thickness } => {
                draw_spinner_widget(
                    painter,
                    rect,
                    label.as_deref(),
                    *thickness,
                    self.clock,
                    fg,
                    p.text_secondary.mul_alpha(node_alpha),
                    node.style.font_size,
                );
            }
            WidgetKind::Skeleton => {
                draw_skeleton_widget(
                    painter,
                    rect,
                    node.style.radius,
                    bg,
                    &self.active_theme,
                    self.clock,
                    node_alpha,
                );
            }
            WidgetKind::Stepper {
                label,
                value,
                min,
                max,
                step,
                suffix,
                editing_text,
            } => {
                if let Some(lbl) = label {
                    painter.text(
                        lbl,
                        Point::new(rect.x, rect.y),
                        11.5,
                        p.text_secondary.mul_alpha(node_alpha),
                    );
                }
                let (control, minus_r, val_r, plus_r) = stepper_rects(rect, label.is_some());
                let accent = if node.style.border_color.a > 0.05 {
                    node.style.border_color
                } else {
                    p.accent
                };
                if focus_t > 0.02 {
                    painter.fill_rounded(
                        control.inflate(3.0),
                        node.style.radius.top_left + 3.0,
                        accent.with_alpha(0.16 * focus_t),
                    );
                }
                let bcol = p.border_strong.lerp(accent, focus_t);
                painter
                    .quad(control)
                    .fill(bg)
                    .border(1.1, bcol)
                    .radius(node.style.radius)
                    .draw();

                // Left `-` & right `+` button backgrounds on hover
                let at_min = *value <= *min + 1e-5;
                let at_max = *value >= *max - 1e-5;
                if minus_r.contains(self.cursor) && !at_min {
                    painter.fill_rounded(minus_r.inset(2.0), 6.0, p.bg_hover);
                }
                if plus_r.contains(self.cursor) && !at_max {
                    painter.fill_rounded(plus_r.inset(2.0), 6.0, p.bg_hover);
                }
                painter.line(
                    Point::new(minus_r.right(), control.y + 5.0),
                    Point::new(minus_r.right(), control.bottom() - 5.0),
                    1.0,
                    p.border_subtle,
                );
                painter.line(
                    Point::new(plus_r.x, control.y + 5.0),
                    Point::new(plus_r.x, control.bottom() - 5.0),
                    1.0,
                    p.border_subtle,
                );
                draw_named_icon(
                    painter,
                    "minus",
                    minus_r.center(),
                    fg.with_alpha(if at_min { 0.30 } else { 0.85 }),
                );
                draw_named_icon(
                    painter,
                    "plus",
                    plus_r.center(),
                    fg.with_alpha(if at_max { 0.30 } else { 0.85 }),
                );
                let display = editing_text
                    .clone()
                    .unwrap_or_else(|| format_stepper_value(*value, *step, suffix.as_deref()));
                painter.text_centered(&display, val_r, node.style.font_size, fg, FontKind::Mono);
            }
            WidgetKind::TextArea {
                value,
                placeholder,
                cursor,
                select_all,
                scroll_y,
            } => {
                let accent = if node.style.border_color.a > 0.05 {
                    node.style.border_color
                } else {
                    p.accent
                };
                if focus_t > 0.02 {
                    painter.fill_rounded(
                        rect.inflate(3.0),
                        node.style.radius.top_left + 3.0,
                        accent.with_alpha(0.18 * focus_t),
                    );
                }
                let idle_border = p.border_strong.lerp(accent, focus_t);
                painter
                    .quad(rect)
                    .fill(bg)
                    .border(1.2, idle_border)
                    .radius(node.style.radius)
                    .draw();

                let inner = Rect::new(
                    rect.x + node.layout.pad_x,
                    rect.y + node.layout.pad_y,
                    (rect.width - node.layout.pad_x * 2.0).max(8.0),
                    (rect.height - node.layout.pad_y * 2.0).max(8.0),
                );
                painter.push_clip(inner);
                let line_h = (node.style.font_size * 1.44).round().max(16.0);
                if value.is_empty() {
                    if !placeholder.is_empty() {
                        painter.text_styled(
                            placeholder,
                            Point::new(inner.x, inner.y),
                            node.style.font_size,
                            fg.with_alpha(0.42),
                            node.style.font_kind,
                        );
                    }
                } else {
                    for (li, line) in value.split('\n').enumerate() {
                        let y = inner.y + li as f32 * line_h - *scroll_y;
                        if y + line_h < inner.y - 2.0 || y > inner.bottom() + 2.0 {
                            continue;
                        }
                        if *select_all && self.focused == Some(id) && !line.is_empty() {
                            let lw = painter
                                .measure_text(line, node.style.font_size, node.style.font_kind)
                                .min(inner.width);
                            painter.fill_rounded(
                                Rect::new(inner.x, y, lw + 3.0, line_h - 2.0),
                                3.0,
                                accent.with_alpha(0.26),
                            );
                        }
                        painter.text_styled(
                            line,
                            Point::new(inner.x, y),
                            node.style.font_size,
                            fg,
                            node.style.font_kind,
                        );
                    }
                }
                if self.focused == Some(id) && (self.clock * 2.2).fract() < 0.58 {
                    let (cline, ccol) = cursor_to_line_col(value, *cursor);
                    let line_str = value.split('\n').nth(cline).unwrap_or("");
                    let prefix: String = line_str.chars().take(ccol).collect();
                    let tw =
                        painter.measure_text(&prefix, node.style.font_size, node.style.font_kind);
                    let cx = inner.x + tw + 1.0;
                    let cy = inner.y + cline as f32 * line_h - *scroll_y;
                    painter.line(
                        Point::new(cx, cy + 1.0),
                        Point::new(cx, cy + line_h - 3.0),
                        1.5,
                        accent,
                    );
                }
                painter.pop_clip();
            }
            WidgetKind::Select {
                value,
                placeholder,
                options,
                open,
                ..
            } => {
                let accent = p.accent;
                let border_c = if *open {
                    accent
                } else {
                    border_col.lerp(accent, focus_t)
                };
                if *open || focus_t > 0.02 {
                    let ha = if *open { 0.16 } else { 0.14 * focus_t };
                    painter.fill_rounded(
                        rect.inflate(2.5),
                        node.style.radius.top_left + 2.5,
                        accent.with_alpha(ha),
                    );
                }
                painter
                    .quad(rect)
                    .fill(bg)
                    .border(1.15, border_c)
                    .radius(node.style.radius)
                    .draw();

                let selected_opt = options.iter().find(|o| o.value == *value);
                let mut tx = rect.x + 12.0;
                if let Some(ic) = selected_opt.and_then(|o| o.icon.as_deref()) {
                    draw_named_icon(
                        painter,
                        ic,
                        Point::new(tx + 5.0, rect.center().y),
                        p.accent.mul_alpha(node_alpha),
                    );
                    tx += 20.0;
                }
                let (disp, col) = match selected_opt {
                    Some(opt) => (opt.label.as_str(), fg),
                    None if !value.is_empty() => (value.as_str(), fg),
                    None => (placeholder.as_str(), fg.with_alpha(0.48)),
                };
                painter.text_left_center(
                    disp,
                    Rect::new(tx, rect.y, (rect.right() - tx - 28.0).max(16.0), rect.height),
                    node.style.font_size,
                    col,
                    node.style.font_kind,
                );
                draw_named_icon(
                    painter,
                    if *open { "chevron_up" } else { "chevron_down" },
                    Point::new(rect.right() - 15.0, rect.center().y),
                    p.text_muted.mul_alpha(node_alpha),
                );
            }
            WidgetKind::SplitPane {
                vertical,
                ratio,
                min_first,
                min_second,
            } => {
                let (_, handle, _) =
                    split_pane_rects(rect, *vertical, *ratio, *min_first, *min_second);
                let active = self.dragging_splitter == Some(id) || handle.inflate(3.0).contains(self.cursor);
                draw_split_handle(painter, handle, *vertical, active, &self.active_theme);
            }
            WidgetKind::TreeView {
                selected,
                items,
                scroll_y,
            } => {
                draw_tree_view(
                    painter,
                    rect,
                    selected,
                    items,
                    *scroll_y,
                    self.cursor,
                    &self.active_theme,
                    node_alpha,
                );
            }
            WidgetKind::Breadcrumb { items } => {
                draw_breadcrumb(
                    painter,
                    rect,
                    items,
                    self.cursor,
                    &self.active_theme,
                    node_alpha,
                );
            }
            WidgetKind::Table {
                columns,
                rows,
                sort_by,
                sort_asc,
                multi_select,
                scroll_y,
            } => {
                draw_table(
                    painter,
                    rect,
                    columns,
                    rows,
                    sort_by.as_deref(),
                    *sort_asc,
                    *multi_select,
                    *scroll_y,
                    self.cursor,
                    &self.active_theme,
                    node_alpha,
                );
            }
            WidgetKind::Tabs {
                active_id,
                items,
                addable,
            } => {
                let indicator = match &node.control_anim {
                    ControlAnim::Segmented {
                        tab_left,
                        tab_right,
                        init: true,
                    } => Some((tab_left.value, tab_right.value)),
                    _ => None,
                };
                draw_tabs(
                    painter,
                    rect,
                    active_id,
                    items,
                    *addable,
                    &node.style.motion,
                    indicator,
                    self.cursor,
                    &self.active_theme,
                    node_alpha,
                );
            }
            WidgetKind::CodeView {
                value,
                language,
                active_line,
                cursor,
                editable,
                scroll_y,
            } => {
                draw_code_view(
                    painter,
                    rect,
                    value,
                    language,
                    *active_line,
                    *cursor,
                    *editable,
                    self.focused == Some(id),
                    *scroll_y,
                    node.style.font_size,
                    self.clock,
                    &self.active_theme,
                    node_alpha,
                );
            }
            WidgetKind::ColorPicker {
                h,
                s,
                v,
                a,
                swatches,
                ..
            } => {
                draw_color_picker(
                    painter,
                    rect,
                    *h,
                    *s,
                    *v,
                    *a,
                    swatches,
                    &self.active_theme,
                    node_alpha,
                );
            }
            WidgetKind::Scrub {
                label,
                value,
                min,
                max,
                suffix,
                ..
            } => {
                let dragging = matches!(self.dragging_scrub, Some((sid, _, _, _)) if sid == id);
                draw_scrub(
                    painter,
                    rect,
                    label.as_deref(),
                    *value,
                    *min,
                    *max,
                    suffix.as_deref(),
                    dragging,
                    self.hovered == Some(id),
                    &self.active_theme,
                    node_alpha,
                );
            }
            WidgetKind::Vec2Input { label, values, .. } => {
                let active_ax = match self.dragging_scrub {
                    Some((sid, ax, _, _)) if sid == id => ax,
                    _ => None,
                };
                draw_vec_input(
                    painter,
                    rect,
                    label.as_deref(),
                    values,
                    active_ax,
                    self.cursor,
                    &self.active_theme,
                    node_alpha,
                );
            }
            WidgetKind::Vec3Input { label, values, .. } => {
                let active_ax = match self.dragging_scrub {
                    Some((sid, ax, _, _)) if sid == id => ax,
                    _ => None,
                };
                draw_vec_input(
                    painter,
                    rect,
                    label.as_deref(),
                    values,
                    active_ax,
                    self.cursor,
                    &self.active_theme,
                    node_alpha,
                );
            }
            WidgetKind::LayerList {
                selected,
                items,
                scroll_y,
            } => {
                let row_springs = match &node.control_anim {
                    ControlAnim::LayerOrder { y_springs } => Some(y_springs),
                    _ => None,
                };
                draw_layer_list(
                    painter,
                    rect,
                    selected,
                    items,
                    row_springs,
                    *scroll_y,
                    self.cursor,
                    &self.active_theme,
                    node_alpha,
                );
            }
            WidgetKind::PropertyGrid {
                title,
                icon,
                expanded,
            } => {
                draw_property_grid_frame(
                    painter,
                    rect,
                    title,
                    icon.as_deref(),
                    *expanded,
                    self.cursor,
                    &self.active_theme,
                    node_alpha,
                );
            }
            WidgetKind::Timeline {
                frame,
                duration,
                playing,
                tracks,
            } => {
                draw_timeline(
                    painter,
                    rect,
                    *frame,
                    *duration,
                    *playing,
                    tracks,
                    &self.active_theme,
                    node_alpha,
                );
            }
            WidgetKind::Toolbar {
                active_id,
                vertical,
                items,
            } => {
                let indicator = match &node.control_anim {
                    ControlAnim::Segmented {
                        tab_left,
                        tab_right,
                        init: true,
                    } => Some((tab_left.value, tab_right.value)),
                    _ => None,
                };
                draw_toolbar(
                    painter,
                    rect,
                    active_id,
                    *vertical,
                    items,
                    &node.style.motion,
                    indicator,
                    self.cursor,
                    &self.active_theme,
                    node_alpha,
                );
            }
            WidgetKind::Console {
                items,
                filter,
                scroll_y,
            } => {
                draw_console(
                    painter,
                    rect,
                    items,
                    filter,
                    *scroll_y,
                    &self.active_theme,
                    node_alpha,
                );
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

        // Skip rendering children of a collapsed `PropertyGrid`
        if matches!(node.widget, WidgetKind::PropertyGrid { expanded: false, .. }) {
            return;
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
    SplitPane,
}

fn layout_mode_of(w: &WidgetKind) -> ContainerLayout {
    match w {
        WidgetKind::Row | WidgetKind::Segmented => ContainerLayout::Row,
        WidgetKind::Stack => ContainerLayout::Stack,
        WidgetKind::Grid => ContainerLayout::Grid,
        WidgetKind::SplitPane { .. } => ContainerLayout::SplitPane,
        _ => ContainerLayout::Col,
    }
}

fn node_blocks_pointer(n: &UiNode) -> bool {
    match &n.widget {
        WidgetKind::Drawer { open, .. }
        | WidgetKind::Dialog { open, .. }
        | WidgetKind::CommandPalette { open, .. } => return *open,
        WidgetKind::Popover { .. } | WidgetKind::ContextMenu { .. } => return false,
        _ => {}
    }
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
    } else if motion == "draw" {
        // Slightly slower, silky spring so the stroke-drawn checkmark reads delightfully
        toggle.config = SpringConfig::new(195.0, 22.0, 1.0);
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
