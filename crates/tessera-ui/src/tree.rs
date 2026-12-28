//! Generational Arena `UiTree`, lexical scopes, reverse signal dependency graph,
//! sparse animations, and typed + open custom widget nodes for Tessera.

use std::collections::{HashMap, HashSet};

use tessera_anim::SpringConfig;
use tessera_core::{Color, CornerRadius, HitTestRegion, Point, Rect};
use tessera_lang::{Expr, Item};
use tessera_render::{FontKind, TextureId};

use crate::anim_state::{ControlAnim, VisualAnim};
use crate::value::UiValue;
use crate::widget::CustomWidget;

/// Generational index into `UiTree`'s slot arena.
/// Recycled slots bump their generation so stale handles never alias new nodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NodeId {
    pub index: u32,
    pub generation: u32,
}

/// Identifier for a lexical scope frame (local `state`, component params, `each` loop vars).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct ScopeId(pub usize);

#[derive(Debug, Clone, Default)]
pub struct ScopeFrame {
    pub parent: Option<ScopeId>,
    pub locals: HashMap<String, UiValue>,
    pub loop_var: Option<(String, HashMap<String, UiValue>)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AnchorKind {
    TopLeft,
    TopCenter,
    TopRight,
    CenterLeft,
    Center,
    CenterRight,
    BottomLeft,
    BottomCenter,
    BottomRight,
    #[default]
    Fill,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AlignKind {
    #[default]
    Start,
    Center,
    End,
    Stretch,
}

#[derive(Debug, Clone, Default)]
pub struct StyleOverrides {
    pub bg: Option<Color>,
    pub border_width: Option<f32>,
    pub border_color: Option<Color>,
    pub color: Option<Color>,
    pub scale: Option<f32>,
    pub offset_y: Option<f32>,
}

#[derive(Debug, Clone)]
pub struct ShaderSpec {
    pub name: String,
    pub params: [[f32; 4]; 4],
    pub param_exprs: Vec<(String, Expr)>,
}

/// Typed layout configuration parsed once (or updated on signal change).
#[derive(Debug, Clone)]
pub struct LayoutStyle {
    pub w: Option<f32>,
    pub h: Option<f32>,
    pub min_w: f32,
    pub min_h: f32,
    pub grow: f32,
    pub gap: f32,
    pub pad_x: f32,
    pub pad_y: f32,
    pub cols: usize,
    pub row_h: f32,
    pub align: AlignKind,
    pub anchor: AnchorKind,
    pub offset: (f32, f32),
    pub clip: bool,
    pub scrollable: bool,
    pub draggable: Option<bool>,
    pub smooth_h: bool,
    /// Optional open/closed state for `smooth_h` accordion panels that auto-measure their natural height.
    pub smooth_expanded: Option<bool>,
    /// When `true` (e.g. `modal: true` or `blocks_pointer: true`), stops pointer & scroll hit-testing
    /// from reaching siblings rendered underneath.
    pub blocks_pointer: bool,
    /// Optional native window caption button role (`minimize`, `maximize`, `close`) for Win11 Snap Layouts.
    pub window_role: Option<HitTestRegion>,
}

impl Default for LayoutStyle {
    fn default() -> Self {
        Self {
            w: None,
            h: None,
            min_w: 0.0,
            min_h: 0.0,
            grow: 0.0,
            gap: 0.0,
            pad_x: 0.0,
            pad_y: 0.0,
            cols: 4,
            row_h: 24.0,
            align: AlignKind::Start,
            anchor: AnchorKind::Fill,
            offset: (0.0, 0.0),
            clip: false,
            scrollable: false,
            draggable: None,
            smooth_h: false,
            smooth_expanded: None,
            blocks_pointer: false,
            window_role: None,
        }
    }
}

/// Typed visual appearance and state overrides for a `UiNode`.
#[derive(Debug, Clone)]
pub struct VisualStyle {
    pub bg: Color,
    pub bg_end: Option<Color>,
    pub gradient_angle: f32,
    pub border_width: f32,
    pub border_color: Color,
    pub radius: CornerRadius,
    pub shadow_blur: f32,
    pub grain: f32,
    /// Curved 1px top-edge specular inner highlight (`0.0..0.45`).
    pub highlight: f32,
    pub fg: Color,
    pub font_size: f32,
    pub font_kind: FontKind,
    pub text_align: AlignKind,
    pub wrap: bool,
    pub active: bool,
    pub disabled: bool,
    pub enter: bool,
    pub enter_mode: String,
    pub motion: String,
    pub tooltip: Option<String>,
    pub shortcut: Option<String>,
    pub anim_config: SpringConfig,
    pub hover: StyleOverrides,
    pub press: StyleOverrides,
    pub active_style: StyleOverrides,
    pub shader: Option<ShaderSpec>,
}

impl Default for VisualStyle {
    fn default() -> Self {
        Self {
            bg: Color::TRANSPARENT,
            bg_end: None,
            gradient_angle: 90.0,
            border_width: 0.0,
            border_color: Color::TRANSPARENT,
            radius: CornerRadius::ZERO,
            shadow_blur: 0.0,
            grain: 0.0,
            highlight: 0.0,
            fg: Color::hex(0xE8ECFC),
            font_size: 12.0,
            font_kind: FontKind::Regular,
            text_align: AlignKind::Start,
            wrap: false,
            active: false,
            disabled: false,
            enter: false,
            enter_mode: "slide_up".to_string(),
            motion: String::new(),
            tooltip: None,
            shortcut: None,
            anim_config: SpringConfig::new(260.0, 22.0, 1.0),
            hover: StyleOverrides::default(),
            press: StyleOverrides::default(),
            active_style: StyleOverrides::default(),
            shader: None,
        }
    }
}

/// Dynamic binding attached to a `UiNode` so only reactive properties re-evaluate on signal changes.
#[derive(Debug, Clone)]
pub enum BindingTarget {
    PrimaryArg,
    Property(String),
    HoverOverride(String),
    PressOverride(String),
    ActiveOverride(String),
}

#[derive(Debug, Clone)]
pub struct PropBinding {
    pub target: BindingTarget,
    pub expr: Expr,
}

/// Option entry for `select` dropdown controls.
#[derive(Debug, Clone, PartialEq)]
pub struct SelectOption {
    pub label: String,
    pub value: String,
    pub icon: Option<String>,
    pub description: Option<String>,
}

/// Entry for `context_menu` and popup action menus.
#[derive(Debug, Clone, PartialEq)]
pub struct MenuItem {
    pub label: String,
    pub value: String,
    pub icon: Option<String>,
    pub shortcut: Option<String>,
    pub danger: bool,
    pub separator: bool,
    pub disabled: bool,
}

/// Entry for `tree_view` hierarchical lists.
#[derive(Debug, Clone, PartialEq)]
pub struct TreeItem {
    pub id: String,
    pub label: String,
    pub depth: usize,
    pub is_dir: bool,
    pub expanded: bool,
    pub icon: Option<String>,
    pub badge: Option<String>,
}

/// Segment for `breadcrumb` navigation bars.
#[derive(Debug, Clone, PartialEq)]
pub struct CrumbItem {
    pub label: String,
    pub value: String,
    pub icon: Option<String>,
}

/// Column specification for `table` data grids.
#[derive(Debug, Clone, PartialEq)]
pub struct TableColumn {
    pub key: String,
    pub label: String,
    pub width: Option<f32>,
    pub align_right: bool,
}

/// Row entry for `table` data grids.
#[derive(Debug, Clone, PartialEq)]
pub struct TableRow {
    pub id: String,
    pub cells: HashMap<String, String>,
    pub selected: bool,
    pub icon: Option<String>,
}

/// Tab entry for closable `tabs` strips.
#[derive(Debug, Clone, PartialEq)]
pub struct TabItem {
    pub id: String,
    pub label: String,
    pub icon: Option<String>,
    pub dirty: bool,
    pub closable: bool,
}

/// Command entry for `command_palette` (Ctrl+K quick command launcher).
#[derive(Debug, Clone, PartialEq)]
pub struct CommandItem {
    pub id: String,
    pub label: String,
    pub category: Option<String>,
    pub icon: Option<String>,
    pub shortcut: Option<String>,
}

/// Entry for `layer_list` (drawing layers / game engine scene hierarchy).
#[derive(Debug, Clone, PartialEq)]
pub struct LayerItem {
    pub id: String,
    pub name: String,
    pub visible: bool,
    pub locked: bool,
    pub opacity: f32,
    pub color: Option<Color>,
    pub icon: Option<String>,
}

/// Keyframe interpolation / marker shape for `timeline` tracks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum KeyframeKind {
    /// Linear keyframe (diamond marker).
    #[default]
    Diamond,
    /// Smooth / ease keyframe (circle marker).
    Circle,
    /// Hold / step keyframe (square marker).
    Square,
    /// Spring / bounce keyframe (triangle marker).
    Triangle,
}

/// Single keyframe point on a `TimelineTrack`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct KeyframePoint {
    pub frame: f32,
    pub kind: KeyframeKind,
}

/// Track entry for `timeline` keyframe editor.
#[derive(Debug, Clone, PartialEq)]
pub struct TimelineTrack {
    pub name: String,
    pub color: Color,
    pub keyframes: Vec<KeyframePoint>,
}

/// Tool button entry for `toolbar` tool palettes.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolItem {
    pub id: String,
    pub icon: String,
    pub tooltip: Option<String>,
    pub shortcut: Option<String>,
    pub separator: bool,
}

/// Log entry for `console` / `log_view` panels.
#[derive(Debug, Clone, PartialEq)]
pub struct LogEntry {
    pub level: String,
    pub time: String,
    pub source: Option<String>,
    pub message: String,
}

/// Typed stateful widget payload stored directly in the `UiTree` arena,
/// plus an open `Custom` variant backed by `Box<dyn CustomWidget>`.
#[derive(Debug)]
pub enum WidgetKind {
    Window,
    Row,
    Col,
    Stack,
    Grid,
    Scroll,
    Surface,
    Spacer,
    Divider,
    Segmented,
    Button {
        label: String,
        icon: Option<String>,
        loading: bool,
    },
    IconButton {
        icon: String,
    },
    Text {
        content: String,
    },
    Badge {
        content: String,
        dot: bool,
    },
    Icon {
        name: String,
    },
    Swatch {
        color: Color,
    },
    Image {
        texture: Option<TextureId>,
    },
    Viewport {
        name: String,
    },
    Toggle {
        label: Option<String>,
        checked: bool,
    },
    Checkbox {
        label: Option<String>,
        checked: bool,
    },
    Radio {
        label: Option<String>,
        selected: bool,
    },
    Slider {
        label: Option<String>,
        value: f32,
        min: f32,
        max: f32,
        step: f32,
        value_text: Option<String>,
    },
    Progress {
        label: Option<String>,
        value: f32,
        min: f32,
        max: f32,
        value_text: Option<String>,
    },
    RingProgress {
        value: f32,
        min: f32,
        max: f32,
        thickness: f32,
    },
    TextInput {
        value: String,
        placeholder: String,
        cursor: usize,
        select_all: bool,
        icon: Option<String>,
        clearable: bool,
        error: bool,
    },
    /// Keyboard shortcut keycap badge (`kbd("Ctrl+K")`).
    Kbd {
        keys: String,
    },
    /// Selectable and optionally removable pastel pill (`chip("Rust")`).
    Chip {
        label: String,
        icon: Option<String>,
        dot: bool,
        removable: bool,
    },
    /// Pastel tinted callout / alert box (`callout("Title") { variant: "info", description: "..." }`).
    Callout {
        title: String,
        description: Option<String>,
        variant: String,
        icon: Option<String>,
        dismissible: bool,
    },
    /// Animated GPU loading spinner (`spinner { label: "Loading..." }`).
    Spinner {
        label: Option<String>,
        thickness: f32,
    },
    /// Animated pastel shimmer placeholder (`skeleton { w: 180, h: 14, radius: 7 }`).
    Skeleton,
    /// Numeric stepper with `-` / `+` buttons and direct keyboard input (`stepper(app.val)`).
    Stepper {
        label: Option<String>,
        value: f32,
        min: f32,
        max: f32,
        step: f32,
        suffix: Option<String>,
        editing_text: Option<String>,
    },
    /// Multiline editable text area (`textarea(app.notes)`).
    TextArea {
        value: String,
        placeholder: String,
        cursor: usize,
        select_all: bool,
        scroll_y: f32,
    },
    /// Searchable, keyboard-navigable dropdown select (`select(app.val) { options: app.opts }`).
    Select {
        value: String,
        placeholder: String,
        options: Vec<SelectOption>,
        searchable: bool,
        open: bool,
        query: String,
        highlighted: usize,
    },
    /// Anchored floating popover container (`popover { open: app.open, placement: "bottom" }`).
    Popover {
        open: bool,
        placement: String,
        width: f32,
    },
    /// Floating action / right-click context menu (`context_menu { open: app.ctx_open, items: ... }`).
    ContextMenu {
        open: bool,
        items: Vec<MenuItem>,
        anchor_pos: Option<Point>,
        highlighted: usize,
    },
    /// Slide-in side or bottom drawer (`drawer { open: app.drawer_open, side: "right", title: "..." }`).
    Drawer {
        open: bool,
        side: String,
        title: Option<String>,
        panel_size: f32,
    },
    /// Centered modal dialog (`dialog { open: app.dialog_open, title: "..." }`).
    Dialog {
        open: bool,
        title: Option<String>,
        panel_w: f32,
        panel_h: Option<f32>,
    },
    /// Drag-resizable 2-child split container (`split_pane { direction: "horizontal", ratio: 0.28 }`).
    SplitPane {
        vertical: bool,
        ratio: f32,
        min_first: f32,
        min_second: f32,
    },
    /// Expandable/collapsible file or hierarchy tree (`tree_view(app.sel) { items: app.nodes }`).
    TreeView {
        selected: String,
        items: Vec<TreeItem>,
        scroll_y: f32,
    },
    /// Clickable path bar (`breadcrumb { items: app.crumbs }`).
    Breadcrumb {
        items: Vec<CrumbItem>,
    },
    /// Sortable, scrollable, multi-selectable data table (`table { columns: ..., rows: ... }`).
    Table {
        columns: Vec<TableColumn>,
        rows: Vec<TableRow>,
        sort_by: Option<String>,
        sort_asc: bool,
        multi_select: bool,
        scroll_y: f32,
    },
    /// Closable IDE/browser tab strip (`tabs(app.active) { items: app.tabs }`).
    Tabs {
        active_id: String,
        items: Vec<TabItem>,
        addable: bool,
    },
    /// Ctrl+K fuzzy-searchable modal command launcher (`command_palette { open: app.cmd_open }`).
    CommandPalette {
        open: bool,
        placeholder: String,
        items: Vec<CommandItem>,
        query: String,
        highlighted: usize,
    },
    /// Line-numbered monospace code viewer/editor with pastel syntax highlighting.
    CodeView {
        value: String,
        language: String,
        active_line: usize,
        cursor: usize,
        editable: bool,
        scroll_y: f32,
    },
    /// Pastel/HSV 2D color picker with hue bar, alpha bar, hex readout, and swatch palette.
    ColorPicker {
        color: Color,
        h: f32,
        s: f32,
        v: f32,
        a: f32,
        swatches: Vec<Color>,
    },
    /// Drag-to-scrub numeric inspector control (`scrub(app.val)`).
    Scrub {
        label: Option<String>,
        value: f32,
        min: f32,
        max: f32,
        step: f32,
        suffix: Option<String>,
    },
    /// Drag-to-scrub 2D vector inspector control (`vec2(app.uv)`).
    Vec2Input {
        label: Option<String>,
        values: [f32; 2],
        step: f32,
        suffix: Option<String>,
    },
    /// Drag-to-scrub 3D vector inspector control (`vec3(app.pos)`).
    Vec3Input {
        label: Option<String>,
        values: [f32; 3],
        step: f32,
        suffix: Option<String>,
    },
    /// Layer / scene hierarchy list with visibility, lock, opacity, and reorder buttons.
    LayerList {
        selected: String,
        items: Vec<LayerItem>,
        scroll_y: f32,
    },
    /// Collapsible inspector section (`property_grid("Transform") { ... }`).
    PropertyGrid {
        title: String,
        icon: Option<String>,
        expanded: bool,
    },
    /// Keyframe timeline with scrubbable playhead, transport controls, and spring/curve preview.
    Timeline {
        frame: f32,
        duration: f32,
        playing: bool,
        tracks: Vec<TimelineTrack>,
    },
    /// Vertical or horizontal creative tool palette (`toolbar(app.tool)`).
    Toolbar {
        active_id: String,
        vertical: bool,
        items: Vec<ToolItem>,
    },
    /// Filterable engine/studio console log panel (`console { items: app.logs }`).
    Console {
        items: Vec<LogEntry>,
        filter: String,
        scroll_y: f32,
    },
    /// Open extension point for user-registered Rust widgets (`WidgetRegistry`).
    Custom {
        name: String,
        widget: Box<dyn CustomWidget>,
    },
    /// Declarative conditional branch (`if(cond) { ... } else { ... }`).
    IfBranch {
        condition: Expr,
        then_ast: Vec<Item>,
        else_ast: Vec<Item>,
        current_branch: Option<bool>,
    },
    /// Declarative list repeater (`each([var in] list) { ... }`).
    EachRepeater {
        binding: String,
        iterable: Expr,
        template: Vec<Item>,
        last_items: Vec<HashMap<String, UiValue>>,
    },
}

/// A persistent node inside `UiTree`.
#[derive(Debug)]
pub struct UiNode {
    pub id: NodeId,
    pub parent: Option<NodeId>,
    pub children: Vec<NodeId>,
    pub tag: Option<String>,
    pub in_segmented: bool,

    pub widget: WidgetKind,
    pub layout: LayoutStyle,
    pub style: VisualStyle,

    /// Sparse visual transition springs (`None` for static non-interactive nodes -> 0 springs!).
    pub visual_anim: Option<Box<VisualAnim>>,
    /// Widget-specific spring state (`ControlAnim::None` for most nodes).
    pub control_anim: ControlAnim,

    pub on_click: Option<Expr>,
    pub on_change: Option<Expr>,
    pub on_close: Option<Expr>,
    pub on_toggle: Option<Expr>,
    pub on_sort: Option<Expr>,
    pub on_add: Option<Expr>,
    pub on_context_menu: Option<Expr>,
    pub bindings: Vec<PropBinding>,
    /// Tracks properties explicitly set by the `.tess` author so theme switches NEVER clobber them.
    pub explicit_props: HashSet<String>,
    /// Lexical scope active when evaluating expressions on this node.
    pub scope: ScopeId,
    /// Optional lexical scope owned by this node (freed automatically when node is removed).
    pub owned_scope: Option<ScopeId>,
    /// Signal keys this node is subscribed to in `UiTree::subscribers`.
    pub subscribed_keys: Vec<String>,

    /// Computed layout rectangle in logical coordinates.
    pub rect: Rect,
    pub content_height: f32,
}

impl UiNode {
    pub fn is_interactive(&self) -> bool {
        if self.style.disabled {
            return false;
        }
        match &self.widget {
            WidgetKind::Button { .. }
            | WidgetKind::IconButton { .. }
            | WidgetKind::Toggle { .. }
            | WidgetKind::Checkbox { .. }
            | WidgetKind::Radio { .. }
            | WidgetKind::Slider { .. }
            | WidgetKind::TextInput { .. }
            | WidgetKind::TextArea { .. }
            | WidgetKind::Stepper { .. }
            | WidgetKind::Select { .. }
            | WidgetKind::Chip { .. }
            | WidgetKind::Swatch { .. }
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
            | WidgetKind::Console { .. } => true,
            WidgetKind::Callout { dismissible, .. } => *dismissible || self.on_click.is_some(),
            WidgetKind::Custom { widget, .. } => widget.is_interactive(),
            _ => {
                self.on_click.is_some()
                    || self.on_change.is_some()
                    || self.on_context_menu.is_some()
                    || self.layout.draggable == Some(false)
            }
        }
    }

    pub fn is_focusable(&self) -> bool {
        if self.style.disabled {
            return false;
        }
        match &self.widget {
            WidgetKind::TextInput { .. }
            | WidgetKind::TextArea { .. }
            | WidgetKind::Button { .. }
            | WidgetKind::IconButton { .. }
            | WidgetKind::Toggle { .. }
            | WidgetKind::Checkbox { .. }
            | WidgetKind::Radio { .. }
            | WidgetKind::Slider { .. }
            | WidgetKind::Stepper { .. }
            | WidgetKind::Select { .. }
            | WidgetKind::Chip { .. }
            | WidgetKind::TreeView { .. }
            | WidgetKind::Table { .. }
            | WidgetKind::CodeView { .. } => true,
            WidgetKind::Custom { widget, .. } => widget.is_focusable(),
            _ => self.on_click.is_some(),
        }
    }

    pub fn is_transparent_container(&self) -> bool {
        matches!(
            self.widget,
            WidgetKind::IfBranch { .. } | WidgetKind::EachRepeater { .. }
        )
    }

    pub fn has_explicit(&self, key: &str) -> bool {
        self.explicit_props.contains(key)
    }

    pub fn needs_visual_anim(&self) -> bool {
        self.is_interactive()
            || self.style.enter
            || self.style.hover.bg.is_some()
            || self.style.hover.border_color.is_some()
            || self.style.hover.color.is_some()
            || self.style.hover.scale.is_some()
            || self.style.hover.offset_y.is_some()
            || self.style.press.bg.is_some()
            || self.style.press.scale.is_some()
            || self.style.active_style.bg.is_some()
            || self.style.active_style.border_color.is_some()
            || self.style.active_style.color.is_some()
            || matches!(
                self.widget,
                WidgetKind::TextInput { .. }
                    | WidgetKind::TextArea { .. }
                    | WidgetKind::Stepper { .. }
                    | WidgetKind::Select { .. }
            )
    }

    pub fn ensure_visual_anim(&mut self) -> &mut VisualAnim {
        let cfg = self.style.anim_config;
        self.visual_anim
            .get_or_insert_with(|| Box::new(VisualAnim::new(cfg)))
    }
}

#[derive(Debug)]
struct Slot {
    generation: u32,
    node: Option<UiNode>,
}

/// Generational Arena-backed retained UI tree with lexical scopes and fine-grained signal index.
#[derive(Debug, Default)]
pub struct UiTree {
    slots: Vec<Slot>,
    free_list: Vec<u32>,
    live_count: usize,
    pub root: Option<NodeId>,
    pub by_tag: HashMap<String, NodeId>,

    /// Lexical scopes arena (index 0 is always the document root scope).
    scopes: Vec<Option<ScopeFrame>>,
    free_scopes: Vec<usize>,

    /// Reverse dependency index: signal key (`"app.count"`, `"theme.primary"`, `"state.open"`) -> subscribed `NodeId`s.
    subscribers: HashMap<String, Vec<NodeId>>,
}

impl UiTree {
    pub fn new() -> Self {
        let mut tree = Self::default();
        tree.scopes.push(Some(ScopeFrame::default()));
        tree
    }

    pub fn clear(&mut self) {
        self.slots.clear();
        self.free_list.clear();
        self.live_count = 0;
        self.root = None;
        self.by_tag.clear();
        self.subscribers.clear();
        self.scopes.clear();
        self.free_scopes.clear();
        self.scopes.push(Some(ScopeFrame::default()));
    }

    pub fn root_scope(&self) -> ScopeId {
        ScopeId(0)
    }

    pub fn live_node_count(&self) -> usize {
        self.live_count
    }

    pub fn slot_capacity(&self) -> usize {
        self.slots.len()
    }

    pub fn create_scope(&mut self, parent: ScopeId) -> ScopeId {
        let frame = ScopeFrame {
            parent: Some(parent),
            locals: HashMap::new(),
            loop_var: None,
        };
        if let Some(idx) = self.free_scopes.pop() {
            self.scopes[idx] = Some(frame);
            ScopeId(idx)
        } else {
            let idx = self.scopes.len();
            self.scopes.push(Some(frame));
            ScopeId(idx)
        }
    }

    pub fn free_scope(&mut self, scope: ScopeId) {
        if scope.0 == 0 {
            return;
        }
        if let Some(slot) = self.scopes.get_mut(scope.0) {
            if slot.take().is_some() {
                self.free_scopes.push(scope.0);
            }
        }
    }

    pub fn scope_mut(&mut self, scope: ScopeId) -> Option<&mut ScopeFrame> {
        self.scopes.get_mut(scope.0)?.as_mut()
    }

    pub fn scope(&self, scope: ScopeId) -> Option<&ScopeFrame> {
        self.scopes.get(scope.0)?.as_ref()
    }

    /// Resolves a local `state` or component parameter up the lexical scope chain.
    pub fn resolve_local(&self, mut scope: ScopeId, name: &str) -> Option<&UiValue> {
        let mut guard = 0;
        while guard < 64 {
            guard += 1;
            let frame = self.scope(scope)?;
            if let Some(v) = frame.locals.get(name) {
                return Some(v);
            }
            if let Some((_, map)) = &frame.loop_var {
                if let Some(v) = map.get(name) {
                    return Some(v);
                }
            }
            scope = frame.parent?;
        }
        None
    }

    /// Resolves `var.field` from the nearest enclosing `each(var in ...)` scope.
    pub fn resolve_loop_field(
        &self,
        mut scope: ScopeId,
        var: &str,
        field: &str,
    ) -> Option<&UiValue> {
        let mut guard = 0;
        while guard < 64 {
            guard += 1;
            let frame = self.scope(scope)?;
            if let Some((bound_name, map)) = &frame.loop_var {
                if bound_name == var {
                    return map.get(field);
                }
            }
            scope = frame.parent?;
        }
        None
    }

    /// Mutates a local `state` variable in the nearest enclosing scope that declared it.
    pub fn assign_local(&mut self, start_scope: ScopeId, name: &str, value: UiValue) {
        let mut cur = Some(start_scope);
        let mut target = start_scope;
        let mut guard = 0;
        while let Some(sid) = cur {
            guard += 1;
            if guard > 64 {
                break;
            }
            if let Some(frame) = self.scope(sid) {
                if frame.locals.contains_key(name) {
                    target = sid;
                    break;
                }
                cur = frame.parent;
            } else {
                break;
            }
        }
        if let Some(frame) = self.scope_mut(target) {
            frame.locals.insert(name.to_string(), value);
        }
    }

    pub fn add_node(
        &mut self,
        parent: Option<NodeId>,
        widget: WidgetKind,
        layout: LayoutStyle,
        style: VisualStyle,
        scope: ScopeId,
    ) -> NodeId {
        let in_segmented = parent
            .and_then(|p| self.get(p))
            .is_some_and(|pn| matches!(pn.widget, WidgetKind::Segmented));

        let control_anim = match &widget {
            WidgetKind::Slider { .. } | WidgetKind::Progress { .. } => ControlAnim::scalar(),
            WidgetKind::Toggle { .. } | WidgetKind::Checkbox { .. } | WidgetKind::Radio { .. } => {
                ControlAnim::boolean()
            }
            WidgetKind::Segmented | WidgetKind::Tabs { .. } | WidgetKind::Toolbar { .. } => {
                ControlAnim::segmented()
            }
            WidgetKind::LayerList { .. } => ControlAnim::layer_order(),
            WidgetKind::Scroll => ControlAnim::scroll(),
            WidgetKind::Select { .. }
            | WidgetKind::Popover { .. }
            | WidgetKind::ContextMenu { .. }
            | WidgetKind::Drawer { .. }
            | WidgetKind::Dialog { .. }
            | WidgetKind::CommandPalette { .. } => ControlAnim::overlay(),
            _ if layout.scrollable => ControlAnim::scroll(),
            _ if layout.smooth_h => ControlAnim::smooth_height(),
            _ => ControlAnim::None,
        };

        let (index, generation) = if let Some(idx) = self.free_list.pop() {
            let generation = self.slots[idx as usize].generation;
            (idx, generation)
        } else {
            let idx = self.slots.len() as u32;
            self.slots.push(Slot {
                generation: 1,
                node: None,
            });
            (idx, 1)
        };
        let id = NodeId { index, generation };

        let node = UiNode {
            id,
            parent,
            children: Vec::new(),
            tag: None,
            in_segmented,
            widget,
            layout,
            style,
            visual_anim: None,
            control_anim,
            on_click: None,
            on_change: None,
            on_close: None,
            on_toggle: None,
            on_sort: None,
            on_add: None,
            on_context_menu: None,
            bindings: Vec::new(),
            explicit_props: HashSet::new(),
            scope,
            owned_scope: None,
            subscribed_keys: Vec::new(),
            rect: Rect::ZERO,
            content_height: 0.0,
        };

        self.slots[index as usize].node = Some(node);
        self.live_count += 1;

        if let Some(pid) = parent {
            if let Some(p) = self.get_mut(pid) {
                p.children.push(id);
            }
        } else if self.root.is_none() {
            self.root = Some(id);
        }
        id
    }

    #[inline]
    pub fn get(&self, id: NodeId) -> Option<&UiNode> {
        let slot = self.slots.get(id.index as usize)?;
        if slot.generation == id.generation {
            slot.node.as_ref()
        } else {
            None
        }
    }

    #[inline]
    pub fn get_mut(&mut self, id: NodeId) -> Option<&mut UiNode> {
        let slot = self.slots.get_mut(id.index as usize)?;
        if slot.generation == id.generation {
            slot.node.as_mut()
        } else {
            None
        }
    }

    pub fn by_id(&self, tag: &str) -> Option<NodeId> {
        self.by_tag.get(tag).copied().filter(|&id| self.get(id).is_some())
    }

    pub fn set_tag(&mut self, id: NodeId, tag: String) {
        if let Some(n) = self.get_mut(id) {
            n.tag = Some(tag.clone());
            self.by_tag.insert(tag, id);
        }
    }

    /// Registers `id` as a fine-grained subscriber to signal `key`.
    pub fn subscribe(&mut self, key: String, id: NodeId) {
        let Some(n) = self.get_mut(id) else {
            return;
        };
        if n.subscribed_keys.iter().any(|k| k == &key) {
            return;
        }
        n.subscribed_keys.push(key.clone());
        let list = self.subscribers.entry(key).or_default();
        if !list.contains(&id) {
            list.push(id);
        }
    }

    /// Returns all live `NodeId`s subscribed to `key`.
    pub fn subscribers_of(&self, key: &str) -> &[NodeId] {
        self.subscribers
            .get(key)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// Iterates over all live `NodeId`s in the arena.
    pub fn live_ids(&self) -> Vec<NodeId> {
        let mut ids = Vec::with_capacity(self.live_count);
        for (i, slot) in self.slots.iter().enumerate() {
            if slot.node.is_some() {
                ids.push(NodeId {
                    index: i as u32,
                    generation: slot.generation,
                });
            }
        }
        ids
    }

    /// Detaches and recycles all children of `parent` into the arena free-list.
    pub fn clear_children(&mut self, parent: NodeId) {
        let old_children = if let Some(p) = self.get_mut(parent) {
            std::mem::take(&mut p.children)
        } else {
            return;
        };
        for cid in old_children {
            self.remove_subtree(cid);
        }
    }

    /// Recursively frees `id` and all descendants, recycling both node slots and owned scopes.
    pub fn remove_subtree(&mut self, id: NodeId) {
        let removed = {
            let Some(slot) = self.slots.get_mut(id.index as usize) else {
                return;
            };
            if slot.generation != id.generation {
                return;
            }
            let node = slot.node.take();
            if node.is_some() {
                slot.generation = slot.generation.wrapping_add(1);
                if slot.generation == 0 {
                    slot.generation = 1;
                }
                self.free_list.push(id.index);
                self.live_count = self.live_count.saturating_sub(1);
            }
            node
        };

        let Some(node) = removed else {
            return;
        };

        if let Some(tag) = node.tag {
            if self.by_tag.get(&tag) == Some(&id) {
                self.by_tag.remove(&tag);
            }
        }
        for key in node.subscribed_keys {
            if let Some(list) = self.subscribers.get_mut(&key) {
                list.retain(|&nid| nid != id);
                if list.is_empty() {
                    self.subscribers.remove(&key);
                }
            }
        }
        if let Some(owned) = node.owned_scope {
            self.free_scope(owned);
        }
        for c in node.children {
            self.remove_subtree(c);
        }
    }

    /// Collects effective visual children by flattening transparent `IfBranch` / `EachRepeater` nodes.
    pub fn visual_children(&self, parent: NodeId) -> Vec<NodeId> {
        let mut out = Vec::new();
        self.collect_visual_children(parent, &mut out);
        out
    }

    fn collect_visual_children(&self, parent: NodeId, out: &mut Vec<NodeId>) {
        let Some(node) = self.get(parent) else {
            return;
        };
        for &cid in &node.children {
            if let Some(child) = self.get(cid) {
                if child.is_transparent_container() {
                    self.collect_visual_children(cid, out);
                } else {
                    out.push(cid);
                }
            }
        }
    }
}
