use std::collections::HashMap;

use tessera::core::{MouseButton, Point, PointerEvent, Size};
use tessera::theme::Theme;
use tessera::ui::{Bindings, NodeId, TessRuntime, UiValue, WidgetKind};

const SHOWCASE_TESS: &str = include_str!("../examples/component_showcase.tess");

fn map_item(pairs: &[(&str, UiValue)]) -> HashMap<String, UiValue> {
    let mut m = HashMap::with_capacity(pairs.len());
    for (k, v) in pairs {
        m.insert((*k).to_string(), v.clone());
    }
    m
}

fn s(v: &str) -> UiValue {
    UiValue::String(v.to_string())
}

fn setup_runtime() -> (TessRuntime, Bindings) {
    let mut rt = TessRuntime::from_source(SHOWCASE_TESS).expect("parse component_showcase.tess");
    let mut b = Bindings::new();
    b.apply_theme(Theme::from_system_color(tessera::core::Color::hex(0x6D7AF2), true, true));

    b.set_num("app.win_border_w", 1.0);
    b.set_num("app.win_radius", 12.0);
    b.set_num("app.density_id", 1.0);
    b.set_str("app.mode_label", "Light");
    b.set_str("app.fps_label", "60 FPS · GPU");
    b.set_list(
        "app.nav_items",
        vec![
            map_item(&[("id", s("form")), ("label", s("Form & Input")), ("icon", s("sliders"))]),
            map_item(&[("id", s("panels")), ("label", s("Panels & Overlays")), ("icon", s("layers"))]),
            map_item(&[("id", s("data")), ("label", s("Data & Canvas")), ("icon", s("grid"))]),
            map_item(&[("id", s("infra")), ("label", s("Phase 1 Infra")), ("icon", s("terminal"))]),
        ],
    );
    b.set_str("app.active_tab", "form");
    b.set_bool("app.nav_collapsed", false);
    b.set_bool("app.tab_form", true);
    b.set_bool("app.tab_panels", false);
    b.set_bool("app.tab_data", false);
    b.set_bool("app.tab_infra", false);

    // All overlays explicitly closed
    b.set_bool("app.alert_open", false);
    b.set_bool("app.float_open", false);
    b.set_bool("app.float_minimized", false);
    b.set_num("app.float_x", 320.0);
    b.set_num("app.float_y", 120.0);
    b.set_bool("app.radial_open", false);
    b.set_list("app.radial_items", Vec::new());
    b.set_list("app.notifications", Vec::new());
    b.set_bool("app.toast_open", false);
    b.set_str("app.toast_msg", "");
    b.set_num("app.toast_progress", 0.0);
    b.set_bool("app.focus_dialog_open", false);
    b.set_bool("app.tooltip_open", false);
    b.set_bool("app.date_open", false);
    b.set_bool("app.time_open", false);
    b.set_bool("app.multi_open", false);
    b.set_bool("app.split_dd_open", false);
    b.set_list("app.event_logs", Vec::new());
    b.set_str("app.last_event", "Ready");

    rt.update(0.016, Size::new(1280.0, 820.0), &b);
    (rt, b)
}

fn find_button_rect(rt: &TessRuntime, id: NodeId, target_label: &str) -> Option<tessera::core::Rect> {
    let n = rt.tree.get(id)?;
    if let WidgetKind::Button(st) = &n.widget {
        if st.label == target_label {
            return Some(n.rect);
        }
    }
    for &cid in &n.children {
        if let Some(r) = find_button_rect(rt, cid, target_label) {
            return Some(r);
        }
    }
    None
}

fn find_nav_rail_rect(rt: &TessRuntime, id: NodeId) -> Option<tessera::core::Rect> {
    let n = rt.tree.get(id)?;
    if matches!(n.widget, WidgetKind::NavRail(_)) {
        return Some(n.rect);
    }
    for &cid in &n.children {
        if let Some(r) = find_nav_rail_rect(rt, cid) {
            return Some(r);
        }
    }
    None
}

fn click(rt: &mut TessRuntime, b: &Bindings, pos: Point) -> Vec<tessera::ui::ActionEvent> {
    let mut out = Vec::new();
    let (_, a1) = rt.on_pointer(
        PointerEvent::Pressed {
            button: MouseButton::Left,
            position: pos,
            click_count: 1,
        },
        b,
    );
    out.extend(a1);
    let (_, a2) = rt.on_pointer(
        PointerEvent::Released {
            button: MouseButton::Left,
            position: pos,
        },
        b,
    );
    out.extend(a2);
    out
}

#[test]
fn showcase_controls_are_clickable_with_closed_overlays() {
    let (mut rt, b) = setup_runtime();
    let root = rt.tree.root.expect("root exists");

    // 1. Click second NavRail item ("Panels & Overlays") — must NOT be hijacked by NotificationStack
    let nav_rect = find_nav_rail_rect(&rt, root).expect("nav_rail rect");
    let item_h = b.theme().density.control_h_md();
    let second_item_pos = Point::new(
        nav_rect.center().x,
        nav_rect.y + tessera::ui::widgets_kit::NAV_RAIL_HEADER_H + 4.0 + item_h + 3.0 + item_h * 0.5,
    );
    let actions = click(&mut rt, &b, second_item_pos);
    assert!(
        actions.iter().any(|a| a.name == "app.select_tab" && a.arg_str(0) == Some("panels")),
        "expected app.select_tab(\"panels\"), got: {actions:?}"
    );
    assert!(
        !actions.iter().any(|a| a.name == "app.notif_click"),
        "closed NotificationStack must never intercept clicks: {actions:?}"
    );

    // 2. Click Light/Dark toggle button
    let mode_rect = find_button_rect(&rt, root, "Light").expect("Light toggle button");
    let actions = click(&mut rt, &b, mode_rect.center());
    assert!(
        actions.iter().any(|a| a.name == "app.toggle_theme"),
        "expected app.toggle_theme, got: {actions:?}"
    );

    // 3. Click Toast button
    let toast_rect = find_button_rect(&rt, root, "Toast").expect("Toast button");
    let actions = click(&mut rt, &b, toast_rect.center());
    assert!(
        actions.iter().any(|a| a.name == "app.trigger_toast"),
        "expected app.trigger_toast, got: {actions:?}"
    );

    // 4. Click Compact density button inside segmented control
    let compact_rect = find_button_rect(&rt, root, "Compact").expect("Compact button");
    let actions = click(&mut rt, &b, compact_rect.center());
    assert!(
        actions.iter().any(|a| a.name == "app.set_density" && a.arg_f32(0) == Some(0.0)),
        "expected app.set_density(0), got: {actions:?}"
    );
}
