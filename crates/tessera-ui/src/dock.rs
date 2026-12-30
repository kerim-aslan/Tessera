//! Reusable docking layout primitive (`DockSpace`) with tabbable panel groups,
//! drag-to-split preview overlays (`Left`/`Right`/`Top`/`Bottom`/`Center`),
//! split divider resizing, tab reordering across splits, and automatic empty leaf collapse.

use std::collections::HashMap;

use tessera_anim::{Spring, SpringConfig};
use tessera_core::{Border, Color, Point, Rect};
use tessera_render::{FontKind, Painter};
use tessera_theme::Theme;

use crate::icons::draw_named_icon;

pub const DOCK_TAB_BAR_H: f32 = 30.0;
pub const DOCK_DIVIDER_THICKNESS: f32 = 5.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockDirection {
    /// Side-by-side (left | right).
    Horizontal,
    /// Stacked (top / bottom).
    Vertical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockDropZone {
    Left,
    Right,
    Top,
    Bottom,
    Center,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DockTab {
    pub id: String,
    pub title: String,
    pub closable: bool,
}

impl DockTab {
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            closable: true,
        }
    }

    pub fn pinned(mut self) -> Self {
        self.closable = false;
        self
    }
}

#[derive(Debug, Clone)]
pub enum DockNode {
    Leaf {
        id: usize,
        tabs: Vec<DockTab>,
        active: usize,
    },
    Split {
        id: usize,
        direction: DockDirection,
        ratio: f32,
        first: Box<DockNode>,
        second: Box<DockNode>,
    },
}

#[derive(Debug, Clone)]
pub struct DockSpaceState {
    pub root: Option<DockNode>,
    pub next_id: usize,
    /// Active dragged tab: `(source_leaf_id, tab_id)`.
    pub dragging_tab: Option<(usize, String)>,
    /// Live drop preview overlay: `(target_leaf_id, zone)`.
    pub hover_preview: Option<(usize, DockDropZone)>,
    /// Active dragged split divider `split_id`.
    pub dragging_divider: Option<usize>,
    /// When `false`, suppresses the centered placeholder title text inside leaf content areas.
    pub show_placeholder: bool,
}

impl Default for DockSpaceState {
    fn default() -> Self {
        Self {
            root: Some(DockNode::Leaf {
                id: 1,
                tabs: Vec::new(),
                active: 0,
            }),
            next_id: 2,
            dragging_tab: None,
            hover_preview: None,
            dragging_divider: None,
            show_placeholder: true,
        }
    }
}

impl DockSpaceState {
    pub fn new(tabs: Vec<DockTab>) -> Self {
        Self {
            root: Some(DockNode::Leaf {
                id: 1,
                tabs,
                active: 0,
            }),
            next_id: 2,
            dragging_tab: None,
            hover_preview: None,
            dragging_divider: None,
            show_placeholder: true,
        }
    }

    pub fn with_root(root: DockNode, next_id: usize) -> Self {
        Self {
            root: Some(root),
            next_id,
            dragging_tab: None,
            hover_preview: None,
            dragging_divider: None,
            show_placeholder: true,
        }
    }

    /// Builder: toggles the centered ghost title placeholder inside leaf panels.
    pub fn with_placeholder(mut self, show: bool) -> Self {
        self.show_placeholder = show;
        self
    }

    pub fn alloc_id(&mut self) -> usize {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn active_tab_id(&self) -> Option<&str> {
        let leaf = self.root.as_ref()?;
        first_active_tab(leaf)
    }

    pub fn leaf_count(&self) -> usize {
        self.root.as_ref().map(count_leaves).unwrap_or(0)
    }

    pub fn tab_count(&self) -> usize {
        self.root.as_ref().map(count_tabs).unwrap_or(0)
    }
}

fn first_active_tab(node: &DockNode) -> Option<&str> {
    match node {
        DockNode::Leaf { tabs, active, .. } => tabs
            .get(*active)
            .or_else(|| tabs.first())
            .map(|t| t.id.as_str()),
        DockNode::Split { first, second, .. } => {
            first_active_tab(first).or_else(|| first_active_tab(second))
        }
    }
}

fn count_leaves(node: &DockNode) -> usize {
    match node {
        DockNode::Leaf { .. } => 1,
        DockNode::Split { first, second, .. } => count_leaves(first) + count_leaves(second),
    }
}

fn count_tabs(node: &DockNode) -> usize {
    match node {
        DockNode::Leaf { tabs, .. } => tabs.len(),
        DockNode::Split { first, second, .. } => count_tabs(first) + count_tabs(second),
    }
}

#[derive(Debug, Clone)]
pub struct DockLeafRect {
    pub node_id: usize,
    pub rect: Rect,
    pub tab_bar_rect: Rect,
    pub content_rect: Rect,
    /// `(tab_id, tab_rect, optional_close_rect)`.
    pub tab_rects: Vec<(String, Rect, Option<Rect>)>,
}

#[derive(Debug, Clone, Copy)]
pub struct DockDividerRect {
    pub split_id: usize,
    pub direction: DockDirection,
    pub rect: Rect,
    pub parent_rect: Rect,
}

#[derive(Debug, Clone, Default)]
pub struct DockLayout {
    pub leaves: Vec<DockLeafRect>,
    pub dividers: Vec<DockDividerRect>,
}

/// Pure layout function computing all leaf panels, tab rects, and split dividers.
pub fn layout_dock_tree(node: &DockNode, rect: Rect) -> DockLayout {
    let mut out = DockLayout::default();
    layout_dock_rec(node, rect, &mut out);
    out
}

fn layout_dock_rec(node: &DockNode, rect: Rect, out: &mut DockLayout) {
    match node {
        DockNode::Leaf { id, tabs, .. } => {
            let tab_bar_rect = Rect::new(rect.x, rect.y, rect.width, DOCK_TAB_BAR_H.min(rect.height));
            let content_rect = Rect::new(
                rect.x,
                rect.y + tab_bar_rect.height,
                rect.width,
                (rect.height - tab_bar_rect.height).max(0.0),
            );
            let mut tab_rects = Vec::with_capacity(tabs.len());
            let mut x = tab_bar_rect.x + 4.0;
            let max_tab_w = if tabs.is_empty() {
                120.0
            } else {
                ((tab_bar_rect.width - 8.0) / tabs.len() as f32).clamp(64.0, 168.0)
            };
            for tab in tabs {
                let w = ((tab.title.chars().count() as f32 * 7.2) + if tab.closable { 34.0 } else { 20.0 })
                    .clamp(56.0, max_tab_w);
                let tr = Rect::new(x, tab_bar_rect.y + 3.0, w, (tab_bar_rect.height - 3.0).max(16.0));
                let close_r = tab.closable.then(|| {
                    Rect::new(tr.right() - 20.0, tr.center().y - 8.0, 16.0, 16.0)
                });
                tab_rects.push((tab.id.clone(), tr, close_r));
                x += w + 2.0;
            }
            out.leaves.push(DockLeafRect {
                node_id: *id,
                rect,
                tab_bar_rect,
                content_rect,
                tab_rects,
            });
        }
        DockNode::Split {
            id,
            direction,
            ratio,
            first,
            second,
        } => {
            let r = ratio.clamp(0.12, 0.88);
            match direction {
                DockDirection::Horizontal => {
                    let usable = (rect.width - DOCK_DIVIDER_THICKNESS).max(1.0);
                    let w1 = (usable * r).round();
                    let w2 = (usable - w1).max(0.0);
                    let r1 = Rect::new(rect.x, rect.y, w1, rect.height);
                    let div = Rect::new(rect.x + w1, rect.y, DOCK_DIVIDER_THICKNESS, rect.height);
                    let r2 = Rect::new(div.right(), rect.y, w2, rect.height);
                    out.dividers.push(DockDividerRect {
                        split_id: *id,
                        direction: *direction,
                        rect: div,
                        parent_rect: rect,
                    });
                    layout_dock_rec(first, r1, out);
                    layout_dock_rec(second, r2, out);
                }
                DockDirection::Vertical => {
                    let usable = (rect.height - DOCK_DIVIDER_THICKNESS).max(1.0);
                    let h1 = (usable * r).round();
                    let h2 = (usable - h1).max(0.0);
                    let r1 = Rect::new(rect.x, rect.y, rect.width, h1);
                    let div = Rect::new(rect.x, rect.y + h1, rect.width, DOCK_DIVIDER_THICKNESS);
                    let r2 = Rect::new(rect.x, div.bottom(), rect.width, h2);
                    out.dividers.push(DockDividerRect {
                        split_id: *id,
                        direction: *direction,
                        rect: div,
                        parent_rect: rect,
                    });
                    layout_dock_rec(first, r1, out);
                    layout_dock_rec(second, r2, out);
                }
            }
        }
    }
}

/// Classifies a pointer coordinate inside a leaf panel into one of the 5 drop zones.
pub fn hit_test_dock_drop_zone(leaf_rect: Rect, pos: Point) -> Option<DockDropZone> {
    if !leaf_rect.contains(pos) || leaf_rect.width <= 1.0 || leaf_rect.height <= 1.0 {
        return None;
    }
    let nx = (pos.x - leaf_rect.x) / leaf_rect.width;
    let ny = (pos.y - leaf_rect.y) / leaf_rect.height;
    if nx < 0.25 {
        Some(DockDropZone::Left)
    } else if nx > 0.75 {
        Some(DockDropZone::Right)
    } else if ny < 0.25 {
        Some(DockDropZone::Top)
    } else if ny > 0.75 {
        Some(DockDropZone::Bottom)
    } else {
        Some(DockDropZone::Center)
    }
}

/// Computes the translucent blue preview overlay rectangle for a target leaf and drop zone.
pub fn preview_rect_for_zone(leaf_rect: Rect, zone: DockDropZone) -> Rect {
    match zone {
        DockDropZone::Left => Rect::new(leaf_rect.x, leaf_rect.y, leaf_rect.width * 0.5, leaf_rect.height),
        DockDropZone::Right => Rect::new(
            leaf_rect.x + leaf_rect.width * 0.5,
            leaf_rect.y,
            leaf_rect.width * 0.5,
            leaf_rect.height,
        ),
        DockDropZone::Top => Rect::new(leaf_rect.x, leaf_rect.y, leaf_rect.width, leaf_rect.height * 0.5),
        DockDropZone::Bottom => Rect::new(
            leaf_rect.x,
            leaf_rect.y + leaf_rect.height * 0.5,
            leaf_rect.width,
            leaf_rect.height * 0.5,
        ),
        DockDropZone::Center => leaf_rect.inset(4.0),
    }
}

/// Result of hit-testing a `DockLayout` tab bar, close button, or split divider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DockTabHit {
    Tab { leaf_id: usize, tab_id: String },
    Close { leaf_id: usize, tab_id: String },
    Divider { split_id: usize },
}

/// Hit-tests tabs, close buttons, and split dividers inside a computed [`DockLayout`].
pub fn dock_tab_hit_test(layout: &DockLayout, pos: Point) -> Option<DockTabHit> {
    for div in &layout.dividers {
        if div.rect.inflate(2.0).contains(pos) {
            return Some(DockTabHit::Divider {
                split_id: div.split_id,
            });
        }
    }
    for leaf in &layout.leaves {
        for (tab_id, tab_rect, close_rect) in &leaf.tab_rects {
            if let Some(cr) = close_rect {
                if cr.contains(pos) {
                    return Some(DockTabHit::Close {
                        leaf_id: leaf.node_id,
                        tab_id: tab_id.clone(),
                    });
                }
            }
            if tab_rect.contains(pos) {
                return Some(DockTabHit::Tab {
                    leaf_id: leaf.node_id,
                    tab_id: tab_id.clone(),
                });
            }
        }
    }
    None
}

/// High-level drag lifecycle event for moving tabs across dock panels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DockDragEvent {
    Begin(Point),
    Move(Point),
    Drop(Point),
    Cancel,
}

/// Handles tab selection, drag-to-split preview updates, and cross-panel tab drops.
///
/// Returns `true` if `state` was mutated (selection changed, preview updated, or tab moved).
pub fn dock_drag_tab(
    state: &mut DockSpaceState,
    layout: &DockLayout,
    event: DockDragEvent,
) -> bool {
    match event {
        DockDragEvent::Begin(pos) => match dock_tab_hit_test(layout, pos) {
            Some(DockTabHit::Tab { leaf_id, tab_id }) => {
                let selected = select_tab(state, leaf_id, &tab_id);
                state.dragging_tab = Some((leaf_id, tab_id));
                state.hover_preview = None;
                selected || true
            }
            Some(DockTabHit::Divider { split_id }) => {
                state.dragging_divider = Some(split_id);
                true
            }
            _ => false,
        },
        DockDragEvent::Move(pos) => {
            if let Some(split_id) = state.dragging_divider {
                if let Some(div) = layout.dividers.iter().find(|d| d.split_id == split_id) {
                    let ratio = match div.direction {
                        DockDirection::Horizontal => {
                            (pos.x - div.parent_rect.x) / div.parent_rect.width.max(1.0)
                        }
                        DockDirection::Vertical => {
                            (pos.y - div.parent_rect.y) / div.parent_rect.height.max(1.0)
                        }
                    };
                    return set_split_ratio(state, split_id, ratio);
                }
                return false;
            }
            if state.dragging_tab.is_none() {
                return false;
            }
            let next_preview = layout.leaves.iter().find_map(|leaf| {
                hit_test_dock_drop_zone(leaf.rect, pos).map(|zone| (leaf.node_id, zone))
            });
            if state.hover_preview != next_preview {
                state.hover_preview = next_preview;
                true
            } else {
                false
            }
        }
        DockDragEvent::Drop(pos) => {
            let mut changed = false;
            if state.dragging_divider.take().is_some() {
                changed = true;
            }
            if let Some((src_leaf, tab_id)) = state.dragging_tab.take() {
                let target = state.hover_preview.take().or_else(|| {
                    layout.leaves.iter().find_map(|leaf| {
                        hit_test_dock_drop_zone(leaf.rect, pos).map(|zone| (leaf.node_id, zone))
                    })
                });
                if let Some((dst_leaf, zone)) = target {
                    changed |= move_tab_to_zone(state, src_leaf, &tab_id, dst_leaf, zone);
                } else {
                    changed = true;
                }
            } else {
                state.hover_preview = None;
            }
            changed
        }
        DockDragEvent::Cancel => {
            let had = state.dragging_tab.take().is_some()
                || state.hover_preview.take().is_some()
                || state.dragging_divider.take().is_some();
            had
        }
    }
}

/// Sets the active tab index inside a specific leaf.
pub fn select_tab(state: &mut DockSpaceState, leaf_id: usize, tab_id: &str) -> bool {
    let Some(root) = state.root.as_mut() else {
        return false;
    };
    select_tab_rec(root, leaf_id, tab_id)
}

fn select_tab_rec(node: &mut DockNode, leaf_id: usize, tab_id: &str) -> bool {
    match node {
        DockNode::Leaf { id, tabs, active } if *id == leaf_id => {
            if let Some(idx) = tabs.iter().position(|t| t.id == tab_id) {
                *active = idx;
                return true;
            }
            false
        }
        DockNode::Split { first, second, .. } => {
            select_tab_rec(first, leaf_id, tab_id) || select_tab_rec(second, leaf_id, tab_id)
        }
        _ => false,
    }
}

/// Updates the split ratio for `split_id`.
pub fn set_split_ratio(state: &mut DockSpaceState, split_id: usize, ratio: f32) -> bool {
    let Some(root) = state.root.as_mut() else {
        return false;
    };
    set_ratio_rec(root, split_id, ratio.clamp(0.12, 0.88))
}

fn set_ratio_rec(node: &mut DockNode, split_id: usize, ratio: f32) -> bool {
    match node {
        DockNode::Split {
            id,
            ratio: r,
            first,
            second,
            ..
        } => {
            if *id == split_id {
                *r = ratio;
                return true;
            }
            set_ratio_rec(first, split_id, ratio) || set_ratio_rec(second, split_id, ratio)
        }
        _ => false,
    }
}

/// Removes a tab from the tree and collapses any resulting empty leaf splits.
pub fn close_tab(state: &mut DockSpaceState, leaf_id: usize, tab_id: &str) -> Option<DockTab> {
    let root = state.root.take()?;
    let (next_root, removed) = remove_tab_and_collapse(root, leaf_id, tab_id);
    state.root = next_root;
    removed
}

fn remove_tab_and_collapse(
    node: DockNode,
    leaf_id: usize,
    tab_id: &str,
) -> (Option<DockNode>, Option<DockTab>) {
    match node {
        DockNode::Leaf {
            id,
            mut tabs,
            mut active,
        } => {
            if id == leaf_id {
                if let Some(pos) = tabs.iter().position(|t| t.id == tab_id) {
                    let removed = tabs.remove(pos);
                    if tabs.is_empty() {
                        return (None, Some(removed));
                    }
                    if active >= tabs.len() {
                        active = tabs.len() - 1;
                    }
                    return (
                        Some(DockNode::Leaf { id, tabs, active }),
                        Some(removed),
                    );
                }
            }
            (Some(DockNode::Leaf { id, tabs, active }), None)
        }
        DockNode::Split {
            id,
            direction,
            ratio,
            first,
            second,
        } => {
            let (f_next, rem_f) = remove_tab_and_collapse(*first, leaf_id, tab_id);
            if rem_f.is_some() {
                return match f_next {
                    Some(f) => (
                        Some(DockNode::Split {
                            id,
                            direction,
                            ratio,
                            first: Box::new(f),
                            second,
                        }),
                        rem_f,
                    ),
                    None => (Some(*second), rem_f),
                };
            }
            let (s_next, rem_s) = remove_tab_and_collapse(*second, leaf_id, tab_id);
            if rem_s.is_some() {
                return match s_next {
                    Some(s) => (
                        Some(DockNode::Split {
                            id,
                            direction,
                            ratio,
                            first: Box::new(f_next.unwrap()),
                            second: Box::new(s),
                        }),
                        rem_s,
                    ),
                    None => (f_next, rem_s),
                };
            }
            (
                Some(DockNode::Split {
                    id,
                    direction,
                    ratio,
                    first: Box::new(f_next.unwrap()),
                    second: Box::new(s_next.unwrap()),
                }),
                None,
            )
        }
    }
}

/// Moves `tab_id` from `source_leaf_id` into `target_leaf_id` at `zone`,
/// splitting the target leaf when `zone != Center` and collapsing empty source leaves.
pub fn move_tab_to_zone(
    state: &mut DockSpaceState,
    source_leaf_id: usize,
    tab_id: &str,
    target_leaf_id: usize,
    zone: DockDropZone,
) -> bool {
    if source_leaf_id == target_leaf_id && zone == DockDropZone::Center {
        return false;
    }
    // Don't split a single-tab leaf with itself.
    if source_leaf_id == target_leaf_id && leaf_tab_count(state.root.as_ref(), source_leaf_id) <= 1 {
        return false;
    }
    let Some(tab) = close_tab(state, source_leaf_id, tab_id) else {
        return false;
    };
    let new_leaf_id = state.alloc_id();
    let new_split_id = state.alloc_id();
    let Some(root) = state.root.take() else {
        state.root = Some(DockNode::Leaf {
            id: new_leaf_id,
            tabs: vec![tab],
            active: 0,
        });
        return true;
    };
    let (next_root, inserted) = insert_tab_at_zone(root, target_leaf_id, zone, tab, new_leaf_id, new_split_id);
    if inserted {
        state.root = Some(next_root);
        true
    } else {
        // Fallback: shouldn't happen if target_leaf_id was valid; keep tree intact
        state.root = Some(next_root);
        false
    }
}

fn leaf_tab_count(node: Option<&DockNode>, leaf_id: usize) -> usize {
    let Some(n) = node else {
        return 0;
    };
    match n {
        DockNode::Leaf { id, tabs, .. } if *id == leaf_id => tabs.len(),
        DockNode::Split { first, second, .. } => {
            leaf_tab_count(Some(first), leaf_id).max(leaf_tab_count(Some(second), leaf_id))
        }
        _ => 0,
    }
}

fn insert_tab_at_zone(
    node: DockNode,
    target_leaf_id: usize,
    zone: DockDropZone,
    tab: DockTab,
    new_leaf_id: usize,
    new_split_id: usize,
) -> (DockNode, bool) {
    match node {
        DockNode::Leaf {
            id,
            mut tabs,
            active,
        } if id == target_leaf_id => {
            if zone == DockDropZone::Center {
                tabs.push(tab);
                let new_active = tabs.len() - 1;
                return (
                    DockNode::Leaf {
                        id,
                        tabs,
                        active: new_active,
                    },
                    true,
                );
            }
            let existing = DockNode::Leaf { id, tabs, active };
            let incoming = DockNode::Leaf {
                id: new_leaf_id,
                tabs: vec![tab],
                active: 0,
            };
            let (direction, first, second) = match zone {
                DockDropZone::Left => (DockDirection::Horizontal, incoming, existing),
                DockDropZone::Right => (DockDirection::Horizontal, existing, incoming),
                DockDropZone::Top => (DockDirection::Vertical, incoming, existing),
                DockDropZone::Bottom => (DockDirection::Vertical, existing, incoming),
                DockDropZone::Center => unreachable!(),
            };
            (
                DockNode::Split {
                    id: new_split_id,
                    direction,
                    ratio: 0.5,
                    first: Box::new(first),
                    second: Box::new(second),
                },
                true,
            )
        }
        DockNode::Split {
            id,
            direction,
            ratio,
            first,
            second,
        } => {
            let (f, done_f) =
                insert_tab_at_zone(*first, target_leaf_id, zone, tab.clone(), new_leaf_id, new_split_id);
            if done_f {
                return (
                    DockNode::Split {
                        id,
                        direction,
                        ratio,
                        first: Box::new(f),
                        second,
                    },
                    true,
                );
            }
            let (s, done_s) =
                insert_tab_at_zone(*second, target_leaf_id, zone, tab, new_leaf_id, new_split_id);
            (
                DockNode::Split {
                    id,
                    direction,
                    ratio,
                    first: Box::new(f),
                    second: Box::new(s),
                },
                done_s,
            )
        }
        other => (other, false),
    }
}

/// Pure render function for `DockSpace` panels, tabs, split dividers, and live drag-to-split preview.
pub fn draw_dock_space(
    painter: &mut Painter<'_>,
    rect: Rect,
    state: &DockSpaceState,
    cursor: Point,
    theme: &Theme,
    alpha: f32,
) {
    let p = &theme.palette;
    painter
        .quad(rect)
        .fill(p.bg_base.mul_alpha(alpha))
        .border(1.0, p.border_subtle.mul_alpha(alpha))
        .radius(10.0)
        .draw();

    let Some(root) = state.root.as_ref() else {
        return;
    };
    let layout = layout_dock_tree(root, rect.inset(1.0));

    // Draw leaves & tab headers
    for leaf in &layout.leaves {
        let leaf_node = find_leaf_ref(root, leaf.node_id);
        let active_idx = match leaf_node {
            Some(DockNode::Leaf { active, .. }) => *active,
            _ => 0,
        };
        let active_title = match leaf_node {
            Some(DockNode::Leaf { tabs, active, .. }) => {
                tabs.get(*active).or_else(|| tabs.first()).map(|t| t.title.as_str())
            }
            _ => None,
        };

        // Tab bar background
        painter.fill_rounded(
            leaf.tab_bar_rect,
            tessera_core::CornerRadius::new(8.0, 8.0, 0.0, 0.0),
            p.bg_surface.mul_alpha(alpha),
        );
        painter.fill_rounded(
            Rect::new(
                leaf.tab_bar_rect.x,
                leaf.tab_bar_rect.bottom() - 1.0,
                leaf.tab_bar_rect.width,
                1.0,
            ),
            0.0,
            p.border_subtle.mul_alpha(alpha),
        );

        // Panel content surface
        painter.fill_rounded(leaf.content_rect, 0.0, p.bg_elevated.mul_alpha(alpha));
        if state.show_placeholder {
            if let Some(title) = active_title {
                painter.text_centered(
                    title,
                    leaf.content_rect,
                    12.5,
                    p.text_muted.mul_alpha(alpha),
                    FontKind::Regular,
                );
            }
        }

        // Tabs
        for (i, (tab_id, tr, close_r)) in leaf.tab_rects.iter().enumerate() {
            let is_active = i == active_idx;
            let is_hov = tr.contains(cursor);
            let title = match leaf_node {
                Some(DockNode::Leaf { tabs, .. }) => tabs
                    .iter()
                    .find(|t| t.id == *tab_id)
                    .map(|t| t.title.as_str())
                    .unwrap_or(tab_id.as_str()),
                _ => tab_id.as_str(),
            };
            if is_active {
                painter
                    .quad(*tr)
                    .fill(p.bg_elevated.mul_alpha(alpha))
                    .border(1.0, p.border_subtle.mul_alpha(alpha))
                    .radius(tessera_core::CornerRadius::new(6.0, 6.0, 0.0, 0.0))
                    .draw();
                painter.fill_rounded(
                    Rect::new(tr.x + 6.0, tr.y, (tr.width - 12.0).max(4.0), 2.0),
                    1.0,
                    p.accent.mul_alpha(alpha),
                );
            } else if is_hov {
                painter.fill_rounded(
                    *tr,
                    tessera_core::CornerRadius::new(6.0, 6.0, 0.0, 0.0),
                    p.bg_hover.with_alpha(0.65 * alpha),
                );
            }
            let text_w = (tr.width - if close_r.is_some() { 26.0 } else { 14.0 }).max(12.0);
            painter.text_left_center(
                title,
                Rect::new(tr.x + 8.0, tr.y, text_w, tr.height),
                11.4,
                (if is_active {
                    p.text_primary
                } else {
                    p.text_secondary
                })
                .mul_alpha(alpha),
                if is_active {
                    FontKind::Bold
                } else {
                    FontKind::Regular
                },
            );
            if let Some(cr) = close_r {
                draw_named_icon(
                    painter,
                    "x",
                    cr.center(),
                    (if cr.contains(cursor) {
                        p.danger
                    } else {
                        p.text_muted
                    })
                    .mul_alpha(alpha),
                );
            }
        }
    }

    // Draw split dividers
    for div in &layout.dividers {
        let is_hov = div.rect.inflate(2.0).contains(cursor)
            || state.dragging_divider == Some(div.split_id);
        let col = if is_hov {
            p.accent.with_alpha(0.75 * alpha)
        } else {
            p.border_subtle.mul_alpha(alpha)
        };
        painter.fill_rounded(div.rect, 0.0, col);
    }

    // Draw translucent drag-to-split preview overlay
    if let Some((target_leaf_id, zone)) = state.hover_preview {
        if let Some(leaf) = layout.leaves.iter().find(|l| l.node_id == target_leaf_id) {
            let pr = preview_rect_for_zone(leaf.rect, zone);
            painter.fill_rounded(pr, 6.0, p.accent.with_alpha(0.22 * alpha));
            painter.stroke_rounded(pr, 6.0, Border::new(2.0, p.accent.with_alpha(0.88 * alpha)));
        }
    }
    let _ = Color::TRANSPARENT;
}

fn find_leaf_ref(node: &DockNode, leaf_id: usize) -> Option<&DockNode> {
    match node {
        DockNode::Leaf { id, .. } if *id == leaf_id => Some(node),
        DockNode::Split { first, second, .. } => {
            find_leaf_ref(first, leaf_id).or_else(|| find_leaf_ref(second, leaf_id))
        }
        _ => None,
    }
}

// ============================================================================
// Spring Animation State (`DockAnimState`) & Multi-Window Tear-Off Support
// ============================================================================

/// Spring animation state for immediate-mode `draw_dock_space_animated`.
#[derive(Debug, Clone)]
pub struct DockAnimState {
    /// Per-leaf active tab horizontal indicator `(left_x, right_x)` springs.
    pub tab_spans: HashMap<usize, (Spring, Spring)>,
    /// Fade opacity spring for the translucent drop-zone preview overlay.
    pub preview_alpha: Spring,
}

impl Default for DockAnimState {
    fn default() -> Self {
        Self::new()
    }
}

impl DockAnimState {
    pub fn new() -> Self {
        Self {
            tab_spans: HashMap::new(),
            preview_alpha: Spring::new(0.0, SpringConfig::new(380.0, 30.0, 1.0)),
        }
    }

    /// Advances active tab indicator springs and drop preview opacity.
    /// Returns `true` while any spring is still moving.
    pub fn step(
        &mut self,
        root: &DockNode,
        rect: Rect,
        hover_preview: Option<(usize, DockDropZone)>,
        dt: f32,
    ) -> bool {
        let layout = layout_dock_tree(root, rect.inset(1.0));
        let mut moving = false;
        self.preview_alpha
            .set_target(if hover_preview.is_some() { 1.0 } else { 0.0 });
        moving |= self.preview_alpha.step(dt);

        let mut seen = Vec::with_capacity(layout.leaves.len());
        for leaf in &layout.leaves {
            seen.push(leaf.node_id);
            let active_idx = match find_leaf_ref(root, leaf.node_id) {
                Some(DockNode::Leaf { active, .. }) => *active,
                _ => 0,
            };
            let Some((_, tr, _)) = leaf.tab_rects.get(active_idx).or_else(|| leaf.tab_rects.first())
            else {
                continue;
            };
            let target_l = tr.x + 6.0;
            let target_r = (tr.right() - 6.0).max(target_l + 4.0);
            let entry = self.tab_spans.entry(leaf.node_id).or_insert_with(|| {
                (
                    Spring::new(target_l, SpringConfig::new(420.0, 28.0, 1.0)),
                    Spring::new(target_r, SpringConfig::new(340.0, 26.0, 1.0)),
                )
            });
            entry.0.set_target(target_l);
            entry.1.set_target(target_r);
            moving |= entry.0.step(dt);
            moving |= entry.1.step(dt);
        }
        self.tab_spans.retain(|id, _| seen.contains(id));
        moving
    }
}

/// Renders `DockSpace` with spring-sliding active tab underline indicators and
/// smooth translucent drag-to-split preview fading.
pub fn draw_dock_space_animated(
    painter: &mut Painter<'_>,
    rect: Rect,
    state: &DockSpaceState,
    anim: &DockAnimState,
    cursor: Point,
    theme: &Theme,
    alpha: f32,
) {
    let p = &theme.palette;
    painter
        .quad(rect)
        .fill(p.bg_base.mul_alpha(alpha))
        .border(1.0, p.border_subtle.mul_alpha(alpha))
        .radius(10.0)
        .draw();

    let Some(root) = state.root.as_ref() else {
        return;
    };
    let layout = layout_dock_tree(root, rect.inset(1.0));

    for leaf in &layout.leaves {
        let leaf_node = find_leaf_ref(root, leaf.node_id);
        let active_idx = match leaf_node {
            Some(DockNode::Leaf { active, .. }) => *active,
            _ => 0,
        };
        let active_title = match leaf_node {
            Some(DockNode::Leaf { tabs, active, .. }) => {
                tabs.get(*active).or_else(|| tabs.first()).map(|t| t.title.as_str())
            }
            _ => None,
        };

        painter.fill_rounded(
            leaf.tab_bar_rect,
            tessera_core::CornerRadius::new(8.0, 8.0, 0.0, 0.0),
            p.bg_surface.mul_alpha(alpha),
        );
        painter.fill_rounded(
            Rect::new(
                leaf.tab_bar_rect.x,
                leaf.tab_bar_rect.bottom() - 1.0,
                leaf.tab_bar_rect.width,
                1.0,
            ),
            0.0,
            p.border_subtle.mul_alpha(alpha),
        );

        painter.fill_rounded(leaf.content_rect, 0.0, p.bg_elevated.mul_alpha(alpha));
        if state.show_placeholder {
            if let Some(title) = active_title {
                painter.text_centered(
                    title,
                    leaf.content_rect,
                    12.5,
                    p.text_muted.mul_alpha(alpha),
                    FontKind::Regular,
                );
            }
        }

        for (i, (tab_id, tr, close_r)) in leaf.tab_rects.iter().enumerate() {
            let is_active = i == active_idx;
            let is_hov = tr.contains(cursor);
            let title = match leaf_node {
                Some(DockNode::Leaf { tabs, .. }) => tabs
                    .iter()
                    .find(|t| t.id == *tab_id)
                    .map(|t| t.title.as_str())
                    .unwrap_or(tab_id.as_str()),
                _ => tab_id.as_str(),
            };
            if is_active {
                painter
                    .quad(*tr)
                    .fill(p.bg_elevated.mul_alpha(alpha))
                    .border(1.0, p.border_subtle.mul_alpha(alpha))
                    .radius(tessera_core::CornerRadius::new(6.0, 6.0, 0.0, 0.0))
                    .draw();
            } else if is_hov {
                painter.fill_rounded(
                    *tr,
                    tessera_core::CornerRadius::new(6.0, 6.0, 0.0, 0.0),
                    p.bg_hover.with_alpha(0.65 * alpha),
                );
            }
            let text_w = (tr.width - if close_r.is_some() { 26.0 } else { 14.0 }).max(12.0);
            painter.text_left_center(
                title,
                Rect::new(tr.x + 8.0, tr.y, text_w, tr.height),
                11.4,
                (if is_active {
                    p.text_primary
                } else {
                    p.text_secondary
                })
                .mul_alpha(alpha),
                if is_active {
                    FontKind::Bold
                } else {
                    FontKind::Regular
                },
            );
            if let Some(cr) = close_r {
                draw_named_icon(
                    painter,
                    "x",
                    cr.center(),
                    (if cr.contains(cursor) {
                        p.danger
                    } else {
                        p.text_muted
                    })
                    .mul_alpha(alpha),
                );
            }
        }

        // Spring-animated sliding active tab underline bar
        if let Some((ls, rs)) = anim.tab_spans.get(&leaf.node_id) {
            let x0 = ls.value;
            let w = (rs.value - x0).max(6.0);
            painter.fill_rounded(
                Rect::new(x0, leaf.tab_bar_rect.y + 2.0, w, 2.5),
                1.25,
                p.accent.mul_alpha(alpha),
            );
        } else if let Some((_, tr, _)) = leaf.tab_rects.get(active_idx) {
            painter.fill_rounded(
                Rect::new(tr.x + 6.0, tr.y + 2.0, (tr.width - 12.0).max(4.0), 2.5),
                1.25,
                p.accent.mul_alpha(alpha),
            );
        }
    }

    for div in &layout.dividers {
        let is_hov = div.rect.inflate(2.0).contains(cursor)
            || state.dragging_divider == Some(div.split_id);
        let col = if is_hov {
            p.accent.with_alpha(0.75 * alpha)
        } else {
            p.border_subtle.mul_alpha(alpha)
        };
        painter.fill_rounded(div.rect, 0.0, col);
    }

    let preview_a = anim.preview_alpha.value.clamp(0.0, 1.0);
    if preview_a > 0.01 {
        if let Some((target_leaf_id, zone)) = state.hover_preview {
            if let Some(leaf) = layout.leaves.iter().find(|l| l.node_id == target_leaf_id) {
                let pr = preview_rect_for_zone(leaf.rect, zone);
                painter.fill_rounded(pr, 6.0, p.accent.with_alpha(0.22 * preview_a * alpha));
                painter.stroke_rounded(
                    pr,
                    6.0,
                    Border::new(2.0, p.accent.with_alpha(0.88 * preview_a * alpha)),
                );
            }
        }
    }
}

/// Outcome of dragging a dock tab with multi-window tear-off enabled.
#[derive(Debug, Clone, PartialEq)]
pub enum DockDragOutcome {
    None,
    Handled,
    /// The tab was dropped outside the dock rect (> 24px margin) and detached
    /// so the host app can float it into a secondary OS window.
    TearOff { tab: DockTab, position: Point },
}

fn take_tab_rec(
    node: DockNode,
    source_leaf: usize,
    tab_id: &str,
) -> (Option<DockNode>, Option<DockTab>) {
    match node {
        DockNode::Leaf {
            id,
            mut tabs,
            mut active,
        } if id == source_leaf => {
            if let Some(pos) = tabs.iter().position(|t| t.id == tab_id) {
                let removed = tabs.remove(pos);
                if tabs.is_empty() {
                    return (None, Some(removed));
                }
                if active >= tabs.len() {
                    active = tabs.len() - 1;
                }
                (Some(DockNode::Leaf { id, tabs, active }), Some(removed))
            } else {
                (Some(DockNode::Leaf { id, tabs, active }), None)
            }
        }
        DockNode::Split {
            id,
            direction,
            ratio,
            first,
            second,
        } => {
            let (f, found_f) = take_tab_rec(*first, source_leaf, tab_id);
            if found_f.is_some() {
                let next = match f {
                    Some(fn_) => DockNode::Split {
                        id,
                        direction,
                        ratio,
                        first: Box::new(fn_),
                        second,
                    },
                    None => *second,
                };
                return (Some(next), found_f);
            }
            let (s, found_s) = take_tab_rec(*second, source_leaf, tab_id);
            if found_s.is_some() {
                let next = match s {
                    Some(sn) => DockNode::Split {
                        id,
                        direction,
                        ratio,
                        first: Box::new(f.expect("first preserved when not found")),
                        second: Box::new(sn),
                    },
                    None => f.expect("first preserved when not found"),
                };
                return (Some(next), found_s);
            }
            (
                Some(DockNode::Split {
                    id,
                    direction,
                    ratio,
                    first: Box::new(f.expect("first preserved when not found")),
                    second: Box::new(s.expect("second preserved when not found")),
                }),
                None,
            )
        }
        other => (Some(other), None),
    }
}

/// Processes a dock drag gesture, detaching the dragged tab as [`DockDragOutcome::TearOff`]
/// when released more than 24 logical pixels outside `dock_rect`.
pub fn dock_drag_tab_with_tear_off(
    state: &mut DockSpaceState,
    layout: &DockLayout,
    dock_rect: Rect,
    event: DockDragEvent,
) -> DockDragOutcome {
    const TEAR_OFF_MARGIN: f32 = 24.0;
    if let DockDragEvent::Drop(pos) = event {
        if let Some((src_leaf, tab_id)) = state.dragging_tab.clone() {
            if !dock_rect.inflate(TEAR_OFF_MARGIN).contains(pos) {
                state.dragging_tab = None;
                state.hover_preview = None;
                if let Some(root) = state.root.take() {
                    let (next_root, removed) = take_tab_rec(root, src_leaf, &tab_id);
                    state.root = next_root;
                    if let Some(tab) = removed {
                        return DockDragOutcome::TearOff {
                            tab,
                            position: pos,
                        };
                    }
                }
                return DockDragOutcome::Handled;
            }
        }
    }
    if dock_drag_tab(state, layout, event) {
        DockDragOutcome::Handled
    } else {
        DockDragOutcome::None
    }
}

/// Reattaches a torn-off `DockTab` into `target_leaf_id` at the requested `zone`
/// (creating a new root leaf if the dock tree was empty).
pub fn reattach_tab(
    state: &mut DockSpaceState,
    tab: DockTab,
    target_leaf_id: usize,
    zone: DockDropZone,
) -> bool {
    let Some(root) = state.root.take() else {
        let new_id = state.alloc_id();
        state.root = Some(DockNode::Leaf {
            id: new_id,
            tabs: vec![tab],
            active: 0,
        });
        return true;
    };
    let next_leaf_id = state.alloc_id();
    let next_split_id = state.alloc_id();
    let (next_root, inserted) =
        insert_tab_at_zone_rec(root, tab, target_leaf_id, zone, next_leaf_id, next_split_id);
    state.root = Some(next_root);
    inserted
}

fn insert_tab_at_zone_rec(
    node: DockNode,
    tab: DockTab,
    target_leaf_id: usize,
    zone: DockDropZone,
    new_leaf_id: usize,
    new_split_id: usize,
) -> (DockNode, bool) {
    match node {
        DockNode::Leaf {
            id,
            mut tabs,
            mut active,
        } if id == target_leaf_id => {
            match zone {
                DockDropZone::Center => {
                    tabs.push(tab);
                    active = tabs.len() - 1;
                    (DockNode::Leaf { id, tabs, active }, true)
                }
                DockDropZone::Left | DockDropZone::Right | DockDropZone::Top | DockDropZone::Bottom => {
                    let new_leaf = Box::new(DockNode::Leaf {
                        id: new_leaf_id,
                        tabs: vec![tab],
                        active: 0,
                    });
                    let orig = Box::new(DockNode::Leaf { id, tabs, active });
                    let (dir, first, second) = match zone {
                        DockDropZone::Left => (DockDirection::Horizontal, new_leaf, orig),
                        DockDropZone::Right => (DockDirection::Horizontal, orig, new_leaf),
                        DockDropZone::Top => (DockDirection::Vertical, new_leaf, orig),
                        DockDropZone::Bottom => (DockDirection::Vertical, orig, new_leaf),
                        DockDropZone::Center => unreachable!(),
                    };
                    (
                        DockNode::Split {
                            id: new_split_id,
                            direction: dir,
                            ratio: 0.5,
                            first,
                            second,
                        },
                        true,
                    )
                }
            }
        }
        DockNode::Split {
            id,
            direction,
            ratio,
            first,
            second,
        } => {
            let (f, done_f) = insert_tab_at_zone_rec(
                *first,
                tab.clone(),
                target_leaf_id,
                zone,
                new_leaf_id,
                new_split_id,
            );
            if done_f {
                return (
                    DockNode::Split {
                        id,
                        direction,
                        ratio,
                        first: Box::new(f),
                        second,
                    },
                    true,
                );
            }
            let (s, done_s) = insert_tab_at_zone_rec(
                *second,
                tab,
                target_leaf_id,
                zone,
                new_leaf_id,
                new_split_id,
            );
            (
                DockNode::Split {
                    id,
                    direction,
                    ratio,
                    first: Box::new(f),
                    second: Box::new(s),
                },
                done_s,
            )
        }
        other => (other, false),
    }
}
