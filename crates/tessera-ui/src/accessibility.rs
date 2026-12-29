//! Optional AccessKit tree projection layer reading directly from `UiTree`.
//!
//! Translates Tessera's generational arena nodes into incremental `accesskit::TreeUpdate`
//! snapshots so Windows UI Automation (Narrator, NVDA, UI test bots) can inspect and
//! invoke interactive widgets without affecting GPU rendering.

use std::collections::HashMap;

use accesskit::{
    Action, Node as A11yNode, NodeId as A11yNodeId, Rect as A11yRect, Role, Toggled, Tree,
    TreeUpdate,
};

use crate::tree::{NodeId, UiNode, UiTree, WidgetKind};

/// Encodes a generational `tessera_ui::NodeId` into an `accesskit::NodeId`.
#[inline]
pub fn to_a11y_id(id: NodeId) -> A11yNodeId {
    A11yNodeId(((id.generation as u64) << 32) | (id.index as u64))
}

/// Decodes an `accesskit::NodeId` back into a generational `tessera_ui::NodeId`.
#[inline]
pub fn from_a11y_id(id: A11yNodeId) -> NodeId {
    NodeId {
        index: (id.0 & 0xFFFF_FFFF) as u32,
        generation: (id.0 >> 32) as u32,
    }
}

/// Compact snapshot used to emit only changed nodes during incremental updates.
#[derive(Debug, Clone, PartialEq)]
struct NodeSnapshot {
    role: Role,
    label: Option<String>,
    value: Option<String>,
    numeric_value: Option<f64>,
    toggled: Option<Toggled>,
    expanded: Option<bool>,
    disabled: bool,
    selected: bool,
    bounds: (i64, i64, i64, i64),
    children: Vec<A11yNodeId>,
    actions: u32,
}

const ACT_CLICK: u32 = 1 << 0;
const ACT_FOCUS: u32 = 1 << 1;
const ACT_SET_VALUE: u32 = 1 << 2;
const ACT_INCREMENT: u32 = 1 << 3;
const ACT_DECREMENT: u32 = 1 << 4;

fn project_node(node: &UiNode, tree: &UiTree, scale: f64) -> (A11yNode, NodeSnapshot) {
    let mut role = Role::GenericContainer;
    let mut label: Option<String> = None;
    let mut value: Option<String> = None;
    let mut numeric_value: Option<f64> = None;
    let mut toggled: Option<Toggled> = None;
    let mut expanded: Option<bool> = None;
    let mut selected = node.style.active;
    let mut actions: u32 = 0;

    if node.is_focusable() {
        actions |= ACT_FOCUS;
    }

    match &node.widget {
        WidgetKind::Window => role = Role::Window,
        WidgetKind::Row | WidgetKind::Col | WidgetKind::Stack | WidgetKind::Grid => {
            role = Role::Group;
        }
        WidgetKind::Scroll => role = Role::ScrollView,
        WidgetKind::Surface | WidgetKind::BoxedList { .. } => role = Role::Region,
        WidgetKind::Divider => role = Role::Splitter,
        WidgetKind::DockSpace(_) => role = Role::Group,
        WidgetKind::RangeSlider(s) => {
            role = Role::Slider;
            label = s.label.clone();
            value = Some(format!("{:.1}..{:.1}", s.min_val, s.max_val));
        }
        WidgetKind::DatePicker(s) => {
            role = Role::DateInput;
            label = (!s.placeholder.is_empty()).then(|| s.placeholder.clone());
            value = Some(s.value.clone());
            expanded = Some(s.open);
            actions |= ACT_CLICK | ACT_SET_VALUE;
        }
        WidgetKind::TimePicker(s) => {
            role = Role::SpinButton;
            label = (!s.placeholder.is_empty()).then(|| s.placeholder.clone());
            value = Some(s.value.clone());
            expanded = Some(s.open);
            actions |= ACT_CLICK | ACT_SET_VALUE;
        }
        WidgetKind::MultiSelect(s) => {
            role = Role::ComboBox;
            label = (!s.placeholder.is_empty()).then(|| s.placeholder.clone());
            value = Some(s.selected.join(", "));
            expanded = Some(s.open);
            actions |= ACT_CLICK;
        }
        WidgetKind::ColorWheel(_) => {
            role = Role::ColorWell;
        }
        WidgetKind::UnitInput(s) => {
            role = Role::SpinButton;
            label = s.label.clone();
            numeric_value = Some(s.value as f64);
            actions |= ACT_INCREMENT | ACT_DECREMENT | ACT_SET_VALUE;
        }
        WidgetKind::HotkeyInput(s) => {
            role = Role::TextInput;
            label = (!s.placeholder.is_empty()).then(|| s.placeholder.clone());
            value = Some(s.value.clone());
            actions |= ACT_CLICK | ACT_SET_VALUE;
        }
        WidgetKind::SearchFilterBar(s) => {
            role = Role::SearchInput;
            label = (!s.placeholder.is_empty()).then(|| s.placeholder.clone());
            value = Some(s.query.clone());
            actions |= ACT_SET_VALUE | ACT_CLICK;
        }
        WidgetKind::TooltipCard(s) => {
            role = Role::Tooltip;
            label = Some(s.title.clone());
            value = s.description.clone();
        }
        WidgetKind::AlertDialog(s) => {
            role = Role::AlertDialog;
            label = Some(s.title.clone());
            value = s.description.clone();
            expanded = Some(s.open);
        }
        WidgetKind::NotificationStack(_) => role = Role::Region,
        WidgetKind::SplitDropdownPanel(s) => {
            role = Role::Button;
            label = Some(s.label.clone());
            expanded = Some(s.open);
            actions |= ACT_CLICK;
        }
        WidgetKind::DrawerPanel(s) => {
            role = Role::Region;
            label = s.title.clone();
            expanded = Some(!s.collapsed);
        }
        WidgetKind::FloatingPanel(s) => {
            role = Role::Window;
            label = Some(s.title.clone());
            expanded = Some(s.open && !s.minimized);
        }
        WidgetKind::RadialMenu(s) => {
            role = Role::Menu;
            expanded = Some(s.open);
        }
        WidgetKind::DropZone(s) => {
            role = Role::Region;
            label = Some(s.title.clone());
        }
        WidgetKind::PathBar(s) => {
            role = Role::TextInput;
            value = Some(s.path.clone());
            actions |= ACT_SET_VALUE | ACT_CLICK;
        }
        WidgetKind::Pagination(s) => {
            role = Role::Navigation;
            value = Some(format!("{}/{}", s.page, s.total_pages));
        }
        WidgetKind::WizardSteps(s) => {
            role = Role::ProgressIndicator;
            numeric_value = Some(s.active_step as f64);
        }
        WidgetKind::VirtualGrid(_) => role = Role::Grid,
        WidgetKind::CurveEditor(_) => role = Role::Canvas,
        WidgetKind::Sparkline(_) => role = Role::Image,
        WidgetKind::NodeGraph(_) => role = Role::Canvas,
        WidgetKind::HistoryList(_) => role = Role::ListBox,
        WidgetKind::Segmented => role = Role::TabList,
        WidgetKind::Button(b) => {
            role = Role::Button;
            label = Some(b.label.clone());
            actions |= ACT_CLICK;
        }
        WidgetKind::IconButton { icon } => {
            role = Role::Button;
            label = node.style.tooltip.clone().or_else(|| Some(icon.clone()));
            actions |= ACT_CLICK;
        }
        WidgetKind::SplitButton(b) => {
            role = Role::Button;
            label = Some(b.label.clone());
            actions |= ACT_CLICK;
        }
        WidgetKind::Text { content } => {
            role = Role::Label;
            label = Some(content.clone());
        }
        WidgetKind::Badge { content, .. } => {
            role = Role::Label;
            label = Some(content.clone());
        }
        WidgetKind::Kbd { keys } => {
            role = Role::Label;
            label = Some(keys.clone());
        }
        WidgetKind::Toggle { label: lbl, checked } => {
            role = Role::Switch;
            label = lbl.clone();
            toggled = Some(if *checked {
                Toggled::True
            } else {
                Toggled::False
            });
            actions |= ACT_CLICK;
        }
        WidgetKind::Checkbox { label: lbl, checked } => {
            role = Role::CheckBox;
            label = lbl.clone();
            toggled = Some(if *checked {
                Toggled::True
            } else {
                Toggled::False
            });
            actions |= ACT_CLICK;
        }
        WidgetKind::Radio {
            label: lbl,
            selected: is_sel,
        } => {
            role = Role::RadioButton;
            label = lbl.clone();
            toggled = Some(if *is_sel {
                Toggled::True
            } else {
                Toggled::False
            });
            selected = *is_sel;
            actions |= ACT_CLICK;
        }
        WidgetKind::SwitchRow(s) => {
            role = Role::Switch;
            label = Some(s.title.clone());
            toggled = Some(if s.checked {
                Toggled::True
            } else {
                Toggled::False
            });
            actions |= ACT_CLICK;
        }
        WidgetKind::ActionRow(s) => {
            role = Role::Button;
            label = Some(s.title.clone());
            actions |= ACT_CLICK;
        }
        WidgetKind::Slider(s) => {
            role = Role::Slider;
            label = s.label.clone();
            numeric_value = Some(s.value as f64);
            value = s.value_text.clone();
            actions |= ACT_INCREMENT | ACT_DECREMENT | ACT_SET_VALUE;
        }
        WidgetKind::Progress(s) => {
            role = Role::ProgressIndicator;
            label = s.label.clone();
            numeric_value = Some(s.value as f64);
            value = s.value_text.clone();
        }
        WidgetKind::RingProgress { value: v, .. } => {
            role = Role::ProgressIndicator;
            numeric_value = Some(*v as f64);
        }
        WidgetKind::Stepper(s) => {
            role = Role::SpinButton;
            label = s.label.clone();
            numeric_value = Some(s.value as f64);
            actions |= ACT_INCREMENT | ACT_DECREMENT | ACT_SET_VALUE;
        }
        WidgetKind::TextInput(s) => {
            role = Role::TextInput;
            label = if !s.placeholder.is_empty() {
                Some(s.placeholder.clone())
            } else {
                None
            };
            value = Some(s.value.clone());
            actions |= ACT_SET_VALUE | ACT_CLICK;
        }
        WidgetKind::TextArea(s) => {
            role = Role::MultilineTextInput;
            label = if !s.placeholder.is_empty() {
                Some(s.placeholder.clone())
            } else {
                None
            };
            value = Some(s.value.clone());
            actions |= ACT_SET_VALUE | ACT_CLICK;
        }
        WidgetKind::CodeView(s) => {
            role = if s.editable {
                Role::MultilineTextInput
            } else {
                Role::Code
            };
            value = Some(s.value.clone());
            if s.editable {
                actions |= ACT_SET_VALUE | ACT_CLICK;
            }
        }
        WidgetKind::Select(s) => {
            role = Role::ComboBox;
            label = Some(s.placeholder.clone());
            value = Some(s.value.clone());
            expanded = Some(s.open);
            actions |= ACT_CLICK;
        }
        WidgetKind::Chip(s) => {
            role = Role::Button;
            label = Some(s.label.clone());
            actions |= ACT_CLICK;
        }
        WidgetKind::Callout(s) => {
            role = Role::Alert;
            label = Some(s.title.clone());
            value = s.description.clone();
        }
        WidgetKind::Dialog(s) => {
            role = Role::Dialog;
            label = s.title.clone();
            expanded = Some(s.open);
        }
        WidgetKind::Drawer(s) => {
            role = Role::Dialog;
            label = s.title.clone();
            expanded = Some(s.open);
        }
        WidgetKind::Popover { open, .. } => {
            role = Role::Dialog;
            expanded = Some(*open);
        }
        WidgetKind::ContextMenu(s) => {
            role = Role::Menu;
            expanded = Some(s.open);
        }
        WidgetKind::CommandPalette(s) => {
            role = Role::Dialog;
            label = Some(s.placeholder.clone());
            expanded = Some(s.open);
        }
        WidgetKind::TreeView(s) => {
            role = Role::Tree;
            value = Some(s.selected.clone());
        }
        WidgetKind::Table(_) => {
            role = Role::Table;
        }
        WidgetKind::Tabs(s) => {
            role = Role::TabList;
            value = Some(s.active_id.clone());
        }
        WidgetKind::MenuBar(s) => {
            role = Role::MenuBar;
            value = s.active.clone();
        }
        WidgetKind::NavRail(s) => {
            role = Role::Navigation;
            value = Some(s.active_id.clone());
        }
        WidgetKind::Accordion(s) => {
            role = Role::Button;
            label = Some(s.title.clone());
            expanded = Some(s.expanded);
            actions |= ACT_CLICK;
        }
        WidgetKind::PropertyGrid(s) => {
            role = Role::Group;
            label = Some(s.title.clone());
            expanded = Some(s.expanded);
        }
        WidgetKind::Toast(s) => {
            role = Role::Alert;
            label = Some(s.message.clone());
        }
        WidgetKind::Toolbar(s) => {
            role = Role::Toolbar;
            value = Some(s.active_id.clone());
        }
        WidgetKind::EmptyState(s) => {
            role = Role::Region;
            label = Some(s.title.clone());
        }
        WidgetKind::Avatar(s) => {
            role = Role::Image;
            label = Some(s.initials.clone());
        }
        WidgetKind::Spinner { label: lbl, .. } => {
            role = Role::ProgressIndicator;
            label = lbl.clone();
        }
        _ => {}
    }

    if label.is_none() {
        label = node.style.tooltip.clone();
    }

    let x0 = (node.rect.x as f64 * scale).round();
    let y0 = (node.rect.y as f64 * scale).round();
    let x1 = ((node.rect.x + node.rect.width) as f64 * scale).round();
    let y1 = ((node.rect.y + node.rect.height) as f64 * scale).round();

    let children: Vec<A11yNodeId> = tree
        .visual_children(node.id)
        .into_iter()
        .map(to_a11y_id)
        .collect();

    let mut a11y = A11yNode::new(role);
    if let Some(ref lbl) = label {
        a11y.set_label(lbl.clone());
    }
    if let Some(ref val) = value {
        a11y.set_value(val.clone());
    }
    if let Some(nv) = numeric_value {
        a11y.set_numeric_value(nv);
    }
    if let Some(t) = toggled {
        a11y.set_toggled(t);
    }
    if let Some(exp) = expanded {
        a11y.set_expanded(exp);
    }
    if node.style.disabled {
        a11y.set_disabled();
    }
    if selected {
        a11y.set_selected(true);
    }
    a11y.set_bounds(A11yRect { x0, y0, x1, y1 });
    a11y.set_children(children.clone());

    if actions & ACT_CLICK != 0 {
        a11y.add_action(Action::Click);
    }
    if actions & ACT_FOCUS != 0 {
        a11y.add_action(Action::Focus);
    }
    if actions & ACT_SET_VALUE != 0 {
        a11y.add_action(Action::SetValue);
    }
    if actions & ACT_INCREMENT != 0 {
        a11y.add_action(Action::Increment);
    }
    if actions & ACT_DECREMENT != 0 {
        a11y.add_action(Action::Decrement);
    }

    let snap = NodeSnapshot {
        role,
        label,
        value,
        numeric_value,
        toggled,
        expanded,
        disabled: node.style.disabled,
        selected,
        bounds: (x0 as i64, y0 as i64, x1 as i64, y1 as i64),
        children,
        actions,
    };

    (a11y, snap)
}

/// Retained diffing bridge that projects `UiTree` into AccessKit `TreeUpdate`s.
#[derive(Debug, Default)]
pub struct A11yBridge {
    last_nodes: HashMap<A11yNodeId, NodeSnapshot>,
    last_focus: Option<A11yNodeId>,
    last_root: Option<A11yNodeId>,
    initialized: bool,
}

impl A11yBridge {
    pub fn new() -> Self {
        Self::default()
    }

    fn collect_visual_nodes(
        &self,
        tree: &UiTree,
        id: NodeId,
        scale: f64,
        out: &mut Vec<(A11yNodeId, A11yNode, NodeSnapshot)>,
    ) {
        let Some(node) = tree.get(id) else {
            return;
        };
        if node.is_transparent_container() {
            for &c in &node.children {
                self.collect_visual_nodes(tree, c, scale, out);
            }
            return;
        }
        let aid = to_a11y_id(id);
        let (a11y, snap) = project_node(node, tree, scale);
        out.push((aid, a11y, snap));
        for cid in tree.visual_children(id) {
            self.collect_visual_nodes(tree, cid, scale, out);
        }
    }

    /// Builds a full initial `TreeUpdate` representing the entire `UiTree`.
    pub fn build_initial_update(
        &mut self,
        tree: &UiTree,
        focused: Option<NodeId>,
        scale: f64,
    ) -> TreeUpdate {
        let root_id = tree.root;
        let root_aid = root_id.map(to_a11y_id);
        let mut nodes = Vec::new();
        let mut next_snaps = HashMap::new();

        if let Some(rid) = root_id {
            let mut collected = Vec::new();
            self.collect_visual_nodes(tree, rid, scale, &mut collected);
            for (aid, a11y, snap) in collected {
                next_snaps.insert(aid, snap);
                nodes.push((aid, a11y));
            }
        }

        let effective_root = root_aid.unwrap_or(A11yNodeId(0));
        if nodes.is_empty() {
            nodes.push((effective_root, A11yNode::new(Role::Window)));
        }

        let focus_aid = focused
            .filter(|id| tree.get(*id).is_some())
            .map(to_a11y_id)
            .filter(|aid| next_snaps.contains_key(aid))
            .unwrap_or(effective_root);

        self.last_nodes = next_snaps;
        self.last_focus = Some(focus_aid);
        self.last_root = Some(effective_root);
        self.initialized = true;

        TreeUpdate {
            nodes,
            tree: Some(Tree::new(effective_root)),
            focus: focus_aid,
        }
    }

    /// Builds an incremental `TreeUpdate` containing only added/changed nodes.
    /// Returns `None` when the tree and focus state are unchanged since the last sync.
    pub fn build_incremental_update(
        &mut self,
        tree: &UiTree,
        focused: Option<NodeId>,
        scale: f64,
    ) -> Option<TreeUpdate> {
        if !self.initialized {
            return Some(self.build_initial_update(tree, focused, scale));
        }

        let root_id = tree.root?;
        let root_aid = to_a11y_id(root_id);

        let mut collected = Vec::new();
        self.collect_visual_nodes(tree, root_id, scale, &mut collected);

        let mut next_snaps = HashMap::with_capacity(collected.len());
        let mut changed_nodes = Vec::new();
        for (aid, a11y, snap) in collected {
            let changed = self.last_nodes.get(&aid) != Some(&snap);
            if changed {
                changed_nodes.push((aid, a11y));
            }
            next_snaps.insert(aid, snap);
        }

        let removed_any = self.last_nodes.len() != next_snaps.len()
            || self.last_nodes.keys().any(|k| !next_snaps.contains_key(k));

        let focus_aid = focused
            .filter(|id| tree.get(*id).is_some())
            .map(to_a11y_id)
            .filter(|aid| next_snaps.contains_key(aid))
            .unwrap_or(root_aid);

        let focus_changed = self.last_focus != Some(focus_aid);
        let root_changed = self.last_root != Some(root_aid);

        if changed_nodes.is_empty() && !removed_any && !focus_changed && !root_changed {
            return None;
        }

        self.last_nodes = next_snaps;
        self.last_focus = Some(focus_aid);
        self.last_root = Some(root_aid);

        Some(TreeUpdate {
            nodes: changed_nodes,
            tree: if root_changed {
                Some(Tree::new(root_aid))
            } else {
                None
            },
            focus: focus_aid,
        })
    }
}
