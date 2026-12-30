//! Generational Arena `UiTree`, lexical scopes, reverse signal dependency graph,
//! sparse animations, and typed + open custom widget nodes for Tessera.

use std::collections::{HashMap, HashSet};

use tessera_anim::SpringConfig;
use tessera_core::{Color, CornerRadius, HitTestRegion, Point, Rect};
use tessera_lang::{Expr, Item};
use tessera_render::{FontKind, TextureId};
use tessera_theme::{Density, ElevationLevel, MaterialKind};

use crate::anim_state::{ControlAnim, VisualAnim};
use crate::text_edit::TextEditState;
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
    /// Unified component visual variant (`"solid"`, `"tonal"`, `"outline"`, `"ghost"`, `"danger"`, `"link"`).
    pub variant: String,
    /// Unified semantic tone (`"neutral"`, `"primary"`, `"ok"`, `"warn"`, `"danger"`, `"info"`).
    pub tone: String,
    /// Unified control size token (`"xs"`, `"sm"`, `"md"`, `"lg"`).
    pub control_size: Option<String>,
    /// Surface material treatment (`Solid`, `Tonal`, `Glass`, `GlassClear`, `Mica`).
    pub material: MaterialKind,
    /// Optional Fluent elevation level (`Flat..Modal`).
    pub elevation: Option<ElevationLevel>,
    /// Optional density override (`Compact`, `Regular`, `Spacious`).
    pub density: Option<Density>,
    /// Opt-in pointer-following reveal light (OFF by default!).
    pub reveal_light: bool,
    /// Connected Hero Morph identifier (`morph_id: "card_1"`).
    pub morph_id: Option<String>,
    /// Window-level theme name (`"system"`, `"porcelain"`, `"sage"`, `"clay"`, `"rose"`, ...).
    pub theme_name: Option<String>,
    /// Window-level OKLCH matte pastel filter toggle (defaults to `true`).
    pub pastel_filter: Option<bool>,
    /// Window-level reduced-motion accessibility toggle.
    pub reduced_motion: Option<bool>,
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
            variant: String::new(),
            tone: String::new(),
            control_size: None,
            material: MaterialKind::Solid,
            elevation: None,
            density: None,
            reveal_light: false,
            morph_id: None,
            theme_name: None,
            pastel_filter: None,
            reduced_motion: None,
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

/// Entry for `context_menu`, native `menu_bar` submenus, and popup action menus.
#[derive(Debug, Clone, PartialEq)]
pub struct MenuItem {
    pub label: String,
    pub value: String,
    pub icon: Option<String>,
    pub shortcut: Option<String>,
    pub danger: bool,
    pub separator: bool,
    pub disabled: bool,
    /// Optional checkmark state (`Some(true)` renders a checkmark, `Some(false)` reserves gutter).
    pub checked: Option<bool>,
    /// Nested submenu entries (e.g. `File → Export → .obj/.glb`).
    pub children: Vec<MenuItem>,
}

impl MenuItem {
    pub fn action(label: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            value: value.into(),
            icon: None,
            shortcut: None,
            danger: false,
            separator: false,
            disabled: false,
            checked: None,
            children: Vec::new(),
        }
    }

    pub fn toggle(label: impl Into<String>, value: impl Into<String>, checked: bool) -> Self {
        Self {
            checked: Some(checked),
            ..Self::action(label, value)
        }
    }

    pub fn submenu(label: impl Into<String>, children: Vec<MenuItem>) -> Self {
        let lbl = label.into();
        Self {
            value: lbl.clone(),
            label: lbl,
            children,
            ..Self::action("", "")
        }
    }

    pub fn separator() -> Self {
        Self {
            separator: true,
            ..Self::action("", "")
        }
    }

    pub fn with_shortcut(mut self, shortcut: impl Into<String>) -> Self {
        self.shortcut = Some(shortcut.into());
        self
    }

    pub fn with_icon(mut self, icon: impl Into<String>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    pub fn with_disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn with_danger(mut self, danger: bool) -> Self {
        self.danger = danger;
        self
    }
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
    pub muted: bool,
    pub locked: bool,
    pub collapsed: bool,
}

impl TimelineTrack {
    pub fn new(name: impl Into<String>, color: Color, keyframes: Vec<KeyframePoint>) -> Self {
        Self {
            name: name.into(),
            color,
            keyframes,
            muted: false,
            locked: false,
            collapsed: false,
        }
    }
}

/// Entry for `nav_rail` / `sidebar` navigation items.
#[derive(Debug, Clone, PartialEq)]
pub struct NavItem {
    pub id: String,
    pub label: String,
    pub icon: Option<String>,
    pub badge: Option<String>,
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

#[derive(Debug, Clone)]
pub struct ButtonState {
    pub label: String,
    pub icon: Option<String>,
    pub trailing_icon: Option<String>,
    pub loading: bool,
}

#[derive(Debug, Clone)]
pub struct SliderState {
    pub label: Option<String>,
    pub value: f32,
    pub min: f32,
    pub max: f32,
    pub step: f32,
    pub value_text: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ProgressState {
    pub label: Option<String>,
    pub value: f32,
    pub min: f32,
    pub max: f32,
    pub value_text: Option<String>,
}

#[derive(Debug, Clone)]
pub struct TextInputState {
    pub value: String,
    pub placeholder: String,
    pub edit: TextEditState,
    pub icon: Option<String>,
    pub clearable: bool,
    pub error: bool,
}

#[derive(Debug, Clone)]
pub struct ChipState {
    pub label: String,
    pub icon: Option<String>,
    pub dot: bool,
    pub removable: bool,
}

#[derive(Debug, Clone)]
pub struct CalloutState {
    pub title: String,
    pub description: Option<String>,
    pub variant: String,
    pub icon: Option<String>,
    pub dismissible: bool,
}

#[derive(Debug, Clone)]
pub struct StepperState {
    pub label: Option<String>,
    pub value: f32,
    pub min: f32,
    pub max: f32,
    pub step: f32,
    pub suffix: Option<String>,
    pub editing_text: Option<String>,
}

#[derive(Debug, Clone)]
pub struct TextAreaState {
    pub value: String,
    pub placeholder: String,
    pub edit: TextEditState,
    pub scroll_y: f32,
}

#[derive(Debug, Clone)]
pub struct SelectState {
    pub value: String,
    pub placeholder: String,
    pub options: Vec<SelectOption>,
    pub searchable: bool,
    pub open: bool,
    pub query: String,
    pub highlighted: usize,
}

#[derive(Debug, Clone)]
pub struct ContextMenuState {
    pub open: bool,
    pub items: Vec<MenuItem>,
    pub anchor_pos: Option<Point>,
    pub highlighted: usize,
}

#[derive(Debug, Clone)]
pub struct DrawerState {
    pub open: bool,
    pub side: String,
    pub title: Option<String>,
    pub panel_size: f32,
}

#[derive(Debug, Clone)]
pub struct DialogState {
    pub open: bool,
    pub title: Option<String>,
    pub panel_w: f32,
    pub panel_h: Option<f32>,
}

#[derive(Debug, Clone)]
pub struct TreeViewState {
    pub selected: String,
    pub items: Vec<TreeItem>,
    pub scroll_y: f32,
}

#[derive(Debug, Clone)]
pub struct TableState {
    pub columns: Vec<TableColumn>,
    pub rows: Vec<TableRow>,
    pub sort_by: Option<String>,
    pub sort_asc: bool,
    pub multi_select: bool,
    pub scroll_y: f32,
}

#[derive(Debug, Clone)]
pub struct TabsState {
    pub active_id: String,
    pub items: Vec<TabItem>,
    pub addable: bool,
}

#[derive(Debug, Clone)]
pub struct CommandPaletteState {
    pub open: bool,
    pub placeholder: String,
    pub items: Vec<CommandItem>,
    pub query: String,
    pub highlighted: usize,
}

#[derive(Debug, Clone)]
pub struct CodeViewState {
    pub value: String,
    pub language: String,
    pub active_line: usize,
    pub edit: TextEditState,
    pub editable: bool,
    pub scroll_y: f32,
}

#[derive(Debug, Clone)]
pub struct ColorPickerState {
    pub color: Color,
    pub h: f32,
    pub s: f32,
    pub v: f32,
    pub a: f32,
    pub swatches: Vec<Color>,
}

#[derive(Debug, Clone)]
pub struct ScrubState {
    pub label: Option<String>,
    pub value: f32,
    pub min: f32,
    pub max: f32,
    pub step: f32,
    pub suffix: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Vec2InputState {
    pub label: Option<String>,
    pub values: [f32; 2],
    pub step: f32,
    pub suffix: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Vec3InputState {
    pub label: Option<String>,
    pub values: [f32; 3],
    pub step: f32,
    pub suffix: Option<String>,
}

#[derive(Debug, Clone)]
pub struct LayerListState {
    pub selected: String,
    pub items: Vec<LayerItem>,
    pub scroll_y: f32,
}

#[derive(Debug, Clone)]
pub struct PropertyGridState {
    pub title: String,
    pub icon: Option<String>,
    pub expanded: bool,
}

#[derive(Debug, Clone)]
pub struct TimelineState {
    pub frame: f32,
    pub duration: f32,
    pub playing: bool,
    pub tracks: Vec<TimelineTrack>,
}

#[derive(Debug, Clone)]
pub struct ToolbarState {
    pub active_id: String,
    pub vertical: bool,
    pub items: Vec<ToolItem>,
}

#[derive(Debug, Clone)]
pub struct ConsoleState {
    pub items: Vec<LogEntry>,
    pub filter: String,
    pub scroll_y: f32,
}

#[derive(Debug, Clone)]
pub struct ActionRowState {
    pub title: String,
    pub subtitle: Option<String>,
    pub icon: Option<String>,
    pub trailing_text: Option<String>,
    pub chevron: bool,
}

#[derive(Debug, Clone)]
pub struct SwitchRowState {
    pub title: String,
    pub subtitle: Option<String>,
    pub icon: Option<String>,
    pub checked: bool,
}

#[derive(Debug, Clone)]
pub struct EmptyStateData {
    pub title: String,
    pub description: Option<String>,
    pub icon: Option<String>,
    pub action_label: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ToastState {
    pub message: String,
    pub tone: String,
    pub action_label: Option<String>,
    pub open: bool,
    pub progress: f32,
}

#[derive(Debug, Clone)]
pub struct SplitButtonState {
    pub label: String,
    pub icon: Option<String>,
}

#[derive(Debug, Clone)]
pub struct NavRailState {
    pub active_id: String,
    pub items: Vec<NavItem>,
    pub collapsed: bool,
}

#[derive(Debug, Clone)]
pub struct AccordionState {
    pub title: String,
    pub subtitle: Option<String>,
    pub icon: Option<String>,
    pub expanded: bool,
}

#[derive(Debug, Clone)]
pub struct AvatarState {
    pub initials: String,
    pub color: Option<Color>,
    pub status: Option<String>,
}

#[derive(Debug, Clone)]
pub struct MenuBarState {
    pub items: Vec<String>,
    pub active: Option<String>,
}

#[derive(Debug, Clone)]
pub struct IfBranchState {
    pub condition: Expr,
    pub then_ast: Vec<Item>,
    pub else_ast: Vec<Item>,
    pub current_branch: Option<bool>,
}

#[derive(Debug, Clone)]
pub struct EachRepeaterState {
    pub binding: String,
    pub iterable: Expr,
    pub template: Vec<Item>,
    pub last_items: Vec<HashMap<String, UiValue>>,
}

#[derive(Debug, Clone)]
pub struct RangeSliderState {
    pub label: Option<String>,
    pub min_val: f32,
    pub max_val: f32,
    pub min: f32,
    pub max: f32,
    pub step: f32,
    pub value_text: Option<String>,
}

#[derive(Debug, Clone)]
pub struct DatePickerState {
    pub value: String,
    pub min_date: Option<String>,
    pub max_date: Option<String>,
    pub format: String,
    pub placeholder: String,
    pub open: bool,
    pub view_year: i32,
    pub view_month: u32,
}

#[derive(Debug, Clone)]
pub struct TimePickerState {
    pub value: String,
    pub format: String,
    pub placeholder: String,
    pub open: bool,
    pub hour: u32,
    pub minute: u32,
}

#[derive(Debug, Clone)]
pub struct MultiSelectState {
    pub options: Vec<SelectOption>,
    pub selected: Vec<String>,
    pub placeholder: String,
    pub searchable: bool,
    pub allow_custom: bool,
    pub open: bool,
    pub query: String,
    pub highlighted: usize,
}

#[derive(Debug, Clone)]
pub struct ColorWheelState {
    pub color: Color,
    pub h: f32,
    pub s: f32,
    pub v: f32,
    pub a: f32,
}

#[derive(Debug, Clone)]
pub struct UnitInputState {
    pub label: Option<String>,
    pub value: f32,
    pub unit: String,
    pub min: Option<f32>,
    pub max: Option<f32>,
    pub step: f32,
    pub editing_text: Option<String>,
}

#[derive(Debug, Clone)]
pub struct HotkeyInputState {
    pub value: String,
    pub placeholder: String,
    pub recording: bool,
}

#[derive(Debug, Clone)]
pub struct SearchFilterBarState {
    pub query: String,
    pub filters: Vec<String>,
    pub active_filters: Vec<String>,
    pub count_text: Option<String>,
    pub placeholder: String,
    pub edit: TextEditState,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NotificationItem {
    pub id: String,
    pub message: String,
    pub tone: String,
    pub action_label: Option<String>,
    pub ttl: f32,
    pub elapsed: f32,
}

#[derive(Debug, Clone)]
pub struct TooltipCardState {
    pub title: String,
    pub description: Option<String>,
    pub shortcut: Option<String>,
    pub side: String,
    pub delay: f32,
    pub open: bool,
}

#[derive(Debug, Clone)]
pub struct AlertDialogState {
    pub title: String,
    pub description: Option<String>,
    pub tone: String,
    pub confirm_label: String,
    pub cancel_label: String,
    pub open: bool,
}

#[derive(Debug, Clone)]
pub struct NotificationStackState {
    pub items: Vec<NotificationItem>,
    pub max_visible: usize,
    pub position: String,
}

#[derive(Debug, Clone)]
pub struct SplitDropdownPanelState {
    pub label: String,
    pub icon: Option<String>,
    pub open: bool,
    pub mode: String,
    pub panel_w: f32,
    pub max_h: f32,
    pub items: Vec<MenuItem>,
}

#[derive(Debug, Clone)]
pub struct DrawerPanelState {
    pub side: String,
    pub size: f32,
    pub min_size: f32,
    pub max_size: f32,
    pub collapsed: bool,
    pub title: Option<String>,
    pub icon: Option<String>,
}

#[derive(Debug, Clone)]
pub struct FloatingPanelState {
    pub title: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub open: bool,
    pub minimized: bool,
}

#[derive(Debug, Clone)]
pub struct RadialMenuState {
    pub open: bool,
    pub anchor_pos: Option<Point>,
    pub items: Vec<MenuItem>,
    pub radius: f32,
    pub highlighted: Option<usize>,
}

#[derive(Debug, Clone)]
pub struct DropZoneState {
    pub title: String,
    pub subtitle: Option<String>,
    pub icon: Option<String>,
    pub accept: Option<String>,
}

#[derive(Debug, Clone)]
pub struct PathBarState {
    pub path: String,
    pub placeholder: String,
    pub editing: bool,
    pub edit: TextEditState,
}

#[derive(Debug, Clone)]
pub struct PaginationState {
    pub page: usize,
    pub total_pages: usize,
}

#[derive(Debug, Clone)]
pub struct WizardStepsState {
    pub steps: Vec<String>,
    pub active_step: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GridItem {
    pub id: String,
    pub label: String,
    pub subtitle: Option<String>,
    pub color: Option<Color>,
    pub icon: Option<String>,
    pub badge: Option<String>,
}

#[derive(Debug, Clone)]
pub struct VirtualGridState {
    pub items: Vec<GridItem>,
    pub item_w: f32,
    pub item_h: f32,
    pub gap: f32,
    pub selected: Vec<String>,
    pub scroll_y: f32,
}

/// Tangent interpolation mode for a `CurvePoint` handle pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TangentMode {
    #[default]
    Auto,
    Vector,
    Free,
    Aligned,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CurvePoint {
    pub x: f32,
    pub y: f32,
    pub in_dx: f32,
    pub in_dy: f32,
    pub out_dx: f32,
    pub out_dy: f32,
    pub mode: TangentMode,
}

impl CurvePoint {
    pub fn new(x: f32, y: f32) -> Self {
        Self {
            x,
            y,
            in_dx: -0.15,
            in_dy: 0.0,
            out_dx: 0.15,
            out_dy: 0.0,
            mode: TangentMode::Auto,
        }
    }
}

/// Named channel (e.g. X / Y / Z) for multi-channel F-Curve editing.
#[derive(Debug, Clone)]
pub struct CurveChannel {
    pub id: String,
    pub label: String,
    pub color: Color,
    pub points: Vec<CurvePoint>,
    pub visible: bool,
    pub locked: bool,
}

impl CurveChannel {
    pub fn new(
        id: impl Into<String>,
        label: impl Into<String>,
        color: Color,
        points: Vec<CurvePoint>,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            color,
            points,
            visible: true,
            locked: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct CurveEditorState {
    pub points: Vec<CurvePoint>,
    pub min_x: f32,
    pub max_x: f32,
    pub min_y: f32,
    pub max_y: f32,
    pub snap: f32,
    pub grid: bool,
    pub selected_point: Option<usize>,
    /// Multi-channel F-Curves (e.g. X/Y/Z). When non-empty, rendered instead of `points`.
    pub channels: Vec<CurveChannel>,
    /// Active channel index inside `channels`.
    pub active_channel: usize,
    /// Optional synchronized playhead X-coordinate (frame/time).
    pub playhead: Option<f32>,
}

#[derive(Debug, Clone)]
pub struct SparklineState {
    pub data: Vec<f32>,
    pub mode: String,
    pub min: Option<f32>,
    pub max: Option<f32>,
    pub color: Option<Color>,
    pub fill: bool,
    pub grid: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GraphNode {
    pub id: String,
    pub title: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub inputs: Vec<String>,
    pub outputs: Vec<String>,
    pub selected: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphEdge {
    pub from_node: String,
    pub from_pin: usize,
    pub to_node: String,
    pub to_pin: usize,
}

#[derive(Debug, Clone)]
pub struct NodeGraphState {
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
    pub pan_x: f32,
    pub pan_y: f32,
    pub zoom: f32,
    pub connecting_from: Option<(String, usize)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryItem {
    pub label: String,
    pub icon: Option<String>,
    pub time: Option<String>,
}

#[derive(Debug, Clone)]
pub struct HistoryListState {
    pub items: Vec<HistoryItem>,
    pub active_index: usize,
    pub scroll_y: f32,
}

/// Typed stateful widget payload stored directly in the `UiTree` arena,
/// with heavy variants boxed so lightweight nodes (`Text`, `Spacer`, `Row`)
/// keep every `UiNode` slot compact, plus an open `Custom` variant backed by `Box<dyn CustomWidget>`.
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
    Button(Box<ButtonState>),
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
    Slider(Box<SliderState>),
    Progress(Box<ProgressState>),
    RingProgress {
        value: f32,
        min: f32,
        max: f32,
        thickness: f32,
    },
    TextInput(Box<TextInputState>),
    /// Keyboard shortcut keycap badge (`kbd("Ctrl+K")`).
    Kbd {
        keys: String,
    },
    /// Selectable and optionally removable pastel pill (`chip("Rust")`).
    Chip(Box<ChipState>),
    /// Pastel tinted callout / alert box (`callout("Title") { variant: "info", description: "..." }`).
    Callout(Box<CalloutState>),
    /// Animated GPU loading spinner (`spinner { label: "Loading..." }`).
    Spinner {
        label: Option<String>,
        thickness: f32,
    },
    /// Animated pastel shimmer placeholder (`skeleton { w: 180, h: 14, radius: 7 }`).
    Skeleton,
    /// Numeric stepper with `-` / `+` buttons and direct keyboard input (`stepper(app.val)`).
    Stepper(Box<StepperState>),
    /// Multiline editable text area (`textarea(app.notes)`).
    TextArea(Box<TextAreaState>),
    /// Searchable, keyboard-navigable dropdown select (`select(app.val) { options: app.opts }`).
    Select(Box<SelectState>),
    /// Anchored floating popover container (`popover { open: app.open, placement: "bottom" }`).
    Popover {
        open: bool,
        placement: String,
        width: f32,
    },
    /// Floating action / right-click context menu (`context_menu { open: app.ctx_open, items: ... }`).
    ContextMenu(Box<ContextMenuState>),
    /// Slide-in side or bottom drawer (`drawer { open: app.drawer_open, side: "right", title: "..." }`).
    Drawer(Box<DrawerState>),
    /// Centered modal dialog (`dialog { open: app.dialog_open, title: "..." }`).
    Dialog(Box<DialogState>),
    /// Drag-resizable 2-child split container (`split_pane { direction: "horizontal", ratio: 0.28 }`).
    SplitPane {
        vertical: bool,
        ratio: f32,
        min_first: f32,
        min_second: f32,
    },
    /// Reusable docking container supporting tabbable groups, drag-to-split preview, and tab reordering.
    DockSpace(Box<crate::dock::DockSpaceState>),
    /// Dual-thumb numeric range selector (`range_slider`).
    RangeSlider(Box<RangeSliderState>),
    /// Popover-backed calendar date selector (`date_picker`).
    DatePicker(Box<DatePickerState>),
    /// Popover-backed hour/minute time selector (`time_picker`).
    TimePicker(Box<TimePickerState>),
    /// Searchable multi-select / tag combobox with inline removable chips (`multi_select`/`tag_input`).
    MultiSelect(Box<MultiSelectState>),
    /// Circular HSL/HSV hue wheel + inner SV picker (`color_wheel`).
    ColorWheel(Box<ColorWheelState>),
    /// Numeric input supporting units and inline arithmetic expressions (`unit_input`/`expr_input`).
    UnitInput(Box<UnitInputState>),
    /// Keyboard shortcut recorder displaying formatted keycap badges (`hotkey_input`).
    HotkeyInput(Box<HotkeyInputState>),
    /// Composite search bar with clear button, clickable filter chips, and match count (`search_filter_bar`).
    SearchFilterBar(Box<SearchFilterBarState>),
    /// Standalone non-blocking declarative rich tooltip / hover card (`tooltip`/`hover_card`).
    TooltipCard(Box<TooltipCardState>),
    /// Confirmation modal dialog (`alert_dialog`).
    AlertDialog(Box<AlertDialogState>),
    /// Stacked toast notifications manager (`notification_stack`).
    NotificationStack(Box<NotificationStackState>),
    /// Primary action + expandable inline/overlay dropdown panel (`split_dropdown_panel`).
    SplitDropdownPanel(Box<SplitDropdownPanelState>),
    /// Edge-docked resizable collapsible tool panel (`drawer_panel`/`collapsible_panel`).
    DrawerPanel(Box<DrawerPanelState>),
    /// Draggable, resizable, minimizable floating mini window (`floating_panel`).
    FloatingPanel(Box<FloatingPanelState>),
    /// Cursor-anchored circular quick-action menu (`radial_menu`/`pie_menu`).
    RadialMenu(Box<RadialMenuState>),
    /// General-purpose drag-and-drop target wired to Phase 1 `DragDrop` (`drop_zone`).
    DropZone(Box<DropZoneState>),
    /// Dual-mode breadcrumb / editable path input (`path_bar`).
    PathBar(Box<PathBarState>),
    /// Compact page navigation bar (`pagination`).
    Pagination(Box<PaginationState>),
    /// Multi-step progress indicator (`wizard_steps`).
    WizardSteps(Box<WizardStepsState>),
    /// Virtualized card/thumbnail grid backed by `VirtualWindow` + marquee selection (`virtual_grid`).
    VirtualGrid(Box<VirtualGridState>),
    /// Domain-agnostic 2D cubic Bezier/easing curve editor (`curve_editor`).
    CurveEditor(Box<CurveEditorState>),
    /// Lightweight GPU-rendered line/area/bar sparkline (`sparkline`/`mini_chart`).
    Sparkline(Box<SparklineState>),
    /// Reusable pan/zoom node & Bezier wire graph canvas (`node_graph`).
    NodeGraph(Box<NodeGraphState>),
    /// Virtualized undo/redo history step list (`history_list`).
    HistoryList(Box<HistoryListState>),
    /// Expandable/collapsible file or hierarchy tree (`tree_view(app.sel) { items: app.nodes }`).
    TreeView(Box<TreeViewState>),
    /// Clickable path bar (`breadcrumb { items: app.crumbs }`).
    Breadcrumb {
        items: Vec<CrumbItem>,
    },
    /// Sortable, scrollable, multi-selectable data table (`table { columns: ..., rows: ... }`).
    Table(Box<TableState>),
    /// Closable IDE/browser tab strip (`tabs(app.active) { items: app.tabs }`).
    Tabs(Box<TabsState>),
    /// Ctrl+K fuzzy-searchable modal command launcher (`command_palette { open: app.cmd_open }`).
    CommandPalette(Box<CommandPaletteState>),
    /// Line-numbered monospace code viewer/editor with pastel syntax highlighting.
    CodeView(Box<CodeViewState>),
    /// Pastel/HSV 2D color picker with hue bar, alpha bar, hex readout, and swatch palette.
    ColorPicker(Box<ColorPickerState>),
    /// Drag-to-scrub numeric inspector control (`scrub(app.val)`).
    Scrub(Box<ScrubState>),
    /// Drag-to-scrub 2D vector inspector control (`vec2(app.uv)`).
    Vec2Input(Box<Vec2InputState>),
    /// Drag-to-scrub 3D vector inspector control (`vec3(app.pos)`).
    Vec3Input(Box<Vec3InputState>),
    /// Layer / scene hierarchy list with visibility, lock, opacity, and reorder buttons.
    LayerList(Box<LayerListState>),
    /// Collapsible inspector section (`property_grid("Transform") { ... }`).
    PropertyGrid(Box<PropertyGridState>),
    /// Keyframe timeline with scrubbable playhead, transport controls, and spring/curve preview.
    Timeline(Box<TimelineState>),
    /// Vertical or horizontal creative tool palette (`toolbar(app.tool)`).
    Toolbar(Box<ToolbarState>),
    /// Filterable engine/studio console log panel (`console { items: app.logs }`).
    Console(Box<ConsoleState>),
    /// GNOME Libadwaita grouped preference card (`boxed_list("Appearance") { ... }`).
    BoxedList {
        title: Option<String>,
    },
    /// GNOME ActionRow / ButtonRow clickable preference row (`action_row("Title") { ... }`).
    ActionRow(Box<ActionRowState>),
    /// GNOME SwitchRow full-row toggle with jelly spring (`switch_row("Title") { checked: ... }`).
    SwitchRow(Box<SwitchRowState>),
    /// KDE HIG PlaceholderMessage empty state (`empty_state("No items") { ... }`).
    EmptyState(Box<EmptyStateData>),
    /// KDE / One UI floating frosted toast with optional Undo action (`toast("Deleted") { ... }`).
    Toast(Box<ToastState>),
    /// Windows Fluent 0px-touching-edge primary + dropdown split button (`split_button("Run")`).
    SplitButton(Box<SplitButtonState>),
    /// Fluent NavigationView / Apple Sidebar with spring-gliding active pill (`nav_rail(app.tab)`).
    NavRail(Box<NavRailState>),
    /// W3C ARIA APG smooth spring-height collapsible section (`accordion("Details") { ... }`).
    Accordion(Box<AccordionState>),
    /// Matte pastel circular avatar with initials & optional status dot (`avatar("KA")`).
    Avatar(Box<AvatarState>),
    /// Native desktop horizontal top menu bar (`menu_bar { items: ... }`).
    MenuBar(Box<MenuBarState>),
    /// Open extension point for user-registered Rust widgets (`WidgetRegistry`).
    Custom {
        name: String,
        widget: Box<dyn CustomWidget>,
    },
    /// Declarative conditional branch (`if(cond) { ... } else { ... }`).
    IfBranch(Box<IfBranchState>),
    /// Declarative list repeater (`each([var in] list) { ... }`).
    EachRepeater(Box<EachRepeaterState>),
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
    pub on_drop: Option<Expr>,
    pub on_clear: Option<Expr>,
    pub on_confirm: Option<Expr>,
    pub on_cancel: Option<Expr>,
    pub on_move: Option<Expr>,
    pub on_resize: Option<Expr>,
    pub on_connect: Option<Expr>,
    pub on_disconnect: Option<Expr>,
    pub drop_accept: Option<String>,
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
            WidgetKind::Button(_)
            | WidgetKind::IconButton { .. }
            | WidgetKind::Toggle { .. }
            | WidgetKind::Checkbox { .. }
            | WidgetKind::Radio { .. }
            | WidgetKind::Slider(_)
            | WidgetKind::TextInput(_)
            | WidgetKind::TextArea(_)
            | WidgetKind::Stepper(_)
            | WidgetKind::Select(_)
            | WidgetKind::Chip(_)
            | WidgetKind::Swatch { .. }
            | WidgetKind::SplitPane { .. }
            | WidgetKind::DockSpace(_)
            | WidgetKind::RangeSlider(_)
            | WidgetKind::DatePicker(_)
            | WidgetKind::TimePicker(_)
            | WidgetKind::MultiSelect(_)
            | WidgetKind::ColorWheel(_)
            | WidgetKind::UnitInput(_)
            | WidgetKind::HotkeyInput(_)
            | WidgetKind::SearchFilterBar(_)
            | WidgetKind::SplitDropdownPanel(_)
            | WidgetKind::DrawerPanel(_)
            | WidgetKind::FloatingPanel(_)
            | WidgetKind::DropZone(_)
            | WidgetKind::PathBar(_)
            | WidgetKind::Pagination(_)
            | WidgetKind::WizardSteps(_)
            | WidgetKind::VirtualGrid(_)
            | WidgetKind::CurveEditor(_)
            | WidgetKind::NodeGraph(_)
            | WidgetKind::HistoryList(_)
            | WidgetKind::TreeView(_)
            | WidgetKind::Breadcrumb { .. }
            | WidgetKind::Table(_)
            | WidgetKind::Tabs(_)
            | WidgetKind::CodeView(_)
            | WidgetKind::ColorPicker(_)
            | WidgetKind::Scrub(_)
            | WidgetKind::Vec2Input(_)
            | WidgetKind::Vec3Input(_)
            | WidgetKind::LayerList(_)
            | WidgetKind::PropertyGrid(_)
            | WidgetKind::Timeline(_)
            | WidgetKind::Toolbar(_)
            | WidgetKind::Console(_)
            | WidgetKind::ActionRow(_)
            | WidgetKind::SwitchRow(_)
            | WidgetKind::SplitButton(_)
            | WidgetKind::NavRail(_)
            | WidgetKind::Accordion(_)
            | WidgetKind::MenuBar(_) => true,
            WidgetKind::EmptyState(s) => {
                s.action_label.is_some() || self.on_click.is_some()
            }
            WidgetKind::Toast(s) => s.open,
            WidgetKind::Callout(s) => s.dismissible || self.on_click.is_some(),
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
            WidgetKind::TextInput(_)
            | WidgetKind::TextArea(_)
            | WidgetKind::Button(_)
            | WidgetKind::IconButton { .. }
            | WidgetKind::Toggle { .. }
            | WidgetKind::Checkbox { .. }
            | WidgetKind::Radio { .. }
            | WidgetKind::Slider(_)
            | WidgetKind::Stepper(_)
            | WidgetKind::Select(_)
            | WidgetKind::Chip(_)
            | WidgetKind::TreeView(_)
            | WidgetKind::Table(_)
            | WidgetKind::CodeView(_)
            | WidgetKind::ActionRow(_)
            | WidgetKind::SwitchRow(_)
            | WidgetKind::SplitButton(_)
            | WidgetKind::NavRail(_)
            | WidgetKind::Tabs(_)
            | WidgetKind::MenuBar(_)
            | WidgetKind::RangeSlider(_)
            | WidgetKind::DatePicker(_)
            | WidgetKind::TimePicker(_)
            | WidgetKind::MultiSelect(_)
            | WidgetKind::UnitInput(_)
            | WidgetKind::HotkeyInput(_)
            | WidgetKind::SearchFilterBar(_)
            | WidgetKind::SplitDropdownPanel(_)
            | WidgetKind::PathBar(_)
            | WidgetKind::Pagination(_)
            | WidgetKind::WizardSteps(_)
            | WidgetKind::VirtualGrid(_)
            | WidgetKind::NodeGraph(_)
            | WidgetKind::HistoryList(_)
            | WidgetKind::Accordion(_) => true,
            WidgetKind::Custom { widget, .. } => widget.is_focusable(),
            _ => self.on_click.is_some(),
        }
    }

    pub fn is_transparent_container(&self) -> bool {
        matches!(
            self.widget,
            WidgetKind::IfBranch(_) | WidgetKind::EachRepeater(_)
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
                WidgetKind::TextInput(_)
                    | WidgetKind::TextArea(_)
                    | WidgetKind::Stepper(_)
                    | WidgetKind::Select(_)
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
            WidgetKind::Slider(_) | WidgetKind::Progress(_) => ControlAnim::scalar(),
            WidgetKind::RangeSlider(_) => ControlAnim::range_scalar(),
            WidgetKind::Toggle { .. }
            | WidgetKind::Checkbox { .. }
            | WidgetKind::Radio { .. }
            | WidgetKind::SwitchRow(_) => ControlAnim::boolean(),
            WidgetKind::NavRail(_) => ControlAnim::nav_rail(),
            WidgetKind::Segmented
            | WidgetKind::Tabs(_)
            | WidgetKind::Toolbar(_) => ControlAnim::segmented(),
            WidgetKind::LayerList(_) => ControlAnim::layer_order(),
            WidgetKind::Scroll => ControlAnim::scroll(),
            WidgetKind::Select(_)
            | WidgetKind::DatePicker(_)
            | WidgetKind::TimePicker(_)
            | WidgetKind::MultiSelect(_)
            | WidgetKind::TooltipCard(_)
            | WidgetKind::AlertDialog(_)
            | WidgetKind::SplitDropdownPanel(_)
            | WidgetKind::RadialMenu(_)
            | WidgetKind::Popover { .. }
            | WidgetKind::ContextMenu(_)
            | WidgetKind::Drawer(_)
            | WidgetKind::Dialog(_)
            | WidgetKind::CommandPalette(_)
            | WidgetKind::Toast(_) => ControlAnim::overlay(),
            WidgetKind::Accordion(_) => ControlAnim::smooth_height(),
            WidgetKind::DrawerPanel(s) => ControlAnim::panel_size(if s.collapsed { 40.0 } else { s.size }),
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
            on_drop: None,
            on_clear: None,
            on_confirm: None,
            on_cancel: None,
            on_move: None,
            on_resize: None,
            on_connect: None,
            on_disconnect: None,
            drop_accept: None,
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
