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
    LayerItem, LayoutStyle, LogEntry, MenuItem, NavItem, NodeId, PropBinding, ScopeId,
    SelectOption, ShaderSpec, StyleOverrides, TabItem, TableColumn, TableRow, TimelineTrack,
    ToolItem, TreeItem, UiNode, UiTree, VisualStyle, WidgetKind,
};
use tessera_theme::{Density, ElevationLevel, MaterialKind};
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
                | "solid"
                | "tonal"
                | "outline"
                | "ghost"
                | "link"
                | "compact"
                | "spacious"
                | "glass"
                | "glass_clear"
                | "mica"
                | "flat"
                | "layer"
                | "control"
                | "card"
                | "tooltip"
                | "flyout"
                | "modal"
                | "system"
                | "porcelain"
                | "sage"
                | "clay"
                | "rose"
                | "dusk"
                | "obsidian"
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
        if n.in_segmented && matches!(n.widget, WidgetKind::Button(_)) {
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
                if name == "on_drop" {
                    if let Some(n) = tree.get_mut(owner) {
                        n.on_drop = Some(value.clone());
                    }
                    continue;
                }
                if name == "on_clear" {
                    if let Some(n) = tree.get_mut(owner) {
                        n.on_clear = Some(value.clone());
                    }
                    continue;
                }
                if name == "on_confirm" {
                    if let Some(n) = tree.get_mut(owner) {
                        n.on_confirm = Some(value.clone());
                    }
                    continue;
                }
                if name == "on_cancel" {
                    if let Some(n) = tree.get_mut(owner) {
                        n.on_cancel = Some(value.clone());
                    }
                    continue;
                }
                if name == "on_move" {
                    if let Some(n) = tree.get_mut(owner) {
                        n.on_move = Some(value.clone());
                    }
                    continue;
                }
                if name == "on_resize" {
                    if let Some(n) = tree.get_mut(owner) {
                        n.on_resize = Some(value.clone());
                    }
                    continue;
                }
                if name == "on_connect" {
                    if let Some(n) = tree.get_mut(owner) {
                        n.on_connect = Some(value.clone());
                    }
                    continue;
                }
                if name == "on_disconnect" {
                    if let Some(n) = tree.get_mut(owner) {
                        n.on_disconnect = Some(value.clone());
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
                    WidgetKind::IfBranch(Box::new(crate::tree::IfBranchState {
                        condition: condition.clone(),
                        then_ast: then_body.clone(),
                        else_ast: else_body.clone(),
                        current_branch: Some(cond),
                    })),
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
                    WidgetKind::EachRepeater(Box::new(crate::tree::EachRepeaterState {
                        binding: var_name.clone(),
                        iterable: iterable.clone(),
                        template: body.clone(),
                        last_items: list.clone(),
                    })),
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
    if let WidgetKind::IfBranch(_bx) = &node_ref.widget {
    let crate::tree::IfBranchState { condition, then_ast, else_ast, current_branch, .. } = _bx.as_ref();

        let cond = eval_expr(condition, tree, scope, bindings).as_bool();
        if *current_branch != Some(cond) {
            let chosen = if cond {
                then_ast.clone()
            } else {
                else_ast.clone()
            };
            tree.clear_children(id);
            if let Some(n) = tree.get_mut(id) {
                if let WidgetKind::IfBranch(_s) = &mut n.widget {
                    _s.current_branch = Some(cond);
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
    if let WidgetKind::EachRepeater(_bx) = &node_ref.widget {
    let crate::tree::EachRepeaterState { binding, iterable, template, last_items, .. } = _bx.as_ref();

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
                    if let WidgetKind::EachRepeater(_s) = &mut n.widget {
                        _s.last_items = new_list;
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
                    if let WidgetKind::EachRepeater(_s) = &mut n.widget {
                        _s.last_items = new_list;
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
                    if let WidgetKind::EachRepeater(_s) = &mut n.widget {
                        _s.last_items = new_list;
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
                                    | WidgetKind::Button(_)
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
                            && matches!(n.widget, WidgetKind::Button(_))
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
            WidgetKind::Button(Box::new(crate::tree::ButtonState {
                label: String::new(),
                icon: None,
                trailing_icon: None,
                loading: false,
            }))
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
            WidgetKind::Slider(Box::new(crate::tree::SliderState {
                label: None,
                value: 0.0,
                min: 0.0,
                max: 1.0,
                step: 0.01,
                value_text: None,
            }))
        }
        "progress" => {
            layout.h = Some(34.0);
            style.bg = th_color(bindings, "theme.active", Color::hex(0x353A54));
            style.border_color = th_color(bindings, "theme.primary", Color::hex(0xB4BEFE));
            style.fg = th_color(bindings, "theme.text", Color::hex(0xE8ECFC));
            WidgetKind::Progress(Box::new(crate::tree::ProgressState {
                label: None,
                value: 0.0,
                min: 0.0,
                max: 100.0,
                value_text: None,
            }))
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
            WidgetKind::TextInput(Box::new(crate::tree::TextInputState {
                value: String::new(),
                placeholder: String::new(),
                edit: crate::text_edit::TextEditState::default(),
                icon: None,
                clearable: false,
                error: false,
            }))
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
            WidgetKind::Chip(Box::new(crate::tree::ChipState {
                label: String::new(),
                icon: None,
                dot: false,
                removable: false,
            }))
        }
        "callout" | "alert" => {
            layout.pad_x = 16.0;
            layout.pad_y = 13.0;
            layout.gap = 4.0;
            style.radius = CornerRadius::all(11.0);
            style.font_size = 13.0;
            style.fg = th_color(bindings, "theme.text", Color::hex(0x1F2438));
            WidgetKind::Callout(Box::new(crate::tree::CalloutState {
                title: String::new(),
                description: None,
                variant: "info".to_string(),
                icon: None,
                dismissible: false,
            }))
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
            WidgetKind::Stepper(Box::new(crate::tree::StepperState {
                label: None,
                value: 0.0,
                min: 0.0,
                max: 100.0,
                step: 1.0,
                suffix: None,
                editing_text: None,
            }))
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
            WidgetKind::TextArea(Box::new(crate::tree::TextAreaState {
                value: String::new(),
                placeholder: String::new(),
                edit: crate::text_edit::TextEditState::default(),
                scroll_y: 0.0,
            }))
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
            WidgetKind::Select(Box::new(crate::tree::SelectState {
                value: String::new(),
                placeholder: "Seçiniz...".to_string(),
                options: Vec::new(),
                searchable: false,
                open: false,
                query: String::new(),
                highlighted: 0,
            }))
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
            WidgetKind::ContextMenu(Box::new(crate::tree::ContextMenuState {
                open: false,
                items: Vec::new(),
                anchor_pos: None,
                highlighted: 0,
            }))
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
            WidgetKind::Drawer(Box::new(crate::tree::DrawerState {
                open: false,
                side: "right".to_string(),
                title: None,
                panel_size: 360.0,
            }))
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
            WidgetKind::Dialog(Box::new(crate::tree::DialogState {
                open: false,
                title: None,
                panel_w: 440.0,
                panel_h: None,
            }))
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
        "dock_space" => {
            layout.grow = 1.0;
            WidgetKind::DockSpace(Box::new(crate::dock::DockSpaceState::default()))
        }
        "range_slider" => {
            layout.h = Some(44.0);
            layout.pad_x = 10.0;
            WidgetKind::RangeSlider(Box::new(crate::tree::RangeSliderState {
                label: None,
                min_val: 20.0,
                max_val: 80.0,
                min: 0.0,
                max: 100.0,
                step: 1.0,
                value_text: None,
            }))
        }
        "date_picker" => {
            layout.h = Some(36.0);
            style.radius = CornerRadius::all(9.0);
            style.bg = th_color(bindings, "theme.card", Color::hex(0xFFFFFF));
            style.border_color = th_color(bindings, "theme.border_strong", Color::hexa(0x2B325240));
            WidgetKind::DatePicker(Box::new(crate::tree::DatePickerState {
                value: String::new(),
                min_date: None,
                max_date: None,
                format: "YYYY-MM-DD".to_string(),
                placeholder: String::new(),
                open: false,
                view_year: 2026,
                view_month: 12,
            }))
        }
        "time_picker" => {
            layout.h = Some(36.0);
            style.radius = CornerRadius::all(9.0);
            style.bg = th_color(bindings, "theme.card", Color::hex(0xFFFFFF));
            style.border_color = th_color(bindings, "theme.border_strong", Color::hexa(0x2B325240));
            WidgetKind::TimePicker(Box::new(crate::tree::TimePickerState {
                value: "09:00".to_string(),
                format: "HH:MM".to_string(),
                placeholder: String::new(),
                open: false,
                hour: 9,
                minute: 0,
            }))
        }
        "multi_select" | "tag_input" | "combobox" => {
            layout.h = Some(38.0);
            style.radius = CornerRadius::all(9.0);
            style.bg = th_color(bindings, "theme.card", Color::hex(0xFFFFFF));
            style.border_color = th_color(bindings, "theme.border_strong", Color::hexa(0x2B325240));
            WidgetKind::MultiSelect(Box::new(crate::tree::MultiSelectState {
                options: Vec::new(),
                selected: Vec::new(),
                placeholder: String::new(),
                searchable: true,
                allow_custom: false,
                open: false,
                query: String::new(),
                highlighted: 0,
            }))
        }
        "color_wheel" => {
            layout.h = Some(212.0);
            let col = th_color(bindings, "theme.primary", Color::hex(0x6D7AF2));
            let (h, s, v) = rgb_to_hsv(col);
            WidgetKind::ColorWheel(Box::new(crate::tree::ColorWheelState {
                color: col,
                h,
                s,
                v,
                a: col.a,
            }))
        }
        "unit_input" | "expr_input" => {
            layout.h = Some(34.0);
            style.radius = CornerRadius::all(8.0);
            style.bg = th_color(bindings, "theme.card", Color::hex(0xFFFFFF));
            WidgetKind::UnitInput(Box::new(crate::tree::UnitInputState {
                label: None,
                value: 0.0,
                unit: "px".to_string(),
                min: None,
                max: None,
                step: 1.0,
                editing_text: None,
            }))
        }
        "hotkey_input" => {
            layout.h = Some(36.0);
            style.radius = CornerRadius::all(9.0);
            style.bg = th_color(bindings, "theme.card", Color::hex(0xFFFFFF));
            WidgetKind::HotkeyInput(Box::new(crate::tree::HotkeyInputState {
                value: String::new(),
                placeholder: String::new(),
                recording: false,
            }))
        }
        "search_filter_bar" => {
            layout.h = Some(38.0);
            style.radius = CornerRadius::all(10.0);
            style.bg = th_color(bindings, "theme.card", Color::hex(0xFFFFFF));
            WidgetKind::SearchFilterBar(Box::new(crate::tree::SearchFilterBarState {
                query: String::new(),
                filters: Vec::new(),
                active_filters: Vec::new(),
                count_text: None,
                placeholder: String::new(),
                edit: crate::text_edit::TextEditState::default(),
            }))
        }
        "tooltip" | "hover_card" => {
            WidgetKind::TooltipCard(Box::new(crate::tree::TooltipCardState {
                title: String::new(),
                description: None,
                shortcut: None,
                side: "bottom".to_string(),
                delay: 0.35,
                open: false,
            }))
        }
        "alert_dialog" => {
            WidgetKind::AlertDialog(Box::new(crate::tree::AlertDialogState {
                title: "Onay".to_string(),
                description: None,
                tone: "primary".to_string(),
                confirm_label: "Onayla".to_string(),
                cancel_label: "İptal".to_string(),
                open: false,
            }))
        }
        "notification_stack" => {
            WidgetKind::NotificationStack(Box::new(crate::tree::NotificationStackState {
                items: Vec::new(),
                max_visible: 4,
                position: "bottom_right".to_string(),
            }))
        }
        "split_dropdown_panel" => {
            layout.h = Some(34.0);
            WidgetKind::SplitDropdownPanel(Box::new(crate::tree::SplitDropdownPanelState {
                label: "Eylem".to_string(),
                icon: None,
                open: false,
                mode: "overlay".to_string(),
                panel_w: 220.0,
                max_h: 260.0,
                items: Vec::new(),
            }))
        }
        "drawer_panel" | "collapsible_panel" => {
            layout.w = Some(260.0);
            WidgetKind::DrawerPanel(Box::new(crate::tree::DrawerPanelState {
                side: "left".to_string(),
                size: 260.0,
                min_size: 160.0,
                max_size: 460.0,
                collapsed: false,
                title: None,
                icon: None,
            }))
        }
        "floating_panel" => {
            WidgetKind::FloatingPanel(Box::new(crate::tree::FloatingPanelState {
                title: "Panel".to_string(),
                x: 320.0,
                y: 120.0,
                w: 280.0,
                h: 190.0,
                open: false,
                minimized: false,
            }))
        }
        "radial_menu" | "pie_menu" => {
            WidgetKind::RadialMenu(Box::new(crate::tree::RadialMenuState {
                open: false,
                anchor_pos: None,
                items: Vec::new(),
                radius: 82.0,
                highlighted: None,
            }))
        }
        "drop_zone" => {
            layout.h = Some(124.0);
            WidgetKind::DropZone(Box::new(crate::tree::DropZoneState {
                title: "Dosya bırak".to_string(),
                subtitle: None,
                icon: None,
                accept: None,
            }))
        }
        "path_bar" => {
            layout.h = Some(36.0);
            WidgetKind::PathBar(Box::new(crate::tree::PathBarState {
                path: String::new(),
                placeholder: "/".to_string(),
                editing: false,
                edit: crate::text_edit::TextEditState::default(),
            }))
        }
        "pagination" => {
            layout.h = Some(36.0);
            WidgetKind::Pagination(Box::new(crate::tree::PaginationState {
                page: 1,
                total_pages: 5,
            }))
        }
        "wizard_steps" => {
            layout.h = Some(60.0);
            WidgetKind::WizardSteps(Box::new(crate::tree::WizardStepsState {
                steps: Vec::new(),
                active_step: 0,
            }))
        }
        "virtual_grid" => {
            layout.grow = 1.0;
            WidgetKind::VirtualGrid(Box::new(crate::tree::VirtualGridState {
                items: Vec::new(),
                item_w: 112.0,
                item_h: 100.0,
                gap: 8.0,
                selected: Vec::new(),
                scroll_y: 0.0,
            }))
        }
        "curve_editor" => {
            layout.h = Some(180.0);
            WidgetKind::CurveEditor(Box::new(crate::tree::CurveEditorState {
                points: vec![
                    crate::tree::CurvePoint {
                        x: 0.0,
                        y: 0.0,
                        in_dx: -0.1,
                        in_dy: 0.0,
                        out_dx: 0.25,
                        out_dy: 0.0,
                        mode: crate::tree::TangentMode::Auto,
                    },
                    crate::tree::CurvePoint {
                        x: 1.0,
                        y: 1.0,
                        in_dx: -0.25,
                        in_dy: 0.0,
                        out_dx: 0.1,
                        out_dy: 0.0,
                        mode: crate::tree::TangentMode::Auto,
                    },
                ],
                min_x: 0.0,
                max_x: 1.0,
                min_y: 0.0,
                max_y: 1.0,
                snap: 0.0,
                grid: true,
                selected_point: Some(0),
                channels: Vec::new(),
                active_channel: 0,
                playhead: None,
            }))
        }
        "sparkline" | "mini_chart" => {
            layout.h = Some(56.0);
            WidgetKind::Sparkline(Box::new(crate::tree::SparklineState {
                data: Vec::new(),
                mode: "line".to_string(),
                min: None,
                max: None,
                color: None,
                fill: false,
                grid: false,
            }))
        }
        "node_graph" => {
            layout.grow = 1.0;
            WidgetKind::NodeGraph(Box::new(crate::tree::NodeGraphState {
                nodes: Vec::new(),
                edges: Vec::new(),
                pan_x: 0.0,
                pan_y: 0.0,
                zoom: 1.0,
                connecting_from: None,
            }))
        }
        "history_list" => {
            layout.h = Some(180.0);
            WidgetKind::HistoryList(Box::new(crate::tree::HistoryListState {
                items: Vec::new(),
                active_index: 0,
                scroll_y: 0.0,
            }))
        }
        "tree_view" => {
            layout.grow = 1.0;
            style.fg = th_color(bindings, "theme.text", Color::hex(0x1F2438));
            WidgetKind::TreeView(Box::new(crate::tree::TreeViewState {
                selected: String::new(),
                items: Vec::new(),
                scroll_y: 0.0,
            }))
        }
        "breadcrumb" => {
            layout.h = Some(30.0);
            style.fg = th_color(bindings, "theme.text", Color::hex(0x1F2438));
            WidgetKind::Breadcrumb { items: Vec::new() }
        }
        "table" => {
            layout.grow = 1.0;
            style.fg = th_color(bindings, "theme.text", Color::hex(0x1F2438));
            WidgetKind::Table(Box::new(crate::tree::TableState {
                columns: Vec::new(),
                rows: Vec::new(),
                sort_by: None,
                sort_asc: true,
                multi_select: false,
                scroll_y: 0.0,
            }))
        }
        "tabs" => {
            layout.h = Some(40.0);
            style.fg = th_color(bindings, "theme.text", Color::hex(0x1F2438));
            WidgetKind::Tabs(Box::new(crate::tree::TabsState {
                active_id: String::new(),
                items: Vec::new(),
                addable: false,
            }))
        }
        "command_palette" => {
            layout.anchor = AnchorKind::Fill;
            layout.blocks_pointer = true;
            WidgetKind::CommandPalette(Box::new(crate::tree::CommandPaletteState {
                open: false,
                placeholder: "Komut veya dosya ara...".to_string(),
                items: Vec::new(),
                query: String::new(),
                highlighted: 0,
            }))
        }
        "code_view" => {
            layout.grow = 1.0;
            style.font_size = 12.2;
            style.font_kind = FontKind::Mono;
            style.fg = th_color(bindings, "theme.text", Color::hex(0x1F2438));
            WidgetKind::CodeView(Box::new(crate::tree::CodeViewState {
                value: String::new(),
                language: "rust".to_string(),
                active_line: 0,
                edit: crate::text_edit::TextEditState::default(),
                editable: true,
                scroll_y: 0.0,
            }))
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
            WidgetKind::ColorPicker(Box::new(crate::tree::ColorPickerState {
                color: c,
                h,
                s,
                v,
                a: c.a,
                swatches: Vec::new(),
            }))
        }
        "scrub" => {
            layout.h = Some(30.0);
            WidgetKind::Scrub(Box::new(crate::tree::ScrubState {
                label: None,
                value: 0.0,
                min: -100000.0,
                max: 100000.0,
                step: 0.5,
                suffix: None,
            }))
        }
        "vec2" => {
            layout.h = Some(30.0);
            WidgetKind::Vec2Input(Box::new(crate::tree::Vec2InputState {
                label: None,
                values: [0.0, 0.0],
                step: 0.25,
                suffix: None,
            }))
        }
        "vec3" => {
            layout.h = Some(30.0);
            WidgetKind::Vec3Input(Box::new(crate::tree::Vec3InputState {
                label: None,
                values: [0.0, 0.0, 0.0],
                step: 0.25,
                suffix: None,
            }))
        }
        "layer_list" => {
            layout.grow = 1.0;
            WidgetKind::LayerList(Box::new(crate::tree::LayerListState {
                selected: String::new(),
                items: Vec::new(),
                scroll_y: 0.0,
            }))
        }
        "property_grid" => {
            layout.pad_x = 12.0;
            layout.pad_y = 10.0;
            layout.gap = 6.0;
            WidgetKind::PropertyGrid(Box::new(crate::tree::PropertyGridState {
                title: "Özellikler".to_string(),
                icon: None,
                expanded: true,
            }))
        }
        "timeline" => {
            layout.h = Some(156.0);
            WidgetKind::Timeline(Box::new(crate::tree::TimelineState {
                frame: 0.0,
                duration: 120.0,
                playing: false,
                tracks: Vec::new(),
            }))
        }
        "toolbar" => {
            layout.w = Some(46.0);
            WidgetKind::Toolbar(Box::new(crate::tree::ToolbarState {
                active_id: String::new(),
                vertical: true,
                items: Vec::new(),
            }))
        }
        "console" | "log_view" => {
            layout.grow = 1.0;
            WidgetKind::Console(Box::new(crate::tree::ConsoleState {
                items: Vec::new(),
                filter: "all".to_string(),
                scroll_y: 0.0,
            }))
        }
        "boxed_list" => {
            layout.gap = 0.0;
            style.radius = CornerRadius::all(bindings.theme().radius.md);
            WidgetKind::BoxedList { title: None }
        }
        "action_row" => {
            WidgetKind::ActionRow(Box::new(crate::tree::ActionRowState {
                title: String::new(),
                subtitle: None,
                icon: None,
                trailing_text: None,
                chevron: true,
            }))
        }
        "switch_row" => {
            WidgetKind::SwitchRow(Box::new(crate::tree::SwitchRowState {
                title: String::new(),
                subtitle: None,
                icon: None,
                checked: false,
            }))
        }
        "empty_state" | "placeholder" => {
            layout.h = Some(192.0);
            WidgetKind::EmptyState(Box::new(crate::tree::EmptyStateData {
                title: String::new(),
                description: None,
                icon: None,
                action_label: None,
            }))
        }
        "toast" | "snackbar" => {
            layout.anchor = AnchorKind::Fill;
            WidgetKind::Toast(Box::new(crate::tree::ToastState {
                message: String::new(),
                tone: "primary".to_string(),
                action_label: None,
                open: false,
                progress: 1.0,
            }))
        }
        "split_button" => {
            layout.w = Some(138.0);
            style.press.scale = Some(0.97);
            WidgetKind::SplitButton(Box::new(crate::tree::SplitButtonState {
                label: String::new(),
                icon: None,
            }))
        }
        "nav_rail" | "sidebar" => {
            layout.w = Some(216.0);
            style.material = MaterialKind::Glass;
            WidgetKind::NavRail(Box::new(crate::tree::NavRailState {
                active_id: String::new(),
                items: Vec::new(),
                collapsed: false,
            }))
        }
        "accordion" => {
            layout.pad_x = 14.0;
            layout.pad_y = 10.0;
            layout.gap = 8.0;
            layout.clip = true;
            layout.smooth_h = true;
            WidgetKind::Accordion(Box::new(crate::tree::AccordionState {
                title: String::new(),
                subtitle: None,
                icon: None,
                expanded: false,
            }))
        }
        "avatar" => {
            layout.w = Some(34.0);
            layout.h = Some(34.0);
            WidgetKind::Avatar(Box::new(crate::tree::AvatarState {
                initials: "?".to_string(),
                color: None,
                status: None,
            }))
        }
        "menu_bar" => {
            layout.h = Some(crate::widgets_kit::MENU_BAR_H);
            WidgetKind::MenuBar(Box::new(crate::tree::MenuBarState {
                items: Vec::new(),
                active: None,
            }))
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
        WidgetKind::Button(_) if n.in_segmented => {
            if !n.has_explicit("color") {
                n.style.fg = th_color(bindings, "theme.text", Color::hex(0xE8ECFC));
            }
        }
        WidgetKind::Button(_) if !n.in_segmented => {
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
        WidgetKind::Slider(_) | WidgetKind::Progress(_) => {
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
        WidgetKind::TextInput(_) => {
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
        WidgetKind::Chip(_) => {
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
        WidgetKind::Callout(_) => {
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
        WidgetKind::Stepper(_) | WidgetKind::TextArea(_) => {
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
        WidgetKind::Select(_) => {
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
        WidgetKind::Popover { .. } | WidgetKind::ContextMenu(_) => {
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
        WidgetKind::Drawer(_) | WidgetKind::Dialog(_) => {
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
        WidgetKind::Button(_bx) => {
    let crate::tree::ButtonState { label, .. } = &mut **_bx;
    *label = v.to_display_string()
},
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
        WidgetKind::Slider(_bx) => {
    let crate::tree::SliderState { value, .. } = &mut **_bx;
    *value = v.as_f32().unwrap_or(0.0)
},
        WidgetKind::Progress(_bx) => {
    let crate::tree::ProgressState { value, .. } = &mut **_bx;
    *value = v.as_f32().unwrap_or(0.0)
},
        WidgetKind::RingProgress { value, .. } => *value = v.as_f32().unwrap_or(0.0),
        WidgetKind::TextInput(_bx) => {
            let crate::tree::TextInputState { value, edit, .. } = &mut **_bx;
            let next = v.to_display_string();
            if *value != next {
                *value = next;
                edit.sync_external_value(value);
            }
        }
        WidgetKind::Kbd { keys } => *keys = v.to_display_string(),
        WidgetKind::Chip(_bx) => {
    let crate::tree::ChipState { label, .. } = &mut **_bx;
    *label = v.to_display_string()
},
        WidgetKind::Callout(_bx) => {
    let crate::tree::CalloutState { title, .. } = &mut **_bx;
    *title = v.to_display_string()
},
        WidgetKind::Spinner { label, .. } => {
            let s = v.to_display_string();
            *label = if s.is_empty() { None } else { Some(s) };
        }
        WidgetKind::Stepper(_bx) => {
    let crate::tree::StepperState { value, .. } = &mut **_bx;
    *value = v.as_f32().unwrap_or(0.0)
},
        WidgetKind::TextArea(_bx) => {
            let crate::tree::TextAreaState { value, edit, .. } = &mut **_bx;
            let next = v.to_display_string();
            if *value != next {
                *value = next;
                edit.sync_external_value(value);
            }
        }
        WidgetKind::Select(_bx) => {
    let crate::tree::SelectState { value, .. } = &mut **_bx;
    *value = v.to_display_string()
},
        WidgetKind::TreeView(_bx) => {
    let crate::tree::TreeViewState { selected, .. } = &mut **_bx;
    *selected = v.to_display_string()
},
        WidgetKind::Tabs(_bx) => {
    let crate::tree::TabsState { active_id, .. } = &mut **_bx;
    *active_id = v.to_display_string()
},
        WidgetKind::CodeView(_bx) => {
            let crate::tree::CodeViewState { value, edit, .. } = &mut **_bx;
            let next = v.to_display_string();
            if *value != next {
                *value = next;
                edit.sync_external_value(value);
            }
        }
        WidgetKind::ColorPicker(_bx) => {
    let crate::tree::ColorPickerState { color, h, s, v: val, a, .. } = &mut **_bx;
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
        WidgetKind::Scrub(_bx) => {
    let crate::tree::ScrubState { value, .. } = &mut **_bx;
    *value = v.as_f32().unwrap_or(0.0)
},
        WidgetKind::Vec2Input(_bx) => {
    let crate::tree::Vec2InputState { values, .. } = &mut **_bx;
            if let UiValue::Tuple(t) = v {
                if let Some(x) = t.first().and_then(UiValue::as_f32) {
                    values[0] = x;
                }
                if let Some(y) = t.get(1).and_then(UiValue::as_f32) {
                    values[1] = y;
                }
            }
        }
        WidgetKind::Vec3Input(_bx) => {
    let crate::tree::Vec3InputState { values, .. } = &mut **_bx;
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
        WidgetKind::LayerList(_bx) => {
    let crate::tree::LayerListState { selected, .. } = &mut **_bx;
    *selected = v.to_display_string()
},
        WidgetKind::PropertyGrid(_bx) => {
    let crate::tree::PropertyGridState { title, .. } = &mut **_bx;
    *title = v.to_display_string()
},
        WidgetKind::Timeline(s) => s.frame = v.as_f32().unwrap_or(0.0),
        WidgetKind::Toolbar(s) => s.active_id = v.to_display_string(),
        WidgetKind::Drawer(s) => {
            let txt = v.to_display_string();
            s.title = if txt.is_empty() { None } else { Some(txt) };
        }
        WidgetKind::Dialog(s) => {
            let txt = v.to_display_string();
            s.title = if txt.is_empty() { None } else { Some(txt) };
        }
        WidgetKind::BoxedList { title } => {
            let s = v.to_display_string();
            *title = if s.is_empty() { None } else { Some(s) };
        }
        WidgetKind::ActionRow(s) => s.title = v.to_display_string(),
        WidgetKind::SwitchRow(s) => s.title = v.to_display_string(),
        WidgetKind::EmptyState(s) => s.title = v.to_display_string(),
        WidgetKind::Accordion(s) => s.title = v.to_display_string(),
        WidgetKind::Toast(s) => s.message = v.to_display_string(),
        WidgetKind::SplitButton(s) => s.label = v.to_display_string(),
        WidgetKind::NavRail(s) => s.active_id = v.to_display_string(),
        WidgetKind::RangeSlider(s) => {
            if let Some((a, b)) = v.as_tuple2() {
                s.min_val = a;
                s.max_val = b;
            }
        }
        WidgetKind::DatePicker(s) => {
            let txt = v.to_display_string();
            if let Some((y, m, _)) = crate::widgets_form::parse_ymd(&txt) {
                s.view_year = y;
                s.view_month = m;
            }
            s.value = txt;
        }
        WidgetKind::TimePicker(s) => {
            let txt = v.to_display_string();
            if let Some((h, m)) = crate::widgets_form::parse_hm(&txt) {
                s.hour = h;
                s.minute = m;
            }
            s.value = txt;
        }
        WidgetKind::ColorWheel(s) => {
            if let Some(c) = v.as_color() {
                let (h, sat, val) = rgb_to_hsv(c);
                s.color = c;
                s.h = h;
                s.s = sat;
                s.v = val;
                s.a = c.a;
            }
        }
        WidgetKind::UnitInput(s) => {
            s.value = v.as_f32().unwrap_or(0.0);
        }
        WidgetKind::HotkeyInput(s) => {
            s.value = v.to_display_string();
        }
        WidgetKind::SearchFilterBar(s) => {
            let next = v.to_display_string();
            if s.query != next {
                s.query = next;
                s.edit.sync_external_value(&s.query);
            }
        }
        WidgetKind::MultiSelect(s) => {
            if let UiValue::Tuple(items) = v {
                s.selected = items.iter().map(UiValue::to_display_string).collect();
            } else if let UiValue::List(list) = v {
                s.selected = list
                    .iter()
                    .filter_map(|m| m.get("value").or_else(|| m.get("label")).map(UiValue::to_display_string))
                    .collect();
            }
        }
        WidgetKind::TooltipCard(s) => s.title = v.to_display_string(),
        WidgetKind::AlertDialog(s) => s.title = v.to_display_string(),
        WidgetKind::SplitDropdownPanel(s) => s.label = v.to_display_string(),
        WidgetKind::DrawerPanel(s) => {
            let txt = v.to_display_string();
            s.title = if txt.is_empty() { None } else { Some(txt) };
        }
        WidgetKind::FloatingPanel(s) => s.title = v.to_display_string(),
        WidgetKind::DropZone(s) => s.title = v.to_display_string(),
        WidgetKind::PathBar(s) => {
            let next = v.to_display_string();
            if s.path != next {
                s.path = next;
                s.edit.sync_external_value(&s.path);
            }
        }
        WidgetKind::Pagination(s) => s.page = v.as_f32().unwrap_or(1.0).max(1.0) as usize,
        WidgetKind::WizardSteps(s) => s.active_step = v.as_f32().unwrap_or(0.0).max(0.0) as usize,
        WidgetKind::Avatar(_bx) => {
    let crate::tree::AvatarState { initials, .. } = &mut **_bx;
    *initials = v.to_display_string()
},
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
            if let WidgetKind::RadialMenu(s) = &mut n.widget {
                if let Some(r) = v.as_f32() {
                    s.radius = r.max(48.0);
                }
            }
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
                WidgetKind::Button(s) => s.icon = opt,
                WidgetKind::TextInput(s) => s.icon = opt,
                WidgetKind::Chip(s) => s.icon = opt,
                WidgetKind::Callout(s) => s.icon = opt,
                WidgetKind::PropertyGrid(s) => s.icon = opt,
                WidgetKind::ActionRow(s) => s.icon = opt,
                WidgetKind::SwitchRow(s) => s.icon = opt,
                WidgetKind::EmptyState(s) => s.icon = opt,
                WidgetKind::SplitButton(s) => s.icon = opt,
                WidgetKind::SplitDropdownPanel(s) => s.icon = opt,
                WidgetKind::DropZone(s) => s.icon = opt,
                WidgetKind::Accordion(s) => s.icon = opt,
                _ => {}
            }
        }
        "trailing_icon" => {
            let s = v.to_display_string();
            let opt = if s.is_empty() { None } else { Some(s) };
            if let WidgetKind::Button(_bx) = &mut n.widget {
    let crate::tree::ButtonState { trailing_icon, .. } = _bx.as_mut();

                *trailing_icon = opt;
            }
        }
        "loading" => {
            if let WidgetKind::Button(_bx) = &mut n.widget {
    let crate::tree::ButtonState { loading, .. } = _bx.as_mut();

                *loading = v.as_bool();
            }
        }
        "dot" => {
            match &mut n.widget {
                WidgetKind::Badge { dot, .. } => *dot = v.as_bool(),
                WidgetKind::Chip(s) => s.dot = v.as_bool(),
                _ => {}
            }
        }
        "removable" => {
            if let WidgetKind::Chip(_bx) = &mut n.widget {
    let crate::tree::ChipState { removable, .. } = _bx.as_mut();

                *removable = v.as_bool();
            }
        }
        "selected" => {
            n.style.active = v.as_bool();
        }
        "variant" => {
            let s = v.to_display_string();
            n.style.variant = s.clone();
            if let WidgetKind::Callout(_bx) = &mut n.widget {
    let crate::tree::CalloutState { variant, .. } = _bx.as_mut();

                *variant = s;
            }
        }
        "tone" => {
            let s = v.to_display_string();
            n.style.tone = s.clone();
            match &mut n.widget {
                WidgetKind::Toast(st) => st.tone = s,
                WidgetKind::AlertDialog(st) => st.tone = s,
                _ => {}
            }
        }
        "control_size" => {
            let s = v.to_display_string();
            n.style.control_size = if s.is_empty() { None } else { Some(s) };
        }
        "material" => {
            if let Some(m) = MaterialKind::from_name(&v.to_display_string()) {
                n.style.material = m;
            }
        }
        "elevation" => {
            if let Some(e) = ElevationLevel::from_name(&v.to_display_string()) {
                n.style.elevation = Some(e);
                if !n.has_explicit("shadow") {
                    n.style.shadow_blur = e.shadow_blur();
                }
            }
        }
        "density" => {
            if let Some(d) = Density::from_name(&v.to_display_string()) {
                n.style.density = Some(d);
            }
        }
        "reveal_light" => n.style.reveal_light = v.as_bool(),
        "morph_id" => {
            let s = v.to_display_string();
            n.style.morph_id = if s.is_empty() { None } else { Some(s) };
        }
        "theme" => {
            let s = v.to_display_string();
            n.style.theme_name = if s.is_empty() { None } else { Some(s) };
        }
        "pastel_filter" => n.style.pastel_filter = Some(v.as_bool()),
        "reduced_motion" => n.style.reduced_motion = Some(v.as_bool()),
        "subtitle" => {
            let s = v.to_display_string();
            let opt = if s.is_empty() { None } else { Some(s) };
            match &mut n.widget {
                WidgetKind::ActionRow(s) => s.subtitle = opt,
                WidgetKind::SwitchRow(s) => s.subtitle = opt,
                WidgetKind::Accordion(s) => s.subtitle = opt,
                WidgetKind::DropZone(s) => s.subtitle = opt,
                _ => {}
            }
        }
        "trailing_text" => {
            let s = v.to_display_string();
            let opt = if s.is_empty() { None } else { Some(s) };
            if let WidgetKind::ActionRow(_bx) = &mut n.widget {
    let crate::tree::ActionRowState { trailing_text, .. } = _bx.as_mut();

                *trailing_text = opt;
            }
        }
        "chevron" => {
            if let WidgetKind::ActionRow(_bx) = &mut n.widget {
    let crate::tree::ActionRowState { chevron, .. } = _bx.as_mut();

                *chevron = v.as_bool();
            }
        }
        "checked" => {
            let b = v.as_bool();
            match &mut n.widget {
                WidgetKind::SwitchRow(s) => s.checked = b,
                WidgetKind::Toggle { checked, .. }
                | WidgetKind::Checkbox { checked, .. } => *checked = b,
                _ => {}
            }
        }
        "action_label" => {
            let s = v.to_display_string();
            let opt = if s.is_empty() { None } else { Some(s) };
            match &mut n.widget {
                WidgetKind::EmptyState(s) => s.action_label = opt,
                WidgetKind::Toast(s) => s.action_label = opt,
                _ => {}
            }
        }
        "progress" => {
            if let WidgetKind::Toast(_bx) = &mut n.widget {
    let crate::tree::ToastState { progress, .. } = _bx.as_mut();

                *progress = v.as_f32().unwrap_or(1.0).clamp(0.0, 1.0);
            }
        }
        "collapsed" => {
            let is_col = v.as_bool();
            let has_explicit_w = n.has_explicit("w");
            match &mut n.widget {
                WidgetKind::NavRail(s) => {
                    s.collapsed = is_col;
                    if !has_explicit_w {
                        n.layout.w = Some(if is_col { 56.0 } else { 216.0 });
                    }
                }
                WidgetKind::DrawerPanel(s) => {
                    s.collapsed = is_col;
                    if !has_explicit_w && s.side != "bottom" {
                        n.layout.w = Some(if is_col { 40.0 } else { s.size });
                    }
                }
                _ => {}
            }
        }
        "initials" => {
            if let WidgetKind::Avatar(_bx) = &mut n.widget {
    let crate::tree::AvatarState { initials, .. } = _bx.as_mut();

                *initials = v.to_display_string();
            }
        }
        "status" => {
            let s = v.to_display_string();
            let opt = if s.is_empty() { None } else { Some(s) };
            if let WidgetKind::Avatar(_bx) = &mut n.widget {
    let crate::tree::AvatarState { status, .. } = _bx.as_mut();

                *status = opt;
            }
        }
        "description" | "desc" => {
            let s = v.to_display_string();
            let opt = if s.is_empty() { None } else { Some(s) };
            match &mut n.widget {
                WidgetKind::Callout(s) => s.description = opt,
                WidgetKind::EmptyState(s) => s.description = opt,
                WidgetKind::AlertDialog(s) => s.description = opt,
                WidgetKind::TooltipCard(s) => s.description = opt,
                _ => {}
            }
        }
        "dismissible" => {
            if let WidgetKind::Callout(_bx) = &mut n.widget {
    let crate::tree::CalloutState { dismissible, .. } = _bx.as_mut();

                *dismissible = v.as_bool();
            }
        }
        "suffix" => {
            let s = v.to_display_string();
            let opt = if s.is_empty() { None } else { Some(s) };
            match &mut n.widget {
                WidgetKind::Stepper(s) => s.suffix = opt,
                WidgetKind::Scrub(s) => s.suffix = opt,
                WidgetKind::Vec2Input(s) => s.suffix = opt,
                WidgetKind::Vec3Input(s) => s.suffix = opt,
                _ => {}
            }
        }
        "searchable" => {
            match &mut n.widget {
                WidgetKind::Select(s) => s.searchable = v.as_bool(),
                WidgetKind::MultiSelect(s) => s.searchable = v.as_bool(),
                _ => {}
            }
        }
        "options" => {
            if let (WidgetKind::MultiSelect(_ms), UiValue::List(list)) = (&mut n.widget, v) {
                _ms.options = list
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
                        let icon = m.get("icon").map(UiValue::to_display_string).filter(|s| !s.is_empty());
                        let description = m.get("description").map(UiValue::to_display_string).filter(|s| !s.is_empty());
                        SelectOption { label, value, icon, description }
                    })
                    .collect();
            } else if let (WidgetKind::Select(_s), UiValue::List(list)) = (&mut n.widget, v) {
                let options = &mut _s.options;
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
                    WidgetKind::ContextMenu(_bx) => {
    let crate::tree::ContextMenuState { items, .. } = &mut **_bx;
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
                                    checked: m.get("checked").map(UiValue::as_bool),
                                    children: Vec::new(),
                                }
                            })
                            .collect();
                    }
                    WidgetKind::TreeView(_bx) => {
    let crate::tree::TreeViewState { items, .. } = &mut **_bx;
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
                    WidgetKind::RadialMenu(s) => {
                        s.items = list
                            .iter()
                            .map(|m| MenuItem {
                                label: m.get("label").or_else(|| m.get("title")).map(UiValue::to_display_string).unwrap_or_default(),
                                value: m.get("value").or_else(|| m.get("id")).map(UiValue::to_display_string).unwrap_or_default(),
                                icon: m.get("icon").map(UiValue::to_display_string).filter(|x| !x.is_empty()),
                                shortcut: m.get("shortcut").map(UiValue::to_display_string).filter(|x| !x.is_empty()),
                                danger: m.get("danger").is_some_and(UiValue::as_bool),
                                separator: m.get("separator").is_some_and(UiValue::as_bool),
                                disabled: m.get("disabled").is_some_and(UiValue::as_bool),
                                checked: m.get("checked").map(UiValue::as_bool),
                                children: Vec::new(),
                            })
                            .collect();
                    }
                    WidgetKind::SplitDropdownPanel(s) => {
                        s.items = list
                            .iter()
                            .map(|m| MenuItem {
                                label: m.get("label").or_else(|| m.get("title")).map(UiValue::to_display_string).unwrap_or_default(),
                                value: m.get("value").or_else(|| m.get("id")).map(UiValue::to_display_string).unwrap_or_default(),
                                icon: m.get("icon").map(UiValue::to_display_string).filter(|x| !x.is_empty()),
                                shortcut: m.get("shortcut").map(UiValue::to_display_string).filter(|x| !x.is_empty()),
                                danger: m.get("danger").is_some_and(UiValue::as_bool),
                                separator: m.get("separator").is_some_and(UiValue::as_bool),
                                disabled: m.get("disabled").is_some_and(UiValue::as_bool),
                                checked: m.get("checked").map(UiValue::as_bool),
                                children: Vec::new(),
                            })
                            .collect();
                    }
                    WidgetKind::NotificationStack(s) => {
                        s.items = list
                            .iter()
                            .enumerate()
                            .map(|(i, m)| crate::tree::NotificationItem {
                                id: m.get("id").map(UiValue::to_display_string).unwrap_or_else(|| i.to_string()),
                                message: m.get("message").or_else(|| m.get("label")).map(UiValue::to_display_string).unwrap_or_default(),
                                tone: m.get("tone").map(UiValue::to_display_string).unwrap_or_else(|| "info".to_string()),
                                action_label: m.get("action_label").map(UiValue::to_display_string).filter(|x| !x.is_empty()),
                                ttl: m.get("ttl").and_then(UiValue::as_f32).unwrap_or(0.0),
                                elapsed: 0.0,
                            })
                            .collect();
                    }
                    WidgetKind::VirtualGrid(s) => {
                        s.items = list
                            .iter()
                            .enumerate()
                            .map(|(i, m)| crate::tree::GridItem {
                                id: m.get("id").map(UiValue::to_display_string).unwrap_or_else(|| i.to_string()),
                                label: m.get("label").or_else(|| m.get("title")).map(UiValue::to_display_string).unwrap_or_default(),
                                subtitle: m.get("subtitle").map(UiValue::to_display_string).filter(|x| !x.is_empty()),
                                color: m.get("color").and_then(UiValue::as_color),
                                icon: m.get("icon").map(UiValue::to_display_string).filter(|x| !x.is_empty()),
                                badge: m.get("badge").map(UiValue::to_display_string).filter(|x| !x.is_empty()),
                            })
                            .collect();
                    }
                    WidgetKind::HistoryList(s) => {
                        s.items = list
                            .iter()
                            .map(|m| crate::tree::HistoryItem {
                                label: m.get("label").or_else(|| m.get("title")).map(UiValue::to_display_string).unwrap_or_default(),
                                icon: m.get("icon").map(UiValue::to_display_string).filter(|x| !x.is_empty()),
                                time: m.get("time").map(UiValue::to_display_string).filter(|x| !x.is_empty()),
                            })
                            .collect();
                    }
                    WidgetKind::DockSpace(ds) => {
                        let tabs: Vec<crate::dock::DockTab> = list
                            .iter()
                            .map(|m| {
                                let title = m
                                    .get("title")
                                    .or_else(|| m.get("label"))
                                    .map(UiValue::to_display_string)
                                    .unwrap_or_default();
                                let id = m
                                    .get("id")
                                    .map(UiValue::to_display_string)
                                    .unwrap_or_else(|| title.clone());
                                let closable = m.get("closable").map(UiValue::as_bool).unwrap_or(true);
                                crate::dock::DockTab { id, title, closable }
                            })
                            .collect();
                        **ds = crate::dock::DockSpaceState::new(tabs);
                    }
                    WidgetKind::Tabs(_bx) => {
    let crate::tree::TabsState { items, .. } = &mut **_bx;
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
                    WidgetKind::CommandPalette(_bx) => {
    let crate::tree::CommandPaletteState { items, .. } = &mut **_bx;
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
                    WidgetKind::LayerList(_bx) => {
    let crate::tree::LayerListState { items, .. } = &mut **_bx;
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
                    WidgetKind::Toolbar(_bx) => {
    let crate::tree::ToolbarState { items, .. } = &mut **_bx;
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
                    WidgetKind::Console(_bx) => {
    let crate::tree::ConsoleState { items, .. } = &mut **_bx;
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
                    WidgetKind::NavRail(_bx) => {
    let crate::tree::NavRailState { items, .. } = &mut **_bx;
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
                                let badge = m
                                    .get("badge")
                                    .map(UiValue::to_display_string)
                                    .filter(|s| !s.is_empty());
                                NavItem {
                                    id,
                                    label,
                                    icon,
                                    badge,
                                }
                            })
                            .collect();
                    }
                    WidgetKind::MenuBar(_bx) => {
    let crate::tree::MenuBarState { items, .. } = &mut **_bx;
                        *items = list
                            .iter()
                            .map(|m| {
                                m.get("label")
                                    .or_else(|| m.get("title"))
                                    .map(UiValue::to_display_string)
                                    .unwrap_or_default()
                            })
                            .filter(|s| !s.is_empty())
                            .collect();
                    }
                    _ => {}
                }
            }
        }
        "tracks" => {
            if let (WidgetKind::Timeline(_s), UiValue::List(list)) = (&mut n.widget, v) {
                let tracks = &mut _s.tracks;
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
                            muted: m.get("muted").is_some_and(UiValue::as_bool),
                            locked: m.get("locked").is_some_and(UiValue::as_bool),
                            collapsed: m.get("collapsed").is_some_and(UiValue::as_bool),
                        }
                    })
                    .collect();
            }
        }
        "swatches" => {
            if let (WidgetKind::ColorPicker(_s), UiValue::List(list)) = (&mut n.widget, v) {
                let swatches = &mut _s.swatches;
                *swatches = list
                    .iter()
                    .filter_map(|m| m.get("color").and_then(UiValue::as_color))
                    .collect();
            }
        }
        "duration" => {
            if let WidgetKind::Timeline(_bx) = &mut n.widget {
    let crate::tree::TimelineState { duration, .. } = _bx.as_mut();

                *duration = v.as_f32().unwrap_or(120.0).max(1.0);
            }
        }
        "playing" => {
            if let WidgetKind::Timeline(_bx) = &mut n.widget {
    let crate::tree::TimelineState { playing, .. } = _bx.as_mut();

                *playing = v.as_bool();
            }
        }
        "expanded" => {
            let is_exp = v.as_bool();
            match &mut n.widget {
                WidgetKind::PropertyGrid(_bx) => {
    let crate::tree::PropertyGridState { expanded, .. } = &mut **_bx;
    *expanded = is_exp
},
                WidgetKind::Accordion(_bx) => {
    let crate::tree::AccordionState { expanded, .. } = &mut **_bx;
                    *expanded = is_exp;
                    n.layout.smooth_expanded = Some(is_exp);
                }
                _ => {
                    n.layout.smooth_expanded = Some(is_exp);
                    if n.layout.smooth_h && matches!(n.control_anim, ControlAnim::None) {
                        n.control_anim = ControlAnim::smooth_height();
                    }
                }
            }
        }
        "filter" => {
            if let WidgetKind::Console(_bx) = &mut n.widget {
    let crate::tree::ConsoleState { filter, .. } = _bx.as_mut();

                *filter = v.to_display_string();
            }
        }
        "columns" => {
            if let (WidgetKind::Table(_s), UiValue::List(list)) = (&mut n.widget, v) {
                let columns = &mut _s.columns;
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
            if let (WidgetKind::Table(_s), UiValue::List(list)) = (&mut n.widget, v) {
                let rows = &mut _s.rows;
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
                WidgetKind::Toolbar(_bx) => {
    let crate::tree::ToolbarState { vertical, .. } = &mut **_bx;
    *vertical = is_vert
},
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
            if let WidgetKind::Table(_bx) = &mut n.widget {
    let crate::tree::TableState { sort_by, .. } = _bx.as_mut();

                let s = v.to_display_string();
                *sort_by = if s.is_empty() { None } else { Some(s) };
            }
        }
        "sort_asc" => {
            if let WidgetKind::Table(_bx) = &mut n.widget {
    let crate::tree::TableState { sort_asc, .. } = _bx.as_mut();

                *sort_asc = v.as_bool();
            }
        }
        "multi_select" => {
            if let WidgetKind::Table(_bx) = &mut n.widget {
    let crate::tree::TableState { multi_select, .. } = _bx.as_mut();

                *multi_select = v.as_bool();
            }
        }
        "addable" => {
            if let WidgetKind::Tabs(_bx) = &mut n.widget {
    let crate::tree::TabsState { addable, .. } = _bx.as_mut();

                *addable = v.as_bool();
            }
        }
        "language" | "lang" => {
            if let WidgetKind::CodeView(_bx) = &mut n.widget {
    let crate::tree::CodeViewState { language, .. } = _bx.as_mut();

                *language = v.to_display_string();
            }
        }
        "active_line" => {
            if let WidgetKind::CodeView(_bx) = &mut n.widget {
    let crate::tree::CodeViewState { active_line, .. } = _bx.as_mut();

                *active_line = v.as_f64().unwrap_or(0.0).max(0.0) as usize;
            }
        }
        "editable" => {
            if let WidgetKind::CodeView(_bx) = &mut n.widget {
    let crate::tree::CodeViewState { editable, .. } = _bx.as_mut();

                *editable = v.as_bool();
            }
        }
        "open" => {
            let is_open = v.as_bool();
            match &mut n.widget {
                WidgetKind::Select(s) => s.open = is_open,
                WidgetKind::DatePicker(s) => s.open = is_open,
                WidgetKind::TimePicker(s) => s.open = is_open,
                WidgetKind::MultiSelect(s) => s.open = is_open,
                WidgetKind::TooltipCard(s) => s.open = is_open,
                WidgetKind::AlertDialog(s) => s.open = is_open,
                WidgetKind::SplitDropdownPanel(s) => s.open = is_open,
                WidgetKind::FloatingPanel(s) => s.open = is_open,
                WidgetKind::RadialMenu(s) => s.open = is_open,
                WidgetKind::Popover { open, .. } => *open = is_open,
                WidgetKind::ContextMenu(s) => s.open = is_open,
                WidgetKind::Drawer(s) => s.open = is_open,
                WidgetKind::Dialog(s) => s.open = is_open,
                WidgetKind::Toast(s) => s.open = is_open,
                WidgetKind::CommandPalette(s) => {
                    if s.open != is_open {
                        s.open = is_open;
                        if is_open {
                            s.query.clear();
                            s.highlighted = 0;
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
        "confirm_label" => {
            if let WidgetKind::AlertDialog(s) = &mut n.widget { s.confirm_label = v.to_display_string(); }
        }
        "cancel_label" => {
            if let WidgetKind::AlertDialog(s) = &mut n.widget { s.cancel_label = v.to_display_string(); }
        }
        "max_visible" => {
            if let WidgetKind::NotificationStack(s) = &mut n.widget { s.max_visible = v.as_f32().unwrap_or(4.0).max(1.0) as usize; }
        }
        "position" => {
            if let WidgetKind::NotificationStack(s) = &mut n.widget { s.position = v.to_display_string(); }
        }
        "mode" => {
            let m = v.to_display_string();
            match &mut n.widget {
                WidgetKind::SplitDropdownPanel(s) => s.mode = m,
                WidgetKind::Sparkline(s) => s.mode = m,
                _ => {}
            }
        }
        "item_w" => {
            if let WidgetKind::VirtualGrid(s) = &mut n.widget { s.item_w = v.as_f32().unwrap_or(112.0).max(24.0); }
        }
        "item_h" => {
            if let WidgetKind::VirtualGrid(s) = &mut n.widget { s.item_h = v.as_f32().unwrap_or(100.0).max(24.0); }
        }
        "snap" => {
            if let WidgetKind::CurveEditor(s) = &mut n.widget { s.snap = v.as_f32().unwrap_or(0.0).max(0.0); }
        }
        "grid" => {
            let b = v.as_bool();
            match &mut n.widget {
                WidgetKind::CurveEditor(s) => s.grid = b,
                WidgetKind::Sparkline(s) => s.grid = b,
                _ => {}
            }
        }
        "fill" => {
            if let WidgetKind::Sparkline(s) = &mut n.widget { s.fill = v.as_bool(); }
        }
        "data" => {
            if let WidgetKind::Sparkline(s) = &mut n.widget {
                s.data = match v {
                    UiValue::Tuple(items) => items.iter().filter_map(UiValue::as_f32).collect(),
                    UiValue::List(list) => list.iter().filter_map(|m| m.get("value").and_then(UiValue::as_f32)).collect(),
                    _ => Vec::new(),
                };
            }
        }
        "active_index" => {
            if let WidgetKind::HistoryList(s) = &mut n.widget { s.active_index = v.as_f32().unwrap_or(0.0).max(0.0) as usize; }
        }
        "max_h" => {
            if let WidgetKind::SplitDropdownPanel(s) = &mut n.widget { s.max_h = v.as_f32().unwrap_or(260.0); }
        }
        "min_size" => {
            if let WidgetKind::DrawerPanel(s) = &mut n.widget { s.min_size = v.as_f32().unwrap_or(160.0); }
        }
        "max_size" => {
            if let WidgetKind::DrawerPanel(s) = &mut n.widget { s.max_size = v.as_f32().unwrap_or(460.0); }
        }
        "x" => {
            if let WidgetKind::FloatingPanel(s) = &mut n.widget { s.x = v.as_f32().unwrap_or(0.0); }
        }
        "y" => {
            if let WidgetKind::FloatingPanel(s) = &mut n.widget { s.y = v.as_f32().unwrap_or(0.0); }
        }
        "minimized" => {
            if let WidgetKind::FloatingPanel(s) = &mut n.widget { s.minimized = v.as_bool(); }
        }
        "delay" => {
            if let WidgetKind::TooltipCard(s) = &mut n.widget { s.delay = v.as_f32().unwrap_or(0.35); }
        }
        "path" => {
            if let WidgetKind::PathBar(s) = &mut n.widget {
                s.path = v.to_display_string();
                s.edit.sync_external_value(&s.path);
            }
        }
        "page" => {
            if let WidgetKind::Pagination(s) = &mut n.widget { s.page = v.as_f32().unwrap_or(1.0).max(1.0) as usize; }
        }
        "total_pages" => {
            if let WidgetKind::Pagination(s) = &mut n.widget { s.total_pages = v.as_f32().unwrap_or(1.0).max(1.0) as usize; }
        }
        "steps" => {
            if let WidgetKind::WizardSteps(s) = &mut n.widget { s.steps = extract_string_list(v); }
        }
        "active_step" => {
            if let WidgetKind::WizardSteps(s) = &mut n.widget { s.active_step = v.as_f32().unwrap_or(0.0).max(0.0) as usize; }
        }
        "accept" => {
            let txt = v.to_display_string();
            n.drop_accept = if txt.is_empty() { None } else { Some(txt.clone()) };
            if let WidgetKind::DropZone(s) = &mut n.widget {
                s.accept = n.drop_accept.clone();
            }
        }
        "side" => {
            let txt = v.to_display_string();
            match &mut n.widget {
                WidgetKind::Drawer(s) => s.side = txt,
                WidgetKind::DrawerPanel(s) => s.side = txt,
                WidgetKind::TooltipCard(s) => s.side = txt,
                _ => {}
            }
        }
        "title" => {
            let s = v.to_display_string();
            let opt = if s.is_empty() { None } else { Some(s) };
            match &mut n.widget {
                WidgetKind::Drawer(s) => s.title = opt,
                WidgetKind::Dialog(s) => s.title = opt,
                WidgetKind::Callout(s) => {
                    if let Some(t) = opt {
                        s.title = t;
                    }
                }
                _ => {}
            }
        }
        "panel_w" | "panel_size" => {
            let sz = v.as_f32().unwrap_or(360.0);
            match &mut n.widget {
                WidgetKind::Drawer(_bx) => {
    let crate::tree::DrawerState { panel_size, .. } = &mut **_bx;
    *panel_size = sz
},
                WidgetKind::Dialog(_bx) => {
    let crate::tree::DialogState { panel_w, .. } = &mut **_bx;
    *panel_w = sz
},
                WidgetKind::Popover { width, .. } => *width = sz,
                _ => {}
            }
        }
        "panel_h" => {
            if let WidgetKind::Dialog(_bx) = &mut n.widget {
    let crate::tree::DialogState { panel_h, .. } = _bx.as_mut();

                *panel_h = v.as_f32();
            }
        }
        "anchor_pos" => {
            let pt = v.as_tuple2().map(|(x, y)| tessera_core::Point::new(x, y));
            match &mut n.widget {
                WidgetKind::ContextMenu(st) => st.anchor_pos = pt,
                WidgetKind::RadialMenu(st) => st.anchor_pos = pt,
                _ => {}
            }
        }
        "clearable" => {
            if let WidgetKind::TextInput(_bx) = &mut n.widget {
    let crate::tree::TextInputState { clearable, .. } = _bx.as_mut();

                *clearable = v.as_bool();
            }
        }
        "error" => {
            if let WidgetKind::TextInput(_bx) = &mut n.widget {
    let crate::tree::TextInputState { error, .. } = _bx.as_mut();

                *error = v.as_bool();
            }
        }
        "color" => {
            if let Some(c) = v.as_color() {
                n.style.fg = c;
                if let WidgetKind::Avatar(_bx) = &mut n.widget {
    let crate::tree::AvatarState { color, .. } = _bx.as_mut();

                    *color = Some(c);
                }
            }
        }
        "size" => {
            if let Some(num) = v.as_f32() {
                n.style.font_size = num;
            } else {
                let s = v.to_display_string();
                n.style.control_size = Some(s);
            }
        }
        "weight" | "font" => {
            n.style.font_kind = match v.as_str() {
                Some("bold") | Some("semibold") => FontKind::Bold,
                Some("mono") => FontKind::Mono,
                _ => FontKind::Regular,
            };
        }
        "active" => {
            if let WidgetKind::MenuBar(_bx) = &mut n.widget {
    let crate::tree::MenuBarState { active, .. } = _bx.as_mut();

                let s = v.to_display_string();
                *active = if s.is_empty() { None } else { Some(s) };
            } else {
                n.style.active = v.as_bool();
            }
        }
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
        "min_val" => {
            if let WidgetKind::RangeSlider(s) = &mut n.widget {
                s.min_val = v.as_f32().unwrap_or(s.min);
            }
        }
        "max_val" => {
            if let WidgetKind::RangeSlider(s) = &mut n.widget {
                s.max_val = v.as_f32().unwrap_or(s.max);
            }
        }
        "min_date" => {
            if let WidgetKind::DatePicker(s) = &mut n.widget {
                let txt = v.to_display_string();
                s.min_date = if txt.is_empty() { None } else { Some(txt) };
            }
        }
        "max_date" => {
            if let WidgetKind::DatePicker(s) = &mut n.widget {
                let txt = v.to_display_string();
                s.max_date = if txt.is_empty() { None } else { Some(txt) };
            }
        }
        "format" => {
            let txt = v.to_display_string();
            match &mut n.widget {
                WidgetKind::DatePicker(s) => s.format = txt,
                WidgetKind::TimePicker(s) => s.format = txt,
                _ => {}
            }
        }
        "allow_custom" => {
            if let WidgetKind::MultiSelect(s) = &mut n.widget {
                s.allow_custom = v.as_bool();
            }
        }
        "unit" => {
            if let WidgetKind::UnitInput(s) = &mut n.widget {
                s.unit = v.to_display_string();
            }
        }
        "query" => {
            let txt = v.to_display_string();
            match &mut n.widget {
                WidgetKind::SearchFilterBar(s) => {
                    s.query = txt;
                    s.edit.sync_external_value(&s.query);
                }
                WidgetKind::MultiSelect(s) => s.query = txt,
                _ => {}
            }
        }
        "count_text" => {
            if let WidgetKind::SearchFilterBar(s) = &mut n.widget {
                let txt = v.to_display_string();
                s.count_text = if txt.is_empty() { None } else { Some(txt) };
            }
        }
        "filters" => {
            if let WidgetKind::SearchFilterBar(s) = &mut n.widget {
                s.filters = extract_string_list(v);
            }
        }
        "active_filters" => {
            if let WidgetKind::SearchFilterBar(s) = &mut n.widget {
                s.active_filters = extract_string_list(v);
            }
        }
        "selected_items" => {
            if let WidgetKind::MultiSelect(s) = &mut n.widget {
                s.selected = extract_string_list(v);
            }
        }
        "drop_accept" => {
            let s = v.to_display_string();
            n.drop_accept = if s.is_empty() { None } else { Some(s) };
        }
        "tooltip" => {
            let s = v.to_display_string();
            n.style.tooltip = if s.is_empty() { None } else { Some(s) };
        }
        "shortcut" => {
            let s = v.to_display_string();
            let opt = if s.is_empty() { None } else { Some(s) };
            n.style.shortcut = opt.clone();
            if let WidgetKind::TooltipCard(st) = &mut n.widget {
                st.shortcut = opt;
            }
        }
        "placeholder" => {
            let s = v.to_display_string();
            match &mut n.widget {
                WidgetKind::TextInput(st) => st.placeholder = s,
                WidgetKind::TextArea(st) => st.placeholder = s,
                WidgetKind::Select(st) => st.placeholder = s,
                WidgetKind::DatePicker(st) => st.placeholder = s,
                WidgetKind::TimePicker(st) => st.placeholder = s,
                WidgetKind::MultiSelect(st) => st.placeholder = s,
                WidgetKind::HotkeyInput(st) => st.placeholder = s,
                WidgetKind::SearchFilterBar(st) => st.placeholder = s,
                WidgetKind::CommandPalette(st) => st.placeholder = s,
                _ => {}
            }
        }
        "label" => {
            let s = Some(v.to_display_string());
            match &mut n.widget {
                WidgetKind::Toggle { label, .. }
                | WidgetKind::Checkbox { label, .. }
                | WidgetKind::Radio { label, .. }
                | WidgetKind::Spinner { label, .. } => *label = s,
                WidgetKind::Slider(st) => st.label = s,
                WidgetKind::RangeSlider(st) => st.label = s,
                WidgetKind::UnitInput(st) => st.label = s,
                WidgetKind::Progress(st) => st.label = s,
                WidgetKind::Stepper(st) => st.label = s,
                WidgetKind::Scrub(st) => st.label = s,
                WidgetKind::Vec2Input(st) => st.label = s,
                WidgetKind::Vec3Input(st) => st.label = s,
                _ => {}
            }
        }
        "value_text" => {
            let s = Some(v.to_display_string());
            match &mut n.widget {
                WidgetKind::Slider(st) => st.value_text = s,
                WidgetKind::RangeSlider(st) => st.value_text = s,
                WidgetKind::Progress(st) => st.value_text = s,
                _ => {}
            }
        }
        "min" => {
            let m = v.as_f32().unwrap_or(0.0);
            match &mut n.widget {
                WidgetKind::RingProgress { min, .. } => *min = m,
                WidgetKind::Slider(st) => st.min = m,
                WidgetKind::RangeSlider(st) => st.min = m,
                WidgetKind::UnitInput(st) => st.min = Some(m),
                WidgetKind::Progress(st) => st.min = m,
                WidgetKind::Stepper(st) => st.min = m,
                WidgetKind::Scrub(st) => st.min = m,
                _ => {}
            }
        }
        "max" => {
            let m = v.as_f32().unwrap_or(1.0);
            match &mut n.widget {
                WidgetKind::RingProgress { max, .. } => *max = m,
                WidgetKind::Slider(st) => st.max = m,
                WidgetKind::RangeSlider(st) => st.max = m,
                WidgetKind::UnitInput(st) => st.max = Some(m),
                WidgetKind::Progress(st) => st.max = m,
                WidgetKind::Stepper(st) => st.max = m,
                WidgetKind::Scrub(st) => st.max = m,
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
                WidgetKind::Slider(s) => s.step = st,
                WidgetKind::RangeSlider(s) => s.step = st,
                WidgetKind::UnitInput(s) => s.step = st,
                WidgetKind::Stepper(s) => s.step = st,
                WidgetKind::Scrub(s) => s.step = st,
                WidgetKind::Vec2Input(s) => s.step = st,
                WidgetKind::Vec3Input(s) => s.step = st,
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

fn extract_string_list(v: &UiValue) -> Vec<String> {
    match v {
        UiValue::List(list) => list
            .iter()
            .filter_map(|m| {
                m.get("value")
                    .or_else(|| m.get("label"))
                    .or_else(|| m.get("title"))
                    .or_else(|| m.get("id"))
                    .map(UiValue::to_display_string)
            })
            .collect(),
        UiValue::Tuple(items) => items.iter().map(UiValue::to_display_string).collect(),
        UiValue::String(s) => s
            .split(',')
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_string)
            .collect(),
        _ => Vec::new(),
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
