//! `.tess` v0.1 Tree Loader, Component Expander & Fine-Grained Signal Synchronizer.
//!
//! Parses a `.tess` document ONCE into the generational `UiTree` arena:
//! - Expands reusable `component Name(params) { ... }` definitions with isolated lexical scopes.
//! - Instantiates built-in widgets or user-registered `CustomWidget`s from `WidgetRegistry`.
//! - Extracts signal dependencies into `UiTree`'s reverse subscriber map so runtime updates are
//!   truly fine-grained (`O(changed_nodes)` instead of `O(entire_tree)`).
//! - Preserves static author properties across theme switches (`explicit_props`).

use std::collections::{HashMap, HashSet};

use tessera_anim::SpringConfig;
use tessera_core::{Color, CornerRadius, HitTestRegion};
use tessera_lang::{BinaryOp, Document, Expr, Item, Node, UnaryOp};
use tessera_render::FontKind;

use crate::anim_state::ControlAnim;
use crate::tree::{
    AlignKind, AnchorKind, BindingTarget, CommandItem, CrumbItem, KeyframeKind, KeyframePoint,
    LayerItem, LayoutStyle, LogEntry, MenuItem, NodeId, PropBinding, ScopeId, SelectOption,
    ShaderSpec, StyleOverrides, TabItem, TableColumn, TableRow, TimelineTrack, ToolItem, TreeItem,
    UiNode, UiTree, VisualStyle, WidgetKind,
};
use crate::value::{parse_hex_color, Bindings, UiValue};
use crate::widget::WidgetRegistry;
use crate::widgets_studio::rgb_to_hsv;

/// Reusable `.tess` component definition collected from top-level `component` declarations.
#[derive(Debug, Clone)]
pub struct ComponentDef {
    pub params: Vec<String>,
    pub body: Vec<Item>,
}

pub type ComponentTable = HashMap<String, ComponentDef>;

/// Returns `true` if an AST expression references dynamic state, app bindings, theme tokens, or loop items.
pub fn is_dynamic_expr(expr: &Expr) -> bool {
    match expr {
        Expr::Number(_) | Expr::String(_) | Expr::Bool(_) | Expr::Color(_) => false,
        Expr::Path(_) => true,
        Expr::Ident(s) => !matches!(
            s.as_str(),
            "start"
                | "center"
                | "end"
                | "right"
                | "left"
                | "top"
                | "bottom"
                | "stretch"
                | "fill"
                | "top_left"
                | "top_center"
                | "top_right"
                | "center_left"
                | "center_right"
                | "bottom_left"
                | "bottom_center"
                | "bottom_right"
                | "bold"
                | "semibold"
                | "regular"
                | "mono"
                | "snappy"
                | "gentle"
                | "bouncy"
                | "stiff"
                | "squish"
                | "bounce"
                | "minimal"
                | "indicator"
                | "draw"
                | "pop"
                | "fill_in"
                | "scale"
                | "ripple"
                | "ring"
                | "pill"
                | "underline"
                | "slide_up"
                | "slide_right"
                | "minimize"
                | "maximize"
                | "close"
        ),
        Expr::Tuple(v) => v.iter().any(is_dynamic_expr),
        Expr::Call { callee, args } => {
            is_dynamic_expr(callee) || args.iter().any(|a| is_dynamic_expr(&a.value))
        }
        Expr::Unary { expr, .. } => is_dynamic_expr(expr),
        Expr::Binary { left, right, .. } => is_dynamic_expr(left) || is_dynamic_expr(right),
        Expr::Assign { .. } => true,
    }
}

/// Collects all signal keys (`app.*`, `theme.*`, `state.<name>`) referenced by `expr`.
pub fn collect_expr_deps(expr: &Expr, out: &mut Vec<String>) {
    match expr {
        Expr::Path(parts) if parts.len() >= 2 => {
            if parts[0] == "state" {
                out.push(format!("state.{}", parts[1]));
            } else {
                out.push(parts.join("."));
            }
        }
        Expr::Ident(name) => {
            if is_dynamic_expr(expr) {
                out.push(format!("state.{name}"));
                out.push(name.clone());
            }
        }
        Expr::Tuple(elems) => {
            for e in elems {
                collect_expr_deps(e, out);
            }
        }
        Expr::Call { callee, args } => {
            collect_expr_deps(callee, out);
            for a in args {
                collect_expr_deps(&a.value, out);
            }
        }
        Expr::Unary { expr, .. } => collect_expr_deps(expr, out),
        Expr::Binary { left, right, .. } => {
            collect_expr_deps(left, out);
            collect_expr_deps(right, out);
        }
        Expr::Assign { value, .. } => collect_expr_deps(value, out),
        _ => {}
    }
}

/// Evaluates a `.tess` expression against lexical `ScopeId` chain and reactive `Bindings`.
pub fn eval_expr(expr: &Expr, tree: &UiTree, scope: ScopeId, bindings: &Bindings) -> UiValue {
    match expr {
        Expr::Number(n) => UiValue::Number(*n),
        Expr::String(s) => UiValue::String(s.clone()),
        Expr::Bool(b) => UiValue::Bool(*b),
        Expr::Color(hex) => parse_hex_color(hex)
            .map(UiValue::Color)
            .unwrap_or(UiValue::Null),
        Expr::Ident(name) => {
            if let Some(v) = tree.resolve_local(scope, name) {
                return v.clone();
            }
            if let Some(v) = bindings.get(name) {
                return v.clone();
            }
            UiValue::String(name.clone())
        }
        Expr::Path(parts) => {
            if parts.len() == 2 && parts[0] == "state" {
                return tree
                    .resolve_local(scope, &parts[1])
                    .cloned()
                    .unwrap_or(UiValue::Null);
            }
            if parts.len() == 2 {
                if let Some(v) = tree.resolve_loop_field(scope, &parts[0], &parts[1]) {
                    return v.clone();
                }
            }
            let joined = parts.join(".");
            bindings.get(&joined).cloned().unwrap_or(UiValue::Null)
        }
        Expr::Tuple(elems) => UiValue::Tuple(
            elems
                .iter()
                .map(|e| eval_expr(e, tree, scope, bindings))
                .collect(),
        ),
        Expr::Unary { op, expr } => {
            let v = eval_expr(expr, tree, scope, bindings);
            match op {
                UnaryOp::Not => UiValue::Bool(!v.as_bool()),
                UnaryOp::Neg => UiValue::Number(-v.as_f64().unwrap_or(0.0)),
            }
        }
        Expr::Binary { left, op, right } => {
            let l = eval_expr(left, tree, scope, bindings);
            let r = eval_expr(right, tree, scope, bindings);
            match op {
                BinaryOp::Eq => UiValue::Bool(l == r),
                BinaryOp::NotEq => UiValue::Bool(l != r),
                BinaryOp::And => UiValue::Bool(l.as_bool() && r.as_bool()),
                BinaryOp::Or => UiValue::Bool(l.as_bool() || r.as_bool()),
                BinaryOp::Lt => UiValue::Bool(l.as_f64().unwrap_or(0.0) < r.as_f64().unwrap_or(0.0)),
                BinaryOp::LtEq => {
                    UiValue::Bool(l.as_f64().unwrap_or(0.0) <= r.as_f64().unwrap_or(0.0))
                }
                BinaryOp::Gt => UiValue::Bool(l.as_f64().unwrap_or(0.0) > r.as_f64().unwrap_or(0.0)),
                BinaryOp::GtEq => {
                    UiValue::Bool(l.as_f64().unwrap_or(0.0) >= r.as_f64().unwrap_or(0.0))
                }
                BinaryOp::Add => {
                    if let UiValue::String(a) = &l {
                        UiValue::String(format!("{a}{}", r.to_display_string()))
                    } else {
                        UiValue::Number(l.as_f64().unwrap_or(0.0) + r.as_f64().unwrap_or(0.0))
                    }
                }
                BinaryOp::Sub => {
                    UiValue::Number(l.as_f64().unwrap_or(0.0) - r.as_f64().unwrap_or(0.0))
                }
                BinaryOp::Mul => {
                    UiValue::Number(l.as_f64().unwrap_or(0.0) * r.as_f64().unwrap_or(0.0))
                }
                BinaryOp::Div => {
                    let d = r.as_f64().unwrap_or(1.0);
                    UiValue::Number(if d.abs() > 1e-9 {
                        l.as_f64().unwrap_or(0.0) / d
                    } else {
                        0.0
                    })
                }
            }
        }
        Expr::Call { callee, args } => {
            let name = expr_to_path(callee);
            if name == "alpha" && args.len() == 2 {
                let c = eval_expr(&args[0].value, tree, scope, bindings).as_color();
                let a = eval_expr(&args[1].value, tree, scope, bindings).as_f32();
                if let (Some(c), Some(a)) = (c, a) {
                    return UiValue::Color(c.with_alpha(a));
                }
            }
            UiValue::Null
        }
        Expr::Assign { .. } => UiValue::Null,
    }
}

pub fn expr_to_path(expr: &Expr) -> String {
    match expr {
        Expr::Ident(s) => s.clone(),
        Expr::Path(parts) => parts.join("."),
        _ => String::new(),
    }
}

/// Extracts all top-level `component` definitions from a parsed `Document`.
pub fn collect_components(doc: &Document) -> ComponentTable {
    let mut table = ComponentTable::new();
    for item in &doc.items {
        if let Item::ComponentDef {
            name, params, body, ..
        } = item
        {
            table.insert(
                name.clone(),
                ComponentDef {
                    params: params.clone(),
                    body: body.clone(),
                },
            );
        }
    }
    table
}

/// Builds a fresh retained `UiTree` from a parsed `.tess` `Document`.
pub fn load_document(
    doc: &Document,
    tree: &mut UiTree,
    bindings: &Bindings,
    components: &ComponentTable,
    registry: &WidgetRegistry,
    preserved_root_locals: Option<&HashMap<String, UiValue>>,
) {
    tree.clear();
    let root_scope = tree.root_scope();
    if let Some(prev) = preserved_root_locals {
        if let Some(frame) = tree.scope_mut(root_scope) {
            for (k, v) in prev {
                frame.locals.insert(k.clone(), v.clone());
            }
        }
    }
    for item in &doc.items {
        if let Item::Node(root_ast) = item {
            spawn_node(root_ast, None, root_scope, tree, bindings, components, registry, 0);
            break;
        }
    }
}

fn spawn_node(
    ast: &Node,
    parent: Option<NodeId>,
    parent_scope: ScopeId,
    tree: &mut UiTree,
    bindings: &Bindings,
    components: &ComponentTable,
    registry: &WidgetRegistry,
    depth: usize,
) -> Option<NodeId> {
    if depth > 48 {
        return None;
    }

    // Expand reusable `.tess` component definition (`component Foo(a, b) { ... }`).
    if let Some(def) = components.get(&ast.name) {
        let comp_scope = tree.create_scope(parent_scope);
        for (i, param) in def.params.iter().enumerate() {
            let arg_val = ast
                .args
                .iter()
                .find(|a| a.name.as_deref() == Some(param.as_str()))
                .or_else(|| ast.args.get(i))
                .map(|a| eval_expr(&a.value, tree, parent_scope, bindings))
                .unwrap_or(UiValue::Null);
            if let Some(frame) = tree.scope_mut(comp_scope) {
                frame.locals.insert(param.clone(), arg_val);
            }
        }
        // Seed any `state` declarations inside the component body into its isolated scope.
        for item in &def.body {
            if let Item::State { name, value, .. } = item {
                let v = eval_expr(value, tree, comp_scope, bindings);
                if let Some(frame) = tree.scope_mut(comp_scope) {
                    frame.locals.entry(name.clone()).or_insert(v);
                }
            }
        }
        let mut first_id = None;
        for item in &def.body {
            if let Item::Node(inner) = item {
                let id = spawn_node(
                    inner,
                    parent,
                    comp_scope,
                    tree,
                    bindings,
                    components,
                    registry,
                    depth + 1,
                );
                if let Some(nid) = id {
                    if first_id.is_none() {
                        if let Some(n) = tree.get_mut(nid) {
                            n.owned_scope = Some(comp_scope);
                        }
                        // Apply caller body overrides/children onto the component's root node.
                        if !ast.body.is_empty() {
                            populate_items(
                                &ast.body,
                                nid,
                                parent_scope,
                                tree,
                                bindings,
                                components,
                                registry,
                                depth + 1,
                            );
                        }
                        first_id = Some(nid);
                    }
                }
            }
        }
        return first_id;
    }

    // If this node declares local `state` items, give it its own lexical child scope
    // (root `window` uses root_scope directly so `runtime.local_state(...)` stays convenient).
    let has_local_state = ast.body.iter().any(|i| matches!(i, Item::State { .. }));
    let (node_scope, owned_scope) = if has_local_state && parent.is_some() {
        let s = tree.create_scope(parent_scope);
        (s, Some(s))
    } else {
        (parent_scope, None)
    };

    // Seed local `state` declarations before evaluating sibling properties/children.
    for item in &ast.body {
        if let Item::State { name, value, .. } = item {
            let exists = tree
                .scope(node_scope)
                .is_some_and(|f| f.locals.contains_key(name));
            if !exists {
                let v = eval_expr(value, tree, node_scope, bindings);
                if let Some(frame) = tree.scope_mut(node_scope) {
                    frame.locals.insert(name.clone(), v);
                }
            }
        }
    }

    let mut layout = LayoutStyle::default();
    let mut style = VisualStyle::default();
    let mut widget = if let Some(custom) = registry.create(&ast.name) {
        WidgetKind::Custom {
            name: ast.name.clone(),
            widget: custom,
        }
    } else {
        initial_widget(&ast.name, &mut layout, &mut style, bindings)
    };

    let mut node_bindings = Vec::new();
    let mut deps_to_sub = Vec::new();
    if let Some(arg) = ast.args.first() {
        let v = eval_expr(&arg.value, tree, node_scope, bindings);
        apply_primary_arg(&mut widget, &v);
        if is_dynamic_expr(&arg.value) {
            collect_expr_deps(&arg.value, &mut deps_to_sub);
            node_bindings.push(PropBinding {
                target: BindingTarget::PrimaryArg,
                expr: arg.value.clone(),
            });
        }
    }

    let id = tree.add_node(parent, widget, layout, style, node_scope);
    if let Some(n) = tree.get_mut(id) {
        n.owned_scope = owned_scope;
        n.bindings = node_bindings;
        if n.in_segmented && matches!(n.widget, WidgetKind::Button { .. }) {
            n.style.hover.bg = None;
            n.style.hover.border_color = None;
            n.style.border_width = 0.0;
            n.style.bg = Color::TRANSPARENT;
        }
    }
    for key in deps_to_sub {
        tree.subscribe(key, id);
    }

    populate_items(
        &ast.body,
        id,
        node_scope,
        tree,
        bindings,
        components,
        registry,
        depth + 1,
    );

    // Lazily allocate VisualAnim ONLY if this node is interactive or animated.
    if let Some(n) = tree.get_mut(id) {
        if n.needs_visual_anim() {
            n.ensure_visual_anim();
        }
    }

    Some(id)
}

#[allow(clippy::too_many_arguments)]
fn populate_items(
    items: &[Item],
    owner: NodeId,
    scope: ScopeId,
    tree: &mut UiTree,
    bindings: &Bindings,
    components: &ComponentTable,
    registry: &WidgetRegistry,
    depth: usize,
) {
    for item in items {
        match item {
            Item::State { .. } | Item::ComponentDef { .. } => {}
            Item::Property { name, value, .. } => {
                if name == "id" {
                    let v = eval_expr(value, tree, scope, bindings).to_display_string();
                    if !v.is_empty() {
                        if v.starts_with("smooth_") {
                            if let Some(n) = tree.get_mut(owner) {
                                n.layout.smooth_h = true;
                                if matches!(n.control_anim, ControlAnim::None) {
                                    n.control_anim = ControlAnim::smooth_height();
                                }
                            }
                        }
                        tree.set_tag(owner, v);
                    }
                    continue;
                }
                if name == "on_click" {
                    if let Some(n) = tree.get_mut(owner) {
                        n.on_click = Some(value.clone());
                    }
                    continue;
                }
                if name == "on_change" || name == "on_select" {
                    if let Some(n) = tree.get_mut(owner) {
                        n.on_change = Some(value.clone());
                    }
                    continue;
                }
                if name == "on_close" || name == "on_remove" {
                    if let Some(n) = tree.get_mut(owner) {
                        n.on_close = Some(value.clone());
                    }
                    continue;
                }
                if name == "on_toggle" {
                    if let Some(n) = tree.get_mut(owner) {
                        n.on_toggle = Some(value.clone());
                    }
                    continue;
                }
                if name == "on_sort" {
                    if let Some(n) = tree.get_mut(owner) {
                        n.on_sort = Some(value.clone());
                    }
                    continue;
                }
                if name == "on_add" {
                    if let Some(n) = tree.get_mut(owner) {
                        n.on_add = Some(value.clone());
                    }
                    continue;
                }
                if name == "on_context_menu" {
                    if let Some(n) = tree.get_mut(owner) {
                        n.on_context_menu = Some(value.clone());
                    }
                    continue;
                }
                if name == "anim" {
                    if let Some(cfg) = parse_spring_config(value, tree, scope, bindings) {
                        if let Some(n) = tree.get_mut(owner) {
                            n.style.anim_config = cfg;
                            n.ensure_visual_anim().set_config(cfg);
                        }
                    }
                    continue;
                }

                let val = eval_expr(value, tree, scope, bindings);
                let mut deps = Vec::new();
                let is_dyn = is_dynamic_expr(value);
                if is_dyn {
                    collect_expr_deps(value, &mut deps);
                }
                if let Some(n) = tree.get_mut(owner) {
                    record_explicit_prop(n, name);
                    apply_property(n, name, &val);
                    if is_dyn {
                        n.bindings.push(PropBinding {
                            target: BindingTarget::Property(name.clone()),
                            expr: value.clone(),
                        });
                    }
                }
                for key in deps {
                    tree.subscribe(key, owner);
                }
            }
            Item::If {
                condition,
                then_body,
                else_body,
                ..
            } => {
                let cond = eval_expr(condition, tree, scope, bindings).as_bool();
                let branch_id = tree.add_node(
                    Some(owner),
                    WidgetKind::IfBranch {
                        condition: condition.clone(),
                        then_ast: then_body.clone(),
                        else_ast: else_body.clone(),
                        current_branch: Some(cond),
                    },
                    LayoutStyle::default(),
                    VisualStyle::default(),
                    scope,
                );
                let mut deps = Vec::new();
                collect_expr_deps(condition, &mut deps);
                for key in deps {
                    tree.subscribe(key, branch_id);
                }
                let chosen = if cond { then_body } else { else_body };
                populate_branch_children(
                    chosen,
                    branch_id,
                    scope,
                    tree,
                    bindings,
                    components,
                    registry,
                    depth + 1,
                );
            }
            Item::Each {
                binding,
                iterable,
                body,
                ..
            } => {
                let var_name = binding.clone().unwrap_or_else(|| "item".to_string());
                let list = match eval_expr(iterable, tree, scope, bindings) {
                    UiValue::List(l) => l,
                    _ => Vec::new(),
                };
                let rep_id = tree.add_node(
                    Some(owner),
                    WidgetKind::EachRepeater {
                        binding: var_name.clone(),
                        iterable: iterable.clone(),
                        template: body.clone(),
                        last_items: list.clone(),
                    },
                    LayoutStyle::default(),
                    VisualStyle::default(),
                    scope,
                );
                let mut deps = Vec::new();
                collect_expr_deps(iterable, &mut deps);
                for key in deps {
                    tree.subscribe(key, rep_id);
                }
                for (idx, elem) in list.iter().enumerate() {
                    spawn_each_item(
                        rep_id,
                        scope,
                        &var_name,
                        idx,
                        elem,
                        body,
                        tree,
                        bindings,
                        components,
                        registry,
                        depth + 1,
                    );
                }
            }
            Item::Node(sub) => match sub.name.as_str() {
                "hover" => {
                    apply_override_block(&sub.body, owner, OverrideSlot::Hover, scope, tree, bindings);
                }
                "press" => {
                    apply_override_block(&sub.body, owner, OverrideSlot::Press, scope, tree, bindings);
                }
                "active_style" | "selected" => {
                    apply_override_block(&sub.body, owner, OverrideSlot::Active, scope, tree, bindings);
                }
                "shader" => {
                    let sh_name = sub
                        .args
                        .first()
                        .map(|a| eval_expr(&a.value, tree, scope, bindings).to_display_string())
                        .unwrap_or_default();
                    let mut spec = ShaderSpec {
                        name: sh_name,
                        params: [[0.0; 4]; 4],
                        param_exprs: Vec::new(),
                    };
                    let mut deps = Vec::new();
                    for p in &sub.body {
                        if let Item::Property { name, value, .. } = p {
                            let v = eval_expr(value, tree, scope, bindings);
                            apply_shader_param(&mut spec.params, name, &v);
                            if is_dynamic_expr(value) {
                                collect_expr_deps(value, &mut deps);
                                spec.param_exprs.push((name.clone(), value.clone()));
                            }
                        }
                    }
                    if let Some(n) = tree.get_mut(owner) {
                        n.style.shader = Some(spec);
                    }
                    for key in deps {
                        tree.subscribe(key, owner);
                    }
                }
                _ => {
                    spawn_node(
                        sub,
                        Some(owner),
                        scope,
                        tree,
                        bindings,
                        components,
                        registry,
                        depth + 1,
                    );
                }
            },
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn spawn_each_item(
    rep_id: NodeId,
    parent_scope: ScopeId,
    var_name: &str,
    idx: usize,
    elem: &HashMap<String, UiValue>,
    template: &[Item],
    tree: &mut UiTree,
    bindings: &Bindings,
    components: &ComponentTable,
    registry: &WidgetRegistry,
    depth: usize,
) -> Option<NodeId> {
    let item_scope = tree.create_scope(parent_scope);
    let mut scoped = elem.clone();
    scoped.insert("index".to_string(), UiValue::Number(idx as f64));
    if let Some(frame) = tree.scope_mut(item_scope) {
        frame.loop_var = Some((var_name.to_string(), scoped));
    }
    let before = tree.get(rep_id).map(|n| n.children.len()).unwrap_or(0);
    populate_branch_children(
        template,
        rep_id,
        item_scope,
        tree,
        bindings,
        components,
        registry,
        depth,
    );
    let first = tree
        .get(rep_id)
        .and_then(|n| n.children.get(before).copied());
    if let Some(fid) = first {
        if let Some(n) = tree.get_mut(fid) {
            n.owned_scope = Some(item_scope);
        }
    } else {
        tree.free_scope(item_scope);
    }
    first
}

#[allow(clippy::too_many_arguments)]
fn populate_branch_children(
    items: &[Item],
    parent: NodeId,
    scope: ScopeId,
    tree: &mut UiTree,
    bindings: &Bindings,
    components: &ComponentTable,
    registry: &WidgetRegistry,
    depth: usize,
) {
    for item in items {
        match item {
            Item::Node(n) => {
                spawn_node(n, Some(parent), scope, tree, bindings, components, registry, depth);
            }
            Item::If { .. } | Item::Each { .. } => {
                populate_items(
                    std::slice::from_ref(item),
                    parent,
                    scope,
                    tree,
                    bindings,
                    components,
                    registry,
                    depth,
                );
            }
            _ => {}
        }
    }
}

#[derive(Clone, Copy)]
enum OverrideSlot {
    Hover,
    Press,
    Active,
}

fn apply_override_block(
    items: &[Item],
    owner: NodeId,
    slot: OverrideSlot,
    scope: ScopeId,
    tree: &mut UiTree,
    bindings: &Bindings,
) {
    let prefix = match slot {
        OverrideSlot::Hover => "hover.",
        OverrideSlot::Press => "press.",
        OverrideSlot::Active => "active.",
    };
    for item in items {
        if let Item::Property { name, value, .. } = item {
            let v = eval_expr(value, tree, scope, bindings);
            let mut deps = Vec::new();
            let is_dyn = is_dynamic_expr(value);
            if is_dyn {
                collect_expr_deps(value, &mut deps);
            }
            if let Some(n) = tree.get_mut(owner) {
                n.explicit_props.insert(format!("{prefix}{name}"));
                let target_ov = match slot {
                    OverrideSlot::Hover => &mut n.style.hover,
                    OverrideSlot::Press => &mut n.style.press,
                    OverrideSlot::Active => &mut n.style.active_style,
                };
                apply_single_override(target_ov, name, &v);
                if is_dyn {
                    let bt = match slot {
                        OverrideSlot::Hover => BindingTarget::HoverOverride(name.clone()),
                        OverrideSlot::Press => BindingTarget::PressOverride(name.clone()),
                        OverrideSlot::Active => BindingTarget::ActiveOverride(name.clone()),
                    };
                    n.bindings.push(PropBinding {
                        target: bt,
                        expr: value.clone(),
                    });
                }
            }
            for key in deps {
                tree.subscribe(key, owner);
            }
        }
    }
}

/// Summary of what changed during a fine-grained or full sync pass.
#[derive(Debug, Default, Clone, Copy)]
pub struct SyncReport {
    pub layout_dirty: bool,
    pub visual_dirty: bool,
    pub synced_nodes: usize,
}

/// Fine-grained reactive sync: evaluates ONLY nodes subscribed to `dirty_keys`.
/// Falls back to full tree refresh when `dirty_keys` is `None` (initial load or log overflow).
pub fn sync_dirty(
    tree: &mut UiTree,
    bindings: &Bindings,
    dirty_keys: Option<&[String]>,
    theme_changed: bool,
    components: &ComponentTable,
    registry: &WidgetRegistry,
) -> SyncReport {
    let mut report = SyncReport::default();

    if theme_changed {
        let all_ids = tree.live_ids();
        for id in all_ids {
            if let Some(n) = tree.get_mut(id) {
                refresh_theme_defaults(n, bindings);
            }
        }
        report.visual_dirty = true;
    }

    match dirty_keys {
        Some(keys) => {
            let mut unique_nodes: Vec<NodeId> = Vec::new();
            let mut seen: HashSet<NodeId> = HashSet::new();
            for key in keys {
                for &nid in tree.subscribers_of(key) {
                    if seen.insert(nid) {
                        unique_nodes.push(nid);
                    }
                }
            }
            for nid in unique_nodes {
                if tree.get(nid).is_some() {
                    let r = sync_single_node(nid, tree, bindings, components, registry, false);
                    report.layout_dirty |= r.layout_dirty;
                    report.visual_dirty |= r.visual_dirty;
                    report.synced_nodes += r.synced_nodes;
                }
            }
        }
        None => {
            if let Some(root) = tree.root {
                let r = sync_single_node(root, tree, bindings, components, registry, true);
                report.layout_dirty |= r.layout_dirty;
                report.visual_dirty |= r.visual_dirty;
                report.synced_nodes += r.synced_nodes;
            }
        }
    }
    report
}

fn sync_single_node(
    id: NodeId,
    tree: &mut UiTree,
    bindings: &Bindings,
    components: &ComponentTable,
    registry: &WidgetRegistry,
    recurse: bool,
) -> SyncReport {
    let mut report = SyncReport::default();
    let Some(node_ref) = tree.get(id) else {
        return report;
    };
    let scope = node_ref.scope;

    // 1. `IfBranch`: rebuild subtree ONLY when boolean condition flips.
    if let WidgetKind::IfBranch {
        condition,
        then_ast,
        else_ast,
        current_branch,
    } = &node_ref.widget
    {
        let cond = eval_expr(condition, tree, scope, bindings).as_bool();
        if *current_branch != Some(cond) {
            let chosen = if cond {
                then_ast.clone()
            } else {
                else_ast.clone()
            };
            tree.clear_children(id);
            if let Some(n) = tree.get_mut(id) {
                if let WidgetKind::IfBranch { current_branch, .. } = &mut n.widget {
                    *current_branch = Some(cond);
                }
            }
            populate_branch_children(&chosen, id, scope, tree, bindings, components, registry, 1);
            report.layout_dirty = true;
            report.visual_dirty = true;
            report.synced_nodes += 1;
            return report;
        }
        if recurse {
            let children = tree.get(id).map(|n| n.children.clone()).unwrap_or_default();
            for c in children {
                let r = sync_single_node(c, tree, bindings, components, registry, true);
                report.layout_dirty |= r.layout_dirty;
                report.visual_dirty |= r.visual_dirty;
                report.synced_nodes += r.synced_nodes;
            }
        }
        return report;
    }

    // 2. `EachRepeater`: keyed reconciliation by `item.id` when available, preserving node state & springs.
    if let WidgetKind::EachRepeater {
        binding,
        iterable,
        template,
        last_items,
    } = &node_ref.widget
    {
        let new_list = match eval_expr(iterable, tree, scope, bindings) {
            UiValue::List(l) => l,
            _ => Vec::new(),
        };
        if new_list != *last_items {
            let var_name = binding.clone();
            let tpl = template.clone();
            let nodes_per_item = tpl.iter().filter(|i| matches!(i, Item::Node(_))).count().max(1);
            let old_children = tree.get(id).map(|n| n.children.clone()).unwrap_or_default();
            let old_items = last_items.clone();

            let keyed_ready = nodes_per_item == 1
                && old_children.len() == old_items.len()
                && old_items.iter().all(|m| m.contains_key("id"))
                && new_list.iter().all(|m| m.contains_key("id"));

            if keyed_ready {
                let mut old_by_key: HashMap<String, NodeId> = HashMap::with_capacity(old_items.len());
                for (item, &cid) in old_items.iter().zip(old_children.iter()) {
                    if let Some(k) = item.get("id") {
                        old_by_key.insert(k.to_display_string(), cid);
                    }
                }
                let mut next_children: Vec<NodeId> = Vec::with_capacity(new_list.len());
                let mut updated_existing: Vec<NodeId> = Vec::new();
                for (idx, elem) in new_list.iter().enumerate() {
                    let key = elem
                        .get("id")
                        .map(UiValue::to_display_string)
                        .unwrap_or_default();
                    let mut scoped = elem.clone();
                    scoped.insert("index".to_string(), UiValue::Number(idx as f64));
                    if let Some(existing_id) = old_by_key.remove(&key) {
                        if let Some(existing_scope) = tree.get(existing_id).map(|n| n.scope) {
                            if let Some(frame) = tree.scope_mut(existing_scope) {
                                frame.loop_var = Some((var_name.clone(), scoped));
                            }
                        }
                        next_children.push(existing_id);
                        updated_existing.push(existing_id);
                    } else {
                        let item_scope = tree.create_scope(scope);
                        if let Some(frame) = tree.scope_mut(item_scope) {
                            frame.loop_var = Some((var_name.clone(), scoped));
                        }
                        for item in &tpl {
                            if let Item::Node(n) = item {
                                if let Some(spawned) = spawn_node(
                                    n,
                                    None,
                                    item_scope,
                                    tree,
                                    bindings,
                                    components,
                                    registry,
                                    1,
                                ) {
                                    if let Some(sn) = tree.get_mut(spawned) {
                                        sn.parent = Some(id);
                                        sn.owned_scope = Some(item_scope);
                                    }
                                    next_children.push(spawned);
                                } else {
                                    tree.free_scope(item_scope);
                                }
                                break;
                            }
                        }
                    }
                }
                for dead_id in old_by_key.into_values() {
                    tree.remove_subtree(dead_id);
                }
                if let Some(n) = tree.get_mut(id) {
                    n.children = next_children;
                    if let WidgetKind::EachRepeater { last_items, .. } = &mut n.widget {
                        *last_items = new_list;
                    }
                }
                for eid in updated_existing {
                    let r = sync_single_node(eid, tree, bindings, components, registry, true);
                    report.layout_dirty |= r.layout_dirty;
                    report.visual_dirty |= r.visual_dirty;
                    report.synced_nodes += r.synced_nodes;
                }
                report.layout_dirty = true;
                report.visual_dirty = true;
                report.synced_nodes += 1;
                return report;
            } else if new_list.len() == old_items.len()
                && old_children.len() == new_list.len() * nodes_per_item
            {
                for (idx, elem) in new_list.iter().enumerate() {
                    let mut scoped = elem.clone();
                    scoped.insert("index".to_string(), UiValue::Number(idx as f64));
                    let first_cid = old_children[idx * nodes_per_item];
                    if let Some(item_scope) = tree.get(first_cid).map(|n| n.scope) {
                        if let Some(frame) = tree.scope_mut(item_scope) {
                            frame.loop_var = Some((var_name.clone(), scoped));
                        }
                    }
                }
                if let Some(n) = tree.get_mut(id) {
                    if let WidgetKind::EachRepeater { last_items, .. } = &mut n.widget {
                        *last_items = new_list;
                    }
                }
                for cid in old_children {
                    let r = sync_single_node(cid, tree, bindings, components, registry, true);
                    report.layout_dirty |= r.layout_dirty;
                    report.visual_dirty |= r.visual_dirty;
                    report.synced_nodes += r.synced_nodes;
                }
                report.visual_dirty = true;
                report.synced_nodes += 1;
                return report;
            } else {
                tree.clear_children(id);
                for (idx, elem) in new_list.iter().enumerate() {
                    spawn_each_item(
                        id,
                        scope,
                        &var_name,
                        idx,
                        elem,
                        &tpl,
                        tree,
                        bindings,
                        components,
                        registry,
                        1,
                    );
                }
                if let Some(n) = tree.get_mut(id) {
                    if let WidgetKind::EachRepeater { last_items, .. } = &mut n.widget {
                        *last_items = new_list;
                    }
                }
                report.layout_dirty = true;
                report.visual_dirty = true;
                report.synced_nodes += 1;
                return report;
            }
        }
        if recurse {
            let children = tree.get(id).map(|n| n.children.clone()).unwrap_or_default();
            for c in children {
                let r = sync_single_node(c, tree, bindings, components, registry, true);
                report.layout_dirty |= r.layout_dirty;
                report.visual_dirty |= r.visual_dirty;
                report.synced_nodes += r.synced_nodes;
            }
        }
        return report;
    }

    // 3. Regular node: evaluate dynamic bindings & shader expressions on this node.
    let prop_bindings = node_ref.bindings.clone();
    let shader_exprs = node_ref
        .style
        .shader
        .as_ref()
        .map(|s| s.param_exprs.clone());
    let children = if recurse {
        node_ref.children.clone()
    } else {
        Vec::new()
    };

    if !prop_bindings.is_empty() {
        report.synced_nodes += 1;
        report.visual_dirty = true;
        for pb in &prop_bindings {
            let val = eval_expr(&pb.expr, tree, scope, bindings);
            if let Some(n) = tree.get_mut(id) {
                match &pb.target {
                    BindingTarget::PrimaryArg => {
                        let affects_layout = n.layout.w.is_none()
                            && matches!(
                                n.widget,
                                WidgetKind::Text { .. }
                                    | WidgetKind::Badge { .. }
                                    | WidgetKind::Button { .. }
                            );
                        apply_primary_arg(&mut n.widget, &val);
                        if affects_layout {
                            report.layout_dirty = true;
                        }
                    }
                    BindingTarget::Property(name) => {
                        if is_layout_property(name) {
                            report.layout_dirty = true;
                        }
                        apply_property(n, name, &val);
                    }
                    BindingTarget::HoverOverride(name) => {
                        if !(n.in_segmented
                            && matches!(n.widget, WidgetKind::Button { .. })
                            && matches!(name.as_str(), "bg" | "border" | "border_color"))
                        {
                            apply_single_override(&mut n.style.hover, name, &val);
                        }
                    }
                    BindingTarget::PressOverride(name) => {
                        apply_single_override(&mut n.style.press, name, &val);
                    }
                    BindingTarget::ActiveOverride(name) => {
                        apply_single_override(&mut n.style.active_style, name, &val);
                    }
                }
            }
        }
    }

    if let Some(exprs) = shader_exprs {
        for (name, expr) in &exprs {
            let val = eval_expr(expr, tree, scope, bindings);
            if let Some(n) = tree.get_mut(id) {
                if let Some(sh) = &mut n.style.shader {
                    apply_shader_param(&mut sh.params, name, &val);
                }
            }
        }
        report.visual_dirty = true;
    }

    for c in children {
        let r = sync_single_node(c, tree, bindings, components, registry, true);
        report.layout_dirty |= r.layout_dirty;
        report.visual_dirty |= r.visual_dirty;
        report.synced_nodes += r.synced_nodes;
    }
    report
}

fn is_layout_property(name: &str) -> bool {
    matches!(
        name,
        "w" | "width"
            | "h"
            | "height"
            | "min_w"
            | "min_h"
            | "grow"
            | "gap"
            | "padding"
            | "pad"
            | "cols"
            | "row_h"
            | "align"
            | "anchor"
            | "offset"
            | "wrap"
            | "size"
            | "smooth_h"
            | "open"
            | "side"
            | "panel_w"
            | "panel_h"
            | "panel_size"
            | "placement"
            | "anchor_pos"
            | "ratio"
            | "direction"
            | "expanded"
    )
}

fn record_explicit_prop(n: &mut UiNode, name: &str) {
    match name {
        "border" => {
            n.explicit_props.insert("border_width".into());
            n.explicit_props.insert("border_color".into());
        }
        _ => {
            n.explicit_props.insert(name.to_string());
        }
    }
}

fn th_color(bindings: &Bindings, key: &str, fallback: Color) -> Color {
    bindings
        .get(key)
        .and_then(UiValue::as_color)
        .unwrap_or(fallback)
}

fn initial_widget(
    kind: &str,
    layout: &mut LayoutStyle,
    style: &mut VisualStyle,
    bindings: &Bindings,
) -> WidgetKind {
    match kind {
        "window" => WidgetKind::Window,
        "row" => WidgetKind::Row,
        "col" => WidgetKind::Col,
        "stack" => WidgetKind::Stack,
        "grid" => WidgetKind::Grid,
        "scroll" => {
            layout.scrollable = true;
            layout.clip = true;
            WidgetKind::Scroll
        }
        "surface" => WidgetKind::Surface,
        "spacer" => {
            layout.grow = 1.0;
            WidgetKind::Spacer
        }
        "divider" => {
            style.bg = th_color(bindings, "theme.border", Color::hexa(0xCAD3F51A));
            WidgetKind::Divider
        }
        "segmented" => {
            layout.h = Some(36.0);
            layout.pad_x = 3.0;
            layout.pad_y = 3.0;
            layout.gap = 3.0;
            style.radius = CornerRadius::all(10.0);
            style.bg = th_color(bindings, "theme.void", Color::hex(0x11121A));
            style.border_width = 1.0;
            style.border_color = th_color(bindings, "theme.border", Color::hexa(0xCAD3F511));
            style.active_style.bg = Some(th_color(bindings, "theme.card", Color::hex(0x222536)));
            style.active_style.border_color = Some(th_color(
                bindings,
                "theme.border_strong",
                Color::hexa(0xCAD3F526),
            ));
            WidgetKind::Segmented
        }
        "button" => {
            layout.pad_x = 14.0;
            layout.pad_y = 7.0;
            style.radius = CornerRadius::all(8.0);
            style.bg = th_color(bindings, "theme.card", Color::hex(0xFFFFFF));
            style.border_width = 1.0;
            style.border_color = th_color(bindings, "theme.border", Color::hexa(0x2E34541C));
            style.highlight = bindings.theme().elevation.button_highlight;
            style.fg = th_color(bindings, "theme.text", Color::hex(0x1F2438));
            style.font_size = 12.5;
            style.hover.bg = Some(th_color(bindings, "theme.hover", Color::hex(0xEAEAF7)));
            style.hover.border_color = Some(th_color(
                bindings,
                "theme.border_strong",
                Color::hexa(0x2E345434),
            ));
            style.press.scale = Some(0.96);
            WidgetKind::Button {
                label: String::new(),
                icon: None,
                loading: false,
            }
        }
        "icon_button" => {
            layout.w = Some(34.0);
            layout.h = Some(34.0);
            style.radius = CornerRadius::all(8.0);
            style.bg = Color::TRANSPARENT;
            style.fg = th_color(bindings, "theme.text_soft", Color::hex(0xA6ADC8));
            style.hover.bg = Some(th_color(bindings, "theme.hover", Color::hex(0x2B2F44)));
            style.hover.color = Some(th_color(bindings, "theme.text", Color::hex(0xE8ECFC)));
            style.press.scale = Some(0.92);
            WidgetKind::IconButton {
                icon: String::new(),
            }
        }
        "text" => {
            style.fg = th_color(bindings, "theme.text", Color::hex(0xE8ECFC));
            style.font_size = 13.0;
            WidgetKind::Text {
                content: String::new(),
            }
        }
        "badge" => {
            layout.pad_x = 10.0;
            layout.pad_y = 3.0;
            style.radius = CornerRadius::all(999.0);
            style.font_size = 11.0;
            style.bg = th_color(bindings, "theme.card", Color::hex(0x222536));
            style.fg = th_color(bindings, "theme.text_soft", Color::hex(0xA6ADC8));
            WidgetKind::Badge {
                content: String::new(),
                dot: false,
            }
        }
        "icon" => {
            layout.w = Some(20.0);
            layout.h = Some(20.0);
            style.fg = th_color(bindings, "theme.text", Color::hex(0xE8ECFC));
            WidgetKind::Icon {
                name: String::new(),
            }
        }
        "swatch" => {
            layout.w = Some(24.0);
            layout.h = Some(22.0);
            style.radius = CornerRadius::all(5.0);
            style.border_width = 1.0;
            style.border_color = Color::hexa(0x00000044);
            style.hover.scale = Some(1.12);
            style.press.scale = Some(0.92);
            WidgetKind::Swatch {
                color: Color::WHITE,
            }
        }
        "image" => WidgetKind::Image { texture: None },
        "viewport" => WidgetKind::Viewport {
            name: String::new(),
        },
        "toggle" => {
            layout.h = Some(28.0);
            style.bg = th_color(bindings, "theme.active", Color::hex(0x353A54));
            style.border_color = th_color(bindings, "theme.primary", Color::hex(0xB4BEFE));
            style.fg = th_color(bindings, "theme.text_soft", Color::hex(0xA6ADC8));
            WidgetKind::Toggle {
                label: None,
                checked: false,
            }
        }
        "checkbox" => {
            layout.h = Some(28.0);
            style.bg = th_color(bindings, "theme.void", Color::hex(0x11121A));
            style.border_color = th_color(bindings, "theme.primary", Color::hex(0xB4BEFE));
            style.fg = th_color(bindings, "theme.text_soft", Color::hex(0xA6ADC8));
            style.motion = "draw".to_string();
            WidgetKind::Checkbox {
                label: None,
                checked: false,
            }
        }
        "radio" => {
            layout.h = Some(28.0);
            style.bg = th_color(bindings, "theme.void", Color::hex(0x11121A));
            style.border_color = th_color(bindings, "theme.primary", Color::hex(0xB4BEFE));
            style.fg = th_color(bindings, "theme.text_soft", Color::hex(0xA6ADC8));
            WidgetKind::Radio {
                label: None,
                selected: false,
            }
        }
        "slider" => {
            layout.h = Some(40.0);
            style.bg = th_color(bindings, "theme.active", Color::hex(0x353A54));
            style.border_color = th_color(bindings, "theme.primary", Color::hex(0xB4BEFE));
            style.fg = th_color(bindings, "theme.text", Color::hex(0xE8ECFC));
            WidgetKind::Slider {
                label: None,
                value: 0.0,
                min: 0.0,
                max: 1.0,
                step: 0.01,
                value_text: None,
            }
        }
        "progress" => {
            layout.h = Some(34.0);
            style.bg = th_color(bindings, "theme.active", Color::hex(0x353A54));
            style.border_color = th_color(bindings, "theme.primary", Color::hex(0xB4BEFE));
            style.fg = th_color(bindings, "theme.text", Color::hex(0xE8ECFC));
            WidgetKind::Progress {
                label: None,
                value: 0.0,
                min: 0.0,
                max: 100.0,
                value_text: None,
            }
        }
        "ring_progress" => {
            layout.w = Some(18.0);
            layout.h = Some(18.0);
            style.bg = th_color(bindings, "theme.border_strong", Color::hexa(0xCAD3F526));
            style.fg = th_color(bindings, "theme.primary", Color::hex(0xB4BEFE));
            WidgetKind::RingProgress {
                value: 1.0,
                min: 0.0,
                max: 1.0,
                thickness: 2.0,
            }
        }
        "input" => {
            layout.h = Some(38.0);
            style.radius = CornerRadius::all(9.0);
            style.bg = th_color(bindings, "theme.void", Color::hex(0xEFEFF8));
            style.border_color = th_color(bindings, "theme.primary", Color::hex(0x6D7AF2));
            style.fg = th_color(bindings, "theme.text", Color::hex(0x1F2438));
            style.font_size = 13.0;
            WidgetKind::TextInput {
                value: String::new(),
                placeholder: String::new(),
                cursor: 0,
                select_all: false,
                icon: None,
                clearable: false,
                error: false,
            }
        }
        "kbd" => {
            layout.h = Some(22.0);
            layout.pad_x = 7.0;
            layout.pad_y = 2.0;
            style.radius = CornerRadius::all(5.5);
            style.bg = th_color(bindings, "theme.surface", Color::hex(0xF6F6FC));
            style.border_width = 1.0;
            style.border_color = th_color(bindings, "theme.border_strong", Color::hexa(0x2B325240));
            style.fg = th_color(bindings, "theme.text_soft", Color::hex(0x525A78));
            style.font_size = 10.5;
            style.font_kind = FontKind::Mono;
            WidgetKind::Kbd {
                keys: String::new(),
            }
        }
        "chip" | "tag" => {
            layout.h = Some(26.0);
            layout.pad_x = 10.0;
            layout.pad_y = 3.0;
            style.radius = CornerRadius::all(999.0);
            style.bg = th_color(bindings, "theme.surface", Color::hex(0xF6F6FC));
            style.border_width = 1.0;
            style.border_color = th_color(bindings, "theme.border", Color::hexa(0x2B325222));
            style.fg = th_color(bindings, "theme.text_soft", Color::hex(0x525A78));
            style.font_size = 11.5;
            style.hover.bg = Some(th_color(bindings, "theme.hover", Color::hex(0xE8EAF8)));
            style.hover.color = Some(th_color(bindings, "theme.text", Color::hex(0x1F2438)));
            style.active_style.bg = Some(th_color(bindings, "theme.primary_dim", Color::hexa(0x6D7AF21F)));
            style.active_style.border_color = Some(th_color(bindings, "theme.primary_border", Color::hexa(0x6D7AF26B)));
            style.active_style.color = Some(th_color(bindings, "theme.primary", Color::hex(0x6D7AF2)));
            style.press.scale = Some(0.96);
            WidgetKind::Chip {
                label: String::new(),
                icon: None,
                dot: false,
                removable: false,
            }
        }
        "callout" | "alert" => {
            layout.pad_x = 16.0;
            layout.pad_y = 13.0;
            layout.gap = 4.0;
            style.radius = CornerRadius::all(11.0);
            style.font_size = 13.0;
            style.fg = th_color(bindings, "theme.text", Color::hex(0x1F2438));
            WidgetKind::Callout {
                title: String::new(),
                description: None,
                variant: "info".to_string(),
                icon: None,
                dismissible: false,
            }
        }
        "spinner" => {
            layout.h = Some(24.0);
            style.fg = th_color(bindings, "theme.primary", Color::hex(0x6D7AF2));
            style.font_size = 12.5;
            WidgetKind::Spinner {
                label: None,
                thickness: 2.1,
            }
        }
        "skeleton" => {
            layout.h = Some(14.0);
            style.radius = CornerRadius::all(7.0);
            style.bg = th_color(bindings, "theme.hover", Color::hex(0xE8EAF8));
            WidgetKind::Skeleton
        }
        "stepper" => {
            style.radius = CornerRadius::all(9.0);
            style.bg = th_color(bindings, "theme.void", Color::hex(0xEFEFF8));
            style.border_color = th_color(bindings, "theme.primary", Color::hex(0x6D7AF2));
            style.fg = th_color(bindings, "theme.text", Color::hex(0x1F2438));
            style.font_size = 12.5;
            WidgetKind::Stepper {
                label: None,
                value: 0.0,
                min: 0.0,
                max: 100.0,
                step: 1.0,
                suffix: None,
                editing_text: None,
            }
        }
        "textarea" => {
            layout.h = Some(104.0);
            layout.pad_x = 12.0;
            layout.pad_y = 10.0;
            style.radius = CornerRadius::all(10.0);
            style.bg = th_color(bindings, "theme.void", Color::hex(0xEFEFF8));
            style.border_color = th_color(bindings, "theme.primary", Color::hex(0x6D7AF2));
            style.fg = th_color(bindings, "theme.text", Color::hex(0x1F2438));
            style.font_size = 12.5;
            style.wrap = true;
            WidgetKind::TextArea {
                value: String::new(),
                placeholder: String::new(),
                cursor: 0,
                select_all: false,
                scroll_y: 0.0,
            }
        }
        "select" => {
            layout.h = Some(36.0);
            style.radius = CornerRadius::all(9.0);
            style.bg = th_color(bindings, "theme.card", Color::hex(0xFFFFFF));
            style.border_width = 1.0;
            style.border_color = th_color(bindings, "theme.border_strong", Color::hexa(0x2B325240));
            style.fg = th_color(bindings, "theme.text", Color::hex(0x1F2438));
            style.font_size = 12.5;
            style.hover.bg = Some(th_color(bindings, "theme.hover", Color::hex(0xE8EAF8)));
            WidgetKind::Select {
                value: String::new(),
                placeholder: "Seçiniz...".to_string(),
                options: Vec::new(),
                searchable: false,
                open: false,
                query: String::new(),
                highlighted: 0,
            }
        }
        "popover" => {
            layout.pad_x = 14.0;
            layout.pad_y = 12.0;
            layout.gap = 8.0;
            style.radius = CornerRadius::all(12.0);
            style.bg = th_color(bindings, "theme.card", Color::hex(0xFFFFFF));
            style.border_width = 1.0;
            style.border_color = th_color(bindings, "theme.border_strong", Color::hexa(0x2B325240));
            style.shadow_blur = 24.0;
            WidgetKind::Popover {
                open: false,
                placement: "bottom".to_string(),
                width: 240.0,
            }
        }
        "context_menu" => {
            style.radius = CornerRadius::all(10.0);
            style.bg = th_color(bindings, "theme.card", Color::hex(0xFFFFFF));
            style.border_width = 1.0;
            style.border_color = th_color(bindings, "theme.border_strong", Color::hexa(0x2B325240));
            style.fg = th_color(bindings, "theme.text", Color::hex(0x1F2438));
            WidgetKind::ContextMenu {
                open: false,
                items: Vec::new(),
                anchor_pos: None,
                highlighted: 0,
            }
        }
        "drawer" => {
            layout.anchor = AnchorKind::Fill;
            layout.blocks_pointer = true;
            layout.pad_x = 22.0;
            layout.pad_y = 20.0;
            layout.gap = 14.0;
            style.bg = th_color(bindings, "theme.panel", Color::hex(0xFFFFFF));
            style.border_width = 1.0;
            style.border_color = th_color(bindings, "theme.border_strong", Color::hexa(0x2B325240));
            style.fg = th_color(bindings, "theme.text", Color::hex(0x1F2438));
            WidgetKind::Drawer {
                open: false,
                side: "right".to_string(),
                title: None,
                panel_size: 360.0,
            }
        }
        "dialog" => {
            layout.anchor = AnchorKind::Fill;
            layout.blocks_pointer = true;
            layout.pad_x = 24.0;
            layout.pad_y = 22.0;
            layout.gap = 14.0;
            style.radius = CornerRadius::all(16.0);
            style.bg = th_color(bindings, "theme.panel", Color::hex(0xFFFFFF));
            style.border_width = 1.0;
            style.border_color = th_color(bindings, "theme.border_strong", Color::hexa(0x2B325240));
            style.fg = th_color(bindings, "theme.text", Color::hex(0x1F2438));
            WidgetKind::Dialog {
                open: false,
                title: None,
                panel_w: 440.0,
                panel_h: None,
            }
        }
        "split_pane" => {
            layout.grow = 1.0;
            WidgetKind::SplitPane {
                vertical: false,
                ratio: 0.28,
                min_first: 150.0,
                min_second: 200.0,
            }
        }
        "tree_view" => {
            layout.grow = 1.0;
            style.fg = th_color(bindings, "theme.text", Color::hex(0x1F2438));
            WidgetKind::TreeView {
                selected: String::new(),
                items: Vec::new(),
                scroll_y: 0.0,
            }
        }
        "breadcrumb" => {
            layout.h = Some(30.0);
            style.fg = th_color(bindings, "theme.text", Color::hex(0x1F2438));
            WidgetKind::Breadcrumb { items: Vec::new() }
        }
        "table" => {
            layout.grow = 1.0;
            style.fg = th_color(bindings, "theme.text", Color::hex(0x1F2438));
            WidgetKind::Table {
                columns: Vec::new(),
                rows: Vec::new(),
                sort_by: None,
                sort_asc: true,
                multi_select: false,
                scroll_y: 0.0,
            }
        }
        "tabs" => {
            layout.h = Some(40.0);
            style.fg = th_color(bindings, "theme.text", Color::hex(0x1F2438));
            WidgetKind::Tabs {
                active_id: String::new(),
                items: Vec::new(),
                addable: false,
            }
        }
        "command_palette" => {
            layout.anchor = AnchorKind::Fill;
            layout.blocks_pointer = true;
            WidgetKind::CommandPalette {
                open: false,
                placeholder: "Komut veya dosya ara...".to_string(),
                items: Vec::new(),
                query: String::new(),
                highlighted: 0,
            }
        }
        "code_view" => {
            layout.grow = 1.0;
            style.font_size = 12.2;
            style.font_kind = FontKind::Mono;
            style.fg = th_color(bindings, "theme.text", Color::hex(0x1F2438));
            WidgetKind::CodeView {
                value: String::new(),
                language: "rust".to_string(),
                active_line: 0,
                cursor: 0,
                editable: true,
                scroll_y: 0.0,
            }
        }
        "status_bar" => {
            layout.h = Some(28.0);
            layout.pad_x = 14.0;
            layout.gap = 12.0;
            layout.align = AlignKind::Center;
            style.bg = th_color(bindings, "theme.panel", Color::hex(0xFFFFFF));
            style.fg = th_color(bindings, "theme.text_soft", Color::hex(0x525A78));
            WidgetKind::Row
        }
        "color_picker" => {
            layout.h = Some(228.0);
            let c = th_color(bindings, "theme.primary", Color::hex(0x6D7AF2));
            let (h, s, v) = rgb_to_hsv(c);
            WidgetKind::ColorPicker {
                color: c,
                h,
                s,
                v,
                a: c.a,
                swatches: Vec::new(),
            }
        }
        "scrub" => {
            layout.h = Some(30.0);
            WidgetKind::Scrub {
                label: None,
                value: 0.0,
                min: -100000.0,
                max: 100000.0,
                step: 0.5,
                suffix: None,
            }
        }
        "vec2" => {
            layout.h = Some(30.0);
            WidgetKind::Vec2Input {
                label: None,
                values: [0.0, 0.0],
                step: 0.25,
                suffix: None,
            }
        }
        "vec3" => {
            layout.h = Some(30.0);
            WidgetKind::Vec3Input {
                label: None,
                values: [0.0, 0.0, 0.0],
                step: 0.25,
                suffix: None,
            }
        }
        "layer_list" => {
            layout.grow = 1.0;
            WidgetKind::LayerList {
                selected: String::new(),
                items: Vec::new(),
                scroll_y: 0.0,
            }
        }
        "property_grid" => {
            layout.pad_x = 12.0;
            layout.pad_y = 10.0;
            layout.gap = 6.0;
            WidgetKind::PropertyGrid {
                title: "Özellikler".to_string(),
                icon: None,
                expanded: true,
            }
        }
        "timeline" => {
            layout.h = Some(156.0);
            WidgetKind::Timeline {
                frame: 0.0,
                duration: 120.0,
                playing: false,
                tracks: Vec::new(),
            }
        }
        "toolbar" => {
            layout.w = Some(46.0);
            WidgetKind::Toolbar {
                active_id: String::new(),
                vertical: true,
                items: Vec::new(),
            }
        }
        "console" | "log_view" => {
            layout.grow = 1.0;
            WidgetKind::Console {
                items: Vec::new(),
                filter: "all".to_string(),
                scroll_y: 0.0,
            }
        }
        _ => WidgetKind::Surface,
    }
}

/// Refreshes ONLY non-explicit (theme-default) visual tokens so static author overrides
/// like `button { bg: #FF0000 }` are NEVER overwritten when switching themes!
fn refresh_theme_defaults(n: &mut UiNode, bindings: &Bindings) {
    match n.widget {
        WidgetKind::Divider => {
            if !n.has_explicit("bg") {
                n.style.bg = th_color(bindings, "theme.border", Color::hexa(0xCAD3F51A));
            }
        }
        WidgetKind::Segmented => {
            if !n.has_explicit("bg") {
                n.style.bg = th_color(bindings, "theme.void", Color::hex(0x161720));
            }
            if !n.has_explicit("border_color") {
                n.style.border_color = th_color(bindings, "theme.border", Color::hexa(0xCAD3F51A));
            }
            if !n.has_explicit("active.bg") {
                n.style.active_style.bg = Some(th_color(bindings, "theme.card", Color::hex(0x272A3C)));
            }
            if !n.has_explicit("active.border_color") {
                n.style.active_style.border_color = Some(th_color(
                    bindings,
                    "theme.border_strong",
                    Color::hexa(0xCAD3F533),
                ));
            }
        }
        WidgetKind::Button { .. } if !n.in_segmented => {
            if !n.has_explicit("bg") {
                n.style.bg = th_color(bindings, "theme.card", Color::hex(0xFFFFFF));
            }
            if !n.has_explicit("border_color") {
                n.style.border_color = th_color(bindings, "theme.border", Color::hexa(0x2E34541C));
            }
            if !n.has_explicit("highlight") {
                n.style.highlight = bindings.theme().elevation.button_highlight;
            }
            if !n.has_explicit("color") {
                n.style.fg = th_color(bindings, "theme.text", Color::hex(0x1F2438));
            }
            if !n.has_explicit("hover.bg") {
                n.style.hover.bg = Some(th_color(bindings, "theme.hover", Color::hex(0xEAEAF7)));
            }
            if !n.has_explicit("hover.border_color") {
                n.style.hover.border_color = Some(th_color(
                    bindings,
                    "theme.border_strong",
                    Color::hexa(0x2E345434),
                ));
            }
        }
        WidgetKind::IconButton { .. } => {
            if !n.has_explicit("color") {
                n.style.fg = th_color(bindings, "theme.text_soft", Color::hex(0xA6ADC8));
            }
            if !n.has_explicit("hover.bg") {
                n.style.hover.bg = Some(th_color(bindings, "theme.hover", Color::hex(0x31354B)));
            }
            if !n.has_explicit("hover.color") {
                n.style.hover.color = Some(th_color(bindings, "theme.text", Color::hex(0xE8ECFC)));
            }
        }
        WidgetKind::Badge { .. } => {
            if !n.has_explicit("bg") {
                n.style.bg = th_color(bindings, "theme.card", Color::hex(0x272A3C));
            }
            if !n.has_explicit("color") {
                n.style.fg = th_color(bindings, "theme.text_soft", Color::hex(0xA6ADC8));
            }
        }
        WidgetKind::Toggle { .. } => {
            if !n.has_explicit("bg") {
                n.style.bg = th_color(bindings, "theme.active", Color::hex(0x353A54));
            }
            if !n.has_explicit("border_color") {
                n.style.border_color = th_color(bindings, "theme.primary", Color::hex(0xB4BEFE));
            }
            if !n.has_explicit("color") {
                n.style.fg = th_color(bindings, "theme.text_soft", Color::hex(0xA6ADC8));
            }
        }
        WidgetKind::Checkbox { .. } | WidgetKind::Radio { .. } => {
            if !n.has_explicit("bg") {
                n.style.bg = th_color(bindings, "theme.void", Color::hex(0x11121A));
            }
            if !n.has_explicit("border_color") {
                n.style.border_color = th_color(bindings, "theme.primary", Color::hex(0xB4BEFE));
            }
            if !n.has_explicit("color") {
                n.style.fg = th_color(bindings, "theme.text_soft", Color::hex(0xA6ADC8));
            }
        }
        WidgetKind::Slider { .. } | WidgetKind::Progress { .. } => {
            if !n.has_explicit("bg") {
                n.style.bg = th_color(bindings, "theme.active", Color::hex(0x3B405A));
            }
            if !n.has_explicit("border_color") {
                n.style.border_color = th_color(bindings, "theme.primary", Color::hex(0xB4BEFE));
            }
            if !n.has_explicit("color") {
                n.style.fg = th_color(bindings, "theme.text", Color::hex(0xE8ECFC));
            }
        }
        WidgetKind::RingProgress { .. } => {
            if !n.has_explicit("bg") {
                n.style.bg = th_color(bindings, "theme.border", Color::hexa(0xCAD3F522));
            }
            if !n.has_explicit("color") {
                n.style.fg = th_color(bindings, "theme.primary", Color::hex(0xB4BEFE));
            }
        }
        WidgetKind::TextInput { .. } => {
            if !n.has_explicit("bg") {
                n.style.bg = th_color(bindings, "theme.void", Color::hex(0x161720));
            }
            if !n.has_explicit("border_color") {
                n.style.border_color = th_color(bindings, "theme.primary", Color::hex(0xB4BEFE));
            }
            if !n.has_explicit("color") {
                n.style.fg = th_color(bindings, "theme.text", Color::hex(0xE8ECFC));
            }
        }
        WidgetKind::Text { .. } | WidgetKind::Icon { .. } => {
            if !n.has_explicit("color") {
                n.style.fg = th_color(bindings, "theme.text", Color::hex(0x1F2438));
            }
        }
        WidgetKind::Kbd { .. } => {
            if !n.has_explicit("bg") {
                n.style.bg = th_color(bindings, "theme.surface", Color::hex(0xF6F6FC));
            }
            if !n.has_explicit("border_color") {
                n.style.border_color = th_color(bindings, "theme.border_strong", Color::hexa(0x2B325240));
            }
            if !n.has_explicit("color") {
                n.style.fg = th_color(bindings, "theme.text_soft", Color::hex(0x525A78));
            }
        }
        WidgetKind::Chip { .. } => {
            if !n.has_explicit("bg") {
                n.style.bg = th_color(bindings, "theme.surface", Color::hex(0xF6F6FC));
            }
            if !n.has_explicit("border_color") {
                n.style.border_color = th_color(bindings, "theme.border", Color::hexa(0x2B325222));
            }
            if !n.has_explicit("color") {
                n.style.fg = th_color(bindings, "theme.text_soft", Color::hex(0x525A78));
            }
            if !n.has_explicit("hover.bg") {
                n.style.hover.bg = Some(th_color(bindings, "theme.hover", Color::hex(0xE8EAF8)));
            }
            if !n.has_explicit("hover.color") {
                n.style.hover.color = Some(th_color(bindings, "theme.text", Color::hex(0x1F2438)));
            }
            if !n.has_explicit("active.bg") {
                n.style.active_style.bg = Some(th_color(bindings, "theme.primary_dim", Color::hexa(0x6D7AF21F)));
            }
            if !n.has_explicit("active.border_color") {
                n.style.active_style.border_color = Some(th_color(bindings, "theme.primary_border", Color::hexa(0x6D7AF26B)));
            }
            if !n.has_explicit("active.color") {
                n.style.active_style.color = Some(th_color(bindings, "theme.primary", Color::hex(0x6D7AF2)));
            }
        }
        WidgetKind::Callout { .. } => {
            if !n.has_explicit("color") {
                n.style.fg = th_color(bindings, "theme.text", Color::hex(0x1F2438));
            }
        }
        WidgetKind::Spinner { .. } => {
            if !n.has_explicit("color") {
                n.style.fg = th_color(bindings, "theme.primary", Color::hex(0x6D7AF2));
            }
        }
        WidgetKind::Skeleton => {
            if !n.has_explicit("bg") {
                n.style.bg = th_color(bindings, "theme.hover", Color::hex(0xE8EAF8));
            }
        }
        WidgetKind::Stepper { .. } | WidgetKind::TextArea { .. } => {
            if !n.has_explicit("bg") {
                n.style.bg = th_color(bindings, "theme.void", Color::hex(0xEFEFF8));
            }
            if !n.has_explicit("border_color") {
                n.style.border_color = th_color(bindings, "theme.primary", Color::hex(0x6D7AF2));
            }
            if !n.has_explicit("color") {
                n.style.fg = th_color(bindings, "theme.text", Color::hex(0x1F2438));
            }
        }
        WidgetKind::Select { .. } => {
            if !n.has_explicit("bg") {
                n.style.bg = th_color(bindings, "theme.card", Color::hex(0xFFFFFF));
            }
            if !n.has_explicit("border_color") {
                n.style.border_color = th_color(bindings, "theme.border_strong", Color::hexa(0x2B325240));
            }
            if !n.has_explicit("color") {
                n.style.fg = th_color(bindings, "theme.text", Color::hex(0x1F2438));
            }
            if !n.has_explicit("hover.bg") {
                n.style.hover.bg = Some(th_color(bindings, "theme.hover", Color::hex(0xE8EAF8)));
            }
        }
        WidgetKind::Popover { .. } | WidgetKind::ContextMenu { .. } => {
            if !n.has_explicit("bg") {
                n.style.bg = th_color(bindings, "theme.card", Color::hex(0xFFFFFF));
            }
            if !n.has_explicit("border_color") {
                n.style.border_color = th_color(bindings, "theme.border_strong", Color::hexa(0x2B325240));
            }
            if !n.has_explicit("color") {
                n.style.fg = th_color(bindings, "theme.text", Color::hex(0x1F2438));
            }
        }
        WidgetKind::Drawer { .. } | WidgetKind::Dialog { .. } => {
            if !n.has_explicit("bg") {
                n.style.bg = th_color(bindings, "theme.panel", Color::hex(0xFFFFFF));
            }
            if !n.has_explicit("border_color") {
                n.style.border_color = th_color(bindings, "theme.border_strong", Color::hexa(0x2B325240));
            }
            if !n.has_explicit("color") {
                n.style.fg = th_color(bindings, "theme.text", Color::hex(0x1F2438));
            }
        }
        _ => {}
    }
}

fn apply_primary_arg(widget: &mut WidgetKind, v: &UiValue) {
    match widget {
        WidgetKind::Button { label, .. } => *label = v.to_display_string(),
        WidgetKind::IconButton { icon } => *icon = v.to_display_string(),
        WidgetKind::Text { content } => *content = v.to_display_string(),
        WidgetKind::Badge { content, .. } => *content = v.to_display_string(),
        WidgetKind::Icon { name } => *name = v.to_display_string(),
        WidgetKind::Swatch { color } => {
            if let Some(c) = v.as_color() {
                *color = c;
            }
        }
        WidgetKind::Image { texture } => *texture = v.as_texture(),
        WidgetKind::Viewport { name } => *name = v.to_display_string(),
        WidgetKind::Toggle { checked, .. } => *checked = v.as_bool(),
        WidgetKind::Checkbox { checked, .. } => *checked = v.as_bool(),
        WidgetKind::Radio { selected, .. } => *selected = v.as_bool(),
        WidgetKind::Slider { value, .. } => *value = v.as_f32().unwrap_or(0.0),
        WidgetKind::Progress { value, .. } => *value = v.as_f32().unwrap_or(0.0),
        WidgetKind::RingProgress { value, .. } => *value = v.as_f32().unwrap_or(0.0),
        WidgetKind::TextInput { value, cursor, .. } => {
            let next = v.to_display_string();
            if *value != next {
                let char_len = next.chars().count();
                *value = next;
                *cursor = (*cursor).min(char_len);
            }
        }
        WidgetKind::Kbd { keys } => *keys = v.to_display_string(),
        WidgetKind::Chip { label, .. } => *label = v.to_display_string(),
        WidgetKind::Callout { title, .. } => *title = v.to_display_string(),
        WidgetKind::Spinner { label, .. } => {
            let s = v.to_display_string();
            *label = if s.is_empty() { None } else { Some(s) };
        }
        WidgetKind::Stepper { value, .. } => *value = v.as_f32().unwrap_or(0.0),
        WidgetKind::TextArea { value, cursor, .. } => {
            let next = v.to_display_string();
            if *value != next {
                let char_len = next.chars().count();
                *value = next;
                *cursor = (*cursor).min(char_len);
            }
        }
        WidgetKind::Select { value, .. } => *value = v.to_display_string(),
        WidgetKind::TreeView { selected, .. } => *selected = v.to_display_string(),
        WidgetKind::Tabs { active_id, .. } => *active_id = v.to_display_string(),
        WidgetKind::CodeView { value, cursor, .. } => {
            let next = v.to_display_string();
            if *value != next {
                let len = next.chars().count();
                *value = next;
                *cursor = (*cursor).min(len);
            }
        }
        WidgetKind::ColorPicker {
            color,
            h,
            s,
            v: val,
            a,
            ..
        } => {
            if let Some(c) = v.as_color() {
                if *color != c {
                    let (nh, ns, nv) = rgb_to_hsv(c);
                    *color = c;
                    *h = nh;
                    *s = ns;
                    *val = nv;
                    *a = c.a;
                }
            }
        }
        WidgetKind::Scrub { value, .. } => *value = v.as_f32().unwrap_or(0.0),
        WidgetKind::Vec2Input { values, .. } => {
            if let UiValue::Tuple(t) = v {
                if let Some(x) = t.first().and_then(UiValue::as_f32) {
                    values[0] = x;
                }
                if let Some(y) = t.get(1).and_then(UiValue::as_f32) {
                    values[1] = y;
                }
            }
        }
        WidgetKind::Vec3Input { values, .. } => {
            if let UiValue::Tuple(t) = v {
                if let Some(x) = t.first().and_then(UiValue::as_f32) {
                    values[0] = x;
                }
                if let Some(y) = t.get(1).and_then(UiValue::as_f32) {
                    values[1] = y;
                }
                if let Some(z) = t.get(2).and_then(UiValue::as_f32) {
                    values[2] = z;
                }
            }
        }
        WidgetKind::LayerList { selected, .. } => *selected = v.to_display_string(),
        WidgetKind::PropertyGrid { title, .. } => *title = v.to_display_string(),
        WidgetKind::Timeline { frame, .. } => *frame = v.as_f32().unwrap_or(0.0),
        WidgetKind::Toolbar { active_id, .. } => *active_id = v.to_display_string(),
        WidgetKind::Drawer { title, .. } | WidgetKind::Dialog { title, .. } => {
            let s = v.to_display_string();
            *title = if s.is_empty() { None } else { Some(s) };
        }
        WidgetKind::Custom { widget, .. } => widget.set_primary_arg(v),
        _ => {}
    }
}

fn apply_property(n: &mut UiNode, name: &str, v: &UiValue) {
    match name {
        "w" | "width" => n.layout.w = v.as_f32(),
        "h" | "height" => n.layout.h = v.as_f32(),
        "min_w" => n.layout.min_w = v.as_f32().unwrap_or(0.0),
        "min_h" => n.layout.min_h = v.as_f32().unwrap_or(0.0),
        "grow" => n.layout.grow = v.as_f32().unwrap_or(0.0),
        "gap" => n.layout.gap = v.as_f32().unwrap_or(0.0),
        "padding" | "pad" => {
            if let Some((px, py)) = v.as_tuple2() {
                n.layout.pad_x = px;
                n.layout.pad_y = py;
            }
        }
        "cols" => n.layout.cols = v.as_f32().unwrap_or(4.0).max(1.0) as usize,
        "row_h" => n.layout.row_h = v.as_f32().unwrap_or(24.0),
        "align" => {
            n.layout.align = match v.as_str() {
                Some("center") => AlignKind::Center,
                Some("end") | Some("right") | Some("bottom") => AlignKind::End,
                Some("stretch") => AlignKind::Stretch,
                _ => AlignKind::Start,
            };
            n.style.text_align = n.layout.align;
        }
        "anchor" => {
            n.layout.anchor = match v.as_str() {
                Some("top_left") => AnchorKind::TopLeft,
                Some("top_center") => AnchorKind::TopCenter,
                Some("top_right") => AnchorKind::TopRight,
                Some("center_left") => AnchorKind::CenterLeft,
                Some("center") => AnchorKind::Center,
                Some("center_right") => AnchorKind::CenterRight,
                Some("bottom_left") => AnchorKind::BottomLeft,
                Some("bottom_center") => AnchorKind::BottomCenter,
                Some("bottom_right") => AnchorKind::BottomRight,
                _ => AnchorKind::Fill,
            };
        }
        "offset" => {
            if let Some(o) = v.as_tuple2() {
                n.layout.offset = o;
            }
        }
        "clip" => n.layout.clip = v.as_bool(),
        "scrollable" => {
            n.layout.scrollable = v.as_bool();
            if n.layout.scrollable {
                n.layout.clip = true;
                if matches!(n.control_anim, ControlAnim::None) {
                    n.control_anim = ControlAnim::scroll();
                }
            }
        }
        "smooth_h" => {
            n.layout.smooth_h = v.as_bool();
            if n.layout.smooth_h && matches!(n.control_anim, ControlAnim::None) {
                n.control_anim = ControlAnim::smooth_height();
            }
        }
        "modal" | "blocks_pointer" => n.layout.blocks_pointer = v.as_bool(),
        "window_button" => {
            n.layout.window_role = match v.as_str() {
                Some("minimize") => Some(HitTestRegion::MinimizeButton),
                Some("maximize") => Some(HitTestRegion::MaximizeButton),
                Some("close") => Some(HitTestRegion::CloseButton),
                _ => None,
            };
        }
        "draggable" => n.layout.draggable = Some(v.as_bool()),
        "disabled" => n.style.disabled = v.as_bool(),
        "bg" => {
            if let Some(c) = v.as_color() {
                n.style.bg = c;
            }
        }
        "bg_end" => {
            n.style.bg_end = v.as_color();
        }
        "gradient_angle" => {
            n.style.gradient_angle = v.as_f32().unwrap_or(180.0);
        }
        "border" => {
            if let UiValue::Tuple(t) = v {
                if let Some(w) = t.first().and_then(UiValue::as_f32) {
                    n.style.border_width = w;
                }
                if let Some(c) = t.get(1).and_then(UiValue::as_color) {
                    n.style.border_color = c;
                }
            } else if let Some(c) = v.as_color() {
                n.style.border_width = 1.0;
                n.style.border_color = c;
            }
        }
        "border_width" => n.style.border_width = v.as_f32().unwrap_or(0.0),
        "border_color" => {
            if let Some(c) = v.as_color() {
                n.style.border_color = c;
            }
        }
        "radius" => {
            if let Some(r) = v.as_corner_radius() {
                n.style.radius = r;
            }
        }
        "shadow" => n.style.shadow_blur = v.as_f32().unwrap_or(0.0),
        "grain" => n.style.grain = v.as_f32().unwrap_or(0.0),
        "highlight" => n.style.highlight = v.as_f32().unwrap_or(0.0),
        "icon" => {
            let s = v.to_display_string();
            let opt = if s.is_empty() { None } else { Some(s) };
            match &mut n.widget {
                WidgetKind::Button { icon, .. }
                | WidgetKind::TextInput { icon, .. }
                | WidgetKind::Chip { icon, .. }
                | WidgetKind::Callout { icon, .. }
                | WidgetKind::PropertyGrid { icon, .. } => *icon = opt,
                _ => {}
            }
        }
        "loading" => {
            if let WidgetKind::Button { loading, .. } = &mut n.widget {
                *loading = v.as_bool();
            }
        }
        "dot" => {
            match &mut n.widget {
                WidgetKind::Badge { dot, .. } | WidgetKind::Chip { dot, .. } => *dot = v.as_bool(),
                _ => {}
            }
        }
        "removable" => {
            if let WidgetKind::Chip { removable, .. } = &mut n.widget {
                *removable = v.as_bool();
            }
        }
        "selected" => {
            n.style.active = v.as_bool();
        }
        "variant" => {
            if let WidgetKind::Callout { variant, .. } = &mut n.widget {
                *variant = v.to_display_string();
            }
        }
        "description" | "desc" => {
            if let WidgetKind::Callout { description, .. } = &mut n.widget {
                let s = v.to_display_string();
                *description = if s.is_empty() { None } else { Some(s) };
            }
        }
        "dismissible" => {
            if let WidgetKind::Callout { dismissible, .. } = &mut n.widget {
                *dismissible = v.as_bool();
            }
        }
        "suffix" => {
            let s = v.to_display_string();
            let opt = if s.is_empty() { None } else { Some(s) };
            match &mut n.widget {
                WidgetKind::Stepper { suffix, .. }
                | WidgetKind::Scrub { suffix, .. }
                | WidgetKind::Vec2Input { suffix, .. }
                | WidgetKind::Vec3Input { suffix, .. } => *suffix = opt,
                _ => {}
            }
        }
        "searchable" => {
            if let WidgetKind::Select { searchable, .. } = &mut n.widget {
                *searchable = v.as_bool();
            }
        }
        "options" => {
            if let (WidgetKind::Select { options, .. }, UiValue::List(list)) = (&mut n.widget, v) {
                *options = list
                    .iter()
                    .map(|m| {
                        let label = m
                            .get("label")
                            .or_else(|| m.get("title"))
                            .map(UiValue::to_display_string)
                            .unwrap_or_default();
                        let value = m
                            .get("value")
                            .map(UiValue::to_display_string)
                            .unwrap_or_else(|| label.clone());
                        let icon = m
                            .get("icon")
                            .map(UiValue::to_display_string)
                            .filter(|s| !s.is_empty());
                        let description = m
                            .get("description")
                            .or_else(|| m.get("desc"))
                            .map(UiValue::to_display_string)
                            .filter(|s| !s.is_empty());
                        SelectOption {
                            label,
                            value,
                            icon,
                            description,
                        }
                    })
                    .collect();
            }
        }
        "items" => {
            if let UiValue::List(list) = v {
                match &mut n.widget {
                    WidgetKind::ContextMenu { items, .. } => {
                        *items = list
                            .iter()
                            .map(|m| {
                                let separator = m.get("separator").is_some_and(UiValue::as_bool);
                                let label = m
                                    .get("label")
                                    .or_else(|| m.get("title"))
                                    .map(UiValue::to_display_string)
                                    .unwrap_or_default();
                                let value = m
                                    .get("value")
                                    .map(UiValue::to_display_string)
                                    .unwrap_or_else(|| label.clone());
                                let icon = m
                                    .get("icon")
                                    .map(UiValue::to_display_string)
                                    .filter(|s| !s.is_empty());
                                let shortcut = m
                                    .get("shortcut")
                                    .map(UiValue::to_display_string)
                                    .filter(|s| !s.is_empty());
                                let danger = m.get("danger").is_some_and(UiValue::as_bool);
                                let disabled = m.get("disabled").is_some_and(UiValue::as_bool);
                                MenuItem {
                                    label,
                                    value,
                                    icon,
                                    shortcut,
                                    danger,
                                    separator,
                                    disabled,
                                }
                            })
                            .collect();
                    }
                    WidgetKind::TreeView { items, .. } => {
                        *items = list
                            .iter()
                            .map(|m| {
                                let label = m
                                    .get("label")
                                    .or_else(|| m.get("name"))
                                    .map(UiValue::to_display_string)
                                    .unwrap_or_default();
                                let id = m
                                    .get("id")
                                    .or_else(|| m.get("path"))
                                    .map(UiValue::to_display_string)
                                    .unwrap_or_else(|| label.clone());
                                let depth = m
                                    .get("depth")
                                    .and_then(UiValue::as_f64)
                                    .unwrap_or(0.0)
                                    .max(0.0) as usize;
                                let is_dir = m.get("is_dir").is_some_and(UiValue::as_bool);
                                let expanded = m.get("expanded").is_some_and(UiValue::as_bool);
                                let icon = m
                                    .get("icon")
                                    .map(UiValue::to_display_string)
                                    .filter(|s| !s.is_empty());
                                let badge = m
                                    .get("badge")
                                    .map(UiValue::to_display_string)
                                    .filter(|s| !s.is_empty());
                                TreeItem {
                                    id,
                                    label,
                                    depth,
                                    is_dir,
                                    expanded,
                                    icon,
                                    badge,
                                }
                            })
                            .collect();
                    }
                    WidgetKind::Breadcrumb { items } => {
                        *items = list
                            .iter()
                            .map(|m| {
                                let label = m
                                    .get("label")
                                    .map(UiValue::to_display_string)
                                    .unwrap_or_default();
                                let value = m
                                    .get("value")
                                    .map(UiValue::to_display_string)
                                    .unwrap_or_else(|| label.clone());
                                let icon = m
                                    .get("icon")
                                    .map(UiValue::to_display_string)
                                    .filter(|s| !s.is_empty());
                                CrumbItem { label, value, icon }
                            })
                            .collect();
                    }
                    WidgetKind::Tabs { items, .. } => {
                        *items = list
                            .iter()
                            .map(|m| {
                                let label = m
                                    .get("label")
                                    .or_else(|| m.get("title"))
                                    .map(UiValue::to_display_string)
                                    .unwrap_or_default();
                                let id = m
                                    .get("id")
                                    .map(UiValue::to_display_string)
                                    .unwrap_or_else(|| label.clone());
                                let icon = m
                                    .get("icon")
                                    .map(UiValue::to_display_string)
                                    .filter(|s| !s.is_empty());
                                let dirty = m.get("dirty").is_some_and(UiValue::as_bool);
                                let closable = m
                                    .get("closable")
                                    .map(UiValue::as_bool)
                                    .unwrap_or(true);
                                TabItem {
                                    id,
                                    label,
                                    icon,
                                    dirty,
                                    closable,
                                }
                            })
                            .collect();
                    }
                    WidgetKind::CommandPalette { items, .. } => {
                        *items = list
                            .iter()
                            .map(|m| {
                                let label = m
                                    .get("label")
                                    .or_else(|| m.get("title"))
                                    .map(UiValue::to_display_string)
                                    .unwrap_or_default();
                                let id = m
                                    .get("id")
                                    .map(UiValue::to_display_string)
                                    .unwrap_or_else(|| label.clone());
                                let category = m
                                    .get("category")
                                    .map(UiValue::to_display_string)
                                    .filter(|s| !s.is_empty());
                                let icon = m
                                    .get("icon")
                                    .map(UiValue::to_display_string)
                                    .filter(|s| !s.is_empty());
                                let shortcut = m
                                    .get("shortcut")
                                    .map(UiValue::to_display_string)
                                    .filter(|s| !s.is_empty());
                                CommandItem {
                                    id,
                                    label,
                                    category,
                                    icon,
                                    shortcut,
                                }
                            })
                            .collect();
                    }
                    WidgetKind::LayerList { items, .. } => {
                        *items = list
                            .iter()
                            .enumerate()
                            .map(|(i, m)| {
                                let name = m
                                    .get("name")
                                    .or_else(|| m.get("label"))
                                    .map(UiValue::to_display_string)
                                    .unwrap_or_else(|| format!("Katman {}", i + 1));
                                let id = m
                                    .get("id")
                                    .map(UiValue::to_display_string)
                                    .unwrap_or_else(|| name.clone());
                                let visible = m.get("visible").map(UiValue::as_bool).unwrap_or(true);
                                let locked = m.get("locked").is_some_and(UiValue::as_bool);
                                let opacity = m
                                    .get("opacity")
                                    .and_then(UiValue::as_f32)
                                    .unwrap_or(1.0)
                                    .clamp(0.0, 1.0);
                                let color = m.get("color").and_then(UiValue::as_color);
                                let icon = m
                                    .get("icon")
                                    .map(UiValue::to_display_string)
                                    .filter(|s| !s.is_empty());
                                LayerItem {
                                    id,
                                    name,
                                    visible,
                                    locked,
                                    opacity,
                                    color,
                                    icon,
                                }
                            })
                            .collect();
                    }
                    WidgetKind::Toolbar { items, .. } => {
                        *items = list
                            .iter()
                            .map(|m| {
                                let separator = m.get("separator").is_some_and(UiValue::as_bool);
                                let id = m
                                    .get("id")
                                    .map(UiValue::to_display_string)
                                    .unwrap_or_default();
                                let icon = m
                                    .get("icon")
                                    .map(UiValue::to_display_string)
                                    .unwrap_or_else(|| id.clone());
                                let tooltip = m
                                    .get("tooltip")
                                    .map(UiValue::to_display_string)
                                    .filter(|s| !s.is_empty());
                                let shortcut = m
                                    .get("shortcut")
                                    .map(UiValue::to_display_string)
                                    .filter(|s| !s.is_empty());
                                ToolItem {
                                    id,
                                    icon,
                                    tooltip,
                                    shortcut,
                                    separator,
                                }
                            })
                            .collect();
                    }
                    WidgetKind::Console { items, .. } => {
                        *items = list
                            .iter()
                            .map(|m| {
                                let level = m
                                    .get("level")
                                    .map(UiValue::to_display_string)
                                    .unwrap_or_else(|| "info".to_string());
                                let time = m
                                    .get("time")
                                    .map(UiValue::to_display_string)
                                    .unwrap_or_default();
                                let source = m
                                    .get("source")
                                    .map(UiValue::to_display_string)
                                    .filter(|s| !s.is_empty());
                                let message = m
                                    .get("message")
                                    .map(UiValue::to_display_string)
                                    .unwrap_or_default();
                                LogEntry {
                                    level,
                                    time,
                                    source,
                                    message,
                                }
                            })
                            .collect();
                    }
                    _ => {}
                }
            }
        }
        "tracks" => {
            if let (WidgetKind::Timeline { tracks, .. }, UiValue::List(list)) = (&mut n.widget, v) {
                *tracks = list
                    .iter()
                    .map(|m| {
                        let name = m
                            .get("name")
                            .map(UiValue::to_display_string)
                            .unwrap_or_default();
                        let color = m
                            .get("color")
                            .and_then(UiValue::as_color)
                            .unwrap_or(Color::hex(0x6D7AF2));
                        let kf_str = m
                            .get("keyframes")
                            .map(UiValue::to_display_string)
                            .unwrap_or_default();
                        let keyframes = kf_str
                            .split(',')
                            .filter_map(|raw| {
                                let part = raw.trim();
                                if part.is_empty() {
                                    return None;
                                }
                                let (frame_s, kind_s) = match part.split_once(':') {
                                    Some((f, k)) => (f.trim(), k.trim().to_ascii_lowercase()),
                                    None => (part, String::new()),
                                };
                                let frame = frame_s.parse::<f32>().ok()?;
                                let kind = match kind_s.as_str() {
                                    "circle" | "smooth" | "ease" | "bezier" => KeyframeKind::Circle,
                                    "square" | "hold" | "step" => KeyframeKind::Square,
                                    "triangle" | "spring" | "bounce" => KeyframeKind::Triangle,
                                    _ => KeyframeKind::Diamond,
                                };
                                Some(KeyframePoint { frame, kind })
                            })
                            .collect();
                        TimelineTrack {
                            name,
                            color,
                            keyframes,
                        }
                    })
                    .collect();
            }
        }
        "swatches" => {
            if let (WidgetKind::ColorPicker { swatches, .. }, UiValue::List(list)) = (&mut n.widget, v) {
                *swatches = list
                    .iter()
                    .filter_map(|m| m.get("color").and_then(UiValue::as_color))
                    .collect();
            }
        }
        "duration" => {
            if let WidgetKind::Timeline { duration, .. } = &mut n.widget {
                *duration = v.as_f32().unwrap_or(120.0).max(1.0);
            }
        }
        "playing" => {
            if let WidgetKind::Timeline { playing, .. } = &mut n.widget {
                *playing = v.as_bool();
            }
        }
        "expanded" => {
            let is_exp = v.as_bool();
            if let WidgetKind::PropertyGrid { expanded, .. } = &mut n.widget {
                *expanded = is_exp;
            } else {
                n.layout.smooth_expanded = Some(is_exp);
                if n.layout.smooth_h && matches!(n.control_anim, ControlAnim::None) {
                    n.control_anim = ControlAnim::smooth_height();
                }
            }
        }
        "filter" => {
            if let WidgetKind::Console { filter, .. } = &mut n.widget {
                *filter = v.to_display_string();
            }
        }
        "columns" => {
            if let (WidgetKind::Table { columns, .. }, UiValue::List(list)) = (&mut n.widget, v) {
                *columns = list
                    .iter()
                    .map(|m| {
                        let key = m
                            .get("key")
                            .map(UiValue::to_display_string)
                            .unwrap_or_default();
                        let label = m
                            .get("label")
                            .map(UiValue::to_display_string)
                            .unwrap_or_else(|| key.clone());
                        let width = m.get("width").and_then(UiValue::as_f32);
                        let align_right = m
                            .get("align")
                            .and_then(UiValue::as_str)
                            .is_some_and(|a| a == "right" || a == "end");
                        TableColumn {
                            key,
                            label,
                            width,
                            align_right,
                        }
                    })
                    .collect();
            }
        }
        "rows" => {
            if let (WidgetKind::Table { rows, .. }, UiValue::List(list)) = (&mut n.widget, v) {
                *rows = list
                    .iter()
                    .enumerate()
                    .map(|(i, m)| {
                        let id = m
                            .get("id")
                            .map(UiValue::to_display_string)
                            .unwrap_or_else(|| i.to_string());
                        let selected = m.get("selected").is_some_and(UiValue::as_bool);
                        let icon = m
                            .get("icon")
                            .map(UiValue::to_display_string)
                            .filter(|s| !s.is_empty());
                        let mut cells = HashMap::new();
                        for (k, val) in m {
                            if k != "selected" && k != "icon" {
                                cells.insert(k.clone(), val.to_display_string());
                            }
                        }
                        TableRow {
                            id,
                            cells,
                            selected,
                            icon,
                        }
                    })
                    .collect();
            }
        }
        "direction" => {
            let is_vert = matches!(v.as_str(), Some("vertical") | Some("v"));
            match &mut n.widget {
                WidgetKind::SplitPane { vertical, .. } => *vertical = is_vert,
                WidgetKind::Toolbar { vertical, .. } => *vertical = is_vert,
                _ => {}
            }
        }
        "ratio" => {
            if let WidgetKind::SplitPane { ratio, .. } = &mut n.widget {
                *ratio = v.as_f32().unwrap_or(0.28).clamp(0.05, 0.95);
            }
        }
        "min_first" => {
            if let WidgetKind::SplitPane { min_first, .. } = &mut n.widget {
                *min_first = v.as_f32().unwrap_or(150.0).max(40.0);
            }
        }
        "min_second" => {
            if let WidgetKind::SplitPane { min_second, .. } = &mut n.widget {
                *min_second = v.as_f32().unwrap_or(200.0).max(40.0);
            }
        }
        "sort_by" => {
            if let WidgetKind::Table { sort_by, .. } = &mut n.widget {
                let s = v.to_display_string();
                *sort_by = if s.is_empty() { None } else { Some(s) };
            }
        }
        "sort_asc" => {
            if let WidgetKind::Table { sort_asc, .. } = &mut n.widget {
                *sort_asc = v.as_bool();
            }
        }
        "multi_select" => {
            if let WidgetKind::Table { multi_select, .. } = &mut n.widget {
                *multi_select = v.as_bool();
            }
        }
        "addable" => {
            if let WidgetKind::Tabs { addable, .. } = &mut n.widget {
                *addable = v.as_bool();
            }
        }
        "language" | "lang" => {
            if let WidgetKind::CodeView { language, .. } = &mut n.widget {
                *language = v.to_display_string();
            }
        }
        "active_line" => {
            if let WidgetKind::CodeView { active_line, .. } = &mut n.widget {
                *active_line = v.as_f64().unwrap_or(0.0).max(0.0) as usize;
            }
        }
        "editable" => {
            if let WidgetKind::CodeView { editable, .. } = &mut n.widget {
                *editable = v.as_bool();
            }
        }
        "open" => {
            let is_open = v.as_bool();
            match &mut n.widget {
                WidgetKind::Select { open, .. }
                | WidgetKind::Popover { open, .. }
                | WidgetKind::ContextMenu { open, .. }
                | WidgetKind::Drawer { open, .. }
                | WidgetKind::Dialog { open, .. } => *open = is_open,
                WidgetKind::CommandPalette {
                    open,
                    query,
                    highlighted,
                    ..
                } => {
                    if *open != is_open {
                        *open = is_open;
                        if is_open {
                            query.clear();
                            *highlighted = 0;
                        }
                    }
                }
                _ => {}
            }
        }
        "placement" => {
            if let WidgetKind::Popover { placement, .. } = &mut n.widget {
                *placement = v.to_display_string();
            }
        }
        "side" => {
            if let WidgetKind::Drawer { side, .. } = &mut n.widget {
                *side = v.to_display_string();
            }
        }
        "title" => {
            let s = v.to_display_string();
            let opt = if s.is_empty() { None } else { Some(s) };
            match &mut n.widget {
                WidgetKind::Drawer { title, .. } | WidgetKind::Dialog { title, .. } => *title = opt,
                WidgetKind::Callout { title, .. } => {
                    if let Some(t) = opt {
                        *title = t;
                    }
                }
                _ => {}
            }
        }
        "panel_w" | "panel_size" => {
            let sz = v.as_f32().unwrap_or(360.0);
            match &mut n.widget {
                WidgetKind::Drawer { panel_size, .. } => *panel_size = sz,
                WidgetKind::Dialog { panel_w, .. } => *panel_w = sz,
                WidgetKind::Popover { width, .. } => *width = sz,
                _ => {}
            }
        }
        "panel_h" => {
            if let WidgetKind::Dialog { panel_h, .. } = &mut n.widget {
                *panel_h = v.as_f32();
            }
        }
        "anchor_pos" => {
            if let WidgetKind::ContextMenu { anchor_pos, .. } = &mut n.widget {
                *anchor_pos = v
                    .as_tuple2()
                    .map(|(x, y)| tessera_core::Point::new(x, y));
            }
        }
        "clearable" => {
            if let WidgetKind::TextInput { clearable, .. } = &mut n.widget {
                *clearable = v.as_bool();
            }
        }
        "error" => {
            if let WidgetKind::TextInput { error, .. } = &mut n.widget {
                *error = v.as_bool();
            }
        }
        "color" => {
            if let Some(c) = v.as_color() {
                n.style.fg = c;
            }
        }
        "size" => n.style.font_size = v.as_f32().unwrap_or(12.0),
        "weight" | "font" => {
            n.style.font_kind = match v.as_str() {
                Some("bold") | Some("semibold") => FontKind::Bold,
                Some("mono") => FontKind::Mono,
                _ => FontKind::Regular,
            };
        }
        "active" => n.style.active = v.as_bool(),
        "enter" => {
            if let UiValue::String(mode) = v {
                n.style.enter = true;
                n.style.enter_mode = mode.clone();
            } else {
                n.style.enter = v.as_bool();
                n.style.enter_mode = "slide_up".to_string();
            }
        }
        "motion" => n.style.motion = v.to_display_string(),
        "wrap" => n.style.wrap = v.as_bool(),
        "tooltip" => {
            let s = v.to_display_string();
            n.style.tooltip = if s.is_empty() { None } else { Some(s) };
        }
        "shortcut" => {
            let s = v.to_display_string();
            n.style.shortcut = if s.is_empty() { None } else { Some(s) };
        }
        "placeholder" => {
            let s = v.to_display_string();
            match &mut n.widget {
                WidgetKind::TextInput { placeholder, .. }
                | WidgetKind::TextArea { placeholder, .. }
                | WidgetKind::Select { placeholder, .. }
                | WidgetKind::CommandPalette { placeholder, .. } => *placeholder = s,
                _ => {}
            }
        }
        "label" => {
            let s = Some(v.to_display_string());
            match &mut n.widget {
                WidgetKind::Toggle { label, .. }
                | WidgetKind::Checkbox { label, .. }
                | WidgetKind::Radio { label, .. }
                | WidgetKind::Slider { label, .. }
                | WidgetKind::Progress { label, .. }
                | WidgetKind::Stepper { label, .. }
                | WidgetKind::Spinner { label, .. }
                | WidgetKind::Scrub { label, .. }
                | WidgetKind::Vec2Input { label, .. }
                | WidgetKind::Vec3Input { label, .. } => *label = s,
                _ => {}
            }
        }
        "value_text" => {
            let s = Some(v.to_display_string());
            match &mut n.widget {
                WidgetKind::Slider { value_text, .. }
                | WidgetKind::Progress { value_text, .. } => *value_text = s,
                _ => {}
            }
        }
        "min" => {
            let m = v.as_f32().unwrap_or(0.0);
            match &mut n.widget {
                WidgetKind::Slider { min, .. }
                | WidgetKind::Progress { min, .. }
                | WidgetKind::RingProgress { min, .. }
                | WidgetKind::Stepper { min, .. }
                | WidgetKind::Scrub { min, .. } => *min = m,
                _ => {}
            }
        }
        "max" => {
            let m = v.as_f32().unwrap_or(1.0);
            match &mut n.widget {
                WidgetKind::Slider { max, .. }
                | WidgetKind::Progress { max, .. }
                | WidgetKind::RingProgress { max, .. }
                | WidgetKind::Stepper { max, .. }
                | WidgetKind::Scrub { max, .. } => *max = m,
                _ => {}
            }
        }
        "thickness" => {
            let th = v.as_f32().unwrap_or(2.0).max(1.0);
            match &mut n.widget {
                WidgetKind::RingProgress { thickness, .. }
                | WidgetKind::Spinner { thickness, .. } => *thickness = th,
                _ => {}
            }
        }
        "step" => {
            let st = v.as_f32().unwrap_or(0.01);
            match &mut n.widget {
                WidgetKind::Slider { step, .. }
                | WidgetKind::Stepper { step, .. }
                | WidgetKind::Scrub { step, .. }
                | WidgetKind::Vec2Input { step, .. }
                | WidgetKind::Vec3Input { step, .. } => *step = st,
                _ => {}
            }
        }
        other => {
            if let WidgetKind::Custom { widget, .. } = &mut n.widget {
                widget.set_prop(other, v);
            }
        }
    }
}

fn apply_single_override(ov: &mut StyleOverrides, name: &str, v: &UiValue) {
    match name {
        "bg" => ov.bg = v.as_color(),
        "border_color" => ov.border_color = v.as_color(),
        "border_width" => ov.border_width = v.as_f32(),
        "border" => {
            if let Some(c) = v.as_color() {
                ov.border_color = Some(c);
            } else if let UiValue::Tuple(t) = v {
                if let Some(w) = t.first().and_then(UiValue::as_f32) {
                    ov.border_width = Some(w);
                }
                if let Some(c) = t.get(1).and_then(UiValue::as_color) {
                    ov.border_color = Some(c);
                }
            }
        }
        "color" => ov.color = v.as_color(),
        "scale" => ov.scale = v.as_f32(),
        "lift" | "offset_y" => ov.offset_y = v.as_f32(),
        _ => {}
    }
}

fn apply_shader_param(params: &mut [[f32; 4]; 4], name: &str, v: &UiValue) {
    match name {
        "intensity" | "p0" => params[0][0] = v.as_f32().unwrap_or(0.0),
        "color" | "p1" => {
            if let Some(c) = v.as_color() {
                params[1] = c.to_linear_array();
            }
        }
        "color2" | "p2" => {
            if let Some(c) = v.as_color() {
                params[2] = c.to_linear_array();
            }
        }
        _ => {}
    }
}

fn parse_spring_config(
    expr: &Expr,
    tree: &UiTree,
    scope: ScopeId,
    bindings: &Bindings,
) -> Option<SpringConfig> {
    let Expr::Call { callee, args } = expr else {
        return None;
    };
    if expr_to_path(callee) != "spring" {
        return None;
    }
    let mut cfg = SpringConfig::snappy();
    for a in args {
        let val = eval_expr(&a.value, tree, scope, bindings);
        match a.name.as_deref() {
            Some("stiffness") => cfg.stiffness = val.as_f32().unwrap_or(cfg.stiffness),
            Some("damping") => cfg.damping = val.as_f32().unwrap_or(cfg.damping),
            Some("mass") => cfg.mass = val.as_f32().unwrap_or(cfg.mass),
            None => match val.as_str() {
                Some("snappy") => cfg = SpringConfig::snappy(),
                Some("gentle") => cfg = SpringConfig::gentle(),
                Some("bouncy") => cfg = SpringConfig::bouncy(),
                Some("stiff") => cfg = SpringConfig::stiff(),
                _ => {}
            },
            _ => {}
        }
    }
    Some(cfg)
}
